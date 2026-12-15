//! カレンダーの面（Web の `#calendar`。static/app.js の `openCalendar`・`loadCalendar`・`renderCalendar` を写す）。
//!
//! 月の予定（時刻指定・一定間隔）と実績（完了・中断・失敗）を、日の枠に並べる。読み取り（model）は GPUI なしで試験する（`Month`）。
//!
//! 動くもの: 前の月・次の月・今日・「予定と実績／予定のみ／実績のみ」・対象の絞り込み（月は `/api/calendar?year=&month=` を中身から読み直す）・
//! 日の枠を押して開く日の詳細（予定・実績・実績の削除・単発の追加。取り消せない操作は確かめてから）・自動実行を止めている印と凡例（`Clock`）。
//! 見た目だけのもの: 予定の札を押して開く編集（日の詳細の「編集」から窓へ知らせる）、止めている札の斜線（GPUI に斜線の塗りが無いので、薄い紫の地と取り消し線で写す）。

use crate::backend::Backend;
use crate::parts::{self, keep, mono_font, select_box, sh, squeeze, tool_button, Kind};
use crate::scene::Scene;
use crate::screens::appbar::{Local, Pause};
use crate::theme::{self, c, size};
use gpui::{div, prelude::*, px, AnyView, App, Context, FontWeight, IntoElement, Render, Window};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq)]
pub struct Sched {
    pub date: String,
    pub time: String,
    pub job_id: String,
    pub job_name: String,
    pub rule_name: String,
    pub rule_type: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Exec {
    pub id: Option<i64>,
    pub date: String,
    pub time: String,
    pub job_id: String,
    pub job_name: String,
    pub status: String,
    pub trigger: String,
    pub rows: Option<i64>,
    pub cols: Option<i64>,
}

/// 一定間隔の定期実行 1 つ（対象・ルール）。
#[derive(Clone, Debug, PartialEq)]
pub struct IntervalItem {
    pub job_id: String,
    pub job_name: String,
    pub rule_name: String,
    pub minutes: i64,
    pub count: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct IntervalDay {
    pub date: String,
    /// その日に出てくる（対象・ルール）。「定期 N件」の N はこの数
    pub items: Vec<IntervalItem>,
}

/// `/api/calendar` の答え 1 か月分。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Month {
    pub year: i32,
    pub month: u32,
    pub today: String,
    pub scheduled: Vec<Sched>,
    pub interval: Vec<IntervalDay>,
    pub executed: Vec<Exec>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Both,
    Scheduled,
    Executed,
}

fn s(v: &Value, k: &str) -> String {
    v[k].as_str().map(str::to_string).unwrap_or_default()
}

impl Month {
    pub fn parse(v: &Value) -> Month {
        let list = |k: &str| v[k].as_array().cloned().unwrap_or_default();
        Month {
            year: v["year"].as_i64().unwrap_or(0) as i32,
            month: v["month"].as_u64().unwrap_or(0) as u32,
            today: s(v, "today"),
            scheduled: list("scheduled")
                .iter()
                .map(|x| Sched {
                    date: s(x, "date"),
                    time: s(x, "time"),
                    job_id: s(x, "job_id"),
                    job_name: s(x, "job_name"),
                    rule_name: s(x, "rule_name"),
                    rule_type: s(x, "rule_type"),
                })
                .collect(),
            interval: list("interval")
                .iter()
                .map(|d| IntervalDay {
                    date: s(d, "date"),
                    items: d["items"]
                        .as_array()
                        .map(|a| {
                            a.iter()
                                .map(|it| IntervalItem {
                                    job_id: s(it, "job_id"),
                                    job_name: s(it, "job_name"),
                                    rule_name: s(it, "rule_name"),
                                    minutes: it["minutes"].as_i64().unwrap_or(0),
                                    count: it["count"].as_i64().unwrap_or(0),
                                })
                                .collect()
                        })
                        .unwrap_or_default(),
                })
                .collect(),
            executed: list("executed")
                .iter()
                .map(|x| Exec {
                    id: x["id"].as_i64(),
                    date: s(x, "date"),
                    time: s(x, "time"),
                    job_id: s(x, "job_id"),
                    job_name: s(x, "job_name"),
                    status: s(x, "status"),
                    trigger: s(x, "trigger"),
                    rows: x["rows"].as_i64(),
                    cols: x["cols"].as_i64(),
                })
                .collect(),
        }
    }

