//! M 言語の字句解析（lib/navi_m.py の tokenize・_read_text・_read_number・_text_escape と同じ）。
//!
//! 位置（start・end）は Python と同じく「字」（コードポイント）の番号。字の仕分けは pychar（Python から生成した表）で行う。
//! 数は、Python の int・float に合わせる: 整数は i64 に収まれば Int、収まらなければ桁の字（Big。Python は桁数に限りが無い）、
//! 小数は f64（整数で表せて 2^53 未満なら整数にそろえる = navi_m.num）。

use crate::pychar;

pub const KEYWORDS: [&str; 22] = [
    "and",
    "as",
    "each",
    "else",
    "error",
    "false",
    "if",
    "in",
    "is",
    "let",
    "meta",
    "not",
    "null",
    "or",
    "otherwise",
    "section",
    "shared",
    "then",
    "true",
    "try",
    "type",
    "catch",
];
const OPS3: [&str; 1] = ["..."];
const OPS2: [&str; 6] = ["=>", "<=", ">=", "<>", "..", "??"];
const OPS1: &str = "=<>+-*/&()[]{},;!?@";

#[derive(Debug, Clone, PartialEq)]
pub enum Num {
    Int(i64),
    /// i64 に収まらない整数（10 進の桁。先頭の 0 は無い）
    Big(String),
    Float(f64),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Val {
    None,
    Str(String),
    Num(Num),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Tok {
    /// text・qid・id・kw・num・op・other・eof
    pub kind: &'static str,
    pub value: Val,
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub enum LexErr {
    /// MSyntaxError（Python の message は「{line}行{col}文字目: {message}」）
    Syntax { message: String, line: usize, col: usize },
    /// Python では ValueError で落ちる入力（int() が読めない数字・空の 0x・範囲外の chr）
    ValueError,
    /// Rust の字では表せない（サロゲートの字を #(D800) で作る式）。Python へ回す
    Unsupported,
}

impl LexErr {
    pub fn message(&self) -> String {
        match self {
            LexErr::Syntax { message, line, col } => format!("{line}行{col}文字目: {message}"),
            LexErr::ValueError => "ValueError".into(),
            LexErr::Unsupported => "unsupported".into(),
        }
    }
}

fn syntax(src: &[char], pos: usize, message: &str) -> LexErr {
    let line = src[..pos].iter().filter(|&&c| c == '\n').count() + 1;
    let col = pos - src[..pos].iter().rposition(|&c| c == '\n').map_or(0, |i| i + 1) + 1;
    LexErr::Syntax { message: message.into(), line, col }
}

fn id_start(c: char) -> bool {
    c == '_' || pychar::isalpha(c)
}

pub(super) fn id_part(c: char) -> bool {
    c == '_' || pychar::isalnum(c) || pychar::is_id_extra(c)
}

fn starts(src: &[char], i: usize, pat: &str) -> bool {
    pat.chars().enumerate().all(|(d, p)| src.get(i + d) == Some(&p))
}

fn find(src: &[char], from: usize, pat: &str) -> Option<usize> {
    (from..src.len()).find(|&k| starts(src, k, pat))
}

fn is_hex(c: char) -> bool {
    c.is_ascii_hexdigit()
}

/// _text_escape: #( … ) の中身（, 区切りの cr・lf・tab・# か、4 桁・8 桁の 16 進）を字にする。読めなければ None。
fn text_escape(body: &str) -> Result<Option<String>, LexErr> {
    let mut out = String::new();
    for part in body.split(',') {
        let p = part.trim_matches(pychar::isspace);
        match p.to_ascii_lowercase().as_str() {
            "cr" => out.push('\r'),
            "lf" => out.push('\n'),
            "tab" => out.push('\t'),
            "#" => out.push('#'),
            _ => {
                let n = p.chars().count();
                if (n == 4 || n == 8) && p.chars().all(is_hex) {
                    let v = u32::from_str_radix(p, 16).map_err(|_| LexErr::ValueError)?;
                    if v > 0x10FFFF {
                        return Err(LexErr::ValueError);
                    }
                    out.push(char::from_u32(v).ok_or(LexErr::Unsupported)?);
                } else {
                    return Ok(None);
                }
            }
        }
    }
    Ok(Some(out))
}

/// _read_text: "…" を読む。"" は " 1 字、#(cr) #(lf) #(tab) #(000D) は制御文字。→ (中身, 閉じたあとの位置)
fn read_text(src: &[char], i: usize) -> Result<(String, usize), LexErr> {
    let n = src.len();
    let mut out = String::new();
    let mut j = i + 1;
    loop {
        if j >= n {
            return Err(syntax(src, i, "文字列 \" が閉じていません"));
        }
        let c = src[j];
        if c == '"' {
            if j + 1 < n && src[j + 1] == '"' {
                out.push('"');
                j += 2;
                continue;
            }
            return Ok((out, j + 1));
        }
        if c == '#' && starts(src, j, "#(") {
            if let Some(k) = find(src, j, ")") {
                let body: String = src[j + 2..k].iter().collect();
                if let Some(esc) = text_escape(&body)? {
                    out.push_str(&esc);
                    j = k + 1;
                    continue;
                }
            }
        }
        out.push(c);
        j += 1;
    }
}

/// 16 進の字の並びを 10 進の桁にする（i64 に収まらないときの Big 用）。
fn hex_to_decimal(hex: &str) -> String {
    let mut digits: Vec<u8> = vec![0];
    for h in hex.chars() {
        let mut carry = h.to_digit(16).unwrap_or(0);
        for d in digits.iter_mut() {
            let v = u32::from(*d) * 16 + carry;
            *d = (v % 10) as u8;
            carry = v / 10;
        }
        while carry > 0 {
            digits.push((carry % 10) as u8);
            carry /= 10;
        }
    }
    digits.iter().rev().map(|d| char::from(b'0' + d)).collect()
}

fn int_num(digits: &str) -> Num {
    let t = digits.trim_start_matches('0');
    let t = if t.is_empty() { "0" } else { t };
    t.parse::<i64>().map(Num::Int).unwrap_or_else(|_| Num::Big(t.to_string()))
}

/// _read_number: 0x… の 16 進・整数・小数・指数。→ (数, 閉じたあとの位置)
fn read_number(src: &[char], i: usize) -> Result<(Num, usize), LexErr> {
    let n = src.len();
    if starts(src, i, "0x") || starts(src, i, "0X") {
        let mut j = i + 2;
        while j < n && is_hex(src[j]) {
            j += 1;
        }
        let hex: String = src[i + 2..j].iter().collect();
        if hex.is_empty() {
            return Err(LexErr::ValueError); // int('', 16)
        }
        let num = match i64::from_str_radix(&hex, 16) {
            Ok(v) => Num::Int(v),
            Err(_) => int_num(&hex_to_decimal(&hex)),
        };
        return Ok((num, j));
    }
    let mut j = i;
    while j < n && pychar::isdigit(src[j]) {
        j += 1;
    }
    let mut is_float = false;
    if j < n && src[j] == '.' && j + 1 < n && pychar::isdigit(src[j + 1]) {
        is_float = true;
        j += 1;
        while j < n && pychar::isdigit(src[j]) {
            j += 1;
        }
    }
    if j < n && (src[j] == 'e' || src[j] == 'E') {
        let mut k = j + 1;
        if k < n && (src[k] == '+' || src[k] == '-') {
            k += 1;
        }
        if k < n && pychar::isdigit(src[k]) {
            is_float = true;
            j = k;
            while j < n && pychar::isdigit(src[j]) {
                j += 1;
            }
        }
    }
    // unicodedata.normalize('NFKC', …): 数字の字は 1 桁の値へ（読めない字は int()・float() が ValueError）
    let mut text = String::new();
    for &c in &src[i..j] {
        if pychar::isdigit(c) {
            let v = pychar::digit_value(c).ok_or(LexErr::ValueError)?;
            text.push(char::from(b'0' + v));
        } else {
            text.push(c);
        }
    }
    if is_float {
        let f: f64 = text.parse().map_err(|_| LexErr::ValueError)?;
        Ok((num_of_float(f), j))
    } else {
        Ok((int_num(&text), j))
    }
}

/// navi_m.num: 整数で表せる小数は整数にそろえる。
pub fn num_of_float(f: f64) -> Num {
    if f.is_finite() && f.fract() == 0.0 && f.abs() < 9_007_199_254_740_992.0 {
        Num::Int(f as i64)
    } else {
        Num::Float(f)
    }
}

fn tok(kind: &'static str, value: Val, start: usize, end: usize) -> Tok {
    Tok { kind, value, start, end }
}

fn text_of(src: &[char], a: usize, b: usize) -> String {
    src[a..b].iter().collect()
}

/// tokenize: 式の字の並びを、字句の並びにする（最後に eof）。
pub fn tokenize(source: &str) -> Result<Vec<Tok>, LexErr> {
    let src: Vec<char> = source.chars().collect();
    let n = src.len();
    let mut toks = Vec::new();
    let mut i = 0;
    while i < n {
        let ch = src[i];
        if matches!(ch, ' ' | '\t' | '\r' | '\n' | '\u{feff}' | '\u{3000}') || pychar::isspace(ch) {
            i += 1;
            continue;
        }
        if starts(&src, i, "//") {
            i = (i..n).find(|&k| src[k] == '\n').unwrap_or(n);
            continue;
        }
        if starts(&src, i, "/*") {
            match find(&src, i + 2, "*/") {
                Some(j) => i = j + 2,
                None => return Err(syntax(&src, i, "コメント /* が閉じていません")),
            }
            continue;
        }
        let start = i;
        if ch == '"' {
            let (text, end) = read_text(&src, i)?;
            toks.push(tok("text", Val::Str(text), start, end));
            i = end;
            continue;
        }
        if ch == '#' {
            if i + 1 < n && src[i + 1] == '"' {
                let (text, end) = read_text(&src, i + 1)?;
                toks.push(tok("qid", Val::Str(text), start, end));
                i = end;
                continue;
            }
            let mut j = i + 1;
            while j < n && id_part(src[j]) {
                j += 1;
            }
            if j == i + 1 {
                return Err(syntax(&src, i, "# の後ろが読めません"));
            }
            toks.push(tok("id", Val::Str(text_of(&src, i, j)), start, j));
            i = j;
            continue;
        }
        if pychar::isdigit(ch) || (ch == '.' && i + 1 < n && pychar::isdigit(src[i + 1]) && !starts(&src, i, "..")) {
            let (v, end) = read_number(&src, i)?;
            toks.push(tok("num", Val::Num(v), start, end));
            i = end;
            continue;
        }
        if id_start(ch) {
            let mut j = i + 1;
            while j < n {
                let c = src[j];
                if id_part(c) || (c == '.' && j + 1 < n && id_start(src[j + 1])) {
                    j += 1;
                } else {
                    break;
                }
            }
            let word = text_of(&src, i, j);
            let kind = if KEYWORDS.contains(&word.as_str()) { "kw" } else { "id" };
            toks.push(tok(kind, Val::Str(word), start, j));
            i = j;
            continue;
        }
        if OPS3.iter().any(|o| starts(&src, i, o)) {
            toks.push(tok("op", Val::Str(text_of(&src, i, i + 3)), start, i + 3));
            i += 3;
            continue;
        }
        if OPS2.iter().any(|o| starts(&src, i, o)) {
            toks.push(tok("op", Val::Str(text_of(&src, i, i + 2)), start, i + 2));
            i += 2;
            continue;
        }
        if OPS1.contains(ch) {
            toks.push(tok("op", Val::Str(ch.to_string()), start, i + 1));
            i += 1;
            continue;
        }
        // 一般化した名前（[売上$] など）の中にだけ現れる字。式の中に出たら構文で断る
        toks.push(tok("other", Val::Str(ch.to_string()), start, i + 1));
        i += 1;
    }
    toks.push(tok("eof", Val::None, n, n));
    Ok(toks)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(s: &str) -> Vec<(&'static str, Val)> {
        tokenize(s).unwrap().into_iter().map(|t| (t.kind, t.value)).collect()
    }

    #[test]
    fn basic() {
        let t = kinds("let 売上 = 1.5e2, #\"a b\" = \"x\"\"y\" in 売上");
        assert_eq!(t[0], ("kw", Val::Str("let".into())));
        assert_eq!(t[1], ("id", Val::Str("売上".into())));
        assert_eq!(t[3], ("num", Val::Num(Num::Int(150))), "整数で表せる小数は整数にそろえる");
        assert_eq!(t[5], ("qid", Val::Str("a b".into())));
        assert_eq!(t[7], ("text", Val::Str("x\"y".into())));
        assert_eq!(t.last().unwrap().0, "eof");
    }

    #[test]
    fn errors_and_edges() {
        assert_eq!(tokenize("a /* b").unwrap_err().message(), "1行3文字目: コメント /* が閉じていません");
        assert_eq!(tokenize("\n\"abc").unwrap_err().message(), "2行1文字目: 文字列 \" が閉じていません");
        assert_eq!(tokenize("# ").unwrap_err().message(), "1行1文字目: # の後ろが読めません");
        assert_eq!(tokenize("0x").unwrap_err(), LexErr::ValueError);
        assert_eq!(kinds("0xFF")[0].1, Val::Num(Num::Int(255)));
        assert_eq!(kinds("123456789012345678901234567890")[0].1, Val::Num(Num::Big("123456789012345678901234567890".into())));
        assert_eq!(kinds("0xFFFFFFFFFFFFFFFFFF")[0].1, Val::Num(Num::Big("4722366482869645213695".into())));
        assert_eq!(tokenize("#(").unwrap_err().message(), "1行1文字目: # の後ろが読めません");
        assert_eq!(kinds("#table")[0], ("id", Val::Str("#table".into())));
        assert_eq!(kinds("\"a#(cr,lf)b#(0041)\"")[0].1, Val::Str("a\r\nbA".into()));
        assert_eq!(kinds("a.b.c .5 a..b")[0].1, Val::Str("a.b.c".into()));
        assert_eq!(kinds("[売上$]").iter().filter(|t| t.0 == "other").count(), 1);
    }
}
