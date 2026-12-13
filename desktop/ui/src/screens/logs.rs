//! ログ・診断の面（Web の `#logs`。static/app.js の「ログ・診断」の塊＝`loadLog`・`paintLogRuns`・`paintLogRun`・`paintMonitor`・`paintDiagChip` を写す）。
//!
//! 上の帯（アプリ監視・事前診断）、左に実行の記録（日ごと・失敗だけ）、右に選んだ実行のログ。読み解き（model）は `logmodel.rs`（GPUI なし。Web と同じ答えを試験で確かめる）。
//!
//! この段で動くもの: 実行の選び・「失敗だけ」・報告用にコピー・全文コピー・読み直し（`/api/log`）。
//! この段で見た目だけのもの: 検索の入力欄と種類・レベルの選び（入力・選ぶ動きは段 5）、「消す」「その他」の中の操作（取り消せない操作なので、窓へつなぐ段 5 で確認の枠と一緒に）、診断を実行・アプリ監視の詳細の小窓。

use super::logmodel::{self as lm, Entry, ReportParts, Run, RunKind};
use crate::backend::Backend;
use crate::parts::{self, checkbox, keep, mono_font, pill, select_box, sh, squeeze, tool_button, Kind, Tone, VBar};
use crate::scene::Scene;
use crate::theme::{self, c, size};
use gpui::{div, prelude::*, px, AnyView, App, ClipboardItem, Context, FontWeight, IntoElement, Render, Window};

/// 帯の「アプリ監視」（`paintMonitor` が出す字の元）。
#[derive(Clone, Debug, Default)]
pub struct Monitor {
    pub alive: bool,
    pub pid: Option<u64>,
    pub bits: Option<u32>,
    pub latency_ms: Option<u64>,
    pub restarts: u64,
}

impl Monitor {
    /// (札の色の名前, 札の字)。`alive` なら正常、そうでなければ起こし直し中。
    pub fn status(&self) -> (Tone, &'static str) {
        if self.alive {
            (Tone::Ok, "正常")
        } else {
            (Tone::Warn, "起こし直し中")
        }
    }

    /// 帯の字（`mon-facts`）。
    pub fn facts(&self) -> String {
        if !self.alive {
            return "中身が答えていません。窓が起こし直しています。".into();
        }
        [
            self.pid.map(|p| format!("中身 pid {p}")),
            self.bits.map(|b| format!("Python {b}bit")),
            self.latency_ms.map(|l| format!("往復 {l}ms")),
            Some(format!("起こし直し {}回", self.restarts)),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ")
    }
}

/// 事前診断の札（`paintDiagChip`）。まだ診断していなければ「事前診断 まだ」。
#[derive(Clone, Debug)]
pub struct DiagChip {
    pub label: String,
    pub tone: Tone,
}

impl DiagChip {
    pub fn not_yet() -> Self {
        DiagChip { label: "事前診断 まだ".into(), tone: Tone::Plain }
    }

    /// `ok`・警告の数・エラーの数から。
    pub fn from_counts(ok: bool, warning: u64, error: u64) -> Self {
        if ok {
            if warning > 0 {
                DiagChip { label: format!("事前診断 注意 {warning}"), tone: Tone::Warn }
            } else {
                DiagChip { label: "事前診断 OK".into(), tone: Tone::Ok }
            }
        } else {
            DiagChip { label: format!("事前診断 要修正 {error}"), tone: Tone::Ng }
        }
    }
}

const DIAG_FACTS: &str = "接続・API・RNE の置き場をまとめて確かめます";
/// 1 つの実行の行を描く上限（全部を毎回描くと、何万行のログで重くなる。段 4 で `list` に替える）。
const MAX_LINES: usize = 2000;

pub struct LogsView {
    runs: Vec<Run>,
    selected: String,
    only_bad: bool,
    monitor: Monitor,
    diag: DiagChip,
    /// 「今日」（`YYYY-MM-DD`）。日の見出しの「今日」に使う
    today: String,
    list_bar: VBar,
    lines_bar: VBar,
    /// 環境の欄（報告用にコピーに入る）
    env: Vec<(String, String)>,
}

impl LogsView {
    pub fn new(text: &str, monitor: Monitor, diag: DiagChip, today: &str) -> Self {
        let runs = lm::build_runs(&lm::parse_entries(text));
        let selected = runs.iter().find(|r| r.kind == RunKind::Run).or(runs.first()).map(|r| r.key.clone()).unwrap_or_default();
        LogsView {
            runs,
            selected,
            only_bad: false,
            monitor,
            diag,
            today: today.to_string(),
            list_bar: VBar::new(),
            lines_bar: VBar::new(),
            env: vec![],
        }
    }

