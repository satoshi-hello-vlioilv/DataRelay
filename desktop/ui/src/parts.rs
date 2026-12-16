//! 画面が共通で使う部品。static/app.css の `button`・`.secondary`・`.textbtn`・`.iconbtn`・`.chip`・`.modal`・`.modalhead`・`.modalbody`・`.modalfoot`・`dialog::backdrop` を、
//! GPUI の同じ意味の書き方へ 1 対 1 で写した物。画面ごとに色・間隔を決め直さない（統一感のため、見た目の決めはここと theme だけが持つ）。
//!
//! - 縮み方（Squeeze）… [`squeeze`]（縮んでよい物）・[`keep`]（縮めない物）・[`ellipsis`]（字を「…」で縮める）。CSS の `min-width:0;overflow:hidden;text-overflow:ellipsis` / `flex:none` に当たる
//! - [`VBar`] … 縦の送りの棒。`overflow:auto` と同じく、はみ出すときだけ棒の幅を取る（常に取ると字が切れる）
//! - [`dialog`]・[`modal`] … 背面と、見出し・中身・足元の 3 段の枠

use crate::theme::{self, c, ca, size};
use gpui::{
    canvas, div, point, prelude::*, px, relative, AnyElement, Bounds, Div, FontWeight, IntoElement, ParentElement, PathBuilder, Pixels,
    Point, Rgba, ScrollHandle, SharedString, Stateful, Styled,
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

/// 閉じる × を押した知らせ。持ち主の画面が `cx.emit(Closed)` し、窓（段 5）が受けて枠を閉じる。
pub struct Closed;

/// 押したときの動き（`cx.listener(…)` をそのまま渡せる）。
pub type OnClick = Box<dyn Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static>;

/// 押せる閉じる ×。動きが無ければ（試験・撮影のとき）、押せない見た目のまま。
pub fn close_x_with(on_click: Option<OnClick>) -> AnyElement {
    clickable_x(close_x(), on_click)
}

/// 色などを変えた閉じる × に、押す動きを付ける。
pub fn clickable_x(x: Div, on_click: Option<OnClick>) -> AnyElement {
    match on_click {
        Some(f) => x.id("close-x").cursor_pointer().on_click(f).into_any_element(),
        None => x.into_any_element(),
    }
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

/// 本物の入力欄の見た目（`field` と同じ枠。中は日本語入力に対応した入力部品）。`state` は [`text_state`] で作る。
pub fn field_input(label: &str, state: &gpui::Entity<gpui_component::input::InputState>) -> Div {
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
                .child(
                    gpui_component::input::Input::new(state)
                        .appearance(false)
                        .bordered(false)
                        .focus_bordered(false)
                        // 入力部品は部品集の既定の字を使うので、画面の字（日本語を含む並び）に合わせる
                        .font_family(theme::font_family()),
                ),
        )
}

/// 入力部品の状態を作る（初めの値・うすい案内の字・伏せ字か）。窓のあるところ＝`Window` が要る。
pub fn text_state<V: 'static>(
    window: &mut gpui::Window,
    cx: &mut gpui::Context<V>,
    value: &str,
    placeholder: &str,
    masked: bool,
) -> gpui::Entity<gpui_component::input::InputState> {
    use gpui_component::input::InputState;
    let st = cx.new(|cx| InputState::new(window, cx).default_value(value.to_string()).placeholder(placeholder.to_string()));
    if masked {
        st.update(cx, |s, cx| s.set_masked(true, window, cx));
    }
    st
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

/// 見出し・中身・足元の 3 段の枠（`.modal`）。`small`（見出しの上の小さな字）が空なら出さない。幅は `min(width px, 94vw)`、高さは 91vh まで。
/// 中身は縮めて足元と見出しを残す（`.modalbody{overflow:auto}`）。足元が要らなければ `None`。
pub fn modal(width: f32, small: &str, title: &str, body: impl IntoElement, foot: Option<AnyElement>) -> Div {
    modal_with_close(width, small, title, body, foot, None)
}

/// [`modal`] に、閉じる × を押したときの動きを足した物。
pub fn modal_with_close(
    width: f32,
    small: &str,
    title: &str,
    body: impl IntoElement,
    foot: Option<AnyElement>,
    on_close: Option<OnClick>,
) -> Div {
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
                .children(
                    (!small.is_empty())
                        .then(|| div().text_size(px(size::BASE)).font_weight(FontWeight::BOLD).text_color(c(theme::BLUE)).child(sh(small))),
                )
                .child(ellipsis(div()).mt(px(2.0)).text_size(px(size::TITLE)).font_weight(FontWeight::BOLD).child(sh(title))),
        )
        .child(close_x_with(on_close));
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

/// 縦に長い一覧（`gpui::list`。見えている行だけを描く）の送りの棒。[`VBar`] と同じ見た目・同じ決め（はみ出すときだけ幅 8px を取る）。
/// 持ち主の画面が 1 つ持ち、描くたびに [`ListBar::settle`] で「はみ出し」が変わったかを見て、変わっていたら描き直す。
pub struct ListBar {
    overflow: Cell<bool>,
}

impl Default for ListBar {
    fn default() -> Self {
        Self::new()
    }
}

impl ListBar {
    pub fn new() -> Self {
        ListBar { overflow: Cell::new(false) }
    }

    pub fn settle<V: 'static>(&self, state: &gpui::ListState, cx: &mut gpui::Context<V>) {
        let now = state.max_offset_for_scrollbar().y.abs() > px(0.5);
        if now != self.overflow.get() {
            self.overflow.set(now);
            cx.notify();
        }
    }

    /// 一覧（`list`）の右に棒を置く。`list` は `.size_full()` などで枠いっぱいに広げた物。
    pub fn wrap(&self, state: &gpui::ListState, list: impl IntoElement) -> Div {
        let viewport = state.viewport_bounds().size.height;
        let max = state.max_offset_for_scrollbar().y.abs();
        let off = state.scroll_px_offset_for_scrollbar().y.abs().min(max);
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
        div().flex().flex_1().min_h(px(0.0)).child(div().flex_1().min_w(px(0.0)).min_h(px(0.0)).child(list)).children(bar)
    }
}

