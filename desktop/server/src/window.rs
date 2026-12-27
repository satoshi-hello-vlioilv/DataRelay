//! サーバーの PC で開く窓と、通知領域のアイコン。
//!
//!   - 窓は、このプロセスの中で動くサーバーの画面を開くだけ。ほかの人がブラウザーで開くのと、同じ道・同じ画面を使う
//!   - 窓の前の人は、ログインなしで管理できる（起動ごとの鍵で開く。鍵は、画面にも記録にも出さない）
//!   - 窓を閉じても、サーバーは止めない（ほかの人が使っている・自動実行がある）。通知領域に残り、「サーバーを終える」で終わる
//!   - 2 つめを起こしたら、前の窓を出すだけ

use crate::update::{clean, moved_on};
use crate::{settle_home, splash, Options, Server, Wish, FRESH};
use datarelay_core::shell::{fresh_alerts, may_open_outside};
use datarelay_core::{jikki, Ask, Core};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, OnceLock};
use std::time::Duration;
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::webview::{NewWindowResponse, PageLoadEvent};
use tauri::{include_image, AppHandle, Manager, RunEvent, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
use tauri_plugin_notification::NotificationExt;
use tokio::sync::Notify;

const TITLE: &str = "DataRelay";
/// 自己診断（tests/test_server.py）の結果を書く場所。ダイアログと通知を出さずに、窓の開け閉めを確かめて終わる。
const SELFTEST: &str = "DATARELAY_SERVER_SELFTEST";
/// 自己診断のとき、窓の画面の中で流す台本（tests/window_check.js）。終わると、答えを window.dataRelayCheck に置く。
const SELFTEST_SCRIPT: &str = "DATARELAY_SERVER_SELFTEST_SCRIPT";

#[derive(Default)]
struct Shell {
    core: OnceLock<Arc<Core>>,
    site: OnceLock<Arc<crate::site::Site>>,
    tray: OnceLock<TrayIcon>,
    /// サーバーを終える合図
    stop: Arc<Notify>,
    /// 終わり始めた（もう、窓を閉じるのを止めない）
    quitting: AtomicBool,
    /// 終えてよいかを聞いている（二重に聞かない）
    asking: AtomicBool,
    /// 実機チェックを流している（二重に流さない）
    checking: AtomicBool,
    /// 「閉じても動いています」を、もう伝えた
    told: AtomicBool,
}

impl Shell {
    fn get(&self, path: &str) -> Value {
        let Some(core) = self.core.get() else { return Value::Null };
        let ask = Ask { method: "GET", path, query: "", headers: vec![], body: &[] };
        serde_json::from_slice(&core.answer(&ask).body).unwrap_or(Value::Null)
    }

    fn log(&self, line: &str) {
        if let Some(core) = self.core.get() {
            core.log(line);
        }
    }

    fn tooltip(&self, text: &str) {
        if let Some(t) = self.tray.get() {
            let _ = t.set_tooltip(Some(format!("{TITLE}（{text}）")));
        }
    }
}

fn selftest() -> Option<PathBuf> {
    std::env::var_os(SELFTEST).map(PathBuf::from)
}

fn notify(app: &AppHandle, title: &str, body: &str) {
    if selftest().is_none() {
        let _ = app.notification().builder().title(title).body(body).show();
    }
}

fn show(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// 窓を閉じた: 隠すだけで、サーバーは動き続ける。
fn hide(app: &AppHandle, shell: &Shell) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.hide();
    }
    if !shell.told.swap(true, Ordering::SeqCst) {
        notify(app, "DataRelay は動き続けています", "画面を開く・サーバーを終えるときは、通知領域のアイコンを使ってください。");
    }
}

