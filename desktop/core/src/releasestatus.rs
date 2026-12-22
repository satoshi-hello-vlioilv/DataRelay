//! 画面「配布と更新」の全部（lib/navi_web.py の release_status。lib/navi_release.py の status）。
//!   GET /api/release/status … 置き場・配る版・置いてある版・入口・各 PC の版・開き直してよいか・起動アイコンを聞くか・置いている最中の進み具合
//!
//! 置き場に届かなければ 3 秒で打ち切る。置き場が読めるときは、置いている最中に終わった古い書きかけも片付ける（Python と同じ）。
//! 進み具合は、Rust で置いた物があればそれ、無ければ中身（Python）が持つ物を口で聞く。口が無ければ「何も置いていない」。
//! 配る版を読み直す状態（Watch）は releasewatch.rs が持つ（brief・check）。

use crate::config::{self, Pass};
use crate::http::{Ask, Reply};
use crate::routes::Core;
use crate::{paths, pyish, release, releasepub, restart, shortcut};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

type R<T> = Result<T, Pass>;

const VERSIONS: &str = "versions";
const MANIFEST: &str = "manifest.json";
const ENTRY_EXE: &str = "DataRelay.exe";
const REACH_SEC: f64 = 3.0;
/// 各 PC の名乗りが古いとみなすまでの長さ（画面で薄く出す）。
const FLEET_STALE_SEC: i64 = 7 * 86400;

/// 版を数として比べる鍵（1.10.0 > 1.9.0）。数でない欠片は 0。数は桁の多さ→字の順で比べる（桁あふれしない）。
pub(crate) fn version_key(v: &str) -> Vec<(usize, String)> {
    v.split(['.', '-'])
        .map(|x| {
            if !x.is_empty() && x.chars().all(|c| c.is_ascii_digit()) {
                let t = x.trim_start_matches('0');
                (t.len(), t.to_string())
            } else {
                (0, String::new())
            }
        })
        .collect()
}

/// Path(s).name（Windows は両方の区切り、それ以外は `/` だけ）。
fn path_name(s: &str) -> String {
    let seps: &[char] = if cfg!(windows) { &['\\', '/'] } else { &['/'] };
    let t = s.trim_end_matches(seps);
    let name = t.rsplit(seps).next().unwrap_or("");
    if cfg!(windows) && name.len() == 2 && name.ends_with(':') && t.len() == 2 {
        return String::new();
    }
    name.to_string()
}

fn read_obj(p: &Path) -> Option<Map<String, Value>> {
    match paths::read_json(p) {
        Value::Object(m) if !m.is_empty() => Some(m),
        _ => None,
    }
}

/// 配る版（release.json）。決めていなければ None（navi_release.release）。
pub(crate) fn release_of(base: &Path) -> Option<Map<String, Value>> {
    read_obj(&base.join("release.json")).filter(|m| m.get("version").is_some_and(pyish::truthy))
}

/// `len(x or [])`。数・真偽（truthy）は Python が落ちるので回す。
fn len_of(v: Option<&Value>) -> R<usize> {
    match v {
        None | Some(Value::Null) => Ok(0),
        Some(x) if !pyish::truthy(x) => Ok(0),
        Some(Value::Array(a)) => Ok(a.len()),
        Some(Value::String(s)) => Ok(s.chars().count()),
        Some(Value::Object(m)) => Ok(m.len()),
        _ => Err(Pass),
    }
}

/// 置いてある版（新しい順）。manifest の無いフォルダー（書きかけ・手で置いた物）は数えない（navi_release.versions）。
fn versions(base: &Path) -> R<Vec<Value>> {
    let Ok(rd) = std::fs::read_dir(base.join(VERSIONS)) else { return Ok(Vec::new()) };
    let mut rows: Vec<(String, Value)> = Vec::new();
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || !e.path().is_dir() {
            continue;
        }
        let Some(m) = read_obj(&e.path().join(MANIFEST)) else { continue };
        if m.get("version").and_then(Value::as_str) != Some(name.as_str()) {
            continue;
        }
        let source = path_name(&pyish::text_or_empty(m.get("source")));
        rows.push((
            name.clone(),
            json!({"version": name, "placedAt": m.get("placedAt").cloned().unwrap_or(json!("")), "placedBy": m.get("placedBy").cloned().unwrap_or(json!("")),
                   "source": source, "files": len_of(m.get("files"))?, "bytes": m.get("bytes").cloned().unwrap_or(json!(0))}),
        ));
    }
    rows.sort_by(|a, b| a.0.cmp(&b.0));
    rows.sort_by_key(|r| std::cmp::Reverse(version_key(&r.0)));
    Ok(rows.into_iter().map(|r| r.1).collect())
}

