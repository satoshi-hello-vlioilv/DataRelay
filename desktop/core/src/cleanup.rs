//! 終わる前の後始末。サーバーを終えるとき・版を替えるときに呼ぶ。
//!
//! 待機キューを空にして予定を受けなくし → 走っている実行を中断して止まるまで待ち → 分け方を試す測りを止め →
//! 裏の書き戻しを待って残りを書き戻す。プロセスは終わらせない（終わらせるのは呼んだ側）。
//!
//! 止める口が無いもの（調べもの・影実行の子のプロセス）は、ここでは止めない。

use crate::routes::Core;
use crate::splitbatch;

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
    fn idle_core_has_nothing_running() {
        let core = Core::new();
        assert!(!core.cleanup("test", 0.0));
    }
}
