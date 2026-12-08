//! 起動アイコン（デスクトップとスタートメニューの .lnk）の 3 つのルート（lib/navi_web.py の shortcut_state・shortcut_make・shortcut_decline。
//! lib/navi_shortcut.py の state・ensure・decline）。
//!   GET  /api/shortcut          … 場所ごとに、この exe を指すアイコンがあるか・古い場所を指すアイコンがあるか
//!   POST /api/shortcut/make     … アイコンを作る・向け直す
//!   POST /api/shortcut/decline  … 「今はしない」を覚える
//!
//! どのアイコンを向け直すか・どの名前で作るかの決め方は、シェルを差し替えられる形（`Shell`）で持つ。本物の .lnk の読み書きは
//! Windows の部品（IShellLinkW。shortcut_win.rs）が受け持つ。試験は、環境変数 DATARELAY_FAKE_SHELL に指したフォルダーを使う
//! 偽のシェル（.lnk の中身が行き先の字だけ）で、Python と同じ問い合わせを流して比べる。

use crate::config::Pass;
use crate::http::{Ask, Reply};
use crate::releasepub::body_object;
use crate::routes::Core;
use crate::{paths, pyish, release};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

type R<T> = Result<T, Pass>;

const EXE_NAME: &str = "DataRelay.exe";
const LINK_NAME: &str = "DataRelay";
const DESCRIPTION: &str = "DataRelay（このPCの写しを開きます）";
const DECLINED_FILE: &str = "shortcut.json";
/// 作る場所（navi_shortcut.WHERE。並びは画面の並び）
const WHERE: [(&str, &str); 2] = [("desktop", "デスクトップ"), ("programs", "スタートメニュー")];

/// .lnk を読む・作る道具。
pub(crate) trait Shell {
    /// 'desktop'／'programs' の場所。
    fn folder(&self, kind: &str) -> Result<PathBuf, String>;
    /// アイコンの行き先（書かれたままの道）。読めなければ空。
    fn target(&self, link: &Path) -> String;
    fn make(&self, link: &Path, target: &Path, workdir: &Path, description: &str) -> Result<(), String>;
}

/// 試験の偽のシェル。場所は <dir>\desktop・<dir>\programs。.lnk の中身は行き先の字だけ。
struct FileShell(PathBuf);

impl Shell for FileShell {
    fn folder(&self, kind: &str) -> Result<PathBuf, String> {
        let p = self.0.join(kind);
        let _ = std::fs::create_dir_all(&p);
        Ok(p)
    }
    fn target(&self, link: &Path) -> String {
        std::fs::read_to_string(link).unwrap_or_default()
    }
    fn make(&self, link: &Path, target: &Path, _workdir: &Path, _description: &str) -> Result<(), String> {
        std::fs::write(link, target.to_string_lossy().as_bytes()).map_err(|e| crate::releaseset::os_text(&e, link))
    }
}

/// このPCで .lnk を扱うシェル。Windows は本物の部品、それ以外は無い（試験だけ DATARELAY_FAKE_SHELL の偽物）。
fn make_shell() -> Option<Box<dyn Shell>> {
    if let Some(dir) = std::env::var_os("DATARELAY_FAKE_SHELL") {
        return Some(Box::new(FileShell(PathBuf::from(dir))));
    }
    #[cfg(windows)]
    let real: Option<Box<dyn Shell>> = crate::shortcut_win::WindowsShell::new().map(|s| Box::new(s) as Box<dyn Shell>);
    #[cfg(not(windows))]
    let real: Option<Box<dyn Shell>> = None;
    real
}

/// 本物の .lnk を作る・読む（Windows の CI だけ。Python の WindowsShell との相互の読み書きを確かめる試験が使う）。
#[cfg(windows)]
pub fn probe_make(link: &Path, target: &Path, workdir: &Path) -> Result<(), String> {
    let shell = crate::shortcut_win::WindowsShell::new().ok_or("COM を使えません")?;
    shell.make(link, target, workdir, DESCRIPTION)
}

