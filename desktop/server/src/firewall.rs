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

#[cfg(windows)]
pub use real::{allow, state};

#[cfg(windows)]
mod real {
    use super::{rule_name, words, State};
    use crate::shell::{launch, ready_com};
    use windows::core::BSTR;
    use windows::Win32::Foundation::ERROR_CANCELLED;
    use windows::Win32::NetworkManagement::WindowsFirewall::{
        INetFwPolicy2, NetFwPolicy2, NET_FW_ACTION_ALLOW, NET_FW_MODIFY_STATE_GP_OVERRIDE, NET_FW_MODIFY_STATE_INBOUND_BLOCKED,
        NET_FW_PROFILE_TYPE2,
    };
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
    use windows::Win32::System::SystemInformation::GetSystemDirectoryW;
    use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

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
        match launch("runas", &tool, &words(port), SW_HIDE.0, true) {
            Ok(Some(0)) => Ok(()),
            Ok(n) => Err(format!("許可を足せませんでした（netsh の答え {}）", n.map_or("なし".into(), |n| n.to_string()))),
            Err(e) if e.code() == ERROR_CANCELLED.to_hresult() => Err("許可が取り消されました".into()),
            Err(e) => Err(format!("許可を足せませんでした: {}", e.message())),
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
