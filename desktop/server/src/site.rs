//! 問い合わせの振り分け。窓（desktop/src/router.rs）と同じ順で、同じ部品を使う:
//!   - 口の守り（guard.rs）を通らない物は、ここで断る
//!   - 窓だけができる操作（ファイル選択・エクスプローラー・窓の終了など） … サーバーには窓が無いので、使えないと答える
//!   - / と /static/… … アプリのフォルダーからじかに返す
//!   - それ以外 … 中身（datarelay-core）。「保存してください」の答えは、そのままブラウザーに保存させる

use crate::guard::{Guard, Seen, Verdict};
use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{header, HeaderMap, Response};
use datarelay_core::web::{self, error_reply};
use datarelay_core::{Ask, Core, Reply};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;

/// 1 回に受け取る本文の大きさの上限。画面が送る物のうち一番大きいのは、見本のファイルと設定のひとまとめ。
const BODY_LIMIT: usize = 64 * 1024 * 1024;

/// 窓だけができる操作。サーバーでそのまま行うと、サーバーの画面にダイアログが出る・全員の画面が止まる。
/// ブラウザーで使える形にするのは段 3（docs/SERVER_PLAN.md）。
const WINDOW_ONLY: [&str; 6] =
    ["/api/pick-file", "/api/pick-folder", "/api/open-path", "/api/shutdown-app", "/api/restart-app", "/api/stay-resident"];

pub struct Site {
    pub program: PathBuf,
    pub core: Arc<Core>,
    pub guard: Guard,
    /// 名乗り（GET /api/desktop-status。画面の「アプリ監視」が読む）
    pub info: Value,
}

impl Site {
    /// 守りを通ったあとの答え。中身は待つ処理をするので、裏の糸で呼ぶ。
    fn answer(&self, ask: &Ask) -> Reply {
        if ask.method == "POST" && WINDOW_ONLY.contains(&ask.path) {
            return web::dress(error_reply(501, "window_only", "サーバー版では、この操作はまだ使えません。"), "server");
        }
        if (ask.method, ask.path) == ("GET", "/api/desktop-status") {
            return web::dress(Reply::json(200, &self.info), "server");
        }
        match web::screen(&self.program, ask.method, ask.path, ask.query) {
            Some(r) => web::dress(r, "server"),
            None => web::dress(self.core.answer(ask), "core"),
        }
    }
}

fn text(h: &HeaderMap, name: header::HeaderName) -> Option<&str> {
    h.get(name)?.to_str().ok()
}

fn respond(r: Reply) -> Response<Body> {
    let b = r.headers.iter().fold(Response::builder().status(r.status), |b, (k, v)| b.header(k.as_str(), v.as_str()));
    b.body(Body::from(r.body)).unwrap_or_else(|_| Response::builder().status(500).body(Body::empty()).unwrap_or_default())
}

/// 断る答え。画面を開こうとしたのなら読める頁で、API なら JSON で返す。
fn refuse(status: u16, message: &str, api: bool) -> Reply {
    if api {
        return web::dress(error_reply(status, "refused", message), "server");
    }
    let page = format!(
        "<!doctype html><html lang=\"ja\"><meta charset=\"utf-8\"><title>DataRelay</title>\
         <body style=\"font:16px/1.8 'Yu Gothic UI',sans-serif;max-width:36em;margin:12vh auto;padding:0 24px;color:#20313a\">\
         <h1 style=\"font-size:20px\">開けませんでした</h1><p>{message}</p></body></html>"
    );
    let headers = vec![("Content-Type".into(), "text/html; charset=utf-8".into()), ("Cache-Control".into(), "no-store".into())];
    web::dress(Reply { status, headers, body: page.into_bytes() }, "server")
}

pub async fn handle(State(site): State<Arc<Site>>, req: Request) -> Response<Body> {
    let (parts, body) = req.into_parts();
    let (method, path) = (parts.method.as_str().to_string(), parts.uri.path().to_string());
    let query = parts.uri.query().unwrap_or("").to_string();
    let api = path.starts_with("/api/");
    let seen = Seen {
        method: &method,
        path: &path,
        query: &query,
        host: text(&parts.headers, header::HOST),
        origin: text(&parts.headers, header::ORIGIN),
        cookie: text(&parts.headers, header::COOKIE),
    };
    match site.guard.check(&seen) {
        Verdict::Pass => {}
        Verdict::Enter => {
            let headers = vec![
                ("Location".into(), "/".into()),
                ("Set-Cookie".into(), site.guard.cookie()),
                ("Cache-Control".into(), "no-store".into()),
            ];
            return respond(Reply { status: 303, headers, body: vec![] });
        }
        Verdict::Refuse(status, why) => return respond(refuse(status, why, api)),
    }
    let Ok(body) = axum::body::to_bytes(body, BODY_LIMIT).await else {
        return respond(refuse(413, "送られた物が大きすぎるか、途中で切れました。", api));
    };
    // 鍵の入ったクッキーは、中身には渡さない
    let headers: Vec<(String, String)> = parts
        .headers
        .iter()
        .filter(|(k, _)| **k != header::COOKIE)
        .filter_map(|(k, v)| Some((k.as_str().to_string(), v.to_str().ok()?.to_string())))
        .collect();
    let done = tokio::task::spawn_blocking(move || site.answer(&Ask { method: &method, path: &path, query: &query, headers, body: &body }));
    respond(done.await.unwrap_or_else(|_| refuse(500, "処理が途中で止まりました。", api)))
}

/// 名乗り。画面の「アプリ監視」が、窓の答え（desktop-status）と同じ形で読む。
pub fn info(version: &str, started: &str, program: &std::path::Path, exe: &std::path::Path) -> Value {
    json!({"pid": std::process::id(), "shell": "server", "shell_version": env!("CARGO_PKG_VERSION"), "version": version, "started": started,
           "program": program, "exe": exe, "place": "server", "pointer": "", "updated_from": "", "release_note": "", "resident_reason": ""})
}