/// 本物の .lnk の行き先を読む（書かれたままの道）。
#[cfg(windows)]
pub fn probe_target(link: &Path) -> String {
    crate::shortcut_win::WindowsShell::new().map(|s| s.target(link)).unwrap_or_default()
}

/// 同じ場所か（大文字小文字・区切りの違いをならす）（navi_shortcut._same）。
fn same(a: &str, b: &str) -> bool {
    let norm = |p: &str| paths::normpath(pyish::strip(p).trim_matches('"')).replace('/', "\\").to_lowercase();
    !pyish::strip(a).is_empty() && norm(a) == norm(b)
}

fn is_datarelay(target: &str) -> bool {
    target.replace('/', "\\").rsplit('\\').next().unwrap_or("").to_lowercase() == EXE_NAME.to_lowercase()
}

struct Link {
    path: String,
    place: &'static str,
    target: String,
}

struct Found {
    ours: Vec<Link>,
    old: Vec<Link>,
}

/// デスクトップとスタートメニューの DataRelay のアイコン（navi_shortcut.scan）。
fn scan(shell: &dyn Shell, exe: &str) -> R<Found> {
    let mut found = Found { ours: Vec::new(), old: Vec::new() };
    for (kind, _) in WHERE {
        let folder = shell.folder(kind).map_err(|_| Pass)?;
        let Ok(rd) = std::fs::read_dir(&folder) else { continue };
        let mut links: Vec<PathBuf> =
            rd.flatten().map(|e| e.path()).filter(|p| p.file_name().is_some_and(|n| matches_lnk(&n.to_string_lossy()))).collect();
        links.sort_by_key(|p| sort_key(p));
        for link in links {
            let t = shell.target(&link);
            let path = paths::py_path(&link.to_string_lossy());
            if same(&t, exe) {
                found.ours.push(Link { path, place: kind, target: t });
            } else if is_datarelay(&t) {
                found.old.push(Link { path, place: kind, target: t });
            }
        }
    }
    Ok(found)
}

/// glob('*.lnk') に当たる名前（Windows は大文字小文字を区別しない）。
fn matches_lnk(name: &str) -> bool {
    if cfg!(windows) {
        name.to_lowercase().ends_with(".lnk")
    } else {
        name.ends_with(".lnk")
    }
}

/// Path の並び順（Windows は大文字小文字を区別しない）。
fn sort_key(p: &Path) -> String {
    let s = p.to_string_lossy().into_owned();
    if cfg!(windows) {
        s.to_lowercase()
    } else {
        s
    }
}

/// folder で使っていない .lnk の名前（DataRelay.lnk → DataRelay (2).lnk …）（navi_shortcut.free_name）。
fn free_name(folder: &Path) -> PathBuf {
    for n in 1..100 {
        let name = if n == 1 { format!("{LINK_NAME}.lnk") } else { format!("{LINK_NAME} ({n}).lnk") };
        if !folder.join(&name).exists() {
            return folder.join(name);
        }
    }
    folder.join(format!("{LINK_NAME} ({}).lnk", std::process::id()))
}

fn declined_path(local_root: &str) -> PathBuf {
    Path::new(local_root).join("runtime").join(DECLINED_FILE)
}

/// 断ったことを覚えているか（navi_shortcut.declined）。
fn declined(local_root: &str, exe: &str) -> bool {
    match paths::read_json(&declined_path(local_root)) {
        Value::Object(m) => m.get("declined").is_some_and(|v| same(&pyish::text_or_empty(Some(v)), exe)),
        _ => false,
    }
}

/// 起動アイコンが指す exe と、作れないときの理由（navi_shortcut.target_exe）。
fn target_exe(app_root: &Path, place: &str, running: &str) -> (Option<String>, String) {
    if place == "dev" {
        return (None, "作る途中の木（開発用のフォルダー）では起動アイコンを作りません".into());
    }
    let own = paths::py_path(&app_root.join(EXE_NAME).to_string_lossy());
    if place == "installed" {
        return if Path::new(&own).is_file() {
            (Some(own), String::new())
        } else {
            (None, format!("このPCの写しに {EXE_NAME} が見つかりません（{own}）"))
        };
    }
    for cand in [pyish::strip(running).to_string(), own] {
        if !cand.is_empty() && is_datarelay(&cand) && Path::new(&cand).is_file() {
            return (Some(paths::py_path(&cand)), String::new());
        }
    }
    (None, format!("{EXE_NAME} の場所が分かりません（{EXE_NAME} から開くと作れます）"))
}