/// サーバーを終える。ほかの人も使えなくなるので、起きることを書いて確かめる。窓の糸を止めないよう、別の糸で呼ぶ。
fn quit(app: &AppHandle, shell: &Shell) {
    if shell.asking.swap(true, Ordering::SeqCst) {
        return;
    }
    if selftest().is_none() {
        let now = shell.get("/api/residency");
        let busy = if now["running"] == true || now["queued"].as_u64().unwrap_or(0) > 0 {
            format!("いま {} です。途中の実行は中断します。\n", now["status_text"].as_str().unwrap_or("実行中"))
        } else {
            String::new()
        };
        let ask = app
            .dialog()
            .message(format!("{busy}終えているあいだは、だれも画面を開けず、自動実行も動きません。"))
            .title("DataRelay を終えますか？")
            .kind(MessageDialogKind::Warning)
            .buttons(MessageDialogButtons::OkCancelCustom("終える".into(), "続ける".into()));
        // 出ている窓があれば、その手前に出す（後ろに隠れると、押しても何も起きないように見える）
        let ask = match app.get_webview_window("main").filter(|w| w.is_visible().unwrap_or(false)) {
            Some(w) => ask.parent(&w),
            None => ask,
        };
        if !ask.blocking_show() {
            shell.asking.store(false, Ordering::SeqCst);
            return;
        }
    }
    leave(app, shell);
}

/// もう 1 つ起こされた exe（args の先頭）が新しい版なら、替えるかを聞く。そうでなければ、いまの窓を出す。
fn called_again(app: &AppHandle, shell: &Shell, args: &[String]) {
    let exe = PathBuf::from(args.first().map(String::as_str).unwrap_or(""));
    let new = shell.site.get().and_then(|s| s.versions.offered(&exe).map(|v| (s, v)));
    // 自動の起動が重なっただけなら、窓は出さない
    if args.iter().any(|a| a == "--tray") {
        return;
    }
    show(app);
    let Some((site, version)) = new.filter(|_| !shell.asking.swap(true, Ordering::SeqCst)) else { return };
    let ask = app
        .dialog()
        .message(format!(
            "いま動いているのは {} です。\n替えるあいだ（1 分ほど）は、ほかの PC からも使えません。設定はそのまま使えます。",
            site.versions.current()
        ))
        .title(format!("DataRelay {version} へ替えますか？"))
        .buttons(MessageDialogButtons::OkCancelCustom("替える".into(), "替えない".into()));
    let made = if selftest().is_some() || ask.blocking_show() { site.move_to_folder(&exe) } else { Ok(version) };
    shell.asking.store(false, Ordering::SeqCst);
    if let Err(e) = made {
        app.dialog().message(e).title("替えられませんでした").kind(MessageDialogKind::Error).blocking_show();
    }
}

/// 確かめずに終える（版を替えるとき。もう画面で確かめてある）。
fn leave(app: &AppHandle, shell: &Shell) {
    shell.quitting.store(true, Ordering::SeqCst);
    shell.tooltip("終えています…");
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.hide();
    }
    shell.stop.notify_one();
}

/// 同梱の確認用の対象と DLL の読み込みを、本物のワーカーで流し、合格か問題ありかを知らせる（結果の頁も開く）。サーバーは止めない。
fn check_up(app: &AppHandle, shell: &Shell, site: &crate::site::Site) {
    if shell.checking.swap(true, Ordering::SeqCst) {
        return;
    }
    notify(app, "実機チェックを始めました", "終わると、合格か問題ありかを知らせ、結果の頁が開きます。");
    let code = std::env::current_exe().map_or(2, |exe| jikki::main(&site.core, &site.program, &exe, &[], true));
    shell.log(&format!("JIKKI_CHECK_END code={code}"));
    let (title, body) = outcome(code);
    notify(app, title, body);
    shell.checking.store(false, Ordering::SeqCst);
}

/// 実機チェックの終わり方から、知らせの題と本文。流せなかったことを、合格と取り違えない文にする。
fn outcome(code: i32) -> (&'static str, &'static str) {
    match code {
        0 => ("実機チェック: 合格", "確認は全部通りました。結果の頁が開きます。"),
        1 => ("実機チェック: 問題あり", "通らなかった確認があります。結果の頁の「なぜ」と「次に」を読んでください。"),
        _ => ("実機チェック: 流せませんでした", "「ログ・診断」の内容を確かめてください。"),
    }
}

