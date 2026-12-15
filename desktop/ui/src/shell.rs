//! 窓の外枠（`Shell`）。画面が出した「押された」知らせ（`LogsEvent`・`LoginEvent`・`GroupEvent`・`CalendarEvent` …）を受けて、
//! 中身（`Backend`）を呼び、小窓（事前診断結果・接続情報・グループ）を出し入れする。画面どうしは知り合わず、つなぐのはここだけ。
//!
//! 決まり
//! - 小窓は同時に 1 つ（Web の `<dialog>` の `showModal` と同じ）。出ているあいだは後ろの画面を押せない
//! - 中身を呼ぶのは裏の糸。画面の糸を止めない。答えが返るまでの二重押しは受け付けない
//! - 言葉は Web（static/app.js の `loginAfterSave`・`#login-decline` など）と同じ
//! - 外の窓（Tauri／GPUI の窓）が持つ物は、`ShellEvent` で外へ知らせる（対象の編集の窓は、まだ GPUI に無い）

use crate::backend::Backend;
use crate::parts::{self, Closed};
use crate::scene::Scene;
use crate::screens::calendar::{CalendarEvent, CalendarView};
use crate::screens::diagnostic::{self, DiagnosticEvent, DiagnosticView};
use crate::screens::group::{self, GroupEvent, GroupView};
use crate::screens::login::{self, LoginEvent, LoginView};
use crate::screens::logs::{self, LogsEvent, LogsView};
use gpui::{div, prelude::*, AnyView, App, Context, Entity, IntoElement, Render, Window};
use serde_json::{json, Value};
use std::sync::Arc;

/// いま出ている小窓。
pub enum Overlay {
    Diagnostic(Entity<DiagnosticView>),
    Login(Entity<LoginView>),
    Group(Entity<GroupView>),
}

impl Overlay {
    fn view(&self) -> AnyView {
        match self {
            Overlay::Diagnostic(v) => v.clone().into(),
            Overlay::Login(v) => v.clone().into(),
            Overlay::Group(v) => v.clone().into(),
        }
    }
}

/// 外の窓へ知らせる物。
#[derive(Clone, Debug, PartialEq)]
pub enum ShellEvent {
    /// 予定表の「編集」。対象（job の id）の編集の窓を開いてほしい（編集の窓は、まだ GPUI に無い）
    OpenJobEditor(String),
    /// 接続情報の保存・取り込み・「使わない」が済んだ。答え（`/api/login` と同じ形）で状態の表示を替えてほしい
    LoginChanged(Value),
}

impl gpui::EventEmitter<ShellEvent> for Shell {}

/// グループの名前が決まったときの動き（Web の `askGroup` の `onOk`）。
pub type GroupDone = Box<dyn FnOnce(&mut Shell, String, &mut Context<Shell>)>;

pub struct Shell {
    backend: Arc<Backend>,
    base: AnyView,
    overlay: Option<Overlay>,
    notice: Option<String>,
    /// 接続情報を中身へ渡している最中（二重に押させない）
    saving: bool,
    group_done: Option<GroupDone>,
}

// --- 中身の答えの読み方（GPUI なしで試験する） ---

/// POST /api/login の本文（Web の `#login-form` の送り方）。確かめは中身がする。
pub fn login_body(server: &str, user: &str, password: &str) -> Value {
    json!({"server": server, "user": user, "password": password})
}

/// 保存・取り込みの結果。
#[derive(Clone, Debug, PartialEq)]
pub enum LoginResult {
    /// 済んだ。答え（`/api/login` の状態）を持つ
    Saved(Value),
    /// 済まなかった。窓の赤い字にも知らせにも出す文
    Failed(String),
}

/// 保存・取り込みの答え → 結果（Web の `loginAfterSave`）。`ok` でなければ、答えの `error`（無ければ「保存できませんでした」）。
pub fn login_result(answer: Result<Value, String>) -> LoginResult {
    const FAILED: &str = "保存できませんでした";
    match answer {
        Ok(d) if d["ok"].as_bool() == Some(true) => LoginResult::Saved(d),
        Ok(d) => LoginResult::Failed(d["error"].as_str().filter(|e| !e.is_empty()).unwrap_or(FAILED).to_string()),
        Err(e) => LoginResult::Failed(if e.is_empty() { FAILED.to_string() } else { e }),
    }
}