fn target_of(core: &Core) -> R<(Option<String>, String, &'static str, Core2)> {
    let prog = core.program_root().ok_or(Pass)?;
    let bases = core.bases().ok_or(Pass)?;
    let place = release::place_kind(prog);
    let running = std::env::var("DATARELAY_EXE").unwrap_or_default();
    let (exe, why) = target_exe(prog, place, &running);
    Ok((exe, why, place, Core2 { local_root: bases.local_root }))
}

struct Core2 {
    local_root: String,
}

/// 画面が「作りますか」と聞くか（navi_shortcut.offer。`_shortcut_offer`）。聞くのは: 配布から写したアプリ・デスクトップに写しを指すアイコンが無い・断っていない。
/// シェルが読めないとき（Python は答えに error を足して返す）は Pass。
pub(crate) fn offer(core: &Core) -> R<Value> {
    let prog = core.program_root().ok_or(Pass)?;
    let bases = core.bases().ok_or(Pass)?;
    let installed = release::place_kind(prog) == "installed";
    let shell = make_shell();
    let Some(shell) = shell.filter(|_| installed) else {
        return Ok(json!({"show": false, "available": make_shell().is_some(), "ours": [], "old": []}));
    };
    let exe = paths::py_path(&prog.join(EXE_NAME).to_string_lossy());
    let found = scan(shell.as_ref(), &exe)?;
    let have = found.ours.iter().any(|x| x.place == "desktop");
    Ok(json!({"show": !have && !declined(&bases.local_root, &exe), "available": true,
              "ours": found.ours.iter().map(|x| x.path.as_str()).collect::<Vec<_>>(),
              "old": found.old.iter().map(|x| x.path.as_str()).collect::<Vec<_>>()}))
}

/// GET /api/shortcut
pub(crate) fn get_state(core: &Core, _: &Ask, _: &[String]) -> Reply {
    state(core).unwrap_or_else(|_| Reply::pass())
}

fn state(core: &Core) -> R<Reply> {
    let (exe, why, place, c2) = target_of(core)?;
    let shell = if exe.is_some() { make_shell() } else { None };
    let mut out = Map::new();
    out.insert("available".into(), json!(shell.is_some() && exe.is_some()));
    out.insert("exe".into(), json!(exe.clone().unwrap_or_default()));
    let mut why_text = why.clone();
    out.insert("declined".into(), json!(exe.as_deref().is_some_and(|e| declined(&c2.local_root, e))));
    out.insert("places".into(), json!([]));
    out.insert("old".into(), json!([]));
    if shell.is_none() && why.is_empty() {
        why_text = "このPCでは起動アイコンを作れません（Windows と pywin32 が要ります）".into();
    }
    out.insert("why".into(), json!(why_text));
    if let (Some(sh), Some(exe)) = (shell.as_deref(), exe.as_deref()) {
        let found = scan(sh, exe)?;
        let mut places = Vec::new();
        for (kind, label) in WHERE {
            let folder = sh.folder(kind).map(|p| paths::py_path(&p.to_string_lossy())).unwrap_or_default();
            let links: Vec<&str> = found.ours.iter().filter(|x| x.place == kind).map(|x| x.path.as_str()).collect();
            let old: Vec<Value> =
                found.old.iter().filter(|x| x.place == kind).map(|x| json!({"path": x.path, "target": x.target})).collect();
            places.push(json!({"where": kind, "label": label, "folder": folder, "links": links, "old": old}));
        }
        out.insert("places".into(), Value::Array(places));
        let label = |k: &'static str| WHERE.iter().find(|(w, _)| *w == k).map_or(k, |(_, l)| *l);
        let old: Vec<Value> = found.old.iter().map(|x| json!({"path": x.path, "where": label(x.place), "target": x.target})).collect();
        out.insert("old".into(), Value::Array(old));
    }
    out.insert("ok".into(), json!(true));
    out.insert("place".into(), json!(place));
    Ok(Reply::json(200, &Value::Object(out)))
}

