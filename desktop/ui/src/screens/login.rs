//! Navigator への接続（Web の `#login-dialog`。static/app.js の openLoginDialog を写す）。
//!
//! 使う問い合わせ: GET /api/login（保存の有無・保存先・共有の symnavim.conf の見つかり方）。入れる 3 欄は本物の入力欄（日本語入力に対応した部品）。
//! 押した物は `LoginEvent` で窓へ知らせる（保存・取り込み・あとで・使わない）。保存そのものは窓が中身へ渡す。

use crate::parts::{self, button, field_input, sh, text_state, Kind};
use crate::scene::Scene;
use crate::theme::{self, c};
use gpui::{div, prelude::*, px, AnyView, App, Context, Entity, FontWeight, IntoElement, Render, Window};
use gpui_component::input::InputState;
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Conf {
    pub path: String,
    pub server: String,
    pub user: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Model {
    pub saved: bool,
    pub server: String,
    pub user: String,
    pub where_: String,
    pub conf: Option<Conf>,
    /// 最初の起動の案内か（「Navigator は使わない」を出し、「あとで」の字を替える）
    pub first: bool,
    pub error: String,
}

impl Model {
    pub fn title(&self) -> &'static str {
        if self.saved {
            "接続情報を変更"
        } else {
            "接続情報を登録"
        }
    }

    /// 共有の symnavim.conf を取り込めると案内するか（見つかっていて、まだ保存していないとき）。
    pub fn offer(&self) -> bool {
        self.conf.is_some() && !self.saved
    }

    pub fn later_label(&self) -> &'static str {
        if self.first {
            "あとで"
        } else {
            "やめる"
        }
    }

    /// 欄に入れておく値（保存済みならその値、取り込みを案内するときは共有の値）。
    pub fn prefill(&self) -> (String, String) {
        match (&self.conf, self.saved) {
            (_, true) => (self.server.clone(), self.user.clone()),
            (Some(c), false) => (c.server.clone(), c.user.clone()),
            _ => (String::new(), String::new()),
        }
    }
}

/// GET /api/login の答え → 画面の形。`conf` は `{ok,path,server,user}`。
pub fn parse(v: &Value, first: bool) -> Model {
    let s = |x: &Value, k: &str| x.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let conf = v.get("conf").filter(|c| c.get("ok").and_then(Value::as_bool) == Some(true)).map(|c| Conf {
        path: s(c, "path"),
        server: s(c, "server"),
        user: s(c, "user"),
    });
    Model {
        saved: v.get("saved").and_then(Value::as_bool).unwrap_or(false),
        server: s(v, "server"),
        user: s(v, "user"),
        where_: {
            let w = s(v, "where");
            if w.is_empty() {
                "このPCの保存場所".into()
            } else {
                w
            }
        },
        conf,
        first,
        error: String::new(),
    }
}

/// 窓へ知らせる押された物。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoginEvent {
    /// 「このPCに保存」。入れた 3 欄の値（パスワードは空のとき「変えない」）
    Save { server: String, user: String, password: String },
    /// 「この内容で取り込む」（共有の symnavim.conf をそのまま）
    Import,
    /// 「あとで」「やめる」
    Later,
    /// 「Navigator は使わない」（最初の案内だけ）
    Skip,
}

impl gpui::EventEmitter<LoginEvent> for LoginView {}

pub struct LoginView {
    model: Model,
    server: Entity<InputState>,
    user: Entity<InputState>,
    password: Entity<InputState>,
}

impl LoginView {
    /// 3 欄を作る（欄の初めの値は `Model::prefill`。パスワードは伏せ字で、空から始める）。
    pub fn new(model: Model, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (server, user) = model.prefill();
        let password_hint = if model.saved { "変えないときは空のまま" } else { "" };
        LoginView {
            server: text_state(window, cx, &server, "", false),
            user: text_state(window, cx, &user, "", false),
            password: text_state(window, cx, "", password_hint, true),
            model,
        }
    }

    /// いま入っている 3 欄の値（Web と同じく、そのまま渡す。確かめは中身がする）。
    pub fn values(&self, cx: &gpui::App) -> (String, String, String) {
        (self.server.read(cx).value().to_string(), self.user.read(cx).value().to_string(), self.password.read(cx).value().to_string())
    }

    /// 保存の押下。値の確かめは中身（`POST /api/login`）がして、足りなければ答えの `error` を `show_error` で出す（Web の `loginAfterSave` と同じ）。
    fn save(&mut self, cx: &mut Context<Self>) {
        let (server, user, password) = self.values(cx);
        self.model.error.clear();
        cx.emit(LoginEvent::Save { server, user, password });
        cx.notify();
    }

    /// 出ている誤りの字（無ければ空）。
    pub fn error(&self) -> &str {
        &self.model.error
    }

    /// 開いたときに打ち始める欄へ移す（Web の `openLoginDialog` と同じ。保存済みならパスワード、まだなら接続先）。
    pub fn focus_first(&self, window: &mut Window, cx: &mut Context<Self>) {
        use gpui::Focusable as _;
        let field = if self.model.saved { &self.password } else { &self.server };
        let h = field.read(cx).focus_handle(cx);
        window.focus(&h, cx);
    }

    pub fn show_error(&mut self, text: &str, cx: &mut Context<Self>) {
        self.model.error = text.to_string();
        cx.notify();
    }
}

impl gpui::EventEmitter<crate::parts::Closed> for LoginView {}

