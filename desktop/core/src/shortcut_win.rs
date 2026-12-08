//! 本物の .lnk の読み書き（Windows だけ。lib/navi_shortcut.py の WindowsShell に当たる）。
//!
//! WScript.Shell（WSH）は使わない ―― 名前やフォルダーに日本語が入ると「?」に化けて保存できない。
//! 文字を UTF-16 のまま渡す IShellLinkW・IPersistFile と、デスクトップなどの場所を聞く SHGetFolderPathW を直に呼ぶ（Python と同じ部品）。

use crate::shortcut::Shell;
use std::cell::Cell;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use windows::core::{Interface, PCWSTR};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, STGM_READ,
};
use windows::Win32::UI::Shell::{IShellLinkW, SHGetFolderPathW, ShellLink, SLGP_RAWPATH};

thread_local! {
    static COM_READY: Cell<bool> = const { Cell::new(false) };
}

pub(crate) struct WindowsShell;

impl WindowsShell {
    /// 画面の問い合わせは別の糸で答える。COM はその糸ごとに初期化が要る（無いと断られる）。同じ糸で何度呼んでもよい。
    pub(crate) fn new() -> Option<Self> {
        COM_READY.with(|ready| {
            if !ready.get() {
                // SAFETY: 引数は無い・結果は読まない（すでに別の型で初期化されていても、この糸で COM は使える）
                let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
                ready.set(true);
            }
        });
        Some(WindowsShell)
    }
}

fn wide(p: &Path) -> Vec<u16> {
    p.as_os_str().encode_wide().chain(std::iter::once(0)).collect()
}

fn link_object() -> Result<IShellLinkW, String> {
    // SAFETY: ShellLink は IShellLinkW を持つ COM の部品。この糸で COM は初期化済み
    unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER) }.map_err(|e| e.to_string())
}

impl Shell for WindowsShell {
    /// 'desktop'／'programs'（スタートメニューのプログラム）。OneDrive へ移したデスクトップも正しく返る。
    fn folder(&self, kind: &str) -> Result<PathBuf, String> {
        let csidl = match kind {
            "desktop" => 0x10,  // CSIDL_DESKTOPDIRECTORY
            "programs" => 0x02, // CSIDL_PROGRAMS
            other => return Err(format!("場所が正しくありません: {other}")),
        };
        let mut buf = [0u16; 260];
        // SAFETY: buf は MAX_PATH 字ぶんの書ける場所
        unsafe { SHGetFolderPathW(None, csidl, None, 0, &mut buf) }.map_err(|e| e.to_string())?;
        let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Ok(PathBuf::from(std::ffi::OsString::from_wide(&buf[..n])))
    }

    /// 書かれたままの道（SLGP_RAWPATH。環境変数を展開しない・短い名前へ直さない）。読めなければ空。
    fn target(&self, link: &Path) -> String {
        let read = || -> Result<String, String> {
            let sc = link_object()?;
            let file: IPersistFile = sc.cast().map_err(|e| e.to_string())?;
            let path = wide(link);
            // SAFETY: path は終わりが 0 の UTF-16。buf は MAX_PATH 字ぶんの書ける場所
            unsafe {
                file.Load(PCWSTR(path.as_ptr()), STGM_READ).map_err(|e| e.to_string())?;
                let mut buf = [0u16; 1024];
                sc.GetPath(&mut buf, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32).map_err(|e| e.to_string())?;
                let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
                Ok(String::from_utf16_lossy(&buf[..n]))
            }
        };
        read().unwrap_or_default()
    }

    fn make(&self, link: &Path, target: &Path, workdir: &Path, description: &str) -> Result<(), String> {
        let sc = link_object()?;
        let (t, w) = (wide(target), wide(workdir));
        let d: Vec<u16> = description.encode_utf16().chain(std::iter::once(0)).collect();
        let l = wide(link);
        // SAFETY: どれも終わりが 0 の UTF-16
        unsafe {
            sc.SetPath(PCWSTR(t.as_ptr())).map_err(|e| e.to_string())?;
            sc.SetWorkingDirectory(PCWSTR(w.as_ptr())).map_err(|e| e.to_string())?;
            sc.SetIconLocation(PCWSTR(t.as_ptr()), 0).map_err(|e| e.to_string())?;
            sc.SetDescription(PCWSTR(d.as_ptr())).map_err(|e| e.to_string())?;
            let file: IPersistFile = sc.cast().map_err(|e| e.to_string())?;
            file.Save(PCWSTR(l.as_ptr()), true).map_err(|e| e.to_string())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 日本語の名前のフォルダー・アイコン・行き先でも、作って読み戻せる（アカウント名が日本語の PC のデスクトップ）。
    #[test]
    fn a_link_with_japanese_names_round_trips() {
        let dir = std::env::temp_dir().join(format!("dr-lnk-{}", std::process::id())).join("利用者").join("デスクトップ");
        std::fs::create_dir_all(&dir).unwrap();
        let sh = WindowsShell::new().unwrap();
        let target = dir.join("写し").join("DataRelay.exe");
        let link = dir.join("起動アイコン.lnk");
        sh.make(&link, &target, target.parent().unwrap(), "DataRelay（このPCの写しを開きます）").unwrap();
        assert!(link.is_file());
        assert_eq!(PathBuf::from(sh.target(&link)), target, "書かれたままの道");
        assert_eq!(sh.target(&dir.join("無い.lnk")), "", "読めなければ空");
        // 向け直し（同じ名前へ作り直す）
        let other = dir.join("別の写し").join("DataRelay.exe");
        sh.make(&link, &other, other.parent().unwrap(), "x").unwrap();
        assert_eq!(PathBuf::from(sh.target(&link)), other);
        let _ = std::fs::remove_dir_all(dir.parent().unwrap().parent().unwrap());
    }

    #[test]
    fn the_desktop_and_programs_folders_exist() {
        let sh = WindowsShell::new().unwrap();
        for kind in ["desktop", "programs"] {
            assert!(sh.folder(kind).unwrap().is_absolute(), "{kind}");
        }
        assert!(sh.folder("x").is_err());
    }
}