// ---- 段 3 で足した共通部品（面を 1 つ組むときに、どの面も使う物） ----

/// `.pill` の色（`is-ok`・`is-ng`・`is-warn`・`is-run`・`is-n`。何も付かない既定は `Plain`）。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tone {
    Plain,
    Ok,
    Ng,
    Warn,
    Run,
    N,
}

impl Tone {
    /// ログの読み解きの色の名前（`ok`・`ng`・`warn`・`run`・`n`）から。
    pub fn from_name(s: &str) -> Tone {
        match s {
            "ok" => Tone::Ok,
            "ng" => Tone::Ng,
            "warn" => Tone::Warn,
            "run" => Tone::Run,
            "n" => Tone::N,
            _ => Tone::Plain,
        }
    }

    /// (地, 字)
    pub fn colors(self) -> (u32, u32) {
        match self {
            Tone::Plain => (0xe7f4f6, 0x216177),
            Tone::Ok => (0xe1f3ea, 0x0a6a4a),
            Tone::Ng => (0xfde5e1, 0xa5372c),
            Tone::Warn => (0xfbefd7, 0x8a5a00),
            Tone::Run => (0xe2f2f5, 0x0b6f7f),
            Tone::N => (0xeef2f4, 0x6d8088),
        }
    }
}

/// 状態の札（`.pill`: 11px・余白 5×9・丸み 13）。`small` は一覧の中の小さい物（10.5px）。縮めない。
pub fn pill(label: &str, tone: Tone, small: bool) -> Div {
    let (bg, fg) = tone.colors();
    keep(div())
        .px(px(9.0))
        .py(px(5.0))
        .rounded(px(13.0))
        .bg(c(bg))
        .text_color(c(fg))
        .text_size(px(if small { 10.5 } else { size::SMALL }))
        .whitespace_nowrap()
        .child(sh(label))
}

/// 選ぶ欄の見た目（`select`: 高さ 30〜35・枠 #aebdc6・右に ▾）。選ぶ動きそのものは段 5（gpui-component）で足す。
pub fn select_box(text: &str, width: Option<f32>, height: f32) -> Div {
    let b = div()
        .h(px(height))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(6.0))
        .px(px(8.0))
        .rounded(px(6.0))
        .border_1()
        .border_color(c(theme::FIELD_LINE))
        .bg(c(theme::SURFACE))
        .text_size(px(12.0))
        .text_color(c(theme::TEXT))
        .child(ellipsis(div()).child(sh(text)))
        .child(keep(div()).text_size(px(10.0)).text_color(c(0x425661)).child("▾"));
    match width {
        Some(w) => keep(b).w(px(w)),
        None => b,
    }
}

