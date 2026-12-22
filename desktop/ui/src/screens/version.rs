//! 版と更新履歴（Web の `#version-dialog`。static/app.js の loadVersion・renderChangelog・changelogSections を写す）。
//!
//! 使う問い合わせ: GET /api/version。状態は「すべて開く」だけ。最初の画面に選んだのは、問い合わせが 1 本で状態が少なく、
//! 描く部品（見出し・札・一覧・開閉）が他の画面でも使い回せるため。

use crate::backend::Backend;
use crate::parts::{self, button, close_x, ellipsis, keep, sh, squeeze, Kind, VBar};
use crate::scene::Scene;
use crate::theme::{self, c, size};
use gpui::{
    div, linear_color_stop, linear_gradient, prelude::*, px, relative, rgba, AnyView, App, Context, FontWeight, IntoElement, Render, Window,
};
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
    bar: VBar,
}

impl VersionView {
    pub fn new(model: Result<Model, String>, all_open: bool) -> Self {
        VersionView { model, all_open, bar: VBar::new() }
    }

    /// 「すべて開く」（true）／「先頭だけ開く」（false）。
    pub fn set_all_open(&mut self, all: bool, cx: &mut Context<Self>) {
        if self.all_open != all {
            self.all_open = all;
            cx.notify();
        }
    }
}

/// 版の札（`.vchip`。濃い帯の上に載るので地は白の透け）。
fn vchip(label: &str, value: &str) -> impl IntoElement {
    div()
        .flex()
        .items_baseline()
        .gap(px(6.0))
        .px(px(11.0))
        .py(px(3.0))
        .rounded(px(999.0))
        .bg(rgba(0xffffff1c))
        .border_1()
        .border_color(rgba(0xffffff33))
        .child(div().text_size(px(10.0)).font_weight(FontWeight::EXTRA_BOLD).text_color(c(0xa9d8e2)).child(sh(label)))
        .child(div().text_size(px(11.5)).text_color(c(0xeaf7fa)).child(sh(if value.is_empty() { "—" } else { value })))
}

fn entry_row(e: &Entry, latest: bool, open: bool) -> impl IntoElement {
    let head = div()
        .flex()
        .items_center()
        .gap(px(10.0))
        .px(px(13.0))
        .py(px(10.0))
        .when(open, |d| d.bg(c(0xf6fafb)).border_b_1().border_color(c(0xeef3f5)))
        .child(
            keep(div())
                .px(px(11.0))
                .py(px(5.0))
                .rounded(px(999.0))
                .bg(c(0xe6f3f6))
                .text_size(px(12.0))
                .font_weight(FontWeight::BLACK)
                .text_color(c(0x0b6d86))
                .child(sh(e.version.clone())),
        )
        .children(latest.then(|| {
            keep(div())
                .px(px(9.0))
                .py(px(4.0))
                .rounded(px(999.0))
                .bg(c(0x16805d))
                .text_color(c(theme::SURFACE))
                .text_size(px(10.0))
                .font_weight(FontWeight::BLACK)
                .child("いまの版")
        }))
        .child(
            ellipsis(div())
                .flex_1()
                .text_size(px(size::BASE))
                .font_weight(FontWeight::EXTRA_BOLD)
                .text_color(c(0x22404d))
                .child(sh(e.title.clone())),
        )
        .child(
            keep(div())
                .flex()
                .items_center()
                .gap(px(9.0))
                .child(div().text_size(px(size::SMALL)).text_color(c(0x8494a0)).child(sh(e.date.clone())))
                .child(
                    div()
                        .px(px(8.0))
                        .py(px(3.0))
                        .rounded(px(999.0))
                        .bg(c(0xeef3f5))
                        .text_size(px(10.5))
                        .text_color(c(0x7d8f9a))
                        .child(sh(format!("{}件", e.count()))),
                ),
        );
    let body = open.then(|| {
        div().flex().flex_col().gap(px(10.0)).px(px(13.0)).pt(px(4.0)).pb(px(12.0)).children(e.sections.iter().map(|s| {
            div()
                .flex()
                .flex_col()
                .pl(px(11.0))
                .border_l_4()
                .border_color(c(0xd9e6eb))
                .children((!s.head.is_empty()).then(|| {
                    div()
                        .mt(px(8.0))
                        .mb(px(5.0))
                        .text_size(px(12.5))
                        .font_weight(FontWeight::BLACK)
                        .text_color(c(0x0b5f77))
                        .child(sh(s.head.clone()))
                }))
                .child(div().flex().flex_col().gap(px(5.0)).children(s.items.iter().map(|i| {
                    div()
                        .flex()
                        .gap(px(6.0))
                        .text_size(px(12.0))
                        .line_height(px(20.0))
                        .text_color(c(0x425661))
                        .child(div().flex_none().child("・"))
                        .child(squeeze(div()).flex_1().child(sh(i.clone())))
                })))
        }))
    });
    div()
        .flex()
        .flex_col()
        .rounded(px(10.0))
        .border_1()
        .border_color(c(if latest { 0xb6dbe4 } else { theme::LINE }))
        .bg(c(theme::SURFACE))
        .overflow_hidden()
        .child(head)
        .children(body)
}

