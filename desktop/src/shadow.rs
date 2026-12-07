//! 並べて比べる係（`DATARELAY_SHADOW=1` のときだけ動く）。Rust が答えた読み取りの問い合わせを、別の糸で Python にも聞き、
//! 答えを比べて記録に残す（比べ方・記録の形は core の shadow.rs）。画面の答えは待たせない（先に Rust の答えを返す）。
//! 溜めすぎないよう、待ちの列は 64 件まで。いっぱいなら、その回は比べない（利用者の操作を遅らせるより、比べる回が減るほうを選ぶ）。

use crate::router::Backend;
use datarelay_core::{Ask, Core, Reply};
use std::sync::{mpsc, Arc};

/// 食い違ったとき、聞き直すまでの間。
const RECHECK_AFTER: std::time::Duration = std::time::Duration::from_millis(400);

struct Job {
    method: String,
    path: String,
    query: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    rust: Reply,
}

pub struct Shadow {
    tx: mpsc::SyncSender<Job>,
}

/// 記録の出し先（本番は core の記録。試験は溜めて読む）。
pub type Sink = Arc<dyn Fn(&str) + Send + Sync>;

/// Python に届かなかった・起こし直している最中の答え（比べる意味が無い）。
fn backend_unavailable(r: &Reply) -> bool {
    matches!(r.status, 503 | 504)
        && serde_json::from_slice::<serde_json::Value>(&r.body)
            .ok()
            .and_then(|v| {
                v["kind"].as_str().map(|k| matches!(k, "busy" | "backend_unavailable" | "backend_stopped" | "backend_timeout" | "starting"))
            })
            .unwrap_or(false)
}

impl Shadow {
    /// 比べる糸を起こす。
    pub fn start(core: Arc<Core>, backend: Arc<dyn Backend>, sink: Sink) -> Shadow {
        let (tx, rx) = mpsc::sync_channel::<Job>(64);
        let _ = std::thread::Builder::new().name("shadow".into()).spawn(move || {
            for job in rx {
                let ask = Ask { method: &job.method, path: &job.path, query: &job.query, headers: job.headers.clone(), body: &job.body };
                let mut rust = job.rust.clone();
                let mut python = backend.ask(&ask);
                // 食い違ったら、間を置いて両方にもう一度聞く。Python の答えが遅れるあいだに状態が変わっただけ（保存して、すぐ消した、など）の
                // ことがあるので、2 回目でも違うときだけを食い違いとして記録する
                if !backend_unavailable(&python) && datarelay_core::shadow::compare(&rust, &python).is_some() {
                    std::thread::sleep(RECHECK_AFTER);
                    if let Some(again) = core.handle(&ask) {
                        rust = again;
                        python = backend.ask(&ask);
                    }
                }
                if !backend_unavailable(&python) {
                    if let Some(line) = core.shadow_line(&ask, &rust, &python) {
                        sink(&line);
                    }
                }
            }
        });
        Shadow { tx }
    }

