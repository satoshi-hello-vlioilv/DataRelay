//! パス確認結果の小窓（Web の `#path-suggestion`。static/app.js の `showPathResult` を写す）。
//!
//! 事前診断の「候補 N件」と、設定の「ファイル存在確認」が開く。中身の答え（`POST /api/path-check` と、診断の項目 `checks[i]`）は同じ形で、
//! 次の 3 つの姿のどれかになる。
//! - 存在した（`ok`）: 「存在を確認しました。」と、見つけたパス
//! - 無いが、近くに候補がある: 設定値と、実在する候補の一覧。各候補に「このパスへ修正」
//! - 無く、候補も無い: 探した順（2 つ以上あるとき）か確認先、と「参照ボタンから再指定してください。」
//!
//! 「このパスへ修正」を押したら、`POST /api/apply-path-suggestion` に渡す 3 つ（項目・対象の id・候補）を [`CandidatesEvent::Apply`] で知らせる。
//! 呼ぶのは窓の外枠（`Shell`）。閉じる（×）は `parts::Closed`。

use crate::parts::{self, button, sh, Kind};
use crate::scene::Scene;
use crate::theme::{self, c};
use gpui::{div, prelude::*, px, AnyView, App, Context, FontWeight, IntoElement, Render, Window};
use serde_json::{json, Value};

/// 探した場所（`tried` の 1 件）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tried {
    pub label: String,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Model {
    /// 存在を確認できたか
    pub ok: bool,
    /// 設定されている値
    pub configured: String,
    /// 見つけた（確認した）パス
    pub resolved: String,
    /// 実在する修正候補
    pub candidates: Vec<String>,
    /// 探した順
    pub tried: Vec<Tried>,
    /// 修正を中身へ渡すときの項目・対象（答えのまま持つ。無ければ null）
    pub item: Value,
    pub job_id: Value,
}

/// 答え（`/api/path-check`、または診断の `checks[i]`）→ 小窓の中身。
pub fn parse(d: &Value) -> Model {
    let s = |k: &str| d.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let list = |k: &str| d.get(k).and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
    Model {
        ok: d["ok"].as_bool() == Some(true),
        configured: s("configured"),
        resolved: s("resolved"),
        candidates: list("candidates").iter().filter_map(|x| x.as_str().map(str::to_string)).collect(),
        tried: list("tried")
            .iter()
            .map(|x| Tried { label: x["label"].as_str().unwrap_or("").to_string(), path: x["path"].as_str().unwrap_or("").to_string() })
            .collect(),
        item: d.get("item").cloned().unwrap_or(Value::Null),
        job_id: d.get("job_id").cloned().unwrap_or(Value::Null),
    }
}

/// 「このパスへ修正」の本文（`POST /api/apply-path-suggestion`。Web の `apply-suggestion`）。
pub fn apply_body(m: &Model, candidate: &str) -> Value {
    json!({"item": m.item, "job_id": m.job_id, "candidate": candidate})
}

/// 窓へ知らせる押された物。閉じる（×）は `parts::Closed`。
#[derive(Clone, Debug, PartialEq)]
pub enum CandidatesEvent {
    /// 「このパスへ修正」。中身へ渡す 3 つ
    Apply { item: Value, job_id: Value, candidate: String },
}

impl gpui::EventEmitter<CandidatesEvent> for CandidatesView {}
impl gpui::EventEmitter<parts::Closed> for CandidatesView {}

pub struct CandidatesView {
    model: Model,
}

impl CandidatesView {
    pub fn new(model: Model) -> Self {
        CandidatesView { model }
    }
}

/// パスの字（Web の `code`）。長いときは折り返す。
fn code(text: &str) -> gpui::Div {
    div()
        .px(px(5.0))
        .py(px(1.0))
        .rounded(px(4.0))
        .bg(c(0xeef3f5))
        .text_size(px(11.5))
        .text_color(c(theme::TEXT))
        .child(sh(text.to_string()))
}

fn line(label: &str, text: &str) -> gpui::Div {
    div().flex().flex_wrap().items_center().gap(px(6.0)).text_size(px(theme::size::BASE)).child(sh(label.to_string())).child(code(text))
}

fn verdict(text: &str, good: bool) -> gpui::Div {
    div()
        .text_size(px(theme::size::BASE))
        .font_weight(FontWeight::EXTRA_BOLD)
        .text_color(c(if good { theme::OK } else { theme::BAD }))
        .child(sh(text.to_string()))
}

fn plain(text: &str) -> gpui::Div {
    div().text_size(px(theme::size::BASE)).text_color(c(theme::TEXT)).child(sh(text.to_string()))
}