    /// 中身（`/api/log`）から読み直す（`loadLog`）。選んでいた実行は、あれば残す。
    pub fn reload(&mut self, backend: &Backend) {
        let text = backend.get("/api/log").ok().and_then(|v| v["text"].as_str().map(str::to_string)).unwrap_or_default();
        self.runs = lm::build_runs(&lm::parse_entries(&text));
        if !self.runs.iter().any(|r| r.key == self.selected) {
            self.selected =
                self.runs.iter().find(|r| r.kind == RunKind::Run).or(self.runs.first()).map(|r| r.key.clone()).unwrap_or_default();
        }
    }

    pub fn select_index(&mut self, i: usize) {
        if let Some(r) = self.runs.get(i) {
            self.selected = r.key.clone();
        }
    }

    pub fn set_env(&mut self, env: Vec<(String, String)>) {
        self.env = env;
    }

    fn selected_run(&self) -> Option<&Run> {
        self.runs.iter().find(|r| r.key == self.selected)
    }

    /// 左の一覧に出す実行（「失敗だけ」なら、失敗・中断だけ）。
    fn shown_runs(&self) -> Vec<&Run> {
        self.runs
            .iter()
            .filter(|r| !self.only_bad || (r.kind == RunKind::Run && (r.state == "ng" || r.failed > 0 || r.state == "cancelled")))
            .collect()
    }

    fn report(&self, parts: ReportParts) -> Option<String> {
        self.selected_run().map(|r| lm::report_text(r, parts, Some(&self.env), 3))
    }
}

/// `YYYY-MM-DD` → 「MM/DD」（日の見出し）。
fn day_label(ts: &str) -> String {
    let d = ts.get(..10).unwrap_or("");
    if d.is_empty() {
        "時刻なし".into()
    } else {
        d.get(5..).unwrap_or("").replace('-', "/")
    }
}

fn run_item(r: &Run, on: bool) -> gpui::Stateful<gpui::Div> {
    let (tone_name, label) = lm::run_state(r);
    let ng = tone_name == "ng";
    let other = tone_name == "n";
    let time = r.ts.get(11..16).unwrap_or("");
    let sub = if r.kind == RunKind::Run {
        format!(
            "{}{}{}",
            r.seconds.map_or(String::new(), |s| format!("{s}秒")),
            if r.rows > 0.0 { format!(" · {}行", lm::thousands(r.rows)) } else { String::new() },
            if r.issues > 0 { format!(" · エラー・注意 {}", r.issues) } else { String::new() },
        )
    } else {
        format!("{}行", r.entries.len())
    };
    let bg = if on {
        if ng {
            0xfdf1ef
        } else {
            0xe8f4f6
        }
    } else if other {
        0xfafcfc
    } else {
        theme::SURFACE
    };
    let line = if on {
        0x9fcbd6
    } else if ng {
        0xf0d3ce
    } else {
        0xe6edf0
    };
    div()
        .id(sh(format!("run-{}", r.key)))
        .relative()
        .flex_none()
        .flex()
        .flex_col()
        .gap(px(2.0))
        .px(px(10.0))
        .py(px(8.0))
        .rounded(px(8.0))
        .border_1()
        .border_color(c(line))
        .bg(c(bg))
        .overflow_hidden()
        .cursor_pointer()
        .when(on, |d| d.child(div().absolute().left_0().top_0().bottom_0().w(px(3.0)).bg(c(if ng { theme::BAD } else { theme::BLUE }))))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(keep(div()).font_family(mono_font()).text_size(px(12.5)).text_color(c(0x33505c)).child(sh(time)))
                .child(keep(div()).text_size(px(10.5)).text_color(c(theme::MUTED)).child(if r.kind == RunKind::Run {
                    sh(lm::trigger_name(&r.trigger))
                } else {
                    sh("記録")
                }))
                .child(div().flex_1())
                .child(pill(&label, Tone::from_name(tone_name), true)),
        )
        .child(
            parts::ellipsis(div()).text_size(px(12.5)).font_weight(FontWeight::BOLD).text_color(c(theme::NAVY)).child(sh(lm::run_title(r))),
        )
        .child(div().text_size(px(size::SMALL)).text_color(c(theme::MUTED)).child(sh(sub)))
}

