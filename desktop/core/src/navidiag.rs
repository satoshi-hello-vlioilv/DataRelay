//! Navigator API の診断のうち、DLL を読み込まない 4 つのルート（GET /api/navigator-api/requirement・POST /api/navigator-api/search-roots・
//! POST /api/navigator-api/scan・POST /api/navigator-api/select）。lib/navi_web.py の受け口と同じ答えを返す。
//!
//! DLL を読み込む診断（GET /api/navigator-api-status）は、落ちたときに中身ごと消えないよう別のプロセスで読む仕組みが要るので、まだ Python が答える。

use crate::config::{self, Pass, DEFAULT_DLL_SEARCH_ROOTS};
use crate::http::{Ask, Reply};
use crate::naviscan as ns;
use crate::{paths, pyish, routes::Core, writer};
use serde_json::{json, Map, Value};
use std::path::PathBuf;

type R<T> = Result<T, Pass>;

/// request.get_json(silent=True) or {} … 辞書でない真の値（並び・数・字）は .get で落ちる（Python は 500）ので Pass。
fn body_object(ask: &Ask) -> R<Map<String, Value>> {
    match writer::body_json(ask, false)? {
        Some(Value::Object(m)) => Ok(m),
        Some(v) if pyish::truthy(&v) => Err(Pass),
        _ => Ok(Map::new()),
    }
}

/// `[str(x).strip() for x in (raw or []) if str(x or '').strip()]`。並びでない真の値（字・数・辞書）や、入れ子の値は Python でしか同じに数えられないので Pass。
fn clean_roots(raw: Option<&Value>) -> R<Vec<String>> {
    let items = match raw {
        None | Some(Value::Null) => return Ok(vec![]),
        Some(Value::Array(a)) => a,
        Some(v) if !pyish::truthy(v) => return Ok(vec![]),
        Some(_) => return Err(Pass),
    };
    let mut out = Vec::new();
    for x in items {
        if !pyish::truthy(x) {
            continue;
        }
        let text = match x {
            Value::String(s) => s.clone(),
            Value::Number(_) | Value::Bool(_) => pyish::py_str(x),
            _ => return Err(Pass),
        };
        let t = pyish::strip(&text);
        if !t.is_empty() {
            out.push(t.to_string());
        }
    }
    Ok(out)
}

/// `max(1,min(6,int(v)))`。読めなければ 3（Python の except (TypeError,ValueError)）。大きすぎる数は Pass。
fn clamp_depth(v: &Value) -> R<i64> {
    match pyish::int_opt(v).map_err(|_| Pass)? {
        Some(n) => Ok(n.clamp(1, 6)),
        None => Ok(3),
    }
}

/// 設定の `navigator_api_search_depth`（`int(c.get(..,3) or 3)`）。
fn config_depth(cfg: &Map<String, Value>) -> R<i64> {
    match pyish::int_or(cfg.get("navigator_api_search_depth"), 3).map_err(|_| Pass)? {
        0 => Ok(3),
        n => Ok(n),
    }
}

/// DLL を探す範囲を、設定どおりの順番で絶対の道にして返す（app.dll_search_roots）。空にはしない。
fn search_roots(core: &Core, cfg: &Map<String, Value>) -> R<Vec<String>> {
    let bases = core.bases().ok_or(Pass)?;
    let values: Vec<String> = match cfg.get("navigator_api_search_roots") {
        Some(Value::Array(a)) if !a.is_empty() => {
            a.iter().map(|v| if pyish::truthy(v) { pyish::py_str(v) } else { String::new() }).collect()
        }
        _ => DEFAULT_DLL_SEARCH_ROOTS.iter().map(|s| s.to_string()).collect(),
    };
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for raw in values {
        let raw = pyish::strip(&raw);
        if raw.is_empty() {
            continue;
        }
        let p = bases.resolve_path(Some(raw), None);
        if seen.insert(ns::norm_key(&p)) {
            out.push(p);
        }
    }
    Ok(out)
}

fn requirement_of(core: &Core, cfg: &Map<String, Value>) -> R<Value> {
    let roots = search_roots(core, cfg)?;
    Ok(ns::dll_requirement(core.program_root(), Some(&roots)))
}

