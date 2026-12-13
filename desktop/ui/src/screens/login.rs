//! Navigator への接続（Web の `#login-dialog`。static/app.js の openLoginDialog を写す）。
//!
//! 使う問い合わせ: GET /api/login（保存の有無・保存先・共有の symnavim.conf の見つかり方）。入れる 3 欄は段 5 で本物の入力欄にする。

use crate::parts::{self, button, field, sh, Kind};
use crate::scene::Scene;
use crate::theme::{self, c};
use gpui::{div, prelude::*, px, AnyView, App, Context, FontWeight, IntoElement, Render, Window};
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

pub struct LoginView {
    model: Model,
}

impl gpui::EventEmitter<crate::parts::Closed> for LoginView {}

impl Render for LoginView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let m = &self.model;
        let (server, user) = m.prefill();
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
                .child(div().flex().child(button("この内容で取り込む", Kind::Primary, false)))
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
                    .child(field("サーバー", &server, "", false))
                    .child(field("利用者ID", &user, "", false))
                    .child(field("パスワード", "", if m.saved { "変えないときは空のまま" } else { "" }, true)),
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
            foot.push(button("Navigator は使わない", Kind::Text, false).text_color(c(theme::MUTED)).into_any_element());
            foot.push(parts::spacer());
        }
        foot.push(button(m.later_label(), Kind::Secondary, false).into_any_element());
        foot.push(button("このPCに保存", Kind::Primary, false).into_any_element());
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

fn build_first(_: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|_| LoginView { model: first_model() }).into()
}

fn build_saved(_: &mut Window, cx: &mut App) -> AnyView {
    let model = Model {
        saved: true,
        server: "navi-srv01".into(),
        user: "report_user".into(),
        where_: "このPCの資格情報マネージャー".into(),
        error: "保存できませんでした: 接続先に届きません".into(),
        ..Model::default()
    };
    cx.new(|_| LoginView { model }).into()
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
