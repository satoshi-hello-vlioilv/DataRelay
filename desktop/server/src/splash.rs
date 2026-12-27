//! 起動画面（ui/splash.html）。窓は、サーバーの準備を待たずに、まずこの絵で開く。準備ができたら本画面へ移り、
//! 本画面の読み込みが終わるまで、同じ絵を重ねておく。1 つの絵のまま、本画面に替わる。

use std::sync::Mutex;
use std::time::Instant;
use tauri::http::Response;
use tauri::Url;

/// この exe の中だけの住所。Windows の WebView2 では http://splash.localhost/ になる（wry の決まり）。
pub const SCHEME: &str = "splash";
const PICTURE: &str = include_str!("../ui/splash.html");
/// 名前の字の形。起動画面・本画面の左上・ログインの頁で、同じ物を使う。
pub const WORDMARK: &str = include_str!("../../../static/wordmark.svg");

/// 窓を開いてから、本画面へ引き継ぐまで。引き継ぐと空に戻す（窓を読み直したときや、ほかの PC には、続きを出さない）。
/// 中身は、最初の頁を渡した時刻。サーバーの準備のほうが早ければ、最初の頁は出ないまま、本画面の側がこの絵で始まる。
static OPENING: Mutex<Option<Option<Instant>>> = Mutex::new(None);

/// 窓を開く。
pub fn begin() {
    *OPENING.lock().unwrap() = Some(None);
}

pub fn url() -> Url {
    Url::parse("splash://localhost/").expect("住所の書き方")
}

pub fn is_here(u: &Url) -> bool {
    u.scheme() == SCHEME || (u.scheme(), u.host_str(), u.port()) == ("http", Some("splash.localhost"), None)
}

/// 絵。at は、窓が開いてからの時間（ミリ秒）。None は、読み込みが長引いたときだけ出す形。
fn picture(at: Option<u128>) -> String {
    let body = PICTURE.split_once("-->").map_or(PICTURE, |(_, b)| b).trim();
    let body = body.replacen("<div class=\"boot-name\">", &format!("<div class=\"boot-name\">{}", WORDMARK.trim()), 1);
    match at {
        Some(ms) => body.replacen("id=\"boot\"", &format!("id=\"boot\" class=\"now\" style=\"--at:-{ms}ms\""), 1),
        None => body,
    }
}

/// 窓が最初に開く頁。
pub fn page() -> Response<Vec<u8>> {
    if let Some(shown) = OPENING.lock().unwrap().as_mut() {
        shown.get_or_insert_with(Instant::now);
    }
    let html = format!(
        "<!doctype html><html lang=\"ja\"><head><meta charset=\"utf-8\"><title>DataRelay</title></head><body>{}</body></html>",
        picture(Some(0))
    );
    let page = Response::builder().header("Content-Type", "text/html; charset=utf-8");
    page.header("Content-Security-Policy", "default-src 'none'; style-src 'unsafe-inline'").body(html.into_bytes()).expect("見出しの書き方")
}

/// 本画面に重ねる絵。サーバーの PC の窓が開いた直後（at_server）なら、窓で見えていた続きから。
pub fn over(at_server: bool) -> String {
    let opening = if at_server { OPENING.lock().unwrap().take() } else { None };
    picture(opening.map(|shown| shown.map_or(0, |t| t.elapsed().as_millis())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_picture_goes_on_from_the_window_to_the_screen_once() {
        begin();
        let first = String::from_utf8(page().into_body()).unwrap();
        assert!(
            first.contains("class=\"now\" style=\"--at:-0ms\"") && !first.contains("<script") && first.contains("aria-label=\"DataRelay\"")
        );
        assert!(!over(false).contains("class=\"now\""), "ほかの PC には、続きを出さない");
        assert!(over(true).contains("class=\"now\" style=\"--at:-"));
        assert!(!over(true).contains("class=\"now\""), "読み直したときは、続きを出さない");
        begin();
        assert!(over(true).contains("--at:-0ms"), "最初の頁が間に合わなくても、本画面の側がこの絵で始まる");
    }

    #[test]
    fn only_its_own_address_is_the_splash() {
        assert!(is_here(&url()) && is_here(&Url::parse("http://splash.localhost/").unwrap()));
        for ng in ["http://splash.localhost.example/", "http://splash.localhost:8080/", "https://example.com/splash"] {
            assert!(!is_here(&Url::parse(ng).unwrap()), "{ng}");
        }
    }
}