fn build_tray(app: &AppHandle, shell: &Arc<Shell>, site: Arc<crate::site::Site>) -> tauri::Result<TrayIcon> {
    let open = MenuItem::with_id(app, "open", "画面を開く", true, None::<&str>)?;
    let check = MenuItem::with_id(app, "check", "実機チェック（問題が無いか確かめる）", true, None::<&str>)?;
    let end = MenuItem::with_id(app, "quit", "サーバーを終える", true, None::<&str>)?;
    let shell = shell.clone();
    let scale = app.primary_monitor().ok().flatten().map_or(1.0, |m| m.scale_factor());
    TrayIconBuilder::with_id("main")
        .icon(icon(16.0 * scale))
        .tooltip(TITLE)
        .menu(&Menu::with_items(app, &[&open, &check, &end])?)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app, e| match e.id().as_ref() {
            "open" => show(app),
            "check" => {
                let (app, shell, site) = (app.clone(), shell.clone(), site.clone());
                std::thread::spawn(move || check_up(&app, &shell, &site));
            }
            "quit" => {
                let (app, shell) = (app.clone(), shell.clone());
                std::thread::spawn(move || quit(&app, &shell));
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, e| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                show(tray.app_handle());
            }
        })
        .build(app)
}

/// 画面の上で side 画素になるアイコン。原寸の絵を選ぶ（大きい絵を Windows に縮めさせると、線がにじむ）。
fn icon(side: f64) -> Image<'static> {
    let all = [
        include_image!("../icons/px/16.png"),
        include_image!("../icons/px/20.png"),
        include_image!("../icons/px/24.png"),
        include_image!("../icons/px/28.png"),
        include_image!("../icons/px/32.png"),
        include_image!("../icons/px/40.png"),
        include_image!("../icons/px/48.png"),
    ];
    let at = all.iter().position(|i| f64::from(i.width()) >= side.round()).unwrap_or(all.len() - 1);
    all[at].clone()
}

/// この窓の中で開いてよい所（起動画面・このサーバーの画面・その場で作った中身）。
fn is_inside(u: &Url, port: u16) -> bool {
    matches!(u.scheme(), "about" | "blob" | "data")
        || splash::is_here(u)
        || (u.scheme(), u.host_str(), u.port_or_known_default()) == ("http", Some("127.0.0.1"), Some(port))
}

/// 窓を、起動画面で開く。サーバーの準備は、この裏で進む。
fn open_window(app: &AppHandle, shell: &Arc<Shell>, port: u16, data: PathBuf, visible: bool) -> tauri::Result<WebviewWindow> {
    splash::begin();
    let shell = shell.clone();
    let (nav, pop) = (app.clone(), app.clone());
    let outside = |app: &AppHandle, u: &Url| {
        if may_open_outside(u.scheme()) {
            use tauri_plugin_opener::OpenerExt;
            let _ = app.opener().open_url(u.as_str(), None::<&str>);
        }
    };
    WebviewWindowBuilder::new(app, "main", WebviewUrl::CustomProtocol(splash::url()))
        .title(TITLE)
        .inner_size(1600.0, 1000.0)
        .min_inner_size(1100.0, 700.0)
        .maximized(true)
        .visible(visible)
        .background_color(tauri::window::Color(0xfb, 0xfb, 0xfa, 0xff))
        .data_directory(data)
        // 題名の帯（16pt）とタスクバー（24pt）の両方に使われる。どちらへも縮めるだけで済む大きさ
        .icon(icon(32.0))?
        // Tauri がドラッグ＆ドロップを横取りすると、画面の中の並べ替えやファイル落としが効かなくなる
        .disable_drag_drop_handler()
        .on_navigation(move |u| {
            let inside = is_inside(u, port);
            if !inside {
                outside(&nav, u);
            }
            inside
        })
        .on_new_window(move |u, _| {
            if !is_inside(&u, port) {
                outside(&pop, &u);
            }
            NewWindowResponse::Deny
        })
        .on_page_load(move |w, p| {
            // ログインの頁に戻ってしまったら（印が切れた）、鍵で開き直す。この窓は、いつもサーバー本体として開く
            if let (PageLoadEvent::Finished, "/", Some(site)) = (p.event(), p.url().path(), shell.site.get()) {
                let _ = w.eval(format!("if(document.querySelector('[data-login]'))location.replace({})", json!(site.url())));
            }
        })
        .build()
}

