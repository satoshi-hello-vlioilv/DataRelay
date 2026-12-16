//! 配る版を決める・置いた版を消す 2 つのルート（lib/navi_web.py の release_set・release_remove_version。lib/navi_release.py の set_release・remove_version）。
//!   POST /api/release/set            … 配る版を決める（前の版へ戻すのも同じ）。配る入口と新しい PC へ渡す設定も置く
//!   POST /api/release/remove-version … 置いた版を消す（配る版は消せない）
//!
//!   POST /api/release/dir … 置き場を変える。dry なら変える前の確かめ（画面が入力のたびに聞く。書かない）
//!
//! `POST /api/release/dir` の保存（dry でないとき）は、中身（Python）が居るあいだは Python が答える（Python のメモリにある「相対パスの基準」
//! navi_paths.PLACE_ROOT を書き換えるため）。Python が居なければ、Rust が設定へ書き、窓の読む控え（config\update.json）へ写す
//! （Rust は相対パスの基準の置き場を毎回この控えから決めるので、別に持つ基準は無い）。
//! 配る版を決めたあとの「配る版を読み直す」は releasewatch.rs。

use crate::config::Pass;
use crate::http::{Ask, Reply};
use crate::releasepub::base_dir;
use crate::routes::Core;
use crate::{defaults, defaultswrite, masters, paths, pyish};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

type R<T> = Result<T, Pass>;

const RELEASE: &str = "release.json";
const MANIFEST: &str = "manifest.json";
const VERSIONS: &str = "versions";
const FLEET: &str = "fleet";
const ENTRY_EXE: &str = "DataRelay.exe";
const SEED: &str = "install.json";

/// `str(data.get('version') or '').strip()`。
fn version_of(data: &Map<String, Value>) -> R<String> {
    Ok(pyish::strip(&defaults::text_of(data.get("version"))?).to_string())
}

/// 配る版（release.json）。決めていなければ None（navi_release.release）。
fn release(base: &Path) -> Option<Map<String, Value>> {
    match paths::read_json(&base.join(RELEASE)) {
        Value::Object(m) if m.get("version").is_some_and(pyish::truthy) => Some(m),
        _ => None,
    }
}

/// 置いてある版の名前（manifest の無いフォルダー・書きかけは数えない）（navi_release.versions）。
fn placed_versions(base: &Path) -> Vec<String> {
    let Ok(rd) = std::fs::read_dir(base.join(VERSIONS)) else { return Vec::new() };
    let mut out = Vec::new();
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || !e.path().is_dir() {
            continue;
        }
        if let Value::Object(m) = paths::read_json(&e.path().join(MANIFEST)) {
            if m.get("version").and_then(Value::as_str) == Some(name.as_str()) {
                out.push(name);
            }
        }
    }
    out
}

/// OSError の文（Python の str(e)）。Linux は `[Errno N] <strerror>: '道'`、Windows は `[WinError N] <システムの文>: '道'`。
/// システムの文は Rust の Display から「 (os error N)」を外し、終わりの空白と点を落として取る（Python も FormatMessage の終わりの改行と点を落とす）。
pub(crate) fn os_text(e: &std::io::Error, path: &Path) -> String {
    let shown = pyish::repr_str(&path.to_string_lossy());
    let Some(code) = e.raw_os_error() else { return e.to_string() };
    let full = e.to_string();
    let msg = full.rsplit_once(" (os error ").map_or(full.as_str(), |(m, _)| m).trim_end_matches(|c: char| c.is_whitespace() || c == '.');
    if cfg!(windows) {
        format!("[WinError {code}] {msg}: {shown}")
    } else {
        format!("[Errno {code}] {msg}: {shown}")
    }
}

fn sha256_of(p: &Path) -> std::io::Result<String> {
    Ok(format!("{:x}", Sha256::digest(std::fs::read(p)?)))
}

