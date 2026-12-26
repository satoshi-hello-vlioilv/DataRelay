//! ほかの PC から開けるようにする（GET・PUT /api/server/network）。
//!
//!   - 決めるまでは、このサーバーの中（127.0.0.1）だけで待つ。決めたら、ほかの PC からの通信も同じ番号（ポート）で受ける
//!   - 切り替えは、サーバーを起こし直さずに効く（待ち受けの口 `Door` を開け直す）。使っている人は切れない
//!   - 相手は、社内で使う番号（プライベート アドレスと、VPN がよく使う 100.64〜127.）と、管理する人が足した範囲だけ。ほかは、ログインの前に断る
//!   - 通信はまだ暗号化しない（2026-12-25 の決定）。サーバー本体での操作と、Navigator のパスワードの登録は、サーバーの PC だけに残す（site.rs）

use axum::serve::{IncomingStream, Listener};
use datarelay_core::paths;
use serde_json::{json, Value};
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, ToSocketAddrs, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, oneshot};

const FILE: &str = "network.json";
/// 口を開け直すとき、前の口が片づくのを待つ回数と間
const TRIES: u32 = 20;
const PAUSE: Duration = Duration::from_millis(50);

/// 問い合わせの相手。
#[derive(Clone, Copy, Debug)]
pub struct Peer(pub IpAddr);

impl Peer {
    /// このサーバーの中からか。
    pub fn here(self) -> bool {
        self.0.is_loopback()
    }
    fn within(self, ranges: &[Range]) -> bool {
        matches!(self.0, IpAddr::V4(ip) if ranges.iter().any(|r| r.holds(ip)))
    }
}

/// 番号の範囲（192.168.0.0/16 の形）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Range {
    from: u32,
    bits: u32,
}

/// いつも通す範囲。100.64.0.0/10 は、インターネットでは使われず、VPN や中継のサービスが PC に付ける番号（RFC 6598）。
const INSIDE: [Range; 4] = [
    Range { from: 0x0A00_0000, bits: 8 },
    Range { from: 0xAC10_0000, bits: 12 },
    Range { from: 0xC0A8_0000, bits: 16 },
    Range { from: 0x6440_0000, bits: 10 },
];
/// 足せる範囲の数と、いちばん広い物（/16 は 6 万 5 千個）
const ALSO_MAX: usize = 20;
const WIDEST: u32 = 16;

impl Range {
    fn mask(bits: u32) -> u32 {
        u32::MAX.checked_shl(32 - bits).unwrap_or(0)
    }

    /// 「1.2.3.0/24」「1.2.3.0/255.255.255.0」。/ が無ければ alone の広さ。
    fn read(text: &str, alone: u32) -> Option<Range> {
        let (ip, wide) = text.trim().split_once('/').map_or((text.trim(), None), |(a, b)| (a, Some(b)));
        let bits = match wide {
            None => alone,
            Some(w) => match w.parse::<Ipv4Addr>() {
                Ok(m) => (0..=32).find(|b| Range::mask(*b) == u32::from(m))?,
                Err(_) => w.parse().ok().filter(|b| *b <= 32)?,
            },
        };
        Some(Range { from: u32::from(ip.parse::<Ipv4Addr>().ok()?) & Range::mask(bits), bits })
    }

    fn holds(self, ip: Ipv4Addr) -> bool {
        u32::from(ip) & Range::mask(self.bits) == self.from
    }

    fn covers(self, other: Range) -> bool {
        self.bits <= other.bits && self.holds(other.from.into())
    }

    /// 画面で頼まれた範囲。番号 1 つなら、その並びの 256 個（VPN は、つなぐたびに違う番号を付けるため）。
    pub fn asked(text: &str) -> Result<Range, String> {
        let r = Range::read(text, 24).ok_or("番号は「133.10.20.30」の形で入れてください（範囲なら「133.10.20.0/24」）")?;
        let first = Ipv4Addr::from(r.from);
        if r.bits < WIDEST {
            return Err(format!("範囲が広すぎます。/{WIDEST} より狭くしてください"));
        }
        if first.is_loopback() || first.is_link_local() || first.octets()[0] == 0 || first.octets()[0] >= 224 {
            return Err("この番号は、ほかの PC には付かない番号です。もう一度確かめてください".into());
        }
        Ok(r)
    }
}

