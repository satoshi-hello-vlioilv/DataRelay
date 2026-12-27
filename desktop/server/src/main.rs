//! DataRelay のサーバー版（docs/SERVER_PLAN.md）。
//!
//!   DataRelay [--headless] [--tray] [--port 5031] [--home <置き場>] [--program <アプリのフォルダー>]
//!
//! ダブルクリックすると、窓が開く（window.rs）。サーバーは同じプロセスの中で動き、窓を閉じても通知領域に残って動き続ける。
//! `--tray` は、窓を出さず、通知領域だけで始める（サインインしたときの自動の起動。startup.rs）。
//! `--headless` は、窓も通知領域も出さずに動かす。サーバー本体で開くための URL（起動ごとの鍵つき）を標準出力に書く。試験と、窓を出せない所のため。
//! 窓の前の人と、鍵つきの URL で開いた人は、ログインなしで管理できる（最初の利用者を作る・忘れたパスワードを付け直す）。
//! ログインと役割がある。はじめは、このサーバーの中からだけ開ける（127.0.0.1）。サーバーの PC の画面で決めると、社内のほかの PC からも開ける
//! （network.rs）。通信の暗号化（段 2b）は、環境が整ってから。
//!
//! 置き場（設定・実行の記録・ログ・作業用のファイル）は、デスクトップ版とは別（既定は %LOCALAPPDATA%\DataRelayServer）。
//! Navigator の接続情報も、別の名前で持つ。同じ PC でデスクトップ版と並べて動かしても、設定・自動実行・接続情報は混ざらない。

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod accounts;
mod audit;
mod crash;
mod fetch;
mod files;
mod firewall;
mod guard;
mod network;
mod ntlm;
mod pages;
mod pcs;
mod places;
mod releases;
mod roles;
mod session;
mod shell;
mod site;
mod splash;
mod startup;
mod take;
mod update;
mod window;
mod words;

use datarelay_core::{edits, fence, paths, program, runner, secret, Core};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Notify;

const PORT: u16 = 5031;
/// 終わるとき、実行中の抽出の中断を待つ長さ（秒）
const CLEANUP_WAIT: f64 = 20.0;
/// 終わるとき、答えている途中の問い合わせを待つ長さ
const LINGER: Duration = Duration::from_secs(5);
const USAGE: &str = "使い方: DataRelay [--headless] [--tray] [--port 番号] [--home 置き場のフォルダー] [--program アプリのフォルダー]";

#[derive(Debug, PartialEq)]
struct Options {
    headless: bool,
    tray: bool,
    port: u16,
    home: Option<PathBuf>,
    program: Option<PathBuf>,
}

fn options(args: &[String]) -> Result<Options, String> {
    let mut o = Options { headless: false, tray: false, port: PORT, home: None, program: None };
    let mut it = args.iter();
    while let Some(name) = it.next() {
        let mut value = || it.next().filter(|v| !v.is_empty()).ok_or_else(|| format!("{name} の値がありません。\n{USAGE}"));
        match name.as_str() {
            "--headless" => o.headless = true,
            "--tray" => o.tray = true,
            "--port" => {
                let v = value()?;
                o.port = v.parse().ok().filter(|p| *p > 0).ok_or_else(|| format!("ポートの番号ではありません: {v}\n{USAGE}"))?;
            }
            "--home" => o.home = Some(value()?.into()),
            "--program" => o.program = Some(value()?.into()),
            _ => return Err(format!("分からない指定です: {name}\n{USAGE}")),
        }
    }
    Ok(o)
}

/// アプリのフォルダー（画面と版の記録がある所）。指定が無ければ、exe の場所から上へたどる。
fn program_dir(given: Option<PathBuf>, exe: &Path) -> Result<PathBuf, String> {
    match given {
        Some(p) if program::is_program(&p) => Ok(p),
        Some(p) => Err(format!("アプリのフォルダーではありません（{} がありません）: {}", program::PROGRAM_MARKERS_TEXT, p.display())),
        None => program::find_program_from(exe)
            .ok_or_else(|| format!("アプリのフォルダー（{} がある所）が見つかりません。", program::PROGRAM_MARKERS_TEXT)),
    }
}