    /// 日付 `YYYY-MM-DD`。
    pub fn iso(&self, day: u32) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, day)
    }

    pub fn days_in_month(&self) -> u32 {
        let (y, m) = (self.year, self.month);
        match m {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            _ if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 => 29,
            _ => 28,
        }
    }

    /// その月の 1 日の曜日（日曜 = 0。JS の `new Date(y,m-1,1).getDay()`）。
    pub fn first_weekday(&self) -> u32 {
        let (y, m) = (i64::from(self.year), i64::from(self.month));
        let y2 = if m <= 2 { y - 1 } else { y };
        let era = y2.div_euclid(400);
        let yoe = y2 - era * 400;
        let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        let days = era * 146_097 + doe - 719_468;
        (days + 4).rem_euclid(7) as u32
    }

    /// 週の数（先頭の空き + 日数を 7 で切り上げ）。
    pub fn weeks(&self) -> u32 {
        (self.first_weekday() + self.days_in_month()).div_ceil(7)
    }

    fn keep_job(job: &Option<String>, id: &str) -> bool {
        job.as_deref().is_none_or(|j| j == id)
    }

    /// `renderCalendar` の上の要約（「この月: 予定 N件（うち N件は止めている） / 定期(間隔) あり / 実績 完了 N・失敗 N」）。
    pub fn summary(&self, job: &Option<String>, clock: &Clock) -> Vec<Seg> {
        let sched: Vec<&Sched> = self.scheduled.iter().filter(|x| Self::keep_job(job, &x.job_id)).collect();
        let interval = self.interval.iter().any(|d| d.items.iter().any(|it| Self::keep_job(job, &it.job_id)));
        let ok = self.executed.iter().filter(|x| Self::keep_job(job, &x.job_id) && x.status == "ok").count();
        let ng = self.executed.iter().filter(|x| Self::keep_job(job, &x.job_id) && x.status == "failed").count();
        let off = sched.iter().filter(|x| clock.paused(&x.date, &x.time)).count();
        let mut v = vec![Seg::Text("この月: 予定 ".into()), Seg::Num(sched.len().to_string()), Seg::Text("件".into())];
        if off > 0 {
            v.extend([Seg::Text("（うち ".into()), Seg::Off(off.to_string()), Seg::Text("件は止めている）".into())]);
        }
        v.extend([
            Seg::Text(" / 定期(間隔) ".into()),
            Seg::Num((if interval { "あり" } else { "なし" }).into()),
            Seg::Text(" / 実績 完了 ".into()),
            Seg::Num(ok.to_string()),
            Seg::Text("・失敗 ".into()),
            Seg::Num(ng.to_string()),
        ]);
        v
    }

    /// 1 日の枠に並べる物。`show`＝予定の札を並べる数（高さの足りない画面では 3、それ以外は 4）。
    pub fn day(&self, day: u32, view: View, job: &Option<String>, show: usize, clock: &Clock) -> DayCell {
        let iso = self.iso(day);
        let mut ev = Vec::new();
        let mut more = Vec::new();
        let mut more_paused = 0;
        if view != View::Executed {
            let sched: Vec<&Sched> = self.scheduled.iter().filter(|x| x.date == iso && Self::keep_job(job, &x.job_id)).collect();
            for x in sched.iter().take(show) {
                ev.push(Chip {
                    kind: ChipKind::Sched,
                    text: format!("{} {}", x.time, x.job_name),
                    paused: clock.paused(&iso, &x.time),
                    job: Some(x.job_id.clone()),
                });
            }
            let n = self
                .interval
                .iter()
                .filter(|d| d.date == iso)
                .flat_map(|d| d.items.iter())
                .filter(|it| Self::keep_job(job, &it.job_id))
                .count();
            if self.interval.iter().any(|d| d.date == iso) && n > 0 {
                ev.push(Chip { kind: ChipKind::Interval, text: format!("定期 {n}件"), paused: clock.paused(&iso, ""), job: None });
            }
            if sched.len() > show {
                more.push(format!("予定＋{}件", sched.len() - show));
                more_paused = sched.iter().skip(show).filter(|x| clock.paused(&iso, &x.time)).count();
            }
        }
        if view != View::Scheduled {
            let exec: Vec<&Exec> = self.executed.iter().filter(|x| x.date == iso && Self::keep_job(job, &x.job_id)).collect();
            for x in exec.iter().take(3) {
                let kind = match x.status.as_str() {
                    "ok" => ChipKind::Ok,
                    "failed" => ChipKind::Ng,
                    _ => ChipKind::Warn,
                };
                ev.push(Chip { kind, text: format!("{} {}", x.time, x.job_name), paused: false, job: None });
            }
            if exec.len() > 3 {
                more.push(format!("実績＋{}件", exec.len() - 3));
            }
        }
        DayCell {
            day,
            iso,
            today: self.today == self.iso(day),
            weekday: (self.first_weekday() + day - 1) % 7,
            chips: ev,
            more,
            more_paused,
        }
    }

    /// 日の詳細（`openCalDay`）。予定は時刻順、実績も時刻順。
    pub fn detail(&self, iso: &str, job: &Option<String>) -> Detail {
        let mut sched: Vec<Sched> = self.scheduled.iter().filter(|x| x.date == iso && Self::keep_job(job, &x.job_id)).cloned().collect();
        sched.sort_by(|a, b| a.time.cmp(&b.time));
        let ints: Vec<IntervalItem> = self
            .interval
            .iter()
            .filter(|d| d.date == iso)
            .flat_map(|d| d.items.iter())
            .filter(|it| Self::keep_job(job, &it.job_id))
            .cloned()
            .collect();
        let mut exec: Vec<Exec> = self.executed.iter().filter(|x| x.date == iso && Self::keep_job(job, &x.job_id)).cloned().collect();
        exec.sort_by(|a, b| a.time.cmp(&b.time));
        Detail { iso: iso.to_string(), sched, ints, exec }
    }
}

/// 要約の 1 片。`Num` は太字・青、`Off` は止めている数（紫）。
#[derive(Clone, Debug, PartialEq)]
pub enum Seg {
    Text(String),
    Num(String),
    Off(String),
}

/// 自動実行を止めているか（`calPaused`・`pauseSkips`）。止める設定と、この PC のいまの時刻から決める。
#[derive(Clone, Debug, Default)]
pub struct Clock {
    pub pause: Pause,
    pub now: Option<Local>,
}

impl Clock {
    /// 止めるなら、その時刻（秒）の予定を実行しないか（`pauseSkips`。`until` が無ければ手で再開するまで）。
    fn skips(&self, t: i64) -> bool {
        if self.pause.until.is_empty() {
            return true;
        }
        Local::parse(&self.pause.until).is_some_and(|u| t < u.seconds())
    }

    /// その日（`iso`）の時刻 `tm` の予定が、止めているため実行されないか。時刻が無い物（定期）は、その日のうちに止まる時間があれば止まる。
    pub fn paused(&self, iso: &str, tm: &str) -> bool {
        let Some(now) = self.now.map(|n| n.seconds()).filter(|_| self.pause.paused) else { return false };
        if !tm.is_empty() {
            return Local::parse(&format!("{iso}T{tm}")).is_some_and(|t| t.seconds() >= now && self.skips(t.seconds()));
        }
        let Some(day) = Local::parse(&format!("{iso}T00:00")).map(|d| d.seconds()) else { return false };
        day + 86_400 > now && self.skips(day.max(now))
    }

    /// 凡例に「止めている」を出すか（`paintSchedPause` の `on`）。
    pub fn on(&self) -> bool {
        self.now.is_some_and(|n| self.pause.is_on(&n))
    }
}

/// 日の詳細に出す物。
#[derive(Clone, Debug, PartialEq)]
pub struct Detail {
    pub iso: String,
    pub sched: Vec<Sched>,
    pub ints: Vec<IntervalItem>,
    pub exec: Vec<Exec>,
}

/// `typeName`（ルールの種類の言い方。知らない種類はそのまま）。
pub fn type_name(t: &str) -> String {
    match t {
        "daily" => "毎日",
        "weekdays" => "曜日指定",
        "monthly" => "月日指定",
        "interval" => "一定間隔",
        "specific_dates" => "特定日",
        other => other,
    }
    .to_string()
}

