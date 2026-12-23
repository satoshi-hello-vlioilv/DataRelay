//! 配布の ZIP を検めて版として置く 3 つのルート（lib/navi_web.py の release_inspect・release_publish・release_progress。lib/navi_release.py の inspect_zip・publish_zip・start_publish）。
//!   POST /api/release/inspect … ZIP を置く前に確かめる（書かない）。画面は答えの「置く先」と警告を見せる
//!   POST /api/release/publish … 裏の糸で versions\<版>\ へ置き始める（画面は /api/release/progress を問い合わせて描く）
//!   GET  /api/release/progress … いま置いている版の進み具合
//!
//! ZIP は、Rust が読める形（通常の ZIP。保存と deflate）だけ読む。読めない形・壊れた ZIP は、Python の答え（例外の文）が決まらないので Python へ回す。
//! 置いている最中の状態は、この中身（Rust）の側にある。Python が置いた物は Python の側にあるので、Rust が置いていないときの進み具合は Python が答える。

use crate::config::{self, Pass};
use crate::http::{Ask, Reply};
use crate::mlang::ZipView;
use crate::routes::Core;
use crate::{defaults, defaultswrite, pyish};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

type R<T> = Result<T, Pass>;

const ENTRY_EXE: &str = "DataRelay.exe";
const MANIFEST: &str = "manifest.json";
const VERSIONS: &str = "versions";
const MARKER: &str = "lib/navi_version.py";
/// 版に欠かせない物（無い ZIP は断る）。2.199.0 から Python のファイル（app.py・sidecar.py）は要らない（配る zip は Python を同梱しない）。
const REQUIRED: [&str; 3] = ["lib/navi_version.py", "templates/index.html", ENTRY_EXE];
/// 版に入れない名前（どの段でも）。
const SKIP: [&str; 3] = ["__pycache__", ".update", ".git"];
/// 置き場・PC ごとの物で、版に入れない最上位の名前と道。
const NOT_PAYLOAD_DIRS: [&str; 5] = [VERSIONS, "fleet", ".update", "data", "defaults"];
const NOT_PAYLOAD_FILES: [&str; 6] =
    ["release.json", "install.json", "config/install.json", "config/update.json", "config/local.json", "config/app_settings.sqlite3"];
/// 置いている最中に終わった書きかけを片付けるまでの長さ（別の PC がいま置いている物を消さない）。
const STALE_SEC: u64 = 3600;
/// 展開する 1 つの部品の上限。
const PART_MAX: usize = 1 << 30;

static PROGRESS: Mutex<Option<Map<String, Value>>> = Mutex::new(None);

fn now_epoch() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

fn set_progress(kw: &[(&str, Value)]) {
    let mut g = PROGRESS.lock().unwrap_or_else(|e| e.into_inner());
    let m = g.get_or_insert_with(Map::new);
    for (k, v) in kw {
        m.insert((*k).to_string(), v.clone());
    }
}

/// いま置いている版の進み具合（Rust の側で始めた物がなければ None）。経過秒も添える。
pub(crate) fn progress() -> Option<Map<String, Value>> {
    let g = PROGRESS.lock().unwrap_or_else(|e| e.into_inner());
    let mut out = g.clone()?;
    if let Some(started) = out.get("startedAt").and_then(Value::as_f64) {
        let end = out.get("endedAt").and_then(Value::as_f64).unwrap_or_else(now_epoch);
        out.insert("elapsed".into(), json!(((end - started) * 10.0).round() / 10.0));
    }
    Some(out)
}

/// 置いている最中か（この中身の側）。
pub(crate) fn publishing() -> bool {
    progress().is_some_and(|p| p.get("state").and_then(Value::as_str) == Some("running"))
}

// ---- ZIP を検める --------------------------------------------------------------

