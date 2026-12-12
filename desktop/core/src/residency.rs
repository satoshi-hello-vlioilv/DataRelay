//! 常駐を続ける理由（GET /api/residency）と、いま裏で走っているもの（GET /api/background-tasks）。
//!
//! Python の `app.residency_reason`・`tray_status_text`・`lib/navi_web.py` の background_tasks と同じ答えを、実行役（Rust）の状態から作る。
//! 窓が × を押されたとき・通知領域の文言を更新するときに聞く。
//! - 実行役が載っていなければ、実行の状態は Python が持つので答えずに回す（`/api/residency`）。
//! - 分け方を試す（影実行・速さの測定）と、設定の裏の書き戻しは、まだ Python のメモリにある状態。中身（Python）へ聞く。
//!   中身が居なければ、走っていない物として扱う。
//! - 調べものは Rust が持つ（inspecttask）。

use crate::config::{self, Pass};
use crate::http::{Ask, Reply};
use crate::routes::Core;
use crate::{inspecttask, pyish};
use serde_json::{json, Value};

/// Python が持つ「裏で走っている物」のうち、分け方を試す物（batch・trial）の一覧と、設定の書き戻しの件数。
/// 中身（Python）が居ない・答えない・形が違うときは、無いものとして扱う。
///
/// Rust が影実行を動かしている間（splitbatch）は、その一覧を先に載せる（実行役が Rust のとき、状態は Rust の Core が持つ）。
pub(crate) fn python_tasks(core: &Core) -> (Vec<Value>, i64) {
    let mut tasks = crate::splitbatch::running_entries(core);
    let Some(v) = core.ask_peer("GET", "/api/background-tasks") else { return (tasks, 0) };
    let from_python: Vec<Value> = v
        .get("tasks")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|t| matches!(t.get("type").and_then(Value::as_str), Some("batch" | "trial")))
        .cloned()
        .collect();
    tasks.extend(from_python);
    (tasks, v.get("settings_flush").and_then(Value::as_i64).unwrap_or(0))
}

/// 分け方を試している最中か（Python の `split_batch_state.running or split_trial_state.running`）。
pub(crate) fn trying(core: &Core) -> bool {
    !python_tasks(core).0.is_empty()
}

/// 有効な予定がひとつでもあるか（Python の any_enabled_schedule_exists）。設定を読めなければ Pass（Python が決める）。
fn any_enabled_schedule(core: &Core) -> Result<bool, Pass> {
    let cfg = config::read(core)?;
    Ok(cfg.get("jobs").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_object).any(|j| {
        j.get("enabled").is_some_and(pyish::truthy)
            && j.get("schedules")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_object)
                .any(|r| r.get("enabled").is_some_and(pyish::truthy))
    }))
}

/// 常駐を続ける理由。無ければ空文字（＝終了してよい）。
fn reason(core: &Core, running: bool, queued: usize) -> Result<String, Pass> {
    if running {
        return Ok("処理を実行中".into());
    }
    if queued > 0 {
        return Ok(format!("実行キュー {queued}件が待機中"));
    }
    if any_enabled_schedule(core)? {
        return Ok("自動実行の予定あり".into());
    }
    // 影実行（分け方を探す・まとめて試す）は status の running を触らない。見落とすとタブを閉じただけで終わってしまう
    if trying(core) {
        return Ok("分け方を試しています".into());
    }
    Ok(String::new())
}

fn num(v: Option<&Value>) -> i64 {
    v.and_then(Value::as_i64).unwrap_or(0)
}

/// GET /api/residency
pub(crate) fn get_residency(core: &Core, _: &Ask, _: &[String]) -> Reply {
    let Some(runner) = core.runner() else { return Reply::pass() };
    let (running, queued) = (runner.is_running(), runner.pending_count());
    let Ok(why) = reason(core, running, queued) else { return Reply::pass() };
    let status_text = if running {
        let st = runner.status();
        format!("実行中 {}/{}", num(st.get("completed_jobs")), num(st.get("total_jobs")))
    } else if why.is_empty() {
        "待機中".to_string()
    } else {
        why.clone()
    };
    Reply::json(200, &json!({"ok": true, "reason": why, "running": running, "queued": queued, "status_text": status_text}))
}

