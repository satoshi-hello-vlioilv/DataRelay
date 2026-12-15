//! Navigator API の診断のうち、DLL を読み込まない 4 つのルート（GET /api/navigator-api/requirement・POST /api/navigator-api/search-roots・
//! POST /api/navigator-api/scan・POST /api/navigator-api/select）。lib/navi_web.py の受け口と同じ答えを返す。
//!
//! DLL を読み込む診断（GET /api/navigator-api-status）は、落ちたときに中身ごと消えないよう別のプロセスで読む。読み込みそのものは、いまの Python のワーカー（lib/api_worker.py）に任せ、
//! 受け口の全体（診断の覚え・失敗の組み立て・問題の一覧・準備状況・記録）を Rust が受け持つ。

use crate::config::{self, Pass, DEFAULT_DLL_SEARCH_ROOTS};
use crate::http::{Ask, Reply};
use crate::naviscan as ns;
use crate::navistatus as st;
use crate::{applog, paths, pyish, routes::Core, writer};
use serde_json::{json, Map, Value};
use std::path::PathBuf;
use std::time::Duration;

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
pub(crate) fn search_roots(core: &Core, cfg: &Map<String, Value>) -> R<Vec<String>> {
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

pub(crate) fn requirement_of(core: &Core, cfg: &Map<String, Value>) -> R<Value> {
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

// ==== GET /api/navigator-api-status ===================================================================================

/// 失敗の診断を覚えておく間（秒）。探し方を変えれば無効になる。
const FAILED_DIAG_TTL_SECONDS: f64 = 30.0;

fn cache_path() -> PathBuf {
    paths::local_root().join("runtime").join("api_diagnostic_cache.json")
}

/// DLL の署名（場所・大きさ・更新時刻）。読めなければ None（`_dll_signature`。道が空なら Path('') = '.' の署名になる）。
fn dll_signature(path: &str) -> Option<Value> {
    let shown = if path.is_empty() { ".".to_string() } else { ns::path_text(std::path::Path::new(path)) };
    let meta = std::fs::metadata(if path.is_empty() { "." } else { path }).ok()?;
    let ns_since = meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos() as i64;
    Some(json!({"path": shown, "size": meta.len(), "mtime_ns": ns_since}))
}

/// `json.dumps(s, ensure_ascii=False)` の字の書き方（Python 版の覚えと同じ鍵を作るため）。
fn py_json_str(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// 「どう探すか」を 1 つの値にまとめた物。探し方を変えたら前の結果は使わない（`json.dumps(…, sort_keys=True)` と同じ字）。
fn search_key(core: &Core, cfg: &Map<String, Value>) -> R<String> {
    let roots = search_roots(core, cfg)?;
    let manual = pyish::text_or_empty(cfg.get("navigator_api_dll"));
    Ok(format!(
        "{{\"manual\": {}, \"roots\": [{}]}}",
        py_json_str(&manual),
        roots.iter().map(|r| py_json_str(r)).collect::<Vec<_>>().join(", ")
    ))
}

/// 前回の診断結果を使い回せるか（`_read_api_diag_cache`）。成功は DLL の署名が変わらないかぎり有効・失敗は短い間だけ。
fn read_cache(core: &Core, cfg: &Map<String, Value>) -> R<Option<Map<String, Value>>> {
    let Ok(text) = std::fs::read_to_string(cache_path()) else { return Ok(None) };
    let Ok(Value::Object(d)) = serde_json::from_str::<Value>(&text) else { return Ok(None) };
    if d.get("python_bits").and_then(Value::as_u64) != Some(u64::from(ns::process_bits())) {
        return Ok(None);
    }
    if d.get("ok").is_some_and(pyish::truthy) {
        let sig = dll_signature(&pyish::text_or_empty(d.get("dll")));
        return Ok(match (sig, d.get("signature")) {
            (Some(s), Some(have)) if &s == have => Some(d),
            _ => None,
        });
    }
    if d.get("search_key").and_then(Value::as_str) != Some(search_key(core, cfg)?.as_str()) {
        return Ok(None);
    }
    let at = pyish::text_or_empty(d.get("cached_at"));
    let Ok(then) = chrono::NaiveDateTime::parse_from_str(&at, "%Y-%m-%dT%H:%M:%S%.f") else { return Ok(None) };
    let age = (core.now() - then).num_milliseconds() as f64 / 1000.0;
    if (0.0..FAILED_DIAG_TTL_SECONDS).contains(&age) {
        let mut d = d;
        d.insert("cache_age_seconds".into(), json!((age * 10.0).round() / 10.0));
        return Ok(Some(d));
    }
    Ok(None)
}

/// 診断結果を覚える（`_write_api_diag_cache`）。書けなくても受け口は失敗にしない。
fn write_cache(core: &Core, info: &Map<String, Value>, cfg: &Map<String, Value>) {
    let mut payload = info.clone();
    payload.insert("signature".into(), dll_signature(&pyish::text_or_empty(info.get("dll"))).unwrap_or(Value::Null));
    payload.insert("cached_at".into(), json!(core.now().format("%Y-%m-%dT%H:%M:%S").to_string()));
    payload.insert("search_key".into(), json!(search_key(core, cfg).unwrap_or_default()));
    let path = cache_path();
    let tmp = path.with_extension("tmp");
    let done = std::fs::create_dir_all(path.parent().unwrap_or(&path))
        .and_then(|_| std::fs::write(&tmp, serde_json::to_vec(&Value::Object(payload)).unwrap_or_default()))
        .and_then(|_| std::fs::rename(&tmp, &path));
    if let Err(e) = done {
        applog::write(&paths::local_root(), "ERROR", &format!("API診断キャッシュ保存失敗 {e}"));
    }
}

/// DLL が公開している Navigator API 関数を記録へ残す（`_log_api_exports`）。
fn log_exports(core: &Core, dll: Option<&Value>, exports: Option<&Value>, bound: Option<&Value>) {
    let ex: Vec<String> = exports.and_then(Value::as_array).map(|a| a.iter().map(pyish::py_str).collect()).unwrap_or_default();
    if ex.is_empty() {
        return;
    }
    let used: std::collections::HashSet<String> =
        bound.and_then(Value::as_array).map(|a| a.iter().map(pyish::py_str).collect()).unwrap_or_default();
    let unused: Vec<&String> = ex.iter().filter(|x| !used.contains(*x)).collect();
    core.log(&format!(
        "API_DIAG_EXPORTS dll={} count={} used={} unused={}",
        dll.map_or("None".to_string(), pyish::py_str),
        ex.len(),
        used.len(),
        unused.len()
    ));
    core.log(&format!("API_DIAG_EXPORTS_ALL {}", ex.join(",")));
    if !unused.is_empty() {
        core.log(&format!("API_DIAG_EXPORTS_UNUSED {}", unused.iter().map(|x| x.as_str()).collect::<Vec<_>>().join(",")));
    }
}

/// DLL の診断を独立のプロセスで行う（`run_api_diag_worker`）。DLL の読み込みで落ちても本体は生き残る。
fn run_worker(core: &Core, cfg: &Map<String, Value>) -> R<Map<String, Value>> {
    let runner = core.runner().ok_or(Pass)?;
    let (python, program_root) = (runner.env.python.clone(), runner.env.program_root.clone());
    let dir = paths::local_root().join("runtime").join(format!(
        "apidiag_{:08x}",
        std::process::id() ^ (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos()))
    ));
    let mut payload = json!({"diag": true, "cfg": Value::Object(cfg.clone())});
    // 既定は Rust のワーカーで診断する（2.176.0〜）。環境変数 DATARELAY_DIAG_WORKER=python を申し出た PC だけ Python（逃げ道）
    if let Some(exe) = crate::worker::rust_worker_exe("DATARELAY_DIAG_WORKER") {
        payload["rust_worker"] = json!(exe.to_string_lossy());
        payload["program"] = json!(program_root.to_string_lossy());
    }
    let started = std::time::Instant::now();
    let spawn = crate::worker::Spawn { python: &python, program_root: &program_root, dir: &dir, payload: &payload, line: "API診断" };
    let mut worker = match crate::worker::Worker::spawn(&spawn) {
        Ok(w) => w,
        Err(e) => {
            core.log(&format!("API_DIAG_WORKER_SPAWN_FAILED error={e}"));
            let _ = std::fs::remove_dir_all(&dir);
            return Ok(json!({"ok": false, "error": format!("診断プロセスを起動できませんでした: {e}")})
                .as_object()
                .cloned()
                .unwrap_or_default());
        }
    };
    let timeout = 90u64;
    let end = loop {
        if let Some(e) = worker.poll(Some(Duration::from_secs(timeout))) {
            break e;
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let _ = std::fs::remove_dir_all(&dir);
    if end.timed_out {
        applog::write(&paths::local_root(), "WARNING", &format!("API_DIAG_WORKER_TIMEOUT timeout={timeout}s"));
        return Ok(json!({"ok": false, "error": format!("DLLの診断が{timeout}秒を超えたため中止しました")})
            .as_object()
            .cloned()
            .unwrap_or_default());
    }
    let code = end.code.map_or("None".to_string(), |c| c.to_string());
    core.log(&format!(
        "API_DIAG_WORKER returncode={code} ok={} elapsed={:.2}s",
        if end.result.get("ok").is_some_and(pyish::truthy) { "True" } else { "False" },
        started.elapsed().as_secs_f64()
    ));
    // 結果が書かれていない（worker.rs が「Worker終了コード」で埋めた）＝DLL 側での異常終了。本体はここで生き残る
    let crashed =
        end.result.get("job").is_some() && end.result.get("error").is_some_and(|e| pyish::py_str(e).starts_with("Worker終了コード"));
    if crashed {
        applog::write(
            &paths::local_root(),
            "WARNING",
            &format!("API_DIAG_WORKER_CRASHED returncode={code} note=DLLの読み込みでプロセスが落ちました"),
        );
        return Ok(json!({
            "ok": false, "crashed": true, "returncode": end.code,
            "error": format!("SymNaviA.dllの読み込み中に診断プロセスが異常終了しました（終了コード {code}）。DLL本体か、同じフォルダーの依存DLL／Visual C++ ランタイムが壊れている可能性があります。アプリの動作には影響しません。"),
        }).as_object().cloned().unwrap_or_default());
    }
    Ok(end.result)
}

/// GET /api/navigator-api-status … いまの設定で、Navigator API の DLL を使えるか。DLL の読み込みは、落ちても本体を巻き込まないよう別のプロセスで行う。
pub(crate) fn get_status(core: &Core, ask: &Ask, _: &[String]) -> Reply {
    answer_status(core, ask).unwrap_or_else(|_| Reply::pass())
}

fn answer_status(core: &Core, ask: &Ask) -> R<Reply> {
    let cfg = config::read(core)?;
    let force = ask.arg("full").map_err(|_| Pass)?.as_deref() == Some("1");
    let bits = i64::from(ns::process_bits());
    if !force {
        if let Some(cached) = read_cache(core, &cfg)? {
            core.log(&format!(
                "API_DIAG cache_hit=1 ok={} age={}s dll={} dll_bits={}",
                py_bool(cached.get("ok")),
                cached.get("cache_age_seconds").map_or("-".to_string(), pyish::py_str),
                cached.get("dll").map_or("None".to_string(), pyish::py_str),
                cached.get("dll_bits").map_or("None".to_string(), pyish::py_str)
            ));
            log_exports(core, cached.get("dll"), cached.get("exports"), cached.get("exports_bound"));
            let mut c = cached;
            let req = requirement_of(core, &cfg)?;
            c.insert("cached".into(), json!(true));
            c.insert("requirement".into(), req.clone());
            c.insert("search_roots".into(), json!(search_roots(core, &cfg)?));
            let issues = st::dll_diagnostic_issues(
                list_of(c.get("attempts")),
                c.get("python_bits"),
                c.get("exports"),
                c.get("exports_bound"),
                &req,
                bits,
            );
            c.insert("issues".into(), json!(issues));
            let ready = st::api_readiness(&Value::Object(c.clone()));
            c.insert("readiness".into(), ready);
            return Ok(Reply::json(200, &Value::Object(c)));
        }
    }
    let info = run_worker(core, &cfg)?;
    if info.get("ok").is_some_and(pyish::truthy) {
        let mut info = info;
        info.insert("cached".into(), json!(false));
        let req = match info.get("requirement") {
            Some(r) if pyish::truthy(r) => r.clone(),
            _ => requirement_of(core, &cfg)?,
        };
        let issues = st::dll_diagnostic_issues(
            list_of(info.get("attempts")),
            info.get("python_bits"),
            info.get("exports"),
            info.get("exports_bound"),
            &req,
            bits,
        );
        info.insert("issues".into(), json!(issues));
        let ready = st::api_readiness(&Value::Object(info.clone()));
        info.insert("readiness".into(), ready);
        core.log(&format!(
            "API_DIAG cache_hit=0 elapsed={:.3}s dll={} dll_bits={} attempts={} selection={}",
            info.get("elapsed").and_then(Value::as_f64).unwrap_or(0.0),
            info.get("dll").map_or("None".to_string(), pyish::py_str),
            info.get("dll_bits").map_or("None".to_string(), pyish::py_str),
            list_of(info.get("attempts")).len(),
            info.get("selection_reason").map_or("None".to_string(), pyish::py_str)
        ));
        log_exports(core, info.get("dll"), info.get("exports"), info.get("exports_bound"));
        write_cache(core, &info, &cfg);
        return Ok(Reply::json(200, &Value::Object(info)));
    }
    // 読み込めなかった。どこを探して何が見つかったかは、ファイルを読むだけで分かる
    let error = match info.get("error") {
        Some(e) if pyish::truthy(e) => pyish::py_str(e),
        _ => "SymNaviA.dllを読み込めません".to_string(),
    };
    let bases = core.bases().ok_or(Pass)?;
    let configured = pyish::text_or_empty(cfg.get("navigator_api_dll"));
    let configured = (!configured.is_empty()).then(|| bases.resolve_path(Some(&configured), None));
    let config_dir = core.config_dir().ok_or(Pass)?;
    let program = core.program_root().ok_or(Pass)?.to_path_buf();
    let extra = [
        PathBuf::from(paths::join(&config_dir, "NAVIAP")),
        program.join("config").join("NAVIAP"),
        PathBuf::from(paths::join(&bases.data_root, "NAVIAP")),
    ];
    let roots: Vec<PathBuf> = search_roots(core, &cfg)?.into_iter().map(PathBuf::from).collect();
    let (mut attempts, mut exports, mut exports_dll) = (Vec::new(), Vec::<String>::new(), String::new());
    for p in ns::candidate_dlls(configured.as_deref(), &extra, false, None, Some(&roots)) {
        let exists = p.is_file();
        let b = if exists { ns::pe_bits(&p) } else { None };
        let result = if exists && b.is_some_and(|x| x != ns::process_bits()) { "bit_mismatch" } else { "not_found" };
        attempts.push(json!({"path": ns::path_text(&p), "exists": exists, "dll_bits": b, "python_bits": bits, "result": result}));
        // DLL を読み込めなくても、エクスポート表はファイルを読むだけで分かる
        if exists && exports.is_empty() {
            let found: Vec<String> = ns::pe_exports(&p).into_iter().filter(|x| x.to_lowercase().starts_with("navi")).collect();
            if !found.is_empty() {
                exports = found;
                exports_dll = ns::path_text(&p);
            }
        }
    }
    applog::write(
        &paths::local_root(),
        "WARNING",
        &format!("API_DIAG cache_hit=0 result=failed attempts={} error={error}", attempts.len()),
    );
    log_exports(core, Some(&json!(exports_dll)), Some(&json!(exports)), Some(&json!([])));
    let req = requirement_of(core, &cfg)?;
    let issues = st::dll_diagnostic_issues(&attempts, Some(&json!(bits)), Some(&json!(exports)), Some(&json!([])), &req, bits);
    let mut payload = Map::new();
    payload.insert("ok".into(), json!(false));
    payload.insert("error".into(), json!(error));
    payload.insert("mode".into(), json!("Navigator API"));
    payload.insert("cached".into(), json!(false));
    payload.insert("attempts".into(), json!(attempts));
    payload.insert("exports".into(), json!(exports));
    payload.insert("exports_bound".into(), json!([]));
    payload.insert("requirement".into(), req.clone());
    payload.insert("python_bits".into(), json!(bits));
    payload.insert("search_roots".into(), req.get("search_roots").cloned().unwrap_or(json!([])));
    payload.insert("issues".into(), json!(issues));
    let ready = st::api_readiness(&Value::Object(payload.clone()));
    payload.insert("readiness".into(), ready);
    // 失敗も短い間だけ覚えておく。探し方を変えれば無効になる
    write_cache(core, &payload, &cfg);
    Ok(Reply::json(200, &Value::Object(payload)))
}

fn list_of(v: Option<&Value>) -> &[Value] {
    v.and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
}

/// `%s` で書いた真偽（True・False・None）。
fn py_bool(v: Option<&Value>) -> String {
    match v {
        Some(Value::Bool(b)) => (if *b { "True" } else { "False" }).into(),
        Some(v) => pyish::py_str(v),
        None => "None".into(),
    }
}