pub(crate) fn version_in(text: &str) -> String {
    let re = fancy_regex::Regex::new(r#"(?m)^APP_VERSION\s*=\s*['"]([0-9][0-9A-Za-z.\-]*)['"]"#).ok();
    re.and_then(|r| r.captures(text).ok().flatten()).and_then(|c| c.get(1)).map(|m| m.as_str().to_string()).unwrap_or_default()
}

/// アプリのフォルダーにあたる頭の候補（浅い順）。
fn zip_heads(names: &[&str]) -> Vec<String> {
    let mut heads: Vec<String> = names
        .iter()
        .filter_map(|n| if *n == MARKER { Some(String::new()) } else { n.strip_suffix(&format!("/{MARKER}")).map(|h| format!("{h}/")) })
        .collect();
    heads.sort();
    heads.dedup();
    heads.sort_by_key(|h| (h.matches('/').count(), h.clone()));
    heads
}

/// 置き場・PC ごとの物で、版に入れない道か（→ その理由の見出し。入れてよければ空）。
fn not_payload(rel: &str) -> String {
    let low = rel.to_lowercase();
    let top = low.split('/').next().unwrap_or("");
    if NOT_PAYLOAD_DIRS.contains(&top) && low.contains('/') {
        return format!("{top}\\");
    }
    if NOT_PAYLOAD_FILES.contains(&low.as_str()) {
        rel.to_string()
    } else {
        String::new()
    }
}

/// ZIP の形で、意図しない置き方になりそうなところ。→ (警告の文の並び, 外す道の集まり)。
fn zip_warnings(names: &[&str], head: &str, rel: &BTreeMap<String, String>) -> (Vec<String>, Vec<String>) {
    let mut warns = Vec::new();
    let heads = zip_heads(names);
    let shown_head = if head.is_empty() { "ZIP の直下".to_string() } else { head.to_string() };
    if heads.len() > 1 {
        let shown: Vec<String> =
            heads.iter().take(4).map(|h| if h.is_empty() { "（ZIP の直下）".to_string() } else { h.clone() }).collect();
        warns.push(format!(
            "ZIP の中に DataRelay が {} つ入っています（{}{}）。いちばん浅い「{}」だけを使います。アプリのフォルダーや置き場をまるごと ZIP にしていないか確かめてください。",
            heads.len(),
            shown.join("・"),
            if heads.len() > 4 { "…" } else { "" },
            shown_head
        ));
    }
    if format!("/{}", head.to_lowercase()).contains(&format!("{VERSIONS}/")) {
        warns.push(format!(
            "DataRelay が ZIP の「{}」の下に入っています。置き場（versions のある場所）を ZIP にしていませんか。Release の DataRelay_v（版）.zip をそのまま選ぶのが確実です。",
            head.trim_end_matches('/')
        ));
    }
    let outside: Vec<&&str> = names.iter().filter(|n| !n.starts_with(head) && !n.ends_with('/')).collect();
    if !outside.is_empty() {
        let shown_dir =
            if head.trim_end_matches('/').is_empty() { "ZIP の直下".to_string() } else { head.trim_end_matches('/').to_string() };
        warns.push(format!(
            "DataRelay のフォルダー（{shown_dir}）の外にある {} ファイルは入れません（例: {}）。",
            outside.len(),
            outside[0]
        ));
    }
    let mut groups: BTreeMap<String, usize> = BTreeMap::new();
    let mut drop = Vec::new();
    for r in rel.keys() {
        let why = not_payload(r);
        if !why.is_empty() {
            drop.push(r.clone());
            *groups.entry(why).or_default() += 1;
        }
    }
    if !groups.is_empty() {
        let list: Vec<String> = groups.iter().map(|(k, v)| format!("{k}（{v}ファイル）")).collect();
        warns.push(format!(
            "置き場や各PCの物は版に入れません: {}。入れると置き場の中に置き場ができたり、写したPCの設定を上書きしたりします。",
            list.join("・")
        ));
    }
    (warns, drop)
}

/// ZIP の中の道（頭を外したもの）が版に入れてよい物か。危ない道（..・絶対・ドライブ）と SKIP は入れない。
fn payload_name(rel: &str) -> bool {
    let parts: Vec<&str> = rel.split('/').collect();
    if rel.is_empty() || rel.starts_with('/') || parts.iter().any(|p| p.is_empty() || *p == "..") || parts[0].contains(':') {
        return false;
    }
    !parts.iter().any(|p| SKIP.contains(p))
}

/// 道が属する入れ替えの項目（最上位の名前。config は 1 段下まで）。
fn payload_item(rel: &str) -> String {
    let parts: Vec<&str> = rel.split('/').collect();
    if parts[0].to_lowercase() == "config" && parts.len() >= 2 {
        return parts[..2].join("/");
    }
    parts[0].to_string()
}

struct Opened<'a> {
    zip: ZipView<'a>,
    /// 頭を外した道 → ZIP の名前
    rel: BTreeMap<String, String>,
    version: String,
    warns: Vec<String>,
}