/// GET /api/background-tasks
pub(crate) fn get_background_tasks(core: &Core, _: &Ask, _: &[String]) -> Reply {
    let (trials, flush) = python_tasks(core);
    let mut tasks = inspecttask::running_entries(core);
    tasks.extend(trials);
    Reply::json(200, &json!({"ok": true, "count": tasks.len(), "tasks": tasks, "settings_flush": flush}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::{Env, Runner};
    use std::sync::Arc;
    use std::time::Duration;

    fn core_with(running: bool, queued: usize, peer: Option<crate::Peer>) -> Core {
        let core = Core::new();
        let env = Env { python: "python".into(), program_root: ".".into(), work: ".".into(), tick: Duration::from_millis(100) };
        let runner: Arc<Runner> = Runner::new("t", env);
        if running {
            let mut st = runner.status();
            st.insert("running".into(), json!(true));
            st.insert("completed_jobs".into(), json!(2));
            st.insert("total_jobs".into(), json!(5));
            runner.set_status(st);
        }
        runner.lock_cmds(|c| {
            for _ in 0..queued {
                c.queue.push(serde_json::Map::new());
            }
        });
        core.set_runner(runner);
        if let Some(p) = peer {
            core.set_peer(p);
        }
        core
    }

    fn ask() -> Ask<'static> {
        Ask { method: "GET", path: "/", query: "", headers: vec![], body: b"" }
    }

    fn body(r: Reply) -> Value {
        assert_eq!(r.status, 200);
        serde_json::from_slice(&r.body).unwrap()
    }

    fn peer(v: Value) -> crate::Peer {
        Box::new(move |_, _, _| Some((200, v.clone())))
    }

    #[test]
    fn running_and_queued_come_before_anything_else() {
        let a = body(get_residency(&core_with(true, 1, None), &ask(), &[]));
        assert_eq!((a["reason"].as_str(), a["running"].as_bool(), a["queued"].as_u64()), (Some("処理を実行中"), Some(true), Some(1)));
        assert_eq!(a["status_text"], "実行中 2/5");
        let b = body(get_residency(&core_with(false, 3, None), &ask(), &[]));
        assert_eq!((b["reason"].as_str(), b["status_text"].as_str()), (Some("実行キュー 3件が待機中"), Some("実行キュー 3件が待機中")));
    }

    #[test]
    fn without_a_runner_python_answers() {
        assert_eq!(get_residency(&Core::new(), &ask(), &[]).status, 0, "実行役が無ければ Python が決める（回す）");
    }

    #[test]
    fn trying_is_taken_from_python_and_inspects_are_not_counted() {
        let only_inspect = json!({"tasks": [{"type": "inspect"}], "settings_flush": 0});
        assert!(!trying(&core_with(false, 0, Some(peer(only_inspect)))));
        let batch = json!({"tasks": [{"type": "inspect"}, {"type": "batch"}], "settings_flush": 0});
        assert!(trying(&core_with(false, 0, Some(peer(batch)))));
        assert!(!trying(&core_with(false, 0, None)), "中身が居なければ走っていない");
    }

    #[test]
    fn background_tasks_joins_python_trials_and_the_flush_count() {
        let v = json!({"tasks": [{"type": "inspect", "kind": "x"}, {"type": "trial", "kind": "trial"}], "settings_flush": 2});
        let a = body(get_background_tasks(&core_with(false, 0, Some(peer(v))), &ask(), &[]));
        assert_eq!((a["count"].as_u64(), a["settings_flush"].as_i64()), (Some(1), Some(2)));
        assert_eq!(a["tasks"][0]["type"], "trial", "Python の調べものは数えない（Rust の調べものを使う）");
        let none = body(get_background_tasks(&Core::new(), &ask(), &[]));
        assert_eq!(none, json!({"ok": true, "count": 0, "tasks": [], "settings_flush": 0}));
    }
}
