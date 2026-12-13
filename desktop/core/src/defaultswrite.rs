//! 置き場の「既定の設定」を書く 3 つのルート（lib/navi_web.py の defaults_save・defaults_remove_items・defaults_delete。lib/navi_defaults.py の write・remove・without）。
//!   POST /api/defaults/save         … このPCの今の設定から、選んだ項目で既定を作る（置き場の既定をまるごと入れ替える）
//!   POST /api/defaults/remove-items … 既定から項目を外す（対象を外すと、その予定と、使われなくなった RNE も外す）
//!   POST /api/defaults/delete       … 既定を消す
//!
//! 置き場へは、途中のフォルダーへ書いてから名前を替える（半端な既定を残さない）。書けない・名前を替えられないときは、置き場へ書けないという知らせを返す
//! （文面の後ろの OS の言い方は、Python と違う）。

use crate::config::{self, Pass};
use crate::defaults::{self, Defaults, COMMON_KEYS, DIR, HAND_SOURCES, KIND, SETTINGS_KIND};
use crate::http::{Ask, Reply};
use crate::routes::Core;
use crate::{bundle, masters, paths, pyish, writer};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

type R<T> = Result<T, Pass>;

/// 部分ごとの持ち出しの形（`navi_defaults._empty`）。
fn empty(core: &Core, cfg: &Map<String, Value>, part: &str) -> R<Value> {
    match part {
        "jobs" | "schedules" => bundle::part_payload(core, cfg, part, &[], true),
        _ => {
            let key = match part {
                "layouts" => "layouts",
                "recipes" => "recipes",
                _ => "queries",
            };
            Ok(json!({"kind": bundle::kind_of(part), "version": 1, "count": 0, key: []}))
        }
    }
}

/// `navi_defaults._write_json`: 途中のファイルへ書いてから名前を替える。
pub(crate) fn write_json(path: &Path, v: &Value) -> std::io::Result<()> {
    if let Some(up) = path.parent() {
        std::fs::create_dir_all(up)?;
    }
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let tmp = path.with_file_name(format!(".{name}.{}.tmp", std::process::id()));
    std::fs::write(&tmp, masters::dumps_indent1(v))?;
    std::fs::rename(&tmp, path)
}

/// `str(note or '')[:200]`。
fn note_text(v: Option<&Value>) -> R<String> {
    Ok(defaults::text_of(v)?.chars().take(200).collect())
}

/// 置いた人・PC の名乗り（navi_release.who・pc_name）。
pub(crate) fn who() -> (String, String) {
    let pc = std::env::var("COMPUTERNAME")
        .ok()
        .filter(|x| !x.is_empty())
        .or_else(|| crate::paths::host_name().map(|x| x.trim().to_string()).filter(|x| !x.is_empty()))
        .unwrap_or_else(|| "?".into());
    let user = std::env::var("USERNAME")
        .ok()
        .filter(|x| !x.is_empty())
        .or_else(|| std::env::var("USER").ok().filter(|x| !x.is_empty()))
        .unwrap_or_else(|| "?".into());
    (format!("{user}@{pc}"), pc)
}

/// `navi_defaults.write`: 既定を置く（まるごと入れ替える）。→ 置いた manifest。
fn write_defaults(
    core: &Core,
    base: &str,
    payloads: &Map<String, Value>,
    counts: &Map<String, Value>,
    settings: Option<&Map<String, Value>>,
    rne_files: &[(String, PathBuf)],
    note: &str,
) -> std::io::Result<Map<String, Value>> {
    let d = Path::new(base).join(DIR);
    let pid = std::process::id();
    let tmp = Path::new(base).join(format!(".{DIR}.{pid}.tmp"));
    let old = Path::new(base).join(format!(".{DIR}.{pid}.old"));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp)?;
    let done = (|| -> std::io::Result<Map<String, Value>> {
        for p in bundle::PARTS {
            if let Some(body) = payloads.get(p) {
                write_json(&tmp.join(bundle::file_of(p)), body)?;
            }
        }
        if let Some(st) = settings {
            let body = json!({"kind": SETTINGS_KIND, "top": st.get("top").cloned().unwrap_or_else(|| json!({})), "settings": st.get("settings").cloned().unwrap_or_else(|| json!({}))});
            write_json(&tmp.join("settings.json"), &body)?;
        }
        std::fs::create_dir_all(tmp.join("rne"))?;
        for (name, src) in rne_files {
            std::fs::copy(src, tmp.join("rne").join(name))?;
        }
        let (who_, pc) = who();
        let man = json!({"kind": KIND, "id": uuid::Uuid::new_v4().simple().to_string(), "savedAt": core.now().format("%Y-%m-%dT%H:%M:%S").to_string(),
            "savedBy": who_, "pc": pc, "appVersion": crate::version::running(core), "note": note, "counts": counts, "settings": settings.is_some()});
        write_json(&tmp.join("manifest.json"), &man)?;
        if d.exists() {
            std::fs::rename(&d, &old)?;
        }
        std::fs::rename(&tmp, &d)?;
        Ok(man.as_object().cloned().unwrap_or_default())
    })();
    match done {
        Ok(m) => {
            let _ = std::fs::remove_dir_all(&old);
            Ok(m)
        }
        Err(e) => {
            let _ = std::fs::remove_dir_all(&tmp);
            if old.exists() && !d.exists() {
                let _ = std::fs::rename(&old, &d);
            }
            Err(e)
        }
    }
}