fn job_chip(j: &lm::Job) -> gpui::Div {
    let (tone, label) = match j.state.as_str() {
        "ok" => (Tone::Ok, "成功"),
        "ng" => (Tone::Ng, "失敗"),
        _ => (Tone::Run, "途中"),
    };
    let tail = if j.state == "ng" { Some(j.error.clone()) } else { j.rows.map(|v| format!("{}行", lm::thousands(v))) };
    let ng = j.state == "ng";
    keep(div())
        .flex()
        .items_center()
        .gap(px(6.0))
        .max_w_full()
        .pl(px(4.0))
        .pr(px(8.0))
        .py(px(3.0))
        .rounded(px(7.0))
        .border_1()
        .border_color(c(if ng { 0xf0d3ce } else { 0xe6edf0 }))
        .bg(c(if ng { 0xfdf6f5 } else { theme::SURFACE }))
        .text_size(px(12.0))
        .child(pill(label, tone, true).px(px(7.0)).py(px(2.0)))
        .child(div().font_weight(FontWeight::BOLD).text_color(c(theme::NAVY)).child(sh(j.name.clone())))
        .children(tail.map(|t| {
            parts::ellipsis(div()).text_size(px(size::SMALL)).text_color(c(if ng { 0xa5372c } else { theme::MUTED })).child(sh(t))
        }))
}

fn log_line(e: &Entry) -> gpui::Div {
    let (bg, fg, lv) = match e.level.as_str() {
        "ERROR" => (Some(0x4a1f1f), 0xffd9d4, 0xff9b8f),
        "WARNING" => (Some(0x3f3418), 0xfde9b8, 0xf3c55b),
        _ => (None, 0xd7e6ec, 0xd7e6ec),
    };
    let ts = format!("{}{}", e.ts.get(11..).unwrap_or(""), if e.ms.is_empty() { String::new() } else { format!(",{}", e.ms) });
    div()
        .flex()
        .gap(px(8.0))
        .px(px(12.0))
        .py(px(1.0))
        .text_color(c(fg))
        .when_some(bg, |d, b| d.bg(c(b)))
        .child(keep(div()).w(px(100.0)).text_color(c(0x7fa3b3)).child(sh(ts)))
        .child(keep(div()).w(px(66.0)).font_weight(FontWeight::BLACK).text_color(c(lv)).child(sh(if e.level == "INFO" {
            String::new()
        } else {
            e.level.clone()
        })))
        .child(squeeze(div()).flex_1().child(sh(e.msg.clone())))
}

