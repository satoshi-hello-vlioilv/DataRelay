//! アプリバー（Web の `header.appbar`。templates/index.html の 2 行目と、static/app.js の `loadStatus`・`paintSchedPause`・`renderBgTasks`・`loadAlerts`・`paintUpdateBadge`・`paintExitMode` を写す）。
//!
//! 左に題名と版の札・面の切り替え、右に道具（自動実行を止める／止めている札・実行の状態・裏の調べもの・失敗の知らせ・全件実行・終了）。
//! 読み取り（model）は GPUI なしで試験する。描く（view）は `bar`。押したときの動きは [`AppbarEvent`] として知らせ、窓（段 5）が受けて面を切り替える・実行する・終わる。
//! 中身（`/api/…`）の読み直しは [`AppbarView::reload`]。
//!
//! 窓の幅が 1600px 以下では、止めている札の「（残り N分）」を出さない（app.css の `@media(max-width:1600px){.pc-text small .pc-left{display:none}}`）。

use crate::backend::Backend;
use crate::parts::{self, chevron_down, ellipsis, keep, pause_icon, power_icon, sh, squeeze, OnClick, TABS};
use crate::scene::Scene;
use crate::screens::logmodel::{civil_from_days, days_from_civil, fixed1};
use crate::theme::{self, c, ca};
use gpui::{
    div, linear_color_stop, linear_gradient, prelude::*, px, Animation, AnimationExt as _, AnyElement, AnyView, App, BoxShadow, Context,
    Div, EventEmitter, FontWeight, IntoElement, Render, Window,
};
use serde_json::Value;
use std::time::Duration;

/// 窓の幅がこれ以下なら、止めている札の「（残り N分）」を出さない。
pub const COMPACT_MAX_WIDTH: f32 = 1600.0;

/// アプリバーが知らせる「押した」。窓（段 5）が受けて動く。
#[derive(Clone, Debug, PartialEq)]
pub enum AppbarEvent {
    /// 面の切り替え（`jobs`・`calendar`・`viewer`・`paths`・`logs`）
    Nav(&'static str),
    /// 版の札（版の画面を開く）
    Version,
    /// 「更新 休止中」の印（共通設定の「配布と更新」を開く）
    UpdateBadge,
    /// 「自動実行を1時間止める」
    PauseHour,
    /// 止めている札の「止める長さ」（長さを選ぶ小窓を開く）
    PauseMenu,
    /// 止めている札の「再開」
    Resume,
    /// 実行の状態（実行中の進み具合を開く）
    Runtime,
    /// 裏の調べもの
    BackgroundTask,
    /// 失敗の知らせ
    Alerts,
    /// 全件実行
    RunAll,
    /// 終了（いまの終わり方で）
    Exit,
    /// 終わり方を選ぶ小窓を開く
    ExitMenu,
}

// ---- model ---------------------------------------------------------------------------------------------------------

/// 実行の状態の点の色。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dot {
    Idle,
    Running,
    Error,
    Cancelled,
}

impl Dot {
    pub fn color(self) -> u32 {
        match self {
            Dot::Idle => 0x3ed1a0,
            Dot::Running => 0xf0b429,
            Dot::Error => 0xe45b50,
            Dot::Cancelled => 0x8a94a0,
        }
    }
}

/// 実行の状態（`#st`・`#sub`・`#dot`）。
#[derive(Clone, Debug, PartialEq)]
pub struct Runtime {
    pub label: String,
    pub sub: String,
    pub dot: Dot,
}

impl Runtime {
    /// `/api/status` の答えから。`paused` は自動実行を止めているか（待機中の下の字が「手動の実行だけ」になる）。
    pub fn from_status(s: &Value, paused: bool) -> Runtime {
        let running = s["running"].as_bool().unwrap_or(false);
        let step = s["step"].as_str().unwrap_or("");
        let label = if running {
            "処理中"
        } else if step == "error" {
            "処理失敗"
        } else if step == "cancelled" {
            "中断済み"
        } else {
            "待機中"
        };
        let sub = if running {
            s["step_label"].as_str().unwrap_or("").to_string()
        } else if paused {
            "手動の実行だけ".to_string()
        } else {
            s["last_finished_at"].as_str().filter(|t| !t.is_empty()).unwrap_or("実行待ち").to_string()
        };
        let dot = if running {
            Dot::Running
        } else if step == "error" {
            Dot::Error
        } else if step == "cancelled" {
            Dot::Cancelled
        } else {
            Dot::Idle
        };
        Runtime { label: label.into(), sub, dot }
    }

    /// 答えが 3 回続けて来なかったとき（`catch` の字）。
    pub fn connect_error() -> Runtime {
        Runtime { label: "接続エラー".into(), sub: String::new(), dot: Dot::Idle }
    }
}

/// 「この PC の時刻」の `YYYY-MM-DDTHH:MM[:SS]`（`Date.parse` の局所時刻）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Local {
    y: i64,
    mo: i64,
    d: i64,
    h: i64,
    mi: i64,
    s: i64,
}

