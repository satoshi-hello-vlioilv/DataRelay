//! 配る版を読み直す係（lib/navi_release.py の Watch・app.py の release_check / release_watch_loop）と、その答え 2 本。
//!   GET  /api/release/brief … 画面の上の帯と版の隣の印が見る短い答え（置き場は読まない。最後に読んだ結果）
//!   POST /api/release/check … 配る版をいま読み直す（画面の「確かめる」）
//!
//! 最後に読んだ結果（Watch.last）と「知らせ済みの版」は Core が持つ。10 分おきの読み直し（`spawn_loop`）も窓が起こす。
//! 知らせ（add_alert）は実行役の知らせの一覧へ積む。

use crate::config::{self, Pass};
use crate::http::{Ask, Reply};
use crate::routes::Core;
use crate::{defaults, masters, paths, pyish, release, releasestatus, releaseupdate, restart, shortcut};
use serde_json::{json, Map, Value};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

type R<T> = Result<T, Pass>;

/// 置き場に届くかを待つ長さ（navi_release.REACH_SEC）。
const REACH_SEC: f64 = 3.0;
/// 起動の直後は避ける（app.RELEASE_FIRST_CHECK_SEC）。
const FIRST_CHECK_SEC: u64 = 15;
/// 読み直す間隔（Watch(every=600)）。
const EVERY_SEC: u64 = 600;

/// 最後に読んだ配る版。まだ確かめていなければ `reachable` は None（印を出さない）。
struct Last {
    checked: f64,
    want: String,
    dir: String,
    reachable: Option<bool>,
    why: String,
}

impl Default for Last {
    fn default() -> Self {
        Last { checked: 0.0, want: String::new(), dir: String::new(), reachable: None, why: String::new() }
    }
}

/// Watch の状態（最後に読んだ結果・知らせた版）。
#[derive(Default)]
pub(crate) struct Watch {
    last: Last,
    told: String,
    /// 確かめてもらった「設定が指す別の置き場」（同じ場所で何度も知らせない）
    asked: String,
    /// 新しい版の「変わること」・推奨・裏の取り込み（releaseupdate.rs）
    pub(crate) update: releaseupdate::Update,
}

fn epoch() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

/// Watch.snapshot（version と比べた pending を足す）。
fn snapshot(core: &Core, version: &str) -> Map<String, Value> {
    let w = core.watch.lock().unwrap_or_else(|e| e.into_inner());
    let l = &w.last;
    let mut m = Map::new();
    m.insert("checked".into(), json!(l.checked));
    m.insert("want".into(), json!(l.want));
    m.insert("dir".into(), json!(l.dir));
    m.insert("reachable".into(), l.reachable.map_or(Value::Null, Value::Bool));
    m.insert("why".into(), json!(l.why));
    m.insert("pending".into(), json!(!l.want.is_empty() && l.want != version));
    m
}

/// 共有の設定（置き場）を窓の読む控え（config\update.json）へ写す。変わったときだけ書く（navi_release.remember）。
pub(crate) fn remember(program: &Path, shared: &str) {
    let target = program.join("config").join(paths::MIRROR);
    let quoted = serde_json::to_string(shared).unwrap_or_else(|_| "\"\"".into());
    let text = format!("{{\"update_dir\": {quoted}}}");
    if target.is_file() && std::fs::read_to_string(&target).ok().as_deref() == Some(text.as_str()) {
        return;
    }
    if shared.is_empty() && !target.exists() {
        return;
    }
    let _ = crate::releaseset::write_text(&target, text.as_bytes());
}

/// [^0-9A-Za-z._-]+ を _ にして、前後の _ を落とす（navi_release._fleet_file）。
fn fleet_name(pc: &str, user: &str) -> String {
    let mut out = String::new();
    let mut gap = false;
    for c in format!("{pc}-{user}").chars() {
        if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
            gap = false;
            out.push(c);
        } else if !gap {
            gap = true;
            out.push('_');
        }
    }
    let t = out.trim_matches('_');
    if t.is_empty() {
        "unknown".into()
    } else {
        t.to_string()
    }
}

/// このPCの版を置き場へ名乗る（navi_release.announce）。
fn announce(core: &Core, base: &Path, version: &str, place: &str, program: &Path, data_root: &str) {
    let (_, pc) = crate::defaultswrite::who();
    let user = std::env::var("USERNAME")
        .ok()
        .filter(|x| !x.is_empty())
        .or_else(|| std::env::var("USER").ok().filter(|x| !x.is_empty()))
        .unwrap_or_else(|| "?".into());
    let doc = json!({"pc": pc, "user": user, "version": version, "place": place,
                     "app": paths::py_path(&program.to_string_lossy()), "dataRoot": data_root,
                     "at": core.now().format("%Y-%m-%d %H:%M:%S").to_string(), "epoch": epoch() as i64});
    let target = base.join("fleet").join(format!("{}.json", fleet_name(&pc, &user)));
    let _ = crate::releaseset::write_text(&target, &masters::dumps_indent1(&doc));
}

