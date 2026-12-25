//! ほかの PC から開けるようにする（GET・PUT /api/server/network）。
//!
//!   - 決めるまでは、このサーバーの中（127.0.0.1）だけで待つ。決めたら、ほかの PC からの通信も同じ番号（ポート）で受ける
//!   - 切り替えは、サーバーを起こし直さずに効く（待ち受けの口 `Door` を開け直す）。使っている人は切れない
//!   - 相手は、社内で使う番号（プライベート アドレス）だけ。ほかは、ログインの前に断る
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
    /// 社内で使う番号か。
    pub fn inside(self) -> bool {
        matches!(self.0, IpAddr::V4(ip) if ip.is_private()) || self.here()
    }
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
    let want = wanted(&file);
    let (wide, now, failed) = match want {
        false => (false, open(port, false).await?, None),
        true => match open(port, true).await {
            Ok(l) => (true, l, None),
            Err(e) => (false, open(port, false).await?, Some(e.to_string())),
        },
    };
    let (turns, asked) = mpsc::channel(1);
    let net = Network { file, port, open: wide.into(), turns, one: Mutex::default(), failed: Mutex::new(failed), seen: Mutex::default() };
    Ok((net, Door { now, port, wide, turns: asked }))
}

/// 開けると決めてあるか。読めなければ、開けない。
fn wanted(file: &Path) -> bool {
    std::fs::read(file).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).is_some_and(|v| v["open"] == true)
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
        let ok = peer.inside();
        let mut seen = self.seen.lock().unwrap_or_else(|e| e.into_inner());
        *(if ok { &mut seen.came } else { &mut seen.turned_away }) = Some((at(), peer.0));
        match ok {
            true => Ok(()),
            false => Err("社内の番号（プライベート アドレス）ではない所からは開けません。"),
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
        let part = self.file.with_extension("json.new");
        let text = serde_json::to_vec_pretty(&json!({"open": open})).unwrap_or_default();
        let kept = std::fs::write(&part, text).and_then(|_| std::fs::rename(&part, &self.file));
        self.open.store(open, Ordering::SeqCst);
        *self.failed.lock().unwrap_or_else(|e| e.into_inner()) = None;
        kept.map_err(|e| format!("いまは切り替わりましたが、決めたことを保存できませんでした。サーバーを起こし直すと戻ります: {e}"))
    }

    /// 起こしたときに開けられなかった理由（記録に残す）。
    pub fn failed(&self) -> Option<String> {
        self.failed.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn show(&self) -> Value {
        let seen = self.seen.lock().unwrap_or_else(|e| e.into_inner());
        let one = |x: &Option<(String, IpAddr)>| x.as_ref().map(|(at, ip)| json!({"at": at, "ip": ip}));
        json!({"ok": true, "open": self.is_open(), "port": self.port, "name": names().first(), "ips": addresses(), "came": one(&seen.came),
               "turned_away": one(&seen.turned_away), "failed": self.failed().is_some(),
               "firewall": crate::firewall::state(self.port).id()})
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

/// この PC の番号（社内の物だけ）。ふだんの通信に使う物を先に。
fn addresses() -> Vec<IpAddr> {
    // 通信はしない（どの口から出るかを OS に聞くだけ。192.0.2.1 は、だれも使わない見本の番号）
    let usual = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).and_then(|s| s.connect(("192.0.2.1", 9)).and_then(|_| s.local_addr()));
    let named = names().iter().filter_map(|n| (n.as_str(), 0).to_socket_addrs().ok()).flatten().collect::<Vec<_>>();
    let mut out: Vec<IpAddr> = vec![];
    for ip in usual.into_iter().chain(named).map(|a| a.ip()) {
        if !out.contains(&ip) && !ip.is_loopback() && Peer(ip).inside() {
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
        for ip in ["127.0.0.1", "10.1.2.3", "172.16.0.1", "172.31.255.1", "192.168.1.5", "::1", "::ffff:192.168.1.5"] {
            assert!(peer(ip).inside(), "{ip}");
        }
        for ip in ["8.8.8.8", "172.32.0.1", "0.0.0.0", "169.254.1.1", "2001:db8::1", "::ffff:8.8.8.8"] {
            assert!(!peer(ip).inside(), "{ip}");
        }
        assert!(peer("::ffff:127.0.0.1").here() && !peer("192.168.1.5").here());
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
            assert_eq!((net.is_open(), wanted(&home.join(FILE)), bound()), (want, want, want));
            assert_eq!(net.check(far, String::new).is_ok(), want);
        }
        assert!(net.check(Peer("8.8.8.8".parse().unwrap()), String::new).is_err());
        let v = net.show();
        assert_eq!((&v["came"]["ip"], &v["turned_away"]["ip"]), (&json!("192.168.1.5"), &json!("8.8.8.8")));
        std::fs::remove_dir_all(&home).ok();
    }

    #[test]
    fn a_broken_note_keeps_it_closed() {
        let f = std::env::temp_dir().join(format!("dr-net-bad-{}.json", std::process::id()));
        for (text, want) in [("{\"open\":true}", true), ("{\"open\":1}", false), ("{", false), ("", false)] {
            std::fs::write(&f, text).unwrap();
            assert_eq!(wanted(&f), want, "{text}");
        }
        std::fs::remove_file(&f).ok();
        assert!(!wanted(&f));
    }
}