/// `data.get(key)` が 文字なら 1 つの並び・並びならその要素・辞書ならその鍵（Python の `[x] if isinstance(x, str) else list(x)`）。
/// 並びにできない値（数・真偽・null）は Python が TypeError で落ちるので、回す。
fn listed(v: &Value) -> R<Vec<Value>> {
    match v {
        Value::String(_) => Ok(vec![v.clone()]),
        Value::Array(a) => Ok(a.clone()),
        Value::Object(m) => Ok(m.keys().map(|k| json!(k)).collect()),
        _ => Err(Pass),
    }
}

/// `w in WHERE`（辞書の鍵の検査）。並び・辞書は unhashable で Python が落ちるので回す。
fn in_where(v: &Value) -> R<bool> {
    match v {
        Value::Array(_) | Value::Object(_) => Err(Pass),
        Value::String(s) => Ok(WHERE.iter().any(|(w, _)| w == s)),
        _ => Ok(false),
    }
}

/// POST /api/shortcut/make
pub(crate) fn post_make(core: &Core, ask: &Ask, _: &[String]) -> Reply {
    make(core, ask).unwrap_or_else(|_| Reply::pass())
}

fn make(core: &Core, ask: &Ask) -> R<Reply> {
    let (exe, why, _place, c2) = target_of(core)?;
    let Some(exe) = exe else { return Ok(Reply::json(400, &json!({"ok": false, "error": why}))) };
    let Some(shell) = make_shell() else {
        return Ok(Reply::json(400, &json!({"ok": false, "error": "このPCでは起動アイコンを作れません（Windows と pywin32 が要ります）"})));
    };
    let data = body_object(ask)?;
    let where_v = listed(data.get("where").unwrap_or(&json!(["desktop"])))?;
    let mut bad = Vec::new();
    for w in &where_v {
        if !in_where(w)? {
            bad.push(pyish::py_str(w));
        }
    }
    if !bad.is_empty() {
        return Ok(Reply::json(400, &json!({"ok": false, "error": format!("作る場所が正しくありません: {}", bad.join("・"))})));
    }
    let retarget: Option<Vec<String>> = match data.get("retarget") {
        None | Some(Value::Null) => None,
        Some(v) => {
            let mut keep = Vec::new();
            for r in listed(v)? {
                if in_where(&r)? {
                    keep.push(r.as_str().unwrap_or_default().to_string());
                }
            }
            Some(keep)
        }
    };
    let where_s: Vec<String> = where_v.iter().map(|w| w.as_str().unwrap_or_default().to_string()).collect();
    let out = ensure(shell.as_ref(), &exe, &where_s, retarget.as_deref())?;
    let _ = std::fs::remove_file(declined_path(&c2.local_root)); // 自分で作った＝断りを取り消した
    let errors = out["errors"].as_array().cloned().unwrap_or_default();
    core.log(&format!(
        "SHORTCUT_MAKE exe={exe} where={} made={} retargeted={} errors={}",
        pyish::py_str(&json!(where_s)),
        pyish::py_str(&out["made"]),
        pyish::py_str(&out["retargeted"]),
        pyish::py_str(&out["errors"])
    ));
    let mut body = out.as_object().cloned().unwrap_or_default();
    body.insert("ok".into(), json!(errors.is_empty()));
    Ok(Reply::json(200, &Value::Object(body)))
}

