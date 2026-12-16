//! 事前診断結果（Web の `#diagnostic-dialog`。static/app.js の renderDiagnostics を写す）。
//!
//! 答えの形は POST /api/validate: `{ok, summary, counts:{ok,warning,error}, search_scope, checks:[{group,level,label,detail,item,candidates}]}`。
//! 項目が多いときは結果の部分だけが縦に送れる（見出し・集計・足元は残す）。送りの棒は、はみ出すときだけ出る（parts::VBar）。

use crate::parts::{self, button, sh, tag, Kind, VBar};
use crate::scene::Scene;
use crate::theme::{self, c};
use gpui::{div, prelude::*, px, relative, AnyView, App, Context, FontWeight, IntoElement, Render, Window};
use serde_json::{json, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Ok,
    Warning,
    Error,
}

impl Level {
    fn from(s: &str) -> Level {
        match s {
            "ok" => Level::Ok,
            "warning" => Level::Warning,
            _ => Level::Error,
        }
    }

    /// 行の左の札の字（Web と同じ）。
    pub fn word(self) -> &'static str {
        match self {
            Level::Ok => "OK",
            Level::Warning => "注意",
            Level::Error => "要修正",
        }
    }

    /// （字の色, 地の色）
    fn colors(self) -> (u32, u32) {
        match self {
            Level::Ok => (0x087a57, 0xdff3eb),
            Level::Warning => (0x81591b, 0xf7ecd7),
            Level::Error => (0xa5372c, 0xfbe2df),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    pub level: Level,
    pub label: String,
    pub detail: String,
    pub candidates: usize,
    /// 項目の答えのまま（「候補 N件」を押したとき、パス確認結果の窓へ渡す）
    pub raw: Value,
    /// 接続情報の項目が済んでいないとき「接続情報を開く」を添える
    pub open_login: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    pub name: String,
    pub checks: Vec<Check>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Model {
    pub ok: bool,
    pub summary: String,
    pub counts: (i64, i64, i64),
    pub scope: String,
    pub groups: Vec<Group>,
}

/// 項目を、現れた順のまま group ごとに束ねる（Web の groups と同じ。順番は最初に出た group の順）。
pub fn parse(v: &Value) -> Model {
    let s = |x: &Value, k: &str| x.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let n = |k: &str| v["counts"][k].as_i64().unwrap_or(0);
    let mut groups: Vec<Group> = Vec::new();
    for x in v["checks"].as_array().map(Vec::as_slice).unwrap_or(&[]) {
        let level = Level::from(&s(x, "level"));
        let check = Check {
            level,
            label: s(x, "label"),
            detail: s(x, "detail"),
            candidates: x["candidates"].as_array().map_or(0, Vec::len),
            raw: x.clone(),
            open_login: s(x, "item") == "login" && level != Level::Ok,
        };
        let name = s(x, "group");
        match groups.iter_mut().find(|g| g.name == name) {
            Some(g) => g.checks.push(check),
            None => groups.push(Group { name, checks: vec![check] }),
        }
    }
    Model {
        ok: v["ok"].as_bool().unwrap_or(false),
        summary: s(v, "summary"),
        counts: (n("ok"), n("warning"), n("error")),
        scope: s(v, "search_scope"),
        groups,
    }
}

pub struct DiagnosticView {
    model: Model,
    bar: VBar,
}

impl DiagnosticView {
    pub fn new(model: Model) -> Self {
        DiagnosticView { model, bar: VBar::new() }
    }
}

fn check_row(k: &Check, first: bool, cx: &Context<DiagnosticView>) -> impl IntoElement {
    let (fg, bg) = k.level.colors();
    let row = div()
        .flex()
        .items_center()
        .gap(px(10.0))
        .px(px(12.0))
        .py(px(9.0))
        .child(
            div()
                .w(px(56.0))
                .flex_none()
                .flex()
                .justify_center()
                .py(px(3.0))
                .rounded(px(6.0))
                .bg(c(bg))
                .text_size(px(9.0))
                .font_weight(FontWeight::BLACK)
                .text_color(c(fg))
                .child(k.level.word()),
        )
        .child(
            parts::squeeze(div())
                .flex()
                .flex_col()
                .flex_1()
                .gap(px(2.0))
                .child(div().text_size(px(11.0)).font_weight(FontWeight::BOLD).text_color(c(0x284853)).child(sh(k.label.clone())))
                .child(div().text_size(px(10.0)).text_color(c(0x667d85)).child(sh(k.detail.clone()))),
        )
        // Web の `.fix`: パス確認結果の窓を開く（開くのは窓＝Shell が `Candidates` を受けてする）
        .children((k.candidates > 0).then(|| {
            let raw = k.raw.clone();
            div()
                .id(sh(format!("diag-fix-{}", k.label)))
                .cursor_pointer()
                .child(button(&format!("候補 {}件", k.candidates), Kind::Secondary, true))
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(DiagnosticEvent::Candidates(raw.clone()))))
        }))
        // Web の `.login-go`: 診断の窓を閉じて、接続情報の窓を開く（閉じるのは窓＝Shell が `OpenLogin` を受けてする）
        .children(k.open_login.then(|| {
            div()
                .id(sh(format!("diag-login-{}", k.label)))
                .cursor_pointer()
                .child(button("接続情報を開く", Kind::Secondary, true))
                .on_click(cx.listener(|_, _, _, cx| cx.emit(DiagnosticEvent::OpenLogin)))
        }));
    if first {
        row
    } else {
        row.border_t_1().border_color(c(0xedf1f2))
    }
}