/// 置き場を決めて、中身とワーカー（子プロセス）に伝える。糸を起こす前に呼ぶ（環境変数を書き換えるため）。
fn settle_home(given: Option<PathBuf>) -> Result<PathBuf, String> {
    let home = given.unwrap_or_else(|| {
        std::env::remove_var("NAVI_LOCAL_ROOT"); // デスクトップ版の置き場の指定は引き継がない
        paths::local_root().with_file_name("DataRelayServer")
    });
    let data = home.join("data");
    std::fs::create_dir_all(&data).map_err(|e| format!("置き場を作れません（{}）: {e}", data.display()))?;
    let home = std::path::absolute(&home).map_err(|e| format!("置き場の道が読めません（{}）: {e}", home.display()))?;
    std::env::set_var("NAVI_LOCAL_ROOT", &home);
    std::env::set_var("NAVI_DATA_ROOT", home.join("data"));
    std::env::set_var(fence::ENV, "1"); // 対象が読み書きできる場所を絞る（ワーカーにも伝わる）
    std::env::set_var(secret::TARGET_ENV, "DataRelayServer/Navigator");
    Ok(home)
}

/// 同じ置き場のサーバーが 2 つ動かないようにする錠。返した物を持っている間だけ効く（プロセスが落ちても OS が外す）。
fn hold(home: &Path) -> Result<std::fs::File, String> {
    let file = home.join("server.lock");
    let f = std::fs::File::create(&file).map_err(|e| format!("錠を作れません（{}）: {e}", file.display()))?;
    f.try_lock().map_err(|_| {
        format!("この置き場のサーバーは、すでに動いています: {}\n先に起こした方を使ってください（窓が見えないときは、通知領域のアイコンから開けます）。", home.display())
    })?;
    Ok(f)
}

/// 初めて使う置き場では、自動実行を止めた状態から始める。デスクトップ版の登録内容を取り込んだとき、同じ予定が両方で走らないように。
/// 画面の「再開」を押せば動く。止められなければ、二重に走るおそれがあるので、始めない。
fn start_paused(core: &Core) -> Result<(), String> {
    let stopped = edits::stop_schedules(core);
    stopped.then_some(()).ok_or_else(|| "自動実行を止めた状態にできませんでした。もう一度起動してください。".into())
}

/// 外から止める合図（Ctrl+C・停止の合図・Windows の終了）を待つ。窓を出さないときだけ使う。
async fn stop_signal() {
    #[cfg(windows)]
    {
        use tokio::signal::windows::{ctrl_break, ctrl_close, ctrl_shutdown};
        if let (Ok(mut brk), Ok(mut close), Ok(mut down)) = (ctrl_break(), ctrl_close(), ctrl_shutdown()) {
            tokio::select! { _ = tokio::signal::ctrl_c() => {}, _ = brk.recv() => {}, _ = close.recv() => {}, _ = down.recv() => {} }
            return;
        }
    }
    #[cfg(unix)]
    if let Ok(mut term) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
        tokio::select! { _ = tokio::signal::ctrl_c() => {}, _ = term.recv() => {} }
        return;
    }
    let _ = tokio::signal::ctrl_c().await;
}

/// 口を開けて、実行役を起こしたサーバー。`run` で答え始める。
struct Server {
    site: Arc<site::Site>,
    version: String,
    home: PathBuf,
    /// 初めて使う置き場か（自動実行を止めた状態で始めた）
    fresh: bool,
    io: tokio::runtime::Runtime,
    door: network::Door,
    _held: std::fs::File,
}

/// 窓（窓を出していないときは、サーバー）にしてほしいこと。
pub enum Wish {
    /// 窓を通知領域へ隠す
    Hide,
    /// 確かめてから、サーバーを終える
    Quit,
    /// 確かめずに終える（版を替えるとき）
    Leave,
    /// 利用の申し込みが届いたことを知らせる（だれから）
    Applied(String),
}
type Window = Box<dyn Fn(Wish) + Send + Sync>;

impl Server {
    /// home は settle_home で決めた置き場。ask は、サーバー本体で開いている人が、窓に頼むこと。
    fn start(o: &Options, home: PathBuf, ask: Window) -> Result<Server, String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let program = program_dir(o.program.clone(), &exe)?;
        let held = hold(&home)?;
        crash::watch(&home);
        let fresh = !home.join("data").join("Config").exists();