/// アイコンをこの exe へ向ける。前からある DataRelay のアイコンを向け直し（`retarget` の場所だけ。None はすべて）、`where` の場所に無ければ作る
/// （navi_shortcut.ensure）。→ {made, retargeted, errors}。
fn ensure(shell: &dyn Shell, exe: &str, where_: &[String], retarget: Option<&[String]>) -> R<Value> {
    let found = scan(shell, exe)?;
    let (mut made, mut retargeted, mut errors): (Vec<String>, Vec<String>, Vec<String>) = (vec![], vec![], vec![]);
    let exe_path = PathBuf::from(exe);
    let workdir = exe_path.parent().map(Path::to_path_buf).unwrap_or_default();
    for item in &found.old {
        if retarget.is_some_and(|r| !r.iter().any(|x| x == item.place)) {
            continue;
        }
        match shell.make(Path::new(&item.path), &exe_path, &workdir, DESCRIPTION) {
            Ok(()) => retargeted.push(item.path.clone()),
            Err(e) => errors.push(format!("{}: {e}", item.path)),
        }
    }
    for kind in where_ {
        if found.ours.iter().chain(found.old.iter()).any(|x| x.place == kind) {
            continue; // その場所にはもうある（古い物は向け直す対象）。2つ並べない
        }
        let label = WHERE.iter().find(|(w, _)| w == kind).map_or(kind.as_str(), |(_, l)| l);
        let result = shell.folder(kind).and_then(|folder| {
            let link = free_name(&folder);
            shell.make(&link, &exe_path, &workdir, DESCRIPTION).map(|()| link)
        });
        match result {
            Ok(link) => made.push(paths::py_path(&link.to_string_lossy())),
            Err(e) => errors.push(format!("{label}: {e}")),
        }
    }
    Ok(json!({"made": made, "retargeted": retargeted, "errors": errors}))
}

/// POST /api/shortcut/decline
pub(crate) fn post_decline(core: &Core, _: &Ask, _: &[String]) -> Reply {
    decline(core).unwrap_or_else(|_| Reply::pass())
}

fn decline(core: &Core) -> R<Reply> {
    let (exe, _why, _place, c2) = target_of(core)?;
    let exe = exe.unwrap_or_else(|| paths::py_path(&core.program_root().map(|p| p.join(EXE_NAME)).unwrap_or_default().to_string_lossy()));
    let p = declined_path(&c2.local_root);
    if let Some(up) = p.parent() {
        std::fs::create_dir_all(up).map_err(|_| Pass)?;
    }
    // json.dumps({'declined': exe}, ensure_ascii=False)
    let text = format!("{{\"declined\": {}}}", serde_json::to_string(&exe).map_err(|_| Pass)?);
    std::fs::write(&p, text).map_err(|_| Pass)?;
    Ok(Reply::json(200, &json!({"ok": true})))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 作れない（行き先を決められない）シェル。
    struct Failing(PathBuf);
    impl Shell for Failing {
        fn folder(&self, kind: &str) -> Result<PathBuf, String> {
            Ok(self.0.join(kind))
        }
        fn target(&self, link: &Path) -> String {
            std::fs::read_to_string(link).unwrap_or_default()
        }
        fn make(&self, _: &Path, _: &Path, _: &Path, _: &str) -> Result<(), String> {
            Err("だめ".into())
        }
    }

    #[test]
    fn a_failed_make_is_reported_with_its_place_label_or_path() {
        let dir = std::env::temp_dir().join(format!("dr-shortcut-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("desktop")).unwrap();
        std::fs::create_dir_all(dir.join("programs")).unwrap();
        std::fs::write(dir.join("programs").join("old.lnk"), "/old/DataRelay.exe").unwrap();
        let out = ensure(&Failing(dir.clone()), "/new/DataRelay.exe", &["desktop".to_string()], None).unwrap();
        let errors: Vec<String> = out["errors"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
        assert_eq!(errors.len(), 2);
        assert!(errors[0].ends_with("old.lnk: だめ") && errors[0].contains("programs"), "向け直せなかった道が先: {errors:?}");
        assert_eq!(errors[1], "デスクトップ: だめ", "作れなかった場所は名前で");
        assert_eq!(out["made"], json!([]));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn same_place_ignores_quotes_case_and_separators() {
        assert!(same("\"/A/b/DataRelay.exe\"", "/a/B/datarelay.exe"), "引用符・大文字小文字をならす");
        assert!(same("/a/./b/../DataRelay.exe", "/a/datarelay.EXE"));
        assert!(!same("", ""), "空は同じ場所ではない");
        assert!(is_datarelay("C:\\x\\datarelay.EXE") && !is_datarelay("C:\\x\\DataRelay.exe.bak"));
    }
}
