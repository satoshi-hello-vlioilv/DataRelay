//! 画面を返す部品。窓（Tauri の問い合わせ）とサーバー（HTTP）の両方が使う ―― 画面のひな形・静的ファイル・答えに付ける見出し・保存名の読み取り。
//! 受け口の種類（Tauri か HTTP か）には依らない。答えはどれも `Reply`。

use crate::http::Reply;
use serde_json::json;
use std::path::{Component, Path};

pub fn error_reply(status: u16, kind: &str, message: &str) -> Reply {
    Reply {
        status,
        headers: vec![("Content-Type".into(), "application/json".into())],
        body: serde_json::to_vec(&json!({"ok": false, "error": message, "kind": kind})).unwrap_or_default(),
    }
}

/// 画面（HTML）に付ける Content-Security-Policy。画面の JS が何かの拍子に乗っ取られても（XSS）、外へ送る・外のスクリプトを
/// 読む・埋め込む・よそへフォームを送ることができないようにする。画面はインラインのスクリプトもイベント属性（onclick= など）も
/// 使っていない。インラインの style="…" は使っているので、style だけ 'unsafe-inline' を許す。
pub const CSP: &str = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; \
                       font-src 'self' data:; connect-src 'self'; object-src 'none'; frame-src 'none'; frame-ancestors 'none'; \
                       base-uri 'none'; form-action 'self'";

/// 答えに、共通の見出しを付ける。画面（HTML）なら、だれが答えても CSP を付ける（中身が付けていればそれを使う）。
/// by は、どちらが答えたか（自己診断・不具合の切り分けに使う）。
pub fn dress(mut r: Reply, by: &str) -> Reply {
    let has = |name: &str| r.headers.iter().any(|(k, _)| k.eq_ignore_ascii_case(name));
    let html = r.headers.iter().any(|(k, v)| k.eq_ignore_ascii_case("content-type") && v.to_ascii_lowercase().starts_with("text/html"));
    if html && !has("content-security-policy") {
        r.headers.push(("Content-Security-Policy".into(), CSP.into()));
    }
    r.headers.push(("X-Content-Type-Options".into(), "nosniff".into()));
    r.headers.push(("X-DR-By".into(), by.into()));
    r
}

/// 画面そのもの（/ と /static/…）。アプリのフォルダーからじかに返す。画面の道でなければ None。
pub fn screen(program: &Path, method: &str, path: &str, query: &str) -> Option<Reply> {
    if method != "GET" && method != "HEAD" {
        return None;
    }
    if path == "/" {
        return Some(index_page(&program.join("templates").join("index.html")));
    }
    path.strip_prefix("/static/").map(|rest| static_file(&program.join("static"), rest, query))
}

/// 画面のひな形。毎回読み直させる（版を入れ替えた直後に古い画面を見せない）。
pub fn index_page(file: &Path) -> Reply {
    match std::fs::read(file) {
        Ok(body) => Reply {
            status: 200,
            headers: vec![
                ("Content-Type".into(), "text/html; charset=utf-8".into()),
                ("Cache-Control".into(), "no-store, no-cache, must-revalidate, max-age=0".into()),
            ],
            body,
        },
        Err(e) => error_reply(500, "index_missing", &format!("画面のひな形が読めません（{}）: {e}", file.display())),
    }
}

/// 保存名（filename*=UTF-8''… を優先。Flask の send_file は日本語の名前をこの形で付ける）。attachment でなければ None。
pub fn attachment_name(disp: &str) -> Option<String> {
    let lower = disp.to_ascii_lowercase();
    if !lower.trim_start().starts_with("attachment") {
        return None;
    }
    let mut plain = None;
    for part in disp.split(';').map(str::trim) {
        if let Some(v) = part.strip_prefix("filename*=") {
            let v = v.trim_matches('"');
            let v = v.splitn(3, '\'').nth(2).unwrap_or(v);
            return Some(percent_decode(v));
        }
        if let Some(v) = part.strip_prefix("filename=") {
            plain = Some(v.trim_matches('"').to_string());
        }
    }
    Some(plain.unwrap_or_else(|| "download".into()))
}

pub fn percent_encode(s: &str) -> String {
    s.bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"-_.~/:\\".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect()
}