/// ZIP を検める。→ 中身か、断る理由。
fn open_zip(blob: &[u8]) -> Result<Opened<'_>, String> {
    const BROKEN: &str = "ZIP として読めません（壊れているか、ZIP ではないファイルです）";
    let zip = ZipView::open(blob).map_err(|_| BROKEN)?;
    let names: Vec<String> = zip.names().iter().map(|s| s.to_string()).collect();
    let names_ref: Vec<&str> = names.iter().map(String::as_str).collect();
    let heads = zip_heads(&names_ref);
    let Some(head) = heads.first().cloned() else {
        return Err("DataRelay の ZIP ではありません（lib/navi_version.py が入っていません）。".into());
    };
    let mut rel: BTreeMap<String, String> =
        names.iter().filter(|n| n.starts_with(&head) && !n.ends_with('/')).map(|n| (n[head.len()..].to_string(), n.clone())).collect();
    let (warns, drop) = zip_warnings(&names_ref, &head, &rel);
    for d in &drop {
        rel.remove(d);
    }
    let lack: Vec<&str> = REQUIRED.iter().copied().filter(|r| !rel.contains_key(*r)).collect();
    let version = if lack.is_empty() {
        let bytes = zip.read(&rel[MARKER], PART_MAX).ok().flatten().ok_or(BROKEN)?;
        version_in(&String::from_utf8_lossy(&bytes))
    } else {
        String::new()
    };
    if !lack.is_empty() {
        return Err(format!("欠かせない物が入っていません: {}", lack.join("・")));
    }
    if !crate::paths::safe_version(&version) {
        return Err(format!("版を読めません（APP_VERSION）: {}", pyish::repr_str(&version)));
    }
    rel.retain(|r, _| payload_name(r));
    Ok(Opened { zip, rel, version, warns })
}

fn read_blob(path: &str) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|e| format!("ZIP を読めません: {path}（{e}）"))
}

pub(crate) fn base_dir(core: &Core) -> R<String> {
    let cfg = config::read(core)?;
    let (base, _) = defaults::where_of(core, &cfg)?;
    Ok(crate::paths::py_path(&crate::paths::release_root(Path::new(&base)).to_string_lossy()))
}

fn path_of(data: &Map<String, Value>) -> R<String> {
    Ok(pyish::strip(&defaults::text_of(data.get("path"))?).to_string())
}

/// POST /api/release/inspect
pub(crate) fn post_inspect(core: &Core, ask: &Ask, _: &[String]) -> Reply {
    inspect(core, ask).unwrap_or_else(|_| Reply::pass())
}

fn inspect(core: &Core, ask: &Ask) -> R<Reply> {
    let data = crate::writer::body_object(ask, false)?;
    let path = path_of(&data)?;
    if path.is_empty() {
        return Ok(Reply::error(400, "ZIP が選ばれていません"));
    }
    let base = base_dir(core)?;
    let blob = match read_blob(&path) {
        Ok(b) => b,
        Err(why) => return Ok(Reply::json(200, &json!({"ok": false, "error": why}))),
    };
    let out = match open_zip(&blob) {
        Err(why) => json!({"ok": false, "error": why}),
        Ok(o) => {
            let size: usize = o.rel.values().map(|n| o.zip.size(n).unwrap_or(0)).sum();
            let dest = crate::paths::join(&crate::paths::join(&base, VERSIONS), &o.version);
            let exists = Path::new(&dest).exists();
            let mut m = json!({"ok": !exists, "version": o.version, "dest": dest, "versionsDir": crate::paths::join(&base, VERSIONS),
                "files": o.rel.len(), "bytes": size, "warnings": o.warns, "exists": exists});
            if exists {
                m["error"] = json!(format!("版 {} はもう置いてあります（{dest}）。版を上げた ZIP を選んでください。", o.version));
            }
            m
        }
    };
    core.log(&format!(
        "RELEASE_INSPECT zip={path} version={} ok={} warnings={}",
        out.get("version").map_or("None".to_string(), pyish::py_str),
        pyish::py_str(&out["ok"]),
        out.get("warnings").and_then(Value::as_array).map_or(0, Vec::len)
    ));
    Ok(Reply::json(200, &out))
}