/// 実績の状態の言い方（`openCalDay`）。
pub fn status_word(s: &str) -> String {
    match s {
        "ok" => "完了",
        "failed" => "失敗",
        "cancelled" => "中断",
        other => other,
    }
    .to_string()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChipKind {
    Sched,
    Interval,
    Ok,
    Ng,
    Warn,
}

impl ChipKind {
    /// (地, 字)
    fn colors(self) -> (u32, u32) {
        match self {
            ChipKind::Sched => (0xe2f3f5, 0x0a6c86),
            ChipKind::Interval => (0xe9ecf9, 0x3a4d9c),
            ChipKind::Ok => (0xe2f4ec, 0x0a7a54),
            ChipKind::Ng => (0xfbe4e1, 0xa5372c),
            ChipKind::Warn => (0xf6ecd7, 0x8a5f18),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Chip {
    pub kind: ChipKind,
    pub text: String,
    /// 自動実行を止めているため、実行されない予定
    pub paused: bool,
    /// 押すと編集の窓（予定の頁）を開く対象の id（予定の札だけ。Web の `.cal-ev.ev-sched[data-jobid]`）
    pub job: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DayCell {
    pub day: u32,
    pub iso: String,
    pub today: bool,
    /// 日曜 = 0
    pub weekday: u32,
    pub chips: Vec<Chip>,
    pub more: Vec<String>,
    /// 「予定＋N件」のうち、止めているため実行されない件数
    pub more_paused: usize,
}

/// 前の月・次の月（`calYM`）。
pub fn step_month(y: i32, m: u32, delta: i32) -> (i32, u32) {
    let idx = y * 12 + (m as i32 - 1) + delta;
    (idx.div_euclid(12), (idx.rem_euclid(12) + 1) as u32)
}

/// 日の詳細のボタンを押したときの動き（窓の状態を直し、窓へ知らせる）。
type DayAct = Box<dyn Fn(&mut CalendarView, &mut Context<CalendarView>)>;

/// 開いている小窓。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CalPop {
    /// 上の「対象」の選び
    Job,
}

/// 取り消せない操作（確かめてから行う）。
#[derive(Clone, Debug, PartialEq)]
pub enum CalAction {
    /// 実績 1 件
    DeleteRecord(i64),
    /// その日の実績を全部（絞り込み中の対象だけ）
    ClearDay(String),
}

/// 窓へ知らせる押された物（窓が受けて、編集の窓を開く・実行を始める）。
#[derive(Clone, Debug, PartialEq)]
pub enum CalendarEvent {
    /// 日の詳細の「編集」。対象の編集の窓を、予定の頁で開く
    EditJob(String),
    /// 日の詳細の「今すぐ」
    RunJob(String),
}

impl gpui::EventEmitter<CalendarEvent> for CalendarView {}

pub struct CalendarView {
    month: Month,
    view: View,
    job: Option<String>,
    /// 対象の選びに出す（id, 名前）
    jobs: Vec<(String, String)>,
    clock: Clock,
    bar: parts::VBar,
    day_bar: parts::VBar,
    backend: Option<std::sync::Arc<Backend>>,
    /// 日の詳細を開いている日（`YYYY-MM-DD`）
    open_day: Option<String>,
    pop: Option<CalPop>,
    confirm: Option<CalAction>,
    notice: Option<String>,
    /// 単発の追加: 選んだ対象・時刻の入力欄・対象の一覧を開いているか
    quick_job: Option<String>,
    quick_time: Option<gpui::Entity<gpui_component::input::InputState>>,
    quick_pick: bool,
}

impl CalendarView {
    pub fn new(month: Month) -> Self {
        CalendarView {
            month,
            view: View::Both,
            job: None,
            jobs: vec![],
            clock: Clock::default(),
            bar: parts::VBar::new(),
            day_bar: parts::VBar::new(),
            backend: None,
            open_day: None,
            pop: None,
            confirm: None,
            notice: None,
            quick_job: None,
            quick_time: None,
            quick_pick: false,
        }
    }

    /// 中身から月を読み直せるようにする（無ければ、月の移動は何もしない）。
    pub fn with_backend(mut self, b: std::sync::Arc<Backend>) -> Self {
        self.backend = Some(b);
        self
    }

    /// 対象の一覧（`cfg.jobs`）。対象の選びと、日の詳細の単発の追加に使う。
    pub fn with_jobs(mut self, jobs: Vec<(String, String)>) -> Self {
        self.quick_job = jobs.first().map(|(id, _)| id.clone());
        self.jobs = jobs;
        self
    }

    /// 自動実行の一時停止と、この PC のいまの時刻（止めている印に使う）。
    pub fn with_clock(mut self, clock: Clock) -> Self {
        self.clock = clock;
        self
    }

    /// 単発の追加の時刻の入力欄を作る（日本語入力に対応した部品。窓が要る）。
    pub fn init_inputs(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>) {
        use gpui_component::input::InputState;
        let st = cx.new(|cx| InputState::new(window, cx).placeholder("06:00"));
        st.update(cx, |st, cx| st.set_value("06:00".to_string(), window, cx));
        self.quick_time = Some(st);
    }

    fn job_label(&self) -> String {
        match &self.job {
            None => "対象: すべて".into(),
            Some(id) => self.jobs.iter().find(|(j, _)| j == id).map_or_else(|| "対象: すべて".into(), |(_, n)| n.clone()),
        }
    }

    fn goto(&mut self, y: i32, m: u32) {
        let Some(b) = &self.backend else { return };
        if let Ok(v) = b.get(&format!("/api/calendar?year={y}&month={m}")) {
            self.month = Month::parse(&v);
        }
    }

    fn reload(&mut self) {
        self.goto(self.month.year, self.month.month);
    }

    fn move_month(&mut self, delta: i32) {
        let (y, m) = step_month(self.month.year, self.month.month, delta);
        self.goto(y, m);
    }

    fn go_today(&mut self) {
        let t = self.month.today.clone();
        if let (Some(y), Some(m)) = (t.get(..4).and_then(|x| x.parse().ok()), t.get(5..7).and_then(|x| x.parse().ok())) {
            self.goto(y, m);
        }
    }

    /// 日の枠を押したとき（`openCalDay`）。
    pub fn open(&mut self, iso: &str) {
        self.pop = None;
        self.notice = None;
        self.quick_pick = false;
        self.open_day = Some(iso.to_string());
    }

    /// 取り消せない操作の確かめを出す。
    pub fn ask(&mut self, a: CalAction) {
        self.confirm = Some(a);
    }

    /// 確かめの文（Web の `confirm()` と同じ）。
    fn confirm_text(&self) -> Option<String> {
        Some(match self.confirm.as_ref()? {
            CalAction::DeleteRecord(_) => "この実施記録を削除しますか？（この操作は元に戻せません）".to_string(),
            CalAction::ClearDay(iso) => {
                let n = self.month.detail(iso, &self.job).exec.len();
                format!("{} の実績 {n}件を削除しますか？（この操作は元に戻せません）", iso.replace('-', "/"))
            }
        })
    }

    /// 確かめを通った削除を行い、月を読み直す（`ci-del`・`ci-clear-day`）。
    pub fn run_confirmed(&mut self) {
        let Some(action) = self.confirm.take() else { return };
        let Some(b) = self.backend.clone() else { return };
        let body = match &action {
            CalAction::DeleteRecord(id) => serde_json::json!({ "ids": [id] }),
            CalAction::ClearDay(iso) => serde_json::json!({ "date": iso, "job_id": self.job.clone().unwrap_or_else(|| "all".into()) }),
        };
        let reply = b.post("/api/run-history/delete", &body);
        self.notice = Some(match (&reply, &action) {
            (Ok(v), CalAction::DeleteRecord(_)) if v["error"].is_null() => "実施記録を削除しました".to_string(),
            (Ok(v), CalAction::ClearDay(_)) if v["error"].is_null() => {
                format!("{}件の実績を削除しました", v["removed"].as_u64().unwrap_or(0))
            }
            (Ok(v), _) => v["error"].as_str().unwrap_or("削除できませんでした").to_string(),
            (Err(_), _) => "削除できませんでした".to_string(),
        });
        self.reload();
    }

    /// 単発の自動実行を、開いている日に足す（`cal-quick-add`）。
    pub fn quick_add(&mut self, time: &str) {
        let (Some(b), Some(iso), Some(job)) = (self.backend.clone(), self.open_day.clone(), self.quick_job.clone()) else {
            self.notice = Some("対象と日付を確認してください".into());
            return;
        };
        let t = time.trim();
        let ok = t.len() == 5 && t.as_bytes()[2] == b':' && t.chars().filter(char::is_ascii_digit).count() == 4;
        if !ok {
            self.notice = Some("時刻は 06:00 のように入れてください".into());
            return;
        }
        let reply = b.post("/api/schedule/quick-add", &serde_json::json!({ "job_id": job, "date": iso, "time": t }));
        self.notice = Some(match reply {
            Ok(v) if v["error"].is_null() => {
                self.open_day = None;
                format!("{iso} の単発実行を追加しました")
            }
            Ok(v) => v["error"].as_str().unwrap_or("追加できませんでした").to_string(),
            Err(_) => "追加できませんでした".to_string(),
        });
        self.reload();
    }
}

fn legend_item(label: &str, color: u32) -> gpui::Div {
    keep(div()).flex().items_center().gap(px(5.0)).child(div().size(px(11.0)).rounded(px(3.0)).bg(c(color))).child(sh(label))
}

fn group_tag(label: &str, fg: u32, bg: u32, line: u32) -> gpui::Div {
    keep(div())
        .px(px(9.0))
        .py(px(2.0))
        .rounded(px(999.0))
        .border_1()
        .border_color(c(line))
        .bg(c(bg))
        .text_size(px(10.0))
        .font_weight(FontWeight::BLACK)
        .text_color(c(fg))
        .child(sh(label))
}

/// 止めている印の薄い紫（`.cal-ev.is-paused`。Web は斜線の地。GPUI は斜線を塗れないので、斜線の 2 色の中間の単色にする）
const PAUSED_BG: u32 = 0xf1ecf9;
const PAUSED_FG: u32 = 0x7d6f99;
/// 止めている数の字（`.cal-off`・`.pc-n`・凡例）
const PAUSED_ACCENT: u32 = 0x5c3f96;

fn chip(ch: &Chip) -> gpui::Div {
    let (bg, fg) = if ch.paused { (PAUSED_BG, PAUSED_FG) } else { ch.kind.colors() };
    let base = parts::ellipsis(div())
        .w_full()
        .px(px(6.0))
        .py(px(2.0))
        .rounded(px(5.0))
        .bg(c(bg))
        .text_color(c(fg))
        .text_size(px(10.5))
        .font_weight(FontWeight::BOLD)
        .line_height(px(15.75));
    if ch.paused {
        // 取り消し線は字にだけ付ける（印は付けない）
        base.flex()
            .items_center()
            .gap(px(4.0))
            .child(parts::pause_icon(8.0, c(PAUSED_FG)))
            .child(parts::ellipsis(div()).line_through().child(sh(ch.text.clone())))
    } else {
        base.child(sh(ch.text.clone()))
    }
}

fn cell(d: &DayCell, cx: &mut Context<CalendarView>) -> gpui::Stateful<gpui::Div> {
    let date_color = match d.weekday {
        0 => 0xb03a3a,
        6 => 0x2166a8,
        _ => 0x3c5561,
    };
    let date = if d.today {
        div().px(px(6.0)).py(px(1.0)).rounded(px(999.0)).bg(c(0x0d8191)).text_color(c(theme::SURFACE)).child(sh(d.day.to_string()))
    } else {
        div().text_color(c(date_color)).child(sh(d.day.to_string()))
    };
    let more = d.more.iter().enumerate().map(|(i, m)| {
        // 「予定＋N件」のうち止めている数は、予定の「もっと」（先頭）にだけ添える
        let paused = (i == 0 && d.more_paused > 0 && m.starts_with("予定")).then(|| {
            div()
                .flex()
                .items_center()
                .gap(px(3.0))
                .ml(px(4.0))
                .text_color(c(PAUSED_ACCENT))
                .font_weight(FontWeight::BLACK)
                .child(parts::pause_icon(8.0, c(PAUSED_ACCENT)))
                .child(sh(d.more_paused.to_string()))
        });
        div().flex().items_center().px(px(4.0)).text_size(px(9.5)).text_color(c(0x7f909a)).child(sh(m.clone())).children(paused)
    });
    squeeze(div())
        .id(sh(format!("cal-{}", d.iso)))
        .cursor_pointer()
        .flex()
        .flex_col()
        .flex_1()
        .w(px(0.0)) // 中身の幅で枠の幅が揺れないよう、基準を 0 にして等分する
        .gap(px(4.0))
        .p(px(5.0))
        .rounded(px(9.0))
        .border_1()
        .border_color(c(if d.today { 0x12a0a4 } else { 0xe2eaee }))
        .bg(c(theme::SURFACE))
        .overflow_hidden()
        .child(keep(div()).text_size(px(12.0)).font_weight(FontWeight::BLACK).child(date))
        .child(
            squeeze(div())
                .flex()
                .flex_col()
                .gap(px(3.0))
                .overflow_hidden()
                .children(d.chips.iter().enumerate().map(|(i, ch)| match &ch.job {
                    // 予定の札を押すと、その対象の編集を予定の頁で開く（日の枠の「日の詳細」は開かない＝`stopPropagation`）
                    Some(job) => {
                        let job = job.clone();
                        keep(div().id(sh(format!("cal-chip-{}-{i}", d.iso))).cursor_pointer().child(chip(ch)).on_click(cx.listener(
                            move |_, _, _, cx| {
                                cx.stop_propagation();
                                cx.emit(CalendarEvent::EditJob(job.clone()));
                            },
                        )))
                        .into_any_element()
                    }
                    None => keep(chip(ch)).into_any_element(),
                }))
                .children(more),
        )
}

fn empty_cell() -> gpui::Div {
    // 枠と同じ余白・線の太さにして（線は透明）、基準の幅を揃える（さもないと空の枠だけ細くなる）
    squeeze(div()).flex_1().w(px(0.0)).p(px(5.0)).border_1().border_color(gpui::transparent_black())
}

/// 日の詳細の 1 行（`.calday-item`）。左の太い線の色・時刻・本文（太字＋小さい字）・右のボタン。
fn detail_item(bar: u32, time: &str, main: &str, sub: String, buttons: Vec<gpui::AnyElement>) -> gpui::Div {
    div()
        .flex()
        .overflow_hidden()
        .rounded(px(8.0))
        .border_1()
        .border_color(c(0xe2eaee))
        .bg(c(0xf7fafb))
        .child(keep(div()).w(px(4.0)).bg(c(bar)))
        .child(
            squeeze(div())
                .flex()
                .flex_1()
                .items_center()
                .gap(px(9.0))
                .px(px(10.0))
                .py(px(7.0))
                .child(
                    keep(div())
                        .min_w(px(42.0))
                        .font_family(mono_font())
                        .text_size(px(12.0))
                        .font_weight(FontWeight::EXTRA_BOLD)
                        .text_color(c(0x0b6d86))
                        .child(sh(time.to_string())),
                )
                .child(
                    squeeze(div())
                        .flex_1()
                        .child(
                            parts::ellipsis(div())
                                .text_size(px(12.5))
                                .font_weight(FontWeight::BOLD)
                                .text_color(c(0x22404d))
                                .child(sh(main.to_string())),
                        )
                        .child(parts::ellipsis(div()).text_size(px(10.5)).text_color(c(0x6b7d85)).child(sh(sub))),
                )
                .children(buttons),
        )
}

impl CalendarView {
    /// 日の詳細（`#cal-day-dialog`）。見出しの下に、予定・実績・単発の追加。
    fn day_dialog(&mut self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let iso = self.open_day.clone()?;
        let d = self.month.detail(&iso, &self.job);
        let section = |title: String, head_extra: Option<gpui::AnyElement>| {
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .pb(px(5.0))
                .mb(px(8.0))
                .border_b_1()
                .border_color(c(0xe0e9ec))
                .child(div().text_size(px(13.0)).font_weight(FontWeight::BOLD).text_color(c(0x22404d)).child(sh(title)))
                .children(head_extra)
        };
        let empty = |t: &str| div().text_size(px(12.0)).text_color(c(0x95a3ac)).child(sh(t.to_string()));
        let btn = |id: gpui::SharedString, label: &str, kind: Kind, f: DayAct| {
            div()
                .id(id)
                .cursor_pointer()
                .child(parts::button(label, kind, true))
                .on_click(cx.listener(move |this, _, _, cx| {
                    f(this, cx);
                    cx.notify();
                }))
                .into_any_element()
        };

        // ---- 予定 ----
        let mut plan: Vec<gpui::AnyElement> = Vec::new();
        for x in &d.sched {
            let (j1, j2) = (x.job_id.clone(), x.job_id.clone());
            plan.push(
                detail_item(
                    0x12a0a4,
                    &x.time,
                    &x.job_name,
                    format!("{} / {}", x.rule_name, type_name(&x.rule_type)),
                    vec![
                        btn(
                            sh(format!("ce-{}-{}", x.job_id, x.time)),
                            "編集",
                            Kind::Secondary,
                            Box::new(move |t, cx| {
                                t.open_day = None;
                                cx.emit(CalendarEvent::EditJob(j1.clone()));
                            }),
                        ),
                        btn(
                            sh(format!("cr-{}-{}", x.job_id, x.time)),
                            "今すぐ",
                            Kind::Primary,
                            Box::new(move |t, cx| {
                                t.open_day = None;
                                cx.emit(CalendarEvent::RunJob(j2.clone()));
                            }),
                        ),
                    ],
                )
                .into_any_element(),
            );
        }
        for (i, x) in d.ints.iter().enumerate() {
            let j = x.job_id.clone();
            plan.push(
                detail_item(
                    0x4b62b8,
                    "定期",
                    &x.job_name,
                    format!("{} / {}分ごと（約{}回/日）", x.rule_name, x.minutes, x.count),
                    vec![btn(
                        sh(format!("ci-{i}")),
                        "編集",
                        Kind::Secondary,
                        Box::new(move |t, cx| {
                            t.open_day = None;
                            cx.emit(CalendarEvent::EditJob(j.clone()));
                        }),
                    )],
                )
                .into_any_element(),
            );
        }
        let plan_n = d.sched.len() + d.ints.len();
        let plan_body: gpui::AnyElement = if plan.is_empty() {
            empty("この日の予定はありません。").into_any_element()
        } else {
            div().flex().flex_col().gap(px(6.0)).children(plan).into_any_element()
        };

        // ---- 実績 ----
        let clear = (!d.exec.is_empty()).then(|| {
            let iso2 = iso.clone();
            btn("ci-clear-day".into(), "この日の実績を全削除", Kind::Danger, Box::new(move |t, _| t.ask(CalAction::ClearDay(iso2.clone()))))
        });
        let mut done: Vec<gpui::AnyElement> = Vec::new();
        for x in &d.exec {
            let bar = match x.status.as_str() {
                "ok" => 0x1ca97a,
                "failed" => 0xc9564a,
                _ => 0xc99a44,
            };
            let rows = match (x.rows, x.cols) {
                (Some(r), Some(c)) => format!(" / {r}行×{c}列"),
                _ => String::new(),
            };
            let sub = format!("{} / {}{rows}", status_word(&x.status), if x.trigger == "schedule" { "定期" } else { "即実行" });
            let del =
                x.id.map(|id| btn(sh(format!("cd-{id}")), "削除", Kind::Danger, Box::new(move |t, _| t.ask(CalAction::DeleteRecord(id)))));
            done.push(detail_item(bar, &x.time, &x.job_name, sub, del.into_iter().collect()).into_any_element());
        }
        let done_body: gpui::AnyElement = if done.is_empty() {
            empty("この日の実績はありません。").into_any_element()
        } else {
            div().flex().flex_col().gap(px(6.0)).children(done).into_any_element()
        };

        // ---- 単発の追加 ----
        let job_name = self
            .quick_job
            .as_ref()
            .and_then(|id| self.jobs.iter().find(|(j, _)| j == id))
            .map_or("対象を選ぶ".to_string(), |(_, n)| n.clone());
        let pick = div().id("quick-job").cursor_pointer().child(select_box(&job_name, Some(250.0), 34.0)).on_click(cx.listener(
            |this, _, _, cx| {
                this.quick_pick = !this.quick_pick;
                cx.notify();
            },
        ));
        let pick_list = self.quick_pick.then(|| {
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .p(px(4.0))
                .max_h(px(150.0))
                .overflow_hidden()
                .rounded(px(8.0))
                .border_1()
                .border_color(c(0x9fcbd6))
                .bg(c(theme::SURFACE))
                .children(self.jobs.iter().enumerate().map(|(i, (id, name))| {
                    let id2 = id.clone();
                    let on = self.quick_job.as_ref() == Some(id);
                    div().id(sh(format!("qj-{i}"))).child(parts::menu_item(name, false, on)).on_click(cx.listener(move |this, _, _, cx| {
                        this.quick_job = Some(id2.clone());
                        this.quick_pick = false;
                        cx.notify();
                    }))
                }))
        });
        let time_box = keep(div())
            .w(px(100.0))
            .h(px(34.0))
            .flex()
            .items_center()
            .px(px(8.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(c(theme::FIELD_LINE))
            .bg(c(theme::SURFACE))
            .text_size(px(13.0))
            .children(
                self.quick_time
                    .as_ref()
                    .map(|st| gpui_component::input::Input::new(st).appearance(false).bordered(false).focus_bordered(false)),
            );
        let add = div().id("quick-add").cursor_pointer().child(parts::button("追加", Kind::Primary, false)).on_click(cx.listener(
            |this, _, _, cx| {
                let t = this.quick_time.as_ref().map(|s| s.read(cx).value().to_string()).unwrap_or_default();
                this.quick_add(&t);
                cx.notify();
            },
        ));
        let quick = div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .mt(px(6.0))
            .px(px(12.0))
            .py(px(11.0))
            .rounded(px(9.0))
            .border_1()
            .border_color(c(0xcde3e8))
            .bg(c(0xeef6f8))
            .child(div().text_size(px(12.0)).font_weight(FontWeight::BOLD).text_color(c(0x0b6d86)).child("この日に単発の自動実行を追加"))
            .child(parts::hint("選択した対象へ、この日付の1回きりの実行ルール（特定日指定）を追加します。"))
            .child(div().flex().items_center().gap(px(8.0)).child(pick).child(time_box).child(add))
            .children(pick_list);

        let body = div()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(div().child(section(format!("予定 ({plan_n})"), None)).child(plan_body))
            .child(div().child(section(format!("実績 ({})", d.exec.len()), clear)).child(done_body))
            .child(quick);
        let scroll = self.day_bar.wrap("cal-day-body", body);
        let close: parts::OnClick = Box::new(cx.listener(|this, _, _, cx| {
            this.open_day = None;
            cx.notify();
        }));
        Some(
            gpui::deferred(div().absolute().top_0().left_0().size_full().child(parts::dialog(parts::modal_with_close(
                560.0,
                "カレンダー",
                &iso.replace('-', "/"),
                scroll,
                None,
                Some(close),
            ))))
            .with_priority(2)
            .into_any_element(),
        )
    }

    /// 「対象: …」の選び（`#cal-job-filter`）。
    fn job_select(&self, cx: &mut Context<Self>) -> gpui::Div {
        let anchor = div().id("cal-job").cursor_pointer().child(select_box(&self.job_label(), Some(160.0), 34.0)).on_click(cx.listener(
            |this, _, _, cx| {
                this.pop = if this.pop == Some(CalPop::Job) { None } else { Some(CalPop::Job) };
                cx.notify();
            },
        ));
        let card = (self.pop == Some(CalPop::Job)).then(|| {
            let mut rows: Vec<(Option<String>, String)> = vec![(None, "対象: すべて".into())];
            rows.extend(self.jobs.iter().map(|(id, n)| (Some(id.clone()), n.clone())));
            parts::menu_card(220.0).children(rows.into_iter().enumerate().map(|(i, (id, label))| {
                let on = id == self.job;
                div()
                    .id(sh(format!("cj-{i}")))
                    .child(parts::menu_item(&label, false, on).child(div().flex_1()).children(on.then(|| div().child("✓"))))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.job = id.clone();
                        this.pop = None;
                        cx.notify();
                    }))
            }))
        });
        parts::popover(anchor, card.map_or_else(|| div().into_any_element(), |c| c.into_any_element()))
    }
}

impl Render for CalendarView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.bar.settle(cx);
        self.day_bar.settle(cx);
        let show = if f32::from(window.viewport_size().height) < 900.0 { 3 } else { 4 };
        let nav_btn = |id: &'static str, label: &'static str, f: fn(&mut CalendarView)| {
            div()
                .id(id)
                .cursor_pointer()
                .child(
                    keep(div())
                        .px(px(11.0))
                        .py(px(3.0))
                        .rounded(px(7.0))
                        .border_1()
                        .border_color(c(0xcfdfe4))
                        .bg(c(theme::SECONDARY_BG))
                        .text_color(c(0x2b5566))
                        .text_size(px(16.0))
                        .line_height(px(16.0))
                        .font_weight(FontWeight::EXTRA_BOLD)
                        .h(px(32.0))
                        .flex()
                        .items_center()
                        .child(label),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    f(this);
                    cx.notify();
                }))
        };
        let toggle = |id: &'static str, label: &'static str, v: View, on: bool| {
            div()
                .id(id)
                .cursor_pointer()
                .px(px(13.0))
                .py(px(6.0))
                .rounded(px(6.0))
                .text_size(px(12.0))
                .font_weight(FontWeight::BOLD)
                .text_color(c(if on { 0x0a5f77 } else { 0x436072 }))
                .when(on, |d| d.bg(c(theme::SURFACE)).shadow_sm())
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.view = v;
                    cx.notify();
                }))
        };
        let m = &self.month;
        let toolbar = keep(div())
            .flex()
            .items_center()
            .justify_between()
            .gap(px(10.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(nav_btn("cal-prev", "‹", |t| t.move_month(-1)))
                    .child(
                        div()
                            .id("cal-today")
                            .cursor_pointer()
                            .child(tool_button("今日", Kind::Secondary).h(px(32.0)).px(px(13.0)).text_size(px(13.0)))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.go_today();
                                cx.notify();
                            })),
                    )
                    .child(nav_btn("cal-next", "›", |t| t.move_month(1)))
                    .child(
                        keep(div())
                            .mx(px(4.0))
                            .min_w(px(150.0))
                            .text_size(px(20.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(theme::NAVY))
                            .child(sh(format!("{}年 {}月", m.year, m.month))),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        keep(div())
                            .flex()
                            .gap(px(3.0))
                            .p(px(3.0))
                            .rounded(px(9.0))
                            .border_1()
                            .border_color(c(0xd3e0e6))
                            .bg(c(0xeef3f5))
                            .child(toggle("v-both", "予定と実績", View::Both, self.view == View::Both))
                            .child(toggle("v-sched", "予定のみ", View::Scheduled, self.view == View::Scheduled))
                            .child(toggle("v-exec", "実績のみ", View::Executed, self.view == View::Executed)),
                    )
                    .child(self.job_select(cx)),
            );
        let legend = keep(div())
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(px(11.0))
            .gap_y(px(8.0))
            .py(px(2.0))
            .text_size(px(11.0))
            .text_color(c(0x4a6270))
            .child(group_tag("予定", 0x0b6d86, 0xe6f3f6, 0xc3e2e8))
            .child(legend_item("時刻指定", 0x12a0a4))
            .child(legend_item("一定間隔", 0x4b62b8))
            .child(keep(div()).w(px(1.0)).h(px(15.0)).bg(c(0xd7e0e5)))
            .child(group_tag("実績", 0x3c5561, 0xeef3f5, 0xdde6ea))
            .child(legend_item("完了", 0x1ca97a))
            .child(legend_item("中断", 0xc99a44))
            .child(legend_item("失敗", 0xc9564a))
            .children(self.clock.on().then(|| {
                keep(div())
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .ml(px(10.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(c(PAUSED_ACCENT))
                    .child(parts::pause_icon(9.0, c(PAUSED_ACCENT)))
                    .child("止めている（実行しない）")
            }));
        let summary = keep(div())
            .flex()
            .items_center()
            .px(px(12.0))
            .py(px(6.0))
            .rounded(px(8.0))
            .border_1()
            .border_color(c(0xe0e9ec))
            .bg(c(0xf4f8fa))
            .text_size(px(12.0))
            .text_color(c(0x3c5561))
            .children(m.summary(&self.job, &self.clock).into_iter().map(|seg| match seg {
                Seg::Num(t) => div().mx(px(1.0)).text_size(px(13.0)).font_weight(FontWeight::BOLD).text_color(c(0x0b6d86)).child(sh(t)),
                Seg::Off(t) => {
                    div().mx(px(1.0)).text_size(px(13.0)).font_weight(FontWeight::BOLD).text_color(c(PAUSED_ACCENT)).child(sh(t))
                }
                Seg::Text(t) => div().child(sh(t)),
            }));
        let weekhead = keep(div()).flex().gap(px(6.0)).text_size(px(size::SMALL)).font_weight(FontWeight::BLACK).children(
            ["日", "月", "火", "水", "木", "金", "土"].iter().enumerate().map(|(i, d)| {
                let color = match i {
                    0 => 0xb03a3a,
                    6 => 0x2166a8,
                    _ => 0x5f7581,
                };
                squeeze(div()).flex_1().text_center().text_color(c(color)).child(*d)
            }),
        );
        // 週ごとの行（1 行 = 7 つの枠。行の高さは、余りがあれば等しく伸び、最小 84px）
        let first = m.first_weekday();
        let mut rows: Vec<gpui::AnyElement> = Vec::new();
        for w in 0..m.weeks() {
            let mut row = div().flex().flex_1().min_h(px(84.0)).gap(px(6.0));
            for col in 0..7u32 {
                let n = w * 7 + col;
                row = if n < first || n - first + 1 > m.days_in_month() {
                    row.child(empty_cell())
                } else {
                    let dc = m.day(n - first + 1, self.view, &self.job, show, &self.clock);
                    let iso = dc.iso.clone();
                    row.child(cell(&dc, cx).on_click(cx.listener(move |this, _, _, cx| {
                        this.open(&iso);
                        cx.notify();
                    })))
                };
            }
            rows.push(row.into_any_element());
        }
        let grid = div().flex().flex_col().gap(px(6.0)).h_full().min_h(px(0.0)).pr(px(2.0)).pb(px(3.0)).children(rows);
        let confirm = self.confirm_text().map(|t| {
            parts::confirm_layer(
                &t,
                "削除",
                Kind::Danger,
                false,
                cx.listener(|this, _, _, cx| {
                    this.confirm = None;
                    cx.notify();
                }),
                Box::new(cx.listener(|this, _, _, cx| {
                    this.run_confirmed();
                    cx.notify();
                })),
            )
        });
        let toast = self.notice.clone().map(|t| {
            parts::toast_layer(
                &t,
                Box::new(cx.listener(|this, _, _, cx| {
                    this.notice = None;
                    cx.notify();
                })),
            )
        });
        let dialog = self.day_dialog(cx);
        div()
            .relative()
            .flex()
            .flex_col()
            .gap(px(7.0))
            .size_full()
            .pt(px(2.0))
            .pb(px(9.0))
            .child(toolbar)
            .child(legend)
            .child(summary)
            .child(weekhead)
            .child(squeeze(div()).flex().flex_1().min_h(px(0.0)).child(self.bar.wrap("cal-grid", grid)))
            .children(self.pop.map(|_| {
                parts::popover_backdrop({
                    let this = cx.entity();
                    move |_, cx| {
                        this.update(cx, |t, cx| {
                            t.pop = None;
                            cx.notify();
                        })
                    }
                })
            }))
            .children(dialog)
            .children(confirm)
            .children(toast)
    }
}