/// `navi_defaults.write_mark`: 手元の印を書く（前の値に重ねる）。
pub(crate) fn write_mark(core: &Core, data_root: &str, kw: &[(&str, Value)]) -> R<()> {
    let now = core.now().format("%Y-%m-%dT%H:%M:%S").to_string();
    let mut m = defaults::read_mark(data_root)?.unwrap_or_else(|| {
        let mut n = Map::new();
        n.insert("createdAt".into(), json!(now));
        n
    });
    for (k, v) in kw {
        m.insert((*k).to_string(), v.clone());
    }
    m.insert("updatedAt".into(), json!(now));
    write_json(&Path::new(data_root).join("data.json"), &Value::Object(m)).map_err(|e| {
        core.log(&format!("DEFAULTS_PASSED route=write_mark stage=write_json error={e}"));
        Pass
    })
}

fn fail(msg: &str) -> Reply {
    Reply::error(400, msg)
}

fn body_object(ask: &Ask) -> R<Map<String, Value>> {
    match writer::body_json(ask, false)? {
        Some(Value::Object(m)) => Ok(m),
        Some(v) if pyish::truthy(&v) => Err(Pass),
        _ => Ok(Map::new()),
    }
}

/// `list(all) if v is None else [n for n in v if n in set(all)]`（並びの字だけ。形が違う値は Pass）。
fn chosen(v: Option<&Value>, all: &[String]) -> R<Vec<String>> {
    match v {
        None | Some(Value::Null) => Ok(all.to_vec()),
        Some(Value::Array(a)) => {
            let mut out = Vec::new();
            for x in a {
                let s = x.as_str().ok_or(Pass)?;
                if all.iter().any(|n| n == s) {
                    out.push(s.to_string());
                }
            }
            Ok(out)
        }
        Some(_) => Err(Pass),
    }
}

/// 既定のあとの答え（置き場から読み直した中身）。
fn reread(base: &str) -> R<Value> {
    defaults::summary(defaults::read(base)?.as_ref())
}

/// POST /api/defaults/save
pub(crate) fn post_save(core: &Core, ask: &Ask, _: &[String]) -> Reply {
    let mut stage = "body";
    save(core, ask, &mut stage).unwrap_or_else(|_| {
        core.log(&format!("DEFAULTS_PASSED route=save stage={stage}"));
        Reply::pass()
    })
}