/// 5 秒ごとに、新しい知らせ（抽出の失敗など）を通知へ出し、通知領域の文を、いまの様子にする。
fn watch(app: AppHandle, shell: Arc<Shell>) {
    let mut seen = std::collections::HashSet::new();
    while !shell.quitting.load(Ordering::SeqCst) {
        for (title, detail) in fresh_alerts(&mut seen, &shell.get("/api/alerts")) {
            notify(&app, &title, &detail);
        }
        shell.tooltip(shell.get("/api/residency")["status_text"].as_str().filter(|t| !t.is_empty()).unwrap_or("動いています"));
        std::thread::sleep(Duration::from_secs(5));
    }
}

/// サーバーを起こして窓を開き、終わるまで答え続ける（裏の糸で）。
fn serve(app: &AppHandle, shell: &Arc<Shell>, o: Options, home: PathBuf) -> Result<(), String> {
    let asked = {
        let (app, shell) = (app.clone(), shell.clone());
        Box::new(move |wish: Wish| {
            let (app, shell) = (app.clone(), shell.clone());
            std::thread::spawn(move || match wish {
                Wish::Hide => hide(&app, &shell),
                Wish::Quit => quit(&app, &shell),
                Wish::Leave => leave(&app, &shell),
                Wish::Applied(who) => {
                    notify(&app, "利用の申し込みが届きました", &format!("{who}。「共通設定」の「利用者」で許可できます。"));
                }
            });
        })
    };
    let window = open_window(app, shell, o.port, home.join("webview"), !o.tray).map_err(|e| format!("窓を開けません: {e}"))?;
    let server = Server::start(&o, home, asked)?;
    let _ = shell.core.set(server.site.core.clone());
    let _ = shell.site.set(server.site.clone());
    let start = Url::parse(&server.site.url()).map_err(|e| e.to_string())?;
    window.navigate(start).map_err(|e| format!("画面を開けません: {e}"))?;
    match build_tray(app, shell, server.site.clone()) {
        Ok(t) => {
            let _ = shell.tray.set(t);
        }
        Err(e) => shell.log(&format!("TRAY_UNAVAILABLE error={e}")),
    }
    if server.fresh {
        notify(app, "自動実行は止めてあります", FRESH);
    }
    std::thread::spawn({
        let (app, shell) = (app.clone(), shell.clone());
        move || watch(app, shell)
    });
    if let Some(to) = selftest() {
        let (app, site) = (app.clone(), server.site.clone());
        std::thread::spawn(move || check(&app, &site, to, !o.tray));
    }
    server.run(shell.stop.clone())
}

/// 台本を窓の画面の中で流し、答え（JSON）を待つ。
fn play(w: &WebviewWindow, script: &str) -> Value {
    _ = w.eval(script);
    for _ in 0..600 {
        let (tell, hear) = mpsc::channel();
        _ = w.eval_with_callback("JSON.stringify(window.dataRelayCheck||null)", move |r| _ = tell.send(r));
        // 答えは、JSON の字を、もう一度 JSON の字にした物で届く
        let said = hear.recv_timeout(Duration::from_secs(5)).ok().and_then(|r| serde_json::from_str::<String>(&r).ok());
        match said.and_then(|t| serde_json::from_str(&t).ok()) {
            Some(Value::Null) | None => std::thread::sleep(Duration::from_millis(200)),
            Some(v) => return v,
        }
    }
    Value::Null
}

/// 自己診断: 画面がサーバー本体として開く・台本があれば画面の中で流す・閉じても隠れるだけ・また出せる・「タスクトレイへ」でも隠れる・画面からの「終了」で終わる。
fn check(app: &AppHandle, site: &crate::site::Site, to: PathBuf, visible: bool) {
    let until = |what: &dyn Fn() -> bool| (0..300).any(|_| what() || (std::thread::sleep(Duration::from_millis(200)), false).1);
    let shown = |on: bool| app.get_webview_window("main").is_some_and(|w| w.is_visible().is_ok_and(|v| v == on));
    let opened = until(&|| site.opened.load(Ordering::SeqCst));
    let first = until(&|| shown(visible));
    let w = app.get_webview_window("main");
    let script = std::env::var_os(SELFTEST_SCRIPT).and_then(|f| std::fs::read_to_string(f).ok());
    let screen = w.as_ref().zip(script).map(|(w, s)| play(w, &s));
    w.iter().for_each(|w| _ = w.close());
    let hidden = until(&|| shown(false));
    show(app);
    let back = until(&|| shown(true));
    // ボタンは、画面が起動したあとで描かれる
    let press = || w.iter().for_each(|w| _ = w.eval("document.querySelector('.sv-exit>button')?.click()"));
    let tray = until(&|| shown(false) || (press(), false).1);
    show(app);
    let told = json!({"opened": opened, "first": first, "hidden": hidden, "back": back, "tray": tray, "screen": screen});
    let _ = std::fs::write(to, told.to_string());
    w.iter().for_each(|w| _ = w.eval("fetch('/api/shutdown-app',{method:'POST'})"));
}

