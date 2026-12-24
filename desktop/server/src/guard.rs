//! 口の守り。ログイン（段 2）ができるまでの間、開けるのを「このサーバーの中で、起動した人」だけにする。
//!
//! 127.0.0.1 だけで待っていても、それだけでは足りない:
//!   - 同じサーバーにサインインしているほかの人も、127.0.0.1 へ届く … 起動ごとに変わる鍵を持つブラウザーだけに答える
//!   - ブラウザーで開いたよその頁が、名前の引き先を 127.0.0.1 に変えて読みに来る（DNS リバインディング） … 宛先の名前（Host）を確かめる
//!   - よその頁が、こちらへ書き込みを送りつける（CSRF） … 送り元（Origin）を確かめる。クッキーも SameSite=Strict
//!
//! ここは純粋な判定だけ（HTTP の部品に依らない）。

/// 問い合わせのうち、判定に使う所。
pub struct Seen<'a> {
    pub method: &'a str,
    pub path: &'a str,
    pub query: &'a str,
    pub host: Option<&'a str>,
    pub origin: Option<&'a str>,
    pub cookie: Option<&'a str>,
}

#[derive(Debug, PartialEq)]
pub enum Verdict {
    /// 通す
    Pass,
    /// 鍵の付いた URL で開いた。鍵をクッキーに移し、鍵の無い URL へ送り直す（履歴・画面の URL に鍵を残さない）
    Enter,
    /// 断る（番号, 理由）
    Refuse(u16, &'static str),
}

pub struct Guard {
    port: u16,
    key: String,
}

impl Guard {
    pub fn new(port: u16, key: String) -> Self {
        Guard { port, key }
    }

    /// 開くときの URL（鍵つき）。記録（ログ）には書かない。
    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}/?key={}", self.port, self.key)
    }

    /// クッキーの名前。クッキーはポートを区別しないので、名前にポートを入れて、別のポートで動く物と混ざらないようにする。
    fn cookie_name(&self) -> String {
        format!("datarelay_key_{}", self.port)
    }

    /// 鍵を渡すクッキー（ブラウザーを閉じると消える。画面の JS からは読めない）。
    pub fn cookie(&self) -> String {
        format!("{}={}; Path=/; HttpOnly; SameSite=Strict", self.cookie_name(), self.key)
    }

    pub fn check(&self, s: &Seen) -> Verdict {
        let own = [format!("127.0.0.1:{}", self.port), format!("localhost:{}", self.port)];
        if !s.host.is_some_and(|h| own.iter().any(|o| o.eq_ignore_ascii_case(h))) {
            return Verdict::Refuse(421, "この宛先では開けません。サーバーの画面に出ている URL で開いてください。");
        }
        if s.path == "/" && s.method == "GET" {
            if let Some(k) = s.query.split('&').find_map(|kv| kv.strip_prefix("key=")) {
                return if same(k, &self.key) { Verdict::Enter } else { NO_KEY };
            }
        }
        let name = self.cookie_name();
        let held =
            s.cookie.unwrap_or("").split(';').filter_map(|kv| kv.trim().split_once('=')).any(|(k, v)| k == name && same(v, &self.key));
        if !held {
            return NO_KEY;
        }
        // 読むだけの問い合わせでなければ、送り元がこの画面であることを確かめる（ブラウザーは書き込みに必ず Origin を付ける）
        let reads = matches!(s.method, "GET" | "HEAD");
        let from_here = s.origin.and_then(|o| o.strip_prefix("http://")).is_some_and(|o| s.host.is_some_and(|h| h.eq_ignore_ascii_case(o)));
        if !reads && !from_here {
            return Verdict::Refuse(403, "ほかの頁からの操作は受け付けません。");
        }
        Verdict::Pass
    }
}

const NO_KEY: Verdict =
    Verdict::Refuse(401, "鍵がありません。サーバーの画面に出ている URL で開き直してください（URL は起動のたびに変わります）。");

/// 同じ字か。途中で打ち切らず最後まで比べる（かかった時間から鍵を 1 字ずつ当てられないように）。
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOST: &str = "127.0.0.1:5031";
    const OWN: &str = "http://127.0.0.1:5031";
    const HELD: &str = "a=1; datarelay_key_5031=secret";

    fn check(method: &str, target: &str, host: Option<&str>, origin: Option<&str>, cookie: Option<&str>) -> u16 {
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        match Guard::new(5031, "secret".into()).check(&Seen { method, path, query, host, origin, cookie }) {
            Verdict::Pass => 200,
            Verdict::Enter => 303,
            Verdict::Refuse(n, _) => n,
        }
    }

    #[test]
    fn the_key_opens_the_door_once_and_the_cookie_keeps_it_open() {
        assert_eq!(check("GET", "/?key=secret", Some(HOST), None, None), 303, "鍵つきの URL");
        assert_eq!(check("GET", "/", Some(HOST), None, Some(HELD)), 200);
        assert_eq!(check("GET", "/api/config", Some("localhost:5031"), None, Some(HELD)), 200, "localhost でも開ける");
        let g = Guard::new(5031, "secret".into());
        assert!(g.cookie().contains("HttpOnly") && g.cookie().contains("SameSite=Strict"));
        assert!(g.cookie().starts_with("datarelay_key_5031=secret;"));
    }

    #[test]
    fn without_the_key_nothing_is_answered() {
        for cookie in [None, Some(""), Some("datarelay_key_5031="), Some("datarelay_key_5031=secreT"), Some("datarelay_key_5032=secret")] {
            for target in ["/", "/static/app.js", "/api/config", "/?key=", "/?key=secre", "/api/config?key=secret"] {
                assert_eq!(check("GET", target, Some(HOST), None, cookie), 401, "{target} {cookie:?}");
            }
        }
    }

    #[test]
    fn a_borrowed_name_is_refused_even_with_the_key() {
        for host in [None, Some("evil.example:5031"), Some("127.0.0.1"), Some("127.0.0.1:80"), Some("127.0.0.1:5031.evil.example")] {
            assert_eq!(check("GET", "/", host, None, Some(HELD)), 421, "{host:?}");
        }
    }

    #[test]
    fn writes_must_come_from_this_screen() {
        assert_eq!(check("POST", "/api/run", Some(HOST), Some(OWN), Some(HELD)), 200);
        let bad = [None, Some("null"), Some("http://evil.example"), Some("http://127.0.0.1:8080"), Some("https://127.0.0.1:5031")];
        for origin in bad {
            for method in ["POST", "PUT", "DELETE", "PATCH"] {
                assert_eq!(check(method, "/api/run", Some(HOST), origin, Some(HELD)), 403, "{method} {origin:?}");
            }
        }
    }
}
