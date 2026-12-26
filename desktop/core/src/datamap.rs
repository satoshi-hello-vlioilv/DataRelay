//! 作ったデータの日ごとの集計（2.266.0〜。`made_daily`）と、「データの地図」の受け口。
//!
//! 実行の記録（run_history）は直近 2000 件だけなので、1 時間ごとの対象が多いと数日しか残らない。どんな物を・どれだけ・どのくらいの頻度で
//! 作っているかを長く見るには足りないので、対象・形式・日ごとに 1 行へまとめて、1 年あまり残す。
//!
//! 大きさは、実行がうまく終わったあとに、できているファイルを見て足す（共有フォルダーは返事が遅いことがあるので、裏の糸で行う）。
//! `sized` は大きさまで分かった回数。2.265.0 までの記録（settings_init の移行で移した分）と、見に行けなかった回は、回数だけが増える。
use crate::config::Pass;
use crate::http::{Ask, Reply};
use crate::runs::JobRecord;
use crate::{applog, config, outputs, pyish, routes::Core, writer};
use chrono::Duration;
use rusqlite::types::Value as Sql;
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// 残す日数。1 年の動きを見るのに、比べる前の月の分を足す。
const KEEP_DAYS: i64 = 400;

/// うまく終わった実行を、その日の行へ足す（裏で。失敗しても、実行の結果には関わらない）。
pub fn note(core: &Core, r: &JobRecord) {
    let id = pyish::py_str(&r.job_id);
    // 公開できずに待っている物（published が偽）は、まだできていない
    if r.status != "ok" || id.is_empty() || r.metrics.get("published") == Some(&Value::Bool(false)) {
        return;
    }
    let (Some(core), name, rows, day) = (core.me(), pyish::py_str(&r.job_name), r.rows.as_i64(), core.now().date()) else { return };
    std::thread::spawn(move || {
        let made = sizes(&core, &id);
        let oldest = (day - Duration::days(KEEP_DAYS)).to_string();
        let done = writer::transact(&core, |tx, _| {
            for (format, bytes) in &made {
                tx.execute(
                    "INSERT INTO made_daily(day,job_id,format,job_name,runs,sized,rows,bytes) VALUES(?1,?2,?3,?4,1,?5,?6,?7) \
                     ON CONFLICT(day,job_id,format) DO UPDATE SET job_name=?4,runs=runs+1,sized=sized+?5,rows=coalesce(?6,rows),bytes=bytes+?7",
                    rusqlite::params![day.to_string(), id, format, name, i64::from(bytes.is_some()), rows, bytes.unwrap_or(0)],
                )
                .map_err(|_| Pass)?;
            }
            tx.execute("DELETE FROM made_daily WHERE day<?", [&oldest]).map_err(|_| Pass)?;
            Ok(())
        });
        match done {
            Ok(()) => writer::mark_dirty(&core),
            Err(_) => core.log(&format!("DATA_MAP_NOTE_FAILED job={name}")),
        }
    });
}

/// できているファイルの大きさを、形式ごとに合わせる。見に行けなければ、形式も大きさも分からない 1 行。
fn sizes(core: &Core, id: &str) -> BTreeMap<String, Option<i64>> {
    let mut out: BTreeMap<String, Option<i64>> = BTreeMap::new();
    for f in outputs::find(core, Some(id)).unwrap_or_default().into_iter().flat_map(|j| j.files) {
        if let Ok(m) = std::fs::metadata(&f.path) {
            let sum = out.entry(f.format.into()).or_default();
            *sum = Some(sum.unwrap_or(0) + i64::try_from(m.len()).unwrap_or(i64::MAX));
        }
    }
    if out.is_empty() {
        out.insert(String::new(), None);
    }
    out
}

/// GET /api/data-map?days=30 … きょうまでの日ごとの集計。大きさは、いまあるファイルの大きさ（/api/server/outputs）と画面で合わせる。
pub(crate) fn get_data_map(core: &Core, ask: &Ask, _: &[String]) -> Reply {
    let days = applog::query_arg(ask.query, "days").and_then(|s| s.parse::<i64>().ok()).unwrap_or(30).clamp(1, KEEP_DAYS);
    let today = core.now().date();
    let from = (today - Duration::days(days - 1)).to_string();
    let read = config::read_with(core, |_, c| {
        config::rows(
            c,
            "SELECT day,job_id,job_name,format,runs,sized,rows,bytes FROM made_daily WHERE day>=? AND day<=? ORDER BY day,job_id,format",
            &[Sql::Text(from.clone()), Sql::Text(today.to_string())],
        )
    });
    match read {
        Ok((_, made)) => Reply::json(200, &json!({"ok": true, "from": from, "today": today.to_string(), "days": days, "made": made})),
        Err(_) => Reply::pass(),
    }
}