/// `stage` は、いま何をしているか（Pass で回ったとき、どこで回ったかを記録に残すため）。
fn save(core: &Core, ask: &Ask, stage: &mut &'static str) -> R<Reply> {
    let data = body_object(ask)?;
    *stage = "config";
    let cfg = config::read(core)?;
    *stage = "where";
    let (base, source) = defaults::where_of(core, &cfg)?;
    *stage = "write_block";
    let why = defaults::write_block(core, &base, source)?;
    *stage = "parts";
    if !why.is_empty() {
        return Ok(fail(&why));
    }
    let bases = core.bases().ok_or(Pass)?;
    let jobs = masters::jobs(&cfg);
    let name_of = |j: &Value| defaults::text_of(j.get("name")).map(|s| s.to_string());
    let all_jobs: Vec<String> =
        jobs.iter().map(|j| j.get("name").and_then(Value::as_str).map(String::from).ok_or(Pass)).collect::<R<_>>()?;
    let jnames = chosen(data.get("jobs"), &all_jobs)?;
    let picked: Vec<&Value> = jobs.iter().filter(|j| name_of(j).is_ok_and(|n| jnames.contains(&n))).collect();
    let mut payloads = Map::new();
    for p in bundle::PARTS {
        let v = match p {
            "jobs" | "schedules" if picked.is_empty() => empty(core, &cfg, p)?,
            "jobs" | "schedules" => bundle::part_payload(core, &cfg, p, &picked, true)?,
            _ => bundle::part_payload(core, &cfg, p, &jobs.iter().collect::<Vec<_>>(), false)?,
        };
        payloads.insert(p.to_string(), v);
    }
    if data.get("schedules").is_some_and(|v| !pyish::truthy(v)) {
        payloads.insert("schedules".into(), empty(core, &cfg, "schedules")?);
    }
    for (part, key) in [("layouts", "layouts"), ("recipes", "recipes"), ("queries", "queries")] {
        let full = payloads.get(part).cloned().ok_or(Pass)?;
        let all = defaults::names_of(part, &full)?;
        let names = chosen(data.get(part), &all)?;
        let mut body = full.as_object().cloned().ok_or(Pass)?;
        let kept: Vec<Value> = body
            .get(key)
            .and_then(Value::as_array)
            .map(|a| {
                a.iter().filter(|x| x.get("name").and_then(Value::as_str).is_some_and(|n| names.iter().any(|m| m == n))).cloned().collect()
            })
            .unwrap_or_default();
        body.insert(key.into(), Value::Array(kept));
        payloads.insert(part.into(), Value::Object(body));
    }
    *stage = "rne";
    // RNE を一緒に入れる（名前が重なれば _2 …）
    let mut rne_files: Vec<(String, PathBuf)> = Vec::new();
    let mut notes: Vec<String> = Vec::new();
    let by_name: Vec<(&str, &Value)> = jobs.iter().filter_map(|j| j.get("name").and_then(Value::as_str).map(|n| (n, j))).collect();
    if let Some(Value::Object(body)) = payloads.get_mut("jobs") {
        if let Some(Value::Array(items)) = body.get_mut("jobs") {
            for x in items.iter_mut() {
                let xo = x.as_object_mut().ok_or(Pass)?;
                // str(x.get('source') or 'rne') != 'rne' なら飛ばす
                let kind = defaults::text_of(xo.get("source"))?;
                if !(kind.is_empty() || kind == "rne") {
                    continue;
                }
                let xname = defaults::text_of(xo.get("name"))?;
                let src_job: Map<String, Value> = match by_name.iter().find(|(n, _)| *n == xname) {
                    Some((_, j)) => j.as_object().cloned().ok_or(Pass)?,
                    None => xo.clone(),
                };
                let src = config::rne_path(core, &src_job, &cfg).ok_or(Pass)?;
                if !Path::new(&src).is_file() {
                    notes.push(format!("「{xname}」の RNE が見つからないため、道をそのまま入れました"));
                    continue;
                }
                let file = Path::new(&src).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let (stem, ext) = match file.rfind('.') {
                    Some(i) if i > 0 => (file[..i].to_string(), file[i..].to_string()),
                    _ => (file.clone(), String::new()),
                };
                let mut name = file.clone();
                let mut n = 2;
                while rne_files.iter().any(|(k, v)| *k == name && v != Path::new(&src)) {
                    name = format!("{stem}_{n}{ext}");
                    n += 1;
                }
                if !rne_files.iter().any(|(k, _)| *k == name) {
                    rne_files.push((name.clone(), PathBuf::from(&src)));
                }
                xo.insert("rne_path".into(), json!(format!(".\\rne\\{name}")));
                xo.insert("rne".into(), json!(name));
            }
        }
    }
    let settings: Option<Map<String, Value>> = if data.get("settings").is_none_or(pyish::truthy) {
        let mut top = Map::new();
        for k in COMMON_KEYS {
            if let Some(v) = cfg.get(k) {
                top.insert(k.to_string(), v.clone());
            }
        }
        let mut s = Map::new();
        s.insert("top".into(), Value::Object(top));
        s.insert("settings".into(), cfg.get("settings").filter(|v| v.is_object()).cloned().unwrap_or_else(|| json!({})));
        Some(s)
    } else {
        None
    };
    *stage = "counts";
    let mut counts = Map::new();
    for p in bundle::PARTS {
        let body = payloads.get_mut(p).and_then(Value::as_object_mut).ok_or(Pass)?;
        let n = defaults::names_of(p, &Value::Object(body.clone()))?.len();
        body.insert("count".into(), json!(n));
        counts.insert(p.to_string(), json!(n));
    }
    counts.insert("rne".into(), json!(rne_files.len()));
    rne_files.sort_by(|a, b| a.0.cmp(&b.0));
    let note = note_text(data.get("note"))?;
    *stage = "write_defaults";
    let man = match write_defaults(core, &base, &payloads, &counts, settings.as_ref(), &rne_files, &note) {
        Ok(m) => m,
        Err(e) => return Ok(fail(&format!("置き場へ書けません: {e}"))),
    };
    core.log(&format!("DEFAULTS_SAVED id={} counts={} notes={}", pyish::py_str(&man["id"]), pyish::py_str(&man["counts"]), notes.len()));
    // 作ったPCは、この既定をもう聞かない（自分の今の設定そのものなので）
    *stage = "write_mark（書いたあと）";
    if HAND_SOURCES.contains(&bases.data_source.as_str()) {
        write_mark(core, &bases.data_root, &[("ack", man["id"].clone())])?;
    }
    *stage = "reread（書いたあと）";
    Ok(Reply::json(200, &json!({"ok": true, "manifest": man, "notes": notes, "defaults": reread(&base)?})))
}

