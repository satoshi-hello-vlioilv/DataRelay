//! 新しい版へ替える・前の版へ戻す（/api/server/update）。
//! ほかの PC のブラウザーから替えられるのは、公開されている版（releases.rs）と、このサーバーで動かしたことのある版だけ。
//!
//!   1. 配る ZIP（DataRelay_v版.zip。サーバーが落とす・画面へ落とす・サーバーの中で選ぶ）を、置き場の app\版 へ広げる。広げた exe は、対象からは書き換えられない（置き場は守られている）
//!   2. 広げた版を、空の置き場で試しに起こす。答えなければ、ここでやめる（いまの版は動いたまま）
//!   3. いまの exe を「つなぎ役」（--switch）としてもう 1 つ起こし、自分は終わる
//!   4. つなぎ役は、前の版が終わるのを待ち、設定の写しを backup へ取り、新しい版を起こす。答えなければ、前の版を起こし直す
//!
//! 戻すときも、2 から先は同じ。起こしたことのある版は versions.json に残し、exe が残っている物だけを、戻せる版として見せる。
//! 利用者が、いつものフォルダーへ上書きする・新しい版の exe を直に起こす替え方も使える（moved_on・offered・take_folder）。
//! 設定は、戻しても今のまま使う（戻すたびに、そのあいだの変更が消えないように）。写しは、壊れたときのために残す。

use datarelay_core::{paths, program, version};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant, SystemTime};

pub const EXE: &str = if cfg!(windows) { "DataRelay.exe" } else { "DataRelay" };
/// 2.260.0 までの exe とフォルダーの名前。その版の ZIP へ戻すときに要る
const OLD_EXE: &str = if cfg!(windows) { "DataRelayServer.exe" } else { "DataRelayServer" };
const OLD_PREFIX: &str = "DataRelayServer/";
/// デスクトップ版の ZIP にだけ入っている物（2.257.0 までは、同じ名前の ZIP で配っていた）
const DESKTOP_ONLY: &str = "DataRelay/install_local.cmd";
/// 画面へ落とした ZIP を置く名前
const DROPPED: &str = "dropped.zip";
/// 新しい版を落とすページ
pub const PAGE: &str = "https://github.com/satoshi-hello-vlioilv/DataRelay/releases/latest";
/// つなぎ役に渡す、切り替えの用意
const PLAN: &str = "switch.json";
const PREFIX: &str = "DataRelay/";
/// 広げた大きさと数の上限（壊れた・作りものの ZIP で、置き場を埋めない）
const MAX_BYTES: u64 = 1024 * 1024 * 1024;
const MAX_FILES: usize = 5000;
/// 前の版が終わるのを待つ長さ・起こした版が答えるのを待つ長さ
const LEAVE: Duration = Duration::from_secs(120);
const ANSWER: Duration = Duration::from_secs(90);
/// 切り替えの途中と見なす長さ（つなぎ役が途中で止められたときに、いつまでも待たせない）
const MOVING: Duration = Duration::from_secs(300);
/// 残しておく版と、設定の写しの数
const KEEP: usize = 3;

type Made<T> = Result<T, String>;

fn stamp(form: &str) -> String {
    version::local_time(SystemTime::now(), form)
}

/// 途中で切れた物を残さないよう、書き終えてから名前を替える。
fn write(path: &Path, v: &Value) -> std::io::Result<()> {
    let part = path.with_extension("part");
    std::fs::write(&part, v.to_string())?;
    std::fs::rename(part, path)
}

/// 読めない・無いときは Null。
fn read(path: &Path) -> Value {
    std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null)
}

/// 版の新しい順に並べるための形。
pub fn order(v: &str) -> Vec<u64> {
    v.split(['.', '-']).map(|n| n.parse().unwrap_or(0)).collect()
}

/// いま動いている版と、これまでに起こした版。
pub struct Versions {
    home: PathBuf,
    version: String,
    title: String,
    exe: PathBuf,
    port: u16,
    /// 次に起こす版へも渡す指定（置き場・番号・窓を出さない）
    args: Vec<String>,
}

