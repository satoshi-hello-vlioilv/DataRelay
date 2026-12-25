//! 画面の外の頁（ログイン・断りの知らせ）。JS を使わない、ふつうの HTML。画面（templates/index.html）はログインのあとに返す。

use datarelay_core::web;
use datarelay_core::Reply;

pub fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;")
}

fn page(status: u16, title: &str, inner: &str) -> Reply {
    let body = format!(
        "<!doctype html><html lang=\"ja\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width\">\
         <title>{title} — DataRelay</title><style>{STYLE}</style></head><body><main><h1>DataRelay</h1>{inner}</main></body></html>"
    );
    let headers = vec![("Content-Type".into(), "text/html; charset=utf-8".into()), ("Cache-Control".into(), "no-store".into())];
    web::dress(Reply { status, headers, body: body.into_bytes() }, "server")
}

const STYLE: &str = "body{margin:0;min-height:100vh;display:grid;place-items:center;background:#eef3f5;color:#20313a;\
    font:15px/1.7 'Yu Gothic UI','Meiryo',sans-serif}main{width:min(360px,calc(100vw - 48px));padding:32px;background:#fff;\
    border:1px solid #d5e0e4;border-radius:12px;box-sizing:border-box}h1{margin:0 0 20px;font-size:20px}\
    label{display:block;margin:0 0 14px;font-weight:600}input{display:block;width:100%;box-sizing:border-box;margin-top:4px;padding:9px 11px;\
    font:inherit;font-weight:400;border:1px solid #8fa5ae;border-radius:7px}input:focus,button:focus-visible{outline:3px solid #7cc7d8;outline-offset:1px}\
    button{width:100%;padding:10px;font:inherit;font-weight:700;color:#fff;background:#0b6478;border:0;border-radius:7px;cursor:pointer}\
    .bad{margin:0 0 16px;padding:10px 12px;color:#8c2a1c;background:#fdeeeb;border-radius:7px}.note{margin:16px 0 0;font-size:13px;color:#4d626b}";

/// ログインの頁。wrong は、直前の失敗の知らせ。empty は、利用者がまだ 1 人も居ない。
pub fn login(status: u16, name: &str, wrong: &str, empty: bool) -> Reply {
    if empty {
        return page(
            status,
            "利用者がまだいません",
            "<p data-login>利用者が、まだ登録されていません。</p><p class=\"note\">DataRelay を動かしている PC の画面で、「共通設定」の「利用者」から追加できます。</p>",
        );
    }
    let bad = if wrong.is_empty() { String::new() } else { format!("<p class=\"bad\" role=\"alert\">{}</p>", escape(wrong)) };
    // 名前が残っていれば、すぐパスワードを打ち直せるようにする
    let (f1, f2) = if name.is_empty() { (" autofocus", "") } else { ("", " autofocus") };
    page(
        status,
        "ログイン",
        &format!(
            "{bad}<form data-login method=\"post\" action=\"/login\">\
             <label>名前<input name=\"name\" value=\"{}\" autocomplete=\"username\" required{f1}></label>\
             <label>パスワード<input name=\"password\" type=\"password\" autocomplete=\"current-password\" required{f2}></label>\
             <button>ログイン</button></form><p class=\"note\">パスワードを忘れたときは、管理する人に付け直してもらってください。</p>",
            escape(name)
        ),
    )
}

pub fn refused(status: u16, message: &str) -> Reply {
    page(status, "開けませんでした", &format!("<p>{}</p>", escape(message)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_words_stay_words() {
        let text = String::from_utf8(login(401, "\"><script>x</script>", "a&b", false).body).unwrap();
        assert!(!text.contains("<script>") && text.contains("&quot;&gt;&lt;script&gt;") && text.contains("a&amp;b"));
        assert!(text.contains("action=\"/login\"") && text.contains("method=\"post\""));
        assert!(!String::from_utf8(login(401, "", "", true).body).unwrap().contains("<form"), "入れる人が居ないので、欄を出さない");
    }
}
