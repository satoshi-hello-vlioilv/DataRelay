//! 画面の外の頁（ログイン・断りの知らせ）。JS を使わない、ふつうの HTML。画面（templates/index.html）はログインのあとに返す。

use crate::splash::WORDMARK;
use datarelay_core::web;
use datarelay_core::Reply;

pub fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;")
}

fn page(status: u16, title: &str, head: &str, inner: &str) -> Reply {
    let body = format!(
        "<!doctype html><html lang=\"ja\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width\">{head}\
         <title>{title} — DataRelay</title><style>{STYLE}</style></head><body><main><h1>{MARK}{WORDMARK}</h1>{inner}</main></body></html>"
    );
    let headers = vec![("Content-Type".into(), "text/html; charset=utf-8".into()), ("Cache-Control".into(), "no-store".into())];
    web::dress(Reply { status, headers, body: body.into_bytes() }, "server")
}

/// 名前の前に置く印（ブラウザーのタブと同じ絵）。
const MARK: &str = include_str!("../../../static/favicon.svg");

const STYLE: &str = "body{margin:0;min-height:100vh;display:grid;place-items:center;background:#f5f5f4;color:#272521;\
    font:15px/1.7 'Yu Gothic UI','Meiryo',sans-serif}main{width:min(360px,calc(100vw - 48px));padding:32px;background:#fff;word-break:auto-phrase;\
    border:1px solid #e4e3e0;border-radius:12px;box-sizing:border-box}h1{display:flex;align-items:center;gap:10px;margin:0 0 20px;font-size:20px}h1 svg{height:28px}h1 svg+svg{height:26px;transform:translateY(2px)}h2{margin:0 0 6px;font-size:17px}\
    label{display:block;margin:0 0 14px;font-weight:600}label small{margin-left:8px;font-size:13px;font-weight:400;color:#656058}label .under{display:block;margin:4px 0 0}\
    input{display:block;width:100%;box-sizing:border-box;margin-top:4px;padding:9px 11px;\
    font:inherit;font-weight:400;border:1px solid #a29e97;border-radius:8px}input:focus,button:focus-visible,a:focus-visible{outline:3px solid #a8bdf1;outline-offset:1px}\
    button,.two{display:block;width:100%;padding:10px;box-sizing:border-box;font:inherit;font-weight:700;color:#fff;background:#3c58b4;border:0;border-radius:8px;cursor:pointer}\
    .two{padding:9px;color:#3c58b4;background:#fff;border:1px solid #a8bdf1;text-align:center;text-decoration:none}.two:hover{background:#f3f6fd}\
    .or{display:flex;align-items:center;gap:10px;margin:20px 0 14px;font-size:13px;color:#656058}.or:before,.or:after{content:'';flex:1;border-top:1px solid #e4e3e0}\
    .lead{margin:0 0 18px;font-size:14px;color:#4c4842}.pc{display:flex;justify-content:space-between;gap:12px;margin:0 0 18px;padding:11px 14px;background:#f5f5f4;border-radius:8px;font-size:13px;color:#656058}\
    .pc b{font-size:14px;color:#272521;overflow-wrap:anywhere}\
    ol{list-style:none;margin:0;padding:0}li{position:relative;padding:0 0 18px 36px;font-size:14px;color:#656058;overflow-wrap:anywhere}li b{display:block;color:#272521;font-size:15px}\
    li i{position:absolute;left:0;top:1px;width:22px;height:22px;border-radius:50%;border:2px solid #c9c6bf;box-sizing:border-box;font:700 12px/18px sans-serif;text-align:center;background:#fff}\
    li:not(:last-child):after{content:'';position:absolute;left:10px;top:26px;bottom:2px;border-left:2px solid #e4e3e0}\
    .done i{background:#1f7a45;border-color:#1f7a45;color:#fff}.now i{border-color:#3c58b4;box-shadow:0 0 0 4px #e4eafa}.next b{color:#656058}\
    .quiet{width:auto;margin:0 auto;padding:4px;background:none;color:#656058;font-size:13px;font-weight:400;text-decoration:underline}\
    .bad{margin:0 0 16px;padding:10px 12px;color:#8c1016;background:#fef2f0;border-radius:8px}.note{margin:16px 0 0;font-size:13px;color:#656058}";

fn bad(wrong: &str) -> String {
    if wrong.is_empty() {
        String::new()
    } else {
        format!("<p class=\"bad\" role=\"alert\">{}</p>", escape(wrong))
    }
}