/// ZIP の中身のあらまし。
struct Pack {
    /// ZIP の中のいちばん上のフォルダーと、exe の名前
    prefix: &'static str,
    exe: &'static str,
    version: String,
    title: String,
}

impl Versions {
    pub fn new(home: PathBuf, version: String, title: String, exe: PathBuf, port: u16, args: Vec<String>) -> Self {
        Versions { home, version, title, exe, port, args }
    }

    pub fn current(&self) -> &str {
        &self.version
    }

    fn app(&self) -> PathBuf {
        self.home.join("app")
    }

    /// 起こした記録を残す。同じ exe は 1 行にまとめる。
    pub fn started(&self) {
        let _ = std::fs::remove_file(self.home.join(DROPPED));
        let now = stamp("%Y-%m-%d %H:%M:%S");
        let mut all = self.all();
        // 先頭が、この前まで動いていた版
        if let Some(before) = all.first_mut() {
            before["until"] = json!(now);
        }
        all.retain(|v| v["exe"] != json!(self.exe));
        all.insert(0, json!({"version": self.version, "title": self.title, "exe": self.exe, "at": now, "pid": std::process::id()}));
        all.truncate(20);
        let _ = write(&self.home.join("versions.json"), &json!(all));
    }

    fn all(&self) -> Vec<Value> {
        read(&self.home.join("versions.json")).as_array().cloned().unwrap_or_default()
    }

    /// 戻せる版（exe とアプリのフォルダーが残っている物）。起こした新しい順に、版ごとに 1 つ。
    fn kept(&self) -> Vec<Value> {
        let mut seen = vec![self.version.clone()];
        let there = |v: &Value| {
            let exe = Path::new(v["exe"].as_str().unwrap_or(""));
            exe.is_file() && program::find_program_from(exe).is_some_and(|p| version::of_program(&p).as_deref() == v["version"].as_str())
        };
        let mut new = |v: &Value| {
            let name = v["version"].as_str().unwrap_or("").to_string();
            !seen.contains(&name) && (seen.push(name), true).1
        };
        self.all().into_iter().filter(there).filter(|v| new(v)).collect()
    }

    /// 画面に出す様子。ダウンロードのフォルダーに新しい版の ZIP があれば、選ばなくても見つける。
    pub fn show(&self) -> Value {
        let kept: Vec<Value> =
            self.kept().iter().map(|v| json!({"version": v["version"], "title": v["title"], "until": v["until"]})).collect();
        json!({"ok": true, "version": self.version, "found": self.found(), "kept": kept, "moving": self.moving(), "last": read(&self.home.join("update.json"))})
    }

    /// つなぎ役が、まだ見届けている途中か（結果は、このあと書かれる）。
    fn moving(&self) -> bool {
        let made = std::fs::metadata(self.home.join(PLAN)).and_then(|m| m.modified());
        made.is_ok_and(|t| t.elapsed().unwrap_or_default() < MOVING)
    }

