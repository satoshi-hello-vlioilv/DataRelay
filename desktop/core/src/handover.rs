//! デスクトップ版からの引き継ぎ（サーバー版の「デスクトップ版から移す」）。
//!
//! 同じ PC のデスクトップ版の設定（手元の写し）を **読むだけ** で、登録内容と共通設定をサーバー版へ足す。デスクトップ版の物には何も書かない。
//! - 相対の道・`<PC>\…` は、デスクトップ版で指していた場所の絶対の道に直して持ってくる（サーバー版では基準の場所が違うため）
//! - 自動実行は、どちらか 1 つだけで動くようにする。デスクトップ版で動いているあいだは、サーバー版の同じ予定を動かさない（clash）
//! - Navigator の接続情報（パスワード）は持ってこない

use crate::config::Pass;
use crate::paths::{self, Bases};
use crate::{bundle, config, edits, inspectrun, masters, pyish, routes::Core, schedule, scheduler, settings, writer};
use rusqlite::{Connection, OpenFlags};
use serde_json::{json, Map, Value};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

type R<T> = Result<T, Pass>;

/// デスクトップ版の作業場所を指す環境変数（試験・別の利用者の物を見るとき）。
pub const HOME_ENV: &str = "DATARELAY_DESKTOP_HOME";
/// 持ってきた記録（いつ・デスクトップ版のどの版の設定を）。サーバー版の作業場所に置く。
const KEPT: &str = "handover.json";
/// 場所の共通設定と、書いていないときの既定。控えの置き場とひな形は、既定のままなら版ごとの物を使うので、別に扱う（common）。
const FOLDERS: [(&str, &str); 3] = [("default_output_folder", ""), ("text_folder", config::TEXT_FOLDER_DEFAULT), ("rne_folder", r".\rne")];

/// デスクトップ版の作業場所。
fn home() -> PathBuf {
    let set = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    set(HOME_ENV)
        .or_else(|| set("LOCALAPPDATA").map(|d| d.join("DataRelay")))
        .unwrap_or_else(|| paths::local_root().with_file_name("DataRelay"))
}

/// いまのデスクトップ版。
struct Desktop {
    cfg: Map<String, Value>,
    pause: Map<String, Value>,
    revision: i64,
    home: PathBuf,
    /// 起動しているか（窓は、動いているあいだ錠を持つ）
    open: bool,
}

impl Desktop {
    /// 無ければ None。あっても読めなければ、その理由。
    fn read(core: &Core) -> Option<Result<Desktop, String>> {
        let home = home();
        let db = settings::local_db(&home);
        let there = std::fs::metadata(&db).is_ok_and(|m| m.is_file() && m.len() > 0);
        there.then(|| Desktop::read_in(core, home, &db))
    }

    fn read_in(core: &Core, home: PathBuf, db: &Path) -> Result<Desktop, String> {
        let why = |e: String| {
            core.log(&format!("HANDOVER_READ_FAILED reason={e}"));
            "デスクトップ版の設定を読めませんでした。デスクトップ版を新しい版にして 1 度起動してから、もう一度開いてください".to_string()
        };
        let sql = |e: rusqlite::Error| why(e.to_string());
        let c = Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX).map_err(sql)?;
        c.busy_timeout(Duration::from_secs(10)).map_err(sql)?;
        c.execute_batch("BEGIN").map_err(sql)?; // 読むあいだに書かれても、ひとそろいの値を読む
        if let Some(e) = config::old_shape(&c) {
            return Err(why(e));
        }
        let read = || -> R<_> { Ok((config::load(core, &c)?, schedule::scheduler_state(&c)?)) };
        let (cfg, state) = read().map_err(|_| why("値を決まった形に読めない".into()))?;
        let revision = cfg.get("settings_revision").and_then(Value::as_i64).unwrap_or(0);
        let pause = schedule::pause_view(&cfg, &state, core.now());
        // 錠を取れたら、持っている窓は無い。すぐ放す（fs::File を閉じると外れる）
        let open = std::fs::File::open(paths::window_lock(&home)).is_ok_and(|f| f.try_lock_shared().is_err());
        Ok(Desktop { cfg, pause, revision, home, open })
    }

    /// 自動実行が、起動していれば動くか。時刻が来たら戻る一時停止は、そのうち動き出すので、動く方に数える。
    fn runs(&self) -> bool {
        self.pause["rules"] != json!(0) && (self.pause["paused"] != json!(true) || self.pause["until"] != json!(""))
    }

    /// 道を読む基準。写した先の記録から、デスクトップ版と同じ決まりで割り出す。割り出した物が、写しの元（マスター）と合わなければ、マスターの場所を基準にする。
    fn bases(&self) -> Option<Bases> {
        let word = |p: PathBuf| std::fs::read_to_string(p).ok().map(|s| pyish::strip(&s).to_string()).filter(|s| !s.is_empty());
        let master = word(settings::local_db(&self.home).with_file_name(settings::OWNER))?;
        let data = Path::new(&master).parent().and_then(Path::parent)?;
        let data = paths::resolve(&data.to_string_lossy());
        let env = |k: &str| paths::real_env(k).filter(|_| k != "NAVI_DATA_ROOT"); // サーバー自身の指定は使わない
        let text = |p: &Path| paths::py_path(&p.to_string_lossy());
        let local_root = text(&self.home);
        let known = word(self.home.join(paths::INSTALL_NOTE)).into_iter().chain([data.clone()]).find_map(|program| {
            let (place, _) = paths::update_dir(Path::new(&program));
            let (root, source) = paths::data_root(Path::new(&program), &env, Some(&place));
            let mine = config::owner_text(&paths::join(&paths::join(&text(&root), "Config"), "app_settings.sqlite3"));
            (mine == master).then(|| Bases {
                data_root: text(&root),
                data_source: source.into(),
                local_root: local_root.clone(),
                program_root: program.clone(),
                place: Some(text(&place)),
            })
        });
        Some(known.unwrap_or_else(|| Bases {
            data_root: data.clone(),
            data_source: "local".into(),
            local_root,
            program_root: data,
            place: None,
        }))
    }
}