impl gpui::EventEmitter<crate::parts::Closed> for VersionView {}

impl Render for VersionView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.bar.settle(cx);
        let m = match &self.model {
            Err(why) => {
                return parts::dialog(
                    div()
                        .p(px(20.0))
                        .rounded(px(12.0))
                        .bg(c(theme::SURFACE))
                        .text_color(c(theme::BAD))
                        .child(sh(format!("版を読めません: {why}"))),
                )
            }
            Ok(m) => m,
        };
        let hero = div()
            .flex()
            .items_start()
            .gap(px(14.0))
            .pl(px(22.0))
            .pr(px(14.0))
            .pt(px(18.0))
            .pb(px(15.0))
            .rounded_t(px(12.0))
            .bg(linear_gradient(115.0, linear_color_stop(c(0x153247), 0.0), linear_color_stop(c(0x1e6079), 1.0)))
            .text_color(c(theme::SURFACE))
            .child(
                squeeze(div())
                    .flex()
                    .flex_col()
                    .flex_1()
                    .child(div().text_size(px(10.0)).font_weight(FontWeight::BLACK).text_color(c(0xa9d8e2)).child("DATARELAY"))
                    .child(
                        div().mt(px(4.0)).text_size(px(25.0)).font_weight(FontWeight::BOLD).child(sh(format!("{} {}", m.version, m.title))),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(px(7.0))
                            .mt(px(11.0))
                            .child(vchip("リリース日", &m.released_at))
                            .child(vchip("ビルド", &m.build_version)),
                    ),
            )
            .child(parts::clickable_x(
                close_x().text_color(c(0xcfe6ec)),
                Some(Box::new(cx.listener(|_, _, _, cx| cx.emit(parts::Closed)))),
            ));
        let bar = div()
            .flex()
            .items_center()
            .gap(px(10.0))
            .px(px(22.0))
            .py(px(9.0))
            .border_b_1()
            .border_color(c(theme::LINE))
            .bg(c(0xf7fafb))
            .child(div().font_weight(FontWeight::BOLD).text_color(c(0x22404d)).child("更新履歴"))
            .child(div().text_size(px(size::SMALL)).text_color(c(theme::MUTED)).child(sh(format!(
                "全{}版 / いまの版 {}",
                m.entries.len(),
                m.version
            ))))
            .child(
                div()
                    .ml_auto()
                    .flex()
                    .gap(px(6.0))
                    .child(
                        button("すべて開く", Kind::Secondary, true)
                            .id("version-expand")
                            .on_click(cx.listener(|v, _, _, cx| v.set_all_open(true, cx))),
                    )
                    .child(
                        button("先頭だけ開く", Kind::Secondary, true)
                            .id("version-collapse")
                            .on_click(cx.listener(|v, _, _, cx| v.set_all_open(false, cx))),
                    ),
            );
        let list = div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .pl(px(22.0))
            .pr(px(22.0))
            .pt(px(14.0))
            .pb(px(20.0))
            .children(m.entries.iter().enumerate().map(|(i, e)| entry_row(e, i == 0, self.all_open || i == 0)));
        let card = div()
            .flex()
            .flex_col()
            .w(px(880.0))
            .max_w(relative(0.94))
            .max_h(relative(0.88))
            .overflow_hidden()
            .rounded(px(12.0))
            .bg(c(theme::SURFACE))
            .shadow_lg()
            .child(hero)
            .child(bar)
            .child(self.bar.wrap("version-changelog", list));
        parts::dialog(card)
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