/// 置いてある版の名前（manifest の無いフォルダー・書きかけは数えない）。
pub(crate) fn placed_versions(base: &Path) -> Vec<String> {
    let Ok(rd) = std::fs::read_dir(base.join(VERSIONS)) else { return Vec::new() };
    let placed = |e: &std::fs::DirEntry, name: &str| {
        !name.starts_with('.') && read_obj(&e.path().join(MANIFEST)).is_some_and(|m| m.get("version").and_then(Value::as_str) == Some(name))
    };
    rd.flatten().map(|e| (e.file_name().to_string_lossy().into_owned(), e)).filter(|(n, e)| placed(e, n)).map(|(n, _)| n).collect()
}

/// 版のフォルダーの中に紛れた版（versions\<版>\versions\<別の版>）（navi_release.nested_versions）。
fn nested_versions(base: &Path) -> Vec<Value> {
    let Ok(outer) = std::fs::read_dir(base.join(VERSIONS)) else { return Vec::new() };
    let mut out: Vec<(String, String)> = Vec::new();
    let dirs: Vec<PathBuf> =
        outer.flatten().filter(|e| e.path().is_dir() && !e.file_name().to_string_lossy().starts_with('.')).map(|e| e.path()).collect();
    for d in dirs {
        let Ok(inner) = std::fs::read_dir(d.join(VERSIONS)) else { continue };
        for x in inner.flatten() {
            let name = x.file_name().to_string_lossy().into_owned();
            if x.path().is_dir() && !name.starts_with('.') && paths::safe_version(&name) {
                out.push((name, paths::py_path(&x.path().to_string_lossy())));
            }
        }
    }
    out.sort_by(|a, b| a.1.cmp(&b.1));
    out.sort_by_key(|r| std::cmp::Reverse(version_key(&r.0)));
    out.into_iter().map(|(v, p)| json!({"version": v, "path": p})).collect()
}

/// 新しい PC へ渡すもの（入口のアドレスと、渡す設定）（navi_release.entry_info）。
fn entry_info(base: &Path) -> Value {
    let entry = base.join(ENTRY_EXE);
    let seed = paths::read_json(&base.join(paths::SEED));
    json!({"path": paths::py_path(&entry.to_string_lossy()), "exists": entry.is_file(), "dataRoot": pyish::text_or_empty(seed.get(paths::DATA_KEY))})
}

/// 各 PC の名乗り（新しい順）。配る版と違えば outdated、長く名乗らなければ stale（navi_release.fleet）。
fn fleet(base: &Path, want: &str) -> R<Vec<Value>> {
    let Ok(rd) = std::fs::read_dir(base.join("fleet")) else { return Ok(Vec::new()) };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
    let mut files: Vec<PathBuf> =
        rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json") && p.is_file()).collect();
    files.sort();
    let mut rows: Vec<(i64, Value)> = Vec::new();
    for f in files {
        let Some(d) = read_obj(&f) else { continue };
        let Some(version) = d.get("version").filter(|v| pyish::truthy(v)) else { continue };
        // epoch が整数か、無い・空のとき以外は、Python の読み方（int(...)）が決まらないので回す
        let epoch = match d.get("epoch") {
            None | Some(Value::Null) | Some(Value::Bool(false)) => 0.0,
            Some(Value::Number(n)) => n.as_f64().filter(|x| x.is_finite()).map(f64::trunc).ok_or(Pass)?,
            _ => return Err(Pass),
        };
        let age = ((now - epoch).trunc() as i64).max(0);
        rows.push((
            age,
            json!({"pc": d.get("pc").cloned().unwrap_or(json!("")), "user": d.get("user").cloned().unwrap_or(json!("")), "version": version,
                   "place": d.get("place").cloned().unwrap_or(json!("")), "at": d.get("at").cloned().unwrap_or(json!("")), "age": age,
                   "stale": age > FLEET_STALE_SEC, "outdated": !want.is_empty() && version.as_str() != Some(want)}),
        ));
    }
    rows.sort_by_key(|r| r.0);
    Ok(rows.into_iter().map(|r| r.1).collect())
}