fn sample() -> Month {
    std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/ui-compare/gpui-stage3/fixtures/calendar-2026-12.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .map(|v| Month::parse(&v))
        .unwrap_or_default()
}

struct Framed(gpui::Entity<CalendarView>);

impl Render for Framed {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        parts::app_frame(
            crate::screens::appbar::bar(&crate::screens::appbar::Appbar::idle("2.165.0", "calendar"), None),
            "設定を読み込みました／変更はすべて自動で保存されます",
            self.0.clone(),
        )
    }
}

fn jobs() -> Vec<(String, String)> {
    [("j1", "設備単位実績"), ("j2", "在庫一覧"), ("j3", "受注残")].iter().map(|(i, n)| (i.to_string(), n.to_string())).collect()
}

/// 止めている設定（今日の 13:00 まで）と、いまの時刻（今日の 10:30）。
fn paused_clock() -> Clock {
    Clock {
        pause: Pause::parse(
            &serde_json::json!({"paused": true, "until": "2026-12-13T13:00:00", "since": "2026-12-13T09:55:00", "jobs": 3, "rules": 5}),
        ),
        now: Local::parse("2026-12-13T10:30:00"),
    }
}

fn make(window: &mut Window, cx: &mut App, tweak: impl FnOnce(&mut CalendarView)) -> AnyView {
    let e = cx.new(|cx| {
        let mut v = CalendarView::new(sample()).with_jobs(jobs());
        v.init_inputs(window, cx);
        tweak(&mut v);
        v
    });
    cx.new(|_| Framed(e)).into()
}