/// /static/ の下のファイル。アプリの static の外へは出ない（.. や絶対パスは断る）。
pub fn static_file(root: &Path, rest: &str, query: &str) -> Reply {
    let decoded = percent_decode(rest);
    let rel = Path::new(&decoded);
    if rel.components().any(|c| !matches!(c, Component::Normal(_))) {
        return error_reply(404, "not_found", "ありません。");
    }
    match std::fs::read(root.join(rel)) {
        Ok(body) => {
            // 版の付いた URL（?v=指紋。Flask の url_for が付ける）は中身が変わらないので長く使い回す
            let cache = if query.split('&').any(|kv| kv.starts_with("v=")) { "public, max-age=31536000, immutable" } else { "no-cache" };
            Reply {
                status: 200,
                headers: vec![("Content-Type".into(), mime(&decoded).into()), ("Cache-Control".into(), cache.into())],
                body,
            }
        }
        Err(_) => error_reply(404, "not_found", "ありません。"),
    }
}

pub fn mime(path: &str) -> &'static str {
    let ext = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "html" | "htm" => "text/html; charset=utf-8",
        "json" | "map" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "wasm" => "application/wasm",
        "txt" | "md" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

pub fn percent_decode(s: &str) -> String {
    let hex = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2])) {
                out.push(h << 4 | l);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(kind: &str) -> Reply {
        Reply { status: 200, headers: vec![("Content-Type".into(), kind.into())], body: vec![] }
    }
    fn header<'a>(r: &'a Reply, name: &str) -> Option<&'a str> {
        r.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }

    #[test]
    fn html_gets_csp() {
        assert!(CSP.contains("script-src 'self';") && CSP.contains("connect-src 'self'") && CSP.contains("object-src 'none'"));
        assert_eq!(header(&dress(typed("text/html; charset=utf-8"), "shell"), "content-security-policy"), Some(CSP), "画面に CSP");
        let mut own = typed("text/html");
        own.headers.push(("Content-Security-Policy".into(), "default-src 'none'".into()));
        let own = dress(own, "core");
        assert_eq!(header(&own, "content-security-policy"), Some("default-src 'none'"), "中身が付けた物はそのまま");
        assert_eq!(own.headers.iter().filter(|(k, _)| k.eq_ignore_ascii_case("content-security-policy")).count(), 1);
        let js = dress(typed("text/javascript"), "shell");
        assert_eq!(header(&js, "content-security-policy"), None, "画面以外には付けない");
        assert_eq!((header(&js, "x-content-type-options"), header(&js, "x-dr-by")), (Some("nosniff"), Some("shell")));
    }

    #[test]
    fn only_the_screen_paths_are_answered_here() {
        let dir = std::env::temp_dir().join(format!("dr-web-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("static")).unwrap();
        std::fs::create_dir_all(dir.join("templates")).unwrap();
        std::fs::write(dir.join("static").join("app.js"), "x=1").unwrap();
        std::fs::write(dir.join("templates").join("index.html"), "<html></html>").unwrap();
        let status = |m: &str, p: &str| screen(&dir, m, p, "").map(|r| r.status);
        assert_eq!((status("GET", "/"), status("HEAD", "/"), status("GET", "/static/app.js")), (Some(200), Some(200), Some(200)));
        assert_eq!((status("POST", "/"), status("GET", "/api/version")), (None, None), "画面の道でなければ、中身へ渡す");
        for bad in ["/static/../templates/index.html", "/static/%2e%2e/templates/index.html", "/static//etc/passwd", "/static/"] {
            assert_eq!(status("GET", bad), Some(404), "{bad}");
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn attachment_names() {
        assert_eq!(attachment_name("attachment; filename=a.zip").as_deref(), Some("a.zip"));
        assert_eq!(attachment_name("attachment; filename*=UTF-8''%E9%9B%86%E8%A8%88.xlsx").as_deref(), Some("集計.xlsx"));
        assert_eq!(attachment_name("inline; filename=a.zip"), None, "表示用は保存しない");
        assert_eq!(attachment_name("attachment").as_deref(), Some("download"));
    }

    #[test]
    fn decode() {
        assert_eq!(percent_decode("a%20b%E6%97%A5"), "a b日");
        assert_eq!(percent_decode("100%"), "100%");
        assert_eq!(percent_decode("%zz"), "%zz");
        assert_eq!(percent_decode("%日本"), "%日本", "% の後ろが文字でも落ちない");
        assert_eq!(percent_decode("a%4"), "a%4");
    }
}