    /// Rust が答えた問い合わせ ask（答え rust）を、比べる列へ入れる。比べない種類の問い合わせ・列がいっぱいのときは何もしない。
    pub fn submit(&self, ask: &Ask, rust: &Reply) {
        if !datarelay_core::shadow::eligible(ask.method, ask.path) {
            return;
        }
        let job = Job {
            method: ask.method.to_string(),
            path: ask.path.to_string(),
            query: ask.query.to_string(),
            headers: ask.headers.clone(),
            body: ask.body.to_vec(),
            rust: rust.clone(),
        };
        let _ = self.tx.try_send(job);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::router::error_reply;
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    struct Fixed(Reply, Mutex<Vec<String>>);
    impl Backend for Fixed {
        fn ask(&self, a: &Ask) -> Reply {
            self.1.lock().unwrap().push(format!("{} {}", a.method, a.path));
            self.0.clone()
        }
    }

    #[test]
    fn unavailable_backend_is_not_compared() {
        assert!(backend_unavailable(&error_reply(503, "backend_unavailable", "x")));
        assert!(backend_unavailable(&error_reply(504, "backend_timeout", "x")));
        assert!(!backend_unavailable(&error_reply(500, "backend_unavailable", "x")), "500 は Python の答え");
        assert!(!backend_unavailable(&Reply::json(503, &serde_json::json!({"ok": false}))));
    }

    fn no_sink() -> Sink {
        Arc::new(|_: &str| {})
    }

    #[test]
    fn only_eligible_requests_reach_python() {
        let core = Arc::new(Core::new());
        let py = Arc::new(Fixed(Reply::json(200, &serde_json::json!({"a": 1})), Mutex::default()));
        let shadow = Shadow::start(core, py.clone(), no_sink());
        let ask = |method: &'static str, path: &'static str| Ask { method, path, query: "", headers: vec![], body: b"" };
        let rust = Reply::json(200, &serde_json::json!({"a": 1}));
        shadow.submit(&ask("GET", "/api/config"), &rust);
        shadow.submit(&ask("POST", "/api/run"), &rust); // 書き込み・実行は比べない
        shadow.submit(&ask("GET", "/api/status"), &rust); // 読むたびに変わる物は比べない
        shadow.submit(&ask("POST", "/api/m-query/preview"), &rust);
        let end = Instant::now() + Duration::from_secs(5);
        while py.1.lock().unwrap().len() < 2 && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(20));
        }
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(*py.1.lock().unwrap(), vec!["GET /api/config".to_string(), "POST /api/m-query/preview".to_string()]);
    }

    /// 答えを順番に返す作り物（1 回目・2 回目…。最後の物を繰り返す）。
    struct Seq(Vec<Reply>, Mutex<usize>);
    impl Backend for Seq {
        fn ask(&self, _: &Ask) -> Reply {
            let mut n = self.1.lock().unwrap();
            let r = self.0[(*n).min(self.0.len() - 1)].clone();
            *n += 1;
            r
        }
    }

    /// 期間の試算（窓の中身が場所なしでも答える、読み取りだけの道）へ、Python の答えの並びを当てて、記録に出た行と Python へ聞かれた回数を返す。
    fn run_one(python: impl FnOnce(&Reply) -> Vec<Reply>) -> (Vec<String>, usize) {
        // 答えに現在時刻（秒まで）が入るので、時計を固定する（聞き直しで秒が進むと、同じ答えにならず、試験が時間次第で落ちる）
        let core = Arc::new(Core::with_fixed_now(2026, 12, 7));
        let ask = Ask { method: "POST", path: "/api/period-preview", query: "", headers: vec![], body: b"{}" };
        let rust = core.handle(&ask).expect("窓の中身は場所なしでも期間の試算に答える");
        let py = Arc::new(Seq(python(&rust), Mutex::new(0)));
        let lines: Arc<Mutex<Vec<String>>> = Arc::default();
        let sink: Sink = {
            let lines = lines.clone();
            Arc::new(move |l: &str| lines.lock().unwrap().push(l.to_string()))
        };
        let shadow = Shadow::start(core, py.clone(), sink);
        shadow.submit(&ask, &rust);
        let end = Instant::now() + Duration::from_secs(5);
        while lines.lock().unwrap().is_empty() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(20));
        }
        let (l, n) = (lines.lock().unwrap().clone(), *py.1.lock().unwrap());
        (l, n)
    }

    #[test]
    fn a_difference_is_recorded_only_if_it_persists() {
        let other = |r: &Reply| {
            let mut v: serde_json::Value = serde_json::from_slice(&r.body).unwrap();
            v["__違う"] = serde_json::json!(true);
            Reply::json(r.status, &v)
        };
        // 同じ: Python へは 1 回だけ。一致を記録
        let (lines, asked) = run_one(|r| vec![r.clone()]);
        assert_eq!((asked, lines), (1, vec!["SHADOW_MATCH route=POST /api/period-preview count=1".to_string()]));
        // 1 回目だけ違い、聞き直したら揃った（状態が変わっただけ）: 2 回聞き、一致として記録（食い違いにしない）
        let (lines, asked) = run_one(|r| vec![other(r), r.clone()]);
        assert_eq!((asked, lines), (2, vec!["SHADOW_MATCH route=POST /api/period-preview count=1".to_string()]));
        // 聞き直しても違う: 2 回聞き、食い違いを記録
        let (lines, asked) = run_one(|r| vec![other(r)]);
        assert_eq!(asked, 2);
        assert_eq!(lines.len(), 1);
        assert!(
            lines[0].starts_with("SHADOW_DIFF route=POST /api/period-preview count=1 path=$.__違う rust=（無い） python=true"),
            "{lines:?}"
        );
    }
}