/// チェック欄（`input[type=checkbox]` と字）。
pub fn checkbox(label: &str, on: bool) -> Div {
    let boxed = keep(div())
        .size(px(14.0))
        .rounded(px(3.0))
        .border_1()
        .border_color(c(if on { theme::BLUE } else { 0x6f7f89 }))
        .bg(c(if on { theme::BLUE } else { theme::SURFACE }))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(10.0))
        .font_weight(FontWeight::BOLD)
        .text_color(c(theme::SURFACE))
        .child(if on { "✓" } else { "" });
    div().flex().items_center().gap(px(5.0)).child(boxed).child(sh(label))
}

/// アプリの外枠（`.appbar`・`main`・`footer`）。上の帯（題名・版・面の切り替え）、本文、下の帯の 3 段。
/// 上の帯は `screens::appbar::bar` が作る（右の道具: 実行の状態・全件実行・終了ほか）。
pub const APPBAR_H: f32 = 46.0;
pub const FOOTER_H: f32 = 30.0;
pub const MAIN_PAD: f32 = 16.0;
pub const TABS: [(&str, &str); 5] =
    [("jobs", "対象ファイル"), ("calendar", "カレンダー"), ("viewer", "データビュワー"), ("paths", "共通設定"), ("logs", "ログ・診断")];

pub fn app_frame(bar: impl IntoElement, status: &str, body: impl IntoElement) -> Div {
    let foot = keep(div())
        .flex()
        .items_center()
        .gap(px(8.0))
        .h(px(FOOTER_H))
        .px(px(20.0))
        .bg(c(theme::SURFACE))
        .border_t_1()
        .border_color(c(theme::LINE))
        .text_size(px(12.0))
        .text_color(c(theme::MUTED))
        .child(div().size(px(10.0)).rounded(px(5.0)).bg(c(theme::OK)))
        .child(sh(status));
    div()
        .size_full()
        .flex()
        .flex_col()
        .bg(c(theme::BACKGROUND))
        .font_family(theme::font_family())
        .text_size(px(size::BASE))
        .text_color(c(theme::TEXT))
        .child(bar)
        .child(squeeze(div()).flex().flex_col().flex_1().min_h(px(0.0)).overflow_hidden().px(px(MAIN_PAD)).child(body))
        .child(foot)
}

/// 面の道具の列のボタン（`.lg-dh button` ほか: 高さ 30・余白 0×12・12px・太字）。
pub fn tool_button(label: &str, kind: Kind) -> Div {
    let (bg, fg, line) = match kind {
        Kind::Primary => (theme::BLUE, theme::SURFACE, theme::BLUE),
        Kind::Secondary => (theme::SECONDARY_BG, theme::SECONDARY_TEXT, theme::SECONDARY_LINE),
        Kind::Text => (theme::SURFACE, theme::BLUE, theme::SURFACE),
        Kind::Danger => (theme::DANGER_BG, theme::BAD, theme::DANGER_BG),
    };
    keep(div())
        .h(px(30.0))
        .flex()
        .items_center()
        .justify_center()
        .px(px(12.0))
        .rounded(px(7.0))
        .border_1()
        .border_color(c(line))
        .bg(c(bg))
        .text_color(c(fg))
        .text_size(px(12.0))
        .font_weight(FontWeight::BOLD)
        .whitespace_nowrap()
        .child(sh(label))
}

/// 小窓（`.lg-pop`）の枠。押した物の直下・右端に、白い面・淡い青の枠・影で出す。
/// `card` を [`popover`] に渡すと、ほかの物より前に描かれる（`deferred`）。
pub fn popover_card(width: Option<f32>) -> Div {
    let d = div()
        .flex()
        .flex_col()
        .gap(px(7.0))
        .px(px(14.0))
        .py(px(12.0))
        .rounded(px(10.0))
        .border_1()
        .border_color(c(0x9fcbd6))
        .bg(c(theme::SURFACE))
        .shadow_lg()
        .text_color(c(theme::TEXT))
        .text_size(px(size::BASE));
    match width {
        Some(w) => d.w(px(w)),
        None => d,
    }
}

