//! 口の守り。だれの問い合わせかを見る前に、「この画面からの問い合わせか」を確かめる。
//!
//!   - ブラウザーで開いたよその頁が、名前の引き先をこのサーバーに変えて読みに来る（DNS リバインディング） … 宛先の名前（Host）を確かめる
//!   - よその頁が、こちらへ書き込みを送りつける（CSRF） … 送り元（Origin）を確かめる。ログインの印のクッキーも SameSite=Strict
//!
//! ここは純粋な判定だけ（HTTP の部品に依らない）。だれか・何ができるかは session.rs と roles.rs。

pub struct Guard {
    port: u16,
}

impl Guard {
    pub fn new(port: u16) -> Self {
        Guard { port }
    }

    /// 通してよければ Ok。断るなら（番号, 理由）。
    pub fn check(&self, method: &str, host: Option<&str>, origin: Option<&str>) -> Result<(), (u16, &'static str)> {
        let own = [format!("127.0.0.1:{}", self.port), format!("localhost:{}", self.port)];
        let host = host.filter(|h| own.iter().any(|o| o.eq_ignore_ascii_case(h)));
        let Some(host) = host else {
            return Err((421, "この宛先では開けません。http://127.0.0.1 から始まる URL で開いてください。"));
        };
        // 読むだけの問い合わせでなければ、送り元がこの画面であることを確かめる（ブラウザーは書き込みに必ず Origin を付ける）
        let reads = matches!(method, "GET" | "HEAD");
        if !reads && !origin.and_then(|o| o.strip_prefix("http://")).is_some_and(|o| o.eq_ignore_ascii_case(host)) {
            return Err((403, "ほかの頁からの操作は受け付けません。"));
        }
        Ok(())
    }
}

/// 同じ字か。途中で打ち切らず最後まで比べる（かかった時間から 1 字ずつ当てられないように）。
pub fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}

/// 当てられない字の並び（OS の乱数。16 進 64 字）。
pub fn secret() -> String {
    format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple())
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOST: &str = "127.0.0.1:5031";
    const OWN: &str = "http://127.0.0.1:5031";

    fn check(method: &str, host: Option<&str>, origin: Option<&str>) -> u16 {
        Guard::new(5031).check(method, host, origin).map_or_else(|(n, _)| n, |_| 200)
    }

    #[test]
    fn a_borrowed_name_is_refused() {
        assert_eq!((check("GET", Some(HOST), None), check("GET", Some("localhost:5031"), None)), (200, 200));
        for host in [None, Some("evil.example:5031"), Some("127.0.0.1"), Some("127.0.0.1:80"), Some("127.0.0.1:5031.evil.example")] {
            assert_eq!(check("GET", host, None), 421, "{host:?}");
        }
    }

    #[test]
    fn writes_must_come_from_this_screen() {
        assert_eq!(check("POST", Some(HOST), Some(OWN)), 200);
        let bad = [None, Some("null"), Some("http://evil.example"), Some("http://127.0.0.1:8080"), Some("https://127.0.0.1:5031")];
        for origin in bad {
            for method in ["POST", "PUT", "DELETE", "PATCH"] {
                assert_eq!(check(method, Some(HOST), origin), 403, "{method} {origin:?}");
            }
        }
    }

    #[test]
    fn secrets_are_long_and_compared_to_the_end() {
        assert_eq!(secret().len(), 64);
        assert_ne!(secret(), secret());
        assert!(same("abc", "abc") && !same("abc", "abd") && !same("abc", "ab") && !same("", "a"));
    }
}
