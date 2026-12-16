//! 窓の外枠（`Shell`）。画面が出した「押された」知らせ（`LogsEvent`・`LoginEvent`・`GroupEvent`・`CalendarEvent` …）を受けて、
//! 中身（`Backend`）を呼び、小窓（事前診断結果・接続情報・グループ）を出し入れする。画面どうしは知り合わず、つなぐのはここだけ。
//!
//! 決まり
//! - 小窓は同時に 1 つ（Web の `<dialog>` の `showModal` と同じ）。出ているあいだは後ろの画面を押せない
//! - 中身を呼ぶのは裏の糸。画面の糸を止めない。答えが返るまでの二重押しは受け付けない
//! - 言葉は Web（static/app.js の `loginAfterSave`・`#login-decline` など）と同じ
//! - 外の窓（Tauri／GPUI の窓）が持つ物は、`ShellEvent` で外へ知らせる（対象の編集の窓は、まだ GPUI に無い。面の切り替え・版・実行の状態などのアプリバーの押下も、面を持つ外の窓が受ける）
//! - 中身だけで済む押下（予定表の「今すぐ」・アプリバーの「全件実行」「1時間止める」「再開」・パス確認結果の「このパスへ修正」）は、ここで中身を呼ぶ

use crate::backend::Backend;
use crate::parts::{self, Closed};
use crate::scene::Scene;
use crate::screens::appbar::{self, AppbarEvent, AppbarView, Pause};
use crate::screens::calendar::{CalendarEvent, CalendarView};
use crate::screens::candidates::{self, CandidatesEvent, CandidatesView};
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
    /// パス確認結果（診断の「候補 N件」。後ろの診断の窓は、閉じたら戻す）
    Candidates(Entity<CandidatesView>),
}