/// 置いている最中に終わった書きかけ（versions/.<版>.<pid>.tmp）を片付ける。`older` 秒より古い物だけ。
pub(crate) fn sweep_partial(base: &str) {
    let root = Path::new(base).join(VERSIONS);
    let Ok(rd) = std::fs::read_dir(&root) else { return };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if !(e.path().is_dir() && name.starts_with('.') && name.ends_with(".tmp")) {
            continue;
        }
        let old = e
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|d| d >= Duration::from_secs(STALE_SEC));
        if old {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

/// 版を置く（publish_zip）。→ 答え（ok・error など）。ZIP として読めない物は、断る理由を返す。
fn publish_zip(blob: &[u8], source: &str, base: &str, uid: &str, placed_at: &str) -> R<Value> {
    set_progress(&[("stage", json!("check"))]);
    sweep_partial(base);
    let opened = match open_zip(blob) {
        Err(why) => return Ok(json!({"ok": false, "error": why})),
        Ok(o) => o,
    };
    let dest = Path::new(base).join(VERSIONS).join(&opened.version);
    if dest.exists() {
        return Ok(
            json!({"ok": false, "error": format!("版 {} はもう置いてあります。版を上げた ZIP を選んでください。", opened.version), "version": opened.version}),
        );
    }
    let total = opened.rel.len();
    let total_bytes: usize = opened.rel.values().map(|n| opened.zip.size(n).unwrap_or(0)).sum();
    set_progress(&[
        ("stage", json!("copy")),
        ("version", json!(opened.version)),
        ("done", json!(0)),
        ("total", json!(total)),
        ("bytes", json!(0)),
        ("totalBytes", json!(total_bytes)),
    ]);
    let tmp = Path::new(base).join(VERSIONS).join(format!(".{}.{}.tmp", opened.version, std::process::id()));
    let run = || -> std::io::Result<Value> {
        let _ = std::fs::remove_dir_all(&tmp);
        let mut files: Vec<Value> = Vec::new();
        let mut done_bytes = 0usize;
        for (i, (r, n)) in opened.rel.iter().enumerate() {
            let target = tmp.join(r);
            if let Some(up) = target.parent() {
                std::fs::create_dir_all(up)?;
            }
            let bytes = opened.zip.read(n, PART_MAX).ok().flatten().ok_or_else(|| std::io::Error::other("ZIP の部品を読めません"))?;
            std::fs::write(&target, &bytes)?;
            let sha: String = Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
            done_bytes += bytes.len();
            files.push(json!({"path": r, "size": bytes.len(), "sha256": sha}));
            set_progress(&[
                ("stage", json!("copy")),
                ("done", json!(i + 1)),
                ("total", json!(total)),
                ("bytes", json!(done_bytes)),
                ("totalBytes", json!(total_bytes)),
            ]);
        }
        set_progress(&[("stage", json!("finish"))]);
        let mut payload: Vec<String> = files.iter().map(|f| payload_item(f["path"].as_str().unwrap_or(""))).collect();
        payload.sort();
        payload.dedup();
        let bytes: usize = files.iter().map(|f| f["size"].as_u64().unwrap_or(0) as usize).sum();
        let man = json!({"version": opened.version, "payload": payload, "files": files, "bytes": bytes,
            "placedAt": placed_at,
            "placedBy": if uid.is_empty() { defaultswrite::who().0 } else { uid.to_string() }, "source": source});
        std::fs::write(tmp.join(MANIFEST), crate::masters::dumps_indent1(&man))?;
        std::fs::rename(&tmp, &dest)?;
        Ok(
            json!({"ok": true, "version": opened.version, "files": man["files"].as_array().map_or(0, Vec::len), "bytes": bytes, "warnings": opened.warns,
            "dest": crate::paths::py_path(&dest.to_string_lossy())}),
        )
    };
    Ok(match run() {
        Ok(v) => v,
        Err(e) => {
            let _ = std::fs::remove_dir_all(&tmp);
            json!({"ok": false, "error": format!("置き場へ書けません（{base}）: {e}")})
        }
    })
}

/// POST /api/release/publish
pub(crate) fn post_publish(core: &Core, ask: &Ask, _: &[String]) -> Reply {
    publish(core, ask).unwrap_or_else(|_| Reply::pass())
}

fn publish(core: &Core, ask: &Ask) -> R<Reply> {
    let data = crate::writer::body_object(ask, false)?;
    let path = path_of(&data)?;
    if path.is_empty() {
        return Ok(Reply::error(400, "ZIP が選ばれていません"));
    }
    if publishing() || crate::releasepub::python_publishing(core) {
        return Ok(Reply::json(
            409,
            &json!({"ok": false, "busy": true, "error": "いま別の版を置いています。置き終わってから選んでください。"}),
        ));
    }
    if !Path::new(&path).is_file() {
        return Ok(Reply::json(400, &json!({"ok": false, "error": format!("ZIP が見つかりません: {path}")})));
    }
    let base = base_dir(core)?;
    // 断る理由が付く ZIP は、そのまま始めて失敗として締める
    let blob = match read_blob(&path) {
        Ok(b) => b,
        Err(why) => return Ok(Reply::json(400, &json!({"ok": false, "error": why}))),
    };
    let uid = defaultswrite::who().0;
    let placed_at = core.now().format("%Y-%m-%d %H:%M").to_string();
    {
        let mut g = PROGRESS.lock().unwrap_or_else(|e| e.into_inner());
        let mut m = Map::new();
        m.insert("state".into(), json!("running"));
        m.insert("stage".into(), json!("check"));
        m.insert("source".into(), json!(path));
        m.insert("startedAt".into(), json!(now_epoch()));
        *g = Some(m);
    }
    core.log(&format!("RELEASE_PUBLISH_START zip={path} dir={base}"));
    let (p2, b2) = (path.clone(), base.clone());
    std::thread::spawn(move || {
        let out = publish_zip(&blob, &p2, &b2, &uid, &placed_at).unwrap_or_else(|_| json!({"ok": false, "error": "版を置けませんでした"}));
        let ok = out.get("ok").is_some_and(pyish::truthy);
        set_progress(&[
            ("state", json!(if ok { "done" } else { "failed" })),
            ("endedAt", json!(now_epoch())),
            ("error", json!(out.get("error").cloned().unwrap_or_else(|| json!("")))),
            ("result", out),
        ]);
    });
    Ok(Reply::json(200, &json!({"ok": true})))
}

/// Python が置いている最中か（口があれば聞く）。
pub(crate) fn python_publishing(core: &Core) -> bool {
    core.ask_peer("GET", "/api/release/progress")
        .and_then(|v| v.get("state").and_then(Value::as_str).map(|s| s == "running"))
        .unwrap_or(false)
}

/// GET /api/release/progress … Rust の側で置いた物があればその進み具合。無ければ Python が答える（Python が置いた物はあちらにある）。
pub(crate) fn get_progress(core: &Core, _: &Ask, _: &[String]) -> Reply {
    let Some(mut p) = progress() else { return Reply::pass() };
    if matches!(p.get("state").and_then(Value::as_str), Some("done" | "failed")) && p.contains_key("endedAt") && !p.contains_key("logged") {
        let r = p.get("result").cloned().unwrap_or(Value::Null);
        core.log(&format!(
            "RELEASE_PUBLISH_END state={} version={} files={} error={}",
            pyish::py_str(&p["state"]),
            r.get("version").map_or("None".to_string(), pyish::py_str),
            r.get("files").map_or("None".to_string(), pyish::py_str),
            p.get("error").map(pyish::py_str).unwrap_or_default()
        ));
        // 答えには入れない（Python も、印を付ける前に写した物を返す。次に読んだとき入っている）
        set_progress(&[("logged", json!(true))]);
    }
    p.insert("ok".into(), json!(true));
    Reply::json(200, &Value::Object(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_publish_is_refused_while_one_runs() {
        set_progress(&[("state", json!("running"))]);
        let core = Core::new();
        let ask = Ask {
            method: "POST",
            path: "/api/release/publish",
            query: "",
            headers: vec![("Content-Type".into(), "application/json".into())],
            body: br#"{"path": "/x.zip"}"#,
        };
        let r = post_publish(&core, &ask, &[]);
        assert_eq!(r.status, 409);
        let v: Value = serde_json::from_slice(&r.body).unwrap();
        assert_eq!((v["ok"].clone(), v["busy"].clone()), (json!(false), json!(true)));
        assert!(publishing());
        *PROGRESS.lock().unwrap() = None;
        assert!(!publishing());
    }

    #[test]
    fn version_is_read_from_the_marker_file() {
        assert_eq!(version_in("APP_VERSION='2.109.0'; APP_VERSION_TITLE='x'\n"), "2.109.0");
        assert_eq!(version_in("# c\nAPP_VERSION = \"1.0-rc1\"\n"), "1.0-rc1");
        assert_eq!(version_in("  APP_VERSION='1.0'"), "", "行の先頭から");
        assert_eq!(version_in("APP_VERSION='abc'"), "");
    }
}
