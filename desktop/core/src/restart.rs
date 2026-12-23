//! いま開き直してよいか（app.restart_block_reason）と、窓が開き直す前に聞く GET /api/release/restart-check。
//!
//! 断る理由（先に当たった物）: 実行中・実行キューに待ちがある・分け方を試している（影実行・速さの測定）・版を置いている最中。
//! 自動実行の予定があるだけなら開き直してよい（窓がすぐ戻る）。

use crate::config::Pass;
use crate::http::{Ask, Reply};
use crate::routes::Core;
use serde_json::json;

/// いま開き直してはいけない理由（無ければ空文字）。実行役が無いときは Pass。
pub(crate) fn block_reason(core: &Core) -> Result<String, Pass> {
    let runner = core.runner().ok_or(Pass)?;
    if runner.is_running() {
        return Ok("処理を実行中です".into());
    }
    let queued = runner.pending_count();
    if queued > 0 {
        return Ok(format!("実行キュー {queued}件が待機中です"));
    }
    if crate::splitbatch::running(core) {
        return Ok("分け方を試しています".into());
    }
    if crate::releasepub::publishing() {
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

    fn core_with(running: bool, queued: usize) -> Core {
        let core = Core::new();
        let env = Env { worker: "worker".into(), program_root: ".".into(), work: ".".into(), tick: Duration::from_millis(100) };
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
        core
    }

    #[test]
    fn idle_is_ok_and_a_missing_runner_is_undecided() {
        assert_eq!(block_reason(&core_with(false, 0)).ok(), Some(String::new()));
        assert!(block_reason(&Core::new()).is_err(), "実行役が無ければ、実行の状態が分からないので決めない");
    }

    #[test]
    fn running_and_queued_come_first_in_that_order() {
        assert_eq!(block_reason(&core_with(true, 2)).ok().as_deref(), Some("処理を実行中です"));
        assert_eq!(block_reason(&core_with(false, 3)).ok().as_deref(), Some("実行キュー 3件が待機中です"));
    }
}
