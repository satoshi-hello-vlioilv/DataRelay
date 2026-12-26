//! 番号（IP アドレス）から、その PC の名前を調べる。だれが・どの PC から、を画面と記録に添えるための、参考の名前。
//!
//! 調べるのは待つことがあるので、裏で行い、分かるまでは番号のまま見せる。会社のネットワークが覚えている名前なので、
//! 番号が別の PC へ移った直後は、前の PC の名前のことがある（記録には、番号も残す）。

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// 調べ直すまでの長さ
const FRESH: Duration = Duration::from_secs(3600);
/// 覚えておく数
const MANY: usize = 500;

struct Seen {
    name: Option<String>,
    at: Instant,
}

pub struct Pcs {
    seen: Arc<Mutex<HashMap<IpAddr, Seen>>>,
    find: fn(IpAddr) -> Option<String>,
}

impl Default for Pcs {
    fn default() -> Self {
        Pcs { seen: Default::default(), find: look_up }
    }
}

impl Pcs {
    /// 分かっていればその名前。まだなら調べ始め、いまは None。
    pub fn name(&self, ip: IpAddr) -> Option<String> {
        let now = Instant::now();
        let mut seen = self.seen.lock().unwrap_or_else(|e| e.into_inner());
        let known = seen.get(&ip);
        let name = known.and_then(|s| s.name.clone());
        if known.is_some_and(|s| now.saturating_duration_since(s.at) < FRESH) {
            return name;
        }
        if seen.len() >= MANY && known.is_none() {
            if let Some(old) = seen.iter().min_by_key(|(_, s)| s.at).map(|(ip, _)| *ip) {
                seen.remove(&old);
            }
        }
        seen.insert(ip, Seen { name: name.clone(), at: now });
        let (seen, find) = (self.seen.clone(), self.find);
        std::thread::spawn(move || {
            if let Some(n) = find(ip).as_deref().and_then(short) {
                keep(&seen, ip, n);
            }
        });
        name
    }

    /// その PC が自分で名乗った名前。
    pub fn told(&self, ip: IpAddr, name: &str) {
        if let Some(n) = short(name) {
            keep(&self.seen, ip, n);
        }
    }

    /// 画面に出す字。名前が分からなければ番号。
    pub fn say(&self, ip: &str) -> String {
        ip.parse().ok().and_then(|ip| self.name(ip)).unwrap_or_else(|| ip.into())
    }
}

fn keep(seen: &Mutex<HashMap<IpAddr, Seen>>, ip: IpAddr, name: String) {
    seen.lock().unwrap_or_else(|e| e.into_inner()).insert(ip, Seen { name: Some(name), at: Instant::now() });
}

/// 「pc-0412.example.local」→「PC-0412」。名前に見えない物は None。
fn short(name: &str) -> Option<String> {
    let n = name.trim().split('.').next()?.to_uppercase();
    (!n.is_empty() && n.chars().count() <= 63 && n.chars().all(|c| c.is_alphanumeric() || "-_".contains(c))).then_some(n)
}

#[cfg(windows)]
fn look_up(ip: IpAddr) -> Option<String> {
    use windows::Win32::Networking::WinSock::{socklen_t, GetNameInfoW, AF_INET, IN_ADDR, IN_ADDR_0, NI_NAMEREQD, SOCKADDR_IN};
    let IpAddr::V4(ip) = ip else { return None };
    let from = SOCKADDR_IN {
        sin_family: AF_INET,
        sin_addr: IN_ADDR { S_un: IN_ADDR_0 { S_addr: u32::from_ne_bytes(ip.octets()) } },
        ..Default::default()
    };
    let mut name = [0u16; 256];
    // SAFETY: from と name は、呼んでいるあいだ生きている。大きさは、それぞれの本当の大きさ
    let r = unsafe {
        GetNameInfoW((&raw const from).cast(), socklen_t(size_of::<SOCKADDR_IN>() as i32), Some(&mut name), None, NI_NAMEREQD as i32)
    };
    (r == 0).then(|| String::from_utf16_lossy(&name[..name.iter().position(|c| *c == 0).unwrap_or(0)]))
}

#[cfg(not(windows))]
fn look_up(ip: IpAddr) -> Option<String> {
    let IpAddr::V4(ip) = ip else { return None };
    // SAFETY: すべて 0 の sockaddr_in は正しい値
    let mut from: libc::sockaddr_in = unsafe { std::mem::zeroed() };
    from.sin_family = libc::AF_INET as _;
    from.sin_addr.s_addr = u32::from_ne_bytes(ip.octets());
    let mut name = [0u8; 256];
    // SAFETY: from と name は、呼んでいるあいだ生きている。大きさは、それぞれの本当の大きさ
    let r = unsafe {
        libc::getnameinfo(
            (&raw const from).cast(),
            size_of_val(&from) as _,
            name.as_mut_ptr().cast(),
            256,
            std::ptr::null_mut(),
            0,
            libc::NI_NAMEREQD,
        )
    };
    (r == 0).then(|| String::from_utf8_lossy(&name[..name.iter().position(|c| *c == 0).unwrap_or(0)]).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_arrives_later_and_the_number_shows_until_then() {
        let pcs = Pcs { seen: Default::default(), find: |ip| (ip.to_string() == "10.0.0.5").then(|| "pc-0412.example.local".into()) };
        assert_eq!(pcs.say("10.0.0.5"), "10.0.0.5");
        let end = Instant::now() + Duration::from_secs(10);
        while pcs.say("10.0.0.5") != "PC-0412" {
            assert!(Instant::now() < end, "名前が届かない");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(pcs.say("10.0.0.6"), "10.0.0.6", "分からなければ番号のまま");
        pcs.told("10.0.0.6".parse().unwrap(), "pc-0500");
        assert_eq!(pcs.say("10.0.0.6"), "PC-0500", "自分で名乗った名前を使う");
        pcs.told("10.0.0.6".parse().unwrap(), "<b>");
        assert_eq!(pcs.say("10.0.0.6"), "PC-0500", "名前に見えない物は使わない");
        assert_eq!(pcs.say(""), "");
    }

    #[test]
    fn it_does_not_grow_without_end() {
        let pcs = Pcs { seen: Default::default(), find: |_| None };
        for n in 0..(MANY as u32 + 40) {
            pcs.told(IpAddr::V4((0x0a00_0000 + n).into()), "pc");
            pcs.name(IpAddr::V4((0x0b00_0000 + n).into()));
        }
        assert!(pcs.seen.lock().unwrap().len() <= MANY * 2);
    }

    #[test]
    fn asking_the_system_does_not_fail() {
        look_up("127.0.0.1".parse().unwrap());
        assert_eq!(look_up("192.0.2.77".parse().unwrap()), None);
    }
}
