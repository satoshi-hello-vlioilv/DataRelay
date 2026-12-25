//! Windows に、ほかの物を開いてもらう（設定・ブラウザー・許可の要る道具）。

#[cfg(not(windows))]
pub fn show(_: &str) -> Result<(), String> {
    Err("Windows ではないので、ここからは開けません".into())
}

#[cfg(windows)]
pub use real::{launch, ready_com, show};

#[cfg(windows)]
mod real {
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
    use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject, INFINITE};
    use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    pub fn ready_com() {
        // SAFETY: 引数は無い。すでに初期化されている糸で呼んでも、この糸で COM は使える
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    }

    /// 設定（ms-settings:）や Web のページを、いつもの物で開く。渡すのは、コードに書いてある物だけ（画面から来た字は渡さない）。
    pub fn show(what: &str) -> Result<(), String> {
        launch("open", what, "", SW_SHOWNORMAL.0, false).map(|_| ()).map_err(|e| format!("開けませんでした: {}", e.message()))
    }

    /// 開く。wait なら、終わるまで待って、終わったときの番号を返す（別の所で開く物で、待つ相手が無ければ None）。
    pub fn launch(verb: &str, file: &str, words: &str, show: i32, wait: bool) -> windows::core::Result<Option<u32>> {
        ready_com();
        let (verb, file, words) = (HSTRING::from(verb), HSTRING::from(file), HSTRING::from(words));
        let mut call = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI | if wait { SEE_MASK_NOCLOSEPROCESS } else { 0 },
            lpVerb: PCWSTR(verb.as_ptr()),
            lpFile: PCWSTR(file.as_ptr()),
            lpParameters: PCWSTR(words.as_ptr()),
            nShow: show,
            ..Default::default()
        };
        // SAFETY: call が指す字は、どれも終わりが 0 の UTF-16 で、呼び終わるまで生きている。受け取った口は、待ったあとに 1 度だけ閉じる
        unsafe {
            ShellExecuteExW(&mut call)?;
            if call.hProcess.is_invalid() {
                return Ok(None);
            }
            let mut code = 1u32;
            WaitForSingleObject(call.hProcess, INFINITE);
            let _ = GetExitCodeProcess(call.hProcess, &mut code);
            let _ = CloseHandle(call.hProcess);
            Ok(Some(code))
        }
    }
}
