//! 並べて比べる（実機での確かめ）。Rust が答えた問い合わせを、Python にも聞いて、答えが食い違うところを記録に残す。
//!
//! 机上（試験）では、実機の環境（本物の置き場・Navigator・利用者の設定）の食い違いは見つからない。そこで、利用者の PC で
//! いつもどおり使うだけで、Rust と Python の答えの食い違いが記録（app.log）に溜まるようにする。
//! 比べるのは、読み取りだけの問い合わせ（GET と、プレビュー系の POST）。書き込みは 2 度実行しないので、比べない。
//!
//! 記録の形（最初の 1 回と、その後は 100 回ごと。食い違いは最初の 5 回までと、その後は 100 回ごと）:
//!   SHADOW_MATCH route=GET /api/x count=N          … 一致した回数
//!   SHADOW_DIFF route=GET /api/x count=N path=$.a[2].b rust=… python=…   … 食い違ったところ（最初の 1 か所）
//! 集計は desktop/tools/fallback_report.py。

use crate::http::{Ask, Reply};
use crate::routes::Core;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Mutex;

/// 比べない GET（時刻や実行の状態で、読むたびに答えが変わる・変わりうる物。ファイルの書き出し〈ZIP・保存〉も除く）。
const VOLATILE_GET: &[&str] = &[
    "/api/log",
    "/api/status",
    "/api/execution-queue",
    "/api/alerts",
    "/api/freshness",
    "/api/heartbeat",
    "/api/instance",
    "/api/background-tasks",
];

/// 比べる POST（読み取りだけの物。保存・取り込み・実行・消去をする物は入れない）。
const READ_ONLY_POST: &[&str] = &[
    "/api/period-preview",
    "/api/path-convert",
    "/api/m-query/preview",
    "/api/m-query/folder",
    "/api/m-query/samples",
    "/api/m-query/add-step",
    "/api/m-query/build",
    "/api/post/preview",
    "/api/preview-filename",
    "/api/text-preview",
    "/api/text-sniff",
    "/api/join-order",
    "/api/join-source",
    "/api/path-check",
    "/api/join-keys",
    "/api/join-preview",
];

/// Python 側の受け口を消した（Rust だけが答える）ルートの道。比べる相手が無い（migration/route_plan.json の core-only。tests/test_fallback_report.py が揃いを見張る）。
pub const CORE_ONLY: &[&str] =
    &["/api/version", "/api/docs", "/api/release/update", "/api/release/titles", "/api/release/recommend", "/api/folder-peek"];

/// 比べる問い合わせか。
pub fn eligible(method: &str, path: &str) -> bool {
    match method {
        "GET" | "HEAD" => {
            path.starts_with("/api/")
                && !path.ends_with("/export")
                && !VOLATILE_GET.contains(&path)
                && !CORE_ONLY.iter().any(|c| path == *c || path.strip_prefix(*c).is_some_and(|rest| rest.starts_with('/')))
        }
        "POST" => READ_ONLY_POST.contains(&path),
        _ => false,
    }
}

/// 答えの本文を比べるとき、値を伏せる鍵（測った時間など、毎回変わる物）。
const VOLATILE_KEYS: &[&str] = &["elapsed", "timing", "took", "elapsed_ms", "generated_at"];

fn mime(r: &Reply) -> String {
    r.headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("content-type"))
        .map(|(_, v)| v.split(';').next().unwrap_or("").trim().to_ascii_lowercase())
        .unwrap_or_default()
}

fn short(v: &Value) -> String {
    let s = v.to_string();
    if s.chars().count() > 80 {
        format!("{}…", s.chars().take(80).collect::<String>())
    } else {
        s
    }
}