impl Render for LogsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.list_bar.settle(cx);
        self.lines_bar.settle(cx);
        let (mon_tone, mon_label) = self.monitor.status();
        let band = keep(div())
            .flex()
            .items_center()
            .gap(px(10.0))
            .px(px(12.0))
            .py(px(7.0))
            .bg(c(theme::SURFACE))
            .border_1()
            .border_color(c(theme::LINE))
            .rounded(px(10.0))
            .child({
                let (bg, fg) = mon_tone.colors();
                keep(div())
                    .px(px(11.0))
                    .py(px(5.0))
                    .rounded(px(999.0))
                    .bg(c(bg))
                    .text_color(c(fg))
                    .text_size(px(size::SMALL))
                    .font_weight(FontWeight::BLACK)
                    .child(mon_label)
            })
            .child(parts::ellipsis(div()).text_size(px(12.0)).text_color(c(0x4d6670)).child(sh(self.monitor.facts())))
            .child(keep(div()).w(px(1.0)).h(px(18.0)).bg(c(0xd7e0e5)))
            .child(pill(&self.diag.label, self.diag.tone, false))
            .child(parts::ellipsis(div()).text_size(px(12.0)).text_color(c(0x4d6670)).child(DIAG_FACTS))
            .child(div().flex_1())
            .child(tool_button("診断を実行", Kind::Secondary))
            .child(keep(div()).text_size(px(12.0)).font_weight(FontWeight::BOLD).text_color(c(theme::BLUE)).child("アプリ監視の詳細 ▾"));

        // ---- 左: 実行の記録 ----
        let shown = self.shown_runs();
        let run_count = self.runs.iter().filter(|r| r.kind == RunKind::Run).count();
        let mut items: Vec<gpui::AnyElement> = Vec::new();
        let mut day = String::new();
        for r in &shown {
            let d = r.ts.get(..10).unwrap_or("").to_string();
            if d != day {
                day = d.clone();
                let today = if d == self.today { "今日 " } else { "" };
                items.push(
                    div()
                        .flex_none()
                        .px(px(6.0))
                        .pt(px(6.0))
                        .pb(px(2.0))
                        .text_size(px(size::SMALL))
                        .font_weight(FontWeight::BLACK)
                        .text_color(c(theme::MUTED))
                        .child(sh(format!("{today}{}", day_label(&d))))
                        .into_any_element(),
                );
            }
            let key = r.key.clone();
            items.push(
                run_item(r, r.key == self.selected)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.selected = key.clone();
                        cx.notify();
                    }))
                    .into_any_element(),
            );
        }
        let list: gpui::AnyElement = if items.is_empty() {
            div()
                .p(px(24.0))
                .text_center()
                .text_color(c(theme::MUTED))
                .child(if self.only_bad { "失敗した実行はありません" } else { "ログはまだありません" })
                .into_any_element()
        } else {
            div().flex().flex_col().gap(px(4.0)).p(px(6.0)).children(items).into_any_element()
        };
        let runs_panel = keep(div())
            .flex()
            .flex_col()
            .w(px(340.0))
            .min_h(px(0.0))
            .bg(c(theme::SURFACE))
            .border_1()
            .border_color(c(theme::LINE))
            .rounded(px(10.0))
            .overflow_hidden()
            .child(
                keep(div())
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .px(px(12.0))
                    .pt(px(10.0))
                    .pb(px(8.0))
                    .border_b_1()
                    .border_color(c(0xeef3f5))
                    .child(div().text_size(px(14.0)).font_weight(FontWeight::BOLD).text_color(c(theme::NAVY)).child("実行の記録"))
                    .child(div().text_size(px(size::SMALL)).text_color(c(theme::MUTED)).child(sh(format!("{run_count}件・新しい順"))))
                    .child(div().flex_1())
                    .child(
                        div()
                            .id("only-bad")
                            .cursor_pointer()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(0x33505c))
                            .child(checkbox("失敗だけ", self.only_bad))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.only_bad = !this.only_bad;
                                cx.notify();
                            })),
                    ),
            )
            .child(self.list_bar.wrap("lg-runs", list));

        // ---- 右: 選んだ実行のログ ----
        let detail: gpui::AnyElement = match self.selected_run() {
            None => div().flex_1().p(px(24.0)).text_color(c(theme::MUTED)).child("ログはまだありません").into_any_element(),
            Some(r) => {
                let (tone_name, label) = lm::run_state(r);
                let title = if r.kind == RunKind::Run { format!("実行指令 {}", r.no) } else { "その他の記録".into() };
                let sub = [
                    r.ts.clone(),
                    if r.kind == RunKind::Run { lm::trigger_name(&r.trigger) } else { String::new() },
                    lm::run_title(r),
                    if r.kind == RunKind::Run { r.seconds.map_or(String::new(), |s| format!("{s}秒")) } else { String::new() },
                ]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" · ");
                let full_text = r.entries.iter().flat_map(|e| e.raw.iter().cloned()).collect::<Vec<_>>().join("\n");
                let dh =
                    keep(div())
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .px(px(12.0))
                        .py(px(8.0))
                        .border_b_1()
                        .border_color(c(0xe6edf0))
                        .child(
                            squeeze(div())
                                .flex()
                                .flex_col()
                                .gap(px(1.0))
                                .child(div().text_size(px(14.0)).font_weight(FontWeight::BOLD).text_color(c(theme::NAVY)).child(sh(title)))
                                .child(parts::ellipsis(div()).text_size(px(11.5)).text_color(c(0x4d6670)).child(sh(sub))),
                        )
                        .child(pill(&label, Tone::from_name(tone_name), false))
                        .child(div().flex_1())
                        .child(div().id("report-copy").cursor_pointer().child(tool_button("報告用にコピー", Kind::Primary)).on_click(
                            cx.listener(|this, _, _, cx| {
                                if let Some(t) = this.report(ReportParts { summary: true, env: true, issues: true, full: false }) {
                                    cx.write_to_clipboard(ClipboardItem::new_string(t));
                                }
                            }),
                        ))
                        .child(
                            div().id("copy-run").cursor_pointer().child(tool_button("全文コピー", Kind::Secondary)).on_click(
                                cx.listener(move |_, _, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(full_text.clone()))),
                            ),
                        )
                        .child(tool_button("消す", Kind::Danger));
                let jobs = (!r.jobs.is_empty()).then(|| {
                    keep(div())
                        .flex()
                        .flex_wrap()
                        .gap(px(6.0))
                        .px(px(12.0))
                        .py(px(7.0))
                        .max_h(px(96.0))
                        .overflow_hidden()
                        .border_b_1()
                        .border_color(c(0xe6edf0))
                        .children(r.jobs.iter().map(job_chip))
                });
                let issues = r.issues;
                let tools = keep(div())
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .px(px(12.0))
                    .py(px(7.0))
                    .border_b_1()
                    .border_color(c(0xe6edf0))
                    .child(
                        keep(div())
                            .w(px(420.0))
                            .h(px(30.0))
                            .flex()
                            .items_center()
                            .px(px(8.0))
                            .rounded(px(6.0))
                            .border_1()
                            .border_color(c(theme::FIELD_LINE))
                            .bg(c(theme::SURFACE))
                            .text_size(px(12.0))
                            .text_color(c(0x9aa9b2))
                            .child("対象名・工程・エラーの言葉で探す"),
                    )
                    .child(select_box("すべての種類", Some(135.0), 30.0))
                    .child(select_box("すべてのレベル", Some(150.0), 30.0))
                    .child(div().text_size(px(size::SMALL)).text_color(c(theme::MUTED)).child(sh(format!(
                        "{} / {}行",
                        lm::thousands(r.entries.len() as f64),
                        lm::thousands(r.entries.len() as f64)
                    ))))
                    .child(div().flex_1())
                    .children((issues > 0).then(|| tool_button(&format!("↓ エラー・注意へ（{issues}）"), Kind::Secondary)))
                    .child(tool_button("その他 ▾", Kind::Secondary));
                let clipped = r.entries.len() > MAX_LINES;
                let lines = div().flex().flex_col().py(px(6.0)).children(r.entries.iter().take(MAX_LINES).map(log_line)).children(
                    clipped.then(|| {
                        div()
                            .px(px(12.0))
                            .py(px(4.0))
                            .text_color(c(0x7fa3b3))
                            .child(sh(format!("… 以降 {} 行は省略（全文コピーで写せます）", r.entries.len() - MAX_LINES)))
                    }),
                );
                let body = div()
                    .flex_1()
                    .min_h(px(0.0))
                    .flex()
                    .flex_col()
                    .bg(c(0x0f2430))
                    .font_family(mono_font())
                    .text_size(px(12.0))
                    .line_height(px(18.6))
                    .child(self.lines_bar.wrap("lg-lines", lines));
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .min_h(px(0.0))
                    .flex()
                    .flex_col()
                    .child(dh)
                    .children(jobs)
                    .child(tools)
                    .child(body)
                    .into_any_element()
            }
        };
        let detail_panel = squeeze(div())
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.0))
            .bg(c(theme::SURFACE))
            .border_1()
            .border_color(c(theme::LINE))
            .rounded(px(10.0))
            .overflow_hidden()
            .child(detail);

        div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .size_full()
            .pb(px(0.0))
            .child(band)
            .child(squeeze(div()).flex().flex_1().min_h(px(0.0)).gap(px(8.0)).child(runs_panel).child(detail_panel))
    }
}