        let vault = secret::Vault::named("DataRelayServer/Password", home.join("secrets").join("password.json"));
        let accounts = accounts::Accounts::open(&home, &vault)?;

        let io = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .thread_name(crash::WEB)
            .build()
            .map_err(|e| format!("通信の係を起こせません: {e}"))?;
        // 実行役を起こす前に口を取る（取れなければ、何も始めずに終わる）
        let (network, door) = io.block_on(network::start(&home, o.port)).map_err(|e| {
            format!("ポート {} を開けません: {e}\nほかのプログラムが使っているなら、--port で別の番号を指定してください。", o.port)
        })?;

        let core = Arc::new(Core::with_program(&program));
        core.bind();
        let version = datarelay_core::version::running(&core);
        let work = runner::staging_folder().ok_or("作業用の一時フォルダーを作れません")?;
        datarelay_core::sweep::start(&work);
        let env = runner::Env { worker: exe.clone(), program_root: program.clone(), work, tick: Duration::from_millis(100) };
        let run = runner::Runner::new(&format!("{version}-server"), env);
        core.set_runner(run.clone());
        if fresh {
            start_paused(&core)?;
        }
        let _ = run.spawn_background(core.clone());

        // 自動で起動する登録が、前の版の exe を指していたら、この exe へ向け直す
        let startup = startup::Startup::new(exe.clone(), o.home.as_ref().map(|_| home.as_path()), (o.port != PORT).then_some(o.port));
        if let Some(old) = (!o.headless).then(|| startup.follow()).flatten() {
            core.log(&format!("SERVER_STARTUP_MOVED from={}", old.display()));
        }

        let mut args = vec!["--port".to_string(), o.port.to_string(), "--home".into(), home.to_string_lossy().into_owned()];
        args.extend(o.headless.then(|| "--headless".into()));
        let title = datarelay_core::version::changelog().first().and_then(|e| e["title"].as_str()).unwrap_or("").to_string();
        let versions = update::Versions::new(home.clone(), version.clone(), title, exe.clone(), o.port, args);
        versions.started();

        let site = Arc::new(site::Site {
            info: site::info(&version, &core.stamp(), &program, &exe),
            program,
            core,
            port: o.port,
            guard: guard::Guard::new(o.port, network::names()),
            network,
            startup,
            versions,
            releases: Default::default(),
            key: guard::secret(),
            accounts,
            owner: site::owner(),
            pcs: Default::default(),
            sessions: session::Sessions::default(),
            audit: audit::Audit::new(&home),
            window: !o.headless,
            ask,
            changing: Default::default(),
            opened: false.into(),
        });
        Ok(Server { site, version, home, fresh, io, door, _held: held })
    }

    /// stop が知らせるまで答え続け、後始末（実行中の中断・設定の書き出し）をして返る。
    fn run(self, stop: Arc<Notify>) -> Result<(), String> {
        let core = self.site.core.clone();
        let open = self.site.network.is_open();
        if let Some(why) = self.site.network.failed() {
            core.log(&format!("SERVER_OPEN_FAILED port={} {why}", self.site.port));
        }
        core.log(&format!("SERVER_START port={} version={} window={} open={open}", self.site.port, self.version, self.site.window));
        let app = axum::Router::new().fallback(site::handle).with_state(self.site).into_make_service_with_connect_info::<network::Peer>();
        let told = Arc::new(Notify::new());
        let served = self.io.block_on(async {
            let stopping = {
                let told = told.clone();
                async move {
                    stop.notified().await;
                    told.notify_one();
                }
            };
            let late = async {
                told.notified().await;
                tokio::time::sleep(LINGER).await;
            };
            tokio::select! {
                r = async { axum::serve(self.door, app).with_graceful_shutdown(stopping).await } => r,
                _ = late => Ok(()),
            }
        });
        let still = core.cleanup("server-exit", CLEANUP_WAIT);
        core.log(&format!("SERVER_STOP still_running={still}"));
        self.io.shutdown_background(); // 答えの途中の糸が残っていても、待たずに終わる
        served.map_err(|e| format!("通信が止まりました: {e}"))
    }
}