impl Overlay {
    fn view(&self) -> AnyView {
        match self {
            Overlay::Diagnostic(v) => v.clone().into(),
            Overlay::Login(v) => v.clone().into(),
            Overlay::Group(v) => v.clone().into(),
            Overlay::Candidates(v) => v.clone().into(),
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
    /// 設定の修正（パス確認結果の「このパスへ修正」）が済んだ。設定を読み直してほしい（Web の `init()`）
    ConfigChanged,
    /// 実行の依頼が通った（キューへ入った・すぐ始まった）。実行キューを読み直してほしい（Web の `loadCommandQueue()`）
    RunQueued(Value),
    /// 自動実行の一時停止を変えた。答えの `pause`（`/api/schedule-pause`）。ほかの面の表示（予定の斜線など）を替えてほしい
    PauseChanged(Value),
    /// アプリバーの押下のうち、面を持つ外の窓が受ける物（面の切り替え・版・更新・実行の状態・知らせ・終了…）
    Appbar(AppbarEvent),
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
    /// 実行の依頼・一時停止・パスの修正を中身へ渡している最中（二重に押させない）
    working: bool,
    /// パス確認結果を出しているあいだ、後ろへ回した小窓（診断の窓）。閉じたら戻す
    parked: Option<Overlay>,
    /// アプリバーの面（一時停止の表示を、答えですぐ替える）
    appbar: Option<Entity<AppbarView>>,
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

pub const PAUSE_FAILED: &str = "自動実行の一時停止を変えられませんでした";
pub const PAUSE_RESUMED: &str = "自動実行を再開しました";
pub const RUN_FAILED: &str = "実行を始められませんでした";
pub const SUGGESTION_APPLIED: &str = "設定を修正しました";
const SUGGESTION_FAILED: &str = "設定を修正できませんでした";

/// 実行の依頼の本文（Web の `runJobs`）。`ids` が None なら全件。ライン数は 1〜24（読めなければ 12）。
pub fn run_body(ids: Option<&[String]>, lines: i64) -> Value {
    json!({"job_ids": ids, "parallel_lines": lines.clamp(1, 24)})
}

/// 同時に走らせるライン数（設定の `settings.api_parallel_lines`。`Math.max(1,Math.min(24,Number(…)||12))`）。
pub fn parallel_lines(config: &Value) -> i64 {
    let v = &config["settings"]["api_parallel_lines"];
    let n = v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)).or_else(|| v.as_str().and_then(|t| t.trim().parse().ok())).unwrap_or(0);
    if n == 0 {
        12
    } else {
        n.clamp(1, 24)
    }
}

/// 実行の依頼の答え → 知らせの文（Web の `runJobs` のあと）。通らなければ答えの `error`。
#[derive(Clone, Debug, PartialEq)]
pub enum RunResult {
    /// 通った。知らせの文と、答え
    Queued(String, Value),
    Failed(String),
}

pub fn run_result(answer: Result<Value, String>) -> RunResult {
    match answer {
        Err(e) => RunResult::Failed(if e.is_empty() { RUN_FAILED.to_string() } else { e }),
        Ok(d) => {
            if let Some(e) = d["error"].as_str().filter(|e| !e.is_empty()) {
                return RunResult::Failed(e.to_string());
            }
            let word = if d["joined"].as_bool() == Some(true) {
                let names: Vec<&str> =
                    d["job_names"].as_array().map(|a| a.iter().filter_map(Value::as_str).take(3).collect()).unwrap_or_default();
                format!("実行中の処理に加えて、空いているラインですぐ実行します（{}）", names.join("・"))
            } else {
                format!("実行キュー {}番へ追加しました（前の実行が終わってから始まります）", d["position"].as_i64().unwrap_or(0))
            };
            RunResult::Queued(word, d)
        }
    }
}

/// 一時停止の答え → 結果（Web の `postSchedPause`）。通らなければ答えの `error`（無ければ「変えられませんでした」）。
pub fn pause_result(answer: Result<Value, String>) -> Result<Pause, String> {
    match answer {
        Err(e) => Err(if e.is_empty() { PAUSE_FAILED.to_string() } else { e }),
        Ok(d) => match d["error"].as_str().filter(|e| !e.is_empty()) {
            Some(e) => Err(e.to_string()),
            None => Ok(Pause::parse(&d["pause"])),
        },
    }
}

/// 「1時間止める」のあとの知らせ（再開の時刻は、答えの `until` から）。
pub fn paused_word(p: &Pause) -> String {
    match appbar::Local::parse(&p.until).filter(|_| !p.until.is_empty()) {
        Some(u) => format!("自動実行を止めました（{} に自動で再開します）", u.hhmm()),
        None => "自動実行を止めました（手で再開するまで）".to_string(),
    }
}

/// 修正の答え → 結果（Web の `apply-suggestion`）。通らなければ答えの `error`。
pub fn apply_result(answer: Result<Value, String>) -> Result<(), String> {
    match answer {
        Err(e) => Err(if e.is_empty() { SUGGESTION_FAILED.to_string() } else { e }),
        Ok(d) => match d["error"].as_str().filter(|e| !e.is_empty()) {
            Some(e) => Err(e.to_string()),
            None => Ok(()),
        },
    }
}

impl Shell {
    pub fn new(backend: Arc<Backend>, base: AnyView) -> Self {
        Shell { backend, base, overlay: None, notice: None, saving: false, working: false, parked: None, appbar: None, group_done: None }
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
        cx.subscribe_in(cal, window, |this, _, ev: &CalendarEvent, _, cx| match ev {
            CalendarEvent::EditJob(id) => cx.emit(ShellEvent::OpenJobEditor(id.clone())),
            CalendarEvent::RunJob(id) => this.run_jobs(Some(vec![id.clone()]), cx),
        })
        .detach();
    }

    /// アプリバーの知らせを受ける。中身だけで済む物（全件実行・1時間止める・再開）はここで呼び、それ以外は外の窓へ回す。
    pub fn watch_appbar(&mut self, bar: &Entity<AppbarView>, window: &mut Window, cx: &mut Context<Self>) {
        self.appbar = Some(bar.clone());
        cx.subscribe_in(bar, window, |this, bar, ev: &AppbarEvent, _, cx| match ev {
            AppbarEvent::RunAll => this.run_jobs(None, cx),
            AppbarEvent::PauseHour => {
                let m = bar.read(cx).model();
                let until = appbar::pause_hour_until(&m.pause, &m.now).iso();
                this.set_pause(json!({"paused": true, "until": until}), cx);
            }
            AppbarEvent::Resume => this.set_pause(json!({"paused": false}), cx),
            other => cx.emit(ShellEvent::Appbar(other.clone())),
        })
        .detach();
    }

