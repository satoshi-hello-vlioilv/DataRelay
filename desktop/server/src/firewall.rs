//! Windows のファイアウォール。ほかの PC からの通信を通す許可が、もう在るかを調べ、無ければ、Windows の確かめ（管理者の許可）を出して足す。
//!
//! 読むのはだれでもでき、足すのは管理者だけ。足す役は、Windows に付いている netsh に任せる（このアプリを管理者の権限では動かさない）。
//! 許可は、番号（ポート）に対して 1 つ。相手は社内で使う番号の範囲だけ、つながっている所は「ドメイン」「プライベート」だけにする。

/// いまの様子。画面へは id で渡す。
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum State {
    /// 通る（許可がある・ファイアウォールが働いていない）
    Ready,
    /// 許可がまだ無い
    Needed,
    /// 許可はあるが、いまの接続先が「パブリック」なので効かない
    Public,
    /// 会社の決まり（グループ ポリシー）が優先される。ここで足しても効かないことがある
    Managed,
    /// 分からない（Windows ではない・読めない）
    Unknown,
}

impl State {
    pub fn id(self) -> &'static str {
        match self {
            State::Ready => "ready",
            State::Needed => "needed",
            State::Public => "public",
            State::Managed => "managed",
            State::Unknown => "unknown",
        }
    }
}

/// 許可の名前（Windows の「受信の規則」に、この名前で並ぶ）。
pub fn rule_name(port: u16) -> String {
    format!("DataRelayServer {port}")
}

/// netsh に渡す言葉。
#[cfg_attr(not(windows), allow(dead_code))]
fn words(port: u16) -> String {
    let name = rule_name(port);
    format!(
        "advfirewall firewall add rule name=\"{name}\" dir=in action=allow protocol=TCP localport={port} profile=domain,private \
         remoteip=10.0.0.0/8,172.16.0.0/12,192.168.0.0/16"
    )
}

#[cfg(not(windows))]
pub fn state(_port: u16) -> State {
    State::Unknown
}

#[cfg(not(windows))]
pub fn allow(_port: u16) -> Result<(), String> {
    Err("Windows ではないので、ここからは許可できません".into())
}

#[cfg(not(windows))]
pub fn settings() -> Result<(), String> {
    Err("Windows ではないので、ここからは開けません".into())
}

#[cfg(windows)]
pub use real::{allow, settings, state};

#[cfg(windows)]
mod real {
    use super::{rule_name, words, State};
    use windows::core::{BSTR, HSTRING, PCWSTR};
    use windows::Win32::Foundation::{CloseHandle, ERROR_CANCELLED};
    use windows::Win32::NetworkManagement::WindowsFirewall::{
        INetFwPolicy2, NetFwPolicy2, NET_FW_ACTION_ALLOW, NET_FW_MODIFY_STATE_GP_OVERRIDE, NET_FW_MODIFY_STATE_INBOUND_BLOCKED,
        NET_FW_PROFILE_TYPE2,
    };
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
    use windows::Win32::System::SystemInformation::GetSystemDirectoryW;
    use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject, INFINITE};
    use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
    use windows::Win32::UI::WindowsAndMessaging::{SW_HIDE, SW_SHOWNORMAL};

    fn ready_com() {
        // SAFETY: 引数は無い。すでに初期化されている糸で呼んでも、この糸で COM は使える
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    }

    pub fn state(port: u16) -> State {
        read(port).unwrap_or(State::Unknown)
    }

    fn read(port: u16) -> windows::core::Result<State> {
        ready_com();
        // SAFETY: NetFwPolicy2 は INetFwPolicy2 を持つ COM の部品。この糸で COM は初期化済み。読むだけ
        unsafe {
            let policy: INetFwPolicy2 = CoCreateInstance(&NetFwPolicy2, None, CLSCTX_INPROC_SERVER)?;
            let now = policy.CurrentProfileTypes()?;
            // つながっている所（複数のことがある）のどこでも働いていなければ、許可は要らない
            let on = |bit: &i32| now & bit != 0 && policy.get_FirewallEnabled(NET_FW_PROFILE_TYPE2(*bit)).is_ok_and(|v| v.as_bool());
            if ![1, 2, 4].iter().any(on) {
                return Ok(State::Ready);
            }
            let rule = policy.Rules()?.Item(&BSTR::from(rule_name(port)));
            let given = rule.ok().filter(|r| r.Enabled().is_ok_and(|v| v.as_bool()) && r.Action().is_ok_and(|a| a == NET_FW_ACTION_ALLOW));
            let held = policy.LocalPolicyModifyState()?;
            Ok(match given {
                _ if held == NET_FW_MODIFY_STATE_GP_OVERRIDE || held == NET_FW_MODIFY_STATE_INBOUND_BLOCKED => State::Managed,
                None => State::Needed,
                Some(r) if r.Profiles()? & now == 0 => State::Public,
                Some(_) => State::Ready,
            })
        }
    }

    /// Windows の「設定」の、ネットワークの頁を開く（「パブリック」を「プライベート」へ替えてもらう）。
    pub fn settings() -> Result<(), String> {
        launch("open", "ms-settings:network-status", "", SW_SHOWNORMAL.0).map(|_| ()).map_err(|e| format!("設定を開けませんでした: {e}"))
    }

    /// 許可を足す。Windows の確かめ（ユーザー アカウント制御）が出るので、答えるまで待つ。
    pub fn allow(port: u16) -> Result<(), String> {
        let mut buf = [0u16; 260];
        // SAFETY: buf は 260 字ぶんの書ける場所
        let n = unsafe { GetSystemDirectoryW(Some(&mut buf)) } as usize;
        if n == 0 || n >= buf.len() {
            return Err("Windows のフォルダーが分かりません".into());
        }
        // 同じ名前の偽物を動かさないよう、Windows のフォルダーの物を、場所つきで呼ぶ
        let tool = format!("{}\\netsh.exe", String::from_utf16_lossy(&buf[..n]));
        match launch("runas", &tool, &words(port), SW_HIDE.0) {
            Ok(Some(0)) => Ok(()),
            Ok(n) => Err(format!("許可を足せませんでした（netsh の答え {}）", n.map_or("なし".into(), |n| n.to_string()))),
            Err(e) if e.code() == ERROR_CANCELLED.to_hresult() => Err("許可が取り消されました".into()),
            Err(e) => Err(format!("許可を足せませんでした: {}", e.message())),
        }
    }

    /// 開いて、終わるまで待つ。→ 終わったときの番号（別の所で開く物で、待つ相手が無ければ None）。
    fn launch(verb: &str, file: &str, words: &str, show: i32) -> windows::core::Result<Option<u32>> {
        ready_com();
        let (verb, file, words) = (HSTRING::from(verb), HSTRING::from(file), HSTRING::from(words));
        let mut call = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_permission_is_for_one_port_and_inside_only() {
        let w = words(5031);
        for part in ["name=\"DataRelayServer 5031\"", "dir=in", "localport=5031", "profile=domain,private", "remoteip=10.0.0.0/8,"] {
            assert!(w.contains(part), "{part}: {w}");
        }
        assert!(!w.contains("any") && !w.contains("  "), "{w}");
    }

    /// 本物の Windows で読めること（足すのは、管理者の許可が要るので、ここでは確かめない）。
    #[cfg(windows)]
    #[test]
    fn the_state_can_be_read() {
        assert_ne!(state(5031), State::Unknown);
    }
}
