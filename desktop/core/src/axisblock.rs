//! 実行で分かったことの後始末（app.py の block_row_axis・drop_split_plans）。
//!   - block_row_axis    … サーバーに拒否された軸を覚えておく（次からその軸を選ばない）
//!   - drop_split_plans  … 実行で失敗した分け方の割り当てを取り下げる
//!
//! どちらも設定の写し（app_settings.sqlite3）へ 1 つの取引で書き、書き終えてから記録へ 1 行残す（Python と同じ順）。
//! 書けなかったとき（写しを Python が読み替える場面など）は Err を返す。呼ぶ側が Python へ回すか、失敗として扱う。

use crate::config::Pass;
use crate::routes::Core;
use crate::{applog, paths, runs, writer};
use rusqlite::params;

/// Python の `str(x)[:n]`（字数で切る）。
fn head_chars(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// block_row_axis。軸の名前が空なら何もしない（false）。書けたら true。
pub fn block_row_axis(
    core: &Core,
    rne_path: &str,
    axis_name: &str,
    reason: &str,
    server_message: &str,
    parts: i64,
    values: i64,
) -> Result<bool, Pass> {
    if axis_name.is_empty() {
        return Ok(false);
    }
    let key = runs::rne_key(rne_path);
    let at = core.now().format("%Y-%m-%dT%H:%M:%S").to_string();
    writer::transact(core, |tx, _| {
        tx.execute(
            "INSERT OR REPLACE INTO rne_axis_blocks(rne_key,axis_name,rne_path,parts,reason,server_message,values_count,blocked_at) VALUES(?,?,?,?,?,?,?,?)",
            params![key, axis_name, rne_path, parts, reason, head_chars(server_message, 400), values, at],
        )
        .map_err(|_| Pass)?;
        Ok(())
    })?;
    writer::mark_dirty(core);
    applog::write(
        &paths::local_root(),
        "WARNING",
        &format!(
            "ROW_AXIS_BLOCKED rne={rne_path} 軸={axis_name} 値={values}種 {parts}分割 理由={reason} サーバー={}（次からこの軸は選びません）",
            head_chars(server_message, 120)
        ),
    );
    Ok(true)
}

/// drop_split_plans。取り下げた件数を返す（0 なら記録は残さない）。
pub fn drop_split_plans(core: &Core, rne_path: &str, reason: &str) -> Result<usize, Pass> {
    let key = runs::rne_key(rne_path);
    let n = writer::transact(core, |tx, _| tx.execute("DELETE FROM split_plans WHERE rne_key=?", params![key]).map_err(|_| Pass))?;
    writer::mark_dirty(core);
    if n > 0 {
        applog::write(&paths::local_root(), "WARNING", &format!("SPLIT_PLAN_DROP rne={rne_path} removed={n} reason={reason}"));
    }
    Ok(n)
}