/// いま置いている版の進み具合（Rust で置いた物があればそれ、無ければ中身〈Python〉が持つ物。口が無ければ何も置いていない）。
fn progress(core: &Core) -> Value {
    if let Some(p) = releasepub::progress() {
        return Value::Object(p);
    }
    match core.ask_peer("GET", "/api/release/progress") {
        Some(Value::Object(mut m)) => {
            m.remove("ok");
            Value::Object(m)
        }
        _ => json!({"state": "idle"}),
    }
}

/// 置いている最中か（進み具合の state が running）。
fn is_running(progress: &Value) -> bool {
    progress.get("state").and_then(Value::as_str) == Some("running")
}

/// GET /api/release/status
pub(crate) fn get_status(core: &Core, _: &Ask, _: &[String]) -> Reply {
    status(core).unwrap_or_else(|_| Reply::pass())
}

fn status(core: &Core) -> R<Reply> {
    let prog = core.program_root().ok_or(Pass)?;
    let bases = core.bases().ok_or(Pass)?;
    let cfg = config::read(core)?;
    let shared = pyish::strip(&pyish::text_or_empty(cfg.get("update_dir"))).to_string();
    let (base, source) = paths::update_dir_with(prog, Some(&shared));
    let note = paths::release_root_note(&paths::raw_update_dir_with(prog, Some(&shared)).0);
    let base_s = paths::py_path(&base.to_string_lossy());
    let (ok, why) = release::reachable(&base_s, REACH_SEC);
    if ok {
        releasepub::sweep_partial(&base_s);
    }
    let rel = if ok { release_of(&base) } else { None };
    let want = match rel.as_ref().and_then(|m| m.get("version")) {
        None => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(_) => return Err(Pass),
    };
    let version = crate::version::running(core);
    let version = version.as_str();
    let place = release::place_kind(prog);
    let installed = paths::installed(prog);
    let prog_s = paths::py_path(&prog.to_string_lossy());
    let prog_json = progress(core);
    let publishing = is_running(&prog_json);
    let out = json!({
        "ok": true,
        "dir": base_s, "dirSource": source, "dirNote": note,
        "versionsDir": paths::py_path(&base.join(VERSIONS).to_string_lossy()),
        "nested": if ok { nested_versions(&base) } else { Vec::new() },
        "shared": shared, "reachable": ok, "why": why,
        "local": version, "place": place, "installed": installed,
        "appRoot": prog_s, "dataRoot": bases.data_root,
        "release": rel.map_or(Value::Null, Value::Object),
        "versions": if ok { versions(&base)? } else { Vec::new() },
        "pending": !want.is_empty() && want != version,
        "publishing": publishing,
        "entry": if ok { entry_info(&base) } else { Value::Null },
        "fleet": if ok { fleet(&base, &want)? } else { Vec::new() },
        "dataRootSource": bases.data_source,
        "relRoot": bases.rel_root(),
        "restartBlock": restart::block_reason(core)?,
        "shortcut": shortcut::offer(core)?,
        "progress": prog_json,
    });
    Ok(Reply::json(200, &out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_running_state_is_publishing() {
        assert!(is_running(&json!({"state": "running", "stage": "copy"})));
        for state in ["idle", "done", "failed"] {
            assert!(!is_running(&json!({"state": state})), "{state}");
        }
        assert!(!is_running(&json!({})));
    }

    #[test]
    fn versions_compare_as_numbers_with_non_numbers_as_zero() {
        assert!(version_key("1.10.0") > version_key("1.9.0"));
        assert!(version_key("01.0.0") < version_key("1.9.1"), "先頭の 0 は数に影響しない");
        assert!(version_key("3.0.1") > version_key("3.0.x1"), "数でない欠片は 0");
        assert_eq!(version_key("1.9.0"), version_key("01.9.0"));
        assert!(version_key("2.0.0-rc1") > version_key("2.0.0"), "欠片が多いほうが先（Python のタプルの比べ方）");
    }

    #[test]
    fn source_name_is_the_last_path_part() {
        assert_eq!(path_name("/x/DataRelay.zip"), "DataRelay.zip");
        assert_eq!(path_name("/x/dir/"), "dir");
        assert_eq!(path_name(""), "");
        assert_eq!(path_name("C:\\dl\\a.zip"), if cfg!(windows) { "a.zip" } else { "C:\\dl\\a.zip" });
    }
}
