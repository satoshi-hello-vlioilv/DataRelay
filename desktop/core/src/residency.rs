//! 常駐を続ける理由（GET /api/residency）と、いま裏で走っているもの（GET /api/background-tasks）。
//!
//! Python の `app.residency_reason`・`tray_status_text`・`lib/navi_web.py` の background_tasks と同じ答えを、実行役（Rust）の状態から作る。
//! 窓が × を押されたとき・通知領域の文言を更新するときに聞く。

use crate::config::{self, Pass};
use crate::http::{Ask, Reply};
use crate::routes::Core;
use crate::{inspecttask, pyish, splitbatch};
use serde_json::{json, Value};

/// 有効な予定がひとつでもあるか（Python の any_enabled_schedule_exists）。設定を読めなければ Pass。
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
    if splitbatch::running(core) {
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
    let mut tasks = inspecttask::running_entries(core);
    tasks.extend(splitbatch::running_entries(core));
    Reply::json(200, &json!({"ok": true, "count": tasks.len(), "tasks": tasks, "settings_flush": i64::from(core.writes.waiting())}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::{Env, Runner};
    use std::sync::Arc;
    use std::time::Duration;

    fn core_with(running: bool, queued: usize) -> Core {
        let core = Core::new();
        let env = Env { worker: "worker".into(), program_root: ".".into(), work: ".".into(), tick: Duration::from_millis(100) };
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
        core
    }

    fn ask() -> Ask<'static> {
        Ask { method: "GET", path: "/", query: "", headers: vec![], body: b"" }
    }

    fn body(r: Reply) -> Value {
        assert_eq!(r.status, 200);
        serde_json::from_slice(&r.body).unwrap()
    }

    #[test]
    fn running_and_queued_come_before_anything_else() {
        let a = body(get_residency(&core_with(true, 1), &ask(), &[]));
        assert_eq!((a["reason"].as_str(), a["running"].as_bool(), a["queued"].as_u64()), (Some("処理を実行中"), Some(true), Some(1)));
        assert_eq!(a["status_text"], "実行中 2/5");
        let b = body(get_residency(&core_with(false, 3), &ask(), &[]));
        assert_eq!((b["reason"].as_str(), b["status_text"].as_str()), (Some("実行キュー 3件が待機中"), Some("実行キュー 3件が待機中")));
    }

    #[test]
    fn without_a_runner_it_is_undecided() {
        assert_eq!(get_residency(&Core::new(), &ask(), &[]).status, 0, "実行役が無ければ、実行の状態が分からないので決めない");
    }

    #[test]
    fn nothing_runs_behind_a_new_core() {
        let none = body(get_background_tasks(&Core::new(), &ask(), &[]));
        assert_eq!(none, json!({"ok": true, "count": 0, "tasks": [], "settings_flush": 0}));
    }
}