impl Local {
    pub fn parse(t: &str) -> Option<Local> {
        let t = t.trim();
        let (date, time) = t.split_once(['T', ' '])?;
        let mut dp = date.split('-');
        let (y, mo, d) = (dp.next()?.parse().ok()?, dp.next()?.parse().ok()?, dp.next()?.parse().ok()?);
        let mut tp = time.split(':');
        let h = tp.next()?.parse().ok()?;
        let mi = tp.next()?.parse().ok()?;
        let s = tp.next().map(|x| x.get(..2).unwrap_or(x).parse().unwrap_or(0)).unwrap_or(0);
        if dp.next().is_some() || !(1..=12).contains(&mo) || !(1..=31).contains(&d) || h > 23 || mi > 59 || s > 59 {
            return None;
        }
        Some(Local { y, mo, d, h, mi, s })
    }

    fn day(&self) -> i64 {
        days_from_civil(self.y, self.mo, self.d)
    }

    pub fn seconds(&self) -> i64 {
        self.day() * 86_400 + self.h * 3600 + self.mi * 60 + self.s
    }

    /// 秒を足した時刻（日をまたぐ・月をまたぐ・年をまたぐ）。
    pub fn plus_seconds(&self, secs: i64) -> Local {
        let t = self.seconds() + secs;
        let (day, rest) = (t.div_euclid(86_400), t.rem_euclid(86_400));
        let (y, mo, d) = civil_from_days(day);
        Local { y, mo, d, h: rest / 3600, mi: rest % 3600 / 60, s: rest % 60 }
    }

    /// Web の `localIso`: `YYYY-MM-DDTHH:MM`（秒は付けない）。中身へ渡す再開の時刻の形。
    pub fn iso(&self) -> String {
        format!("{:04}-{:02}-{:02}T{:02}:{:02}", self.y, self.mo, self.d, self.h, self.mi)
    }

    /// Web の `hhmm`: `HH:MM`。
    pub fn hhmm(&self) -> String {
        format!("{:02}:{:02}", self.h, self.mi)
    }

    /// `nextRunLabel`: 「本日 HH:MM」「明日 HH:MM」「M/D(曜) HH:MM」。
    pub fn label(&self, now: &Local) -> String {
        let hm = format!("{:02}:{:02}", self.h, self.mi);
        if self.day() == now.day() {
            return format!("本日 {hm}");
        }
        if self.day() == now.day() + 1 {
            return format!("明日 {hm}");
        }
        // 1970-01-01 は木曜（日=0）
        let wd = (self.day() + 4).rem_euclid(7) as usize;
        format!("{}/{}({}) {hm}", self.mo, self.d, ['日', '月', '火', '水', '木', '金', '土'][wd])
    }
}

/// 自動実行の一時停止（`/api/schedule-preview` の `pause`）。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pause {
    pub paused: bool,
    pub until: String,
    pub since: String,
    pub jobs: u64,
    pub rules: u64,
}

impl Pause {
    pub fn parse(v: &Value) -> Pause {
        Pause {
            paused: v["paused"].as_bool().unwrap_or(false),
            until: v["until"].as_str().unwrap_or("").to_string(),
            since: v["since"].as_str().unwrap_or("").to_string(),
            jobs: v["jobs"].as_u64().unwrap_or(0),
            rules: v["rules"].as_u64().unwrap_or(0),
        }
    }

    /// 再開の時刻が来ていれば、止めていない扱い（`paintSchedPause`）。
    pub fn is_on(&self, now: &Local) -> bool {
        if !self.paused {
            return false;
        }
        match Local::parse(&self.until) {
            Some(u) if !self.until.is_empty() => u.seconds() > now.seconds(),
            _ => true,
        }
    }

    /// 「自動実行を1時間止める」を出すか（止めておらず、ルールがあるとき）。
    pub fn quick_visible(&self, now: &Local) -> bool {
        !self.is_on(now) && self.rules > 0
    }

    /// 札の下の字（`pauseWhenText`）。`(いつ再開するか, 残りの言い方)`。残りは 1 時間半を切ってから添える。
    pub fn when(&self, now: &Local) -> (String, Option<String>) {
        let Some(u) = Local::parse(&self.until).filter(|_| !self.until.is_empty()) else {
            return ("手で再開するまで".into(), None);
        };
        let label = u.label(now);
        let at = format!("{} に再開", label.strip_prefix("本日 ").unwrap_or(&label));
        // `Math.ceil((u-now)/60000)`
        let mins = (u.seconds() - now.seconds() + 59).div_euclid(60);
        if mins <= 90 {
            (at, Some(format!("（残り {}分）", mins.max(1))))
        } else {
            (at, None)
        }
    }
}

/// 「自動実行を1時間止める」の再開の時刻（Web の `pauseUntil('hour')`）。いま止めていて再開の時刻があれば、その時刻（いまより先なら）から 1 時間延ばす。
pub fn pause_hour_until(pause: &Pause, now: &Local) -> Local {
    let base = match Local::parse(&pause.until) {
        Some(u) if pause.paused && !pause.until.is_empty() && u.seconds() > now.seconds() => u,
        _ => *now,
    };
    base.plus_seconds(3600)
}

