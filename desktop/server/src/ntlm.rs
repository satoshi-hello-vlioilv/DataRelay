//! 開いている PC の、Windows のログイン名と PC の名前を、ブラウザーから受け取る。
//!
//! ブラウザーは、ログイン名を自分からは教えない。社内の頁（点の無い名前のアドレス）が Windows の確認（NTLM）を求めたときだけ、
//! Edge と Chrome は、何も聞かずに答える。その答えに、ログイン名と PC の名前が書いてある。
//!
//! 読むのは名前だけ。**本人かどうかは確かめていない**ので、入力欄に先に入れておくためだけに使う（入れるかは、管理する人の許可と、
//! 本人の決めたパスワードで決まる）。答えに付いてくる、パスワードから作った値は、読まず、残さない。
//!
//! やり取り: 401 で頼む → 1 通目（使える形） → 401 で 2 通目（こちらの名前と、その場限りの数）を返す → 3 通目（名前）。

use base64::prelude::{Engine, BASE64_STANDARD};

const MARK: &[u8; 8] = b"NTLMSSP\0";
/// 2 通目で、いつも使う形: UTF-16・相手の名前を付ける・NTLM・サーバーとして名乗る・拡張の守り・相手の中身を付ける
const ALWAYS: u32 = 0x1 | 0x4 | 0x200 | 0x2_0000 | 0x8_0000 | 0x80_0000;
/// ブラウザーが使えると言ってきたときだけ使う形: 署名・いつも署名・128 ビット・鍵の受け渡し・56 ビット（会社の決まりで、無いと答えない PC がある）
const IF_ABLE: u32 = 0x10 | 0x8000 | 0x2000_0000 | 0x4000_0000 | 0x8000_0000;
const HEAD: usize = 56;

#[derive(Debug, Default, PartialEq)]
pub struct Told {
    pub login: String,
    pub pc: String,
}

#[derive(Debug, PartialEq)]
pub enum Step {
    /// この値を WWW-Authenticate に付けて、401 で返す
    Ask(String),
    Told(Told),
    /// 名前は分からなかった
    Unknown,
}

/// Authorization の値を読んで、次にすること。
pub fn step(sent: Option<&str>) -> Step {
    let Some(sent) = sent else { return Step::Ask("NTLM".into()) };
    let Some(m) = sent.strip_prefix("NTLM ").and_then(|t| BASE64_STANDARD.decode(t.trim()).ok()) else { return Step::Unknown };
    match (m.starts_with(MARK), number(&m, 8)) {
        (true, Some(1)) => Step::Ask(format!("NTLM {}", BASE64_STANDARD.encode(second(number(&m, 12).unwrap_or(0))))),
        (true, Some(3)) => read(&m).map_or(Step::Unknown, Step::Told),
        _ => Step::Unknown,
    }
}

fn number(m: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(m.get(at..at + 4)?.try_into().ok()?))
}

