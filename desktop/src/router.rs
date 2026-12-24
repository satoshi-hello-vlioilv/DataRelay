//! 画面（WebView）からの問い合わせの振り分け。得意なほうが答える:
//!   - /・/static/…        … Rust がディスクから直接返す（画面のひな形・JS・CSS）
//!   - 窓そのものの操作      … Rust（終了・ファイル選択・フォルダーを開く・自己診断。main.rs が native として渡す）
//!   - それ以外（画面の API）… 中身（datarelay-core）
//!   - 答えが「保存してください」（Content-Disposition: attachment）なら、窓の保存ダイアログで受ける
//!
//! Defect-Pitch-Analyzer の desktop/src/router.rs（版 2.0.0）を土台に、ダウンロードの受け止めを足した。
//!
//! 画面の JS は fetch("/api/...") のまま（同じ置き場への問い合わせ）で、ポートも CORS も要らない。

pub use datarelay_core::web::error_reply;
use datarelay_core::web::{self, attachment_name, percent_encode};
use datarelay_core::{Ask, Reply};
use std::path::PathBuf;
use tauri::http::{Request, Response};

/// 窓そのものが答える問い合わせ（method, path, 本文）→ 答え。None なら中身が答える。
pub type Native = Box<dyn Fn(&str, &str, &[u8]) -> Option<Reply> + Send + Sync>;

/// ダウンロードの受け止め（保存名, 中身）→ 保存した場所。None は利用者が取り消した。
pub type Saver = Box<dyn Fn(&str, &[u8]) -> Result<Option<PathBuf>, String> + Send + Sync>;

pub struct Router {
    /// アプリのフォルダー。画面（templates/index.html と static/）を、ここからじかに返す（差し込みが1つも無い静的な HTML）
    pub program: PathBuf,
    /// 中身（業務の処理）
    pub core: std::sync::Arc<datarelay_core::Core>,
    pub native: Native,
    pub saver: Saver,
}

impl Router {
    pub fn handle(&self, req: &Request<Vec<u8>>) -> Response<Vec<u8>> {
        let uri = req.uri();
        let path = uri.path();
        let query = uri.query().unwrap_or("");
        let method = req.method().as_str();
        let (reply, by) = if let Some(r) = (self.native)(method, path, req.body()) {
            (r, "shell")
        } else if let Some(r) = web::screen(&self.program, method, path, query) {
            (r, "shell")
        } else {
            let headers = req.headers().iter().filter_map(|(k, v)| Some((k.as_str().to_string(), v.to_str().ok()?.to_string()))).collect();
            let ask = Ask { method, path, query, headers, body: req.body() };
            (self.save_if_attachment(self.core.answer(&ask)), "core")
        };
        to_response(reply, by)
    }

    /// 「保存してください」の答えは、窓の保存ダイアログで受けてファイルに書く。画面へは 204（移動しない）で返す。
    /// WebView2 の既定のダウンロード（自前の仕組みの答え）に任せると、保存先も通知も WebView 次第になるため。
    fn save_if_attachment(&self, reply: Reply) -> Reply {
        let disp = reply.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("content-disposition")).map(|(_, v)| v.clone());
        let Some(name) = disp.as_deref().and_then(attachment_name) else { return reply };
        match (self.saver)(&name, &reply.body) {
            Ok(Some(path)) => {
                Reply { status: 204, headers: vec![("X-DR-Saved".into(), percent_encode(&path.to_string_lossy()))], body: Vec::new() }
            }
            Ok(None) => Reply { status: 204, headers: vec![("X-DR-Saved".into(), String::new())], body: Vec::new() },
            Err(e) => error_reply(500, "save_failed", &format!("保存できませんでした: {e}")),
        }
    }
}

/// 答えを、WebView が受け取る形に直す。
fn to_response(r: Reply, by: &str) -> Response<Vec<u8>> {
    let r = web::dress(r, by);
    let b = r.headers.iter().fold(Response::builder().status(r.status), |b, (k, v)| b.header(k.as_str(), v.as_str()));
    b.body(r.body).unwrap_or_else(|_| Response::builder().status(500).body(Vec::new()).unwrap())
}

#[cfg(test)]
mod tests {
    use super::*;
    use datarelay_core::web::percent_decode;
    use std::path::Path;

