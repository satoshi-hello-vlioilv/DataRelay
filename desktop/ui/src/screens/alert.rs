//! 実行の知らせ（Web の `#alert-dialog`。static/app.js の renderAlerts・ALERT_KIND を写す）。
//!
//! 答えの形は GET /api/alerts: `{alerts:[{kind,title,detail,at}], retries:[{jobs,due_at,attempt}]}`。
//! アプリのフォルダーを持つ中身（実行の管理）が要る問い合わせなので、場面の見本は同じ形の JSON から作る（段 3 で窓の中身につなぐ）。

use crate::parts::{self, button, sh, Kind};
use crate::scene::Scene;
use crate::theme::{self, c, size};
use gpui::{div, prelude::*, px, AnyElement, AnyView, App, Context, FontWeight, IntoElement, Render, Window};
use serde_json::{json, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Error,
    Warn,
    Info,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alert {
    pub tone: Tone,
    pub word: &'static str,
    pub title: String,
    pub detail: String,
    pub at: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Retry {
    pub jobs: String,
    pub due_at: String,
    pub attempt: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Model {
    pub retries: Vec<Retry>,
    pub alerts: Vec<Alert>,
}

fn s(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or("").to_string()
}

/// 日時の「T」を空白に（Web の `String(x).replace('T',' ')`）。
fn when(t: &str) -> String {
    t.replacen('T', " ", 1)
}

/// ALERT_KIND と同じ対応。知らない種類はお知らせ。
fn kind(k: &str) -> (Tone, &'static str, u8) {
    match k {
        "error" => (Tone::Error, "要対応", 0),
        "warn" => (Tone::Warn, "注意", 1),
        "update" => (Tone::Info, "新しい版", 2),
        _ => (Tone::Info, "お知らせ", 3),
    }
}

/// 重いものが上、同じ重さなら新しい（後に来た）ものが上（Web の並べ方）。
pub fn parse(v: &Value) -> Model {
    let retries = v["retries"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|x| Retry {
                    jobs: x["jobs"]
                        .as_array()
                        .map(|j| j.iter().filter_map(Value::as_str).collect::<Vec<_>>().join("・"))
                        .unwrap_or_default(),
                    due_at: when(&s(x, "due_at")),
                    attempt: x["attempt"].as_i64().unwrap_or(0),
                })
                .collect()
        })
        .unwrap_or_default();
    let mut rows: Vec<(u8, usize, Alert)> = v["alerts"]
        .as_array()
        .map(|a| {
            a.iter()
                .enumerate()
                .map(|(i, x)| {
                    let (tone, word, rank) = kind(&s(x, "kind"));
                    (rank, i, Alert { tone, word, title: s(x, "title"), detail: s(x, "detail"), at: when(&s(x, "at")) })
                })
                .collect()
        })
        .unwrap_or_default();
    rows.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)));
    Model { retries, alerts: rows.into_iter().map(|r| r.2).collect() }
}

pub struct AlertView {
    model: Model,
}

impl AlertView {
    pub fn new(model: Model) -> Self {
        AlertView { model }
    }
}

fn row(a: &Alert) -> impl IntoElement {
    let (line, bg, pill_fg, pill_bg) = match a.tone {
        Tone::Error => (0xefcdc7, 0xfdf6f5, 0xa4463d, 0xfbe9e6),
        Tone::Warn => (0xe7d6b4, 0xfdfaf4, 0x8a5f19, 0xf7efe0),
        Tone::Info => (0xe2eaee, 0xfbfdfd, 0x6c8089, 0xeef3f5),
    };
    div()
        .flex()
        .items_start()
        .gap(px(10.0))
        .px(px(11.0))
        .py(px(9.0))
        .rounded(px(8.0))
        .border_1()
        .border_color(c(line))
        .bg(c(bg))
        .child(
            div()
                .w(px(74.0))
                .flex_none()
                .py(px(4.0))
                .flex()
                .justify_center()
                .rounded(px(999.0))
                .bg(c(pill_bg))
                .text_size(px(10.0))
                .font_weight(FontWeight::BLACK)
                .text_color(c(pill_fg))
                .child(a.word),
        )
        .child(
            parts::squeeze(div())
                .flex()
                .flex_col()
                .flex_1()
                .gap(px(2.0))
                .child(div().text_size(px(12.0)).font_weight(FontWeight::BOLD).text_color(c(0x22404d)).child(sh(a.title.clone())))
                .child(div().text_size(px(10.5)).line_height(px(16.0)).text_color(c(0x5d7681)).child(sh(a.detail.clone())))
                .child(div().text_size(px(10.0)).text_color(c(0x93a4ab)).child(sh(a.at.clone()))),
        )
}