/// 途中のファイルへ書いてから名前を替える（navi_release._write_text）。
pub(crate) fn write_text(target: &Path, text: &[u8]) -> std::io::Result<()> {
    if let Some(up) = target.parent() {
        std::fs::create_dir_all(up)?;
    }
    let name = target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let tmp = target.with_file_name(format!("{name}.{}.tmp", std::process::id()));
    let r = std::fs::write(&tmp, text).and_then(|_| std::fs::rename(&tmp, target));
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r
}

/// 配る入口（置き場の直下の DataRelay.exe）をその版の exe にする。→ 置けなかった理由（置けたら空）（navi_release.place_entry）。
fn place_entry(version: &str, base: &Path) -> String {
    let src = base.join(VERSIONS).join(version).join(ENTRY_EXE);
    let dst = base.join(ENTRY_EXE);
    let attempt = || -> Result<(), (std::io::Error, PathBuf)> {
        if let Ok(dm) = std::fs::metadata(&dst) {
            if dm.is_file() {
                let sm = std::fs::metadata(&src).map_err(|e| (e, src.clone()))?;
                if dm.len() == sm.len() && sha256_of(&dst).ok() == sha256_of(&src).ok() && sha256_of(&dst).is_ok() {
                    return Ok(());
                }
            }
        }
        let tmp = dst.with_file_name(format!("{ENTRY_EXE}.{}.tmp", std::process::id()));
        std::fs::copy(&src, &tmp).map_err(|e| (e, src.clone()))?;
        std::fs::rename(&tmp, &dst).map_err(|e| (e, dst.clone()))
    };
    match attempt() {
        Ok(()) => String::new(),
        Err((e, at)) => format!(
            "配る入口（{}）を置き換えられませんでした: {}。どこかのPCが入口から開いている最中かもしれません。少しおいて、もう一度「この版を配る」を押してください。",
            paths::py_path(&dst.to_string_lossy()),
            os_text(&e, &at)
        ),
    }
}

/// 新しい PC へ渡す最初の設定（置き場の install.json）を書く。データの基準は渡さない（空の設定）。→ 書けなかった理由（navi_release.place_seed）。
fn place_seed(base: &Path) -> String {
    let target = base.join(SEED);
    match write_text(&target, &masters::dumps_indent1(&json!({}))) {
        Ok(()) => String::new(),
        Err(e) => {
            format!("新しいPCへ渡す設定を書けませんでした（{}）: {}", paths::py_path(&target.to_string_lossy()), os_text(&e, &target))
        }
    }
}

/// POST /api/release/set
pub(crate) fn post_set(core: &Core, ask: &Ask, _: &[String]) -> Reply {
    set(core, ask).unwrap_or_else(|_| Reply::pass())
}

fn set(core: &Core, ask: &Ask) -> R<Reply> {
    let data = crate::writer::body_object(ask, false)?;
    let version = version_of(&data)?;
    if !paths::safe_version(&version) {
        return Ok(Reply::json(400, &json!({"ok": false, "error": format!("版の字が正しくありません: {}", pyish::repr_str(&version))})));
    }
    let base_s = base_dir(core)?;
    let base = Path::new(&base_s);
    let out = if !placed_versions(base).contains(&version) {
        json!({"ok": false, "error": format!("版 {version} は置き場にありません。先に ZIP から置いてください。")})
    } else {
        let previous = release(base).and_then(|m| m.get("version").cloned()).unwrap_or_else(|| json!(""));
        let doc = json!({"version": version, "setAt": core.now().format("%Y-%m-%d %H:%M").to_string(),
                         "setBy": defaultswrite::who().0, "previous": previous});
        if let Err(e) = write_text(&base.join(RELEASE), &masters::dumps_indent1(&doc)) {
            let target = base.join(RELEASE);
            let msg = format!("配る版を書けません（{}）: {}", paths::py_path(&base_s), os_text(&e, &target));
            return Ok(finish(core, &version, &json!({"ok": false, "error": msg})));
        }
        let notes: Vec<Value> =
            [place_entry(&version, base), place_seed(base)].into_iter().filter(|x| !x.is_empty()).map(Value::from).collect();
        let mut m = Map::new();
        m.insert("ok".into(), json!(true));
        if let Value::Object(d) = doc {
            m.extend(d);
        }
        m.insert("notes".into(), Value::Array(notes));
        Value::Object(m)
    };
    Ok(finish(core, &version, &out))
}

