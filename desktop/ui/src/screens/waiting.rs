//! 待ち（Web の `#waiting-dialog`。static/app.js の showWaiting・waitingEngineLabel を写す）。
//!
//! 背面は薄い（#18333d55）で、枠は透明な `<dialog>` の中の白いカード。回る輪は、止めた絵では上の 1 点の色つき弧で示す（動かす段は段 5）。

use crate::parts::{self, sh};
use crate::scene::Scene;
use crate::theme::{self, c};
use gpui::{div, prelude::*, px, rgba, AnyView, App, Context, FontWeight, IntoElement, Render, Window};

/// 呼び出しの文脈 → 札の字（waitingEngineLabel）。
pub fn engine_label(context: &str) -> &'static str {
    if context == "api" || context == "engine" {
        "NAVIGATOR API"
    } else {
        "COMMON OPERATION"
    }
}

/// 「経過 mm:ss」（秒から。分は 2 桁に満たなければ 0 を埋める。100 分以上はそのまま伸びる）。
pub fn elapsed(sec: u64) -> String {
    format!("経過 {:02}:{:02}", sec / 60, sec % 60)
}

pub struct WaitingView {
    pub context: String,
    pub title: String,
    pub detail: String,
    pub seconds: u64,
}

impl Render for WaitingView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let spinner = div()
            .relative()
            .flex_none()
            .size(px(34.0))
            .rounded(px(17.0))
            .border_4()
            .border_color(c(0xd7e8ec))
            .child(div().absolute().top(px(-4.0)).left(px(9.0)).w(px(8.0)).h(px(8.0)).rounded(px(4.0)).bg(c(0x13899b)));
        let card = div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(10.0))
            .min_w(px(420.0))
            .max_w(px(560.0))
            .p(px(28.0))
            .rounded(px(16.0))
            .bg(c(theme::SURFACE))
            .shadow_lg()
            .text_center()
            .child(spinner)
            .child(
                div()
                    .px(px(9.0))
                    .py(px(4.0))
                    .rounded(px(999.0))
                    .bg(c(0xe8f6f7))
                    .text_size(px(10.0))
                    .font_weight(FontWeight::BLACK)
                    .text_color(c(0x0d8191))
                    .child(engine_label(&self.context)),
            )
            .child(div().text_size(px(16.0)).font_weight(FontWeight::BOLD).text_color(c(0x203a48)).child(sh(self.title.clone())))
            .child(div().text_color(c(0x586f7b)).line_height(px(20.0)).child(sh(self.detail.clone())))
            .child(div().text_size(px(11.0)).text_color(c(0x7b8e97)).child(sh(elapsed(self.seconds))));
        // 薄い背面（#18333d55）
        parts::dialog(card).bg(rgba(0x18333d55))
    }
}

fn build(_: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|_| WaitingView {
        context: "engine".into(),
        title: "実行前診断中".into(),
        detail: "実際の設定値と配置を統合して確認しています...".into(),
        seconds: 7,
    })
    .into()
}

pub fn scenes() -> Vec<Scene> {
    vec![Scene { name: "waiting", build }]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_label_and_elapsed_follow_the_web() {
        assert_eq!(engine_label("api"), "NAVIGATOR API");
        assert_eq!(engine_label("engine"), "NAVIGATOR API");
        assert_eq!(engine_label("common"), "COMMON OPERATION");
        assert_eq!(elapsed(0), "経過 00:00");
        assert_eq!(elapsed(125), "経過 02:05");
        assert_eq!(elapsed(6000), "経過 100:00");
    }
}
