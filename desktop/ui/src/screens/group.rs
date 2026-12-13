//! グループの道筋を入れる小窓（Web の `#group-dialog`。static/app.js の askGroup・groupParts・groupLeaf・groupColor を写す）。
//!
//! 中身は、あるグループの札（1 回で選べる）と、名前の入力欄。道筋は「親/子」のように `/` で区切り、5 階層まで。

use crate::parts::{self, button, field, hint, sh, Kind};
use crate::scene::Scene;
use crate::theme::{self, c};
use gpui::{div, prelude::*, px, rgb, AnyView, App, Context, IntoElement, Render, Window};

pub const SEP: char = '/';
pub const DEPTH: usize = 5;
/// 先頭の道筋ごとに 1 色（app.js の GROUP_COLORS）。道筋なしは灰。
pub const COLORS: [u32; 8] = [0x0f8a8f, 0x4a67c9, 0xb5730f, 0x8a55b3, 0x2f8f4e, 0xc0507a, 0x5b7f99, 0x9a7b1c];
pub const NONE_COLOR: u32 = 0x9aa9b0;

pub fn parts_of(path: &str) -> Vec<&str> {
    if path.is_empty() {
        vec![]
    } else {
        path.split(SEP).collect()
    }
}

pub fn leaf(path: &str) -> String {
    parts_of(path).last().map(|s| s.to_string()).unwrap_or_else(|| "グループなし".to_string())
}

/// 親の道筋（「 › 」区切りの表示用）。親が無ければ空。
pub fn parent_label(path: &str) -> String {
    let p = parts_of(path);
    p[..p.len().saturating_sub(1)].join(" › ")
}

/// 先頭の道筋の並び順（`tops`）から、その道筋の色を決める。
pub fn color(path: &str, tops: &[&str]) -> u32 {
    let Some(top) = parts_of(path).first().copied() else { return NONE_COLOR };
    let i = tops.iter().position(|t| *t == top).unwrap_or(0);
    COLORS[i % COLORS.len()]
}

pub fn note() -> String {
    format!("あるグループを選ぶか、新しい名前を入れてください。「親/子」のように / で区切ると、子のグループになります（{DEPTH}階層まで）")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Model {
    pub title: String,
    pub note: String,
    pub ok: String,
    pub names: Vec<String>,
    pub value: String,
    pub clear: bool,
}

pub struct GroupView {
    model: Model,
}

fn pick(path: &str, tops: &[&str]) -> impl IntoElement {
    let kids = parent_label(path);
    div()
        .flex()
        .items_center()
        .gap(px(6.0))
        .h(px(30.0))
        .px(px(11.0))
        .rounded(px(7.0))
        .border_1()
        .border_color(c(0xc8d6dc))
        .bg(c(theme::SURFACE))
        .text_size(px(12.0))
        .font_weight(gpui::FontWeight::BOLD)
        .text_color(c(0x22404d))
        .child(div().flex_none().size(px(10.0)).rounded(px(3.0)).bg(rgb(color(path, tops))))
        .child(sh(leaf(path)))
        .children(
            (!kids.is_empty()).then(|| {
                div().ml(px(2.0)).text_size(px(10.5)).font_weight(gpui::FontWeight::SEMIBOLD).text_color(c(0x7f929a)).child(sh(kids))
            }),
        )
}

impl gpui::EventEmitter<crate::parts::Closed> for GroupView {}

impl Render for GroupView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let m = &self.model;
        let tops: Vec<&str> = {
            let mut t: Vec<&str> = Vec::new();
            for n in &m.names {
                if let Some(h) = parts_of(n).first().copied() {
                    if !t.contains(&h) {
                        t.push(h);
                    }
                }
            }
            t
        };
        let body = div()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .child(hint(&m.note))
            .children((!m.names.is_empty()).then(|| div().flex().flex_wrap().gap(px(6.0)).children(m.names.iter().map(|n| pick(n, &tops)))))
            .child(field("グループの名前", &m.value, "新しい名前（例: 仕掛／子は 生産/品質）", false));
        let mut foot = Vec::new();
        if m.clear {
            foot.push(button("グループから外す", Kind::Secondary, false).text_color(rgb(0xa4463d)).into_any_element());
        }
        foot.push(parts::spacer());
        foot.push(button("キャンセル", Kind::Secondary, false).into_any_element());
        foot.push(button(&m.ok, Kind::Primary, false).into_any_element());
        parts::dialog(parts::modal_with_close(
            520.0,
            "グループ",
            &m.title,
            body,
            Some(parts::foot_row(foot)),
            Some(Box::new(cx.listener(|_, _, _, cx| cx.emit(parts::Closed)))),
        ))
    }
}

fn build(_: &mut Window, cx: &mut App) -> AnyView {
    let model = Model {
        title: "グループにまとめる".into(),
        note: note(),
        ok: "決める".into(),
        names: ["仕掛", "生産", "生産/品質", "生産/品質/検査", "在庫"].map(String::from).to_vec(),
        value: String::new(),
        clear: false,
    };
    cx.new(|_| GroupView { model }).into()
}

fn build_rename(_: &mut Window, cx: &mut App) -> AnyView {
    let model = Model {
        title: "グループを移す".into(),
        note: note(),
        ok: "移す".into(),
        names: ["仕掛", "生産", "生産/品質"].map(String::from).to_vec(),
        value: "生産/品質".into(),
        clear: true,
    };
    cx.new(|_| GroupView { model }).into()
}

pub fn scenes() -> Vec<Scene> {
    vec![Scene { name: "group", build }, Scene { name: "group-move", build: build_rename }]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_helpers_follow_the_web() {
        assert_eq!(parts_of(""), Vec::<&str>::new());
        assert_eq!(leaf(""), "グループなし");
        assert_eq!(leaf("生産/品質/検査"), "検査");
        assert_eq!(parent_label("生産/品質/検査"), "生産 › 品質");
        assert_eq!(parent_label("生産"), "");
    }

    #[test]
    fn colors_follow_the_top_level_and_wrap_around() {
        let tops = ["a", "b"];
        assert_eq!(color("", &tops), NONE_COLOR);
        assert_eq!(color("b/x", &tops), COLORS[1]);
        assert_eq!(color("z", &tops), COLORS[0]);
        let many: Vec<String> = (0..9).map(|i| format!("g{i}")).collect();
        let refs: Vec<&str> = many.iter().map(String::as_str).collect();
        assert_eq!(color("g8", &refs), COLORS[0]);
    }
}