fn group_block(g: &Group, cx: &Context<DiagnosticView>) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .mb(px(12.0))
        .rounded(px(10.0))
        .border_1()
        .border_color(c(0xdce6e9))
        .bg(c(theme::SURFACE))
        .overflow_hidden()
        .child(
            div()
                .flex()
                .justify_between()
                .items_baseline()
                .px(px(12.0))
                .py(px(8.0))
                .bg(c(0xf0f5f6))
                .text_size(px(11.0))
                .font_weight(FontWeight::BOLD)
                .text_color(c(0x365661))
                .child(sh(g.name.clone()))
                .child(
                    div()
                        .text_size(px(9.0))
                        .font_weight(FontWeight::NORMAL)
                        .text_color(c(0x789099))
                        .child(sh(format!("{}項目", g.checks.len()))),
                ),
        )
        .children(g.checks.iter().enumerate().map(|(i, k)| check_row(k, i == 0, cx)).collect::<Vec<_>>())
}

impl gpui::EventEmitter<crate::parts::Closed> for DiagnosticView {}

/// 窓へ知らせる押された物。閉じる（×・足元の「閉じる」）は `parts::Closed`。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiagnosticEvent {
    /// 接続情報が済んでいない項目の「接続情報を開く」。診断の窓を閉じて、接続情報の窓を開く
    OpenLogin,
    /// 「候補 N件」。その項目の答え（`checks[i]`）を持って、パス確認結果の窓を開く
    Candidates(Value),
}

impl gpui::EventEmitter<DiagnosticEvent> for DiagnosticView {}

impl Render for DiagnosticView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.bar.settle(cx);
        let m = &self.model;
        let head = div()
            .flex()
            .items_center()
            .justify_between()
            .px(px(18.0))
            .py(px(15.0))
            .bg(c(theme::SURFACE))
            .rounded_t(px(16.0))
            .border_b_1()
            .border_color(c(0xdce6e9))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(div().text_size(px(9.0)).font_weight(FontWeight::BOLD).text_color(c(0x718892)).child("PRE-FLIGHT DIAGNOSTICS"))
                    .child(div().mt(px(2.0)).text_size(px(21.0)).font_weight(FontWeight::BOLD).child("事前診断結果")),
            )
            .child(parts::close_x_with(Some(Box::new(cx.listener(|_, _, _, cx| cx.emit(parts::Closed))))));
        let summary = div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .px(px(18.0))
            .py(px(12.0))
            .bg(c(0xedf5f5))
            .border_b_1()
            .border_color(c(0xd7e6e5))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(16.0))
                    .child(
                        div()
                            .text_size(px(14.0))
                            .font_weight(FontWeight::BLACK)
                            .text_color(c(if m.ok { theme::OK } else { 0xa5372c }))
                            .child(sh(m.summary.clone())),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .justify_end()
                            .gap(px(6.0))
                            .child(tag(&format!("正常 {}", m.counts.0), 0x087a57, 0xdff3eb))
                            .child(tag(&format!("注意 {}", m.counts.1), 0x81591b, 0xf7ecd7))
                            .child(tag(&format!("要修正 {}", m.counts.2), 0xa5372c, 0xfbe2df)),
                    ),
            )
            .children((!m.scope.is_empty()).then(|| div().text_size(px(10.5)).text_color(c(0x60777f)).child(sh(m.scope.clone()))));
        let results = self.bar.wrap(
            "diag-results",
            div().px(px(18.0)).pt(px(12.0)).pb(px(18.0)).children(m.groups.iter().map(|g| group_block(g, cx)).collect::<Vec<_>>()),
        );
        let foot = div()
            .flex_none()
            .flex()
            .justify_end()
            .px(px(18.0))
            .py(px(10.0))
            .bg(c(theme::SURFACE))
            .rounded_b(px(16.0))
            .border_t_1()
            .border_color(c(0xdce6e9))
            .child(
                div()
                    .id("diag-close-foot")
                    .cursor_pointer()
                    .child(button("閉じる", Kind::Secondary, false))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(parts::Closed))),
            );
        let card = div()
            .flex()
            .flex_col()
            .w(px(960.0))
            .max_w(relative(0.94))
            .max_h(relative(0.88))
            .overflow_hidden()
            .rounded(px(16.0))
            .bg(c(0xf7fafb))
            .shadow_lg()
            .child(head)
            .child(summary)
            .child(results)
            .child(foot);
        parts::dialog(card)
    }
}