/// 窓を出さずに動かす。
fn headless(o: &Options) -> Result<(), String> {
    let home = settle_home(o.home.clone())?;
    let stop = Arc::new(Notify::new());
    let server = Server::start(o, home, {
        let stop = stop.clone();
        Box::new(move |wish| {
            if !matches!(wish, Wish::Applied(_)) {
                stop.notify_one();
            }
        })
    })?;
    println!("DataRelay サーバー版 {}", server.version);
    println!("置き場: {}", server.home.display());
    println!("使う人の URL: http://127.0.0.1:{}/ （登録済みの利用者 {} 人）", o.port, server.site.accounts.all().len());
    println!("サーバー本体で管理する URL（ログインなしで利用者を直せます。起動のたびに変わります。人に渡さないでください）:");
    println!("  {}", server.site.url());
    if server.fresh {
        println!("{FRESH}");
    }
    println!("止めるときは Ctrl+C を押してください。");
    server.io.spawn({
        let stop = stop.clone();
        async move {
            stop_signal().await;
            stop.notify_one();
        }
    });
    server.run(stop)
}

const FRESH: &str =
    "自動実行は、止めた状態で始めます（デスクトップ版と二重に走らないように）。動かすときは、画面の「再開」を押してください。";

/// 2.257.0 までのデスクトップ版の「配布と更新」で配られて、起こされたか。名前が同じなので、取り違えて置ける。
/// 各 PC で別々のサーバーが動き出さないよう、始めずに、戻し方を伝える（デスクトップ版が渡す指定・配る置き場の形で見分ける）。
fn sent_as_desktop(args: &[String]) -> bool {
    let given = args.iter().any(|a| a == "--install-from" || a == "--after-pid");
    let dir = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf));
    given || dir.is_some_and(|d| d.join("release.json").is_file() && d.join("versions").is_dir())
}
const SENT_AS_DESKTOP: &str = "この版は、1 台のサーバーの PC で動かし、ほかの PC はブラウザーで開いて使う形です。\nデスクトップ版の「配布と更新」では配れません。\n\nデスクトップ版の「配布と更新」で、配る版を 2.257.0 に戻してください。";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // Navigator の DLL を呼ぶ別プロセス（落ちてもサーバーを巻き込まない）。窓の exe と同じ約束
    if args.first().map(String::as_str) == Some("--navi-worker") {
        let payload = args.get(1).cloned().unwrap_or_default();
        return ExitCode::from(datarelay_core::inspectrun::worker_main(Path::new(&payload)) as u8);
    }
    // 版を替えるときの、つなぎ役（update.rs）
    if args.first().map(String::as_str) == Some("--switch") {
        let done = update::switch(Path::new(args.get(1).map_or("", String::as_str)));
        return if done.is_ok() { ExitCode::SUCCESS } else { ExitCode::FAILURE };
    }
    let o = if sent_as_desktop(&args) { Err(SENT_AS_DESKTOP.into()) } else { options(&args) };
    if !args.iter().any(|a| a == "--headless") {
        return window::run(o);
    }
    match o.and_then(|o| headless(&o)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(args: &[&str]) -> Result<Options, String> {
        options(&args.iter().map(|a| a.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn options_are_read_and_mistakes_are_named() {
        assert_eq!(read(&[]), Ok(Options { headless: false, tray: false, port: PORT, home: None, program: None }));
        let o = read(&["--headless", "--tray", "--port", "8080", "--home", "/srv/dr", "--program", "/app"]).unwrap();
        assert_eq!((o.headless, o.tray, o.port, o.home, o.program), (true, true, 8080, Some("/srv/dr".into()), Some("/app".into())));
        for (bad, word) in
            [(&["--port", "0"][..], "番号"), (&["--port", "x"], "番号"), (&["--port"], "値"), (&["--host", "0.0.0.0"], "分からない")]
        {
            assert!(read(bad).unwrap_err().contains(word), "{bad:?}");
        }
    }

    #[test]
    fn one_home_is_held_by_one_server() {
        let home = std::env::temp_dir().join(format!("dr-server-hold-{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        let first = hold(&home).unwrap();
        assert!(hold(&home).unwrap_err().contains("すでに動いています"));
        drop(first);
        assert!(hold(&home).is_ok(), "終われば、また起こせる");
        std::fs::remove_dir_all(&home).ok();
    }
}
