//! いま開き直してよいか（app.restart_block_reason）と、窓が開き直す前に聞く GET /api/release/restart-check。
//!
//! 断る理由（先に当たった物）: 実行中・実行キューに待ちがある・分け方を試している（影実行・速さの測定）・版を置いている最中。
//! 自動実行の予定があるだけなら開き直してよい（窓がすぐ戻る）。
//! 実行役は Rust が持つ（載っていなければ Python が全部決めるので、この受け口は答えずに回す）。分け方を試す・版を置く、は
//! まだ Python が動かす状態なので、中身（Python）へ聞く口があれば、Python 自身の「裏で走っている物」の答えで知る。

use crate::config::Pass;
use crate::http::{Ask, Reply};
use crate::routes::Core;
use serde_json::{json, Value};

/// いま開き直してはいけない理由（無ければ空文字）。実行役が無いときは Pass（実行の状態は Python が持っている）。
pub(crate) fn block_reason(core: &Core) -> Result<String, Pass> {
    let runner = core.runner().ok_or(Pass)?;
    if runner.is_running() {
        return Ok("処理を実行中です".into());
    }
    let queued = runner.pending_count();
    if queued > 0 {
        return Ok(format!("実行キュー {queued}件が待機中です"));
    }
    // 分け方を試している最中（Python の側の状態）。裏で走っている物の一覧に「batch」「trial」が出る
    let tasks = core.ask_peer("GET", "/api/background-tasks");
    let trying = tasks
        .as_ref()
        .and_then(|v| v.get("tasks"))
        .and_then(Value::as_array)
        .is_some_and(|a| a.iter().any(|t| matches!(t.get("type").and_then(Value::as_str), Some("batch" | "trial"))));
    if trying {
        return Ok("分け方を試しています".into());
    }
    let publishing = crate::releasepub::publishing()
        || core
            .ask_peer("GET", "/api/release/progress")
            .and_then(|v| v.get("state").and_then(Value::as_str).map(|s| s == "running"))
            .unwrap_or(false);
    if publishing {
        return Ok("版を置いている最中です".into());
    }
    Ok(String::new())
}

/// GET /api/release/restart-check … 窓が開き直す前に聞く。
pub(crate) fn get_check(core: &Core, _: &Ask, _: &[String]) -> Reply {
    match block_reason(core) {
        Ok(why) => Reply::json(200, &json!({"ok": why.is_empty(), "reason": why})),
        Err(_) => Reply::pass(),
    }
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

    fn peer(tasks: Value, progress: Value) -> crate::Peer {
        Box::new(move |_, path, _| Some((200, if path == "/api/background-tasks" { tasks.clone() } else { progress.clone() })))
    }

    #[test]
    fn idle_is_ok_and_a_missing_runner_is_passed() {
        assert_eq!(block_reason(&core_with(false, 0, None)).ok(), Some(String::new()));
        assert!(block_reason(&Core::new()).is_err(), "実行役が無ければ、実行の状態は Python が持つので答えない");
    }

    #[test]
    fn running_and_queued_come_first_in_that_order() {
        assert_eq!(block_reason(&core_with(true, 2, None)).ok().as_deref(), Some("処理を実行中です"));
        assert_eq!(block_reason(&core_with(false, 3, None)).ok().as_deref(), Some("実行キュー 3件が待機中です"));
    }

    #[test]
    fn python_held_states_are_asked_for() {
        let trying = json!({"tasks": [{"type": "inspect"}, {"type": "batch"}]});
        assert_eq!(
            block_reason(&core_with(false, 0, Some(peer(trying, json!({"state": "idle"}))))).ok().as_deref(),
            Some("分け方を試しています")
        );
        let trial = json!({"tasks": [{"type": "trial"}]});
        assert_eq!(block_reason(&core_with(false, 0, Some(peer(trial, json!({}))))).ok().as_deref(), Some("分け方を試しています"));
        let inspecting = json!({"tasks": [{"type": "inspect"}]});
        assert_eq!(
            block_reason(&core_with(false, 0, Some(peer(inspecting.clone(), json!({"state": "running"}))))).ok().as_deref(),
            Some("版を置いている最中です")
        );
        assert_eq!(
            block_reason(&core_with(false, 0, Some(peer(inspecting, json!({"state": "done"}))))).ok().as_deref(),
            Some(""),
            "調べものだけなら開き直してよい"
        );
    }
}