    /// 実行を頼む（Web の `runJobs`）。`ids` が None なら全件。通ったら知らせて、外へ `RunQueued`。通らなければ答えの理由を知らせる。
    pub fn run_jobs(&mut self, ids: Option<Vec<String>>, cx: &mut Context<Self>) {
        if self.working {
            return;
        }
        self.working = true;
        let backend = self.backend.clone();
        let task = cx.background_spawn(async move {
            // ライン数は設定から（読めなければ既定）
            let lines = backend.get("/api/config").map(|c| parallel_lines(&c)).unwrap_or(12);
            backend.post("/api/run", &run_body(ids.as_deref(), lines))
        });
        cx.spawn(async move |this, cx| {
            let result = run_result(task.await);
            this.update(cx, |this, cx| {
                this.working = false;
                match result {
                    RunResult::Queued(word, answer) => {
                        this.say(&word, cx);
                        cx.emit(ShellEvent::RunQueued(answer));
                    }
                    RunResult::Failed(msg) => this.say(&msg, cx),
                }
            })
            .ok();
        })
        .detach();
    }

    /// 自動実行の一時停止を変える（Web の `postSchedPause`）。済んだら、アプリバーの表示を替えて知らせ、外へ `PauseChanged`。
    pub fn set_pause(&mut self, body: Value, cx: &mut Context<Self>) {
        if self.working {
            return;
        }
        self.working = true;
        let resume = body["paused"].as_bool() != Some(true);
        let backend = self.backend.clone();
        let task = cx.background_spawn(async move { backend.post("/api/schedule-pause", &body) });
        cx.spawn(async move |this, cx| {
            let answer = task.await;
            let raw = answer.as_ref().ok().map(|d| d["pause"].clone());
            let result = pause_result(answer);
            this.update(cx, |this, cx| {
                this.working = false;
                match result {
                    Ok(p) => {
                        if let Some(bar) = &this.appbar {
                            bar.update(cx, |b, cx| b.set_pause(p.clone(), cx));
                        }
                        this.say(&if resume { PAUSE_RESUMED.to_string() } else { paused_word(&p) }, cx);
                        cx.emit(ShellEvent::PauseChanged(raw.unwrap_or(Value::Null)));
                    }
                    Err(msg) => this.say(&msg, cx),
                }
            })
            .ok();
        })
        .detach();
    }

    /// パス確認結果の窓を開く（診断の「候補 N件」。`check` は診断の項目、または `/api/path-check` の答え）。診断の窓が出ていれば後ろへ回し、閉じたら戻す。
    pub fn open_candidates(&mut self, check: &Value, window: &mut Window, cx: &mut Context<Self>) {
        let model = candidates::parse(check);
        let view = cx.new(|_| CandidatesView::new(model.clone()));
        cx.subscribe_in(&view, window, |this, _, _: &Closed, _, cx| this.close_overlay(cx)).detach();
        cx.subscribe_in(&view, window, move |this, _, ev: &CandidatesEvent, _, cx| {
            let CandidatesEvent::Apply { item, job_id, candidate } = ev;
            this.apply_suggestion(json!({"item": item, "job_id": job_id, "candidate": candidate}), cx);
        })
        .detach();
        if matches!(self.overlay, Some(Overlay::Diagnostic(_))) {
            self.parked = self.overlay.take();
        }
        self.set_overlay(Overlay::Candidates(view), cx);
    }

    /// 「このパスへ修正」を中身へ渡す。済めば窓を閉じて知らせ、外へ `ConfigChanged`。済まなければ答えの理由を知らせ、窓は開けたまま。
    fn apply_suggestion(&mut self, body: Value, cx: &mut Context<Self>) {
        if self.working {
            return;
        }
        self.working = true;
        let backend = self.backend.clone();
        let task = cx.background_spawn(async move { backend.post("/api/apply-path-suggestion", &body) });
        cx.spawn(async move |this, cx| {
            let result = apply_result(task.await);
            this.update(cx, |this, cx| {
                this.working = false;
                match result {
                    Ok(()) => {
                        this.close_overlay(cx);
                        this.say(SUGGESTION_APPLIED, cx);
                        cx.emit(ShellEvent::ConfigChanged);
                    }
                    Err(msg) => this.say(&msg, cx),
                }
            })
            .ok();
        })
        .detach();
    }