/// 一覧の小窓（`.lg-menu`）。余白が小さく、項目が並ぶ。
pub fn menu_card(width: f32) -> Div {
    popover_card(Some(width)).gap(px(2.0)).p(px(6.0))
}

/// 一覧の 1 項目（`.lg-menu>button`: 高さ 32・余白 0×10・12.5px・太字。取り消せない物は赤）。
pub fn menu_item(label: &str, danger: bool, on: bool) -> Div {
    div()
        .h(px(32.0))
        .flex()
        .items_center()
        .gap(px(8.0))
        .px(px(10.0))
        .rounded(px(6.0))
        .text_size(px(12.5))
        .font_weight(FontWeight::BOLD)
        .text_color(c(if danger { theme::BAD } else { theme::NAVY }))
        .when(on, |d| d.bg(c(0xe8f4f6)))
        .hover(move |d| d.bg(c(if danger { 0xfdf1ef } else { 0xeef5f7 })))
        .cursor_pointer()
        .whitespace_nowrap()
        .child(sh(label))
}

/// 一覧の区切り線（`.lg-menu hr`）。
pub fn menu_rule() -> Div {
    div().h(px(1.0)).my(px(4.0)).bg(c(0xe6edf0))
}

/// 押した物（`anchor`）の直下・右端に `card` を出す。押した物の枠（`relative`）の中に置き、`deferred` で前に描く。
/// 外を押して閉じるには、持ち主の画面の根に [`popover_backdrop`] を置く（小窓が開いている間だけ）。
pub fn popover(anchor: impl IntoElement, card: impl IntoElement) -> Div {
    div()
        .relative()
        .flex_none()
        .child(anchor)
        .child(gpui::deferred(div().absolute().right_0().top_full().mt(px(6.0)).child(card)).with_priority(2))
}

/// 小窓の外を押したら閉じるための、窓いっぱいの透明の幕。小窓（`popover`）より後ろ、ほかの物より前に描く。
pub fn popover_backdrop(on_down: impl Fn(&mut gpui::Window, &mut gpui::App) + 'static) -> AnyElement {
    gpui::deferred(
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .on_mouse_down(gpui::MouseButton::Left, move |_, window, cx| on_down(window, cx)),
    )
    .with_priority(1)
    .into_any_element()
}

/// 取り消せない操作の前の確かめ（Web の `confirm()` の置き換え）。背面つきの枠で、「はい」を押すまで何も起きない。
/// `irreversible` なら「この操作は元に戻せません。」を添える。`yes` の色は、消す操作なら `Kind::Danger`。
pub fn confirm_layer(
    text: &str,
    yes: &str,
    kind: Kind,
    irreversible: bool,
    no: impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static,
    ok: OnClick,
) -> AnyElement {
    // 閉じる × もキャンセルと同じ（押しても何も消さない）
    let no = std::rc::Rc::new(no);
    let no_x = no.clone();
    let foot = foot_row(vec![
        div()
            .id("confirm-no")
            .cursor_pointer()
            .child(button("キャンセル", Kind::Secondary, false))
            .on_click(move |e, w, cx| no(e, w, cx))
            .into_any_element(),
        div().id("confirm-yes").cursor_pointer().child(button(yes, kind, false)).on_click(ok).into_any_element(),
    ]);
    let body = div().text_size(px(size::BASE)).line_height(px(21.0)).child(sh(text.to_string()));
    let note = irreversible.then(|| hint("この操作は元に戻せません。").mt(px(8.0)));
    gpui::deferred(div().absolute().top_0().left_0().size_full().child(dialog(modal_with_close(
        440.0,
        "確認",
        "操作の確認",
        div().child(body).children(note),
        Some(foot),
        Some(Box::new(move |e, w, cx| no_x(e, w, cx))),
    ))))
    .with_priority(3)
    .into_any_element()
}

/// 知らせの札（押すと消える）。
fn toast_chip(text: &str, on_click: OnClick) -> gpui::Stateful<Div> {
    div()
        .id("toast")
        .cursor_pointer()
        .px(px(16.0))
        .py(px(9.0))
        .rounded(px(8.0))
        .bg(c(theme::NAVY))
        .text_color(c(theme::SURFACE))
        .text_size(px(12.5))
        .font_weight(FontWeight::BOLD)
        .shadow_lg()
        .child(sh(text.to_string()))
        .on_click(on_click)
}