pub(crate) fn sample(long: bool) -> Value {
    let mut checks = vec![
        json!({"group":"接続","level":"ok","label":"Navigator API","detail":"DLL を読み込めました（64bit）","item":"dll"}),
        json!({"group":"接続","level":"error","label":"ログイン情報","detail":"接続情報がまだ登録されていません","item":"login"}),
        json!({"group":"フォルダー","level":"warning","label":"出力先 受注明細","detail":"共有フォルダーの空きが少なくなっています（残り 2 GB）","item":"output"}),
        json!({"group":"フォルダー","level":"error","label":"RNE 在庫一覧","detail":"フォルダーが見つかりません。近い場所に候補があります","item":"rne","candidates":["a","b","c"]}),
    ];
    if long {
        for i in 1..=14 {
            checks.push(json!({"group":"対象の設定","level":"ok","label":format!("対象 {i:02} 出力ファイル名"),"detail":format!("ファイル名の指定は有効です（出力先 \\\\fileserver\\share\\out\\{i:02}）"),"item":"job"}));
        }
        for i in 1..=4 {
            checks.push(
                json!({"group":"自動実行","level":"ok","label":format!("ルール {i}"),"detail":"次の実行は明日 06:00 です","item":"rule"}),
            );
        }
    }
    let ng = checks.iter().filter(|c| c["level"] == "error").count();
    let ok = checks.iter().filter(|c| c["level"] == "ok").count();
    let warn = checks.iter().filter(|c| c["level"] == "warning").count();
    json!({"ok": ng == 0, "summary": if ng == 0 { "実行できます" } else { "直す必要があります" }, "counts": {"ok": ok, "warning": warn, "error": ng},
        "search_scope": "探した場所: 置き場・データの基準・アプリの場所", "checks": checks})
}

fn build_short(_: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|_| DiagnosticView::new(parse(&sample(false)))).into()
}

fn build_long(_: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|_| DiagnosticView::new(parse(&sample(true)))).into()
}

pub fn scenes() -> Vec<Scene> {
    vec![Scene { name: "diagnostic", build: build_short }, Scene { name: "diagnostic-long", build: build_long }]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_keep_first_seen_order_and_counts() {
        let m = parse(&sample(false));
        assert_eq!(m.groups.iter().map(|g| (g.name.as_str(), g.checks.len())).collect::<Vec<_>>(), [("接続", 2), ("フォルダー", 2)]);
        assert_eq!(m.counts, (1, 1, 2));
        assert!(!m.ok);
        assert_eq!(m.groups[1].checks[1].candidates, 3);
    }

    #[test]
    fn login_button_only_for_unfinished_login_item() {
        let m = parse(&sample(false));
        assert!(m.groups[0].checks[1].open_login);
        assert!(!m.groups[0].checks[0].open_login);
        assert_eq!(Level::Warning.word(), "注意");
        assert_eq!(Level::Error.word(), "要修正");
    }
}