/// 失敗の知らせの札（`#alert-badge`）。
#[derive(Clone, Debug, PartialEq)]
pub struct AlertBadge {
    pub tone: AlertTone,
    pub title: String,
    pub sub: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlertTone {
    Error,
    Warn,
    Info,
}

impl AlertTone {
    /// (地, 枠)
    pub fn colors(self) -> (u32, u32) {
        match self {
            AlertTone::Error => (0xc2503f, 0xe08776),
            AlertTone::Warn => (0xa97a25, 0xd8ac60),
            AlertTone::Info => (0xffffff1c, 0xffffff3d),
        }
    }
}

impl AlertBadge {
    /// `/api/alerts` の答えから。出すものが無ければ None（札を隠す）。
    pub fn parse(d: &Value) -> Option<AlertBadge> {
        let n = d["count"].as_u64().unwrap_or(0);
        let waiting = d["retries"].as_array().map(|a| a.len()).unwrap_or(0);
        if n == 0 && waiting == 0 {
            return None;
        }
        let (word, tone) = match d["worst"].as_str().unwrap_or("") {
            "error" => ("要対応", AlertTone::Error),
            "warn" => ("注意", AlertTone::Warn),
            "update" => ("新しい版", AlertTone::Info),
            _ => ("お知らせ", AlertTone::Info),
        };
        let title = if n > 0 { format!("{word} {n}件") } else { "取り直し待ち".to_string() };
        let last = d["alerts"].as_array().and_then(|a| a.last());
        let sub = if waiting > 0 {
            format!("{waiting}件が取り直し待ち")
        } else {
            let jobs: Vec<&str> =
                last.and_then(|l| l["jobs"].as_array()).map(|j| j.iter().filter_map(|x| x.as_str()).collect()).unwrap_or_default();
            let joined = jobs.join("・");
            if joined.is_empty() {
                last.and_then(|l| l["title"].as_str()).unwrap_or("").to_string()
            } else {
                joined.chars().take(40).collect()
            }
        };
        Some(AlertBadge { tone, title, sub })
    }
}

/// 裏の調べもの（`#bg-task`）。
#[derive(Clone, Debug, PartialEq)]
pub struct BgBadge {
    pub title: String,
    pub sub: String,
}

/// `fmtSeconds`: 0 なら空、60 秒以上は「N分SS秒」、それ未満は「x.x秒」。
pub fn fmt_seconds(n: f64) -> String {
    if n == 0.0 || !n.is_finite() {
        return String::new();
    }
    if n >= 60.0 {
        let m = (n / 60.0).floor();
        let s = (n % 60.0 + 0.5).floor();
        format!("{}分{:02}秒", m as i64, s as i64)
    } else {
        format!("{}秒", fixed1(n))
    }
}

impl BgBadge {
    /// `/api/background-tasks` の答えから。無ければ None。
    pub fn parse(d: &Value) -> Option<BgBadge> {
        let tasks = d["tasks"].as_array().filter(|t| !t.is_empty())?;
        let t = &tasks[0];
        let more = tasks.len() - 1;
        let title = format!("{}{}", t["title"].as_str().unwrap_or(""), if more > 0 { format!(" ほか{more}件") } else { String::new() });
        let name = ["rne", "job"].iter().filter_map(|k| t[*k].as_str()).find(|s| !s.is_empty()).unwrap_or("対象不明");
        let percent = (t["percent"].as_f64().unwrap_or(0.0) + 0.5).floor() as i64;
        let sub = format!("{name} / {percent}% / 経過 {}", fmt_seconds(t["elapsed"].as_f64().unwrap_or(0.0)));
        Some(BgBadge { title, sub })
    }
}

/// 終わり方（`exitMode`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExitMode {
    Quit,
    Tray,
}

impl ExitMode {
    pub fn label(self) -> &'static str {
        match self {
            ExitMode::Quit => "終了",
            ExitMode::Tray => "タスクバーへ",
        }
    }
}

/// アプリバー全体の状態。
#[derive(Clone, Debug)]
pub struct Appbar {
    pub version: String,
    /// いま開いている面（`jobs`・`calendar`・`viewer`・`paths`・`logs`）
    pub active: String,
    pub runtime: Runtime,
    pub pause: Pause,
    pub alert: Option<AlertBadge>,
    pub bg: Option<BgBadge>,
    /// 配布の置き場に届かず、更新の確認を休んでいるときだけ出す印
    pub update_off: bool,
    pub exit_mode: ExitMode,
    /// 「この PC の今」
    pub now: Local,
    /// 窓の幅が 1600px 以下（描くときに窓の幅から決める）
    pub compact: bool,
}

impl Appbar {
    /// 何も読み込めていない（答えが `{}`）ときの姿。待機中・自動実行の停止なし・知らせなし。
    pub fn idle(version: &str, active: &str) -> Appbar {
        Appbar {
            version: version.into(),
            active: active.into(),
            runtime: Runtime::from_status(&Value::Null, false),
            pause: Pause::default(),
            alert: None,
            bg: None,
            update_off: false,
            exit_mode: ExitMode::Quit,
            now: Local::parse("2026-12-13T10:00:00").expect("固定の時刻"),
            compact: false,
        }
    }

    /// 中身から読み直す（各 `load…`）。取れなかった物は前のまま。`now` は「この PC の今」。
    pub fn reload(&mut self, backend: &Backend, now: Local) {
        self.now = now;
        if let Ok(v) = backend.get("/api/schedule-preview") {
            self.pause = Pause::parse(&v["pause"]);
        }
        let paused = self.pause.is_on(&now);
        if let Ok(v) = backend.get("/api/status") {
            self.runtime = Runtime::from_status(&v, paused);
        }
        if let Ok(v) = backend.get("/api/alerts") {
            self.alert = AlertBadge::parse(&v);
        }
        if let Ok(v) = backend.get("/api/background-tasks") {
            self.bg = BgBadge::parse(&v);
        }
        if let Ok(v) = backend.get("/api/release/brief") {
            self.update_off = v["place"].as_str().is_some_and(|p| p != "dev") && v["reachable"].as_bool() == Some(false);
        }
        if let Ok(v) = backend.get("/api/version") {
            if let Some(s) = v["version"].as_str() {
                self.version = s.to_string();
            }
        }
    }
}