/// 有効な予定を持つ、有効な対象の名前。
fn scheduled(cfg: &Map<String, Value>) -> HashSet<String> {
    let on = |v: &Value| v.get("enabled").is_some_and(pyish::truthy);
    let live = |j: &&Value| on(j) && j["schedules"].as_array().is_some_and(|r| r.iter().any(on));
    masters::jobs(cfg).iter().filter(live).map(name_of).collect()
}

fn name_of(j: &Value) -> String {
    pyish::text_or_empty(j.get("name"))
}

/// いまの設定と、一時停止の様子。
fn here(core: &Core) -> R<(Map<String, Value>, Map<String, Value>)> {
    let (cfg, state) = config::read_with(core, |_, c| schedule::scheduler_state(c))?;
    let pause = schedule::pause_view(&cfg, &state, core.now());
    Ok((cfg, pause))
}

fn kept() -> Option<Value> {
    serde_json::from_slice(&std::fs::read(paths::local_root().join(KEPT)).ok()?).ok()
}

/// いまの様子。step（どこまで進んだか）は、画面がそのまま使う:
/// first（まだ持ってきていない）→ try（デスクトップ版で動いている）→ go（サーバー版で始められる）→ done（サーバー版で動く）。両方で動いていれば both。
pub fn look(core: &Core) -> Result<Value, String> {
    let d = match Desktop::read(core) {
        None => return Ok(json!({"ok": true, "found": false})),
        Some(Err(why)) => return Ok(json!({"ok": true, "found": true, "problem": why})),
        Some(Ok(d)) => d,
    };
    let (cfg, pause) = here(core).map_err(|_| "いまの設定を読めませんでした。少し待ってから、もう一度試してください")?;
    let mine: HashSet<String> = masters::jobs(&cfg).iter().map(name_of).collect();
    let theirs = masters::jobs(&d.cfg);
    let missing = theirs.iter().filter(|j| !mine.contains(&name_of(j))).count();
    let kept = kept();
    let both = scheduled(&cfg).intersection(&scheduled(&d.cfg)).count();
    let (live, stopped) = (d.runs() && d.open, pause["paused"] == json!(true));
    let step = match () {
        _ if kept.is_none() && (theirs.is_empty() || missing > 0) => "first",
        _ if live && both > 0 && !stopped => "both",
        _ if stopped && live => "try",
        _ if stopped && pause["rules"] != json!(0) => "go",
        _ => "done",
    };
    let n = |k: &str| masters::list(&d.cfg, k).len();
    Ok(json!({
        "ok": true, "found": true, "step": step, "both": both, "missing": missing,
        "desktop": {"jobs": theirs.len(), "rules": d.pause["rules"], "runs": d.runs(), "open": d.open, "until": d.pause["until"],
                    "layouts": n("text_layouts"), "recipes": n("join_recipes"), "queries": n("m_queries")},
        "server": {"jobs": mine.len(), "rules": pause["rules"], "paused": stopped},
        "at": kept.as_ref().map(|k| &k["at"]), "changed": kept.as_ref().is_some_and(|k| k["revision"] != json!(d.revision)),
    }))
}

