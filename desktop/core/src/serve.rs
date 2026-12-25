//! 実行・待機キュー・状態・知らせの受け口（2.44.0〜）。lib/navi_web.py の run_all・run_one・cancel_run・execution-queue・
//! status・alerts・retries と同じ答えを返す。
//!
//! 実行役（runner.rs）が Core に載っているとき（窓は必ず載せる。`datarelay-core answer` は DATARELAY_RUNNER=rust のとき）だけ答える。
//! 読めない本文・設定の誤りは、400 を返す。
use crate::commands;
use crate::http::{Ask, Reply};
use crate::routes::Core;
use crate::runner::Runner;
use crate::{config, pyish};
use serde_json::{json, Map, Value};

fn bad(msg: &str) -> Reply {
    Reply::json(400, &json!({"error": msg}))
}

/// 本文を辞書として読む（request.get_json(silent=True) or {}）。読めない本文は空。辞書でない真の値は Python が落ちる形（400）。
fn body(ask: &Ask) -> Result<Map<String, Value>, Reply> {
    match serde_json::from_slice::<Value>(ask.body) {
        Ok(Value::Object(m)) => Ok(m),
        Ok(v) if pyish::truthy(&v) => Err(bad("'list' object has no attribute 'get'")),
        _ => Ok(Map::new()),
    }
}

fn no_store(mut r: Reply) -> Reply {
    r.headers.push(("Cache-Control".into(), "no-store".into()));
    r
}

fn queued_reply(item: &Map<String, Value>, position: usize, lines: i64) -> Reply {
    let joined = item.contains_key("joined");
    Reply::json(
        200,
        &json!({"ok": true, "queued": !joined, "joined": joined, "queue_id": item["id"], "position": position,
                "parallel_lines": lines, "job_names": item["job_names"]}),
    )
}

/// POST /api/run（全部、または job_ids の対象を、実行キューへ入れる。走っている実行があれば合流する）。
pub(crate) fn post_run(core: &Core, ask: &Ask, _: &[String]) -> Reply {
    let Some(r) = core.runner() else { return Reply::pass() };
    let data = match body(ask) {
        Ok(d) => d,
        Err(e) => return e,
    };
    let Ok(cfg) = config::read(core) else { return bad("設定を読めませんでした") };
    let lines = commands::clamp_lines(data.get("parallel_lines").or(Some(&json!(1))), &cfg, 1);
    let ids: Vec<String> = data.get("job_ids").and_then(Value::as_array).into_iter().flatten().map(pyish::py_str).collect();
    match r.enqueue(core, &ids, "manual", Some(&json!(lines)), 0) {
        Ok((item, pos)) => queued_reply(&item, pos, lines),
        Err(e) => bad(&e),
    }
}

/// POST /api/run/<job_id>（1件だけ。並列ライン数は 1）。
pub(crate) fn post_run_one(core: &Core, _: &Ask, params: &[String]) -> Reply {
    let Some(r) = core.runner() else { return Reply::pass() };
    match r.enqueue(core, std::slice::from_ref(&params[0]), "manual-single", Some(&json!(1)), 0) {
        Ok((item, pos)) => queued_reply(&item, pos, 1),
        Err(e) => bad(&e),
    }
}

/// POST /api/run/cancel（待機キューを空にし、走っていれば中断する）。
/// 本文に ids（対象の id の並び）があれば、その対象だけを止める。無ければ、いまの実行と待っている実行を全部止める。
pub(crate) fn post_cancel(core: &Core, ask: &Ask, _: &[String]) -> Reply {
    let Some(r) = core.runner() else { return Reply::pass() };
    let Ok(body) = crate::writer::body_object(ask, false) else {
        return Reply::json(400, &json!({"error": "止める対象を読めません"}));
    };
    if let Some(ids) = body.get("ids") {
        let ids: std::collections::BTreeSet<String> = ids.as_array().into_iter().flatten().map(pyish::py_str).collect();
        let (stopping, dropped) = r.stop_jobs(&ids);
        core.log(&format!("CANCEL_REQUESTED_JOBS stopping={stopping} queue_dropped={dropped}"));
        return Reply::json(200, &json!({"ok": true, "stopping": stopping, "queue_dropped": dropped}));
    }
    let (running, cleared, workers) = r.cancel();
    if running {
        core.log(&format!("CANCEL_REQUESTED workers_terminated={workers} queue_cleared={cleared}"));
    } else {
        core.log(&format!("CANCEL_REQUESTED_IDLE queue_cleared={cleared}"));
    }
    Reply::json(
        200,
        &json!({"ok": true, "was_running": running, "workers_terminated": if running { workers } else { 0 }, "queue_cleared": cleared}),
    )
}