    /// ダウンロードのフォルダーの、いまより新しい版の ZIP のうち、いちばん新しい物。
    fn found(&self) -> Value {
        let Some(dir) = paths::home_dir().map(|h| Path::new(&h).join("Downloads")) else { return Value::Null };
        // 同じ名前で 2 度落とすと「DataRelay_v1.2.3 (1).zip」になる
        let named = |p: &Path| {
            let name = p.file_name()?.to_str()?.strip_prefix("DataRelay_v")?.strip_suffix(".zip")?;
            Some(name.split(' ').next()?.to_string()).filter(|v| paths::safe_version(v))
        };
        let zips = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path());
        let mut all: Vec<(Vec<u64>, PathBuf)> = zips.filter_map(|p| Some((order(&named(&p)?), p))).collect();
        all.sort();
        all.iter().rev().take_while(|(v, _)| *v > order(&self.version)).find_map(|(_, p)| self.look(p).ok()).unwrap_or(Value::Null)
    }

    /// 画面へ落とした ZIP を置き、版と題を返す。
    pub fn dropped(&self, zip: &[u8]) -> Made<Value> {
        let at = self.drop_at();
        std::fs::write(&at, zip).map_err(|e| format!("ZIP を受け取れませんでした: {e}"))?;
        self.look(&at).inspect_err(|_| _ = std::fs::remove_file(&at))
    }

    /// 画面へ落とした ZIP を置く所。
    pub fn drop_at(&self) -> PathBuf {
        self.home.join(DROPPED)
    }

    /// 公開されている版の ZIP（中身は確かめてある）へ替える用意をする。
    pub fn take_released(&self, version: &str, zip: &[u8]) -> Made<(String, PathBuf)> {
        let at = self.drop_at();
        std::fs::write(&at, zip).map_err(|e| format!("ZIP を置けませんでした: {e}"))?;
        let made = match read_pack(&at) {
            Ok(p) if p.version == version => self.take_zip(&at),
            Ok(p) => Err(format!("ZIP の中の版（{}）が、選んだ版（{version}）と違います", p.version)),
            Err(e) => Err(e),
        };
        let _ = std::fs::remove_file(&at);
        made
    }

    /// 選んだ ZIP の版と題。
    pub fn look(&self, zip: &Path) -> Made<Value> {
        let p = read_pack(zip)?;
        let newer = order(&p.version).cmp(&order(&self.version)) as i8;
        Ok(json!({"ok": true, "file": zip, "version": p.version, "title": p.title, "newer": newer}))
    }

    /// ZIP の版へ替える用意をする。返した物を `leave` に渡すと、つなぎ役が起きる。
    pub fn take_zip(&self, zip: &Path) -> Made<(String, PathBuf)> {
        let p = read_pack(zip)?;
        if p.version == self.version {
            return Err(format!("いま動いている版と同じです（{}）", p.version));
        }
        let to = self.app().join(&p.version);
        if self.exe.starts_with(&to) {
            return Err("いま動いている版のフォルダーには、書き込めません".into());
        }
        self.placed(&to, &p.version, p.exe, || unpack(zip, &to, &p))
    }

    /// 起こされた別の exe が、いまより新しい版のアプリのフォルダーにあれば、その版。
    pub fn offered(&self, exe: &Path) -> Option<String> {
        let dir = exe.parent().filter(|d| program::is_program(d))?;
        version::of_program(dir).filter(|v| exe.is_file() && paths::safe_version(v) && order(v) > order(&self.version))
    }

    /// 起こされた新しい版（offered）へ替える用意をする。元のフォルダーは消されうるので、置き場へ写した物を使う。
    pub fn take_folder(&self, exe: &Path) -> Made<(String, PathBuf)> {
        let version = self.offered(exe).ok_or("新しい版のフォルダーが見つかりません")?;
        let (from, name) = (exe.parent().unwrap_or(exe), exe.file_name().and_then(|n| n.to_str()).unwrap_or(EXE));
        let to = self.app().join(&version);
        if from == to {
            return self.tried(exe, &version).map(|exe| (version, exe)); // もう置き場にある版
        }
        self.placed(&to, &version, name, || {
            if to.exists() {
                std::fs::remove_dir_all(&to).map_err(|e| format!("前に広げた物を消せません: {e}"))?;
            }
            copy(from, &to).map_err(|e| format!("新しい版を写せませんでした: {e}"))
        })
    }

    /// to へ置いて（put）、試しに起こす。どちらかがだめなら、置いた物を片づける。
    fn placed(&self, to: &Path, version: &str, exe: &str, put: impl FnOnce() -> Made<()>) -> Made<(String, PathBuf)> {
        let made = put().and_then(|_| self.tried(&to.join(exe), version));
        if made.is_err() {
            let _ = std::fs::remove_dir_all(to);
        }
        made.map(|exe| (version.to_string(), exe))
    }

    /// 前に使った版へ戻す用意をする。
    pub fn take_kept(&self, want: &str) -> Made<(String, PathBuf)> {
        let found = self.kept().into_iter().find(|v| v["version"] == want).ok_or("この版は、もう残っていません")?;
        self.tried(Path::new(found["exe"].as_str().unwrap_or("")), want).map(|exe| (want.into(), exe))
    }

    /// 空の置き場で試しに起こし、答えるかを確かめる。
    fn tried(&self, exe: &Path, name: &str) -> Made<PathBuf> {
        let home = self.home.join("trial");
        let _ = std::fs::remove_dir_all(&home);
        let port = std::net::TcpListener::bind("127.0.0.1:0").and_then(|l| l.local_addr()).map_err(|e| e.to_string())?.port();
        let run = || -> Made<()> {
            let mut child = clean(exe)
                .args(["--headless", "--port", &port.to_string(), "--home"])
                .arg(&home)
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn()
                .map_err(|e| format!("版 {name} を起動できませんでした: {e}"))?;
            let ok = answers(&mut child, port, Duration::ZERO);
            let _ = child.kill();
            let _ = child.wait();
            let why = child.stderr.take().map(|e| BufReader::new(e).lines().map_while(Result::ok).last().unwrap_or_default());
            ok.map_err(|_| format!("版 {name} を試しに起動しましたが、動きませんでした。{}", why.unwrap_or_default()))
        };
        let made = run();
        let _ = std::fs::remove_dir_all(&home);
        made.map(|_| exe.into())
    }

    /// つなぎ役を起こす。このプロセスが終わると、つなぎ役が続きをする（標準入力が閉じたことで、終わったと分かる）。
    pub fn leave(&self, version: &str, exe: &Path) -> Made<()> {
        let side = |v: &str, exe: &Path| json!({"version": v, "exe": exe});
        let plan = json!({"home": self.home, "port": self.port, "args": self.args, "from": side(&self.version, &self.exe), "to": side(version, exe)});
        let file = self.home.join(PLAN);
        write(&file, &plan).map_err(|e| format!("切り替えの用意を書けませんでした: {e}"))?;
        let mut child = clean(&self.exe)
            .arg("--switch")
            .arg(&file)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("切り替えを始められませんでした: {e}"))?;
        std::mem::forget(child.stdin.take()); // 終わるまで開けておく
        Ok(())
    }
}