// ---- view ----------------------------------------------------------------------------------------------------------

/// 「押した」の動きの作り方（`None` なら押せない見た目のまま。撮影・試験のとき）。
pub type MakeClick<'a> = Option<&'a dyn Fn(AppbarEvent) -> OnClick>;

fn act(el: Div, id: &'static str, ev: AppbarEvent, mk: MakeClick) -> AnyElement {
    match mk {
        Some(m) => el.id(id).cursor_pointer().on_click(m(ev)).into_any_element(),
        None => el.into_any_element(),
    }
}

/// 道具のボタンの土台（`.ctl`: 高さ 32・丸み 8・余白 0×14・隙間 7・12px・太字・縮めない文字）。
fn ctl() -> Div {
    keep(div())
        .h(px(32.0))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(7.0))
        .px(px(14.0))
        .rounded(px(8.0))
        .border_1()
        .border_color(gpui::transparent_black())
        .text_size(px(12.0))
        .font_weight(FontWeight::BOLD)
        .text_color(c(0xeaf4f7))
        .whitespace_nowrap()
}

/// 札の中の 2 行（太い題と小さな字。`.ab-text`・`.bg-text`）。縮められる。
fn two_lines(title: &str, sub: &str, title_size: f32, sub_size: f32, sub_color: gpui::Rgba, sub_max: f32) -> Div {
    squeeze(div())
        .flex()
        .flex_col()
        .gap(px(1.0))
        .child(div().text_size(px(title_size)).font_weight(FontWeight::EXTRA_BOLD).whitespace_nowrap().child(sh(title)))
        .child(ellipsis(div()).max_w(px(sub_max)).text_size(px(sub_size)).text_color(sub_color).child(sh(sub)))
}

fn nav(active: &str, mk: MakeClick) -> Div {
    let tabs = TABS.iter().map(|(id, name)| {
        let on = *id == active;
        let b = div()
            .flex()
            .items_center()
            .h_full()
            .px(px(14.0))
            .border_t_3()
            .border_color(gpui::transparent_black())
            .when(on, |d| d.bg(ca(0xffffff14)).border_b_3().border_color(c(0x3fd0c9)))
            .when(!on, |d| d.border_b_3())
            .text_size(px(13.0))
            .font_weight(FontWeight::BOLD)
            .text_color(c(if on { 0xffffff } else { 0xa9c7d2 }))
            .whitespace_nowrap()
            .child(*name);
        let (id_static, ev) = (*id, AppbarEvent::Nav(id_to_static(id)));
        act(b, id_static, ev, mk)
    });
    keep(div()).flex().h_full().gap(px(2.0)).ml(px(6.0)).pl(px(10.0)).border_l_1().border_color(ca(0xffffff22)).children(tabs)
}

fn id_to_static(id: &str) -> &'static str {
    TABS.iter().find(|(i, _)| *i == id).map(|(i, _)| *i).unwrap_or("jobs")
}

fn brand(m: &Appbar, mk: MakeClick) -> Div {
    let badge = div()
        .px(px(8.0))
        .py(px(2.0))
        .rounded(px(999.0))
        .border_1()
        .border_color(ca(0xffffff35))
        .bg(ca(0xffffff14))
        .text_size(px(10.0))
        .font_weight(FontWeight::BLACK)
        .text_color(c(0xd9f0f2))
        .child(sh(format!("ver {}", m.version)));
    let mut row = keep(div())
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(div().text_size(px(17.0)).font_weight(FontWeight::BOLD).child("DataRelay"))
        .child(act(badge, "ab-version", AppbarEvent::Version, mk));
    if m.update_off {
        let b = div()
            .flex()
            .items_center()
            .gap(px(6.0))
            .px(px(11.0))
            .py(px(4.0))
            .rounded(px(999.0))
            .border_1()
            .border_color(ca(0xffffff40))
            .text_size(px(10.5))
            .font_weight(FontWeight::BOLD)
            .text_color(c(0xb9d3db))
            .child(div().size(px(6.0)).rounded(px(3.0)).bg(c(0xd9a54a)))
            .child("更新 休止中");
        row = row.child(act(b, "ab-update", AppbarEvent::UpdateBadge, mk));
    }
    row
}