/// 記録・読み直し・答え（release_set の後ろ半分）。
fn finish(core: &Core, version: &str, out: &Value) -> Reply {
    let ok = out.get("ok").is_some_and(pyish::truthy);
    let tail = match out.get("notes") {
        Some(n) if pyish::truthy(n) => pyish::py_str(n),
        _ => out.get("error").map_or("None".to_string(), pyish::py_str),
    };
    core.log(&format!(
        "RELEASE_SET version={version} previous={} ok={} notes={tail}",
        out.get("previous").map_or("None".to_string(), pyish::py_str),
        pyish::py_str(&json!(ok))
    ));
    if ok {
        // 配る版を読み直す（「最後に読んだ配る版」を新しくする）。実行役が Rust でなければ、Watch は Python が持つ
        if crate::releasewatch::check(core).is_err() {
            let _ = core.ask_peer("POST", "/api/release/check");
        }
    }
    Reply::json(if ok { 200 } else { 400 }, out)
}

/// 版の名乗り（fleet\*.json）のうち、この版で動いている PC。名乗りの新しい順（navi_release.fleet の pc）。
fn pcs_on(base: &Path, version: &str) -> R<Vec<Value>> {
    let Ok(rd) = std::fs::read_dir(base.join(FLEET)) else { return Ok(Vec::new()) };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
    let mut names: Vec<PathBuf> =
        rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json") && p.is_file()).collect();
    names.sort();
    let mut rows: Vec<(i64, Value)> = Vec::new();
    for p in names {
        let Value::Object(d) = paths::read_json(&p) else { continue };
        if !d.get("version").is_some_and(pyish::truthy) {
            continue;
        }
        // epoch が整数・無い・空のとき以外は、Python の読み方（int(...)）が決まらないので回す
        let epoch = match d.get("epoch") {
            None | Some(Value::Null) | Some(Value::Bool(false)) => 0,
            Some(Value::Number(n)) if n.is_i64() => n.as_i64().unwrap_or(0),
            _ => return Err(Pass),
        };
        let age = ((now as i64) - epoch).max(0);
        if d.get("version").and_then(Value::as_str) == Some(version) {
            rows.push((age, d.get("pc").cloned().unwrap_or_else(|| json!(""))));
        }
    }
    rows.sort_by_key(|r| r.0);
    Ok(rows.into_iter().map(|r| r.1).collect())
}

/// POST /api/release/remove-version
/// POST /api/release/dir。確かめ（dry）は常に答える。保存は、中身（Python）が居ないときだけ答える
/// （Python が居るあいだは、Python のメモリにある相対パスの基準 navi_paths.PLACE_ROOT を書き換えるので Python が答える）。
pub(crate) fn post_dir(core: &Core, ask: &Ask, _: &[String]) -> Reply {
    dir_answer(core, ask).unwrap_or_else(|_| Reply::pass())
}

/// 置き場の入力の見せ方（value・note・実際の置き場・versions の場所）。
struct DirView {
    value: String,
    note: String,
    effective: String,
    versions: String,
}

impl DirView {
    fn json(&self) -> Map<String, Value> {
        let mut m = Map::new();
        m.insert("value".into(), json!(self.value));
        m.insert("note".into(), json!(self.note));
        m.insert("dir".into(), json!(self.effective));
        m.insert("versionsDir".into(), json!(self.versions));
        m
    }
}