fn retry_box(r: &[Retry]) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .px(px(12.0))
        .py(px(11.0))
        .rounded(px(9.0))
        .border_1()
        .border_color(c(0xe7d6b4))
        .bg(c(0xfdf9f0))
        .child(
            div()
                .text_size(px(12.0))
                .font_weight(FontWeight::BOLD)
                .text_color(c(0x7a5a18))
                .child(sh(format!("取り直しを待っています（{}件）", r.len()))),
        )
        .children(r.iter().map(|x| {
            div()
                .flex()
                .flex_wrap()
                .items_baseline()
                .gap(px(8.0))
                .text_size(px(11.5))
                .text_color(c(0x5d7681))
                .child(sh(x.jobs.clone()))
                .child(div().text_size(px(size::SMALL)).text_color(c(0x8a5f19)).child(sh(format!("{} に実行", x.due_at))))
                .child(div().text_size(px(10.0)).text_color(c(0x93a4ab)).child(sh(format!("{}回目", x.attempt))))
        }))
        .child(div().flex().child(button("取り直しをやめる", Kind::Secondary, true)))
}

impl gpui::EventEmitter<crate::parts::Closed> for AlertView {}

impl Render for AlertView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let m = &self.model;
        let body = div().flex().flex_col().gap(px(12.0)).children((!m.retries.is_empty()).then(|| retry_box(&m.retries))).child(
            if m.alerts.is_empty() {
                div().text_size(px(12.0)).text_color(c(theme::MUTED)).child("未確認の知らせはありません。").into_any_element()
            } else {
                div().flex().flex_col().gap(px(6.0)).children(m.alerts.iter().map(row)).into_any_element()
            },
        );
        let foot: AnyElement = parts::foot_row(vec![
            button("すべて確認済みにする", Kind::Secondary, false).into_any_element(),
            button("閉じる", Kind::Primary, false).into_any_element(),
        ]);
        parts::dialog(parts::modal_with_close(
            760.0,
            "実行の知らせ",
            "確認が必要なこと",
            body,
            Some(foot),
            Some(Box::new(cx.listener(|_, _, _, cx| cx.emit(parts::Closed)))),
        ))
    }
}

fn sample() -> Value {
    json!({
        "retries": [{"jobs": ["受注明細", "在庫一覧"], "due_at": "2026-12-13T06:30:00", "attempt": 2}],
        "alerts": [
            {"kind": "info", "title": "自動実行を再開しました", "detail": "停止していた予定を、今日の分から続けます。", "at": "2026-12-13T05:50:12"},
            {"kind": "error", "title": "受注明細：Navigator に接続できません", "detail": "接続情報を確かめてください。パスワードが変わっている可能性があります。次の自動実行まで取り直します。", "at": "2026-12-13T06:02:40"},
            {"kind": "warn", "title": "在庫一覧：出力先の空きが少なくなっています", "detail": "共有フォルダーの空きが 2 GB を切りました。", "at": "2026-12-13T06:10:03"},
            {"kind": "update", "title": "新しい版 2.162.0 があります", "detail": "配布の場所に新しい版が置かれました。", "at": "2026-12-13T06:20:00"}
        ]
    })
}

fn build(_: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|_| AlertView::new(parse(&sample()))).into()
}

fn build_empty(_: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|_| AlertView::new(parse(&json!({"alerts": [], "retries": []})))).into()
}

pub fn scenes() -> Vec<Scene> {
    vec![Scene { name: "alert", build }, Scene { name: "alert-empty", build: build_empty }]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heavier_first_then_newer_first() {
        let m = parse(&json!({"alerts": [
            {"kind":"info","title":"a","detail":"","at":"2026-01-01T00:00:00"},
            {"kind":"error","title":"b","detail":"","at":""},
            {"kind":"error","title":"c","detail":"","at":""},
            {"kind":"warn","title":"d","detail":"","at":""}]}));
        let t: Vec<&str> = m.alerts.iter().map(|a| a.title.as_str()).collect();
        assert_eq!(t, ["c", "b", "d", "a"]);
        assert_eq!(m.alerts[3].at, "2026-01-01 00:00:00");
        assert_eq!(m.alerts[0].word, "要対応");
    }

    #[test]
    fn retries_join_job_names_and_unknown_kind_is_info() {
        let m = parse(
            &json!({"retries":[{"jobs":["x","y"],"due_at":"2026-01-01T09:00:00","attempt":3}],"alerts":[{"kind":"???","title":"t"}]}),
        );
        assert_eq!(m.retries[0], Retry { jobs: "x・y".into(), due_at: "2026-01-01 09:00:00".into(), attempt: 3 });
        assert_eq!((m.alerts[0].tone, m.alerts[0].word), (Tone::Info, "お知らせ"));
    }
}
