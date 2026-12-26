//! 中身の答えの言い方。中身（desktop/core）の文は「このPC」と言う（写し取った Python の答えと比べ続けるため）ので、サーバーが返すときに言い換える。
//!
//! 言い換えるのは、このサーバーの様子を伝える答えと、断りの文だけ。利用者が登録した物（設定・マスタ・データ）は通さない
//! （言い換えた字が、保存で元の登録に混ざるため）。画面の文（static・templates）は、はじめから「このサーバー」と書く。

use datarelay_core::Reply;

/// （中身の言い方, 返す言い方）。上から順に当てる。長い文を先に置く。
const WORDS: [(&str, &str); 5] = [
    // サーバーは配布の置き場を持たない。相対パスは、データの基準（data）から探す（paths の Bases::rel_bases）
    (
        "配布の置き場（入口の DataRelay.exe があるフォルダー。版が変わっても動きません）。ここに無い物は、データの基準・アプリの場所にあれば",
        "データの基準。ここに無い物は、アプリの場所にあれば",
    ),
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
    TELLS.iter().any(|t| path.starts_with(t)) || (path.starts_with("/api/") && status >= 400)
}

pub fn ours(path: &str, mut r: Reply) -> Reply {
    let words: &[(&str, &str)] = match () {
        _ if path == LABELS && r.status < 400 => &[("\"このPC\"", "\"このサーバー\"")],
        _ if reworded(path, r.status) => &WORDS,
        _ => return r,
    };
    // 字でない物（あれば）は、そのまま返す
    if let Ok(text) = std::str::from_utf8(&r.body) {
        if text.contains("PC") || text.contains(".exe") {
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
        assert_eq!(said("/api/machine-paths", 200, WORDS[0].0), WORDS[0].1, "相対パスの基準は、データの基準");
        assert_eq!(said("/api/login", 200, "このPCのあなただけが読める"), "サーバーを動かす利用者だけが読める");
        assert_eq!(said("/api/text-layouts", 400, "この PC にありません"), "このサーバーにありません");
        assert_eq!(said("/api/config", 200, "このPCの一覧"), "このPCの一覧", "登録した物は、書いたとおりに返す");
        assert_eq!(
            said("/api/path-convert", 200, r#"{"label":"このPC","rest":"\\このPCの控え"}"#),
            r#"{"label":"このサーバー","rest":"\\このPCの控え"}"#
        );
        assert_eq!(said("/api/data-viewer/x", 200, "このPC"), "このPC");
    }

    #[test]
    fn the_screen_itself_speaks_of_the_server() {
        let at = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let core = std::fs::read_to_string(at.join("desktop/core/src/diag.rs")).unwrap();
        assert!(core.contains(WORDS[0].0), "中身の文を直したら、言い換えも直す");
        for p in ["templates/index.html", "static/app.js", "static/app.css"] {
            let text = std::fs::read_to_string(at.join(p)).unwrap();
            assert!(!text.contains("このPC") && !text.contains("この PC"), "{p}: 「このサーバー」と書く");
        }
    }
}