fn wide(s: &str) -> Vec<u8> {
    s.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

/// 2 通目。able は、1 通目にあった「使える形」。
fn second(able: u32) -> Vec<u8> {
    let name = wide("DATARELAY");
    // 相手の中身: 所属の名前（2）・PC の名前（1）・終わり（0）
    let mut about = vec![];
    for kind in [2u16, 1] {
        about.extend(kind.to_le_bytes());
        about.extend((name.len() as u16).to_le_bytes());
        about.extend(&name);
    }
    about.extend([0; 4]);
    let place = |len: usize, at: usize| {
        [(len as u16).to_le_bytes(), (len as u16).to_le_bytes()].concat().into_iter().chain((at as u32).to_le_bytes())
    };
    let mut m = MARK.to_vec();
    m.extend(2u32.to_le_bytes());
    m.extend(place(name.len(), HEAD));
    m.extend((ALWAYS | able & IF_ABLE).to_le_bytes());
    m.extend(&uuid::Uuid::new_v4().as_bytes()[..8]);
    m.extend([0; 8]);
    m.extend(place(about.len(), HEAD + name.len()));
    m.extend([0; HEAD - 48]);
    m.extend(name);
    m.extend(about);
    m
}

/// 3 通目の、ログイン名と PC の名前。
fn read(m: &[u8]) -> Option<Told> {
    let utf16 = number(m, 60).is_none_or(|f| f & 1 != 0);
    let text = |at: usize| {
        let len = u16::from_le_bytes(m.get(at..at + 2)?.try_into().ok()?) as usize;
        let from = number(m, at + 4)? as usize;
        let b = m.get(from..from.checked_add(len)?)?;
        let s = match utf16 {
            true => String::from_utf16(&b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()).ok()?,
            false => String::from_utf8(b.to_vec()).ok()?,
        };
        (s.chars().count() <= 64 && !s.chars().any(char::is_control)).then(|| s.trim().to_string())
    };
    let login = text(36)?;
    // 「名前@所属」の形で名乗る PC もある
    let login = login.split('@').next().unwrap_or("").to_string();
    (!login.is_empty()).then(|| Told { login, pc: text(44).unwrap_or_default() })
}

/// 名前を頼んでよい相手か。点の無い名前で開いている、Windows の Edge・Chrome だけ
/// （ほかで頼むと、ブラウザーが、名前とパスワードを聞く小窓を出してしまう）。
pub fn may_ask(host: &str, browser: &str) -> bool {
    let name = host.rsplit_once(':').map_or(host, |(n, _)| n);
    !name.contains('.') && !name.eq_ignore_ascii_case("localhost") && browser.contains("Windows NT") && browser.contains("Chrome/")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn third(login: &str, pc: &str) -> String {
        let (l, p) = (wide(login), wide(pc));
        let mut m = MARK.to_vec();
        m.extend(3u32.to_le_bytes());
        m.resize(64, 0);
        m[60] = 1;
        for (at, b) in [(36, &l), (44, &p)] {
            let from = m.len() as u32;
            m[at..at + 2].copy_from_slice(&(b.len() as u16).to_le_bytes());
            m[at + 4..at + 8].copy_from_slice(&from.to_le_bytes());
            m.extend(b);
        }
        format!("NTLM {}", BASE64_STANDARD.encode(m))
    }

    #[test]
    fn the_name_comes_after_two_questions() {
        assert_eq!(step(None), Step::Ask("NTLM".into()));
        let mut first = MARK.to_vec();
        first.extend(1u32.to_le_bytes());
        first.extend(0xa208_8207u32.to_le_bytes());
        first.resize(40, 0);
        let Step::Ask(second) = step(Some(&format!("NTLM {}", BASE64_STANDARD.encode(first)))) else { panic!() };
        let m = BASE64_STANDARD.decode(&second[5..]).unwrap();
        let field = |at: usize| {
            let (len, from) = (u16::from_le_bytes([m[at], m[at + 1]]) as usize, number(&m, at + 4).unwrap() as usize);
            m[from..from + len].to_vec()
        };
        assert_eq!((number(&m, 8), field(12)), (Some(2), wide("DATARELAY")));
        assert_eq!(field(40)[field(40).len() - 4..], [0; 4], "相手の中身は、終わりの印で終わる");
        assert_eq!(number(&m, 20).unwrap() & 0x2000_0000, 0x2000_0000, "使えると言ってきた 128 ビットは使う");
        assert_eq!(number(&m, 20).unwrap() & 0x4000_0000, 0, "言ってこない形は使わない");
        assert_eq!(step(Some(&third("tanaka.k", "PC-0412"))), Step::Told(Told { login: "tanaka.k".into(), pc: "PC-0412".into() }));
        assert_eq!(step(Some(&third("tanaka.k@example", ""))), Step::Told(Told { login: "tanaka.k".into(), pc: String::new() }));
    }

    #[test]
    fn broken_answers_are_only_unknown() {
        for bad in ["", "NTLM", "NTLM ???", "Basic YTpi", "NTLM TlRMTVNTUAA="] {
            assert_eq!(step(Some(bad)), Step::Unknown, "{bad}");
        }
        assert_eq!(step(Some(&third("", "PC-0412"))), Step::Unknown);
        assert_eq!(step(Some(&third("a\nb", ""))), Step::Unknown);
        // 指す所が外にある
        let mut m = BASE64_STANDARD.decode(&third("tanaka.k", "PC")[5..]).unwrap();
        m[40..44].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(step(Some(&format!("NTLM {}", BASE64_STANDARD.encode(&m)))), Step::Unknown);
        for n in 0..m.len() {
            step(Some(&format!("NTLM {}", BASE64_STANDARD.encode(&m[..n]))));
        }
    }

    #[test]
    fn only_browsers_that_answer_quietly_are_asked() {
        let edge =
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36 Edg/140.0.0.0";
        assert!(may_ask("server-pc:5000", edge));
        assert!(may_ask("server-pc", edge));
        for (host, browser) in [
            ("192.168.0.10:5000", edge),
            ("server-pc.example.local:5000", edge),
            ("localhost:5000", edge),
            ("server-pc:5000", "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:140.0) Gecko/20100101 Firefox/140.0"),
            ("server-pc:5000", "Mozilla/5.0 (X11; Linux x86_64) Chrome/140.0.0.0"),
        ] {
            assert!(!may_ask(host, browser), "{host} {browser}");
        }
    }
}