fn sample() -> String {
    std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/ui-compare/gpui-stage3/fixtures/log.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v["text"].as_str().map(str::to_string))
        .unwrap_or_default()
}

fn healthy() -> Monitor {
    Monitor { alive: true, pid: Some(5124), bits: Some(64), latency_ms: Some(8), restarts: 0 }
}

struct Framed(gpui::Entity<LogsView>);

impl Render for Framed {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        framed_entity(&self.0)
    }
}

fn framed_entity(v: &gpui::Entity<LogsView>) -> impl IntoElement {
    parts::app_frame(
        crate::screens::appbar::bar(&crate::screens::appbar::Appbar::idle("2.165.0", "logs"), None),
        "設定を読み込みました／変更はすべて自動で保存されます",
        v.clone(),
    )
}

fn build(_: &mut Window, cx: &mut App) -> AnyView {
    // 6 時の実行（失敗あり）を選んだ姿（Web の撮影と同じ）
    let mut v = LogsView::new(&sample(), healthy(), DiagChip::not_yet(), "2026-12-13");
    v.select_index(3);
    let e = cx.new(|_| v);
    cx.new(|_| Framed(e)).into()
}

fn build_bad(_: &mut Window, cx: &mut App) -> AnyView {
    let mut v = LogsView::new(&sample(), Monitor { alive: false, ..healthy() }, DiagChip::from_counts(false, 1, 2), "2026-12-13");
    v.only_bad = true;
    v.select_index(0);
    let e = cx.new(|_| v);
    cx.new(|_| Framed(e)).into()
}