/// GET /api/navigator-api/requirement … 「どのDLLを持ってくればよいか」だけを返す。診断を走らせる前に読めるようにする。
pub(crate) fn get_requirement(core: &Core, _: &Ask, _: &[String]) -> Reply {
    answer_requirement(core).unwrap_or_else(|_| Reply::pass())
}

fn answer_requirement(core: &Core) -> R<Reply> {
    let cfg = config::read(core)?;
    let req = requirement_of(core, &cfg)?;
    Ok(Reply::json(
        200,
        &json!({
            "ok": req.as_object().is_some_and(|m| !m.is_empty()),
            "requirement": req,
            "configured": pyish::text_or_empty(cfg.get("navigator_api_dll")),
            "search_roots": search_roots(core, &cfg)?,
            "default_roots": DEFAULT_DLL_SEARCH_ROOTS,
            "depth": config_depth(&cfg)?,
        }),
    ))
}

/// POST /api/navigator-api/search-roots … DLL を探す範囲を保存する。別の PC では NAVIAP の置き場所が変わるので、範囲そのものを設定にしている。
pub(crate) fn post_search_roots(core: &Core, ask: &Ask, _: &[String]) -> Reply {
    answer_search_roots(core, ask).unwrap_or_else(|_| Reply::pass())
}

fn answer_search_roots(core: &Core, ask: &Ask) -> R<Reply> {
    let body = body_object(ask)?;
    let roots = clean_roots(body.get("roots"))?;
    // int(body.get('depth',3) or 3)
    let depth = match body.get("depth") {
        Some(v) if pyish::truthy(v) => clamp_depth(v)?,
        _ => 3,
    };
    let saved = if roots.is_empty() { DEFAULT_DLL_SEARCH_ROOTS.iter().map(|s| s.to_string()).collect() } else { roots };
    let cfg = writer::transact(core, |tx, lines| {
        let mut c = config::load(core, tx)?;
        c.insert("navigator_api_search_roots".into(), json!(saved));
        c.insert("navigator_api_search_depth".into(), json!(depth));
        c.remove("credential_status");
        writer::save_in(core, tx, &c, false, lines)?;
        Ok(c)
    })?;
    writer::flush_soon(core, "config-save");
    core.log(&format!("DLL_SEARCH_ROOTS_SAVED count={} depth={} roots={}", saved.len(), depth, saved.join(" | ")));
    Ok(Reply::json(200, &json!({"ok": true, "roots": saved, "resolved": search_roots(core, &cfg)?, "depth": depth})))
}

/// POST /api/navigator-api/scan … 指定した範囲を実際に歩いて SymNaviA.dll を集め、そのまま使えるものを先頭に返す。
/// 名前ではなくファイルで探すので、配布フォルダーの名前と違う場所に置かれていても見つかる。
pub(crate) fn post_scan(core: &Core, ask: &Ask, _: &[String]) -> Reply {
    answer_scan(core, ask).unwrap_or_else(|_| Reply::pass())
}