fn pause_chip(m: &Appbar, mk: MakeClick) -> AnyElement {
    let (at, left) = m.pause.when(&m.now);
    let small = match (&left, m.compact) {
        (Some(l), false) => format!("{at}{l}"),
        _ => at,
    };
    let icon = keep(div())
        .size(px(20.0))
        .rounded(px(10.0))
        .bg(c(0x5c3f96))
        .flex()
        .items_center()
        .justify_center()
        .child(pause_icon(11.0, c(0xffffff)));
    let text = squeeze(div())
        .flex()
        .flex_col()
        .gap(px(1.0))
        .child(div().text_size(px(12.0)).font_weight(FontWeight::EXTRA_BOLD).whitespace_nowrap().child("自動実行を止めています"))
        .child(ellipsis(div()).text_size(px(11.0)).font_weight(FontWeight::BOLD).text_color(c(0x5c3f96)).child(sh(small)));
    let inner_btn = || {
        keep(div())
            .h(px(28.0))
            .flex()
            .items_center()
            .gap(px(3.0))
            .px(px(10.0))
            .rounded(px(7.0))
            .text_size(px(12.0))
            .font_weight(FontWeight::BOLD)
            .whitespace_nowrap()
    };
    let extend = inner_btn()
        .bg(c(0xffffff))
        .border_1()
        .border_color(c(0xd6c6ef))
        .text_color(c(0x3d2a6b))
        .child("止める長さ")
        .child(chevron_down(12.0, c(0x3d2a6b)));
    let resume = inner_btn().bg(c(0x5c3f96)).text_color(c(0xffffff)).child("再開");
    keep(div())
        .h(px(32.0))
        .flex()
        .items_center()
        .gap(px(8.0))
        .pl(px(9.0))
        .pr(px(5.0))
        .rounded(px(8.0))
        .bg(c(0xefe7fb))
        .text_color(c(0x3d2a6b))
        .shadow(vec![BoxShadow::new(px(0.0), px(0.0), c(0xb9a2e3).into()).spread_radius(px(2.0))])
        .child(icon)
        .child(text)
        .child(act(extend, "ab-pause-menu", AppbarEvent::PauseMenu, mk))
        .child(act(resume, "ab-resume", AppbarEvent::Resume, mk))
        .into_any_element()
}

fn runtime(m: &Appbar, mk: MakeClick) -> AnyElement {
    let dot = {
        let d = keep(div()).size(px(8.0)).rounded(px(4.0)).bg(c(m.runtime.dot.color()));
        if m.runtime.dot == Dot::Running {
            d.shadow(vec![BoxShadow::new(px(0.0), px(0.0), ca(0xf0b42933).into()).spread_radius(px(3.0))])
        } else {
            d
        }
    };
    let text = squeeze(div())
        .flex()
        .items_baseline()
        .gap(px(7.0))
        .child(keep(div()).text_size(px(12.0)).font_weight(FontWeight::EXTRA_BOLD).text_color(c(0xffffff)).child(sh(&m.runtime.label)))
        .child(ellipsis(div()).text_size(px(11.0)).text_color(c(0xc3dbe4)).child(sh(&m.runtime.sub)));
    let b = squeeze(ctl()).justify_start().gap(px(7.0)).px(px(11.0)).max_w(px(280.0)).bg(ca(0xffffff0f)).child(dot).child(text);
    act(b, "ab-runtime", AppbarEvent::Runtime, mk)
}

/// 裏の調べもの（輪が回る）。輪は 13px・太さ 2px で、上の 1 点の色つきの印が回る。
fn bg_spin() -> impl IntoElement {
    div().relative().flex_none().size(px(13.0)).rounded(px(6.5)).border_2().border_color(ca(0xffffff45)).child(
        div().absolute().left(px(2.5)).top(px(-2.0)).w(px(4.0)).h(px(4.0)).rounded(px(2.0)).bg(c(0x8ee0e2)).with_animation(
            "ab-bg-spin",
            Animation::new(Duration::from_millis(900)).repeat(),
            |dot, t| {
                let a = t * std::f32::consts::TAU;
                // 輪の中心（6.5）から縁の中央（半径 4.5）。左上 = 中心 − 印の半分(2) − 縁の太さ(2)
                dot.left(px(6.5 + 4.5 * a.sin() - 2.0 - 2.0)).top(px(6.5 - 4.5 * a.cos() - 2.0 - 2.0))
            },
        ),
    )
}

fn bg_task(b: &BgBadge, mk: MakeClick) -> AnyElement {
    let el = squeeze(ctl())
        .gap(px(9.0))
        .bg(ca(0xffffff1c))
        .border_color(ca(0xffffff3d))
        .text_color(c(0xeaf7fa))
        .child(bg_spin())
        .child(two_lines(&b.title, &b.sub, 11.5, 10.0, c(0xb9dde5), 230.0));
    act(el, "ab-bg-task", AppbarEvent::BackgroundTask, mk)
}

fn alert_badge(a: &AlertBadge, mk: MakeClick) -> AnyElement {
    let (bg, line) = a.tone.colors();
    let icon = keep(div())
        .size(px(19.0))
        .rounded(px(9.5))
        .bg(ca(0xffffff2e))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(12.0))
        .font_weight(FontWeight::BLACK)
        .text_color(c(0xffffff))
        .child("!");
    let bgc = if bg > 0xffffff { ca(bg) } else { c(bg) };
    let linec = if line > 0xffffff { ca(line) } else { c(line) };
    let el = squeeze(ctl()).gap(px(9.0)).bg(bgc).border_color(linec).text_color(c(0xffffff)).child(icon).child(two_lines(
        &a.title,
        &a.sub,
        11.5,
        10.0,
        ca(0xffffffd9),
        220.0,
    ));
    act(el, "ab-alerts", AppbarEvent::Alerts, mk)
}

