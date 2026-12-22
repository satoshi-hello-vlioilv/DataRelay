//! 新しい版への更新を、使う人の手間なく進めるための 3 ルート（2.226.0）。
//!   GET  /api/release/update    … 版の札の横の「更新あり」が見る答え（変わること・推奨の理由・裏の取り込みの進み。置き場は読まない）
//!   GET  /api/release/titles    … 置いてある版ごとの「変わること」の題名（配布と更新の表）
//!   POST /api/release/recommend … 配っている版を「推奨」にする・外す（早めに更新してほしい理由を添える）
//!
//! 読み直す係（releasewatch::check）が配る版を読むたびに、次の 2 つをここで進める:
//!   1. 配る版に入っている更新履歴から、いまの版より新しい分（変わること）を読む
//!   2. 写しで動いているなら、裏で手元へ写しておく（stage.rs）。開き直したときは確かめて入れ替えるだけで済む

use crate::config::Pass;
use crate::http::{Ask, Reply};
use crate::releasestatus::{placed_versions, release_of, version_key};
use crate::releasewatch::Watch;
use crate::routes::Core;
use crate::{applog, masters, paths, pyish, release, releasepub, releaseset, stage, version};
use serde_json::{json, Map, Value};
use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

type R<T> = Result<T, Pass>;

const REACH_SEC: f64 = 3.0;
/// 一度に見せる更新履歴の数（長く開き直していない PC でも、新しい分から読める）。
const NEWS_MAX: usize = 40;
/// 推奨の理由の長さ（細い帯 1 行に収まる長さ）。
const NOTE_MAX: usize = 60;
const NOTE_DEFAULT: &str = "早めの更新をおすすめします";

/// 裏の取り込みの進み。
#[derive(Clone, Copy, Default, PartialEq)]
pub(crate) enum Stage {
    #[default]
    None,
    Running,
    Done,
    Failed,
}

/// 新しい版について知っていること（どの版についてか・変わること・推奨の理由・裏の取り込み）。
#[derive(Default)]
pub(crate) struct Update {
    want: String,
    news: Vec<Value>,
    recommend: String,
    stage: Stage,
    stage_why: String,
}

fn cmp(a: &str, b: &str) -> Ordering {
    version_key(a).cmp(&version_key(b))
}

fn text<'a>(e: &'a Value, k: &str) -> &'a str {
    e.get(k).and_then(Value::as_str).unwrap_or("")
}

/// 置いてある版 `v` に入っている更新履歴。
fn changelog_of(base: &Path, v: &str) -> Vec<Value> {
    let p = base.join(paths::VERSIONS).join(v).join("lib").join("changelog.toml");
    std::fs::read_to_string(p).map(|t| version::releases_in(&t)).unwrap_or_default()
}

/// いまの版より新しく、配る版までの分（新しい順のまま）。前の版へ戻すときは空。
fn newer(all: Vec<Value>, have: &str, want: &str) -> Vec<Value> {
    let within = |e: &Value| cmp(text(e, "version"), have) == Ordering::Greater && cmp(text(e, "version"), want) != Ordering::Greater;
    all.into_iter().filter(within).take(NEWS_MAX).collect()
}

/// 配る版を読んだあとに呼ぶ。変わること・推奨を覚え、要れば裏の取り込みを始める。`rel` は release.json。
pub(crate) fn follow(core: &Core, base: &Path, rel: Option<&Map<String, Value>>, want: &str, have: &str) {
    let Some(app) = core.program_root() else { return };
    let pending = !want.is_empty() && want != have && paths::safe_version(want);
    let known = core.watch.lock().unwrap_or_else(|e| e.into_inner()).update.want == want;
    let news = (pending && !known).then(|| newer(changelog_of(base, want), have, want));
    let copies = release::place_kind(app) == "installed";
    let mut w = core.watch.lock().unwrap_or_else(|e| e.into_inner());
    let u = &mut w.update;
    if u.stage == Stage::Running {
        return; // 写している最中は動かさない（配る版が変わっていれば、終わったあとの読み直しで取り直す）
    }
    if !pending {
        *u = Update::default();
        drop(w);
        if copies && !want.is_empty() {
            stage::sweep(app, "");
        }
        return;
    }
    if let Some(news) = news {
        *u = Update { want: want.into(), news, ..Update::default() };
    }
    u.recommend = rel.and_then(|m| m.get("recommend")).and_then(Value::as_str).unwrap_or("").to_string();
    if !copies || (u.stage == Stage::Done && stage::dir_of(app, want).is_dir()) {
        return;
    }
    u.stage = Stage::Running;
    drop(w);
    fetch(core.watch.clone(), app.to_path_buf(), base.to_path_buf(), want.to_string());
}