/// 置き場の指定を引き継がずに起こす（このプロセスが、自分のために書き換えてあるため）。
pub fn clean(exe: &Path) -> Command {
    let mut c = Command::new(exe);
    c.stdin(Stdio::null()).env_remove("NAVI_LOCAL_ROOT").env_remove("NAVI_DATA_ROOT");
    c
}

fn read_pack(zip: &Path) -> Made<Pack> {
    let bad = |_| "DataRelay の ZIP ではありません（DataRelay_v….zip を選んでください）".to_string();
    let mut z = open(zip)?;
    if z.index_for_name(DESKTOP_ONLY).is_some() {
        return Err("これはデスクトップ版（2.257.0 まで）の ZIP です。2.261.0 より新しい DataRelay_v….zip を選んでください".into());
    }
    // GitHub が自動で並べる「Source code (zip)」。名前が似ているので、取り違えたと分かるように言う
    if z.file_names().flatten().any(|n| n.ends_with("/desktop/Cargo.toml")) {
        return Err("これはプログラムの元（Source code）の ZIP です。DataRelay_v….zip を選んでください".into());
    }
    let shapes = [(PREFIX, EXE), (OLD_PREFIX, OLD_EXE)];
    let (prefix, exe) = shapes.into_iter().find(|(p, e)| z.index_for_name(&format!("{p}{e}")).is_some()).ok_or_else(|| bad(()))?;
    let mut text = |name: &str| -> Made<String> {
        let mut f = z.by_name(&format!("{prefix}{name}")).map_err(|_| bad(()))?;
        let mut s = String::new();
        f.by_ref().take(32 * 1024 * 1024).read_to_string(&mut s).map_err(|_| bad(()))?;
        Ok(s)
    };
    // 配る ZIP に入っている、版の目印だけを読む（更新履歴は exe の中にあり、ZIP には入れていない。tests/test_server.py が、配る形の ZIP で確かめる）
    let mark = text("lib/navi_version.py")?;
    let found = version::version_in(&mark);
    if !paths::safe_version(&found) {
        return Err(bad(()));
    }
    Ok(Pack { prefix, exe, version: found, title: version::title_in(&mark) })
}