pub fn run(o: Result<Options, String>) -> ExitCode {
    // 置き場は、糸を起こす前に決める（環境変数を書き換えるため）
    let ready = o.and_then(|o| settle_home(o.home.clone()).map(|home| (o, home)));
    if let Some(exe) =
        ready.as_ref().ok().filter(|(o, _)| o.program.is_none()).and_then(|(_, home)| moved_on(home, &std::env::current_exe().ok()?))
    {
        if clean(&exe).args(std::env::args().skip(1)).spawn().is_ok() {
            return ExitCode::SUCCESS;
        }
    }
    let shell: Arc<Shell> = Arc::default();
    let failed = Arc::new(AtomicBool::new(false));
    let closing = shell.clone();
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init({
            let shell = shell.clone();
            move |app, args, _| {
                let (app, shell) = (app.clone(), shell.clone());
                std::thread::spawn(move || called_again(&app, &shell, &args));
            }
        }))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .register_uri_scheme_protocol(splash::SCHEME, |_, _| splash::page())
        .on_window_event(move |w, e| {
            if let (WindowEvent::CloseRequested { api, .. }, false) = (e, closing.quitting.load(Ordering::SeqCst)) {
                api.prevent_close();
                hide(w.app_handle(), &closing);
            }
        })
        .setup({
            let (shell, failed) = (shell.clone(), failed.clone());
            move |app| {
                let app = app.handle().clone();
                std::thread::spawn(move || {
                    if let Err(e) = ready.and_then(|(o, home)| serve(&app, &shell, o, home)) {
                        failed.store(true, Ordering::SeqCst);
                        match selftest() {
                            Some(to) => _ = std::fs::write(to, json!({"error": e}).to_string()),
                            None => {
                                _ = app
                                    .dialog()
                                    .message(e)
                                    .title("DataRelay を始められません")
                                    .kind(MessageDialogKind::Error)
                                    .blocking_show()
                            }
                        }
                    }
                    shell.quitting.store(true, Ordering::SeqCst);
                    app.exit(0);
                });
                Ok(())
            }
        })
        .build(tauri::generate_context!())
        .expect("窓の部品を起こせません");
    app.run_return(|_, e| {
        // 窓が無くなっても、サーバーは終えない（終えるのは app.exit だけ）
        if let RunEvent::ExitRequested { code: None, api, .. } = e {
            api.prevent_exit();
        }
    });
    if failed.load(Ordering::SeqCst) {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

#[cfg(test)]
mod tests {
    use super::{is_inside, outcome};
    use tauri::Url;

    #[test]
    fn only_a_clean_check_is_called_a_pass() {
        let titles = [0, 1, 2, -1].map(|c| outcome(c).0);
        assert_eq!(titles.iter().filter(|t| t.contains("合格")).count(), 1);
        assert!(titles[0].ends_with("合格") && titles[1].contains("問題") && titles[2] == titles[3]);
    }

    #[test]
    fn only_this_server_is_shown_in_the_window() {
        let at = |s: &str| is_inside(&Url::parse(s).unwrap(), 5031);
        for ok in [
            "splash://localhost/",
            "http://127.0.0.1:5031/",
            "http://127.0.0.1:5031/server/ui.js",
            "about:blank",
            "blob:http://127.0.0.1:5031/x",
        ] {
            assert!(at(ok), "{ok}");
        }
        for ng in ["http://127.0.0.1:80/", "http://127.0.0.1.evil.example:5031/", "https://example.com/", "file:///C:/x.html"] {
            assert!(!at(ng), "{ng}");
        }
    }
}