pub fn scenes() -> Vec<Scene> {
    vec![Scene { name: "logs", build }, Scene { name: "logs-bad", build: build_bad }]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monitor_and_diag_texts_follow_the_web() {
        let m = healthy();
        assert_eq!(m.status().1, "正常");
        assert_eq!(m.facts(), "中身 pid 5124 · Python 64bit · 往復 8ms · 起こし直し 0回");
        let down = Monitor { alive: false, ..m };
        assert_eq!(down.status().1, "起こし直し中");
        assert_eq!(DiagChip::from_counts(true, 0, 0).label, "事前診断 OK");
        assert_eq!(DiagChip::from_counts(true, 2, 0).label, "事前診断 注意 2");
        assert_eq!(DiagChip::from_counts(false, 0, 3).label, "事前診断 要修正 3");
    }

    #[test]
    fn only_bad_keeps_failed_and_cancelled_runs() {
        let mut v = LogsView::new(&sample(), healthy(), DiagChip::not_yet(), "2026-12-13");
        let all = v.shown_runs().len();
        v.only_bad = true;
        let bad = v.shown_runs();
        assert!(bad.len() < all && !bad.is_empty());
        assert!(bad.iter().all(|r| r.kind == RunKind::Run && (r.state == "ng" || r.failed > 0 || r.state == "cancelled")));
    }

    #[test]
    fn day_labels_follow_the_web() {
        assert_eq!(day_label("2026-10-11 07:50:00"), "10/11");
        assert_eq!(day_label(""), "時刻なし");
    }
}