fn open(zip: &Path) -> Made<zip::ZipArchive<std::fs::File>> {
    let f = std::fs::File::open(zip).map_err(|e| format!("ZIP を開けません: {e}"))?;
    zip::ZipArchive::new(f).map_err(|_| "ZIP が壊れているか、落とし終わっていません。もう一度落としてください".into())
}

/// いちばん上のフォルダーの下を to へ広げる。外へ出る名前・大きすぎる物は断る。
fn unpack(zip: &Path, to: &Path, pack: &Pack) -> Made<()> {
    let no = |e: std::io::Error| format!("ZIP を広げられませんでした: {e}");
    let mut z = open(zip)?;
    if z.len() > MAX_FILES {
        return Err("ZIP の中のファイルが多すぎます".into());
    }
    if to.exists() {
        std::fs::remove_dir_all(to).map_err(|e| format!("前に広げた物を消せません: {e}"))?;
    }
    let mut left = MAX_BYTES;
    for i in 0..z.len() {
        let mut f = z.by_index(i).map_err(|_| "ZIP が壊れています。もう一度落としてください")?;
        let name = f.enclosed_name().ok_or("ZIP の中に、外を指す名前があります")?;
        let Ok(rest) = name.strip_prefix(pack.prefix) else {
            return Err("ZIP の中に、知らないフォルダーがあります".into());
        };
        let at = to.join(rest);
        if f.is_dir() {
            std::fs::create_dir_all(&at).map_err(no)?;
            continue;
        }
        at.parent().map_or(Ok(()), std::fs::create_dir_all).map_err(no)?;
        let mut out = std::fs::File::create(&at).map_err(no)?;
        let wrote = std::io::copy(&mut f.by_ref().take(left + 1), &mut out).map_err(no)?;
        left = left.checked_sub(wrote).ok_or("ZIP の中身が大きすぎます")?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(to.join(pack.exe), std::fs::Permissions::from_mode(0o755)).map_err(no)?;
    }
    Ok(())
}

/// 画面から新しい版へ替えたあとで、前からの場所にある古い exe が起こされたら、替えた先の exe を返す（いつの間にか前の版に戻らないように）。
/// もっと新しい版が別の所で起こされたとき・前の版へ戻してあるとき・上書きして版を替えたフォルダーなら、起こされた物をそのまま使う。
pub fn moved_on(home: &Path, exe: &Path) -> Option<PathBuf> {
    let mine = version::of_program(&program::find_program_from(exe)?)?;
    let last = read(&home.join("update.json"));
    let to = last["to"].as_str().filter(|to| last["ok"] == true && order(to) > order(&mine))?;
    let all = read(&home.join("versions.json"));
    // 前の版を上書きして戻したフォルダー: 前にここから起こした版と違う・いちばん最後に使ったのがここ
    let here = all.as_array()?.iter().position(|v| v["exe"] == json!(exe));
    if here.is_some_and(|i| i == 0 || all[i]["version"] != json!(mine)) {
        return None;
    }
    let found = all.as_array()?.iter().find(|v| v["version"] == to)?["exe"].as_str().map(PathBuf::from)?;
    (found.is_file() && found != exe).then_some(found)
}