impl Render for LoginView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let m = &self.model;
        let lead = if m.first {
            "RNE で Navigator からデータを取り出すには、接続先と利用者ID・パスワードが要ります。\n"
        } else {
            ""
        };
        let lead = format!(
            "{lead}入れた内容は このPCのあなただけ が読める形で保存し、ログインのたびにそこから使います。共有のフォルダーには置きません。"
        );
        let offer = m.conf.as_ref().filter(|_| m.offer()).map(|k| {
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .px(px(12.0))
                .py(px(10.0))
                .rounded(px(8.0))
                .border_1()
                .border_color(c(0xcfe3d9))
                .bg(c(0xf2f9f5))
                .text_size(px(12.0))
                .text_color(c(0x2b4f40))
                .child("共有の symnavim.conf が見つかりました。この内容をそのまま取り込めます（打ち直す必要はありません）。")
                .child(parts::ellipsis(div()).text_size(px(11.5)).child(sh(k.path.clone())))
                .child(div().child(sh(format!("サーバー {} ／ 利用者ID {}", k.server, k.user))))
                .child(
                    div().flex().child(
                        div()
                            .id("login-import")
                            .cursor_pointer()
                            .child(button("この内容で取り込む", Kind::Primary, false))
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(LoginEvent::Import))),
                    ),
                )
        });
        let body = div()
            .flex()
            .flex_col()
            .child(div().mb(px(10.0)).text_size(px(12.5)).line_height(px(21.0)).text_color(c(0x38505c)).child(sh(lead)))
            .children(offer.map(|o| div().mb(px(12.0)).child(o)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(9.0))
                    .child(field_input("サーバー", &self.server))
                    .child(field_input("利用者ID", &self.user))
                    .child(field_input("パスワード", &self.password)),
            )
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap(px(8.0))
                    .mt(px(12.0))
                    .text_size(px(11.0))
                    .text_color(c(theme::MUTED))
                    .child(div().flex_none().font_weight(FontWeight::BOLD).text_color(c(0x4b6470)).child("保存先"))
                    .child(parts::squeeze(div()).child(sh(m.where_.clone()))),
            )
            .children((!m.error.is_empty()).then(|| {
                div()
                    .mt(px(10.0))
                    .px(px(10.0))
                    .py(px(8.0))
                    .rounded(px(6.0))
                    .border_l_4()
                    .border_color(c(0xc9574c))
                    .bg(c(0xfdf0ee))
                    .text_size(px(12.0))
                    .text_color(c(0x8f352c))
                    .child(sh(m.error.clone()))
            }));
        let mut foot = Vec::new();
        if m.first {
            foot.push(
                div()
                    .id("login-skip")
                    .cursor_pointer()
                    .child(button("Navigator は使わない", Kind::Text, false).text_color(c(theme::MUTED)))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(LoginEvent::Skip)))
                    .into_any_element(),
            );
            foot.push(parts::spacer());
        }
        foot.push(
            div()
                .id("login-later")
                .cursor_pointer()
                .child(button(m.later_label(), Kind::Secondary, false))
                .on_click(cx.listener(|_, _, _, cx| cx.emit(LoginEvent::Later)))
                .into_any_element(),
        );
        foot.push(
            div()
                .id("login-save")
                .cursor_pointer()
                .child(button("このPCに保存", Kind::Primary, false))
                .on_click(cx.listener(|this, _, _, cx| this.save(cx)))
                .into_any_element(),
        );
        parts::dialog(parts::modal_with_close(
            560.0,
            "Navigator への接続",
            m.title(),
            body,
            Some(parts::foot_row(foot)),
            Some(Box::new(cx.listener(|_, _, _, cx| cx.emit(parts::Closed)))),
        ))
    }
}

fn first_model() -> Model {
    Model {
        saved: false,
        where_: "このPCの資格情報マネージャー".into(),
        conf: Some(Conf {
            path: r"\\fileserver\share\navigator\symnavim.conf".into(),
            server: "navi-srv01".into(),
            user: "report_user".into(),
        }),
        first: true,
        ..Model::default()
    }
}

fn build_first(window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| LoginView::new(first_model(), window, cx)).into()
}

fn build_saved(window: &mut Window, cx: &mut App) -> AnyView {
    let model = Model {
        saved: true,
        server: "navi-srv01".into(),
        user: "report_user".into(),
        where_: "このPCの資格情報マネージャー".into(),
        error: "保存できませんでした: 接続先に届きません".into(),
        ..Model::default()
    };
    cx.new(|cx| LoginView::new(model, window, cx)).into()
}

pub fn scenes() -> Vec<Scene> {
    vec![Scene { name: "login-first", build: build_first }, Scene { name: "login-saved", build: build_saved }]
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn offer_only_when_conf_found_and_nothing_saved() {
        let m = first_model();
        assert!(m.offer());
        assert_eq!(m.prefill(), ("navi-srv01".into(), "report_user".into()));
        assert_eq!((m.title(), m.later_label()), ("接続情報を登録", "あとで"));
        let saved = Model { saved: true, server: "s".into(), user: "u".into(), ..m };
        assert!(!saved.offer());
        assert_eq!(saved.prefill(), ("s".into(), "u".into()));
        assert_eq!((saved.title(), saved.later_label()), ("接続情報を変更", "あとで"));
        assert_eq!(Model { first: false, ..saved }.later_label(), "やめる");
    }

    #[test]
    fn parse_reads_the_login_answer() {
        let m = parse(&json!({"saved": false, "conf": {"ok": true, "path": "p", "server": "s", "user": "u"}}), true);
        assert_eq!(m.conf, Some(Conf { path: "p".into(), server: "s".into(), user: "u".into() }));
        assert_eq!(m.where_, "このPCの保存場所");
        assert!(parse(&json!({"conf": {"ok": false}}), false).conf.is_none());
    }
}