/// 対象が使う RNE の名前（navi_defaults.rne_name）。
fn rne_name(job: &Map<String, Value>) -> R<String> {
    let src = defaults::text_of(job.get("source"))?;
    if !matches!(src.as_str(), "" | "rne") {
        return Ok(String::new());
    }
    let raw = match job.get("rne_path").filter(|v| pyish::truthy(v)) {
        Some(v) => defaults::text_of(Some(v))?,
        None => defaults::text_of(job.get("rne"))?,
    };
    Ok(raw.replace('\\', "/").rsplit('/').next().unwrap_or("").to_string())
}

/// Pass（Python へ回す）になった段を記録に残す（Pass は値を持たないので、残さないと、どこで回ったか後から分からない）。
fn at<T>(core: &Core, route: &str, stage: &str, r: R<T>) -> R<T> {
    r.inspect_err(|_| core.log(&format!("DEFAULTS_PASSED route={route} stage={stage}")))
}

/// POST /api/defaults/remove-items
pub(crate) fn post_remove_items(core: &Core, ask: &Ask, _: &[String]) -> Reply {
    remove_items(core, ask).unwrap_or_else(|_| Reply::pass())
}

fn remove_items(core: &Core, ask: &Ask) -> R<Reply> {
    const ROUTE: &str = "remove-items";
    let data = at(core, ROUTE, "body", body_object(ask))?;
    let cfg = at(core, ROUTE, "config", config::read(core))?;
    let part = at(core, ROUTE, "part", defaults::text_of(data.get("part")))?;
    let names: Vec<String> = match data.get("names") {
        None | Some(Value::Null) => vec![],
        // [str(x) for x in names]。並び・辞書の字の書き方は Python の鍵の順が決まらないので Pass
        Some(Value::Array(a)) => a
            .iter()
            .map(|x| if matches!(x, Value::Array(_) | Value::Object(_)) { Err(Pass) } else { Ok(pyish::py_str(x)) })
            .collect::<R<_>>()?,
        Some(v) if !pyish::truthy(v) => vec![],
        Some(_) => return Err(Pass),
    };
    if !bundle::PARTS.contains(&part.as_str()) && part != "settings" && part != "rne" {
        return Ok(fail(&format!("部分が分かりません: {}", pyish::repr_str(&part))));
    }
    let (base, source) = at(core, ROUTE, "where", defaults::where_of(core, &cfg))?;
    let why = at(core, ROUTE, "write_block", defaults::write_block(core, &base, source))?;
    if !why.is_empty() {
        return Ok(fail(&why));
    }
    let (d, why) = at(core, ROUTE, "read_checked", defaults::read_checked(&base))?;
    let Some(d) = d else { return Ok(fail(&if why.is_empty() { "既定の設定がありません".to_string() } else { why })) };
    let (payloads, settings, rne) = at(core, ROUTE, "without", without(core, &cfg, &d, &part, &names, &base))?;
    let mut counts = Map::new();
    for p in bundle::PARTS {
        counts.insert(p.to_string(), json!(at(core, ROUTE, "names_of", defaults::names_of(p, &payloads[p]))?.len()));
    }
    counts.insert("rne".into(), json!(rne.len()));
    let note = at(core, ROUTE, "note", note_text(d.manifest.get("note").or(Some(&json!("")))))?;
    let man = match write_defaults(core, &base, &payloads, &counts, settings.as_ref(), &rne, &note) {
        Ok(m) => m,
        Err(e) => return Ok(fail(&format!("置き場へ書けません: {e}"))),
    };
    core.log(&format!("DEFAULTS_ITEMS_REMOVED part={} names={} id={}", part, masters::py_list(&names), pyish::py_str(&man["id"])));
    Ok(Reply::json(200, &json!({"ok": true, "defaults": at(core, ROUTE, "reread", reread(&base))?})))
}

