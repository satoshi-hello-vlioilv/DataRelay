//! DataRelay のサーバー版（docs/SERVER_PLAN.md）。
//!
//!   DataRelayServer [--port 5031] [--home <置き場>] [--program <アプリのフォルダー>]
//!
//! いまは段 2a: ログインと役割がある。通信の暗号化（段 2b）ができるまで、このサーバーの中からだけ開ける（127.0.0.1）。
//! 起動すると、サーバー本体で開くための URL（起動ごとの鍵つき）を画面に出す。この URL で開いた人は、ログインなしで管理できる
//! （最初の利用者を作る・忘れたパスワードを付け直す）。止めるときは Ctrl+C。
//!
//! 置き場（設定・実行の記録・ログ・作業用のファイル）は、デスクトップ版とは別（既定は %LOCALAPPDATA%\DataRelayServer）。
//! Navigator の接続情報も、別の名前で持つ。同じ PC でデスクトップ版と並べて動かしても、設定・自動実行・接続情報は混ざらない。

mod accounts;
mod audit;
mod files;
mod guard;
mod pages;
mod roles;
mod session;
mod site;
mod take;
mod words;

use datarelay_core::{paths, program, runner, secret, Core};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

const PORT: u16 = 5031;
/// 終わるとき、実行中の抽出の中断を待つ長さ（秒）
const CLEANUP_WAIT: f64 = 20.0;
const USAGE: &str = "使い方: DataRelayServer [--port 番号] [--home 置き場のフォルダー] [--program アプリのフォルダー]";

#[derive(Debug, PartialEq)]
struct Options {
    port: u16,
    home: Option<PathBuf>,
    program: Option<PathBuf>,
}

fn options(args: &[String]) -> Result<Options, String> {
    let mut o = Options { port: PORT, home: None, program: None };
    let mut it = args.iter();
    while let Some(name) = it.next() {
        let mut value = || it.next().filter(|v| !v.is_empty()).ok_or_else(|| format!("{name} の値がありません。\n{USAGE}"));
        match name.as_str() {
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
    std::env::set_var(secret::TARGET_ENV, "DataRelayServer/Navigator");
    Ok(home)
}

/// 同じ置き場のサーバーが 2 つ動かないようにする錠。返した物を持っている間だけ効く（プロセスが落ちても OS が外す）。
fn hold(home: &Path) -> Result<std::fs::File, String> {
    let file = home.join("server.lock");
    let f = std::fs::File::create(&file).map_err(|e| format!("錠を作れません（{}）: {e}", file.display()))?;
    f.try_lock().map_err(|_| format!("この置き場のサーバーは、すでに動いています: {}", home.display()))?;
    Ok(f)
}

/// 止める合図（Ctrl+C・サービスの停止・黒い画面を閉じた・Windows の終了）を待つ。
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

fn run(args: &[String]) -> Result<(), String> {
    let o = options(args)?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let program = program_dir(o.program, &exe)?;
    let home = settle_home(o.home)?;
    let _held = hold(&home)?;

    let vault = secret::Vault::named("DataRelayServer/Password", home.join("secrets").join("password.json"));
    let accounts = accounts::Accounts::open(&home, &vault)?;

    let io = tokio::runtime::Runtime::new().map_err(|e| format!("通信の係を起こせません: {e}"))?;
    // 実行役を起こす前に口を取る（取れなければ、何も始めずに終わる）
    let listener = io.block_on(tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, o.port))).map_err(|e| {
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
    let _ = run.spawn_background(core.clone());

    let site = Arc::new(site::Site {
        info: site::info(&version, &core.stamp(), &program, &exe),
        program,
        core: core.clone(),
        port: o.port,
        guard: guard::Guard::new(o.port),
        key: guard::secret(),
        accounts,
        sessions: session::Sessions::default(),
        audit: audit::Audit::new(&home),
    });
    println!("DataRelay サーバー版 {version}（試作。このサーバーの中からだけ開けます）");
    println!("置き場: {}", home.display());
    println!("使う人の URL: http://127.0.0.1:{}/ （登録済みの利用者 {} 人）", o.port, site.accounts.all().len());
    println!("サーバー本体で管理する URL（ログインなしで利用者を直せます。起動のたびに変わります。人に渡さないでください）:");
    println!("  {}", site.url());
    println!("止めるときは Ctrl+C を押してください。");
    core.log(&format!("SERVER_START port={} version={version}", o.port));

    let app = axum::Router::new().fallback(site::handle).with_state(site);
    let served = io.block_on(async { axum::serve(listener, app).with_graceful_shutdown(stop_signal()).await });
    println!("終わる準備をしています…");
    let still = core.cleanup("server-exit", CLEANUP_WAIT);
    core.log(&format!("SERVER_STOP still_running={still}"));
    served.map_err(|e| format!("通信が止まりました: {e}"))
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // Navigator の DLL を呼ぶ別プロセス（落ちてもサーバーを巻き込まない）。窓の exe と同じ約束
    if args.first().map(String::as_str) == Some("--navi-worker") {
        let payload = args.get(1).cloned().unwrap_or_default();
        return ExitCode::from(datarelay_core::inspectrun::worker_main(Path::new(&payload)) as u8);
    }
    match run(&args) {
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
        assert_eq!(read(&[]), Ok(Options { port: PORT, home: None, program: None }));
        let o = read(&["--port", "8080", "--home", "/srv/dr", "--program", "/app"]).unwrap();
        assert_eq!((o.port, o.home, o.program), (8080, Some("/srv/dr".into()), Some("/app".into())));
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
