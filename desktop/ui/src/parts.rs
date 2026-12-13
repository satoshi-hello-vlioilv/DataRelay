//! 画面が共通で使う部品。static/app.css の `button`・`.secondary`・`.textbtn`・`.iconbtn`・`.chip`・`.modal`・`.modalhead`・`.modalbody`・`.modalfoot`・`dialog::backdrop` を、
//! GPUI の同じ意味の書き方へ 1 対 1 で写した物。画面ごとに色・間隔を決め直さない（統一感のため、見た目の決めはここと theme だけが持つ）。
//!
//! - 縮み方（Squeeze）… [`squeeze`]（縮んでよい物）・[`keep`]（縮めない物）・[`ellipsis`]（字を「…」で縮める）。CSS の `min-width:0;overflow:hidden;text-overflow:ellipsis` / `flex:none` に当たる
//! - [`VBar`] … 縦の送りの棒。`overflow:auto` と同じく、はみ出すときだけ棒の幅を取る（常に取ると字が切れる）
//! - [`dialog`]・[`modal`] … 背面と、見出し・中身・足元の 3 段の枠

use crate::theme::{self, c, ca, size};
use gpui::{
    div, prelude::*, px, relative, AnyElement, Div, FontWeight, IntoElement, ParentElement, ScrollHandle, SharedString, Stateful, Styled,
};
use std::cell::Cell;

pub fn sh(s: impl Into<String>) -> SharedString {
    SharedString::from(s.into())
}

/// 縮んでよい物（CSS の `min-width:0`。既定の flex の子は中身の幅より縮まない）。
pub fn squeeze<E: Styled>(el: E) -> E {
    el.min_w(px(0.0)).flex_shrink_1()
}

/// 縮めない物（ボタン・閉じる ×・時刻。CSS の `flex:none`）。
pub fn keep<E: Styled>(el: E) -> E {
    el.flex_none()
}

/// 字を 1 行にして、収まらなければ「…」で縮める（CSS の `white-space:nowrap;overflow:hidden;text-overflow:ellipsis`）。
pub fn ellipsis<E: Styled>(el: E) -> E {
    squeeze(el).truncate()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// 既定（青地に白字）。その場面でいちばん先にしたいこと 1 つだけ
    Primary,
    /// `.secondary`
    Secondary,
    /// `.textbtn`（地なし・青字）
    Text,
    /// `.danger`（取り消せない操作）
    Danger,
}

/// ボタン（app.css の `button`: 13px・太字・角 7・余白 8×12）。`small` は表の行の中などで使う小さい物（余白 5×11・11px）。
pub fn button(label: &str, kind: Kind, small: bool) -> Div {
    let (bg, fg, line) = match kind {
        Kind::Primary => (theme::BLUE, theme::SURFACE, theme::BLUE),
        Kind::Secondary => (theme::SECONDARY_BG, theme::SECONDARY_TEXT, theme::SECONDARY_LINE),
        Kind::Text => (theme::SURFACE, theme::BLUE, theme::SURFACE),
        Kind::Danger => (theme::DANGER_BG, theme::BAD, theme::DANGER_BG),
    };
    let b = keep(div())
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(7.0))
        .font_weight(FontWeight::BOLD)
        .text_color(c(fg))
        .border_1()
        .border_color(c(line))
        .whitespace_nowrap()
        .child(sh(label));
    let b =
        if small { b.px(px(11.0)).py(px(5.0)).text_size(px(size::SMALL)) } else { b.px(px(12.0)).py(px(8.0)).text_size(px(size::BASE)) };
    match kind {
        Kind::Text => b.bg(gpui::transparent_black()).border_color(gpui::transparent_black()).px(px(7.0)).py(px(3.0)),
        _ => b.bg(c(bg)),
    }
}

/// 閉じる ×（`.iconbtn`: 25px・灰）。縮めない（狭い幅でも必ず残す）。
pub fn close_x() -> Div {
    keep(div()).px(px(7.0)).text_size(px(25.0)).text_color(c(0x5c6d78)).child("×")
}

/// 札（`.chip`）。字と地の色を渡す。
pub fn tag(label: &str, fg: u32, bg: u32) -> Div {
    keep(div())
        .px(px(9.0))
        .py(px(3.0))
        .rounded(px(11.0))
        .bg(c(bg))
        .text_size(px(size::SMALL))
        .font_weight(FontWeight::BOLD)
        .text_color(c(fg))
        .whitespace_nowrap()
        .child(sh(label))
}

/// 入力欄の見た目（`label` の中に `input`）。値の入力そのものは段 5（gpui-component）で足す。ここは「中身を表す」描き方だけ。
pub fn field(label: &str, value: &str, placeholder: &str, secret: bool) -> Div {
    let shown = if secret { "●".repeat(value.chars().count()) } else { value.to_string() };
    let empty = shown.is_empty();
    div()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(div().text_size(px(12.0)).font_weight(FontWeight::BOLD).text_color(c(theme::LABEL)).child(sh(label)))
        .child(
            div()
                .h(px(35.0))
                .flex()
                .items_center()
                .px(px(8.0))
                .rounded(px(6.0))
                .border_1()
                .border_color(c(theme::FIELD_LINE))
                .bg(c(theme::SURFACE))
                .text_size(px(size::BASE))
                .text_color(c(if empty { 0x9aa9b2 } else { theme::TEXT }))
                .child(ellipsis(div()).child(sh(if empty { placeholder.to_string() } else { shown }))),
        )
}