/// 配る版を裏で手元へ写す（1 本だけ。`Stage::Running` のあいだは `follow` が次を始めない）。
fn fetch(watch: Arc<Mutex<Watch>>, app: PathBuf, base: PathBuf, want: String) {
    let mark = move |watch: &Mutex<Watch>, s: Stage, why: String| {
        let mut w = watch.lock().unwrap_or_else(|e| e.into_inner());
        (w.update.stage, w.update.stage_why) = (s, why);
    };
    let back = watch.clone();
    let run = move || {
        let began = std::time::Instant::now();
        stage::sweep(&app, &want);
        let r = stage::stage(&base.join(paths::VERSIONS).join(&want), &stage::dir_of(&app, &want), &|_, _| {});
        let took = began.elapsed().as_millis();
        let (level, line) = match &r {
            Ok(_) => ("INFO", format!("UPDATE_STAGED want={want} ms={took}")),
            Err(e) => ("WARNING", format!("UPDATE_STAGE_FAILED want={want} ms={took} why={e}")),
        };
        applog::write(&paths::local_root(), level, &line);
        match r {
            Ok(_) => mark(&watch, Stage::Done, String::new()),
            Err(e) => mark(&watch, Stage::Failed, e),
        }
    };
    if let Err(e) = std::thread::Builder::new().name("release-stage".into()).spawn(run) {
        mark(&back, Stage::Failed, e.to_string());
    }
}

/// GET /api/release/update
pub(crate) fn get_update(core: &Core, _: &Ask, _: &[String]) -> Reply {
    let have = version::running(core);
    let w = core.watch.lock().unwrap_or_else(|e| e.into_inner());
    let u = &w.update;
    let stage = match u.stage {
        Stage::None => "none",
        Stage::Running => "running",
        Stage::Done => "done",
        Stage::Failed => "failed",
    };
    let back = !u.want.is_empty() && cmp(&u.want, &have) == Ordering::Less;
    Reply::json(
        200,
        &json!({"ok": true, "version": have, "want": u.want, "back": back, "news": u.news, "recommend": u.recommend,
                "stage": stage, "stageWhy": u.stage_why}),
    )
}

/// GET /api/release/titles … 更新履歴はそれまでの全部の版を持つので、置いてある中でいちばん新しい版の 1 つだけを読む。
pub(crate) fn get_titles(core: &Core, _: &Ask, _: &[String]) -> Reply {
    let Ok(base) = releasepub::base_dir(core) else { return Reply::pass() };
    let mut out = Map::new();
    if release::reachable(&base, REACH_SEC).0 {
        let base = Path::new(&base);
        let mut placed = placed_versions(base);
        placed.sort_by(|a, b| cmp(b, a));
        let newest = placed.iter().map(|v| changelog_of(base, v)).find(|l| !l.is_empty()).unwrap_or_default();
        for e in version::changelog().iter().chain(&newest) {
            if placed.iter().any(|v| v == text(e, "version")) {
                out.insert(text(e, "version").into(), json!(text(e, "title")));
            }
        }
    }
    Reply::json(200, &json!({"ok": true, "titles": out}))
}

/// POST /api/release/recommend … {on, note}。配る版を選び直すと外れる（release.json を書き直すため）。
pub(crate) fn post_recommend(core: &Core, ask: &Ask, _: &[String]) -> Reply {
    recommend(core, ask).unwrap_or_else(|_| Reply::pass())
}

fn recommend(core: &Core, ask: &Ask) -> R<Reply> {
    let data = crate::writer::body_object(ask, false)?;
    let on = data.get("on").is_some_and(pyish::truthy);
    let note: String = data.get("note").and_then(Value::as_str).unwrap_or("").split_whitespace().collect::<Vec<_>>().join(" ");
    let note: String = if note.is_empty() { NOTE_DEFAULT.into() } else { note.chars().take(NOTE_MAX).collect() };
    let base = releasepub::base_dir(core)?;
    let target = Path::new(&base).join("release.json");
    let Some(mut rel) = release_of(Path::new(&base)) else {
        return Ok(Reply::json(400, &json!({"ok": false, "error": "配る版がまだ決まっていません。先に配る版を選んでください。"})));
    };
    if on {
        rel.insert("recommend".into(), json!(note));
    } else {
        rel.remove("recommend");
    }
    if let Err(e) = releaseset::write_text(&target, &masters::dumps_indent1(&Value::Object(rel))) {
        return Ok(Reply::json(400, &json!({"ok": false, "error": format!("推奨を書けません: {}", releaseset::os_text(&e, &target))})));
    }
    core.log(&format!("RELEASE_RECOMMEND on={on}"));
    let _ = crate::releasewatch::check(core);
    Ok(Reply::json(200, &json!({"ok": true, "recommend": if on { note } else { String::new() }})))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn news_are_what_this_pc_has_not_seen_yet() {
        let all = |vs: &[&str]| vs.iter().map(|v| json!({"version": v})).collect::<Vec<_>>();
        let of = |have: &str, want: &str| {
            newer(all(&["2.10.0", "2.9.0", "2.8.0", "2.7.0"]), have, want)
                .iter()
                .map(|e| text(e, "version").to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(of("2.8.0", "2.10.0"), ["2.10.0", "2.9.0"]);
        assert_eq!(of("2.7.0", "2.9.0"), ["2.9.0", "2.8.0"], "配る版より新しい分は言わない");
        assert!(of("2.9.0", "2.8.0").is_empty(), "前の版へ戻すときは、変わることは無い");
    }
}