/// サーバー版の自動実行を始めると、デスクトップ版と二重に動く対象の数。
/// later … 時刻を決めて止める頼み。止めたままの物をこれに替えると、そのうち動き出すので数える。動いている物を止めるのは、妨げない。
pub fn clash(core: &Core, later: bool) -> usize {
    let Some(Ok(d)) = Desktop::read(core) else { return 0 };
    if !(d.runs() && d.open) {
        return 0;
    }
    let still = |p: &Map<String, Value>| p["paused"] == json!(true) && p["until"] == json!("");
    here(core).map_or(0, |(cfg, pause)| if later && !still(&pause) { 0 } else { scheduled(&cfg).intersection(&scheduled(&d.cfg)).count() })
}

/// 登録内容と共通設定を持ってくる。同じ名前は置き換え、無い物は足す（ほかの登録は消さない）。→ 足した対象・置き換えた対象・覚書。
/// デスクトップ版で動いているあいだは、サーバー版の自動実行を先に止めておく（二重に動かさない）。
pub fn bring(core: &Core) -> Result<Value, String> {
    let d = Desktop::read(core).ok_or("この PC に、デスクトップ版の設定がありません")??;
    let b = d.bases().ok_or("デスクトップ版の置き場が分かりません。デスクトップ版を 1 度起動してから、もう一度試してください")?;
    let failed = "持ってこられませんでした。少し待ってから、もう一度試してください（途中まで入っていても、やり直せます）";
    if masters::jobs(&d.cfg).is_empty() {
        return Err("デスクトップ版に、対象の登録がありません".into());
    }
    if d.runs() && !edits::stop_schedules(core) {
        return Err("サーバー版の自動実行を止められなかったため、持ってきていません。もう一度試してください".into());
    }
    let (result, notes) = take(core, &d, &b).map_err(|_| failed)?;
    let names = |k: &str| result.get("jobs").map_or(json!([]), |j| j[k].clone());
    let record = json!({"at": writer::stamp(core), "revision": d.revision});
    inspectrun::write_atomic(&paths::local_root().join(KEPT), &record).map_err(|e| format!("持ってきた記録を残せませんでした: {e}"))?;
    core.log(&format!("HANDOVER_DONE revision={} notes={}", d.revision, notes.len()));
    Ok(json!({"ok": true, "added": names("added"), "replaced": names("replaced"), "notes": notes}))
}

fn take(core: &Core, d: &Desktop, b: &Bases) -> R<(Map<String, Value>, Vec<String>)> {
    let mut cfg = d.cfg.clone();
    absolute(&mut cfg, b);
    let jobs: Vec<&Value> = masters::jobs(&cfg).iter().collect();
    let (result, notes) = bundle::take_all(core, &cfg, &jobs)?;
    let brought: HashSet<String> = jobs.iter().map(|j| name_of(j)).collect();
    let common = common(&cfg);
    writer::transact(core, |tx, lines| {
        let mut c = config::load(core, tx)?;
        for (k, v) in &common {
            c.insert(k.clone(), v.clone());
        }
        let own = c.entry("settings").or_insert_with(|| json!({})).as_object_mut().ok_or(Pass)?;
        for k in config::setting_defaults().keys() {
            if let Some(v) = cfg.get("settings").and_then(|s| s.get(k)) {
                own.insert(k.clone(), v.clone());
            }
        }
        writer::save_in(core, tx, &c, false, lines)?;
        // いまの回は、デスクトップ版が済ませたことにする。猶予のあいだに始めても、同じ回を 2 回動かさない
        for (key, turn) in scheduler::turns(&c, &brought, core.now())? {
            tx.execute("INSERT OR REPLACE INTO scheduler_state VALUES(?,?,?)", [&key, &turn, &writer::stamp(core)]).map_err(|_| Pass)?;
        }
        Ok(())
    })?;
    writer::flush_soon(core, "config-save");
    Ok((result, notes))
}