/// ログインのページが返るか。
fn alive(port: u16) -> bool {
    let ask = || -> std::io::Result<String> {
        let mut s = TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_secs(2))?;
        s.set_read_timeout(Some(Duration::from_secs(5)))?;
        write!(s, "GET / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n")?;
        let mut b = vec![];
        s.take(64 * 1024).read_to_end(&mut b)?;
        Ok(String::from_utf8_lossy(&b).into_owned())
    };
    ask().is_ok_and(|t| t.starts_with("HTTP/1.1") && t.contains("DataRelay"))
}

/// 起こした物が答えるまで待つ。答えてから settle のあいだ、続けて動いているかも見る。
fn answers(child: &mut Child, port: u16, settle: Duration) -> Made<()> {
    let end = Instant::now() + ANSWER;
    let mut since = None;
    while Instant::now() < end {
        if let Ok(Some(code)) = child.try_wait() {
            return Err(format!("途中で終わりました（{code}）"));
        }
        if alive(port) {
            if since.get_or_insert_with(Instant::now).elapsed() >= settle {
                return Ok(());
            }
        } else {
            since = None;
        }
        std::thread::sleep(Duration::from_millis(300));
    }
    Err(format!("起動してから {} 秒待っても、答えが返りませんでした", ANSWER.as_secs()))
}

/// フォルダーの中身を写す（ほかを指すリンクは写さない）。
fn copy(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        match e.file_type()? {
            t if t.is_dir() => copy(&e.path(), &to.join(e.file_name()))?,
            t if t.is_file() => _ = std::fs::copy(e.path(), to.join(e.file_name()))?,
            _ => {}
        }
    }
    Ok(())
}

/// 設定の写し（利用者・つなぎ方・場所と、対象や予定）を取る。古い写しは KEEP 個まで残す。
fn back_up(home: &Path, from: &str) -> std::io::Result<()> {
    let all = home.join("backup");
    let to = all.join(format!("{}_v{from}", stamp("%Y%m%d-%H%M%S")));
    std::fs::create_dir_all(&to)?;
    for name in ["accounts.json", "network.json", "places.json"].map(|n| (home.join(n), to.join(n))) {
        if name.0.is_file() {
            std::fs::copy(name.0, name.1)?;
        }
    }
    let config = home.join("data").join("Config");
    if config.is_dir() {
        copy(&config, &to.join("Config"))?;
    }
    let mut old: Vec<PathBuf> = std::fs::read_dir(&all)?.flatten().map(|e| e.path()).collect();
    old.sort();
    old.iter().rev().skip(KEEP).for_each(|p| _ = std::fs::remove_dir_all(p));
    Ok(())
}

/// app の下の、使わなくなった版を片づける。残すのは、起こした新しい順に KEEP 個。
fn tidy(home: &Path) {
    let all = read(&home.join("versions.json"));
    // 記録が読めないときは、どれを使っているか分からないので、何も消さない
    let Some(all) = all.as_array().filter(|a| !a.is_empty()) else { return };
    let used: Vec<PathBuf> = all.iter().filter_map(|v| v["exe"].as_str()).take(KEEP).map(PathBuf::from).collect();
    for d in std::fs::read_dir(home.join("app")).into_iter().flatten().flatten().map(|e| e.path()) {
        if !used.iter().any(|exe| exe.starts_with(&d)) {
            let _ = std::fs::remove_dir_all(d);
        }
    }
}