impl std::fmt::Display for Range {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{}/{}", Ipv4Addr::from(self.from), self.bits)
    }
}

/// Windows の許可に書いてある相手（「10.0.0.0/255.0.0.0,…」。どこでもなら「*」）が、要る範囲をすべて含むか。
#[cfg_attr(not(windows), allow(dead_code))]
pub fn permits(given: &str, need: &[Range]) -> bool {
    let read = |t: &str| if t == "*" { Some(Range { from: 0, bits: 0 }) } else { Range::read(t, 32) };
    let given: Vec<Range> = given.split(',').filter_map(read).collect();
    need.iter().all(|n| given.iter().any(|g| g.covers(*n)))
}

impl axum::extract::connect_info::Connected<IncomingStream<'_, Door>> for Peer {
    fn connect_info(stream: IncomingStream<'_, Door>) -> Self {
        Peer(stream.remote_addr().ip().to_canonical())
    }
}

type Turn = (bool, oneshot::Sender<Result<(), String>>);

/// 待ち受けの口。頼まれたら、答えている通信を切らずに、開ける広さを替える。
pub struct Door {
    now: TcpListener,
    port: u16,
    wide: bool,
    turns: mpsc::Receiver<Turn>,
}

async fn open(port: u16, wide: bool) -> io::Result<TcpListener> {
    TcpListener::bind((if wide { Ipv4Addr::UNSPECIFIED } else { Ipv4Addr::LOCALHOST }, port)).await
}

impl Door {
    async fn turn(&mut self, wide: bool) -> Result<(), String> {
        if wide == self.wide {
            return Ok(());
        }
        // 同じ番号の口は 2 つ持てないので、いまの口を閉じてから開ける。閉じているあいだの置き物として、空いた番号の口を持つ
        self.now = open(0, false).await.map_err(|e| e.to_string())?;
        let mut last = String::new();
        for i in 0..TRIES * 2 {
            // 前半は頼まれた広さ、だめなら後半は元の広さへ戻す
            let to = if i < TRIES { wide } else { !wide };
            match open(self.port, to).await {
                Ok(l) => {
                    (self.now, self.wide) = (l, to);
                    return if to == wide { Ok(()) } else { Err(last) };
                }
                Err(e) if i < TRIES => last = e.to_string(),
                Err(_) => {}
            }
            tokio::time::sleep(PAUSE).await;
        }
        Err(format!("{last}（待ち受けを戻せませんでした。サーバーを起こし直してください）"))
    }
}

impl Listener for Door {
    type Io = TcpStream;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (TcpStream, SocketAddr) {
        loop {
            tokio::select! {
                got = Listener::accept(&mut self.now) => return got,
                Some((wide, done)) = self.turns.recv() => {
                    let made = self.turn(wide).await;
                    let _ = done.send(made);
                }
            }
        }
    }

    fn local_addr(&self) -> io::Result<SocketAddr> {
        self.now.local_addr()
    }
}

/// 決めたことと、いまの様子。
pub struct Network {
    file: PathBuf,
    port: u16,
    open: AtomicBool,
    turns: mpsc::Sender<Turn>,
    /// 決め直しは 1 つずつ
    one: Mutex<()>,
    /// 起こしたときに、決めたとおりに開けられなかった理由
    failed: Mutex<Option<String>>,
    seen: Mutex<Seen>,
    /// 管理する人が足した範囲（社内で、ふつうの社内の番号ではない物を使っている会社や VPN のため）
    also: Mutex<Vec<Range>>,
}

/// 起こしてから届いた、ほかの PC からの通信（時刻・番号）。
#[derive(Default)]
struct Seen {
    came: Option<(String, IpAddr)>,
    turned_away: Option<(String, IpAddr)>,
}

