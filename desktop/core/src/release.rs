//! 配布と更新の共通の道具（lib/navi_release.py）。置き場に届くか・このアプリの置き方。
//! 版を置く・配る版を決める・各 PC の名乗りなど、置き場を読み書きする部分は、段を分けてここへ足していく。

use crate::paths;
use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;

/// このアプリの置き方。installed＝配布の置き場から写した／app＝共有から直に動かす／dev＝作る途中（.git がある）（app.release_place）。
pub fn place_kind(program_root: &Path) -> &'static str {
    if paths::installed(program_root) {
        "installed"
    } else if program_root.join(".git").exists() {
        "dev"
    } else {
        "app"
    }
}

/// 置き場に届くか（`wait` 秒で打ち切る）。→ (届いたか, 理由)。**作らない**（見るだけ）（navi_release.reachable）。
pub fn reachable(path: &str, wait: f64) -> (bool, String) {
    let shown = paths::py_path(path);
    let (tx, rx) = mpsc::channel();
    let p = shown.clone();
    std::thread::spawn(move || {
        let _ = tx.send(std::fs::metadata(&p).map(|m| m.is_dir()).unwrap_or(false));
    });
    match rx.recv_timeout(Duration::from_secs_f64(wait)) {
        Err(_) => (false, format!("{}秒待っても置き場に届きません（{shown}）", wait as i64)),
        Ok(true) => (true, String::new()),
        Ok(false) => (false, format!("置き場を開けません（{shown}）: 置き場のフォルダーが見つかりません")),
    }
}