fn exit_split(mode: ExitMode, mk: MakeClick) -> AnyElement {
    let base = || ctl().bg(ca(0xffffff0a)).border_color(ca(0xffffff24)).text_color(c(0xcfe0e7));
    let exit = base()
        .relative()
        .rounded_l(px(8.0))
        .rounded_r(px(0.0))
        .border_r_0()
        .px(px(13.0))
        .child(power_icon(c(0xcfe0e7)))
        .child(sh(mode.label()))
        .child(div().absolute().top(px(7.0)).bottom(px(7.0)).right(px(0.0)).w(px(1.0)).bg(ca(0xffffff2e)));
    let more = base().rounded_l(px(0.0)).rounded_r(px(8.0)).px(px(7.0)).child(chevron_down(12.0, c(0xcfe0e7)));
    keep(div())
        .flex()
        .items_stretch()
        .ml(px(2.0))
        .child(act(exit, "ab-exit", AppbarEvent::Exit, mk))
        .child(act(more, "ab-exit-more", AppbarEvent::ExitMenu, mk))
        .into_any_element()
}

/// アプリバー（高さ 46・左右の余白 16・隙間 12）。
pub fn bar(m: &Appbar, mk: MakeClick) -> Div {
    let mut tools = squeeze(div()).flex().items_center().gap(px(8.0)).ml_auto();
    if m.pause.is_on(&m.now) {
        tools = tools.child(pause_chip(m, mk));
    } else if m.pause.quick_visible(&m.now) {
        let q = ctl().bg(ca(0xffffff14)).border_color(ca(0xffffff33)).child(pause_icon(14.0, c(0xeaf4f7))).child("自動実行を1時間止める");
        tools = tools.child(act(q, "ab-pause-quick", AppbarEvent::PauseHour, mk));
    }
    tools = tools.child(runtime(m, mk));
    if let Some(b) = &m.bg {
        tools = tools.child(bg_task(b, mk));
    }
    if let Some(a) = &m.alert {
        tools = tools.child(alert_badge(a, mk));
    }
    tools = tools.child(act(ctl().bg(c(0x14a89f)).text_color(c(0xffffff)).child("全件実行"), "ab-run-all", AppbarEvent::RunAll, mk));
    tools = tools.child(exit_split(m.exit_mode, mk));
    keep(div())
        .flex()
        .items_center()
        .gap(px(12.0))
        .w_full()
        .h(px(parts::APPBAR_H))
        .px(px(16.0))
        .bg(linear_gradient(115.0, linear_color_stop(c(0x153247), 0.0), linear_color_stop(c(0x1e6079), 1.0)))
        .text_color(c(0xffffff))
        .child(brand(m, mk))
        .child(nav(&m.active, mk))
        .child(tools)
}

// ---- 窓の中の画面 -------------------------------------------------------------------------------------------------

pub struct AppbarView {
    pub model: Appbar,
}

impl EventEmitter<AppbarEvent> for AppbarView {}

impl AppbarView {
    pub fn new(model: Appbar) -> Self {
        AppbarView { model }
    }

    /// 一時停止の答えを受けて、札を替える（Web の `setSchedPause`）。待機中の下の字（「手動の実行だけ」）は、次の読み直し（`reload`）で替わる。
    pub fn set_pause(&mut self, pause: Pause, cx: &mut Context<Self>) {
        self.model.pause = pause;
        cx.notify();
    }

    /// いまの状態（窓の外枠が、再開の時刻を決めるときに読む）。
    pub fn model(&self) -> &Appbar {
        &self.model
    }
}

impl Render for AppbarView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.model.compact = window.viewport_size().width <= px(COMPACT_MAX_WIDTH);
        let me = cx.entity();
        let mk = move |ev: AppbarEvent| -> OnClick {
            let me = me.clone();
            Box::new(move |_, _, cx| me.update(cx, |_, cx| cx.emit(ev.clone())))
        };
        div().size_full().bg(c(theme::BACKGROUND)).font_family(theme::font_family()).child(bar(&self.model, Some(&mk)))
    }
}

// ---- 場面 ------------------------------------------------------------------------------------------------------------

fn paused_model() -> Appbar {
    let mut m = Appbar::idle("2.169.0", "jobs");
    m.runtime = Runtime::from_status(&serde_json::json!({"running": false, "step": "idle", "last_finished_at": "12-13 09:30"}), true);
    m.pause = Pause::parse(
        &serde_json::json!({"paused": true, "until": "2026-12-13T11:00:00", "since": "2026-12-13T09:55:00", "jobs": 3, "rules": 5}),
    );
    m.bg = BgBadge::parse(&serde_json::json!({"tasks": [{"title": "RNE調査", "rne": "受注残.RNE", "percent": 42, "elapsed": 75}]}));
    m.alert = AlertBadge::parse(
        &serde_json::json!({"count": 2, "worst": "error", "alerts": [{"kind": "error", "title": "設備単位実績の抽出に失敗", "jobs": ["設備単位実績"]}], "retries": []}),
    );
    m
}

fn idle_model() -> Appbar {
    let mut m = Appbar::idle("2.169.0", "calendar");
    m.runtime = Runtime::from_status(&serde_json::json!({"running": false, "step": "idle", "last_finished_at": "12-13 09:30"}), false);
    m.pause = Pause::parse(&serde_json::json!({"paused": false, "jobs": 0, "rules": 5}));
    m
}