/// 口を開ける。ほかの PC へ開けられなくても、サーバーの中だけでは使えるようにして、理由を残す。
pub async fn start(home: &Path, port: u16) -> io::Result<(Network, Door)> {
    let file = home.join(FILE);
    let (want, also) = wanted(&file);
    let (wide, now, failed) = match want {
        false => (false, open(port, false).await?, None),
        true => match open(port, true).await {
            Ok(l) => (true, l, None),
            Err(e) => (false, open(port, false).await?, Some(e.to_string())),
        },
    };
    let (turns, asked) = mpsc::channel(1);
    let net = Network {
        file,
        port,
        open: wide.into(),
        turns,
        one: Mutex::default(),
        failed: Mutex::new(failed),
        seen: Mutex::default(),
        also: also.into(),
    };
    Ok((net, Door { now, port, wide, turns: asked }))
}

/// 開けると決めてあるか・足した範囲。読めなければ、開けない・足さない。
fn wanted(file: &Path) -> (bool, Vec<Range>) {
    let v = std::fs::read(file).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).unwrap_or_default();
    let also = v["also"].as_array().into_iter().flatten().filter_map(|t| Range::asked(t.as_str()?).ok());
    (v["open"] == true, also.take(ALSO_MAX).collect())
}

impl Network {
    pub fn is_open(&self) -> bool {
        self.open.load(Ordering::SeqCst)
    }

