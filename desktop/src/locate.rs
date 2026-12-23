//! 置き場所を探す: アプリのフォルダ（lib\navi_version.py と templates\index.html がある所）・この PC の作業場所。
//! 決まりは 1.95.0 までのブラウザ版（start.vbs・start_app.py）を引き継いだ。同じ作業場所を使う。
//! Defect-Pitch-Analyzer の desktop/src/locate.rs（版 2.0.0）を土台にした。

use std::env;
use std::path::{Path, PathBuf};

/// exe を手元に置いた形の印。exe の隣のこのファイルに、共有のアプリのフォルダーを1行で書く（install_local.cmd が書く）。
/// `#` で始まる行と空の行は読まない。UTF-8 で書く。
pub const POINTER_FILE: &str = "DataRelay.program.txt";

/// 起こされたときの exe の道（最初に聞いた答えを持ち続ける）。配る版へそろえるとき、動いている exe は
/// `.update\<版>.old\` へ名前を変えて退くので、そのあとで OS に聞くと退いた先を答えることがある（Linux で実測）。
/// 開き直す・アプリのフォルダーを探す・アプリ監視に出すときは、退く前の道を使う。
pub fn exe() -> Result<PathBuf, String> {
    static EXE: std::sync::OnceLock<Result<PathBuf, String>> = std::sync::OnceLock::new();
    EXE.get_or_init(|| env::current_exe().map_err(|e| e.to_string())).clone()
}

/// アプリのフォルダーをどこで知ったか。
#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    /// DATARELAY_PROGRAM（試験・作る途中）
    Env,
    /// exe を手元に置いた形。exe の隣の DataRelay.program.txt が共有のアプリのフォルダーを指す
    Local { pointer: PathBuf },
    /// exe がアプリのフォルダーの中（配る zip を展開した形・作る途中の desktop/target/…）
    Beside,
    /// 配布の置き場からこの PC へ写したアプリ（`config\install.json` がある・1.98.0）。起動のたびに配る版へそろえる
    Installed,
}

impl Place {
    pub fn label(&self) -> &'static str {
        match self {
            Place::Env => "env",
            Place::Local { .. } => "local",
            Place::Beside => "beside",
            Place::Installed => "installed",
        }
    }
}

/// アプリのフォルダー（版の目印 lib\navi_version.py と画面の templates\index.html がある所）と、どこで知ったか。探す順:
///   1. DATARELAY_PROGRAM
///   2. exe の隣の DataRelay.program.txt（exe を手元に置いた形。中身は共有から読む）
///   3. exe の場所から上へたどって上の 2 つが並ぶ所（配る形: exe を templates の隣に置く。作る途中: desktop/target/release/ から3つ上）
///      そこに `config\install.json` があれば、配布の置き場から写したアプリ（`Place::Installed`）
pub fn program_dir() -> Result<(PathBuf, Place), String> {
    if let Some(p) = env::var_os("DATARELAY_PROGRAM") {
        let p = PathBuf::from(p);
        return if is_program(&p) {
            Ok((p, Place::Env))
        } else {
            Err(format!("DATARELAY_PROGRAM に {PROGRAM_MARKERS_TEXT} がありません: {}", p.display()))
        };
    }
    let exe = exe()?;
    let pointer = exe.with_file_name(POINTER_FILE);
    if let Some(p) = read_pointer(&pointer)? {
        return if is_program(&p) {
            Ok((p, Place::Local { pointer }))
        } else {
            Err(format!(
                "共有のアプリのフォルダーに届きません（または {PROGRAM_MARKERS_TEXT} がありません）: {}\n\
                 BOX Drive が動いているか・ネットワークにつながっているかを確かめてください。\n\
                 場所を変えたときは、アプリのフォルダーの install_local.cmd をもう一度実行するか、次のファイルを書き直してください: {}",
                p.display(),
                pointer.display()
            ))
        };
    }
    find_program_from(&exe).map(|p| if crate::release::installed(&p) { (p, Place::Installed) } else { (p, Place::Beside) }).ok_or_else(
        || {
            format!(
                "アプリのフォルダ（{PROGRAM_MARKERS_TEXT} がある所）が見つかりません。この exe を templates と同じフォルダに置くか、\n\
             アプリのフォルダの install_local.cmd で手元に置き直してください。\n探し始めた場所: {}",
                exe.parent().unwrap_or(&exe).display()
            )
        },
    )
}

/// DataRelay.program.txt を読む。無ければ None。あるのに読めない・何も書いていないときは理由を返す。
pub fn read_pointer(file: &Path) -> Result<Option<PathBuf>, String> {
    let Ok(bytes) = std::fs::read(file) else { return Ok(None) };
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
    let text = std::str::from_utf8(bytes)
        .map_err(|_| format!("{} が UTF-8 で書かれていません。install_local.cmd をもう一度実行してください。", file.display()))?;
    text.lines()
        .map(|l| l.trim().trim_matches('"').trim())
        .find(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| Some(PathBuf::from(l)))
        .ok_or_else(|| format!("{} にアプリのフォルダーが書かれていません。install_local.cmd をもう一度実行してください。", file.display()))
}

