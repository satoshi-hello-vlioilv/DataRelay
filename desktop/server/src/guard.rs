//! 口の守り。だれの問い合わせかを見る前に、「この画面からの問い合わせか」を確かめる。
//!
//!   - ブラウザーで開いたよその頁が、名前の引き先をこのサーバーに変えて読みに来る（DNS リバインディング） … 宛先の名前（Host）を確かめる
//!   - よその頁が、こちらへ書き込みを送りつける（CSRF） … 送り元（Origin）を確かめる。ログインの印のクッキーも SameSite=Strict
//!
//! ここは純粋な判定だけ（HTTP の部品に依らない）。だれか・何ができるかは session.rs と roles.rs。

pub struct Guard {
    port: u16,
    /// この PC の名前（小文字）
    names: Vec<String>,
}

impl Guard {
    pub fn new(port: u16, names: Vec<String>) -> Self {
        Guard { port, names }
    }

    /// 宛先が、このサーバーの名前か、番号（IP アドレス）か。よその頁が引き先を変えられるのは名前だけなので、番号は、どれでも通してよい。
    fn ours(&self, host: &str) -> bool {
        let name = match host.strip_suffix(&format!(":{}", self.port)) {
            Some(n) => n,
            None if self.port == 80 => host, // 80 は、ブラウザーが省く
            None => return false,
        };
        let name = name.to_lowercase();
        name == "localhost" || name.parse::<std::net::Ipv4Addr>().is_ok() || self.names.contains(&name)
    }

    /// 通してよければ Ok。断るなら（番号, 理由）。
    pub fn check(&self, method: &str, host: Option<&str>, origin: Option<&str>) -> Result<(), (u16, &'static str)> {
        let Some(host) = host.filter(|h| self.ours(h)) else {
            return Err((421, "この宛先では開けません。管理する人から聞いた URL を、そのまま使って開いてください。"));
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
        Guard::new(5031, vec!["pc-01".into(), "pc-01.corp.example".into()]).check(method, host, origin).map_or_else(|(n, _)| n, |_| 200)
    }

    #[test]
    fn a_borrowed_name_is_refused() {
        assert_eq!((check("GET", Some(HOST), None), check("GET", Some("localhost:5031"), None)), (200, 200));
        for host in ["PC-01:5031", "pc-01.corp.example:5031", "192.168.1.5:5031"] {
            assert_eq!(check("GET", Some(host), None), 200, "{host}");
            assert_eq!(check("POST", Some(host), Some(&format!("http://{host}"))), 200, "{host}");
            assert_eq!(check("POST", Some(host), Some(OWN)), 403, "{host}");
        }
        let bad = ["evil.example:5031", "pc-01.evil.example:5031", "pc-01", "127.0.0.1", "127.0.0.1:80", "127.0.0.1:5031.evil.example", ""];
        for host in bad.into_iter().map(Some).chain([None]) {
            assert_eq!(check("GET", host, None), 421, "{host:?}");
        }
        assert!(Guard::new(80, vec![]).check("GET", Some("192.168.1.5"), None).is_ok(), "80 は、ブラウザーが省く");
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