impl Render for CandidatesView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let m = &self.model;
        let mut body = div().flex().flex_col().gap(px(9.0));
        if m.ok {
            body = body.child(verdict("存在を確認しました。", true)).child(code(&m.resolved));
        } else if !m.candidates.is_empty() {
            body = body
                .child(verdict("設定先には存在しません。", false))
                .child(line("設定値:", &m.configured))
                .child(plain("実在する修正候補:"))
                .child(div().flex().flex_col().gap(px(7.0)).children(m.candidates.iter().enumerate().map(|(i, cand)| {
                    let (item, job_id, path) = (m.item.clone(), m.job_id.clone(), cand.clone());
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .p(px(9.0))
                        .rounded(px(7.0))
                        .border_1()
                        .border_color(c(0xdbe5ea))
                        .bg(c(0xf4f8fa))
                        .child(parts::squeeze(div()).flex_1().child(code(cand)))
                        .child(
                            div()
                                .id(sh(format!("cand-apply-{i}")))
                                .cursor_pointer()
                                .flex_none()
                                .child(button("このパスへ修正", Kind::Primary, true))
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    cx.emit(CandidatesEvent::Apply { item: item.clone(), job_id: job_id.clone(), candidate: path.clone() })
                                })),
                        )
                })));
        } else {
            body = body.child(verdict("ファイルが見つかりません。", false));
            if m.tried.len() > 1 {
                body = body.child(plain("探した順:")).child(div().flex().flex_col().gap(px(4.0)).pl(px(8.0)).children(
                    m.tried.iter().enumerate().map(|(i, t)| {
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(6.0))
                            .text_size(px(12.0))
                            .child(sh(format!("{}.", i + 1)))
                            .child(div().font_weight(FontWeight::BOLD).text_color(c(0x435661)).child(sh(t.label.clone())))
                            .child(code(&t.path))
                    }),
                ));
            } else {
                body = body.child(line("確認先:", &m.resolved));
            }
            body = body.child(
                div()
                    .text_size(px(theme::size::BASE))
                    .font_weight(FontWeight::BOLD)
                    .text_color(c(theme::BAD))
                    .child("上2階層・下1階層の検索範囲にも候補がありません。参照ボタンから再指定してください。"),
            );
        }
        parts::dialog(parts::modal_with_close(
            760.0,
            "",
            "パス確認結果",
            body,
            None,
            Some(Box::new(cx.listener(|_, _, _, cx| cx.emit(parts::Closed)))),
        ))
    }
}

// --- 撮影の場面 ---

/// 近くに候補がある姿（診断の「候補 3件」を押したあと）。
pub fn sample_candidates() -> Value {
    json!({
        "item": "rne", "job_id": "job-sales", "configured": r"\\fileserver\share\rne\在庫一覧_2026.rne",
        "candidates": [r"\\fileserver\share\rne\在庫一覧_2026年度.rne", r"\\fileserver\share\rne\old\在庫一覧_2026.rne", r"D:\data\rne\在庫一覧_2026.rne"]
    })
}

/// 探した場所に無く、候補も無い姿。
pub fn sample_missing() -> Value {
    json!({
        "ok": false, "item": "rne", "job_id": "job-sales", "resolved": r"\\fileserver\share\rne\在庫一覧_2026.rne",
        "tried": [
            {"label": "設定の場所", "path": r"\\fileserver\share\rne\在庫一覧_2026.rne"},
            {"label": "アプリの置き場", "path": r"C:\DataRelay\rne\在庫一覧_2026.rne"}
        ]
    })
}

fn build_candidates(_: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|_| CandidatesView::new(parse(&sample_candidates()))).into()
}

fn build_missing(_: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|_| CandidatesView::new(parse(&sample_missing()))).into()
}

fn build_found(_: &mut Window, cx: &mut App) -> AnyView {
    let d = json!({"ok": true, "resolved": r"\\fileserver\share\rne\在庫一覧_2026.rne"});
    cx.new(|_| CandidatesView::new(parse(&d))).into()
}

pub fn scenes() -> Vec<Scene> {
    vec![
        Scene { name: "candidates-list", build: build_candidates },
        Scene { name: "candidates-missing", build: build_missing },
        Scene { name: "candidates-found", build: build_found },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_three_shapes_are_told_apart() {
        let m = parse(&sample_candidates());
        assert!(!m.ok);
        assert_eq!(m.candidates.len(), 3);
        assert_eq!(m.item, json!("rne"));
        let miss = parse(&sample_missing());
        assert!(!miss.ok && miss.candidates.is_empty());
        assert_eq!(miss.tried.len(), 2);
        assert_eq!(miss.tried[1], Tried { label: "アプリの置き場".into(), path: r"C:\DataRelay\rne\在庫一覧_2026.rne".into() });
        assert!(parse(&json!({"ok": true, "resolved": "x"})).ok);
    }

    #[test]
    fn a_diagnostic_check_without_ok_is_not_found() {
        // 診断の項目には `ok` が無い（`level` で示す）。Web は `d.ok` が偽なので、候補の姿か、見つからない姿になる
        let m = parse(&json!({"group": "フォルダー", "level": "error", "item": "rne", "candidates": ["a"]}));
        assert!(!m.ok);
        assert_eq!(m.candidates, vec!["a".to_string()]);
        assert_eq!(m.configured, "");
        // 候補が文字でない物は拾わない
        assert!(parse(&json!({"candidates": [1, null, {"x": 1}]})).candidates.is_empty());
    }

    #[test]
    fn missing_fields_are_empty_not_a_panic() {
        let m = parse(&json!({}));
        assert!(!m.ok && m.candidates.is_empty() && m.tried.is_empty());
        assert_eq!((m.item, m.job_id), (Value::Null, Value::Null));
        assert!(parse(&Value::Null).configured.is_empty());
    }

    #[test]
    fn apply_body_carries_item_job_and_candidate() {
        let m = parse(&sample_candidates());
        assert_eq!(apply_body(&m, "D:/x.rne"), json!({"item": "rne", "job_id": "job-sales", "candidate": "D:/x.rne"}));
        // 項目・対象が無い答えでも、null のまま渡す（中身が決まった文で断る）
        assert_eq!(apply_body(&parse(&json!({})), "p"), json!({"item": null, "job_id": null, "candidate": "p"}));
    }
}
