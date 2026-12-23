//! 本人だけが読み書きできるフォルダー（2.5.3。navi_paths.ensure_private_dir と同じ決まり）。
//!
//! 利用者ごとのデータ（共有の `users\<名前>`）と、作業の置き場が `C:\` の直下へ落ちたときは、作るときに本人・SYSTEM・
//! Administrators だけが触れるアクセス権にする。共有や `C:\` の既定を引き継ぐと、ほかの人が設定を書き換えて DLL や出力先を
//! 差し替えたり、抽出したデータを読んだりできるため。
//!
//!   - すでにあるフォルダーのアクセス権は変えない。持ち主が本人でなければ注意を残す（管理者が先に作った場合もあるので止めない）
//!   - 作ったあとに書けるかを確かめる。共有を別の利用者として開いているなどで書けなければ、ふつうのフォルダーに作り直す
//!   - Windows 以外では、フォルダーを作るだけ
use std::path::Path;

/// どうなったか。記録に残す文は `note`。
#[derive(Debug, PartialEq)]
pub enum Made {
    /// もとからあった（持ち主は本人か、分からない）
    Existed,
    /// もとからあり、持ち主が本人ではない
    OtherOwner,
    /// 本人だけのアクセス権で作った
    Private,
    /// ふつうのアクセス権で作った（理由。Windows 以外では空）
    Plain(String),
}

impl Made {
    /// 記録に残す強さと文。残すことが無ければ None。
    pub fn note(&self) -> Option<(&'static str, String)> {
        match self {
            Made::Existed => None,
            Made::Private => Some(("INFO", "本人だけのアクセス権で作りました".into())),
            Made::Plain(why) if why.is_empty() => None,
            Made::Plain(why) => Some(("WARNING", format!("本人だけのアクセス権にできませんでした（{why}）"))),
            Made::OtherOwner => {
                Some(("WARNING", "持ち主が本人ではありません。ほかの人が先に作ったフォルダーなら、中の設定を確かめてください".into()))
            }
        }
    }
}

/// フォルダーを用意する。新しく作るなら本人だけのアクセス権にする。`make` は本人だけの物を作る係（できなければ理由）。
fn ensure_with(path: &Path, make: impl Fn(&Path) -> Result<(), String>) -> std::io::Result<Made> {
    if path.is_dir() {
        return Ok(if owned_by_other(path) { Made::OtherOwner } else { Made::Existed });
    }
    if let Some(up) = path.parent() {
        std::fs::create_dir_all(up)?;
    }
    let why = match make(path) {
        Ok(()) if writable(path) => return Ok(Made::Private),
        Ok(()) => {
            let _ = std::fs::remove_dir(path);
            "作ったあとに書けません".to_string()
        }
        Err(e) => e,
    };
    std::fs::create_dir_all(path)?;
    Ok(Made::Plain(why))
}

/// フォルダーを用意する（すでにあれば持ち主だけ確かめる）。
pub fn ensure(path: &Path) -> std::io::Result<Made> {
    ensure_with(path, make_private)
}

/// 用意して、起きたことを記録に残す。`what` は記録に出す呼び名（道は利用者の名前を含むので書かない）。
pub fn ensure_logged(path: &Path, what: &str) -> std::io::Result<()> {
    if let Some((level, text)) = ensure(path)?.note() {
        crate::applog::write(&crate::paths::local_root(), level, &format!("PRIVATE_DIR what={what} note={text}"));
    }
    Ok(())
}

/// 書けるか（試しに 1 つ置いて消す）。
pub fn writable(dir: &Path) -> bool {
    let t = dir.join(".write_test");
    let ok = std::fs::write(&t, b"ok").is_ok();
    let _ = std::fs::remove_file(&t);
    ok
}

#[cfg(not(windows))]
fn make_private(_: &Path) -> Result<(), String> {
    Err(String::new())
}

#[cfg(not(windows))]
pub fn owned_by_other(_: &Path) -> bool {
    false
}

#[cfg(windows)]
use win::make_private;
#[cfg(windows)]
pub use win::owned_by_other;

