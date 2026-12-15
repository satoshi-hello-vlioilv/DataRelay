//! グループの道筋を入れる小窓（Web の `#group-dialog`。static/app.js の askGroup・groupParts・groupLeaf・groupColor を写す）。
//!
//! 中身は、あるグループの札（1 回で選べる）と、名前の入力欄。道筋は「親/子」のように `/` で区切り、5 階層まで。

use crate::parts::{self, button, field_input, hint, sh, text_state, Kind};
use crate::scene::Scene;
use crate::theme::{self, c};
use gpui::{div, prelude::*, px, rgb, AnyView, App, Context, Entity, Focusable, IntoElement, Render, Window};
use gpui_component::input::{InputEvent, InputState};

pub const SEP: char = '/';
pub const DEPTH: usize = 5;
/// 道筋の 1 区切りの長さの上限（app.js の GROUP_PART_MAX）
pub const PART_MAX: usize = 40;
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

/// 入れた道筋を整える（`normGroup`）。区切りごとに空白を 1 つにまとめて前後を除き、空の区切りを捨て、長さと階層を切る。
pub fn normalize(s: &str) -> String {
    s.split(SEP)
        .map(|p| p.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(PART_MAX).collect::<String>())
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
        .take(DEPTH)
        .collect::<Vec<_>>()
        .join(&SEP.to_string())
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

/// 窓へ知らせる押された物。キャンセル・閉じるは `parts::Closed`。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GroupEvent {
    /// 決まった道筋（札を押した・名前を入れて「決める」・Enter）。「グループから外す」は空
    Done(String),
}

impl gpui::EventEmitter<GroupEvent> for GroupView {}

pub struct GroupView {
    model: Model,
    name: Entity<InputState>,
}

impl GroupView {
    pub fn new(model: Model, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = text_state(window, cx, &model.value, "新しい名前（例: 仕掛／子は 生産/品質）", false);
        // Enter は「決める」と同じ
        cx.subscribe_in(&name, window, |this: &mut Self, _, ev: &InputEvent, window, cx| {
            if matches!(ev, InputEvent::PressEnter { .. }) {
                this.decide(window, cx);
            }
        })
        .detach();
        GroupView { model, name }
    }

    /// 「決める」: 整えた名前が空なら、決めずに名前の欄へ戻す（`gd-ok`）。
    fn decide(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let v = normalize(&self.name.read(cx).value());
        if v.is_empty() {
            let h = self.name.read(cx).focus_handle(cx);
            window.focus(&h, cx);
            return;
        }
        cx.emit(GroupEvent::Done(v));
    }
}

fn pick(path: &str, tops: &[&str]) -> gpui::Stateful<gpui::Div> {
    let kids = parent_label(path);
    div()
        .id(sh(format!("grp-pick-{path}")))
        .cursor_pointer()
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
            .children((!m.names.is_empty()).then(|| {
                div().flex().flex_wrap().gap(px(6.0)).children(m.names.iter().map(|n| {
                    let name = n.clone();
                    pick(n, &tops).on_click(cx.listener(move |_, _, _, cx| cx.emit(GroupEvent::Done(name.clone()))))
                }))
            }))
            .child(field_input("グループの名前", &self.name));
        let mut foot = Vec::new();
        if m.clear {
            foot.push(
                div()
                    .id("gd-clear")
                    .cursor_pointer()
                    .child(button("グループから外す", Kind::Secondary, false).text_color(rgb(0xa4463d)))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(GroupEvent::Done(String::new()))))
                    .into_any_element(),
            );
        }
        foot.push(parts::spacer());
        foot.push(
            div()
                .id("gd-cancel")
                .cursor_pointer()
                .child(button("キャンセル", Kind::Secondary, false))
                .on_click(cx.listener(|_, _, _, cx| cx.emit(parts::Closed)))
                .into_any_element(),
        );
        foot.push(
            div()
                .id("gd-ok")
                .cursor_pointer()
                .child(button(&m.ok, Kind::Primary, false))
                .on_click(cx.listener(|this, _, window, cx| this.decide(window, cx)))
                .into_any_element(),
        );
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

/// 「グループにまとめる」の窓の見本（撮影と、窓の外枠の試験が使う）。
pub(crate) fn sample_model() -> Model {
    Model {
        title: "グループにまとめる".into(),
        note: note(),
        ok: "決める".into(),
        names: ["仕掛", "生産", "生産/品質", "生産/品質/検査", "在庫"].map(String::from).to_vec(),
        value: String::new(),
        clear: false,
    }
}

fn build(window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| GroupView::new(sample_model(), window, cx)).into()
}

fn build_rename(window: &mut Window, cx: &mut App) -> AnyView {
    let model = Model {
        title: "グループを移す".into(),
        note: note(),
        ok: "移す".into(),
        names: ["仕掛", "生産", "生産/品質"].map(String::from).to_vec(),
        value: "生産/品質".into(),
        clear: true,
    };
    cx.new(|cx| GroupView::new(model, window, cx)).into()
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
    fn normalize_follows_the_web_norm_group() {
        assert_eq!(normalize("  生産 / 品質  /検査 "), "生産/品質/検査");
        assert_eq!(normalize("a//b/ /c"), "a/b/c");
        assert_eq!(normalize("a   b\u{3000}c"), "a b c");
        assert_eq!(normalize(""), "");
        assert_eq!(normalize("1/2/3/4/5/6/7"), "1/2/3/4/5");
        assert_eq!(normalize(&"あ".repeat(50)).chars().count(), PART_MAX);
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
