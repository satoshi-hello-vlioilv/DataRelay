//! 終わる前の後始末（POST /api/app-cleanup。app.prepare_exit の、Rust が持つ分）。
//!
//! 画面の「終了」・通知領域の「終了」・× で終わるとき、窓が頼む（窓は Rust の `Core::cleanup` を直に呼ぶ。この受け口は、同じ後始末を HTTP で頼まれたときの入口）。
//! 順番は Python と同じ: 待機キューを空にして予定を受けなくし → 走っている実行を中断して止まるまで待ち → 分け方を試す測りを止め →
//! 裏の書き戻しを待って残りを書き戻す。プロセスは終わらせない（終わらせるのは窓）。
//!
//! 止める口が無いもの（調べもの・影実行の子のプロセス）は、ここでは止めない。

use crate::http::{Ask, Reply};
use crate::routes::Core;
use crate::{pyish, splitbatch};
use serde_json::{json, Value};

/// 待つ秒数の既定と上限（app_cleanup の wait）。
const WAIT_DEFAULT: f64 = 30.0;
const WAIT_MAX: f64 = 60.0;

/// `max(0.0, min(60.0, float(x or 30)))`。float にできない値は既定（Python の except）。
fn wait_of(v: Option<&Value>) -> f64 {
    let raw = match v {
        Some(v) if pyish::truthy(v) => match v {
            Value::Number(n) => n.as_f64(),
            Value::Bool(b) => Some(f64::from(u8::from(*b))),
            Value::String(s) => s.trim().parse::<f64>().ok(),
            _ => None,
        },
        _ => Some(WAIT_DEFAULT),
    };
    let x = raw.unwrap_or(WAIT_DEFAULT);
    // min(60.0, x) は x が NaN のとき 60.0（比べが偽のまま先頭を残す）。Python の並びと同じに書く
    let m = if x < WAIT_MAX { x } else { WAIT_MAX };
    if m > 0.0 {
        m
    } else {
        0.0
    }
}

/// POST /api/app-cleanup
pub(crate) fn post_cleanup(core: &Core, ask: &Ask, _: &[String]) -> Reply {
    let Ok(data) = crate::writer::body_object(ask, false) else { return Reply::pass() };
    let wait = wait_of(data.get("wait_seconds"));
    let source: String = match data.get("source") {
        Some(v) if pyish::truthy(v) => pyish::py_str(v),
        _ => "desktop-quit".to_string(),
    }
    .chars()
    .take(40)
    .collect();
    let still = core.cleanup(&source, wait);
    Reply::json(200, &json!({"ok": true, "still_running": still}))
}

impl Core {
    /// 終わる前の後始末。待ち切っても実行中のままだったか、を返す。
    pub fn cleanup(&self, source: &str, wait_seconds: f64) -> bool {
        let mut still = false;
        if let Some(run) = self.runner() {
            still |= run.prepare_exit(self, wait_seconds);
        }
        still |= splitbatch::stop_for_exit(self, wait_seconds);
        // 保存した設定の、裏の書き戻しを待つ（残っていれば書き戻す）
        self.settle_writes(source);
        still
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wait_follows_python() {
        assert_eq!(wait_of(None), 30.0);
        assert_eq!(wait_of(Some(&json!(0))), 30.0, "0 は偽なので既定");
        assert_eq!(wait_of(Some(&json!(5))), 5.0);
        assert_eq!(wait_of(Some(&json!(500))), 60.0);
        assert_eq!(wait_of(Some(&json!(-3))), 0.0);
        assert_eq!(wait_of(Some(&json!("7.5"))), 7.5);
        assert_eq!(wait_of(Some(&json!("abc"))), 30.0, "float にできない値は既定");
        assert_eq!(wait_of(Some(&json!([1]))), 30.0);
        assert_eq!(wait_of(Some(&json!(true))), 1.0);
        assert_eq!(wait_of(Some(&json!("nan"))), 60.0);
    }

    #[test]
    fn idle_core_has_nothing_running() {
        let core = Core::new();
        assert!(!core.cleanup("test", 0.0));
    }
}