fn build(w: &mut Window, cx: &mut App) -> AnyView {
    make(w, cx, |_| {})
}

fn build_executed(w: &mut Window, cx: &mut App) -> AnyView {
    make(w, cx, |v| v.view = View::Executed)
}

/// 自動実行を止めている姿（止めている予定は薄い紫・取り消し線、要約に「うち N件は止めている」、凡例に「止めている」）。
fn build_paused(w: &mut Window, cx: &mut App) -> AnyView {
    make(w, cx, |v| v.clock = paused_clock())
}

fn build_day(w: &mut Window, cx: &mut App) -> AnyView {
    make(w, cx, |v| v.open("2026-12-08"))
}

fn build_day_today(w: &mut Window, cx: &mut App) -> AnyView {
    make(w, cx, |v| {
        v.clock = paused_clock();
        v.open("2026-12-13")
    })
}

fn build_job(w: &mut Window, cx: &mut App) -> AnyView {
    make(w, cx, |v| v.pop = Some(CalPop::Job))
}

fn build_confirm(w: &mut Window, cx: &mut App) -> AnyView {
    make(w, cx, |v| {
        v.open("2026-12-08");
        v.ask(CalAction::ClearDay("2026-12-08".into()));
    })
}

pub fn scenes() -> Vec<Scene> {
    vec![
        Scene { name: "calendar", build },
        Scene { name: "calendar-executed", build: build_executed },
        Scene { name: "calendar-paused", build: build_paused },
        Scene { name: "calendar-day", build: build_day },
        Scene { name: "calendar-day-today", build: build_day_today },
        Scene { name: "calendar-job", build: build_job },
        Scene { name: "calendar-confirm", build: build_confirm },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weekday_and_weeks_follow_the_date() {
        let dec = Month { year: 2026, month: 12, ..Default::default() };
        assert_eq!(dec.first_weekday(), 2, "2026-12-01 は火曜");
        assert_eq!(dec.days_in_month(), 31);
        assert_eq!(dec.weeks(), 5);
        let feb = Month { year: 2024, month: 2, ..Default::default() };
        assert_eq!((feb.days_in_month(), feb.first_weekday()), (29, 4), "2024-02-01 は木曜・うるう年");
        let sun = Month { year: 2026, month: 2, ..Default::default() };
        assert_eq!((sun.first_weekday(), sun.weeks()), (0, 4), "2026-02-01 は日曜で 28 日 → 4 週");
    }

    #[test]
    fn month_steps_wrap_the_year() {
        assert_eq!(step_month(2026, 12, 1), (2027, 1));
        assert_eq!(step_month(2026, 1, -1), (2025, 12));
        assert_eq!(step_month(2026, 6, 0), (2026, 6));
    }

    #[test]
    fn a_day_lists_schedule_then_interval_then_results_with_more_counts() {
        let mut m = sample();
        assert!(!m.scheduled.is_empty(), "見本が読めている");
        // 12-13 は予定が 6 件（朝の平日ではないが単発 5 件＋…）ではなく、見本どおりに数える
        let n = m.scheduled.iter().filter(|x| x.date == "2026-12-13").count();
        let cell = m.day(13, View::Both, &None, 4, &Clock::default());
        assert!(cell.today);
        let sched_chips = cell.chips.iter().filter(|c| c.kind == ChipKind::Sched).count();
        assert_eq!(sched_chips, n.min(4));
        if n > 4 {
            assert_eq!(cell.more, vec![format!("予定＋{}件", n - 4)]);
        }
        // 実績のみ: 予定の札も定期も出ない
        let cell = m.day(8, View::Executed, &None, 4, &Clock::default());
        assert!(cell.chips.iter().all(|c| matches!(c.kind, ChipKind::Ok | ChipKind::Ng | ChipKind::Warn)));
        assert!(cell.chips.iter().any(|c| c.kind == ChipKind::Ng), "12-08 は失敗");
        // 対象で絞る
        let only = Some("j2".to_string());
        let cell = m.day(7, View::Both, &only, 4, &Clock::default());
        assert!(cell.chips.iter().all(|c| c.text.contains("在庫一覧")));
        m.today = String::new();
        assert!(!m.day(13, View::Both, &None, 4, &Clock::default()).today);
    }

    fn nums(v: &[Seg]) -> Vec<String> {
        v.iter().filter_map(|s| if let Seg::Num(t) = s { Some(t.clone()) } else { None }).collect()
    }

    #[test]
    fn summary_counts_follow_the_filter() {
        let m = sample();
        let all = m.summary(&None, &Clock::default());
        assert_eq!(nums(&all)[0], m.scheduled.len().to_string());
        assert_eq!(nums(&all)[1], "あり");
        let none = m.summary(&Some("zzz".into()), &Clock::default());
        assert_eq!((nums(&none)[0].as_str(), nums(&none)[1].as_str()), ("0", "なし"));
        assert!(!all.iter().any(|s| matches!(s, Seg::Off(_))), "止めていなければ「止めている」は出ない");
    }

    #[test]
    fn paused_follows_the_web_cal_paused() {
        let c = paused_clock(); // いま 12/13 10:30、13:00 まで止める
        assert!(c.paused("2026-12-13", "11:00"), "止める間の予定は止まる");
        assert!(!c.paused("2026-12-13", "13:00"), "再開の時刻ちょうどからは動く（t < until でなければ止めない）");
        assert!(!c.paused("2026-12-13", "09:00"), "過ぎた予定は止めた物ではない");
        assert!(c.paused("2026-12-13", ""), "今日の定期は、残りに止まる時間があれば止まる");
        assert!(!c.paused("2026-12-14", ""), "明日の定期は止まらない");
        assert!(!c.paused("2026-12-13", "xx"), "読めない時刻は止めない");
        // 手で再開するまで（until なし）
        let mut open = paused_clock();
        open.pause = Pause::parse(&serde_json::json!({"paused": true, "jobs": 1, "rules": 1}));
        assert!(open.paused("2026-12-20", "06:00") && open.paused("2026-12-20", ""));
        // 止めていなければ何も止まらない
        assert!(!Clock::default().paused("2026-12-13", "11:00"));
        assert!(!Clock { pause: Pause::default(), now: Local::parse("2026-12-13T10:30:00") }.paused("2026-12-13", "11:00"));
    }

    #[test]
    fn only_scheduled_chips_carry_the_job_that_the_editor_opens() {
        let m = sample();
        let cell = m.day(13, View::Both, &None, 4, &Clock::default());
        let sched: Vec<_> = cell.chips.iter().filter(|x| x.kind == ChipKind::Sched).collect();
        assert!(!sched.is_empty());
        let ids: Vec<&str> = m.scheduled.iter().filter(|x| x.date == cell.iso).take(4).map(|x| x.job_id.as_str()).collect();
        assert_eq!(sched.iter().map(|x| x.job.as_deref().unwrap_or("")).collect::<Vec<_>>(), ids, "予定の札は、その予定の対象を持つ");
        assert!(
            cell.chips.iter().filter(|x| x.kind != ChipKind::Sched).all(|x| x.job.is_none()),
            "定期・実績の札は押しても編集を開かない（Web は `.ev-sched` だけ）"
        );
    }

    #[test]
    fn paused_marks_chips_and_counts() {
        let m = sample();
        let c = paused_clock();
        let cell = m.day(13, View::Both, &None, 4, &c);
        let on_sched: Vec<_> = cell.chips.iter().filter(|x| x.kind == ChipKind::Sched).collect();
        assert!(on_sched.iter().any(|x| x.paused), "今日の 10:30 より後の予定が止まる印になる");
        assert!(
            cell.chips.iter().filter(|x| matches!(x.kind, ChipKind::Ok | ChipKind::Ng | ChipKind::Warn)).all(|x| !x.paused),
            "実績は止まらない"
        );
        let off = m.summary(&None, &c).into_iter().find_map(|s| if let Seg::Off(t) = s { Some(t) } else { None });
        let expect = m.scheduled.iter().filter(|x| c.paused(&x.date, &x.time)).count();
        assert_eq!(off, (expect > 0).then(|| expect.to_string()));
        assert!(c.on() && !Clock::default().on());
    }

    #[test]
    fn day_detail_is_sorted_and_filtered() {
        let m = sample();
        let d = m.detail("2026-12-08", &None);
        assert!(d.sched.windows(2).all(|w| w[0].time <= w[1].time) && d.exec.windows(2).all(|w| w[0].time <= w[1].time));
        let some = d.exec.first().expect("12-08 に実績がある").job_id.clone();
        let only = m.detail("2026-12-08", &Some(some.clone()));
        assert!(only.exec.iter().all(|x| x.job_id == some) && only.sched.iter().all(|x| x.job_id == some));
        assert!(m.detail("2026-12-08", &Some("zzz".into())).exec.is_empty());
        assert_eq!(type_name("monthly"), "月日指定");
        assert_eq!(type_name("weekly"), "weekly", "知らない種類はそのまま");
        assert_eq!(status_word("cancelled"), "中断");
    }

    #[test]
    fn destructive_actions_ask_first_and_say_the_count() {
        let mut v = CalendarView::new(sample());
        v.ask(CalAction::DeleteRecord(1));
        assert_eq!(v.confirm_text().as_deref(), Some("この実施記録を削除しますか？（この操作は元に戻せません）"));
        v.confirm = None;
        let n = v.month.detail("2026-12-08", &None).exec.len();
        v.ask(CalAction::ClearDay("2026-12-08".into()));
        assert_eq!(v.confirm_text(), Some(format!("2026/12/08 の実績 {n}件を削除しますか？（この操作は元に戻せません）")));
        // 中身につないでいなければ、確かめを通っても何も起きない（落ちない）
        v.run_confirmed();
        assert!(v.confirm.is_none());
        // 時刻の形が違う単発の追加は、中身へ送らず知らせる
        v.quick_add("6時");
        assert!(v.notice.is_some());
    }
}
