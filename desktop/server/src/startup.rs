//! サーバーの PC にサインインしたとき、自動で起動する（PUT /api/server/startup。いまの様子は、/api/server/network の答えに入れる）。
//!
//!   - Windows の「スタートアップ アプリ」（いまの利用者の Run の表）に、この exe を 1 行だけ登録する。管理者の許可は要らない
//!   - 起動するときは `--tray` を付け、窓を出さずに通知領域だけで始める
//!   - Windows の設定やタスク マネージャーで止められていたら、そう伝える。もう一度入れると、その印も消す
//!   - 別のフォルダーの exe（新しい版）を起こしたら、登録もその exe へ向け直す

use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// 登録の名前。2.260.0 までに登録した物を、そのまま使い続けるため変えない
const NAME: &str = "DataRelayServer";

/// 登録するコマンドの 1 行。
pub fn line(exe: &Path, home: Option<&Path>, port: Option<u16>) -> String {
    let mut out = format!("\"{}\" --tray", exe.display());
    if let Some(h) = home {
        out += &format!(" --home \"{}\"", h.display());
    }
    if let Some(p) = port {
        out += &format!(" --port {p}");
    }
    out
}

/// 登録してある 1 行を、exe の場所と、そのあとの指定に分ける。
fn parts(line: &str) -> Option<(PathBuf, &str)> {
    let (exe, rest) = line.trim().strip_prefix('"')?.split_once('"')?;
    Some((exe.into(), rest))
}

/// この exe の登録。
pub struct Startup {
    line: String,
    exe: PathBuf,
}

impl Startup {
    pub fn new(exe: PathBuf, home: Option<&Path>, port: Option<u16>) -> Self {
        Startup { line: line(&exe, home, port), exe }
    }

    pub fn show(&self) -> Value {
        let now = store::read();
        json!({"able": store::able(), "on": now.is_some(), "stopped": now.is_some() && store::stopped()})
    }

    pub fn set(&self, on: bool) -> Result<(), String> {
        match on {
            true => store::write(&self.line).map_err(|e| format!("自動で起動するようにできませんでした: {e}")),
            false => store::clear().map_err(|e| format!("自動の起動を、やめられませんでした: {e}")),
        }
    }

    /// 登録が別の exe を指していたら、いま動いている exe へ向け直す。→ 前の場所。別の置き場や番号の登録には、触らない。
    pub fn follow(&self) -> Option<PathBuf> {
        let now = store::read()?;
        let (old, rest) = parts(&now)?;
        if Some(rest) != parts(&self.line).map(|(_, r)| r) {
            return None;
        }
        let same = old.to_string_lossy().to_lowercase() == self.exe.to_string_lossy().to_lowercase();
        (!same && store::write(&self.line).is_ok()).then_some(old)
    }
}

#[cfg(windows)]
mod store {
    use super::NAME;
    use windows::core::{w, HSTRING, PCWSTR};
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, WIN32_ERROR};
    use windows::Win32::System::Registry::{
        RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_SZ,
    };

    pub fn able() -> bool {
        true
    }
    const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
    /// 設定・タスク マネージャーで止めたときの印
    const APPROVED: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run");

    fn ok(e: WIN32_ERROR) -> Result<(), String> {
        e.ok().map_err(|e| e.message())
    }

    pub fn read() -> Option<String> {
        let (name, mut buf) = (HSTRING::from(NAME), vec![0u16; 4096]);
        let mut size = (buf.len() * 2) as u32;
        // SAFETY: buf は size バイトぶんの書ける場所で、name は終わりが 0 の UTF-16
        ok(unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN, &name, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr().cast()), Some(&mut size)) })
            .ok()?;
        let n = buf.iter().position(|c| *c == 0)?;
        Some(String::from_utf16_lossy(&buf[..n]))
    }

    pub fn stopped() -> bool {
        let (name, mut buf) = (HSTRING::from(NAME), [0u8; 64]);
        let mut size = buf.len() as u32;
        // SAFETY: read と同じ
        let got = unsafe {
            RegGetValueW(HKEY_CURRENT_USER, APPROVED, &name, RRF_RT_REG_BINARY, None, Some(buf.as_mut_ptr().cast()), Some(&mut size))
        };
        // 先頭の 1 バイトが奇数なら、止めてある
        got.is_ok() && size > 0 && buf[0] & 1 == 1
    }

    pub fn write(line: &str) -> Result<(), String> {
        let name = HSTRING::from(NAME);
        let text: Vec<u16> = line.encode_utf16().chain([0]).collect();
        // SAFETY: text は、終わりの 0 まで含めた長さを渡している
        ok(unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, RUN, &name, REG_SZ.0, Some(text.as_ptr().cast()), (text.len() * 2) as u32) })?;
        gone(APPROVED)
    }

    pub fn clear() -> Result<(), String> {
        gone(RUN)?;
        gone(APPROVED)
    }

    fn gone(key: PCWSTR) -> Result<(), String> {
        // SAFETY: key と name は、終わりが 0 の UTF-16
        match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key, &HSTRING::from(NAME)) } {
            ERROR_FILE_NOT_FOUND => Ok(()),
            e => ok(e),
        }
    }
}

/// Windows のほかでは、登録する所が無い。試験だけ、環境変数で渡したファイルを表の代わりにする。
#[cfg(not(windows))]
mod store {
    use super::NAME;
    use std::path::PathBuf;

    pub fn able() -> bool {
        file().is_some()
    }
    fn file() -> Option<PathBuf> {
        std::env::var_os("DATARELAY_FAKE_STARTUP").map(|d| PathBuf::from(d).join(NAME))
    }
    pub fn read() -> Option<String> {
        std::fs::read_to_string(file()?).ok()
    }
    pub fn stopped() -> bool {
        file().is_some_and(|f| f.with_extension("stopped").exists())
    }
    pub fn write(line: &str) -> Result<(), String> {
        let f = file().ok_or("Windows ではないので、登録できません")?;
        std::fs::write(&f, line).map_err(|e| e.to_string())?;
        let _ = std::fs::remove_file(f.with_extension("stopped"));
        Ok(())
    }
    pub fn clear() -> Result<(), String> {
        let f = file().ok_or("Windows ではないので、登録できません")?;
        let _ = std::fs::remove_file(&f);
        let _ = std::fs::remove_file(f.with_extension("stopped"));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_names_the_program_and_comes_back() {
        let exe = Path::new("C:\\アプリ 置き場\\DataRelay.exe");
        let l = line(exe, None, None);
        assert_eq!(l, "\"C:\\アプリ 置き場\\DataRelay.exe\" --tray");
        assert_eq!(parts(&l), Some((exe.into(), " --tray")));
        assert!(line(exe, Some(Path::new("D:\\h h")), Some(8080)).ends_with("--tray --home \"D:\\h h\" --port 8080"));
        assert_eq!((parts("C:\\a.exe --tray"), parts("")), (None, None));
    }
}
