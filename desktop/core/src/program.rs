//! アプリのフォルダー（版の記録と画面がある所）の見分け方。窓とサーバーが使う。

use std::path::{Path, PathBuf};

/// アプリのフォルダーの目印（版の記録・画面）。配る zip にも入る物だけ。
pub const PROGRAM_MARKERS: [&str; 2] = ["lib/navi_version.py", "templates/index.html"];
pub const PROGRAM_MARKERS_TEXT: &str = "lib\\navi_version.py と templates\\index.html";

pub fn is_program(d: &Path) -> bool {
    PROGRAM_MARKERS.iter().all(|m| d.join(m).is_file())
}

pub fn find_program_from(start: &Path) -> Option<PathBuf> {
    start.ancestors().skip(1).take(6).find(|d| is_program(d)).map(Path::to_path_buf)
}