fn answer_scan(core: &Core, ask: &Ask) -> R<Reply> {
    let body = body_object(ask)?;
    let cfg = config::read(core)?;
    let raw = clean_roots(body.get("roots"))?;
    let roots: Vec<String> = if raw.is_empty() {
        search_roots(core, &cfg)?
    } else {
        let bases = core.bases().ok_or(Pass)?;
        raw.iter().map(|x| bases.resolve_path(Some(x), None)).collect()
    };
    // int(body.get('depth') or c.get('navigator_api_search_depth',3) or 3)。読めなければ 3
    let pick = [body.get("depth").cloned(), cfg.get("navigator_api_search_depth").cloned()].into_iter().flatten().find(pyish::truthy);
    let depth = match pick {
        Some(v) => clamp_depth(&v)?,
        None => 3,
    };
    let started = std::time::Instant::now();
    let roots_p: Vec<PathBuf> = roots.iter().map(PathBuf::from).collect();
    let mut result = ns::scan_dll_roots(&roots_p, depth as usize, 200);
    let elapsed = (started.elapsed().as_secs_f64() * 1000.0).round() / 1000.0;
    let usable = result["usable"].as_array().cloned().unwrap_or_default();
    let found = result["found"].as_array().cloned().unwrap_or_default();
    let recommended = usable.first().and_then(|x| x["path"].as_str()).unwrap_or("").to_string();
    let obj = result.as_object_mut().ok_or(Pass)?;
    obj.insert("elapsed".into(), json!(elapsed));
    obj.insert("requirement".into(), requirement_of(core, &cfg)?);
    obj.insert("configured".into(), json!(pyish::text_or_empty(cfg.get("navigator_api_dll"))));
    obj.insert("recommended".into(), json!(recommended));
    core.log(&format!(
        "DLL_SCAN roots={} depth={} found={} usable={} elapsed={:.2}s recommended={}",
        obj["roots"].as_array().map_or(0, Vec::len),
        depth,
        found.len(),
        usable.len(),
        elapsed,
        if recommended.is_empty() { "-" } else { &recommended }
    ));
    for x in &found {
        core.log(&format!(
            "DLL_FOUND path={} dll_bits={} python_bits={} usable={} folder={}",
            pyish::py_str(&x["path"]),
            pyish::py_str(&x["dll_bits"]),
            pyish::py_str(&x["python_bits"]),
            i32::from(x["usable"].as_bool().unwrap_or(false)),
            pyish::py_str(&x["folder"])
        ));
    }
    obj.insert("ok".into(), json!(true));
    Ok(Reply::json(200, &result))
}

/// POST /api/navigator-api/select … 検索結果や参照ダイアログで選んだ DLL を、手動指定として保存する。
pub(crate) fn post_select(core: &Core, ask: &Ask, _: &[String]) -> Reply {
    answer_select(core, ask).unwrap_or_else(|_| Reply::pass())
}

fn answer_select(core: &Core, ask: &Ask) -> R<Reply> {
    let body = body_object(ask)?;
    // str(body.get('path') or '').strip()
    let path = match body.get("path") {
        Some(Value::String(s)) => pyish::strip(s).to_string(),
        Some(v) if !pyish::truthy(v) => String::new(),
        Some(v @ (Value::Number(_) | Value::Bool(_))) => pyish::strip(&pyish::py_str(v)).to_string(),
        None => String::new(),
        Some(_) => return Err(Pass),
    };
    let say = |status: u16, error: String| Reply::json(status, &json!({"ok": false, "error": error}));
    if path.is_empty() {
        return Ok(say(400, "DLLのパスが指定されていません".into()));
    }
    let bases = core.bases().ok_or(Pass)?;
    let mut resolved = PathBuf::from(bases.resolve_path(Some(&path), None));
    if resolved.is_dir() {
        resolved = resolved.join(ns::DLL_FILE_NAME);
    }
    let shown = ns::path_text(&resolved);
    if !resolved.is_file() {
        return Ok(say(200, format!("指定されたファイルがありません: {shown}")));
    }
    let refusal = ns::dll_refusal(&shown);
    if !refusal.is_empty() {
        return Ok(say(200, format!("{refusal}: {shown}")));
    }
    let bits = ns::pe_bits(&resolved);
    let pybits = ns::process_bits();
    writer::transact(core, |tx, lines| {
        let mut c = config::load(core, tx)?;
        c.insert("navigator_api_dll".into(), json!(shown));
        c.remove("credential_status");
        writer::save_in(core, tx, &c, false, lines)?;
        Ok(())
    })?;
    writer::flush_soon(core, "config-save");
    let _ = std::fs::remove_file(paths::local_root().join("runtime").join("api_diagnostic_cache.json"));
    let matched = bits == Some(pybits);
    core.log(&format!(
        "DLL_SELECTED path={} dll_bits={} python_bits={} match={}",
        shown,
        bits.map_or("None".to_string(), |b| b.to_string()),
        pybits,
        i32::from(matched)
    ));
    let warning = if matched {
        String::new()
    } else {
        format!(
            "このDLLは{}bitです。Pythonは{pybits}bitのため、このままでは読み込めません。",
            bits.map_or("不明".to_string(), |b| b.to_string())
        )
    };
    Ok(Reply::json(200, &json!({"ok": true, "path": shown, "dll_bits": bits, "python_bits": pybits, "match": matched, "warning": warning})))
}
