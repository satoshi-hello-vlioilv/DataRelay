//! 版と更新履歴（Web の `#version-dialog`。static/app.js の loadVersion・renderChangelog・changelogSections を写す）。
//!
//! 使う問い合わせ: GET /api/version。状態は「すべて開く」だけ。最初の画面に選んだのは、問い合わせが 1 本で状態が少なく、
//! 描く部品（見出し・札・一覧・開閉）が他の画面でも使い回せるため。

use crate::backend::Backend;
use crate::scene::Scene;
use crate::theme::{self, c, size};
use gpui::{div, prelude::*, px, AnyView, App, Context, IntoElement, Render, SharedString, Window};
use serde_json::Value;

/// 更新履歴の 1 版の中の、見出し（【…】）つきの節。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    pub head: String,
    pub items: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub version: String,
    pub title: String,
    pub date: String,
    pub sections: Vec<Section>,
}

impl Entry {
    /// 節の項目の合計（「n件」の表示）。
    pub fn count(&self) -> usize {
        self.sections.iter().map(|s| s.items.len()).sum()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Model {
    pub version: String,
    pub title: String,
    pub released_at: String,
    pub build_version: String,
    pub entries: Vec<Entry>,
}

fn text(v: &Value, key: &str) -> String {
    v.get(key).and_then(Value::as_str).unwrap_or("").to_string()
}

/// changelogSections と同じ。空行で節が切れ、「【見出し】本文」で節が始まり、見出しの無い行は無名の節に入る。
pub fn sections(notes: &[Value]) -> Vec<Section> {
    let mut out: Vec<Section> = Vec::new();
    let mut open = false;
    for n in notes {
        let t = n.as_str().unwrap_or("").trim();
        if t.is_empty() {
            open = false;
            continue;
        }
        if let Some(rest) = t.strip_prefix('【') {
            if let Some((head, body)) = rest.split_once('】') {
                out.push(Section { head: head.to_string(), items: Vec::new() });
                open = true;
                let body = body.trim();
                if let (false, Some(s)) = (body.is_empty(), out.last_mut()) {
                    s.items.push(body.to_string());
                }
                continue;
            }
        }
        if !open {
            out.push(Section { head: String::new(), items: Vec::new() });
            open = true;
        }
        if let Some(s) = out.last_mut() {
            s.items.push(t.to_string());
        }
    }
    out
}

/// /api/version の答えから、画面が使う形へ。
pub fn parse(v: &Value) -> Model {
    let entries = v["changelog"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|e| Entry {
                    version: text(e, "version"),
                    title: text(e, "title"),
                    date: text(e, "date"),
                    sections: sections(e["notes"].as_array().map(Vec::as_slice).unwrap_or(&[])),
                })
                .collect()
        })
        .unwrap_or_default();
    Model {
        version: text(v, "version"),
        title: text(v, "title"),
        released_at: text(v, "released_at"),
        build_version: text(v, "build_version"),
        entries,
    }
}

pub fn load(backend: &Backend) -> Result<Model, String> {
    backend.get("/api/version").map(|v| parse(&v))
}

pub struct VersionView {
    model: Result<Model, String>,
    all_open: bool,
}

impl VersionView {
    pub fn new(model: Result<Model, String>, all_open: bool) -> Self {
        VersionView { model, all_open }
    }
}

fn chip(label: &str, value: &str) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap(px(5.0))
        .px(px(9.0))
        .py(px(3.0))
        .rounded(px(11.0))
        .bg(c(theme::CHIP_BG))
        .text_size(px(size::SMALL))
        .text_color(c(theme::CHIP_TEXT))
        .child(div().child(SharedString::from(label.to_string())))
        .child(div().font_weight(gpui::FontWeight::BOLD).child(SharedString::from(if value.is_empty() {
            "—".to_string()
        } else {
            value.to_string()
        })))
}