/// アプリのフォルダーの目印（版の記録・画面）。配る zip にも入る物だけ。
pub const PROGRAM_MARKERS: [&str; 2] = ["lib/navi_version.py", "templates/index.html"];
const PROGRAM_MARKERS_TEXT: &str = "lib\\navi_version.py と templates\\index.html";

pub fn is_program(d: &Path) -> bool {
    PROGRAM_MARKERS.iter().all(|m| d.join(m).is_file())
}

pub fn find_program_from(start: &Path) -> Option<PathBuf> {
    start.ancestors().skip(1).take(6).find(|d| is_program(d)).map(Path::to_path_buf)
}

/// この PC の作業場所（NAVI_LOCAL_ROOT、無ければ %LOCALAPPDATA%\DataRelay）。決まりは中身の Rust の側と同じ物（2.16.0）。
pub use datarelay_core::paths::local_root;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_program_next_to_the_exe_or_above() {
        let tmp = env::temp_dir().join(format!("dr-locate-{}", std::process::id()));
        std::fs::create_dir_all(tmp.join("lib")).unwrap();
        std::fs::create_dir_all(tmp.join("templates")).unwrap();
        std::fs::write(tmp.join("lib").join("navi_version.py"), "APP_VERSION='1.0.0'\n").unwrap();
        std::fs::write(tmp.join("templates").join("index.html"), "<html>").unwrap();
        let deep = tmp.join("desktop").join("target").join("release");
        std::fs::create_dir_all(&deep).unwrap();
        assert!(!tmp.join("app.py").exists(), "Python のファイルが無くても、アプリのフォルダーと分かる");
        assert_eq!(find_program_from(&tmp.join("DataRelay.exe")), Some(tmp.clone()), "配る形（exe を templates の隣に置く）");
        assert_eq!(find_program_from(&deep.join("DataRelay.exe")), Some(tmp.clone()), "作る途中（3つ上）");
        assert_eq!(find_program_from(&env::temp_dir().join("nowhere").join("x.exe")), None);
        std::fs::remove_dir_all(&tmp).ok();
    }

    #[test]
    fn a_program_folder_needs_the_version_mark_and_the_screen_but_no_python_files() {
        let tmp = env::temp_dir().join(format!("dr-marks-{}", std::process::id()));
        std::fs::create_dir_all(tmp.join("lib")).unwrap();
        std::fs::create_dir_all(tmp.join("templates")).unwrap();
        assert!(!is_program(&tmp), "何も無い");
        std::fs::write(tmp.join("lib").join("navi_version.py"), "APP_VERSION='1.0.0'\n").unwrap();
        assert!(!is_program(&tmp), "画面が無い");
        std::fs::write(tmp.join("templates").join("index.html"), "<html>").unwrap();
        assert!(is_program(&tmp), "app.py・sidecar.py が無くても、アプリのフォルダー");
        std::fs::remove_dir_all(&tmp).ok();
    }

    #[test]
    fn reads_the_pointer_to_the_shared_folder() {
        let tmp = env::temp_dir().join(format!("dr-pointer-{}", std::process::id()));
        std::fs::create_dir_all(&tmp).unwrap();
        let f = tmp.join(POINTER_FILE);
        assert_eq!(read_pointer(&f), Ok(None), "無ければ手元に置いた形ではない");
        // install_local.cmd が書く形（コメント行・CRLF）と、メモ帳で BOM 付きにされた形の両方
        std::fs::write(&f, "# DataRelay.exe（この隣）が読むアプリのフォルダー\r\nC:\\Users\\山田\\Box\\R&D (共有)\\DataRelay\r\n").unwrap();
        assert_eq!(read_pointer(&f), Ok(Some(PathBuf::from("C:\\Users\\山田\\Box\\R&D (共有)\\DataRelay"))));
        std::fs::write(&f, b"\xef\xbb\xbf\"D:\\share\\DataRelay\"\n").unwrap();
        assert_eq!(read_pointer(&f), Ok(Some(PathBuf::from("D:\\share\\DataRelay"))));
        std::fs::write(&f, "# だけ\n\n").unwrap();
        assert!(read_pointer(&f).unwrap_err().contains("書かれていません"));
        std::fs::write(&f, b"\x82\xa0\n").unwrap(); // CP932 の「あ」
        assert!(read_pointer(&f).unwrap_err().contains("UTF-8"));
        std::fs::remove_dir_all(&tmp).ok();
    }
}