/// 2 つの JSON の、最初に違う場所（`$.a[2].b`）と、それぞれの値。同じなら None。数は、整数か小数かの書き方の違い（1 と 1.0）を同じと見る。
fn first_diff(path: &str, a: &Value, b: &Value) -> Option<(String, String, String)> {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => {
            let same = x == y || (x.as_f64().is_some() && x.as_f64() == y.as_f64());
            (!same).then(|| (path.to_string(), short(a), short(b)))
        }
        (Value::Object(x), Value::Object(y)) => {
            for (k, v) in x {
                let p = format!("{path}.{k}");
                if VOLATILE_KEYS.contains(&k.as_str()) {
                    continue;
                }
                match y.get(k) {
                    Some(w) => {
                        if let Some(d) = first_diff(&p, v, w) {
                            return Some(d);
                        }
                    }
                    None => return Some((p, short(v), "（無い）".into())),
                }
            }
            y.iter()
                .find(|(k, _)| !x.contains_key(*k) && !VOLATILE_KEYS.contains(&k.as_str()))
                .map(|(k, w)| (format!("{path}.{k}"), "（無い）".into(), short(w)))
        }
        (Value::Array(x), Value::Array(y)) => {
            for (i, (v, w)) in x.iter().zip(y).enumerate() {
                if let Some(d) = first_diff(&format!("{path}[{i}]"), v, w) {
                    return Some(d);
                }
            }
            (x.len() != y.len()).then(|| (format!("{path}.length"), x.len().to_string(), y.len().to_string()))
        }
        _ => (a != b).then(|| (path.to_string(), short(a), short(b))),
    }
}

/// Rust の答えと Python の答えを比べる。同じなら None、違えば最初の違いの説明。
pub fn compare(rust: &Reply, python: &Reply) -> Option<String> {
    if rust.status != python.status {
        return Some(format!("path=status rust={} python={}", rust.status, python.status));
    }
    let (ma, mb) = (mime(rust), mime(python));
    if ma != mb {
        return Some(format!("path=content-type rust={ma} python={mb}"));
    }
    if ma == "application/json" {
        if let (Ok(a), Ok(b)) = (serde_json::from_slice::<Value>(&rust.body), serde_json::from_slice::<Value>(&python.body)) {
            return first_diff("$", &a, &b).map(|(p, a, b)| format!("path={p} rust={a} python={b}"));
        }
    }
    (rust.body != python.body).then(|| format!("path=body rust={}バイト python={}バイト", rust.body.len(), python.body.len()))
}

/// 行き先ごとの一致・食い違いの数。
#[derive(Default)]
pub struct Tally {
    seen: Mutex<HashMap<String, (u64, u64)>>,
}

/// 数える行き先の上限（変わりやすい道が増え続けても、数える物が膨らまないように）。
const KEYS_MAX: usize = 500;

impl Tally {
    /// 1 回ぶんを数え、記録に残す行（あれば）を返す。
    pub fn record(&self, route: &str, diff: Option<&str>) -> Option<String> {
        let mut seen = self.seen.lock().unwrap_or_else(|e| e.into_inner());
        let key = if seen.contains_key(route) || seen.len() < KEYS_MAX { route.to_string() } else { "(他)".to_string() };
        let entry = seen.entry(key.clone()).or_insert((0, 0));
        match diff {
            None => {
                entry.0 += 1;
                (entry.0 == 1 || entry.0.is_multiple_of(100)).then(|| format!("SHADOW_MATCH route={key} count={}", entry.0))
            }
            Some(d) => {
                entry.1 += 1;
                (entry.1 <= 5 || entry.1.is_multiple_of(100)).then(|| format!("SHADOW_DIFF route={key} count={} {d}", entry.1))
            }
        }
    }
}

impl Core {
    /// Rust が答えた問い合わせ ask の答え rust と、Python の答え python を比べて数える。記録に残す回なら、その 1 行を返す。
    pub fn shadow_line(&self, ask: &Ask, rust: &Reply, python: &Reply) -> Option<String> {
        let route = format!("{} {}", if ask.method == "HEAD" { "GET" } else { ask.method }, self.pattern_of(ask).unwrap_or(ask.path));
        self.shadow.record(&route, compare(rust, python).as_deref())
    }