pub const SAVED_WORD: &str = "接続情報をこのPCに保存しました";
pub const IMPORTED_WORD: &str = "symnavim.conf の内容をこのPCに取り込みました";
pub const DECLINED_WORD: &str = "このPCでは聞かないようにしました。使うときは 共通設定 →「接続」から登録できます";
const LOGIN_UNREADABLE: &str = "接続情報の状態を読めませんでした";

impl Shell {
    pub fn new(backend: Arc<Backend>, base: AnyView) -> Self {
        Shell { backend, base, overlay: None, notice: None, saving: false, group_done: None }
    }

    pub fn overlay(&self) -> Option<&Overlay> {
        self.overlay.as_ref()
    }

    pub fn notice(&self) -> Option<&str> {
        self.notice.as_deref()
    }

    /// 実行の記録の面の知らせを受ける（診断が終わったら、結果の窓を開く）。
    pub fn watch_logs(&mut self, logs: &Entity<LogsView>, window: &mut Window, cx: &mut Context<Self>) {
        cx.subscribe_in(logs, window, |this, logs, ev: &LogsEvent, window, cx| {
            if matches!(ev, LogsEvent::Diagnosed) {
                if let Some(answer) = logs.read(cx).last_diagnostic().cloned() {
                    this.open_diagnostic(&answer, window, cx);
                }
            }
        })
        .detach();
    }

    /// 予定表の知らせを受ける（「編集」は、外の窓へ知らせる）。
    pub fn watch_calendar(&mut self, cal: &Entity<CalendarView>, window: &mut Window, cx: &mut Context<Self>) {
        cx.subscribe_in(cal, window, |_, _, ev: &CalendarEvent, _, cx| {
            if let CalendarEvent::EditJob(id) = ev {
                cx.emit(ShellEvent::OpenJobEditor(id.clone()));
            }
        })
        .detach();
    }

    /// 事前診断結果の窓を開く（`/api/validate` の答えから。Web の `renderDiagnostics` のあとの `showModal`）。
    pub fn open_diagnostic(&mut self, answer: &Value, window: &mut Window, cx: &mut Context<Self>) {
        let view = cx.new(|_| DiagnosticView::new(diagnostic::parse(answer)));
        cx.subscribe_in(&view, window, |this, _, _: &Closed, _, cx| this.close_overlay(cx)).detach();
        // Web の `.login-go`: 診断の窓を閉じて、接続情報の窓を開く
        cx.subscribe_in(&view, window, |this, _, ev: &DiagnosticEvent, window, cx| {
            if matches!(ev, DiagnosticEvent::OpenLogin) {
                this.close_overlay(cx);
                this.open_login(false, window, cx);
            }
        })
        .detach();
        self.set_overlay(Overlay::Diagnostic(view), cx);
    }

    /// 接続情報の窓を開く（Web の `openLoginDialog`）。保存の有無・共有の symnavim.conf は中身（`GET /api/login`）から読む。
    pub fn open_login(&mut self, first: bool, window: &mut Window, cx: &mut Context<Self>) {
        let backend = self.backend.clone();
        let task = cx.background_spawn(async move { backend.get("/api/login") });
        cx.spawn_in(window, async move |this, cx| {
            let answer = task.await;
            this.update_in(cx, |this, window, cx| match answer {
                Ok(v) => this.show_login(&v, first, window, cx),
                Err(_) => this.say(LOGIN_UNREADABLE, cx),
            })
            .ok();
        })
        .detach();
    }

    /// 読んだ状態から接続情報の窓を出す。
    pub fn show_login(&mut self, state: &Value, first: bool, window: &mut Window, cx: &mut Context<Self>) {
        let view = cx.new(|cx| LoginView::new(login::parse(state, first), window, cx));
        cx.subscribe_in(&view, window, |this, _, _: &Closed, _, cx| this.close_overlay(cx)).detach();
        cx.subscribe_in(&view, window, |this, view, ev: &LoginEvent, _, cx| this.on_login(view, ev, cx)).detach();
        view.update(cx, |v, cx| v.focus_first(window, cx));
        self.set_overlay(Overlay::Login(view), cx);
    }