/// ログインの頁。name は入れておく名前（前に入った人・打ち間違えた人）。wrong は、直前の失敗の知らせ。
pub fn login(status: u16, name: &str, wrong: &str) -> Reply {
    // 名前が入っていれば、すぐパスワードを打てるようにする
    let (f1, f2) = if name.is_empty() { (" autofocus", "") } else { ("", " autofocus") };
    page(
        status,
        "ログイン",
        "",
        &format!(
            "{}<form data-login method=\"post\" action=\"/login\">\
             <label>名前<input name=\"name\" value=\"{}\" autocomplete=\"username\" required{f1}></label>\
             <label>パスワード<input name=\"password\" type=\"password\" autocomplete=\"current-password\" required{f2}></label>\
             <button>ログイン</button></form><div class=\"or\">はじめての方</div><a class=\"two\" href=\"/first/name\">利用を申し込む</a>\
             <p class=\"note\">パスワードを忘れたときは、管理する人に付け直してもらってください。</p>",
            bad(wrong),
            escape(name)
        ),
    )
}

/// 利用を申し込む頁。name は入れておく名前、pc はこの PC の名前（番号のことも）。
pub fn join(status: u16, name: &str, pc: &str, wrong: &str) -> Reply {
    // 断られたときは、直すのは名前のことが多い
    let (f1, f2) = if name.is_empty() || !wrong.is_empty() { (" autofocus", "") } else { ("", " autofocus") };
    let hint = if name.is_empty() { "ログインするときの名前です" } else { "ログインするときの名前。直せます" };
    page(
        status,
        "利用を申し込む",
        "",
        &format!(
            "<h2>利用を申し込む</h2><p class=\"lead\">管理する人が許可すると、使えるようになります。</p>{}<form data-join method=\"post\" action=\"/join\">\
             <label>名前<small>{hint}</small><input name=\"name\" value=\"{}\" maxlength=\"40\" autocomplete=\"username\" required{f1}></label>\
             <label>パスワード<small>8 文字以上。自分で決めます</small><input name=\"password\" type=\"password\" minlength=\"8\" autocomplete=\"new-password\" required{f2}>\
             <small class=\"under\">Windows など、ほかで使っている物は使わないでください</small></label><div class=\"pc\"><span>この PC の{}</span><b>{}</b></div>\
             <button>申し込む</button></form><div class=\"or\">登録が済んでいる方</div><a class=\"two\" href=\"/?login\">ログイン</a>",
            bad(wrong),
            escape(name),
            if pc.parse::<std::net::IpAddr>().is_ok() { "番号" } else { "名前" },
            escape(pc)
        ),
    )
}

/// 許可を待つ頁。5 秒おきに開き直すので、許可されると、そのまま画面が開く。
pub fn waiting(name: &str, pc: &str) -> Reply {
    page(
        200,
        "許可を待っています",
        "<meta http-equiv=\"refresh\" content=\"5\">",
        &format!(
            "<h2>許可を待っています</h2><p class=\"lead\">開いたままなら、許可のあと自動で始まります。閉じたときは、決めた名前とパスワードで入れます。</p>\
             <ol data-waiting><li class=\"done\"><i>✓</i><b>申し込みました</b>{} ・ {}</li><li class=\"now\"><i></i><b>管理する人の許可</b>声をかけると、早く進みます</li>\
             <li class=\"next\"><i></i><b>使い始める</b></li></ol>\
             <form method=\"post\" action=\"/join/cancel\"><button class=\"quiet\">申し込みをやめる</button></form>",
            escape(name),
            escape(pc)
        ),
    )
}

pub fn refused(status: u16, message: &str) -> Reply {
    page(status, "開けませんでした", "", &format!("<p>{}</p>", escape(message)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_words_stay_words() {
        let text = String::from_utf8(login(401, "\"><script>x</script>", "a&b").body).unwrap();
        assert!(!text.contains("<script>") && text.contains("&quot;&gt;&lt;script&gt;") && text.contains("a&amp;b"));
        assert!(text.contains("action=\"/login\"") && text.contains("method=\"post\""));
        let text = String::from_utf8(join(400, "\"><i>", "<b>", "").body).unwrap();
        assert!(!text.contains("<i>") && !text.contains("<b><b>") && text.contains("&lt;b&gt;"));
        assert!(!String::from_utf8(waiting("<u>", "<u>").body).unwrap().contains("<u>"));
    }
}