fn entry_row(e: &Entry, latest: bool, open: bool) -> impl IntoElement {
    let head = div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .py(px(6.0))
        .child(div().font_weight(gpui::FontWeight::BOLD).text_color(c(theme::BLUE_DARK)).child(SharedString::from(e.version.clone())))
        .children(latest.then(|| {
            div().px(px(6.0)).rounded(px(8.0)).bg(c(theme::OK)).text_color(c(theme::SURFACE)).text_size(px(size::SMALL)).child("最新")
        }))
        .child(div().flex_1().font_weight(gpui::FontWeight::BOLD).child(SharedString::from(e.title.clone())))
        .child(div().text_size(px(size::SMALL)).text_color(c(theme::MUTED)).child(SharedString::from(format!(
            "{}  {}件",
            e.date,
            e.count()
        ))));
    let body = open.then(|| {
        div().flex().flex_col().gap(px(6.0)).pl(px(14.0)).pb(px(8.0)).children(e.sections.iter().map(|s| {
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .children((!s.head.is_empty()).then(|| {
                    div()
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_size(px(size::SMALL))
                        .text_color(c(theme::NAVY))
                        .child(SharedString::from(s.head.clone()))
                }))
                .children(
                    s.items
                        .iter()
                        .map(|i| div().text_size(px(size::SMALL)).text_color(c(theme::TEXT)).child(SharedString::from(format!("・{i}")))),
                )
        }))
    });
    div().flex().flex_col().border_b_1().border_color(c(theme::LINE)).child(head).children(body)
}

impl Render for VersionView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let shell = div()
            .flex()
            .flex_col()
            .size_full()
            .bg(c(theme::SURFACE))
            .text_color(c(theme::TEXT))
            .text_size(px(size::BASE))
            .font_family(theme::font_family());
        match &self.model {
            Err(why) => shell.p(px(20.0)).text_color(c(theme::BAD)).child(SharedString::from(format!("版を読めません: {why}"))),
            Ok(m) => shell
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .px(px(20.0))
                        .py(px(16.0))
                        .border_b_1()
                        .border_color(c(theme::LINE))
                        .child(
                            div()
                                .text_size(px(size::SMALL))
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(c(theme::BLUE))
                                .child("DATARELAY"),
                        )
                        .child(
                            div()
                                .text_size(px(size::TITLE))
                                .font_weight(gpui::FontWeight::BOLD)
                                .child(SharedString::from(format!("{} {}", m.version, m.title))),
                        )
                        .child(div().flex().gap(px(6.0)).child(chip("リリース日", &m.released_at)).child(chip("ビルド", &m.build_version))),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .px(px(20.0))
                        .py(px(8.0))
                        .bg(c(theme::SOFT))
                        .child(div().font_weight(gpui::FontWeight::BOLD).child("更新履歴"))
                        .child(div().text_size(px(size::SMALL)).text_color(c(theme::MUTED)).child(SharedString::from(format!(
                            "全{}版 / 最新 {}",
                            m.entries.len(),
                            m.version
                        )))),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .overflow_hidden()
                        .px(px(20.0))
                        .children(m.entries.iter().enumerate().map(|(i, e)| entry_row(e, i == 0, self.all_open || i == 0))),
                ),
        }
    }
}

fn build_latest(_: &mut Window, cx: &mut App) -> AnyView {
    let model = load(&Backend::new());
    cx.new(|_| VersionView::new(model, false)).into()
}

fn build_all(_: &mut Window, cx: &mut App) -> AnyView {
    let model = load(&Backend::new());
    cx.new(|_| VersionView::new(model, true)).into()
}

pub fn scenes() -> Vec<Scene> {
    vec![Scene { name: "version-latest", build: build_latest }, Scene { name: "version-all", build: build_all }]
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn sections_follow_the_web_rules() {
        let notes = [json!("【追加】一つ目"), json!("二つ目"), json!(""), json!("見出しなし"), json!("【直した】")];
        let s = sections(&notes);
        assert_eq!(s.len(), 3);
        assert_eq!(s[0], Section { head: "追加".into(), items: vec!["一つ目".into(), "二つ目".into()] });
        assert_eq!(s[1], Section { head: String::new(), items: vec!["見出しなし".into()] });
        assert_eq!(s[2], Section { head: "直した".into(), items: vec![] });
    }

    #[test]
    fn real_answer_parses_with_a_latest_entry() {
        let m = load(&Backend::new()).expect("版は読める");
        assert!(!m.version.is_empty());
        assert_eq!(m.entries.first().map(|e| e.version.clone()), Some(m.version.clone()));
    }
}