    /// 記録（app.log）へ 1 行。窓の側から使う。
    pub fn note(&self, line: &str) {
        self.log(line);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn j(status: u16, v: Value) -> Reply {
        Reply::json(status, &v)
    }

    #[test]
    fn what_is_compared() {
        assert!(eligible("GET", "/api/config"));
        assert!(eligible("GET", "/api/docsx"), "/api/docs の仲間でない道は比べる");
        assert!(eligible("POST", "/api/m-query/preview"));
        // 読むたびに変わる物・書き出し・書き込みは比べない
        for p in [
            "/api/log",
            "/api/status",
            "/api/execution-queue",
            "/api/alerts",
            "/api/bundle/export",
            "/api/text-layouts/export",
            "/",
            "/static/app.js",
            "/api/version",
            "/api/docs",
            "/api/docs/navigator-api",
        ] {
            assert!(!eligible("GET", p), "{p}");
        }
        for p in ["/api/run", "/api/bundle/import", "/api/m-queries", "/api/log/clear", "/api/post/to-query", "/api/login"] {
            assert!(!eligible("POST", p), "{p}");
        }
        assert!(!eligible("DELETE", "/api/config"));
    }

    #[test]
    fn same_answers_have_no_diff() {
        let a = j(200, json!({"ok": true, "n": 1, "list": [1, 2, {"x": "y"}], "elapsed": 0.5}));
        let b = j(200, json!({"list": [1, 2, {"x": "y"}], "n": 1.0, "ok": true, "elapsed": 9.9}));
        assert_eq!(compare(&a, &b), None, "鍵の並びと測った時間と 1・1.0 の書き方は違いに数えない");
    }

    #[test]
    fn first_difference_is_located() {
        let a = j(200, json!({"a": {"b": [1, 2, 3]}}));
        assert_eq!(compare(&a, &j(200, json!({"a": {"b": [1, 9, 3]}}))).unwrap(), "path=$.a.b[1] rust=2 python=9");
        assert_eq!(compare(&a, &j(200, json!({"a": {"b": [1, 2]}}))).unwrap(), "path=$.a.b.length rust=3 python=2");
        assert_eq!(compare(&a, &j(200, json!({"a": {}}))).unwrap(), "path=$.a.b rust=[1,2,3] python=（無い）");
        assert_eq!(
            compare(&j(200, json!({"a": 1})), &j(200, json!({"a": 1, "extra": true}))).unwrap(),
            "path=$.extra rust=（無い） python=true"
        );
        assert_eq!(compare(&a, &j(400, json!({}))).unwrap(), "path=status rust=200 python=400");
        let long = "あ".repeat(200);
        assert!(compare(&j(200, json!({"s": long})), &j(200, json!({"s": "x"}))).unwrap().contains('…'), "長い値は切る");
    }

    #[test]
    fn non_json_bodies_are_compared_as_bytes() {
        let t =
            |b: &[u8]| Reply { status: 200, headers: vec![("Content-Type".into(), "text/plain; charset=utf-8".into())], body: b.to_vec() };
        assert_eq!(compare(&t(b"abc"), &t(b"abc")), None);
        assert_eq!(compare(&t(b"abc"), &t(b"abcd")).unwrap(), "path=body rust=3バイト python=4バイト");
        let h = Reply { status: 200, headers: vec![("Content-Type".into(), "text/html".into())], body: b"abc".to_vec() };
        assert!(compare(&t(b"abc"), &h).unwrap().starts_with("path=content-type"));
    }

    #[test]
    fn tally_logs_first_and_every_hundredth() {
        let t = Tally::default();
        assert_eq!(t.record("GET /a", None).unwrap(), "SHADOW_MATCH route=GET /a count=1");
        for _ in 2..100 {
            assert!(t.record("GET /a", None).is_none());
        }
        assert_eq!(t.record("GET /a", None).unwrap(), "SHADOW_MATCH route=GET /a count=100");
        // 食い違いは最初の 5 回まで記録に残し、その後は 100 回ごと
        for i in 1..=5 {
            assert_eq!(t.record("GET /a", Some("path=x")).unwrap(), format!("SHADOW_DIFF route=GET /a count={i} path=x"));
        }
        assert!(t.record("GET /a", Some("path=x")).is_none());
        // 行き先ごとに別。上限を超えたら「他」へ寄せる
        assert!(t.record("GET /b", None).is_some());
        // 上限（/a・/b を含めて 500 種）まで数え、それを超えた新しい行き先は、1 つの「他」にまとめて数える
        for i in 0..KEYS_MAX - 2 {
            assert!(t.record(&format!("GET /p{i}"), None).unwrap().starts_with(&format!("SHADOW_MATCH route=GET /p{i} ")));
        }
        assert_eq!(t.record("GET /new", None).unwrap(), "SHADOW_MATCH route=(他) count=1");
        assert!(t.record("GET /new2", None).is_none(), "「他」の 2 回目は記録に残さない");
        assert!(t.record("GET /a", None).is_none(), "すでに数えている行き先は、そのまま数える");
    }
}