fn running_model() -> Appbar {
    let mut m = Appbar::idle("2.169.0", "logs");
    m.runtime = Runtime::from_status(&serde_json::json!({"running": true, "step": "save", "step_label": "問い合わせ実行 2/4件目"}), false);
    m.pause = Pause::parse(&serde_json::json!({"paused": false, "jobs": 0, "rules": 5}));
    m.alert = AlertBadge::parse(
        &serde_json::json!({"count": 1, "worst": "warn", "alerts": [{"kind": "warn", "title": "在庫一覧: 列が足りません", "jobs": []}], "retries": []}),
    );
    m.update_off = true;
    m.exit_mode = ExitMode::Tray;
    m
}

fn view(m: Appbar, cx: &mut App) -> AnyView {
    cx.new(|_| AppbarView::new(m)).into()
}

fn build_paused(_: &mut Window, cx: &mut App) -> AnyView {
    view(paused_model(), cx)
}

fn build_idle(_: &mut Window, cx: &mut App) -> AnyView {
    view(idle_model(), cx)
}

fn build_running(_: &mut Window, cx: &mut App) -> AnyView {
    view(running_model(), cx)
}

pub fn scenes() -> Vec<Scene> {
    vec![
        Scene { name: "appbar", build: build_paused },
        Scene { name: "appbar-idle", build: build_idle },
        Scene { name: "appbar-running", build: build_running },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn now() -> Local {
        Local::parse("2026-12-13T10:00:00").unwrap()
    }

    #[test]
    fn local_time_adds_seconds_across_day_month_and_year() {
        let l = |t: &str| Local::parse(t).unwrap();
        assert_eq!(l("2026-12-13T10:00:00").plus_seconds(3600).iso(), "2026-12-13T11:00");
        assert_eq!(l("2026-12-13T23:30:00").plus_seconds(3600).iso(), "2026-12-14T00:30");
        assert_eq!(l("2026-12-31T23:30:00").plus_seconds(3600).iso(), "2027-01-01T00:30");
        assert_eq!(l("2028-02-28T23:59:30").plus_seconds(60).iso(), "2028-02-29T00:00", "うるう日");
        assert_eq!(l("2026-12-13T10:05:00").hhmm(), "10:05");
        assert_eq!(l("2026-12-13T10:00:00").plus_seconds(-3600).iso(), "2026-12-13T09:00");
    }

    #[test]
    fn pause_hour_extends_from_the_later_of_now_and_the_resume_time() {
        let n = now();
        // 止めていない: いまから 1 時間
        assert_eq!(pause_hour_until(&Pause::default(), &n).iso(), "2026-12-13T11:00");
        // 止めていて再開が先: その時刻から 1 時間延ばす
        let on = Pause::parse(&json!({"paused": true, "until": "2026-12-13T10:30"}));
        assert_eq!(pause_hour_until(&on, &n).iso(), "2026-12-13T11:30");
        // 再開の時刻が過ぎている: いまから
        let past = Pause::parse(&json!({"paused": true, "until": "2026-12-13T09:00"}));
        assert_eq!(pause_hour_until(&past, &n).iso(), "2026-12-13T11:00");
        // 手で再開するまで（時刻なし）: いまから
        let manual = Pause::parse(&json!({"paused": true}));
        assert_eq!(pause_hour_until(&manual, &n).iso(), "2026-12-13T11:00");
        // 止めていないのに時刻が残っている: いまから
        let off = Pause::parse(&json!({"paused": false, "until": "2026-12-13T10:30"}));
        assert_eq!(pause_hour_until(&off, &n).iso(), "2026-12-13T11:00");
    }

    #[test]
    fn runtime_follows_the_web() {
        let idle = Runtime::from_status(&json!({"running": false, "step": "idle", "last_finished_at": "12-13 09:30"}), false);
        assert_eq!((idle.label.as_str(), idle.sub.as_str(), idle.dot), ("待機中", "12-13 09:30", Dot::Idle));
        let empty = Runtime::from_status(&json!({}), false);
        assert_eq!((empty.label.as_str(), empty.sub.as_str()), ("待機中", "実行待ち"));
        let paused = Runtime::from_status(&json!({"running": false, "last_finished_at": "x"}), true);
        assert_eq!(paused.sub, "手動の実行だけ");
        let run = Runtime::from_status(&json!({"running": true, "step_label": "API初期化"}), true);
        assert_eq!((run.label.as_str(), run.sub.as_str(), run.dot), ("処理中", "API初期化", Dot::Running));
        assert_eq!(Runtime::from_status(&json!({"step": "error"}), false).label, "処理失敗");
        assert_eq!(Runtime::from_status(&json!({"step": "cancelled"}), false).dot, Dot::Cancelled);
        assert_eq!(Runtime::connect_error().label, "接続エラー");
    }

    #[test]
    fn next_run_label_follows_the_web() {
        let n = now();
        assert_eq!(Local::parse("2026-12-13T18:05").unwrap().label(&n), "本日 18:05");
        assert_eq!(Local::parse("2026-12-14T06:00").unwrap().label(&n), "明日 06:00");
        // 2026-12-15 は火曜
        assert_eq!(Local::parse("2026-12-15T07:30").unwrap().label(&n), "12/15(火) 07:30");
        assert_eq!(Local::parse("2026-12-31T23:59").unwrap().label(&Local::parse("2026-12-31T08:00").unwrap()), "本日 23:59");
        // 月をまたぐ「明日」
        assert_eq!(Local::parse("2027-01-01T00:10").unwrap().label(&Local::parse("2026-12-31T23:00").unwrap()), "明日 00:10");
        assert!(Local::parse("").is_none() && Local::parse("2026-13-01T00:00").is_none() && Local::parse("x").is_none());
    }

    #[test]
    fn pause_text_follows_the_web() {
        let p = Pause::parse(&json!({"paused": true, "until": "2026-12-13T11:00:00", "rules": 5, "jobs": 3}));
        assert!(p.is_on(&now()));
        assert_eq!(p.when(&now()), ("11:00 に再開".to_string(), Some("（残り 60分）".to_string())));
        // 90 分より先は残りを添えない
        let far = Pause::parse(&json!({"paused": true, "until": "2026-12-13T18:00:00"}));
        assert_eq!(far.when(&now()), ("18:00 に再開".to_string(), None));
        // ちょうど 90 分は添える。1 秒でも超えれば添えない
        let edge = Pause::parse(&json!({"paused": true, "until": "2026-12-13T11:30:00"}));
        assert_eq!(edge.when(&now()).1.as_deref(), Some("（残り 90分）"));
        let over = Pause::parse(&json!({"paused": true, "until": "2026-12-13T11:30:01"}));
        assert_eq!(over.when(&now()).1, None);
        // 残りは切り上げ、最低 1 分
        let soon = Pause::parse(&json!({"paused": true, "until": "2026-12-13T10:00:20"}));
        assert_eq!(soon.when(&now()).1.as_deref(), Some("（残り 1分）"));
        // 明日の時刻には「明日」を残す
        let tomorrow = Pause::parse(&json!({"paused": true, "until": "2026-12-14T06:00:00"}));
        assert_eq!(tomorrow.when(&now()).0, "明日 06:00 に再開");
        // 手で再開するまで
        let manual = Pause::parse(&json!({"paused": true}));
        assert_eq!(manual.when(&now()), ("手で再開するまで".to_string(), None));
        assert!(manual.is_on(&now()));
        // 再開の時刻が来ていれば、止めていない扱い
        let done = Pause::parse(&json!({"paused": true, "until": "2026-12-13T09:59:00", "rules": 2}));
        assert!(!done.is_on(&now()) && done.quick_visible(&now()));
        // 止めておらず、ルールが無ければ出さない
        assert!(!Pause::default().quick_visible(&now()));
        assert!(Pause::parse(&json!({"rules": 1})).quick_visible(&now()));
    }

    #[test]
    fn alert_badge_follows_the_web() {
        assert_eq!(AlertBadge::parse(&json!({})), None);
        assert_eq!(AlertBadge::parse(&json!({"count": 0, "retries": []})), None);
        let a = AlertBadge::parse(&json!({"count": 2, "worst": "error", "alerts": [{"jobs": ["A", "B"], "title": "t"}], "retries": []}))
            .unwrap();
        assert_eq!((a.title.as_str(), a.sub.as_str(), a.tone), ("要対応 2件", "A・B", AlertTone::Error));
        let w = AlertBadge::parse(&json!({"count": 1, "worst": "warn", "alerts": [{"jobs": [], "title": "題"}], "retries": []})).unwrap();
        assert_eq!((w.title.as_str(), w.sub.as_str(), w.tone), ("注意 1件", "題", AlertTone::Warn));
        let r = AlertBadge::parse(&json!({"count": 0, "retries": [{}, {}], "alerts": []})).unwrap();
        assert_eq!((r.title.as_str(), r.sub.as_str(), r.tone), ("取り直し待ち", "2件が取り直し待ち", AlertTone::Info));
        let u = AlertBadge::parse(&json!({"count": 1, "worst": "update", "alerts": [{"title": "x"}], "retries": []})).unwrap();
        assert_eq!(u.title, "新しい版 1件");
        // 対象の名前は 40 字まで
        let long: String = "あ".repeat(50);
        let l = AlertBadge::parse(&json!({"count": 1, "worst": "error", "alerts": [{"jobs": [long]}], "retries": []})).unwrap();
        assert_eq!(l.sub.chars().count(), 40);
    }

    #[test]
    fn bg_badge_and_seconds_follow_the_web() {
        assert_eq!(BgBadge::parse(&json!({"tasks": []})), None);
        let b =
            BgBadge::parse(&json!({"tasks": [{"title": "RNE調査", "rne": "受注残.RNE", "percent": 41.5, "elapsed": 75}, {"title": "x"}]}))
                .unwrap();
        assert_eq!((b.title.as_str(), b.sub.as_str()), ("RNE調査 ほか1件", "受注残.RNE / 42% / 経過 1分15秒"));
        let n = BgBadge::parse(&json!({"tasks": [{"title": "T"}]})).unwrap();
        assert_eq!(n.sub, "対象不明 / 0% / 経過 ");
        assert_eq!(fmt_seconds(0.0), "");
        assert_eq!(fmt_seconds(5.25), "5.3秒");
        assert_eq!(fmt_seconds(60.0), "1分00秒");
        assert_eq!(fmt_seconds(119.6), "1分60秒"); // JS も同じ（Math.round で 60 になる）
    }

    #[test]
    fn the_tray_mode_has_its_own_label() {
        assert_eq!(ExitMode::Quit.label(), "終了");
        assert_eq!(ExitMode::Tray.label(), "タスクバーへ");
    }
}