    /// ほかの PC からの問い合わせを通してよいか。だめなら、相手に見せる理由。
    pub fn check(&self, peer: Peer, at: impl FnOnce() -> String) -> Result<(), &'static str> {
        if peer.here() {
            return Ok(());
        }
        // 閉じる前からつながっている通信も、ここで止まる
        if !self.is_open() {
            return Err("いまは、ほかの PC から開けないようにしてあります。");
        }
        let ok = peer.within(&self.ranges());
        let mut seen = self.seen.lock().unwrap_or_else(|e| e.into_inner());
        *(if ok { &mut seen.came } else { &mut seen.turned_away }) = Some((at(), peer.0));
        match ok {
            true => Ok(()),
            false => Err("この PC は、まだ通すようになっていません（社内の番号ではないため）。DataRelay の管理する人に伝えると、「共通設定」の「ほかの PC から開く」で、開けるようにできます。"),
        }
    }

    /// 開ける・閉じる。口を替えられてから、決めたことを残す。待つので、裏の糸で呼ぶ。
    pub fn set(&self, open: bool) -> Result<(), String> {
        let _one = self.one.lock().unwrap_or_else(|e| e.into_inner());
        // 閉じるときは、先に断り始める
        if !open {
            self.open.store(false, Ordering::SeqCst);
        }
        let (done, made) = oneshot::channel();
        self.turns.blocking_send((open, done)).map_err(|_| "待ち受けの係が止まっています。サーバーを起こし直してください")?;
        made.blocking_recv()
            .map_err(|_| "待ち受けの係が止まっています。サーバーを起こし直してください".to_string())?
            .map_err(|e| format!("ポート {} を開け直せませんでした: {e}", self.port))?;
        let kept = self.keep(open, &self.also());
        self.open.store(open, Ordering::SeqCst);
        *self.failed.lock().unwrap_or_else(|e| e.into_inner()) = None;
        kept.map_err(|e| format!("いまは切り替わりましたが、決めたことを保存できませんでした。サーバーを起こし直すと戻ります: {e}"))
    }

    fn keep(&self, open: bool, also: &[Range]) -> io::Result<()> {
        let part = self.file.with_extension("json.new");
        let also: Vec<String> = also.iter().map(Range::to_string).collect();
        let text = serde_json::to_vec_pretty(&json!({"open": open, "also": also})).unwrap_or_default();
        std::fs::write(&part, text).and_then(|_| std::fs::rename(&part, &self.file))
    }

    fn also(&self) -> Vec<Range> {
        self.also.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// 通す範囲のすべて。
    pub fn ranges(&self) -> Vec<Range> {
        INSIDE.into_iter().chain(self.also()).collect()
    }

    /// 入れてもらった番号を通すか。通さないなら、足す範囲。
    pub fn look(&self, text: &str) -> Result<Value, String> {
        let r = Range::asked(text)?;
        Ok(json!({"ok": true, "range": r.to_string(), "passes": self.ranges().iter().any(|x| x.covers(r))}))
    }

    /// 通す範囲を足す・やめる。→ 足した・やめた範囲
    pub fn widen(&self, text: &str, on: bool) -> Result<String, String> {
        let r = Range::asked(text)?;
        let _one = self.one.lock().unwrap_or_else(|e| e.into_inner());
        let mut also = self.also();
        // 足すときは、含まれる物を 1 つにまとめる
        also.retain(|x| if on { !r.covers(*x) } else { *x != r });
        if on && !INSIDE.iter().chain(&also).any(|x| x.covers(r)) {
            if also.len() >= ALSO_MAX {
                return Err(format!("足せる範囲は {ALSO_MAX} 個までです。使っていない物を外してください"));
            }
            also.push(r);
        }
        self.keep(self.is_open(), &also).map_err(|e| format!("決めたことを保存できませんでした: {e}"))?;
        *self.also.lock().unwrap_or_else(|e| e.into_inner()) = also;
        self.seen.lock().unwrap_or_else(|e| e.into_inner()).turned_away = None;
        Ok(r.to_string())
    }

    /// 起こしたときに開けられなかった理由（記録に残す）。
    pub fn failed(&self) -> Option<String> {
        self.failed.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn show(&self) -> Value {
        let seen = self.seen.lock().unwrap_or_else(|e| e.into_inner());
        let ranges = self.ranges();
        let (firewall, narrow) = crate::firewall::look(self.port, &ranges);
        let also: Vec<String> = ranges[INSIDE.len()..].iter().map(Range::to_string).collect();
        let one = |x: &Option<(String, IpAddr)>| x.as_ref().map(|(at, ip)| json!({"at": at, "ip": ip}));
        json!({"ok": true, "open": self.is_open(), "port": self.port, "name": names().first(), "ips": addresses(&ranges), "came": one(&seen.came),
               "turned_away": one(&seen.turned_away), "failed": self.failed().is_some(),
               "firewall": firewall.id(), "narrow": narrow, "also": also})
    }
}

/// この PC の名前（ほかの PC が、URL に書く名前）。人に伝える物を先に。
pub fn names() -> Vec<String> {
    let given = [paths::host_name(), std::env::var("COMPUTERNAME").ok(), paths::host_full_name()];
    let mut out: Vec<String> = vec![];
    for n in given.into_iter().flatten().map(|n| n.trim().to_lowercase()) {
        if !n.is_empty() && !out.contains(&n) {
            out.push(n);
        }
    }
    out
}

/// この PC の番号（通す範囲の物だけ）。ふだんの通信に使う物を先に。
fn addresses(ranges: &[Range]) -> Vec<IpAddr> {
    // 通信はしない（どの口から出るかを OS に聞くだけ。192.0.2.1 は、だれも使わない見本の番号）
    let usual = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).and_then(|s| s.connect(("192.0.2.1", 9)).and_then(|_| s.local_addr()));
    let named = names().iter().filter_map(|n| (n.as_str(), 0).to_socket_addrs().ok()).flatten().collect::<Vec<_>>();
    let mut out: Vec<IpAddr> = vec![];
    for ip in usual.into_iter().chain(named).map(|a| a.ip()) {
        if !out.contains(&ip) && !ip.is_loopback() && Peer(ip).within(ranges) {
            out.push(ip);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_addresses_used_inside_are_let_in() {
        let peer = |ip: &str| Peer(ip.parse::<IpAddr>().unwrap().to_canonical());
        for ip in ["10.1.2.3", "172.16.0.1", "172.31.255.1", "192.168.1.5", "::ffff:192.168.1.5", "100.64.0.1", "100.127.255.1"] {
            assert!(peer(ip).within(&INSIDE), "{ip}");
        }
        for ip in ["8.8.8.8", "172.32.0.1", "0.0.0.0", "169.254.1.1", "2001:db8::1", "::ffff:8.8.8.8", "100.63.0.1", "100.128.0.1"] {
            assert!(!peer(ip).within(&INSIDE), "{ip}");
        }
        assert!(peer("::ffff:127.0.0.1").here() && !peer("192.168.1.5").here());
    }

    #[test]
    fn a_range_is_read_and_compared() {
        let r = |t: &str| Range::asked(t).map(|r| r.to_string());
        assert_eq!((r("133.10.20.30").unwrap(), r(" 133.10.9.9/16 ").unwrap()), ("133.10.20.0/24".into(), "133.10.0.0/16".into()));
        assert_eq!(r("133.10.20.0/255.255.254.0").unwrap(), "133.10.20.0/23");
        for bad in [
            "",
            "abc",
            "133.10.20",
            "133.10.20.0/33",
            "133.10.20.0/255.0.255.0",
            "133.0.0.0/8",
            "0.0.0.0/0",
            "127.0.0.1",
            "169.254.1.1",
            "239.1.1.1",
        ] {
            assert!(Range::asked(bad).is_err(), "{bad}");
        }
        // Windows が返す形
        let before = "10.0.0.0/255.0.0.0,172.16.0.0/255.240.0.0,192.168.0.0/255.255.0.0";
        assert!(permits(before, &INSIDE[..3]) && !permits(before, &INSIDE) && !permits("LocalSubnet", &INSIDE[..1]));
        assert!(permits(&format!("{before},100.64.0.0/255.192.0.0"), &INSIDE) && permits("*", &INSIDE));
    }

    #[test]
    fn the_door_widens_and_narrows_and_remembers() {
        let home = std::env::temp_dir().join(format!("dr-net-{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        let io = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let (net, mut door) = io.block_on(start(&home, port)).unwrap();
        assert!(!net.is_open() && door.local_addr().unwrap().ip().is_loopback(), "決めるまでは、中だけ");
        let far = Peer("192.168.1.5".parse().unwrap());
        assert!(net.check(far, String::new).is_err());
        let at = std::sync::Arc::new(Mutex::new(None));
        io.spawn({
            let at = at.clone();
            async move {
                loop {
                    let _ = door.accept().await;
                    *at.lock().unwrap() = door.local_addr().ok();
                }
            }
        });
        // 本当に替わったかは、つないでから、口の番号で確かめる
        let bound = || {
            std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
            std::thread::sleep(Duration::from_millis(200));
            at.lock().unwrap().take().unwrap().ip().is_unspecified()
        };
        for want in [true, false, true, true] {
            net.set(want).unwrap();
            assert_eq!((net.is_open(), wanted(&home.join(FILE)).0, bound()), (want, want, want));
            assert_eq!(net.check(far, String::new).is_ok(), want);
        }
        assert!(net.check(Peer("8.8.8.8".parse().unwrap()), String::new).is_err());
        let v = net.show();
        assert_eq!((&v["came"]["ip"], &v["turned_away"]["ip"]), (&json!("192.168.1.5"), &json!("8.8.8.8")));
        // 断った番号の範囲を足すと通り、開け閉めしても残り、外すと、また断る
        assert_eq!(
            (net.look("8.8.8.8").unwrap()["passes"].clone(), net.look("10.9.9.9").unwrap()["passes"].clone()),
            (json!(false), json!(true))
        );
        assert_eq!(net.widen("8.8.8.8", true).unwrap(), "8.8.8.0/24");
        net.widen("10.1.2.3", true).unwrap();
        net.set(false).unwrap();
        net.set(true).unwrap();
        assert!(net.check(Peer("8.8.8.200".parse().unwrap()), String::new).is_ok());
        assert_eq!(
            (wanted(&home.join(FILE)).1, &net.show()["turned_away"]),
            (vec![Range::asked("8.8.8.0/24").unwrap()], &Value::Null),
            "いつも通す物は、重ねて足さない"
        );
        net.widen("8.8.0.0/16", true).unwrap();
        assert_eq!(net.show()["also"], json!(["8.8.0.0/16"]), "含まれる物は、1 つにまとめる");
        net.widen("8.8.0.0/16", false).unwrap();
        assert!(net.check(Peer("8.8.8.8".parse().unwrap()), String::new).is_err());
        std::fs::remove_dir_all(&home).ok();
    }

    #[test]
    fn a_broken_note_keeps_it_closed() {
        let f = std::env::temp_dir().join(format!("dr-net-bad-{}.json", std::process::id()));
        for (text, want) in
            [("{\"open\":true}", true), ("{\"open\":1}", false), ("{", false), ("", false), ("{\"open\":true,\"also\":3}", true)]
        {
            std::fs::write(&f, text).unwrap();
            assert_eq!(wanted(&f), (want, vec![]), "{text}");
        }
        std::fs::remove_file(&f).ok();
        assert!(!wanted(&f).0);
    }
}
