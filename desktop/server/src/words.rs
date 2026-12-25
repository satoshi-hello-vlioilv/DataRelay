//! サーバー版での言い方。画面と中身の文は、1 台の PC で動く窓の版に合わせて書いてあるので、サーバーが返すときに言い換える。
//!
//! 言い換えるのは、画面の部品（HTML・JS）と、このサーバーの様子を伝える答えだけ。利用者が登録した物（設定・マスタ・データ）は通さない
//! （言い換えた字が、保存で元の登録に混ざるため）。

use datarelay_core::Reply;

/// （窓の版の言い方, サーバー版の言い方）。上から順に当てる。長い文を先に置く。
const WORDS: [(&str, &str); 6] = [
    (
        "と書いた場所は、PCごとに実体が変わります。特定の人のフォルダーを絶対パスで書くと、別のPCではその人のフォルダーを指してしまいます。",
        "と書いた場所は、サーバーの中の、アプリ専用の置き場を指します。",
    ),
    ("NAVIAPの置き場所はPCによって変わります。", "サーバーの中の、NAVIAPの置き場所を書きます。"),
    ("このPCのあなただけ", "サーバーを動かす利用者だけ"),
    ("このPC", "このサーバー"),
    ("この PC ", "このサーバー"),
    ("この PC", "このサーバー"),
];

/// サーバーの様子（場所・Navigator・接続情報・登録の確かめ）を伝える問い合わせ。
const TELLS: [&str; 7] = [
    "/api/server/handover",
    "/api/machine-paths",
    "/api/navigator-api",
    "/api/validate",
    "/api/login",
    "/api/path-check",
    "/api/bundle/import",
];

/// 利用者が書いた場所も入る答え。札の名前（値が丸ごと「このPC」）だけを言い換え、書いた場所には触らない。
const LABELS: &str = "/api/path-convert";

fn reworded(path: &str, status: u16) -> bool {
    path == "/" || path == "/static/app.js" || TELLS.iter().any(|t| path.starts_with(t)) || (path.starts_with("/api/") && status >= 400)
}

pub fn ours(path: &str, mut r: Reply) -> Reply {
    let words: &[(&str, &str)] = match () {
        _ if path == LABELS && r.status < 400 => &[("\"このPC\"", "\"このサーバー\"")],
        _ if reworded(path, r.status) => &WORDS,
        _ => return r,
    };
    // 字でない物（あれば）は、そのまま返す
    if let Ok(text) = std::str::from_utf8(&r.body) {
        if text.contains("PC") {
            r.body = words.iter().fold(text.to_string(), |t, (from, to)| t.replace(from, to)).into_bytes();
            r.headers.retain(|(k, _)| !k.eq_ignore_ascii_case("content-length"));
        }
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(path: &str, status: u16, body: &str) -> String {
        String::from_utf8(ours(path, Reply { status, headers: vec![], body: body.into() }).body).unwrap()
    }

    #[test]
    fn the_screen_and_the_reports_speak_of_the_server() {
        assert_eq!(said("/api/machine-paths", 200, "1件がこのPCでは使えません"), "1件がこのサーバーでは使えません");
        assert_eq!(said("/api/login", 200, "このPCのあなただけが読める"), "サーバーを動かす利用者だけが読める");
        assert_eq!(said("/api/text-layouts", 400, "この PC にありません"), "このサーバーにありません");
        assert_eq!(said("/api/config", 200, "このPCの一覧"), "このPCの一覧", "登録した物は、書いたとおりに返す");
        assert_eq!(
            said("/api/path-convert", 200, r#"{"label":"このPC","rest":"\\このPCの控え"}"#),
            r#"{"label":"このサーバー","rest":"\\このPCの控え"}"#
        );
        assert_eq!(said("/api/data-viewer/x", 200, "このPC"), "このPC");
    }

    /// 言い換える前の文が画面から消えていたら、ここも直す（言い換えたつもりで、窓の版の文が出てしまうため）
    #[test]
    fn every_phrase_is_still_on_the_screen() {
        let at = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let all = ["templates/index.html", "static/app.js"].map(|p| std::fs::read_to_string(at.join(p)).unwrap()).concat();
        for (from, _) in WORDS.iter().filter(|w| !w.0.starts_with("この PC")) {
            assert!(all.contains(from), "画面に無い: {from}");
        }
        let now = said("/", 200, &all);
        assert!(!now.contains("このPC") && !now.contains("この PC"));
    }
}
