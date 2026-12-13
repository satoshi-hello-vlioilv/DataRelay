//! カレンダーの面（Web の `#calendar`。static/app.js の `openCalendar`・`loadCalendar`・`renderCalendar` を写す）。
//!
//! 月の予定（時刻指定・一定間隔）と実績（完了・中断・失敗）を、日の枠に並べる。読み取り（model）は GPUI なしで試験する（`Month`）。
//!
//! この段で動くもの: 前の月・次の月・今日・「予定と実績／予定のみ／実績のみ」の切り替え（月は `/api/calendar?year=&month=` を中身から読み直す）。
//! この段で見た目だけのもの: 「対象」の選び（選ぶ動きは段 5）、日の枠を押して開く日の詳細（`#cal-day-dialog`）、予定の札を押して開く編集、自動実行を止めている印（`schedule-pause`。Web の `calPaused`）。

use crate::backend::Backend;
use crate::parts::{self, keep, select_box, sh, squeeze, tool_button, Kind};
use crate::scene::Scene;
use crate::theme::{self, c, size};
use gpui::{div, prelude::*, px, AnyView, App, Context, FontWeight, IntoElement, Render, Window};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq)]
pub struct Sched {
    pub date: String,
    pub time: String,
    pub job_id: String,
    pub job_name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Exec {
    pub date: String,
    pub time: String,
    pub job_id: String,
    pub job_name: String,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct IntervalDay {
    pub date: String,
    /// その日に出てくる（対象・ルール）の数。「定期 N件」の N
    pub items: Vec<String>,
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
                .map(|x| Sched { date: s(x, "date"), time: s(x, "time"), job_id: s(x, "job_id"), job_name: s(x, "job_name") })
                .collect(),
            interval: list("interval")
                .iter()
                .map(|d| IntervalDay {
                    date: s(d, "date"),
                    items: d["items"].as_array().map(|a| a.iter().map(|it| s(it, "job_id")).collect()).unwrap_or_default(),
                })
                .collect(),
            executed: list("executed")
                .iter()
                .map(|x| Exec {
                    date: s(x, "date"),
                    time: s(x, "time"),
                    job_id: s(x, "job_id"),
                    job_name: s(x, "job_name"),
                    status: s(x, "status"),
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

    /// `renderCalendar` の上の要約（「この月: 予定 N件 / 定期(間隔) あり / 実績 完了 N・失敗 N」）。
    /// 返す物は（字, 数か）の並びで、数は太字・青で描く。
    pub fn summary(&self, job: &Option<String>) -> Vec<(String, bool)> {
        let sched = self.scheduled.iter().filter(|x| Self::keep_job(job, &x.job_id)).count();
        let interval = self.interval.iter().any(|d| d.items.iter().any(|id| Self::keep_job(job, id)));
        let ok = self.executed.iter().filter(|x| Self::keep_job(job, &x.job_id) && x.status == "ok").count();
        let ng = self.executed.iter().filter(|x| Self::keep_job(job, &x.job_id) && x.status == "failed").count();
        vec![
            ("この月: 予定 ".into(), false),
            (sched.to_string(), true),
            ("件 / 定期(間隔) ".into(), false),
            ((if interval { "あり" } else { "なし" }).into(), true),
            (" / 実績 完了 ".into(), false),
            (ok.to_string(), true),
            ("・失敗 ".into(), false),
            (ng.to_string(), true),
        ]
    }

    /// 1 日の枠に並べる物。`show`＝予定の札を並べる数（高さの足りない画面では 3、それ以外は 4）。
    pub fn day(&self, day: u32, view: View, job: &Option<String>, show: usize) -> DayCell {
        let iso = self.iso(day);
        let mut ev = Vec::new();
        let mut more = Vec::new();
        if view != View::Executed {
            let sched: Vec<&Sched> = self.scheduled.iter().filter(|x| x.date == iso && Self::keep_job(job, &x.job_id)).collect();
            for x in sched.iter().take(show) {
                ev.push(Chip { kind: ChipKind::Sched, text: format!("{} {}", x.time, x.job_name) });
            }
            let n =
                self.interval.iter().filter(|d| d.date == iso).flat_map(|d| d.items.iter()).filter(|id| Self::keep_job(job, id)).count();
            if self.interval.iter().any(|d| d.date == iso) && n > 0 {
                ev.push(Chip { kind: ChipKind::Interval, text: format!("定期 {n}件") });
            }
            if sched.len() > show {
                more.push(format!("予定＋{}件", sched.len() - show));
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
                ev.push(Chip { kind, text: format!("{} {}", x.time, x.job_name) });
            }
            if exec.len() > 3 {
                more.push(format!("実績＋{}件", exec.len() - 3));
            }
        }
        DayCell { day, today: iso == self.today, weekday: (self.first_weekday() + day - 1) % 7, chips: ev, more }
    }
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
}

#[derive(Clone, Debug, PartialEq)]
pub struct DayCell {
    pub day: u32,
    pub today: bool,
    /// 日曜 = 0
    pub weekday: u32,
    pub chips: Vec<Chip>,
    pub more: Vec<String>,
}

/// 前の月・次の月（`calYM`）。
pub fn step_month(y: i32, m: u32, delta: i32) -> (i32, u32) {
    let idx = y * 12 + (m as i32 - 1) + delta;
    (idx.div_euclid(12), (idx.rem_euclid(12) + 1) as u32)
}

pub struct CalendarView {
    month: Month,
    view: View,
    job: Option<String>,
    job_label: String,
    bar: parts::VBar,
    backend: Option<std::sync::Arc<Backend>>,
}

impl CalendarView {
    pub fn new(month: Month) -> Self {
        CalendarView { month, view: View::Both, job: None, job_label: "対象: すべて".into(), bar: parts::VBar::new(), backend: None }
    }

    /// 中身から月を読み直せるようにする（無ければ、月の移動は何もしない）。
    pub fn with_backend(mut self, b: std::sync::Arc<Backend>) -> Self {
        self.backend = Some(b);
        self
    }

    fn goto(&mut self, y: i32, m: u32) {
        let Some(b) = &self.backend else { return };
        if let Ok(v) = b.get(&format!("/api/calendar?year={y}&month={m}")) {
            self.month = Month::parse(&v);
        }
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

fn chip(ch: &Chip) -> gpui::Div {
    let (bg, fg) = ch.kind.colors();
    parts::ellipsis(div())
        .w_full()
        .px(px(6.0))
        .py(px(2.0))
        .rounded(px(5.0))
        .bg(c(bg))
        .text_color(c(fg))
        .text_size(px(10.5))
        .font_weight(FontWeight::BOLD)
        .line_height(px(15.75))
        .child(sh(ch.text.clone()))
}

fn cell(d: &DayCell) -> gpui::Div {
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
    squeeze(div())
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
                .children(d.chips.iter().map(|ch| keep(chip(ch))))
                .children(d.more.iter().map(|m| div().px(px(4.0)).text_size(px(9.5)).text_color(c(0x7f909a)).child(sh(m.clone())))),
        )
}

fn empty_cell() -> gpui::Div {
    // 枠と同じ余白・線の太さにして（線は透明）、基準の幅を揃える（さもないと空の枠だけ細くなる）
    squeeze(div()).flex_1().w(px(0.0)).p(px(5.0)).border_1().border_color(gpui::transparent_black())
}

impl Render for CalendarView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.bar.settle(cx);
        let m = &self.month;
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
                    .child(select_box(&self.job_label, Some(160.0), 34.0)),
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
            .child(legend_item("失敗", 0xc9564a));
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
            .children(m.summary(&self.job).into_iter().map(|(t, num)| {
                if num {
                    div().mx(px(1.0)).text_size(px(13.0)).font_weight(FontWeight::BOLD).text_color(c(0x0b6d86)).child(sh(t))
                } else {
                    div().child(sh(t))
                }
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
                    row.child(cell(&m.day(n - first + 1, self.view, &self.job, show)))
                };
            }
            rows.push(row.into_any_element());
        }
        let grid = div().flex().flex_col().gap(px(6.0)).h_full().min_h(px(0.0)).pr(px(2.0)).pb(px(3.0)).children(rows);
        div()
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

fn build(_: &mut Window, cx: &mut App) -> AnyView {
    let e = cx.new(|_| CalendarView::new(sample()));
    cx.new(|_| Framed(e)).into()
}

fn build_executed(_: &mut Window, cx: &mut App) -> AnyView {
    let e = cx.new(|_| {
        let mut v = CalendarView::new(sample());
        v.view = View::Executed;
        v
    });
    cx.new(|_| Framed(e)).into()
}

pub fn scenes() -> Vec<Scene> {
    vec![Scene { name: "calendar", build }, Scene { name: "calendar-executed", build: build_executed }]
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
        let cell = m.day(13, View::Both, &None, 4);
        assert!(cell.today);
        let sched_chips = cell.chips.iter().filter(|c| c.kind == ChipKind::Sched).count();
        assert_eq!(sched_chips, n.min(4));
        if n > 4 {
            assert_eq!(cell.more, vec![format!("予定＋{}件", n - 4)]);
        }
        // 実績のみ: 予定の札も定期も出ない
        let cell = m.day(8, View::Executed, &None, 4);
        assert!(cell.chips.iter().all(|c| matches!(c.kind, ChipKind::Ok | ChipKind::Ng | ChipKind::Warn)));
        assert!(cell.chips.iter().any(|c| c.kind == ChipKind::Ng), "12-08 は失敗");
        // 対象で絞る
        let only = Some("j2".to_string());
        let cell = m.day(7, View::Both, &only, 4);
        assert!(cell.chips.iter().all(|c| c.text.contains("在庫一覧")));
        m.today = String::new();
        assert!(!m.day(13, View::Both, &None, 4).today);
    }

    #[test]
    fn summary_counts_follow_the_filter() {
        let m = sample();
        let all = m.summary(&None);
        let num = |v: &[(String, bool)], i: usize| v.iter().filter(|(_, n)| *n).nth(i).map(|(t, _)| t.clone()).unwrap_or_default();
        assert_eq!(num(&all, 0), m.scheduled.len().to_string());
        assert_eq!(num(&all, 1), "あり");
        let none = m.summary(&Some("zzz".into()));
        assert_eq!((num(&none, 0).as_str(), num(&none, 1).as_str()), ("0", "なし"));
    }
}
