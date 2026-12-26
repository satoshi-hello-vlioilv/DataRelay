//! 処理が途中で落ちた（panic した）ときの決まり。
//!
//! 1 人の問い合わせで落ちても、サーバー全体は止めない（その問い合わせだけを 500 で返す）。exe は、そのために
//! 巻き戻せる形で作る（desktop/Cargo.toml の [profile.release] に panic = "abort" を書かない）。
//! 予定を見る係・実行役など、裏でずっと動く物が落ちたときは、プロセスごと終える。その係だけが止まったまま、動いて見えるのを防ぐ。

use datarelay_core::version::local_time;
use std::io::Write;
use std::path::Path;
use std::time::SystemTime;

/// 問い合わせに答える糸の名前（main が通信の係を起こすときに付ける）。
pub const WEB: &str = "web";

/// この糸が落ちたら、プロセスごと終えるか。
fn ends_all(thread: Option<&str>) -> bool {
    thread != Some(WEB)
}

/// 落ちた場所を logs\crash.log に残す。中身の値が混ざることのある文は、ファイルには書かず、標準エラーにだけ出す。
/// ふだんのログ（app.log）は使わない。その書き込みの途中で落ちると、錠を待って固まるため。
pub fn watch(home: &Path) {
    let file = home.join("logs").join("crash.log");
    std::panic::set_hook(Box::new(move |p| {
        let at = p.location().map_or("?".to_string(), |l| format!("{}:{}", l.file(), l.line()));
        let thread = std::thread::current();
        let all = ends_all(thread.name());
        let when = local_time(SystemTime::now(), "%Y-%m-%d %H:%M:%S");
        let what = if all { "サーバーを終えます" } else { "この問い合わせだけを止めました" };
        eprintln!("{when} 処理が途中で落ちました（{what}）: {p}");
        let _ = file.parent().map(std::fs::create_dir_all);
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&file) {
            let _ = writeln!(f, "{when} {} {at}", if all { "EXIT" } else { "KEPT" });
        }
        if all {
            std::process::abort();
        }
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_requests_are_survived() {
        assert_eq!((ends_all(Some(WEB)), ends_all(Some("main")), ends_all(None)), (false, true, true));
    }
}