/// GET /api/execution-queue。
pub(crate) fn get_queue(core: &Core, _: &Ask, _: &[String]) -> Reply {
    let Some(r) = core.runner() else { return Reply::pass() };
    no_store(Reply::json(200, &r.lock_cmds(|c| c.snapshot())))
}

/// DELETE /api/execution-queue/<queue_id>（待っている指令だけ消せる）。
pub(crate) fn delete_queue(core: &Core, _: &Ask, params: &[String]) -> Reply {
    let Some(r) = core.runner() else { return Reply::pass() };
    match r.lock_cmds(|c| c.delete(&params[0])) {
        Some(removed) => {
            core.log(&format!("COMMAND_QUEUE_DELETE id={} jobs={}", params[0], pyish::py_str(&removed["job_names"])));
            Reply::json(200, &json!({"ok": true}))
        }
        None => Reply::json(409, &json!({"error": "実行中または対象が見つかりません"})),
    }
}

/// POST /api/execution-queue/<queue_id>/move（direction が up なら1つ前へ、それ以外は1つ後ろへ）。
pub(crate) fn post_queue_move(core: &Core, ask: &Ask, params: &[String]) -> Reply {
    let Some(r) = core.runner() else { return Reply::pass() };
    let data = match body(ask) {
        Ok(d) => d,
        Err(e) => return e,
    };
    let direction = data.get("direction").cloned().unwrap_or(Value::Null);
    match r.lock_cmds(|c| c.move_item(&params[0], &direction)) {
        Some(()) => {
            core.log(&format!("COMMAND_QUEUE_MOVE id={} direction={}", params[0], pyish::py_str(&direction)));
            Reply::json(200, &json!({"ok": true}))
        }
        None => Reply::json(404, &json!({"error": "待機キューにありません"})),
    }
}

/// GET /api/status。
pub(crate) fn get_status(core: &Core, _: &Ask, _: &[String]) -> Reply {
    let Some(r) = core.runner() else { return Reply::pass() };
    // 受け付けたが実行中になる前の指令（待機キュー〜流し始めの準備）。画面はこの間「開始中」を出し続ける（上限で戻さない）
    let mut st = r.status();
    let pending = r.pending_ids();
    st.insert("run_pending".into(), json!(!pending.is_empty()));
    st.insert("run_pending_ids".into(), json!(pending));
    let mut reply = Reply::json(200, &Value::Object(st));
    reply.headers.push(("Cache-Control".into(), "no-store, no-cache, must-revalidate, max-age=0".into()));
    reply
}

/// GET /api/alerts（未確認の知らせと、待機中の取り直し。Python が積んだ知らせも含める）。
pub(crate) fn get_alerts(core: &Core, _: &Ask, _: &[String]) -> Reply {
    let Some(r): Option<&std::sync::Arc<Runner>> = core.runner() else { return Reply::pass() };
    Reply::json(200, &r.alerts_view())
}

/// POST /api/alerts/ack（読んだ知らせを消す。ids が無ければ全部）。
pub(crate) fn post_alerts_ack(core: &Core, ask: &Ask, _: &[String]) -> Reply {
    let Some(r) = core.runner() else { return Reply::pass() };
    let data = match body(ask) {
        Ok(d) => d,
        Err(e) => return e,
    };
    let ids: Vec<Value> = data.get("ids").and_then(Value::as_array).cloned().unwrap_or_default();
    let (removed, count) = r.ack(&ids);
    Reply::json(200, &json!({"ok": true, "removed": removed, "count": count}))
}

/// POST /api/retries/cancel（待機中の取り直しを取り消す）。
pub(crate) fn post_retries_cancel(core: &Core, _: &Ask, _: &[String]) -> Reply {
    let Some(r) = core.runner() else { return Reply::pass() };
    let n = r.lock_cmds(|c| c.cancel_retries());
    core.log(&format!("RETRY_CANCELLED count={n}"));
    Reply::json(200, &json!({"ok": true, "cancelled": n}))
}