/// 説明の小さい字（`.hint`）。
pub fn hint(text: &str) -> Div {
    div().text_size(px(size::SMALL)).text_color(c(theme::MUTED)).child(sh(text))
}

/// 窓いっぱいの背面と、その中央に置いた枠（`<dialog>` と `::backdrop`）。
pub fn dialog(card: impl IntoElement) -> Div {
    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(ca(theme::BACKDROP_ALPHA))
        .font_family(theme::font_family())
        .text_size(px(size::BASE))
        .text_color(c(theme::TEXT))
        .child(card)
}

/// 見出し・中身・足元の 3 段の枠（`.modal`）。幅は `min(width px, 94vw)`、高さは 91vh まで。
/// 中身は縮めて足元と見出しを残す（`.modalbody{overflow:auto}`）。足元が要らなければ `None`。
pub fn modal(width: f32, small: &str, title: &str, body: impl IntoElement, foot: Option<AnyElement>) -> Div {
    let head = div()
        .flex()
        .items_center()
        .justify_between()
        .px(px(18.0))
        .py(px(14.0))
        .border_b_1()
        .border_color(c(theme::LINE))
        .child(
            squeeze(div())
                .flex()
                .flex_col()
                .child(div().text_size(px(size::BASE)).font_weight(FontWeight::BOLD).text_color(c(theme::BLUE)).child(sh(small)))
                .child(ellipsis(div()).mt(px(2.0)).text_size(px(size::TITLE)).font_weight(FontWeight::BOLD).child(sh(title))),
        )
        .child(close_x());
    let card = div()
        .flex()
        .flex_col()
        .w(px(width))
        .max_w(relative(0.94))
        .max_h(relative(0.91))
        .overflow_hidden()
        .rounded(px(12.0))
        .bg(c(theme::SURFACE))
        .shadow_lg()
        .child(head)
        .child(squeeze(div()).flex().flex_col().flex_1().overflow_hidden().px(px(18.0)).py(px(14.0)).child(body));
    match foot {
        Some(f) => card.child(
            keep(div())
                .flex()
                .items_center()
                .justify_end()
                .gap(px(8.0))
                .px(px(18.0))
                .py(px(11.0))
                .border_t_1()
                .border_color(c(theme::LINE))
                .bg(c(theme::FOOT_BG))
                .rounded_b(px(12.0))
                .child(f),
        ),
        None => card,
    }
}

/// 足元に並べるボタンの列（右寄せ。左端に置く物は `spacer` の前に入れる）。
pub fn foot_row(items: Vec<AnyElement>) -> AnyElement {
    div().flex().flex_1().items_center().justify_end().gap(px(8.0)).children(items).into_any_element()
}

/// 足元の左と右を分ける伸びる隙間（`.gd-sp{flex:1}`）。
pub fn spacer() -> AnyElement {
    div().flex_1().into_any_element()
}

/// 縦の送りの棒（`vbar_auto`）。はみ出すときだけ幅 8px の棒を右に置き、はみ出さなければ幅を取らない。
/// 持ち主の画面が 1 つ持ち、描くたびに [`VBar::settle`] で「はみ出し」が変わったかを見て、変わっていたら描き直す。
pub struct VBar {
    handle: ScrollHandle,
    overflow: Cell<bool>,
}

const BAR_W: f32 = 8.0;

impl Default for VBar {
    fn default() -> Self {
        Self::new()
    }
}

impl VBar {
    pub fn new() -> Self {
        VBar { handle: ScrollHandle::new(), overflow: Cell::new(false) }
    }

    /// 配置が済んで測れた「はみ出し」を見て、前と違えば描き直しを頼む。
    pub fn settle<V: 'static>(&self, cx: &mut gpui::Context<V>) {
        let now = self.handle.max_offset().y.abs() > px(0.5);
        if now != self.overflow.get() {
            self.overflow.set(now);
            cx.notify();
        }
    }

    /// 棒つきの縦に送れる枠。`id` は枠ごとに違う名前。
    pub fn wrap(&self, id: impl Into<gpui::ElementId>, child: impl IntoElement) -> Stateful<Div> {
        let viewport = self.handle.bounds().size.height;
        let max = self.handle.max_offset().y.abs();
        let off = self.handle.offset().y.abs();
        let bar = (self.overflow.get() && max > px(0.5) && viewport > px(1.0)).then(|| {
            let content = viewport + max;
            let thumb = (viewport * (viewport / content)).max(px(24.0));
            let top = (viewport - thumb) * (off / max);
            div()
                .w(px(BAR_W))
                .flex_none()
                .relative()
                .child(div().absolute().top(top).w(px(BAR_W)).h(thumb).rounded(px(4.0)).bg(c(0xb7c6cd)))
        });
        div()
            .id(id)
            .flex()
            .flex_1()
            .min_h(px(0.0))
            .child(div().id("vbar-scroll").flex_1().min_w(px(0.0)).overflow_y_scroll().track_scroll(&self.handle).child(child))
            .children(bar)
    }
}