#[cfg(windows)]
mod win {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use windows_sys::Win32::Foundation::{CloseHandle, LocalFree, HANDLE};
    use windows_sys::Win32::Security::Authorization::{
        ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, GetNamedSecurityInfoW, SDDL_REVISION_1,
        SE_FILE_OBJECT,
    };
    use windows_sys::Win32::Security::{
        EqualSid, GetTokenInformation, IsWellKnownSid, TokenUser, WinBuiltinAdministratorsSid, WinLocalSystemSid,
        OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER,
    };
    use windows_sys::Win32::Storage::FileSystem::CreateDirectoryW;
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    fn wide(p: &Path) -> Vec<u16> {
        p.as_os_str().encode_wide().chain(std::iter::once(0)).collect()
    }

    fn last(what: &str) -> String {
        format!("{what}: {}", std::io::Error::last_os_error())
    }

    /// OS が LocalAlloc で渡してくる物（手放すと LocalFree）。
    struct Local(*mut c_void);
    impl Drop for Local {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: OS が LocalAlloc で確保して渡した物を、1 度だけ返す
                unsafe { LocalFree(self.0) };
            }
        }
    }

    /// このプロセスの利用者（TOKEN_USER の入った入れ物。u64 の並びで、8 バイト境界にそろえる）。
    struct Me(Vec<u64>);
    impl Me {
        fn sid(&self) -> PSID {
            // SAFETY: get() が TOKEN_USER を書き込んだ入れ物で、境界もそろっている
            unsafe { (*self.0.as_ptr().cast::<TOKEN_USER>()).User.Sid }
        }

        fn get() -> Result<Me, String> {
            let mut token: HANDLE = std::ptr::null_mut();
            // SAFETY: 引数はどれも生きている変数を指し、token は下で必ず閉じる
            unsafe {
                if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
                    return Err(last("利用者を確かめられません"));
                }
                let mut buf = vec![0u64; 64];
                let mut need = 0u32;
                let ok = GetTokenInformation(token, TokenUser, buf.as_mut_ptr().cast(), (buf.len() * 8) as u32, &mut need);
                let e = last("利用者を確かめられません");
                CloseHandle(token);
                if ok == 0 {
                    Err(e)
                } else {
                    Ok(Me(buf))
                }
            }
        }

        /// S-1-5-21-… の形。
        fn text(&self) -> Result<String, String> {
            let mut p: *mut u16 = std::ptr::null_mut();
            // SAFETY: sid は生きている入れ物の中。p は OS が NUL で終わる字を確保して渡し、Local が返す
            unsafe {
                if ConvertSidToStringSidW(self.sid(), &mut p) == 0 {
                    return Err(last("利用者の番号を読めません"));
                }
                let _own = Local(p.cast());
                let n = (0..).take_while(|&i| *p.add(i) != 0).count();
                Ok(String::from_utf16_lossy(std::slice::from_raw_parts(p, n)))
            }
        }
    }

    /// 本人・SYSTEM・Administrators だけのアクセス権で作る（作る瞬間に付けるので、ほかの人が触れる間が無い）。
    pub fn make_private(path: &Path) -> Result<(), String> {
        let sid = Me::get()?.text()?;
        // P: 親から引き継がない／OICI: 中のファイルとフォルダーへ引き継ぐ／FA: フルコントロール／SY: SYSTEM／BA: Administrators
        let sddl: Vec<u16> =
            format!("D:P(A;OICI;FA;;;{sid})(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)").encode_utf16().chain(std::iter::once(0)).collect();
        let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
        // SAFETY: sddl は NUL で終わる。sd は OS が確保し、Local が返す。CreateDirectoryW の間は sd も sa も生きている
        unsafe {
            if ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl.as_ptr(), SDDL_REVISION_1, &mut sd, std::ptr::null_mut()) == 0 {
                return Err(last("アクセス権を組み立てられません"));
            }
            let _own = Local(sd);
            let sa = SECURITY_ATTRIBUTES {
                nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: sd,
                bInheritHandle: 0,
            };
            if CreateDirectoryW(wide(path).as_ptr(), &sa) == 0 {
                return Err(last("作れません"));
            }
        }
        Ok(())
    }

    /// 持ち主が、ほかの利用者だと分かったか（調べられなければ false）。管理者の権限で作った物の持ち主は「Administrators」になるので、
    /// 管理者と SYSTEM は、ほかの利用者に数えない。
    pub fn owned_by_other(path: &Path) -> bool {
        let Ok(me) = Me::get() else { return false };
        let mut owner: PSID = std::ptr::null_mut();
        let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
        // SAFETY: owner は sd の中を指すので、sd（Local）が生きている間だけ使う
        unsafe {
            let rc = GetNamedSecurityInfoW(
                wide(path).as_ptr(),
                SE_FILE_OBJECT,
                OWNER_SECURITY_INFORMATION,
                &mut owner,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut sd,
            );
            let _own = Local(sd);
            rc == 0
                && !owner.is_null()
                && EqualSid(owner, me.sid()) == 0
                && [WinBuiltinAdministratorsSid, WinLocalSystemSid].iter().all(|k| IsWellKnownSid(owner, *k) == 0)
        }
    }

    /// フォルダーのアクセス権を SDDL の字で読む（試験用）。
    #[cfg(test)]
    pub fn dacl_text(path: &Path) -> String {
        use std::ptr::null_mut;
        use windows_sys::Win32::Security::Authorization::ConvertSecurityDescriptorToStringSecurityDescriptorW;
        use windows_sys::Win32::Security::DACL_SECURITY_INFORMATION;
        let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
        let mut p: *mut u16 = std::ptr::null_mut();
        // SAFETY: どちらも OS が確保し、Local が返す
        unsafe {
            let rc = GetNamedSecurityInfoW(
                wide(path).as_ptr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION,
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
                &mut sd,
            );
            assert_eq!(rc, 0);
            let _sd = Local(sd);
            assert_ne!(
                ConvertSecurityDescriptorToStringSecurityDescriptorW(sd, SDDL_REVISION_1, DACL_SECURITY_INFORMATION, &mut p, null_mut()),
                0
            );
            let _p = Local(p.cast());
            let n = (0..).take_while(|&i| *p.add(i) != 0).count();
            String::from_utf16_lossy(std::slice::from_raw_parts(p, n))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn fresh(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("dr-private-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn makes_the_folder_and_leaves_an_existing_one_alone() {
        let d = fresh("make");
        let me = d.join("users").join("me");
        let made = ensure(&me).unwrap();
        assert!(me.is_dir() && writable(&me), "親が無くても作り、書ける");
        assert_eq!(made, if cfg!(windows) { Made::Private } else { Made::Plain(String::new()) });
        std::fs::write(me.join("a.txt"), "a").unwrap();
        // 2 回目は作り直さない（Windows の CI は管理者で動くので、持ち主は Administrators になることがある）
        assert!(matches!(ensure(&me).unwrap(), Made::Existed | Made::OtherOwner));
        assert_eq!(std::fs::read_to_string(me.join("a.txt")).unwrap(), "a");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_private_folder_nobody_can_write_is_made_again_as_a_plain_one() {
        let d = fresh("plain");
        // 作れたが書けない（共有を別の利用者として開いているとき）
        let shut = |p: &Path| {
            std::fs::create_dir(p).map_err(|e| e.to_string())?;
            std::fs::create_dir(p.join(".write_test")).map_err(|e| e.to_string())
        };
        // 中に物が残っていれば消さない（消せるのは空のフォルダーだけ）
        assert!(matches!(ensure_with(&d, shut).unwrap(), Made::Plain(w) if w.contains("書けません")));
        std::fs::remove_dir_all(&d).unwrap();
        // 作れない
        let made = ensure_with(&d, |_| Err("権限がありません".into())).unwrap();
        assert!(d.is_dir(), "本人だけにできなくても、フォルダーは作る（起動を止めない）");
        assert_eq!(made.note().unwrap(), ("WARNING", "本人だけのアクセス権にできませんでした（権限がありません）".into()));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn only_three_may_touch_it_and_nothing_is_inherited() {
        let d = fresh("acl");
        assert_eq!(ensure(&d).unwrap(), Made::Private);
        let s = win::dacl_text(&d);
        assert!(s.starts_with("D:P"), "親から引き継がない: {s}");
        assert_eq!(s.matches('(').count(), 3, "本人・SYSTEM・Administrators だけ: {s}");
        for who in [";;;SY)", ";;;BA)"] {
            assert!(s.contains(who), "{s}");
        }
        std::fs::remove_dir_all(&d).unwrap();
    }
}