fn dir_view(program: &Path, data: &Map<String, Value>) -> R<DirView> {
    let raw = pyish::strip(&defaults::text_of(data.get("value"))?).to_string();
    // versions そのもの・versions\<版> を選んでも、versions が直下に並ぶ場所へ直す
    let (value, note) = if raw.is_empty() {
        (String::new(), String::new())
    } else {
        let given = PathBuf::from(paths::py_path(&paths::expand(&raw)));
        let root = paths::release_root(&given);
        (paths::portable(&paths::py_path(&root.to_string_lossy()), None), paths::release_root_note(&given))
    };
    let effective = if value.is_empty() {
        paths::py_path(&paths::update_dir_with(program, Some("")).0.to_string_lossy())
    } else {
        paths::py_path(&paths::expand(&value))
    };
    let versions = paths::py_path(&Path::new(&effective).join(VERSIONS).to_string_lossy());
    Ok(DirView { value, note, effective, versions })
}

fn dir_answer(core: &Core, ask: &Ask) -> R<Reply> {
    let data = crate::writer::body_object(ask, false)?;
    let dry = data.get("dry").is_some_and(pyish::truthy);
    if !dry && core.peer_alive() {
        return Err(Pass);
    }
    let program = core.program_root().ok_or(Pass)?;
    let view = dir_view(program, &data)?;
    let mut out = Map::new();
    if dry {
        // 保存する前に見せる（画面が入力のたびに聞く）。届くかどうかも添える
        let (ok, why) = crate::release::reachable(&view.effective, 1.5);
        out.insert("ok".into(), json!(true));
        out.insert("dry".into(), json!(true));
        out.insert("reachable".into(), json!(ok));
        out.insert("why".into(), json!(why));
        out.extend(view.json());
        return Ok(Reply::json(200, &Value::Object(out)));
    }
    if !view.value.is_empty() {
        let (ok, why) = crate::release::reachable(&view.effective, DIR_REACH_SEC);
        if !ok {
            return Ok(Reply::json(400, &json!({"ok": false, "error": why})));
        }
    }
    // 設定を読んで、同じ値なら書かない（Python の `str(c.get('update_dir') or '') == value`）
    let mut cfg = crate::config::read(core)?;
    let current = match cfg.get("update_dir") {
        Some(v) if pyish::truthy(v) => pyish::py_str(v),
        _ => String::new(),
    };
    out.insert("ok".into(), json!(true));
    if current == view.value {
        out.insert("changed".into(), json!(false));
        out.extend(view.json());
        return Ok(Reply::json(200, &Value::Object(out)));
    }
    cfg.insert("update_dir".into(), json!(view.value));
    let rev = match crate::writer::save(core, &cfg, None, true)? {
        crate::writer::Saved::Ok(rev) => rev,
        crate::writer::Saved::Conflict(_) => return Err(Pass),
    };
    crate::writer::flush_soon(core, "config-save");
    // 窓の読む控え（config\update.json）へ写す。相対パスの基準（置き場）は、Rust は毎回この控えから決めるので、これで新しい置き場になる
    crate::releasewatch::remember(program, &view.value);
    core.log(&format!("RELEASE_DIR value={} note={}", if view.value.is_empty() { "(既定)" } else { &view.value }, view.note));
    out.insert("changed".into(), json!(true));
    out.insert("settings_revision".into(), json!(rev));
    out.extend(view.json());
    Ok(Reply::json(200, &Value::Object(out)))
}

/// 置き場に届くかを待つ長さ（navi_release.REACH_SEC）。
const DIR_REACH_SEC: f64 = 3.0;

pub(crate) fn post_remove(core: &Core, ask: &Ask, _: &[String]) -> Reply {
    remove(core, ask).unwrap_or_else(|_| Reply::pass())
}

fn remove(core: &Core, ask: &Ask) -> R<Reply> {
    let data = crate::writer::body_object(ask, false)?;
    let version = version_of(&data)?;
    let base_s = base_dir(core)?;
    let base = Path::new(&base_s);
    let out = remove_version(&version, base)?;
    let ok = out.get("ok").is_some_and(pyish::truthy);
    core.log(&format!(
        "RELEASE_REMOVE version={version} ok={} pcs={} error={}",
        pyish::py_str(&json!(ok)),
        out.get("pcs").map_or("None".to_string(), pyish::py_str),
        out.get("error").map(pyish::py_str).unwrap_or_default()
    ));
    Ok(Reply::json(if ok { 200 } else { 400 }, &out))
}