/// つなぎ役（--switch）。前の版が終わるのを待って、新しい版を起こす。動かなければ、前の版を起こし直す。
pub fn switch(file: &Path) -> Made<()> {
    let plan = read(file);
    let home = PathBuf::from(plan["home"].as_str().ok_or("切り替えの用意が読めません")?);
    let port = plan["port"].as_u64().and_then(|p| u16::try_from(p).ok()).ok_or("切り替えの用意が読めません")?;
    let args: Vec<&str> = plan["args"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let start = |side: &str| -> Made<()> {
        let mut child = clean(Path::new(plan[side]["exe"].as_str().unwrap_or("")))
            .args(&args)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("起動できませんでした: {e}"))?;
        answers(&mut child, port, Duration::from_secs(3)).inspect_err(|_| {
            let _ = child.kill();
            let _ = child.wait();
        })
    };
    let wait = || -> Made<()> {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = std::io::copy(&mut std::io::stdin(), &mut std::io::sink());
            let _ = tx.send(());
        });
        rx.recv_timeout(LEAVE).map_err(|_| "前の版が終わりませんでした".to_string())?;
        // 置き場の錠と、窓を 1 つに限る印が外れるまで待つ（残っていると、新しい版が 2 つめと見なされて引っ込む）
        let end = Instant::now() + Duration::from_secs(10);
        while crate::hold(&home).is_err() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(100));
        }
        std::thread::sleep(Duration::from_millis(500));
        Ok(())
    };
    let told = |r: &Made<()>| {
        let v = json!({"at": stamp("%Y-%m-%d %H:%M:%S"), "from": plan["from"]["version"], "to": plan["to"]["version"], "ok": r.is_ok(), "why": r.as_ref().err()});
        let _ = write(&home.join("update.json"), &v);
    };
    wait().inspect_err(|e| told(&Err(e.clone())))?; // 前の版がまだ動いているので、何も起こさない
    let made = back_up(&home, plan["from"]["version"].as_str().unwrap_or(""))
        .map_err(|e| format!("設定の写しを取れませんでした: {e}"))
        .and_then(|_| start("to"));
    told(&made);
    match made {
        Ok(()) => tidy(&home),
        Err(_) => start("from")?,
    }
    let _ = std::fs::remove_file(file);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("dr-update-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn zip(at: &Path, files: &[(&str, &str)]) {
        let mut z = zip::ZipWriter::new(std::fs::File::create(at).unwrap());
        for (n, t) in files {
            z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(t.as_bytes()).unwrap();
        }
        z.finish().unwrap();
    }

    #[test]
    fn an_overwritten_folder_is_used_as_it_is() {
        let d = dir("over");
        let app = |name: &str, v: &str| {
            let at = d.join(name);
            for (f, t) in
                [("lib/navi_version.py", format!("APP_VERSION='{v}'")), ("templates/index.html", String::new()), (EXE, String::new())]
            {
                std::fs::create_dir_all(at.join(f).parent().unwrap()).unwrap();
                std::fs::write(at.join(f), t).unwrap();
            }
            at.join(EXE)
        };
        let (mine, new) = (app("いつもの", "1.1.0"), app("app", "1.2.0"));
        let row = |v: &str, exe: &Path| json!({"version": v, "exe": exe});
        let started = |rows: Value| write(&d.join("versions.json"), &rows).unwrap();
        write(&d.join("update.json"), &json!({"ok": true, "to": "1.2.0"})).unwrap();
        started(json!([row("1.2.0", &new), row("1.1.0", &mine)]));
        assert_eq!(moved_on(&d, &mine), Some(new.clone()), "画面から替えたあとの、いつもの場所の古い exe");
        started(json!([row("1.2.0", &new), row("1.3.0", &mine)]));
        assert_eq!(moved_on(&d, &mine), None, "前の版を上書きして戻した");
        started(json!([row("1.1.0", &mine), row("1.2.0", &new)]));
        assert_eq!(moved_on(&d, &mine), None, "戻したあとは、続けてそこから使う");

        let v = Versions::new(d.clone(), "1.1.0".into(), String::new(), mine.clone(), 1, vec![]);
        assert_eq!((v.offered(&new).as_deref(), v.offered(&mine), v.offered(Path::new("DataRelay"))), (Some("1.2.0"), None, None));
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn versions_are_ordered_as_numbers() {
        assert!(order("2.100.0") > order("2.99.1") && order("2.256.0") > order("2.255.9") && order("2.1.0") == order("2.1.0"));
    }

    #[test]
    fn only_a_server_pack_is_read_and_nothing_leaves_the_folder() {
        let d = dir("zip");
        let (exe, z) = (format!("{PREFIX}{EXE}"), d.join("a.zip"));
        let good = [(exe.as_str(), "x"), ("DataRelay/lib/navi_version.py", "APP_VERSION='9.9.9'; APP_VERSION_TITLE='題'")];
        zip(&z, &good);
        let p = read_pack(&z).unwrap();
        assert_eq!((p.version.as_str(), p.title.as_str()), ("9.9.9", "題"));
        unpack(&z, &d.join("to"), &p).unwrap();
        assert!(d.join("to").join(EXE).is_file() && d.join("to/lib/navi_version.py").is_file());

        zip(&z, &good[1..]);
        assert!(read_pack(&z).is_err(), "exe が無い");
        zip(&z, &[&good[..], &[(DESKTOP_ONLY, "x")]].concat());
        assert!(read_pack(&z).err().unwrap().contains("デスクトップ版"), "同じ名前の、デスクトップ版の ZIP");
        zip(&z, &[("DataRelay-9.9.9/desktop/Cargo.toml", "x")]);
        assert!(read_pack(&z).err().unwrap().contains("Source code"));
        let (old, lib) = (format!("{OLD_PREFIX}{OLD_EXE}"), format!("{OLD_PREFIX}lib/navi_version.py"));
        zip(&z, &[(&old, "x"), (&lib, "APP_VERSION='2.260.0'")]);
        let was = read_pack(&z).unwrap();
        unpack(&z, &d.join("old"), &was).unwrap();
        assert!(was.version == "2.260.0" && d.join("old").join(OLD_EXE).is_file(), "2.260.0 までの名前の ZIP も読める");
        for bad in ["DataRelay/../../evil", "evil"] {
            zip(&z, &[(bad, "x")]);
            assert!(unpack(&z, &d.join("in/to"), &p).is_err(), "{bad}");
        }
        assert!(!d.join("evil").exists() && !d.join("in").join("evil").exists());
        std::fs::write(&z, "zip ではない").unwrap();
        assert!(read_pack(&z).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn copies_and_unused_versions_do_not_pile_up() {
        let d = dir("keep");
        std::fs::create_dir_all(d.join("data/Config")).unwrap();
        std::fs::write(d.join("data/Config/a.db"), "設定").unwrap();
        std::fs::write(d.join("accounts.json"), "[]").unwrap();
        for i in 0..5 {
            back_up(&d, &format!("1.0.{i}")).unwrap();
        }
        let mut all: Vec<_> = std::fs::read_dir(d.join("backup")).unwrap().flatten().map(|e| e.path()).collect();
        all.sort();
        assert_eq!(all.len(), KEEP);
        assert_eq!(std::fs::read_to_string(all[KEEP - 1].join("Config/a.db")).unwrap(), "設定");
        assert!(all[0].join("accounts.json").is_file());

        let used: Vec<Value> =
            (0..5).map(|i| json!({"version": format!("1.0.{i}"), "exe": d.join(format!("app/1.0.{i}/{EXE}"))})).collect();
        (0..6).for_each(|i| std::fs::create_dir_all(d.join(format!("app/1.0.{i}"))).unwrap());
        write(&d.join("versions.json"), &json!(used)).unwrap();
        tidy(&d);
        let mut left: Vec<_> = std::fs::read_dir(d.join("app")).unwrap().flatten().map(|e| e.file_name()).collect();
        left.sort();
        assert_eq!(left, ["1.0.0", "1.0.1", "1.0.2"]);
        std::fs::write(d.join("versions.json"), "{").unwrap();
        tidy(&d);
        assert_eq!(std::fs::read_dir(d.join("app")).unwrap().count(), 3, "記録が読めなければ、消さない");
        let _ = std::fs::remove_dir_all(&d);
    }
}