type Without = (Map<String, Value>, Option<Map<String, Value>>, Vec<(String, PathBuf)>);

/// `navi_defaults.without`: 既定 d から、部分 part の名前 names を外した (中身, 共通設定, RNE)。
fn without(core: &Core, cfg: &Map<String, Value>, d: &Defaults, part: &str, names: &[String], base: &str) -> R<Without> {
    let mut payloads = Map::new();
    for (p, v) in &d.parts {
        payloads.insert(p.to_string(), if pyish::truthy(v) { v.clone() } else { empty(core, cfg, p)? });
    }
    let mut settings = d.settings.clone();
    let rne_dir = Path::new(base).join(DIR).join("rne");
    let mut rne: Vec<(String, PathBuf)> = d.rne.iter().map(|n| (n.clone(), rne_dir.join(n))).collect();
    if part == "settings" {
        settings = None;
    } else if part == "rne" {
        rne.retain(|(k, _)| !names.contains(k));
    } else {
        let (key, field) = if part == "schedules" { ("jobs", "job_name") } else { (if part == "jobs" { "jobs" } else { part }, "name") };
        let body = payloads.get_mut(part).and_then(Value::as_object_mut).ok_or(Pass)?;
        let kept = filtered(body.get(key), field, names)?;
        body.insert(key.into(), Value::Array(kept));
        if part == "jobs" {
            let sch = payloads.get_mut("schedules").and_then(Value::as_object_mut).ok_or(Pass)?;
            let kept = filtered(sch.get("jobs"), "job_name", names)?;
            sch.insert("jobs".into(), Value::Array(kept));
            let jobs_body = payloads.get("jobs").and_then(Value::as_object).ok_or(Pass)?;
            let mut used = Vec::new();
            for j in jobs_body.get("jobs").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]) {
                used.push(rne_name(j.as_object().ok_or(Pass)?)?);
            }
            rne.retain(|(k, _)| used.contains(k));
        }
    }
    for p in bundle::PARTS {
        let body = payloads.get_mut(p).and_then(Value::as_object_mut).ok_or(Pass)?;
        let n = defaults::names_of(p, &Value::Object(body.clone()))?.len();
        body.insert("count".into(), json!(n));
    }
    Ok((payloads, settings, rne))
}

/// `[x for x in (v or []) if str(x.get(field) or '') not in names]`。
fn filtered(v: Option<&Value>, field: &str, names: &[String]) -> R<Vec<Value>> {
    let items = match v {
        None | Some(Value::Null) => return Ok(vec![]),
        Some(Value::Array(a)) => a,
        Some(v) if !pyish::truthy(v) => return Ok(vec![]),
        Some(_) => return Err(Pass),
    };
    let mut out = Vec::new();
    for x in items {
        let name = defaults::text_of(x.as_object().ok_or(Pass)?.get(field))?;
        if !names.contains(&name) {
            out.push(x.clone());
        }
    }
    Ok(out)
}

/// POST /api/defaults/delete
pub(crate) fn post_delete(core: &Core, _: &Ask, _: &[String]) -> Reply {
    delete(core).unwrap_or_else(|_| Reply::pass())
}

fn delete(core: &Core) -> R<Reply> {
    let cfg = config::read(core)?;
    let (base, source) = defaults::where_of(core, &cfg)?;
    let why = defaults::write_block(core, &base, source)?;
    if !why.is_empty() {
        return Ok(fail(&why));
    }
    let d = Path::new(&base).join(DIR);
    let removed = d.exists();
    if removed {
        let trash = Path::new(&base).join(format!(".{DIR}.{}.del", std::process::id()));
        if std::fs::rename(&d, &trash).is_err() {
            return Ok(Reply::error(500, "既定を消せません"));
        }
        let _ = std::fs::remove_dir_all(&trash);
    }
    core.log(&format!("DEFAULTS_DELETED removed={} dir={}", if removed { "True" } else { "False" }, paths::py_path(&d.to_string_lossy())));
    Ok(Reply::json(200, &json!({"ok": true, "removed": removed})))
}