    /// 接続情報の窓で押された物（保存・取り込み・あとで・使わない）。
    fn on_login(&mut self, view: &Entity<LoginView>, ev: &LoginEvent, cx: &mut Context<Self>) {
        match ev {
            LoginEvent::Save { server, user, password } => {
                self.send_login(view, "/api/login", login_body(server, user, password), SAVED_WORD, cx)
            }
            LoginEvent::Import => self.send_login(view, "/api/login/import", json!({"path": ""}), IMPORTED_WORD, cx),
            LoginEvent::Later => self.close_overlay(cx),
            LoginEvent::Skip => self.decline_login(cx),
        }
    }

    /// 保存・取り込みを中身へ渡す。済めば窓を閉じて知らせ、済まなければ窓の赤い字と知らせに出して窓は開けたまま（打ち直せる）。
    fn send_login(&mut self, view: &Entity<LoginView>, path: &'static str, body: Value, word: &'static str, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        self.saving = true;
        let backend = self.backend.clone();
        let task = cx.background_spawn(async move { backend.post(path, &body) });
        let view = view.clone();
        cx.spawn(async move |this, cx| {
            let result = login_result(task.await);
            this.update(cx, |this, cx| {
                this.saving = false;
                match result {
                    LoginResult::Saved(state) => {
                        this.close_overlay(cx);
                        this.say(word, cx);
                        cx.emit(ShellEvent::LoginChanged(state));
                    }
                    LoginResult::Failed(msg) => {
                        view.update(cx, |v, cx| v.show_error(&msg, cx));
                        this.say(&msg, cx);
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// 「Navigator は使わない」（Web の `#login-decline`）。答えが読めなくても窓は閉じる。
    fn decline_login(&mut self, cx: &mut Context<Self>) {
        let backend = self.backend.clone();
        let task = cx.background_spawn(async move { backend.post("/api/login/decline", &json!({"yes": true})) });
        cx.spawn(async move |this, cx| {
            let answer = task.await;
            this.update(cx, |this, cx| {
                this.close_overlay(cx);
                this.say(DECLINED_WORD, cx);
                if let Ok(state) = answer {
                    cx.emit(ShellEvent::LoginChanged(state));
                }
            })
            .ok();
        })
        .detach();
    }

    /// グループの名前を聞く窓を開く（Web の `askGroup`）。名前が決まったら `on_done` を呼ぶ。キャンセル・閉じるでは呼ばない。
    pub fn ask_group(&mut self, model: group::Model, on_done: GroupDone, window: &mut Window, cx: &mut Context<Self>) {
        let view = cx.new(|cx| GroupView::new(model, window, cx));
        cx.subscribe_in(&view, window, |this, _, _: &Closed, _, cx| this.close_overlay(cx)).detach();
        cx.subscribe_in(&view, window, |this, _, ev: &GroupEvent, _, cx| {
            let GroupEvent::Done(name) = ev;
            let done = this.group_done.take();
            this.close_overlay(cx);
            if let Some(done) = done {
                done(this, name.clone(), cx);
            }
        })
        .detach();
        self.group_done = Some(on_done);
        self.set_overlay(Overlay::Group(view), cx);
    }

    /// 小窓を出す（出ていた物があれば、置き換える。同時に 1 つ）。
    fn set_overlay(&mut self, overlay: Overlay, cx: &mut Context<Self>) {
        if !matches!(overlay, Overlay::Group(_)) {
            self.group_done = None;
        }
        self.overlay = Some(overlay);
        cx.notify();
    }

    pub fn close_overlay(&mut self, cx: &mut Context<Self>) {
        self.overlay = None;
        self.group_done = None;
        cx.notify();
    }

    /// 知らせ（Web の toast）を出す。
    pub fn say(&mut self, text: &str, cx: &mut Context<Self>) {
        self.notice = Some(text.to_string());
        cx.notify();
    }
}

impl Render for Shell {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let overlay = self.overlay.as_ref().map(|o| {
            // 小窓が出ているあいだは、後ろの画面を押せない（背面ごと受け止める）
            gpui::deferred(div().absolute().top_0().left_0().size_full().occlude().child(o.view())).with_priority(2)
        });
        // 小窓が出ているあいだは上の中央（下は小窓のボタンと重なる。Web の `dialog #toast`）
        let place = if self.overlay.is_some() { parts::toast_layer_top } else { parts::toast_layer };
        let toast = self.notice.clone().map(|text| {
            place(
                &text,
                Box::new(cx.listener(|this, _, _, cx| {
                    this.notice = None;
                    cx.notify();
                })),
            )
        });
        div().relative().size_full().child(self.base.clone()).children(overlay).children(toast)
    }
}

// --- 撮影の場面 ---

/// 実行の記録の面を土台にした外枠と、その中の面（知らせを受ける）。中身は、空のアプリのフォルダーを持つ物（接続情報の問い合わせが答えられる）。
fn build_shell(window: &mut Window, cx: &mut App) -> (Entity<Shell>, Entity<LogsView>) {
    let (logs, base) = logs::sample_framed(window, cx);
    let program = std::env::temp_dir().join("datarelay-ui-scene");
    let shell = cx.new(|cx| {
        let mut s = Shell::new(Arc::new(Backend::with_program(&program)), base);
        s.watch_logs(&logs, window, cx);
        s
    });
    (shell, logs)
}

/// 診断が終わった姿。面が「診断が終わった」を出し、外枠が受けて結果の窓を開く（本物の道筋を通る）。
fn build_diagnostic(window: &mut Window, cx: &mut App) -> AnyView {
    let (shell, logs) = build_shell(window, cx);
    logs.update(cx, |l, cx| l.finish_diagnostic(Ok(diagnostic::sample(false)), cx));
    shell.into()
}

/// 保存を断られた姿（窓の赤い字と知らせに、同じ文が出る）。文は中身（`POST /api/login`）が返す物。
/// 撮影は本物の保存先を触らないよう、中身を呼ばず、断られたあとの姿を直に作る（断られる道筋そのものは下の試験が、空の置き場で通す）。
fn build_login_error(window: &mut Window, cx: &mut App) -> AnyView {
    let (shell, _) = build_shell(window, cx);
    let state = json!({"saved": false, "where": "このPCの資格情報マネージャー", "conf": {"ok": true, "path": r"\\fileserver\share\navigator\symnavim.conf", "server": "navi-srv01", "user": "report_user"}});
    shell.update(cx, |s, cx| s.show_login(&state, true, window, cx));
    const REFUSED: &str = "サーバー、利用者ID、パスワードを入れてください";
    if let Some(Overlay::Login(v)) = shell.read(cx).overlay() {
        v.clone().update(cx, |v, cx| v.show_error(REFUSED, cx));
    }
    shell.update(cx, |s, cx| s.say(REFUSED, cx));
    shell.into()
}

/// グループの名前を聞く窓。
fn build_group(window: &mut Window, cx: &mut App) -> AnyView {
    let (shell, _) = build_shell(window, cx);
    shell.update(cx, |s, cx| s.ask_group(group::sample_model(), Box::new(|_, _, _| {}), window, cx));
    shell.into()
}

pub fn scenes() -> Vec<Scene> {
    vec![
        Scene { name: "shell-diagnostic", build: build_diagnostic },
        Scene { name: "shell-login-error", build: build_login_error },
        Scene { name: "shell-group", build: build_group },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screens::calendar::Month;
    use gpui::{px, size, HeadlessAppContext, WindowHandle};
    use gpui_component::Root;
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::sync::Mutex;

    /// 環境変数（このPCの置き場・保存先）を差し替える試験は、同時に走らせない。
    static ENV: Mutex<()> = Mutex::new(());

    /// 外枠と、その中の面（窓を開いたとき一緒に作る）。
    type Parts = (Entity<Shell>, Entity<LogsView>, Entity<CalendarView>);

    /// 試験の外枠（窓つき）。置き場は試験専用の空のフォルダー（本物の接続情報に触れない）。
    struct Rig {
        cx: HeadlessAppContext,
        window: WindowHandle<Root>,
        shell: Entity<Shell>,
        logs: Entity<LogsView>,
        cal: Entity<CalendarView>,
        events: Rc<RefCell<Vec<ShellEvent>>>,
        dir: std::path::PathBuf,
        _guard: std::sync::MutexGuard<'static, ()>,
    }

    impl Rig {
        fn new(name: &str) -> Rig {
            let guard = ENV.lock().unwrap_or_else(|e| e.into_inner());
            let dir = std::env::temp_dir().join(format!("datarelay-ui-shell-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            std::env::set_var("NAVI_LOCAL_ROOT", &dir);
            std::env::set_var("NAVI_SECRET_FILE", dir.join("secret.json"));
            let text = Arc::new(gpui_wgpu::CosmicTextSystem::new(&crate::theme::font_family()));
            let mut cx =
                HeadlessAppContext::with_platform(text, Arc::new(gpui_kit_assets::Assets), gpui_platform::current_headless_renderer);
            cx.update(gpui_component::init);
            let made: Rc<RefCell<Option<Parts>>> = Rc::default();
            let stash = made.clone();
            let program = dir.clone();
            let window = cx
                .open_window(size(px(1536.0), px(864.0)), move |win, app| {
                    let (logs, base) = logs::sample_framed(win, app);
                    let cal = app.new(|_| CalendarView::new(Month::parse(&json!({"year": 2026, "month": 12, "today": "2026-12-13"}))));
                    let shell = app.new(|cx| {
                        let mut s = Shell::new(Arc::new(Backend::with_program(&program)), base);
                        s.watch_logs(&logs, win, cx);
                        s.watch_calendar(&cal, win, cx);
                        s
                    });
                    *stash.borrow_mut() = Some((shell.clone(), logs, cal));
                    app.new(|cx| Root::new(shell, win, cx))
                })
                .expect("窓を開けません");
            let (shell, logs, cal) = made.borrow_mut().take().unwrap();
            let events: Rc<RefCell<Vec<ShellEvent>>> = Rc::default();
            let sink = events.clone();
            cx.update(|app| app.subscribe(&shell, move |_, ev: &ShellEvent, _| sink.borrow_mut().push(ev.clone())).detach());
            let mut rig = Rig { cx, window, shell, logs, cal, events, dir, _guard: guard };
            rig.settle();
            rig
        }

        /// 裏の糸の答えまで進める。
        fn settle(&mut self) {
            self.cx.run_until_parked();
            self.cx.run_until_parked();
        }

        /// 外枠を、窓のあるところで動かす。
        fn with_shell<R>(&mut self, f: impl FnOnce(&mut Shell, &mut Window, &mut Context<Shell>) -> R) -> R {
            let shell = self.shell.clone();
            let r = self.window.update(&mut self.cx, |_, window, app| shell.update(app, |s, cx| f(s, window, cx))).unwrap();
            self.settle();
            r
        }

        fn kind(&mut self) -> &'static str {
            let shell = self.shell.clone();
            self.cx.update(|app| match shell.read(app).overlay() {
                None => "none",
                Some(Overlay::Diagnostic(_)) => "diagnostic",
                Some(Overlay::Login(_)) => "login",
                Some(Overlay::Group(_)) => "group",
            })
        }

        fn notice(&mut self) -> Option<String> {
            let shell = self.shell.clone();
            self.cx.update(|app| shell.read(app).notice().map(str::to_string))
        }

        fn login_view(&mut self) -> Entity<LoginView> {
            let shell = self.shell.clone();
            self.cx.update(|app| match shell.read(app).overlay() {
                Some(Overlay::Login(v)) => v.clone(),
                _ => panic!("接続情報の窓が出ていません"),
            })
        }

        /// 出ている小窓の画面が、押された物（知らせ）を出したことにする。
        fn emit_login(&mut self, ev: LoginEvent) {
            let v = self.login_view();
            self.cx.update(|app| v.update(app, |_, cx| cx.emit(ev)));
            self.settle();
        }

        fn log_sample(&mut self) -> Value {
            diagnostic::sample(false)
        }
    }

    impl Drop for Rig {
        fn drop(&mut self) {
            std::env::remove_var("NAVI_LOCAL_ROOT");
            std::env::remove_var("NAVI_SECRET_FILE");
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn first_state() -> Value {
        json!({"saved": false, "conf": {"ok": true, "path": "p", "server": "s", "user": "u"}})
    }

    #[test]
    fn login_result_follows_login_after_save() {
        let ok = json!({"ok": true, "saved": true});
        assert_eq!(login_result(Ok(ok.clone())), LoginResult::Saved(ok));
        assert_eq!(
            login_result(Ok(json!({"ok": false, "error": "接続先を入れてください"}))),
            LoginResult::Failed("接続先を入れてください".into())
        );
        assert_eq!(login_result(Ok(json!({"ok": false}))), LoginResult::Failed("保存できませんでした".into()));
        assert_eq!(login_result(Ok(json!({"ok": false, "error": ""}))), LoginResult::Failed("保存できませんでした".into()));
        assert_eq!(login_result(Ok(json!({}))), LoginResult::Failed("保存できませんでした".into()));
        assert_eq!(login_result(Err("中身が答えません".into())), LoginResult::Failed("中身が答えません".into()));
        assert_eq!(login_result(Err(String::new())), LoginResult::Failed("保存できませんでした".into()));
        assert_eq!(login_body("s", "u", "p"), json!({"server": "s", "user": "u", "password": "p"}));
    }

    #[test]
    fn a_finished_diagnosis_opens_the_result_dialog_and_a_failed_one_does_not() {
        let mut r = Rig::new("diag");
        let (logs, sample) = (r.logs.clone(), r.log_sample());
        r.cx.update(|app| logs.update(app, |l, cx| l.finish_diagnostic(Ok(json!({"error": "診断できません"})), cx)));
        r.settle();
        assert_eq!(r.kind(), "none", "失敗では結果の窓を開かない");
        r.cx.update(|app| logs.update(app, |l, cx| l.finish_diagnostic(Ok(sample), cx)));
        r.settle();
        assert_eq!(r.kind(), "diagnostic");
        // 閉じる（× と足元の「閉じる」は同じ `Closed`）
        let shell = r.shell.clone();
        let view = r.cx.update(|app| match shell.read(app).overlay() {
            Some(Overlay::Diagnostic(v)) => v.clone(),
            _ => panic!(),
        });
        r.cx.update(|app| view.update(app, |_, cx| cx.emit(Closed)));
        r.settle();
        assert_eq!(r.kind(), "none");
    }

    #[test]
    fn the_diagnostic_login_button_swaps_the_dialog_for_the_login_dialog() {
        let mut r = Rig::new("diag-login");
        let sample = r.log_sample();
        r.with_shell(|s, w, cx| s.open_diagnostic(&sample, w, cx));
        let shell = r.shell.clone();
        let view = r.cx.update(|app| match shell.read(app).overlay() {
            Some(Overlay::Diagnostic(v)) => v.clone(),
            _ => panic!(),
        });
        r.cx.update(|app| view.update(app, |_, cx| cx.emit(DiagnosticEvent::OpenLogin)));
        r.settle();
        assert_eq!(r.kind(), "login", "診断の窓は閉じて、接続情報の窓が開く（中身の GET /api/login を読んでから）");
    }

    #[test]
    fn a_refused_save_keeps_the_window_open_and_shows_the_reason() {
        let mut r = Rig::new("save-ng");
        r.with_shell(|s, w, cx| s.show_login(&first_state(), true, w, cx));
        assert_eq!(r.kind(), "login");
        r.emit_login(LoginEvent::Save { server: String::new(), user: String::new(), password: String::new() });
        assert_eq!(r.kind(), "login", "断られたら、窓は開けたまま（打ち直せる）");
        let v = r.login_view();
        let shown = r.cx.update(|app| v.read(app).error().to_string());
        assert!(!shown.is_empty(), "窓の赤い字に理由が出る");
        assert_eq!(r.notice().as_deref(), Some(shown.as_str()), "知らせにも同じ文が出る（Web は両方に出す）");
        assert!(r.events.borrow().is_empty(), "保存できていないので、外へは知らせない");
        assert!(!r.dir.join("secret.json").exists());
    }

    #[test]
    fn a_saved_login_closes_the_window_tells_and_is_stored() {
        let mut r = Rig::new("save-ok");
        r.with_shell(|s, w, cx| s.show_login(&first_state(), true, w, cx));
        r.emit_login(LoginEvent::Save { server: "navi-srv01".into(), user: "report_user".into(), password: "pw".into() });
        assert_eq!(r.kind(), "none");
        assert_eq!(r.notice().as_deref(), Some(SAVED_WORD));
        assert!(r.dir.join("secret.json").is_file(), "中身が、このPCの保存先へ書く");
        let events = r.events.borrow().clone();
        assert_eq!(events.len(), 1);
        match &events[0] {
            ShellEvent::LoginChanged(state) => {
                assert_eq!(state["saved"], json!(true));
                assert_eq!(state["server"], json!("navi-srv01"));
                assert_eq!(state["user"], json!("report_user"));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn pressing_save_twice_before_the_answer_sends_it_once() {
        let mut r = Rig::new("twice");
        r.with_shell(|s, w, cx| s.show_login(&first_state(), true, w, cx));
        let v = r.login_view();
        let save = || LoginEvent::Save { server: "navi-srv01".into(), user: "report_user".into(), password: "pw".into() };
        r.cx.update(|app| {
            v.update(app, |_, cx| cx.emit(save()));
            v.update(app, |_, cx| cx.emit(save()));
        });
        r.settle();
        assert_eq!(r.events.borrow().len(), 1, "答えが返るまでの 2 度目は受け付けない");
    }

    #[test]
    fn skip_declines_and_later_just_closes() {
        let mut r = Rig::new("skip");
        r.with_shell(|s, w, cx| s.show_login(&first_state(), true, w, cx));
        r.emit_login(LoginEvent::Later);
        assert_eq!((r.kind(), r.notice()), ("none", None), "あとで: 何も呼ばず、知らせも出さない");
        assert!(r.events.borrow().is_empty());
        r.with_shell(|s, w, cx| s.show_login(&first_state(), true, w, cx));
        r.emit_login(LoginEvent::Skip);
        assert_eq!(r.kind(), "none");
        assert_eq!(r.notice().as_deref(), Some(DECLINED_WORD));
        let events = r.events.borrow().clone();
        assert!(matches!(events.as_slice(), [ShellEvent::LoginChanged(s)] if s["declined"] == json!(true)), "{events:?}");
    }

    #[test]
    fn a_group_name_calls_back_once_and_cancel_does_not() {
        let mut r = Rig::new("group");
        let got: Rc<RefCell<Vec<String>>> = Rc::default();
        let sink = got.clone();
        r.with_shell(|s, w, cx| s.ask_group(group::sample_model(), Box::new(move |_, name, _| sink.borrow_mut().push(name)), w, cx));
        assert_eq!(r.kind(), "group");
        let shell = r.shell.clone();
        let view = |r: &mut Rig| {
            r.cx.update(|app| match shell.read(app).overlay() {
                Some(Overlay::Group(v)) => v.clone(),
                _ => panic!("グループの窓が出ていません"),
            })
        };
        let v = view(&mut r);
        r.cx.update(|app| v.update(app, |_, cx| cx.emit(GroupEvent::Done("生産/品質".into()))));
        r.settle();
        assert_eq!((r.kind(), got.borrow().clone()), ("none", vec!["生産/品質".to_string()]));
        // 「グループから外す」は空の名前で呼ばれる。キャンセルでは呼ばれない
        let sink = got.clone();
        r.with_shell(|s, w, cx| s.ask_group(group::sample_model(), Box::new(move |_, name, _| sink.borrow_mut().push(name)), w, cx));
        let v = view(&mut r);
        r.cx.update(|app| v.update(app, |_, cx| cx.emit(Closed)));
        r.settle();
        assert_eq!((r.kind(), got.borrow().len()), ("none", 1));
        let sink = got.clone();
        r.with_shell(|s, w, cx| s.ask_group(group::sample_model(), Box::new(move |_, name, _| sink.borrow_mut().push(name)), w, cx));
        let v = view(&mut r);
        r.cx.update(|app| v.update(app, |_, cx| cx.emit(GroupEvent::Done(String::new()))));
        r.settle();
        assert_eq!(got.borrow().clone(), vec!["生産/品質".to_string(), String::new()]);
    }

    #[test]
    fn calendar_edit_goes_to_the_outer_window_and_nothing_else_does() {
        let mut r = Rig::new("calendar");
        let cal = r.cal.clone();
        r.cx.update(|app| cal.update(app, |_, cx| cx.emit(CalendarEvent::RunJob("j1".into()))));
        r.settle();
        assert!(r.events.borrow().is_empty(), "「今すぐ」は、まだ窓へつないでいない");
        r.cx.update(|app| cal.update(app, |_, cx| cx.emit(CalendarEvent::EditJob("j1".into()))));
        r.settle();
        assert_eq!(r.events.borrow().clone(), vec![ShellEvent::OpenJobEditor("j1".into())]);
    }

    #[test]
    fn only_one_dialog_is_open_at_a_time() {
        let mut r = Rig::new("one");
        let sample = r.log_sample();
        r.with_shell(|s, w, cx| s.show_login(&first_state(), true, w, cx));
        r.with_shell(|s, w, cx| s.open_diagnostic(&sample, w, cx));
        assert_eq!(r.kind(), "diagnostic", "あとから出した小窓が前の小窓を置き換える");
        r.with_shell(|s, _, cx| s.close_overlay(cx));
        assert_eq!(r.kind(), "none");
    }
}