/// 配る版を読み、控えと名乗りを書き、新しい版が配られたら 1 回だけ知らせる（app.release_check）。
/// 知らせは実行役の一覧へ積むので、実行役が無ければ Pass。
pub(crate) fn check(core: &Core) -> R<Map<String, Value>> {
    let program = core.program_root().ok_or(Pass)?;
    let runner = core.runner().ok_or(Pass)?;
    let bases = core.bases().ok_or(Pass)?;
    let cfg = config::read(core)?;
    let shared = pyish::strip(&defaults::text_of(cfg.get("update_dir"))?).to_string();
    let paths::Place { dir: base, asked, .. } = paths::place(program, &shared);
    let asked = asked.map_or(String::new(), |p| paths::py_path(&p.to_string_lossy()));
    if asked.is_empty() {
        remember(program, &shared);
    }
    let base_s = paths::py_path(&base.to_string_lossy());
    let (ok, why) = release::reachable(&base_s, REACH_SEC);
    let rel = if ok { releasestatus::release_of(&base) } else { None };
    let want = match rel.as_ref().and_then(|m| m.get("version").cloned()) {
        None => String::new(),
        Some(Value::String(s)) => s,
        Some(_) => return Err(Pass),
    };
    let version = crate::version::running(core);
    let place = release::place_kind(program);
    if ok && !want.is_empty() && place != "dev" {
        announce(core, &base, &version, place, program, &bases.data_root);
    }
    let ask;
    let fresh = {
        let mut w = core.watch.lock().unwrap_or_else(|e| e.into_inner());
        ask = !asked.is_empty() && asked != w.asked;
        w.asked = asked;
        w.last = Last { checked: epoch(), want: want.clone(), dir: base_s.clone(), reachable: Some(ok), why };
        let fresh = !want.is_empty() && want != version && want != w.told;
        if fresh {
            w.told = want.clone();
        }
        fresh
    };
    if ok {
        releaseupdate::follow(core, &base, rel.as_ref(), &want, &version);
    }
    if ask {
        core.log("RELEASE_DIR_HELD 設定が、この PC で確かめていない別の置き場を指しています。いまの置き場のまま使います");
        let detail = "共通設定の「配布と更新」で、新しい置き場を確かめてください。心当たりが無ければ、そのままで大丈夫です（いまの置き場のまま使います）。";
        runner.lock_cmds(|c| c.add_alert("update", "配布の置き場の変更が届いています", detail, &[], core.now()));
    }
    if fresh {
        let how = if place == "installed" {
            "DataRelay を開き直すと入れ替わります（実行中の処理が終わってから。版の横の「更新あり」からも開き直せます）"
        } else {
            "次に開くとき、このPCへ写して開きます"
        };
        let (title, detail) = (format!("新しい版 {want} が配られました"), format!("いまの版は {version} です。{how}"));
        runner.lock_cmds(|c| c.add_alert("update", &title, &detail, &[], core.now()));
    }
    Ok(snapshot(core, &version))
}

/// GET /api/release/brief
pub(crate) fn get_brief(core: &Core, _: &Ask, _: &[String]) -> Reply {
    brief(core).unwrap_or_else(|_| Reply::pass())
}

fn brief(core: &Core) -> R<Reply> {
    let program = core.program_root().ok_or(Pass)?;
    core.runner().ok_or(Pass)?;
    let version = crate::version::running(core);
    let snap = snapshot(core, &version);
    let pick = |k: &str| snap.get(k).cloned().unwrap_or(Value::Null);
    Ok(Reply::json(
        200,
        &json!({"ok": true, "version": version, "place": release::place_kind(program), "pending": pick("pending"), "want": pick("want"),
                "checked": pick("checked"), "reachable": pick("reachable"), "why": pick("why"), "dir": pick("dir"),
                "restartBlock": restart::block_reason(core)?, "shortcut": shortcut::offer(core)?}),
    ))
}

/// POST /api/release/check
pub(crate) fn post_check(core: &Core, _: &Ask, _: &[String]) -> Reply {
    match check(core) {
        Ok(mut snap) => {
            let mut out = Map::new();
            out.insert("ok".into(), json!(true));
            out.append(&mut snap);
            Reply::json(200, &Value::Object(out))
        }
        Err(_) => Reply::pass(),
    }
}

/// 10 分おきに配る版を読み直す糸を起こす（窓が、実行役を載せたあとに 1 度だけ）。最初は起動の少しあと。
/// 既定の設定の巡回は、起動の直後に 1 度（新しく写した PC へ既定をすぐ入れる）と、読み直すたびに回す。
pub fn spawn_loop(core: Arc<Core>) {
    let first = core.clone();
    let _ = std::thread::Builder::new().name("defaults-first".into()).spawn(move || crate::defaultsapply::tick(&first));
    let _ = std::thread::Builder::new().name("release-watch".into()).spawn(move || {
        std::thread::sleep(Duration::from_secs(FIRST_CHECK_SEC));
        loop {
            match check(&core) {
                Ok(snap) if snap.get("pending").is_some_and(|p| p == &json!(true)) => core.log(&format!(
                    "RELEASE_PENDING want={} have={} dir={}",
                    snap.get("want").map_or(String::new(), pyish::py_str),
                    crate::version::running(&core),
                    snap.get("dir").map_or(String::new(), pyish::py_str)
                )),
                Ok(_) => {}
                Err(_) => core.log("RELEASE_WATCH_SKIPPED note=置き場か設定を読めなかったので、今回は読み直しません"),
            }
            crate::defaultsapply::tick(&core);
            std::thread::sleep(Duration::from_secs(EVERY_SEC));
        }
    });
}