    /// 事前診断結果の窓を開く（`/api/validate` の答えから。Web の `renderDiagnostics` のあとの `showModal`）。
    pub fn open_diagnostic(&mut self, answer: &Value, window: &mut Window, cx: &mut Context<Self>) {
        let view = cx.new(|_| DiagnosticView::new(diagnostic::parse(answer)));
        cx.subscribe_in(&view, window, |this, _, _: &Closed, _, cx| this.close_overlay(cx)).detach();
        // Web の `.login-go`: 診断の窓を閉じて、接続情報の窓を開く
        cx.subscribe_in(&view, window, |this, _, ev: &DiagnosticEvent, window, cx| match ev {
            DiagnosticEvent::OpenLogin => {
                this.close_overlay(cx);
                this.open_login(false, window, cx);
            }
            DiagnosticEvent::Candidates(check) => this.open_candidates(check, window, cx),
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
        if !matches!(overlay, Overlay::Candidates(_)) {
            self.parked = None;
        }
        self.overlay = Some(overlay);
        cx.notify();
    }

    /// 出ている小窓を閉じる。パス確認結果なら、後ろへ回した診断の窓を戻す（Web は重ねて開くので、閉じると診断が見える）。
    pub fn close_overlay(&mut self, cx: &mut Context<Self>) {
        let was_candidates = matches!(self.overlay, Some(Overlay::Candidates(_)));
        self.overlay = if was_candidates { self.parked.take() } else { None };
        self.parked = None;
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

/// 診断の「候補 N件」を押したあと、前に出ている姿（後ろへ回した診断の窓は見えない。回す道筋は下の試験が通す。
/// 診断の知らせは窓の外枠が次の段で受けるため、撮影の 1 回の組み立てでは診断を挟まず、パス確認結果を直に開く）。
fn build_candidates(window: &mut Window, cx: &mut App) -> AnyView {
    let (shell, _) = build_shell(window, cx);
    shell.update(cx, |s, cx| s.open_candidates(&candidates::sample_candidates(), window, cx));
    shell.into()
}

/// 「今すぐ」を押して、実行キューへ入った姿（知らせの文は中身の答えから作る物）。
fn build_run_queued(window: &mut Window, cx: &mut App) -> AnyView {
    let (shell, _) = build_shell(window, cx);
    if let RunResult::Queued(word, _) = run_result(Ok(json!({"position": 2}))) {
        shell.update(cx, |s, cx| s.say(&word, cx));
    }
    shell.into()
}

pub fn scenes() -> Vec<Scene> {
    vec![
        Scene { name: "shell-candidates", build: build_candidates },
        Scene { name: "shell-run-queued", build: build_run_queued },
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
    type Parts = (Entity<Shell>, Entity<LogsView>, Entity<CalendarView>, Entity<AppbarView>);

    /// 試験の外枠（窓つき）。置き場は試験専用の空のフォルダー（本物の接続情報に触れない）。
    struct Rig {
        cx: HeadlessAppContext,
        window: WindowHandle<Root>,
        shell: Entity<Shell>,
        logs: Entity<LogsView>,
        cal: Entity<CalendarView>,
        bar: Entity<AppbarView>,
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
                    let bar = app.new(|_| AppbarView::new(appbar::Appbar::idle("2.0.0", "jobs")));
                    let shell = app.new(|cx| {
                        let mut s = Shell::new(Arc::new(Backend::with_program(&program)), base);
                        s.watch_logs(&logs, win, cx);
                        s.watch_calendar(&cal, win, cx);
                        s.watch_appbar(&bar, win, cx);
                        s
                    });
                    *stash.borrow_mut() = Some((shell.clone(), logs, cal, bar));
                    app.new(|cx| Root::new(shell, win, cx))
                })
                .expect("窓を開けません");
            let (shell, logs, cal, bar) = made.borrow_mut().take().unwrap();
            let events: Rc<RefCell<Vec<ShellEvent>>> = Rc::default();
            let sink = events.clone();
            cx.update(|app| app.subscribe(&shell, move |_, ev: &ShellEvent, _| sink.borrow_mut().push(ev.clone())).detach());
            let mut rig = Rig { cx, window, shell, logs, cal, bar, events, dir, _guard: guard };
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
                Some(Overlay::Candidates(_)) => "candidates",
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
    fn calendar_edit_goes_to_the_outer_window() {
        let mut r = Rig::new("calendar");
        let cal = r.cal.clone();
        r.cx.update(|app| cal.update(app, |_, cx| cx.emit(CalendarEvent::EditJob("j1".into()))));
        r.settle();
        assert_eq!(r.events.borrow().clone(), vec![ShellEvent::OpenJobEditor("j1".into())]);
    }

    #[test]
    fn run_words_follow_the_web() {
        assert_eq!(run_body(None, 12), json!({"job_ids": null, "parallel_lines": 12}));
        assert_eq!(run_body(Some(&["a".to_string()]), 99), json!({"job_ids": ["a"], "parallel_lines": 24}), "ライン数は 24 まで");
        assert_eq!(run_body(Some(&[]), -3)["parallel_lines"], json!(1), "1 より小さくならない");
        assert_eq!(parallel_lines(&json!({"settings": {"api_parallel_lines": 6}})), 6);
        assert_eq!(parallel_lines(&json!({"settings": {"api_parallel_lines": "8"}})), 8);
        assert_eq!(parallel_lines(&json!({"settings": {"api_parallel_lines": 40}})), 24);
        assert_eq!(parallel_lines(&json!({"settings": {"api_parallel_lines": 0}})), 12, "0 や読めない値は既定の 12");
        assert_eq!(parallel_lines(&json!({})), 12);
        let queued = json!({"position": 2});
        assert_eq!(
            run_result(Ok(queued.clone())),
            RunResult::Queued("実行キュー 2番へ追加しました（前の実行が終わってから始まります）".into(), queued)
        );
        let joined = json!({"joined": true, "job_names": ["a", "b", "c", "d"]});
        assert_eq!(
            run_result(Ok(joined.clone())),
            RunResult::Queued("実行中の処理に加えて、空いているラインですぐ実行します（a・b・c）".into(), joined),
            "名前は 3 つまで"
        );
        assert_eq!(run_result(Ok(json!({"error": "実行対象がありません"}))), RunResult::Failed("実行対象がありません".into()));
        assert_eq!(run_result(Err("中身が答えません".into())), RunResult::Failed("中身が答えません".into()));
        assert_eq!(run_result(Err(String::new())), RunResult::Failed(RUN_FAILED.into()));
    }

    #[test]
    fn pause_words_follow_the_web() {
        let ok = json!({"ok": true, "pause": {"paused": true, "until": "2026-12-13T11:00", "jobs": 3, "rules": 5}});
        let p = pause_result(Ok(ok)).unwrap();
        assert!(p.paused && p.until == "2026-12-13T11:00");
        assert_eq!(paused_word(&p), "自動実行を止めました（11:00 に自動で再開します）");
        assert_eq!(paused_word(&Pause::default()), "自動実行を止めました（手で再開するまで）");
        assert_eq!(pause_result(Ok(json!({"error": "再開する時刻が過ぎています"}))), Err("再開する時刻が過ぎています".to_string()));
        assert_eq!(pause_result(Err(String::new())), Err(PAUSE_FAILED.to_string()));
        assert_eq!(apply_result(Ok(json!({"ok": true}))), Ok(()));
        assert_eq!(apply_result(Ok(json!({"error": "修正候補が存在しません"}))), Err("修正候補が存在しません".to_string()));
        assert_eq!(apply_result(Err(String::new())), Err(SUGGESTION_FAILED.to_string()));
    }

    /// 「今すぐ」と「全件実行」は、同じ入口（`run_jobs`）。空の置き場では中身が断り、理由を知らせる（実行は始まらない・外へは知らせない）。
    #[test]
    fn run_now_and_run_all_report_the_reason_when_the_backend_refuses() {
        let mut r = Rig::new("run");
        let cal = r.cal.clone();
        r.cx.update(|app| cal.update(app, |_, cx| cx.emit(CalendarEvent::RunJob("j1".into()))));
        r.settle();
        let first = r.notice().expect("断られた理由を知らせる");
        assert!(!first.is_empty());
        assert!(!r.events.borrow().iter().any(|e| matches!(e, ShellEvent::RunQueued(_))), "通っていないので、外へは知らせない");
        r.with_shell(|s, _, cx| s.say("", cx));
        let bar = r.bar.clone();
        r.cx.update(|app| bar.update(app, |_, cx| cx.emit(AppbarEvent::RunAll)));
        r.settle();
        assert!(r.notice().is_some_and(|n| !n.is_empty()), "全件実行も同じ道");
    }

    #[test]
    fn appbar_presses_the_backend_cannot_do_go_to_the_outer_window() {
        let mut r = Rig::new("appbar");
        let bar = r.bar.clone();
        for ev in [AppbarEvent::Nav("calendar"), AppbarEvent::Version, AppbarEvent::Exit, AppbarEvent::Alerts, AppbarEvent::PauseMenu] {
            r.cx.update(|app| bar.update(app, |_, cx| cx.emit(ev.clone())));
        }
        r.settle();
        assert_eq!(
            r.events.borrow().clone(),
            vec![
                ShellEvent::Appbar(AppbarEvent::Nav("calendar")),
                ShellEvent::Appbar(AppbarEvent::Version),
                ShellEvent::Appbar(AppbarEvent::Exit),
                ShellEvent::Appbar(AppbarEvent::Alerts),
                ShellEvent::Appbar(AppbarEvent::PauseMenu),
            ],
            "面の切り替え・版・終了・知らせ・長さの小窓は、面を持つ外の窓が受ける"
        );
    }

    #[test]
    fn candidates_open_over_the_diagnostic_and_closing_brings_it_back() {
        let mut r = Rig::new("cand");
        let sample = r.log_sample();
        r.with_shell(|s, w, cx| s.open_diagnostic(&sample, w, cx));
        let shell = r.shell.clone();
        let diag = r.cx.update(|app| match shell.read(app).overlay() {
            Some(Overlay::Diagnostic(v)) => v.clone(),
            _ => panic!(),
        });
        let check = candidates::sample_candidates();
        r.cx.update(|app| diag.update(app, |_, cx| cx.emit(DiagnosticEvent::Candidates(check))));
        r.settle();
        assert_eq!(r.kind(), "candidates");
        let view = r.cx.update(|app| match shell.read(app).overlay() {
            Some(Overlay::Candidates(v)) => v.clone(),
            _ => panic!(),
        });
        r.cx.update(|app| view.update(app, |_, cx| cx.emit(Closed)));
        r.settle();
        assert_eq!(r.kind(), "diagnostic", "閉じると、後ろの診断の窓が戻る");
        // 診断も閉じれば、何も残らない
        r.with_shell(|s, _, cx| s.close_overlay(cx));
        assert_eq!(r.kind(), "none");
    }

    #[test]
    fn a_refused_suggestion_keeps_the_window_open_and_says_why() {
        let mut r = Rig::new("cand-ng");
        r.with_shell(|s, w, cx| s.open_candidates(&candidates::sample_candidates(), w, cx));
        assert_eq!(r.kind(), "candidates");
        let shell = r.shell.clone();
        let view = r.cx.update(|app| match shell.read(app).overlay() {
            Some(Overlay::Candidates(v)) => v.clone(),
            _ => panic!(),
        });
        r.cx.update(|app| {
            view.update(app, |_, cx| {
                cx.emit(CandidatesEvent::Apply { item: json!("rne"), job_id: json!("job-sales"), candidate: r"\\nowhere\x.rne".into() })
            })
        });
        r.settle();
        assert_eq!(r.kind(), "candidates", "直せなかったら、窓は開けたまま");
        assert!(r.notice().is_some_and(|n| !n.is_empty()));
        assert!(!r.events.borrow().iter().any(|e| matches!(e, ShellEvent::ConfigChanged)), "直せていないので、外へは知らせない");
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