fn remove_version(version: &str, base: &Path) -> R<Value> {
    let fail = |m: String| Ok(json!({"ok": false, "error": m}));
    if !paths::safe_version(version) {
        return fail(format!("版の字が正しくありません: {}", pyish::repr_str(version)));
    }
    if release(base).and_then(|m| m.get("version").and_then(Value::as_str).map(str::to_string)).as_deref() == Some(version) {
        return fail(format!("版 {version} はいま配っている版なので消せません。先に別の版を配ってください。"));
    }
    let dest = base.join(VERSIONS).join(version);
    if !dest.is_dir() {
        return fail(format!("版 {version} は置き場にありません。"));
    }
    let pcs = pcs_on(base, version)?;
    let trash = base.join(VERSIONS).join(format!(".{version}.{}.del", std::process::id()));
    let gone = std::fs::rename(&dest, &trash).and_then(|_| std::fs::remove_dir_all(&trash));
    if let Err(e) = gone {
        return fail(format!("版 {version} を消せません（どこかのPCが開いているかもしれません）: {}", os_text(&e, &dest)));
    }
    Ok(json!({"ok": true, "version": version, "pcs": pcs}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    type Calls = Arc<Mutex<Vec<(String, String)>>>;

    fn core_with_calls() -> (Core, Calls) {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let c2 = calls.clone();
        let core = Core::new();
        core.set_peer(Box::new(move |m, p, _| {
            c2.lock().unwrap().push((m.to_string(), p.to_string()));
            None
        }));
        (core, calls)
    }

    #[test]
    fn a_successful_set_asks_python_to_read_the_release_again() {
        let (core, calls) = core_with_calls();
        let r = finish(&core, "1.0.0", &json!({"ok": true, "version": "1.0.0", "notes": []}));
        assert_eq!(r.status, 200);
        assert_eq!(*calls.lock().unwrap(), vec![("POST".to_string(), "/api/release/check".to_string())]);
    }

    #[test]
    fn os_error_text_reads_like_pythons() {
        let e = std::io::Error::from_raw_os_error(if cfg!(windows) { 2 } else { 13 });
        let t = os_text(&e, Path::new("a'b"));
        assert!(t.starts_with(if cfg!(windows) { "[WinError 2] " } else { "[Errno 13] Permission denied: " }), "{t}");
        assert!(t.ends_with(": \"a'b\""), "道は repr（引用符を含むときは二重引用符）: {t}");
        assert!(!t.contains("os error"), "{t}");
        assert_eq!(os_text(&std::io::Error::other("x"), Path::new("p")), "x");
    }

    #[test]
    fn a_failed_set_does_not_ask() {
        let (core, calls) = core_with_calls();
        let r = finish(&core, "1.0.0", &json!({"ok": false, "error": "x"}));
        assert_eq!(r.status, 400);
        assert!(calls.lock().unwrap().is_empty());
    }
}

#[cfg(test)]
mod peer_tests {
    use super::*;

    /// 保存（dry でない）は、中身（Python）が居るあいだは Python が答える。確かめ（dry）は居ても Rust が答える。
    #[test]
    fn save_goes_to_python_while_it_is_alive() {
        let dir = std::env::temp_dir().join(format!("dr-dirsave-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("config")).unwrap();
        let core = Core::with_program(&dir);
        core.set_peer_alive(Box::new(|| true));
        let ask = |body: &'static [u8]| Ask {
            method: "POST",
            path: "/api/release/dir",
            query: "",
            headers: vec![("Content-Type".into(), "application/json".into())],
            body,
        };
        assert!(core.handle(&ask(br#"{"value": ""}"#)).is_none(), "Python が居れば保存は回す");
        let dry = core.handle(&ask(br#"{"value": "", "dry": true}"#));
        assert!(dry.is_some_and(|r| r.status == 200), "確かめは常に Rust が答える");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