/// 知らせ（Web の toast）。下の中央に出て、押すと消える。
pub fn toast_layer(text: &str, on_click: OnClick) -> AnyElement {
    gpui::deferred(div().absolute().left_0().bottom(px(14.0)).w_full().flex().justify_center().child(toast_chip(text, on_click)))
        .with_priority(4)
        .into_any_element()
}

/// 小窓（ダイアログ）が出ているときの知らせ。上の中央に出る（Web の `dialog #toast`。下は小窓のボタンと重なるため）。
pub fn toast_layer_top(text: &str, on_click: OnClick) -> AnyElement {
    gpui::deferred(div().absolute().left_0().top(px(18.0)).w_full().flex().justify_center().child(toast_chip(text, on_click)))
        .with_priority(4)
        .into_any_element()
}

/// 等幅の字の並び（ログの行・時刻。app.css の `Consolas,"MS Gothic",monospace`）。環境変数 DATARELAY_UI_MONO で替えられる。
pub fn mono_font() -> String {
    std::env::var("DATARELAY_UI_MONO").ok().filter(|f| !f.trim().is_empty()).unwrap_or_else(|| "Consolas".to_string())
}

/// 線で描く小さな絵（SVG の `<path>` に当たる）。`draw` は、絵の左上を原点にした座標（`at(x, y)`）で線を引く。
/// 太さ・色・大きさは SVG の `stroke-width`・`stroke`・`width` に当たる。
pub fn stroke_icon<F>(size_px: f32, width: f32, color: Rgba, draw: F) -> impl IntoElement
where
    F: Fn(&mut PathBuilder, &dyn Fn(f32, f32) -> Point<Pixels>) + 'static,
{
    canvas(
        |_, _, _| (),
        move |b: Bounds<Pixels>, _, window, _| {
            let o = b.origin;
            let at = move |x: f32, y: f32| o + point(px(x), px(y));
            let mut pb = PathBuilder::stroke(px(width));
            draw(&mut pb, &at);
            if let Ok(path) = pb.build() {
                window.paint_path(path, color);
            }
        },
    )
    .size(px(size_px))
    .flex_none()
}

/// 下向きの山形（SVG `M6 9.5l6 6 6-6`・24 の枠・太さ 2.4）。`size_px` は枠の大きさ。
pub fn chevron_down(size_px: f32, color: Rgba) -> impl IntoElement {
    let k = size_px / 24.0;
    stroke_icon(size_px, 2.4 * k, color, move |pb, at| {
        pb.move_to(at(6.0 * k, 9.5 * k));
        pb.line_to(at(12.0 * k, 15.5 * k));
        pb.line_to(at(18.0 * k, 9.5 * k));
    })
}

/// 電源の印（SVG `M12 3.5v8` と `M6.8 6.3a7.5 7.5 0 1 0 10.4 0`・24 の枠・太さ 2.1）。15px 前提。
pub fn power_icon(color: Rgba) -> impl IntoElement {
    stroke_icon(15.0, 2.1 * 15.0 / 24.0, color, |pb, at| {
        let k = 15.0 / 24.0;
        pb.move_to(at(12.0 * k, 3.5 * k));
        pb.line_to(at(12.0 * k, 11.5 * k));
        pb.move_to(at(6.8 * k, 6.3 * k));
        pb.arc_to(point(px(7.5 * k), px(7.5 * k)), px(0.0), true, false, at(17.2 * k, 6.3 * k));
    })
}

/// 止める印（二本の縦棒。SVG `<rect x=6.5 y=5 width=3.6 height=14 rx=1>` と `<rect x=13.9 …>`・24 の枠）。
pub fn pause_icon(size_px: f32, color: Rgba) -> Div {
    let k = size_px / 24.0;
    let bar = move |x: f32| div().absolute().left(px(x * k)).top(px(5.0 * k)).w(px(3.6 * k)).h(px(14.0 * k)).rounded(px(k)).bg(color);
    div().relative().flex_none().size(px(size_px)).child(bar(6.5)).child(bar(13.9))
}