    fn router(dir: &Path) -> Router {
        Router {
            program: dir.to_path_buf(),
            core: std::sync::Arc::new(datarelay_core::Core::new()),
            native: Box::new(|m, p, _| (m == "POST" && p == "/api/shutdown").then(|| error_reply(200, "stopping", "終了します"))),
            saver: Box::new(|name, body| Ok(Some(PathBuf::from(format!("/saved/{name}/{}", body.len()))))),
        }
    }

    fn req(method: &str, uri: &str, body: &[u8]) -> Request<Vec<u8>> {
        Request::builder().method(method).uri(uri).body(body.to_vec()).unwrap()
    }

    #[test]
    fn each_kind_goes_to_its_place() {
        let dir = std::env::temp_dir().join(format!("dr-router-{}", std::process::id()));
        let js = dir.join("static").join("js");
        std::fs::create_dir_all(&js).unwrap();
        std::fs::create_dir_all(dir.join("templates")).unwrap();
        std::fs::write(js.join("app.js"), "x=1").unwrap();
        std::fs::write(js.join("日本.css"), "a{}").unwrap();
        let r = router(&dir);

        let s = r.handle(&req("GET", "datarelay://localhost/static/js/app.js?v=abc", b""));
        assert_eq!((s.status().as_u16(), s.body().as_slice()), (200, b"x=1".as_slice()));
        assert_eq!(s.headers()["content-type"], "text/javascript; charset=utf-8");
        assert_eq!(s.headers()["x-dr-by"], "shell", "静的ファイルは Rust");
        assert!(s.headers()["cache-control"].to_str().unwrap().contains("immutable"), "版付きは使い回す");
        assert_eq!(r.handle(&req("GET", "datarelay://localhost/static/js/app.js", b"")).headers()["cache-control"], "no-cache");
        assert_eq!(r.handle(&req("GET", "datarelay://localhost/static/js/%E6%97%A5%E6%9C%AC.css", b"")).status(), 200, "日本語の名前");

        for bad in ["/static/../secret.txt", "/static/js/%2e%2e/%2e%2e/x", "/static//etc/passwd", "/static/js/none.js"] {
            assert_eq!(r.handle(&req("GET", &format!("datarelay://localhost{bad}"), b"")).status(), 404, "{bad}");
        }

        let none = r.handle(&req("POST", "http://datarelay.localhost/api/calculate?a=1", b"{}"));
        assert_eq!((none.status().as_u16(), none.headers()["x-dr-by"].to_str().unwrap()), (404, "core"), "無い窓口は、中身が 404 で断る");
        let body: serde_json::Value = serde_json::from_slice(none.body()).unwrap();
        assert!(body["ok"] == false && body["error"].as_str().is_some_and(|m| !m.is_empty()), "{body}");

        let n = r.handle(&req("POST", "datarelay://localhost/api/shutdown", b""));
        assert_eq!((n.status().as_u16(), n.headers()["x-dr-by"].to_str().unwrap()), (200, "shell"), "窓の操作は Rust");
        std::fs::write(dir.join("templates").join("index.html"), "<!doctype html>画面").unwrap();
        let top = r.handle(&req("GET", "datarelay://localhost/", b""));
        assert_eq!((top.status().as_u16(), top.headers()["x-dr-by"].to_str().unwrap()), (200, "shell"), "画面のひな形は Rust");
        assert!(top.headers()["cache-control"].to_str().unwrap().contains("no-store"), "毎回読み直させる");
        let v = r.handle(&req("GET", "datarelay://localhost/api/version", b""));
        assert_eq!((v.status().as_u16(), v.headers()["x-dr-by"].to_str().unwrap()), (200, "core"), "画面の API は中身");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn attachment_goes_to_save_dialog() {
        let zip = Reply {
            status: 200,
            headers: vec![
                ("Content-Type".into(), "application/zip".into()),
                (
                    "Content-Disposition".into(),
                    "attachment; filename=DataRelay.zip; filename*=UTF-8''DataRelay_%E4%B8%80%E5%BC%8F.zip".into(),
                ),
            ],
            body: vec![1, 2, 3],
        };
        let s = to_response(router(Path::new(".")).save_if_attachment(zip), "core");
        assert_eq!(s.status(), 204, "画面は移動しない");
        assert_eq!(percent_decode(s.headers()["x-dr-saved"].to_str().unwrap()), "/saved/DataRelay_一式.zip/3", "日本語の保存名と中身");
    }
}