/// 道を、デスクトップ版で指していた場所の絶対の道に直す。名前だけの RNE・テキストは、基本のフォルダーから探すので、そのままにする。
fn absolute(cfg: &mut Map<String, Value>, b: &Bases) {
    let place = |v: &mut Value, bare: bool| {
        let raw = pyish::text_or_empty(Some(v));
        let moves = match paths::path_kind(&raw) {
            "pc" => true,
            "rel" => bare || paths::EXPLICIT_RELATIVE.iter().any(|x| raw.starts_with(x)),
            _ => false,
        };
        if moves {
            *v = json!(b.resolve_path(Some(&raw), None));
        }
    };
    let each = |cfg: &mut Map<String, Value>, list: &str, f: &dyn Fn(&mut Map<String, Value>)| {
        cfg.get_mut(list).and_then(Value::as_array_mut).into_iter().flatten().filter_map(Value::as_object_mut).for_each(f);
    };
    each(cfg, "jobs", &|j| {
        for (k, bare) in [("output_folder", true), ("rne", false), ("rne_path", false), ("text_path", false)] {
            if let Some(v) = j.get_mut(k) {
                place(v, bare);
            }
        }
        if let Some(v) = j.get_mut("folder").and_then(|f| f.get_mut("path")) {
            place(v, true);
        }
    });
    each(cfg, "text_layouts", &|l| {
        if let Some(v) = l.get_mut("sample_path") {
            place(v, false);
        }
    });
    each(cfg, "join_recipes", &|r| {
        for s in r.get_mut("sources").and_then(Value::as_array_mut).into_iter().flatten() {
            if let Some(v) = s.get_mut("path") {
                place(v, false);
            }
        }
    });
    for (k, default) in FOLDERS {
        let now = pyish::text_or_empty(cfg.get(k));
        let now = if pyish::strip(&now).is_empty() { default } else { &now };
        let mut at = json!(now);
        if now.is_empty() {
            at = json!(b.resolve_path(None, None));
        } else {
            place(&mut at, true);
        }
        cfg.insert(k.into(), at);
    }
}

/// 持ってくる場所の共通設定。控えの置き場（`<PC>\…`）とひな形（`.\…`）が既定のままなら、サーバー版の物を使う。
fn common(cfg: &Map<String, Value>) -> Vec<(String, Value)> {
    let chosen = |k: &&str| !matches!(paths::path_kind(&pyish::text_or_empty(cfg.get(*k))), "empty" | "pc" | "rel");
    let keys = FOLDERS.iter().map(|(k, _)| *k).chain(["backup_folder", "accdb_template"].into_iter().filter(chosen));
    keys.filter_map(|k| Some((k.to_string(), cfg.get(k)?.clone()))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_become_where_the_desktop_looked() {
        let b =
            Bases { data_root: "/d".into(), data_source: "local".into(), local_root: "/pc".into(), program_root: "/d".into(), place: None };
        let mut cfg = json!({
            "default_output_folder": "", "text_folder": "", "rne_folder": "/s/rne", "backup_folder": "<PC>\\backup", "accdb_template": ".\\assets\\empty.accdb",
            "jobs": [
                {"output_folder": ".\\out", "rne": "日次.rne", "text_path": ".\\in\\a.txt", "folder": {"path": "<PC>\\見る所"}},
                {"output_folder": "", "rne": "..\\x.rne", "text_path": "a.txt"},
            ],
            "join_recipes": [{"sources": [{"path": ".\\in\\b.txt"}, {"path": "b.txt"}, {"path": "\\\\srv\\share\\c.txt"}]}],
        })
        .as_object()
        .cloned()
        .unwrap();
        absolute(&mut cfg, &b);
        let cfg = Value::Object(cfg);
        let at = |p: &str| cfg.pointer(p).unwrap().as_str().unwrap().replace('\\', "/");
        let end = |p: &str, want: &str| assert!(at(p).ends_with(want), "{p} = {}", at(p));
        end("/jobs/0/output_folder", "/d/out");
        end("/jobs/0/text_path", "/d/in/a.txt");
        end("/jobs/0/folder/path", "/pc/見る所");
        end("/default_output_folder", "/d");
        end("/text_folder", "/d/text");
        end("/join_recipes/0/sources/0/path", "/d/in/b.txt");
        assert_eq!(at("/jobs/1/output_folder"), "", "空（既定の出力先）は、空のまま");
        assert_eq!(
            (at("/jobs/0/rne"), at("/jobs/1/text_path")),
            ("日次.rne".into(), "a.txt".into()),
            "名前だけは、基本のフォルダーから探す"
        );
        assert_eq!((at("/rne_folder"), at("/join_recipes/0/sources/2/path")), ("/s/rne".into(), "//srv/share/c.txt".into()));
        let keys: Vec<String> = common(cfg.as_object().unwrap()).into_iter().map(|(k, _)| k).collect();
        assert_eq!(keys, ["default_output_folder", "text_folder", "rne_folder"], "既定のままの控えの置き場・ひな形は、持ってこない");
    }
}
