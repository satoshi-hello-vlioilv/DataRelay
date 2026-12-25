//! テキストの読み取り（2.26.0〜）。lib/navi_text.py の read_text_rows・preview_text・sniff_delimited と同じ結果にする。
//!
//! 読取マスタの画面の「下読み」（POST /api/text-preview）と「区切りの見当付け」（POST /api/text-sniff）に答え、
//! 実行（localrun の中間 CSV・結合の材料）でも同じ読み方をする。
//!
//! 読み方の決まり:
//!   - 文字コードは Python の codecs と同じ字にする。cp932 は CPython の _codecs_jp.c と同じ順で読み、
//!     読めないバイトは1バイトずつ U+FFFD にする（2バイトの字の対応は encoding_rs の表。
//!     全部の組み合わせを tests/test_rust_text.py が Python と比べる）。
//!     shift_jis（標準）は、Python が断る NEC・IBM の拡張の字（①・髙など）も読む
//!   - 字で数える・区切りは、ファイルを字で開いたときと同じく \r・\n・\r\n で行を分ける。
//!     バイトで数えるときは、バイトで開いたときと同じく \n だけで分ける
//!   - 数の欄は、全角の数字も読んで半角で書く。数でない字（inf・nan・桁の _・符号の重なり）は「読めない」に数える
//!     （旧 Python は、上付きの数字で落ち、nan・1_000・--5 はそのまま書き出していた）

use crate::config::{self, Pass};
use crate::http::{Ask, Reply};
use crate::{masters, pyish, routes::Core, writer};
use serde_json::{json, Map, Value};

type R<T> = Result<T, Pass>;

// ==== 文字コード ============================================================

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Enc {
    Cp932,
    Utf8,
    Utf8Sig,
    Latin1,
    ShiftJis,
    EucJp,
    Utf16,
}

/// 読取マスタの文字コード（normalize 済み。config の TEXT_ENCODINGS の全部）。
pub fn enc_of(name: &str) -> Option<Enc> {
    match name {
        "cp932" => Some(Enc::Cp932),
        "utf-8" => Some(Enc::Utf8),
        "utf-8-sig" => Some(Enc::Utf8Sig),
        "latin-1" => Some(Enc::Latin1),
        "shift_jis" => Some(Enc::ShiftJis),
        "euc_jp" => Some(Enc::EucJp),
        "utf-16" => Some(Enc::Utf16),
        _ => None,
    }
}

/// cp932 の2バイトの字（読めない組なら None）。
fn cp932_pair(c: u8, c2: u8) -> Option<char> {
    let pair = [c, c2];
    let (s, had) = encoding_rs::SHIFT_JIS.decode_without_bom_handling(&pair);
    let mut it = s.chars();
    match (had, it.next(), it.next()) {
        (false, Some(ch), None) => Some(ch),
        _ => None,
    }
}

/// JIS の「～」など 6 字。Windows の表（cp932）と、標準の表（shift_jis・euc_jp）で、当てる Unicode が違う。
fn jis_standard(c: char) -> char {
    match c {
        '\u{ff5e}' => '\u{301c}',
        '\u{2225}' => '\u{2016}',
        '\u{ff0d}' => '\u{2212}',
        '\u{ffe0}' => '\u{a2}',
        '\u{ffe1}' => '\u{a3}',
        '\u{ffe2}' => '\u{ac}',
        c => c,
    }
}

/// euc_jp の 1 字（使ったバイトの数つき。読めなければ None）。
fn euc_char(b: &[u8]) -> Option<(char, usize)> {
    let n = match b[0] {
        0..=0x7f => return Some((b[0] as char, 1)),
        0x8e => 2,
        0x8f => 3,
        _ => 2,
    };
    let (s, had) = encoding_rs::EUC_JP.decode_without_bom_handling(b.get(..n)?);
    let mut it = s.chars();
    match (had, it.next(), it.next()) {
        // 補助漢字（3 バイト）の「~」だけは、標準の表では半角
        (false, Some('\u{ff5e}'), None) if n == 3 => Some(('~', n)),
        (false, Some(c), None) => Some((if n == 3 { c } else { jis_standard(c) }, n)),
        _ => None,
    }
}

/// bytes.decode(enc, errors='replace')。→ (字, 読めないバイトがあったか)。
pub fn decode(enc: Enc, b: &[u8]) -> (String, bool) {
    match enc {
        Enc::ShiftJis => {
            let (mut bad, mut out) = (false, String::with_capacity(b.len()));
            let (s, had) = decode(Enc::Cp932, b);
            for c in s.chars() {
                // cp932 だけが 1 バイトで読む 0x80・0xA0・0xFD〜0xFF は、標準の表に無い
                let gone = matches!(c, '\u{80}' | '\u{f8f0}'..='\u{f8f3}');
                bad |= gone;
                out.push(if gone { '\u{fffd}' } else { jis_standard(c) });
            }
            (out, had || bad)
        }
        Enc::EucJp => {
            let (mut out, mut bad, mut i) = (String::with_capacity(b.len()), false, 0);
            while i < b.len() {
                let (c, n) = euc_char(&b[i..]).unwrap_or_else(|| {
                    bad = true;
                    ('\u{fffd}', 1)
                });
                out.push(c);
                i += n;
            }
            (out, bad)
        }
        Enc::Utf16 => {
            // 先頭の印（BOM）で並びを決める。無ければ、この PC（x86・ARM）と同じ下位が先
            let (e, rest) = match b {
                [0xff, 0xfe, rest @ ..] => (encoding_rs::UTF_16LE, rest),
                [0xfe, 0xff, rest @ ..] => (encoding_rs::UTF_16BE, rest),
                _ => (encoding_rs::UTF_16LE, b),
            };
            let (s, had) = e.decode_without_bom_handling(rest);
            (s.into_owned(), had)
        }
        Enc::Latin1 => (b.iter().map(|&x| x as char).collect(), false),
        Enc::Utf8 => {
            let (s, had) = encoding_rs::UTF_8.decode_without_bom_handling(b);
            (s.into_owned(), had)
        }
        Enc::Utf8Sig => decode(Enc::Utf8, b.strip_prefix(b"\xef\xbb\xbf").unwrap_or(b)),
        Enc::Cp932 => {
            // CPython の cp932 の読み方（Modules/cjkcodecs/_codecs_jp.c）と同じ順
            let (mut out, mut bad, mut i) = (String::with_capacity(b.len()), false, 0);
            while i < b.len() {
                let c = b[i];
                if c <= 0x80 {
                    out.push(c as char);
                    i += 1;
                } else if (0xa0..=0xdf).contains(&c) {
                    out.push(if c == 0xa0 { '\u{f8f0}' } else { char::from_u32(0xfec0 + u32::from(c)).unwrap_or('\u{fffd}') });
                    i += 1;
                } else if c >= 0xfd {
                    out.push(char::from_u32(0xf8f1 - 0xfd + u32::from(c)).unwrap_or('\u{fffd}'));
                    i += 1;
                } else if let Some(ch) = b.get(i + 1).and_then(|&c2| cp932_pair(c, c2)) {
                    out.push(ch);
                    i += 2;
                } else {
                    // 読めない（または最後で切れた）先頭のバイトだけを置き換え、次のバイトから読み直す
                    out.push('\u{fffd}');
                    bad = true;
                    i += 1;
                }
            }
            (out, bad)
        }
    }
}

/// 字で開いたファイルの行（\r・\n・\r\n で分け、行の終わりの印は落とす）。
fn text_lines(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '\n' => out.push(std::mem::take(&mut cur)),
            '\r' => {
                if it.peek() == Some(&'\n') {
                    it.next();
                }
                out.push(std::mem::take(&mut cur));
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// バイトで開いたファイルの行（\n だけで分け、後ろの \r と \n を落とす）。
fn byte_lines(b: &[u8]) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    for chunk in b.split_inclusive(|&x| x == b'\n') {
        let mut end = chunk.len();
        while end > 0 && (chunk[end - 1] == b'\n' || chunk[end - 1] == b'\r') {
            end -= 1;
        }
        out.push(chunk[..end].to_vec());
    }
    out
}

// ==== 1行の値 ==============================================================

#[derive(Clone, Debug)]
enum Line {
    Text(String),
    Bytes(Vec<u8>),
}

const JUNK_TEXT: fn(char) -> bool = |c| (c < '\u{20}' && c != '\t') || c == '\u{7f}' || c == '\u{fffd}';

/// is_junk_line（読めない記号だけの行。空白・タブだけの行は空行なので数えない）。
fn is_junk(line: &Line) -> bool {
    match line {
        Line::Bytes(b) => {
            let body = trim_bytes(b, b" \t");
            !body.is_empty() && body.iter().all(|&c| (c < 0x20 && c != 0x09) || c == 0x7f)
        }
        Line::Text(s) => {
            let body = s.trim_matches(|c| c == ' ' || c == '\t' || c == '\u{3000}');
            !body.is_empty() && body.chars().all(JUNK_TEXT)
        }
    }
}

fn trim_bytes<'a>(b: &'a [u8], set: &[u8]) -> &'a [u8] {
    let s = b.iter().position(|c| !set.contains(c)).unwrap_or(b.len());
    let e = b.iter().rposition(|c| !set.contains(c)).map(|x| x + 1).unwrap_or(s);
    &b[s..e.max(s)]
}

/// 前後の空白の取り方（_trim）。
fn trim(v: &str, mode: &str) -> String {
    match mode {
        "both" => pyish::strip(v).to_string(),
        "right" => v.trim_end_matches(pyish::is_space).to_string(),
        "left" => v.trim_start_matches(pyish::is_space).to_string(),
        _ => v.to_string(),
    }
}

// ==== 区切り ================================================================

/// 正規表現の区切り。行末の `\Z` だけは、Rust の書き方（`\z`）に直す。
fn regex_of(text: &str) -> Result<fancy_regex::Regex, String> {
    fancy_regex::Regex::new(&text.replace("\\Z", "\\z")).map_err(|e| e.to_string())
}

/// 正規表現の区切りが使えない理由（使えれば None。読取マスタの検査と、下読み・実行の前に見る）。
pub(crate) fn regex_problem(text: &str) -> Option<String> {
    match regex_of(text).and_then(|rx| rx.is_match("").map_err(|e| e.to_string())) {
        Ok(false) => None,
        Ok(true) => Some("区切りの決まり（正規表現）が空の文字にも当たります。1文字以上に当たる形にしてください".into()),
        Err(e) => Some(format!("区切りの決まり（正規表現）が読めません: {e}")),
    }
}

/// この読取マスタの区切りが使えない理由（正規表現のときだけ見る）。
fn delimiter_problem(l: &Value) -> Option<String> {
    let used = l["mode"] == json!("delimited") && l["delimiter"] == json!("regex");
    if used {
        regex_problem(l["delimiter_text"].as_str().unwrap_or(""))
    } else {
        None
    }
}

/// 1件を値の並びへ分ける（splitter）。正規表現は、当たった所で分ける（囲みは見ない）。
struct Splitter {
    regex: Option<fancy_regex::Regex>,
    sep: Vec<char>,
    quote: Option<char>,
    collapse: bool,
}

impl Splitter {
    fn new(l: &Value) -> R<Splitter> {
        let delim = l["delimiter"].as_str().unwrap_or("comma");
        let text = l["delimiter_text"].as_str().unwrap_or("");
        let regex = if delim == "regex" { Some(regex_of(text).map_err(|_| Pass)?) } else { None };
        let sep: String = match delim {
            "regex" => text.to_string(),
            "custom" => l["delimiter_text"].as_str().unwrap_or("").to_string(),
            "tab" => "\t".into(),
            "semicolon" => ";".into(),
            "pipe" => "|".into(),
            "space" => " ".into(),
            _ => ",".into(),
        };
        // 区切りの字が空のときは、Python の str.split('') が落ちる（呼ぶ側は確かめてから来るが、念のため）
        if sep.is_empty() {
            return Err(Pass);
        }
        let quote = match l["quote"].as_str().unwrap_or("double") {
            "single" => Some('\''),
            "none" => None,
            _ => Some('"'),
        };
        Ok(Splitter { regex, sep: sep.chars().collect(), quote, collapse: l["collapse"] == json!(true) })
    }

    fn drop_empty(&self, xs: Vec<String>) -> Vec<String> {
        if !self.collapse {
            return xs;
        }
        let kept: Vec<String> = xs.into_iter().filter(|x| !x.is_empty()).collect();
        if kept.is_empty() {
            vec![String::new()]
        } else {
            kept
        }
    }

    /// re.split（当たった所で分ける。決まりの中の ( ) に当たった字も、値として間に入る）。
    fn split_regex(&self, rx: &fancy_regex::Regex, s: &str) -> Vec<String> {
        let (mut out, mut at) = (Vec::new(), 0);
        for c in rx.captures_iter(s).map_while(Result::ok) {
            let Some(all) = c.get(0) else { continue };
            out.push(s[at..all.start()].to_string());
            out.extend(c.iter().skip(1).map(|g| g.map(|g| g.as_str().to_string()).unwrap_or_default()));
            at = all.end();
        }
        out.push(s[at..].to_string());
        self.drop_empty(out)
    }

    /// → (値の並び, 囲みが閉じないまま終わったか)。
    fn scan(&self, s: &str) -> (Vec<String>, bool) {
        if let Some(rx) = &self.regex {
            return (self.split_regex(rx, s), false);
        }
        let c: Vec<char> = s.chars().collect();
        let n = self.sep.len();
        let starts = |i: usize| c.len() >= i + n && c[i..i + n] == self.sep[..];
        let Some(q) = self.quote else {
            // 囲みなし: str.split(sep)
            let (mut out, mut buf, mut i) = (Vec::new(), String::new(), 0);
            while i < c.len() {
                if starts(i) {
                    out.push(std::mem::take(&mut buf));
                    i += n;
                } else {
                    buf.push(c[i]);
                    i += 1;
                }
            }
            out.push(buf);
            return (self.drop_empty(out), false);
        };
        let (mut out, mut buf, mut i, mut start, mut opened) = (Vec::new(), String::new(), 0, true, false);
        loop {
            if i >= c.len() {
                out.push(buf);
                break;
            }
            if start && c[i] == q {
                // 囲まれた値。閉じの囲みまで読む。閉じの後ろから区切りまでの字は、そのまま値に足す
                i += 1;
                opened = true;
                while i < c.len() {
                    if c[i] == q {
                        if i + 1 < c.len() && c[i + 1] == q {
                            buf.push(q);
                            i += 2;
                            continue;
                        }
                        i += 1;
                        opened = false;
                        break;
                    }
                    buf.push(c[i]);
                    i += 1;
                }
                start = false;
                continue;
            }
            if starts(i) {
                out.push(std::mem::take(&mut buf));
                i += n;
                start = true;
                continue;
            }
            buf.push(c[i]);
            i += 1;
            start = false;
        }
        (self.drop_empty(out), opened)
    }

    fn split(&self, s: &str) -> Vec<String> {
        self.scan(s).0
    }
}

const MAX_RECORD_LINES: usize = 1000;

/// 区切りの1件ずつ（_read_records。囲みの中の改行は値の一部なので、閉じるまで次の行を足して1件にする）。→ (件, 使った行の数)。
fn records(lines: Vec<String>, sp: &Splitter) -> Vec<(String, usize)> {
    let mut out = Vec::new();
    let mut hold: Vec<String> = Vec::new();
    for line in lines {
        if !hold.is_empty() {
            hold.push(line);
            let rec = hold.join("\n");
            if sp.scan(&rec).1 && hold.len() < MAX_RECORD_LINES {
                continue;
            }
            out.push((rec, hold.len()));
            hold.clear();
            continue;
        }
        if sp.scan(&line).1 {
            hold = vec![line];
            continue;
        }
        out.push((line, 1));
    }
    if !hold.is_empty() {
        out.push((hold.join("\n"), hold.len()));
    }
    out
}

// ==== 型 ====================================================================

/// 全角などの数字を半角に直す（ほかの字はそのまま）。
fn ascii_digits(s: &str) -> String {
    s.chars().map(|c| pyish::digit(c).and_then(|d| char::from_digit(d, 10)).unwrap_or(c)).collect()
}

/// 指数の形の数か（1e5・1.5E-3・.5e2。符号は外してある）。
fn is_exponent(s: &str) -> bool {
    let digits = |x: &str| x.bytes().all(|b| b.is_ascii_digit());
    let Some((head, exp)) = s.split_once(['e', 'E']) else { return false };
    let (a, b) = head.split_once('.').unwrap_or((head, ""));
    let exp = exp.strip_prefix(['+', '-']).unwrap_or(exp);
    digits(a) && digits(b) && !(a.is_empty() && b.is_empty()) && !exp.is_empty() && digits(exp)
}

/// _to_number（数として読む。読めなければ None、空なら ""）。
fn to_number(text: &str, scale: usize, integer_only: bool) -> Option<String> {
    let s = ascii_digits(pyish::strip(text)).replace([',', '\u{3000}'], "");
    if s.is_empty() {
        return Some(String::new());
    }
    let mut s = s;
    let mut sign = "";
    if s.ends_with('+') || s.ends_with('-') {
        sign = if s.ends_with('-') { "-" } else { "" };
        s.pop();
        s = pyish::strip(&s).to_string();
    }
    if s.starts_with('+') || s.starts_with('-') {
        sign = if s.starts_with('-') { "-" } else { sign };
        s.remove(0);
    }
    if s.is_empty() {
        return None;
    }
    let digits = |x: &str| !x.is_empty() && x.bytes().all(|b| b.is_ascii_digit());
    // str(int(x))（前の 0 を落とす）
    let int_text = |x: &str| {
        let t = x.trim_start_matches('0');
        if t.is_empty() {
            "0".to_string()
        } else {
            t.to_string()
        }
    };
    if integer_only {
        return digits(&s).then(|| format!("{sign}{}", int_text(&s)));
    }
    if digits(&s) {
        if scale > 0 {
            let w = s.len().max(scale + 1);
            let p = format!("{s:0>w$}");
            let (a, b) = p.split_at(p.len() - scale);
            return Some(format!("{sign}{}.{b}", int_text(a)));
        }
        return Some(format!("{sign}{}", int_text(&s)));
    }
    if let Some((head, tail)) = s.split_once('.') {
        if (head.is_empty() || digits(head)) && (tail.is_empty() || digits(tail)) {
            let h = if head.is_empty() { "0".to_string() } else { int_text(head) };
            return Some(format!("{sign}{h}.{}", if tail.is_empty() { "0" } else { tail }));
        }
    }
    is_exponent(&s).then(|| format!("{sign}{s}"))
}

/// _parse_stamp（書式どおりに読めたら (年,月,日,時,分,秒)）。
fn parse_stamp(value: &str, pattern: &str, want_time: bool) -> Option<[u32; 6]> {
    let s: Vec<char> = ascii_digits(pyish::strip(value)).chars().collect();
    if s.is_empty() {
        return None;
    }
    let (mut got, mut pos): (Vec<(char, u32)>, usize) = (Vec::new(), 0);
    for (role, n) in masters::stamp_plan(pattern) {
        let Some(role) = role else {
            pos += 1;
            continue;
        };
        let chunk: Vec<char> = s.iter().skip(pos).take(n).copied().collect();
        pos += n;
        if chunk.len() != n || !chunk.iter().all(char::is_ascii_digit) {
            return None;
        }
        let v: u32 = chunk.iter().collect::<String>().parse().ok()?;
        match got.iter_mut().find(|(r, _)| *r == role) {
            Some(x) => x.1 = v, // 同じ役割が2度あれば後の値（辞書へ入れ直すのと同じ）
            None => got.push((role, v)),
        }
    }
    if pos < s.len() {
        return None;
    }
    let get = |r: char| got.iter().find(|(x, _)| *x == r).map(|(_, v)| *v);
    let y = get('Y').or_else(|| get('y').map(|y| if y <= 69 { 2000 + y } else { 1900 + y }));
    let y = y?;
    let (mo, d, h, mi, se) =
        (get('M').unwrap_or(1), get('D').unwrap_or(1), get('h').unwrap_or(0), get('m').unwrap_or(0), get('s').unwrap_or(0));
    let ok = (1..=9999).contains(&y) && chrono::NaiveDate::from_ymd_opt(y as i32, mo, d).is_some() && h < 24 && mi < 60 && se < 60;
    if !ok {
        return None;
    }
    Some(if want_time { [y, mo, d, h, mi, se] } else { [y, mo, d, 0, 0, 0] })
}

/// 列1本ぶんの型のあてはめ（_converter）。→ Some(新しい値) / None（型に読めない）。
fn convert(col: &Value, v: &str) -> Option<String> {
    let t = col["type"].as_str().unwrap_or("text");
    match t {
        "text" => Some(v.to_string()),
        "integer" => to_number(v, 0, true),
        "numeric" => to_number(v, 0, false),
        "real" => to_number(v, col["scale"].as_u64().unwrap_or(0) as usize, false),
        _ => {
            let want_time = t == "datetime";
            if pyish::strip(v).is_empty() {
                return Some(String::new());
            }
            let fmt = col["format"].as_str().filter(|f| !f.is_empty()).unwrap_or(if want_time { "YYYYMMDDHHMMSS" } else { "YYYYMMDD" });
            parse_stamp(v, fmt, want_time).map(|[y, mo, d, h, mi, se]| {
                if want_time {
                    format!("{y:04}-{mo:02}-{d:02} {h:02}:{mi:02}:{se:02}")
                } else {
                    format!("{y:04}-{mo:02}-{d:02}")
                }
            })
        }
    }
}

// ==== 表にする ==============================================================

/// read_text_rows の答え。
struct Read {
    headers: Vec<Value>,
    body: Vec<Vec<String>>,
    raws: Vec<String>,
    stat: Map<String, Value>,
}

fn columns(l: &Value) -> &[Value] {
    l["columns"].as_array().map(Vec::as_slice).unwrap_or(&[])
}

fn int(l: &Value, k: &str) -> i64 {
    l[k].as_i64().unwrap_or(0)
}

/// read_text_rows（limit 件まで。keep_raw は常に付ける）。l は整えた読取マスタ。
fn read_rows(bytes: &[u8], l: &Value, limit: usize) -> R<Read> {
    let enc = enc_of(l["encoding"].as_str().unwrap_or("")).ok_or(Pass)?;
    let cols = columns(l);
    let mode = l["mode"].as_str().unwrap_or("fixed");
    let unit = l["unit"].as_str().unwrap_or("byte");
    let trim_mode = l["trim"].as_str().unwrap_or("both");
    let delimited = mode == "delimited";
    let width = masters::layout_width(l);
    let headers: Vec<Value> = cols.iter().map(|c| c["name"].clone()).collect();
    let typed = cols.iter().any(|c| c["type"].as_str().unwrap_or("text") != "text");
    let mut types = Map::new();
    for c in cols {
        types.insert(c["name"].as_str().unwrap_or("").to_string(), c["type"].clone());
    }
    let (mut lines_n, mut rows, mut sk_blank, mut sk_head, mut sk_junk, mut short, mut broken, mut fields_max, mut type_errors) =
        (0usize, 0usize, 0usize, 0usize, 0usize, 0usize, 0usize, 0usize, 0usize);
    let mut samples = Map::new();
    let sp = if delimited { Some(Splitter::new(l)?) } else { None };
    // 行（区切りは件）を作る
    let source: Vec<(Line, usize)> = if delimited {
        let (s, _) = decode(enc, bytes);
        records(text_lines(&s), sp.as_ref().ok_or(Pass)?).into_iter().map(|(r, n)| (Line::Text(r), n)).collect()
    } else if unit == "byte" {
        byte_lines(bytes).into_iter().map(|b| (Line::Bytes(b), 1)).collect()
    } else {
        let (s, _) = decode(enc, bytes);
        text_lines(&s).into_iter().map(|t| (Line::Text(t), 1)).collect()
    };
    let skip_head = int(l, "skip_head").max(0) as usize;
    let tail = int(l, "skip_tail").max(0) as usize;
    let header_row = l["header_row"] == json!(true);
    let skip_blank = l["skip_blank"] == json!(true);
    let mut header_seen = false;
    let mut hold: std::collections::VecDeque<Line> = std::collections::VecDeque::new();
    let (mut body, mut raws) = (Vec::new(), Vec::new());
    for (line, used) in source {
        lines_n += used;
        if lines_n <= skip_head {
            sk_head += 1;
            continue;
        }
        if is_junk(&line) {
            sk_junk += 1;
            continue;
        }
        // 最後の行の後ろに付いた終わりの印（0x1A）は、印だけを外して行は残す
        let line = match line {
            Line::Text(s) => Line::Text(s.trim_end_matches('\u{1a}').to_string()),
            Line::Bytes(b) => Line::Bytes(b[..b.iter().rposition(|&c| c != 0x1a).map(|x| x + 1).unwrap_or(0)].to_vec()),
        };
        if skip_blank {
            let blank = match &line {
                Line::Text(s) => pyish::strip(s).is_empty(),
                Line::Bytes(b) => trim_bytes(b, b" \t\n\r\x0b\x0c").is_empty(),
            };
            if blank {
                sk_blank += 1;
                continue;
            }
        }
        if header_row && !header_seen {
            header_seen = true;
            sk_head += 1;
            continue;
        }
        hold.push_back(line);
        if hold.len() <= tail {
            continue;
        }
        let Some(use_) = hold.pop_front() else { continue };
        let mut out: Vec<String> = match &use_ {
            Line::Text(s) if delimited => {
                let vals = sp.as_ref().ok_or(Pass)?.split(s);
                fields_max = fields_max.max(vals.len());
                if (vals.len() as i64) < width {
                    short += 1;
                }
                cols.iter()
                    .map(|c| {
                        let k = int(c, "field") - 1;
                        if k >= 0 && (k as usize) < vals.len() {
                            trim(&vals[k as usize], trim_mode)
                        } else {
                            String::new()
                        }
                    })
                    .collect()
            }
            Line::Bytes(b) => {
                if (b.len() as i64) < width {
                    short += 1;
                }
                cols.iter()
                    .map(|c| {
                        let (st, en) = ((int(c, "start") - 1).max(0) as usize, int(c, "end").max(0) as usize);
                        let chunk = if st < b.len() { &b[st..en.min(b.len()).max(st)] } else { &[][..] };
                        let (s, bad) = decode(enc, chunk);
                        if bad {
                            broken += 1;
                        }
                        trim(&s, trim_mode)
                    })
                    .collect()
            }
            Line::Text(s) => {
                let ch: Vec<char> = s.chars().collect();
                if (ch.len() as i64) < width {
                    short += 1;
                }
                cols.iter()
                    .map(|c| {
                        let (st, en) = ((int(c, "start") - 1).max(0) as usize, int(c, "end").max(0) as usize);
                        let part: String = if st < ch.len() { ch[st..en.min(ch.len()).max(st)].iter().collect() } else { String::new() };
                        trim(&part, trim_mode)
                    })
                    .collect()
            }
        };
        if typed {
            for (i, c) in cols.iter().enumerate() {
                if c["type"].as_str().unwrap_or("text") == "text" {
                    continue;
                }
                match convert(c, &out[i]) {
                    Some(v) => out[i] = v,
                    None => {
                        type_errors += 1;
                        let name = c["name"].as_str().unwrap_or("").to_string();
                        samples.entry(name).or_insert_with(|| json!(out[i]));
                        out[i] = String::new();
                    }
                }
            }
        }
        body.push(out);
        raws.push(match use_ {
            Line::Text(s) => s,
            Line::Bytes(b) => decode(enc, &b).0,
        });
        rows += 1;
        if rows >= limit {
            break;
        }
    }
    let stat = json!({
        "lines": lines_n, "rows": rows, "skipped_blank": sk_blank, "skipped_head": sk_head, "skipped_tail": 0,
        "skipped_junk": sk_junk, "short_rows": short, "broken_cells": broken, "width": width, "unit": unit,
        "encoding": l["encoding"], "mode": mode, "fields_max": fields_max, "types": types,
        "type_errors": type_errors, "type_samples": samples,
    });
    let Value::Object(stat) = stat else { return Err(Pass) };
    Ok(Read { headers, body, raws, stat })
}

// ==== 受け口 ================================================================

/// request.get_json(force=True) or {}（辞書でない真の値は Python が落ちる）。
fn body(ask: &Ask) -> R<Map<String, Value>> {
    match writer::body_json(ask, true)? {
        Some(Value::Object(m)) => Ok(m),
        Some(v) if pyish::truthy(&v) => Err(Pass),
        _ => Ok(Map::new()),
    }
}

/// 画面から来た読取マスタ（normalize_text_layout(d.get('layout') or {})）と、読むファイル（resolve_text_path）。
fn layout_and_path(core: &Core, d: &Map<String, Value>) -> R<(Value, String, Map<String, Value>)> {
    let raw = match d.get("layout") {
        Some(Value::Object(m)) => m.clone(),
        Some(v) if pyish::truthy(v) => return Err(Pass),
        _ => Map::new(),
    };
    let l = config::normalize_layout(&raw)?;
    let path = pyish::strip(&match d.get("path").filter(|v| pyish::truthy(v)) {
        Some(v) => pyish::py_str(v),
        None => pyish::text_or_empty(l.get("sample_path")),
    })
    .to_string();
    let c = config::read(core)?;
    Ok((l, path, c))
}

fn resolve_text(core: &Core, c: &Map<String, Value>, raw: &str) -> R<String> {
    let folder = crate::naming::text_or(c.get("text_folder"), config::TEXT_FOLDER_DEFAULT);
    Ok(core.bases().ok_or(Pass)?.resolve_in(raw, Some(&folder)))
}

/// 下読みで読む大きさの上限。行は 100 行までしか使わないので、大きなファイルは頭だけを読む。
const HEAD_BYTES: u64 = 64 << 20;

/// 下読みに使うファイルの中身と、ファイルの大きさ。読めなければ、その理由の文。
fn file_bytes(path: &str) -> Result<(Vec<u8>, u64), String> {
    use std::io::Read;
    let Some(size) = std::fs::metadata(path).ok().filter(|m| m.is_file()).map(|m| m.len()) else {
        return Err(format!("ファイルがありません: {path}"));
    };
    let mut out = Vec::new();
    let read = std::fs::File::open(path).and_then(|f| f.take(HEAD_BYTES).read_to_end(&mut out));
    read.map(|_| (out, size)).map_err(|e| format!("ファイルを読めませんでした: {path}（{}）", crate::publish::busy_reason(Some(&e))))
}

/// POST /api/text-preview … 下読み（生の行と、切り出した結果を並べる）。
pub(crate) fn post_preview(core: &Core, ask: &Ask, _: &[String]) -> Reply {
    answer_preview(core, ask).unwrap_or_else(|_| Reply::pass())
}

fn answer_preview(core: &Core, ask: &Ask) -> R<Reply> {
    let d = body(ask)?;
    let (l, raw, c) = layout_and_path(core, &d)?;
    if raw.is_empty() {
        return Ok(Reply::json(400, &json!({"ok": false, "error": "下読みするファイルを選んでください"})));
    }
    let lines = match d.get("lines").filter(|v| pyish::truthy(v)) {
        None => 12,
        Some(v) => pyish::int_opt(v).ok().flatten().ok_or(Pass)?,
    };
    let path = resolve_text(core, &c, &raw)?;
    if let Err(why) = crate::fence::check(&path) {
        return Ok(Reply::json(400, &json!({"ok": false, "error": why})));
    }
    let mut out = preview_text(&l, &path, lines)?;
    out["width"] = json!(masters::layout_width(&l));
    Ok(Reply::json(if out["ok"] == json!(true) { 200 } else { 400 }, &out))
}

/// navi_text.preview_text（下読み。生の行と、切り出した結果を並べる。読めなければ ok: false と error）。l は整えた読取マスタ。
pub(crate) fn preview_text(l: &Value, path: &str, lines: i64) -> R<Value> {
    let mut out = json!({"ok": false, "path": path, "headers": [], "rows": [], "raw": [], "stat": {},
                         "overlaps": masters::layout_overlaps(l), "gaps": masters::layout_gaps(l), "notes": []});
    let fail = |mut out: Value, msg: String| {
        out["error"] = json!(msg);
        Ok(out)
    };
    // 名前は保存のための決まりで、切り方とは関係が無い（作りかけでも下読みできる）
    let mut named = l.clone();
    if named["name"].as_str().unwrap_or("").is_empty() {
        named["name"] = json!("下読み");
    }
    let bad = masters::validate_layout(&named);
    if !bad.is_empty() {
        return fail(out, bad.join("／"));
    }
    let (bytes, size) = match file_bytes(path) {
        Ok(x) => x,
        Err(e) => return fail(out, e),
    };
    let limit = lines.clamp(1, 100) as usize;
    let r = read_rows(&bytes, l, limit)?;
    let width = masters::layout_width(l);
    let mode = r.stat["mode"].as_str().unwrap_or("").to_string();
    let n = |k: &str| r.stat[k].as_u64().unwrap_or(0);
    let mut notes: Vec<String> = Vec::new();
    if n("skipped_junk") > 0 {
        notes.push(format!("読めない記号だけの行（ファイルの終わりの印など）{}行は、データにせず外しました", n("skipped_junk")));
    }
    if n("short_rows") > 0 {
        if mode == "delimited" {
            notes.push(format!(
                "{}行は項目が{}個に足りず、足りない列は空になりました（区切りか囲み文字が合っていない可能性があります）",
                n("short_rows"),
                width
            ));
        } else {
            notes.push(format!(
                "{}行が取り決めより短く、足りない列は空になりました（この取り決めは{}{}必要です）",
                n("short_rows"),
                width,
                if r.stat["unit"] == json!("byte") { "バイト" } else { "文字" }
            ));
        }
    }
    if n("broken_cells") > 0 {
        notes.push(format!(
            "{}か所で、切れ目が文字の途中に来ました。位置の数え方（文字／バイト）か、開始位置が合っていない可能性があります",
            n("broken_cells")
        ));
    }
    if n("type_errors") > 0 {
        let ex: Vec<String> = r.stat["type_samples"]
            .as_object()
            .map(|m| m.iter().take(3).map(|(k, v)| format!("{k}「{}」", v.as_str().unwrap_or(""))).collect())
            .unwrap_or_default();
        notes.push(format!(
            "{}か所が、決めた型に読めませんでした（空にしています）: {}。型や書式・小数桁、または開始位置を確かめてください",
            n("type_errors"),
            ex.join("、")
        ));
    }
    let overlaps = masters::layout_overlaps(l);
    if !overlaps.is_empty() {
        let ps: Vec<String> =
            overlaps.iter().take(3).map(|p| format!("{}↔{}", p[0].as_str().unwrap_or(""), p[1].as_str().unwrap_or(""))).collect();
        notes.push(format!("重なっている列があります: {}", ps.join("、")));
    }
    out["ok"] = json!(true);
    out["headers"] = Value::Array(r.headers);
    out["rows"] = json!(r.body);
    out["raw"] = json!(r.raws);
    out["stat"] = Value::Object(r.stat);
    out["size"] = json!(size);
    out["types"] = Value::Array(columns(l).iter().map(|c| c["type"].clone()).collect());
    if mode == "delimited" {
        if let Some(first) = out["raw"].as_array().and_then(|a| a.first()).and_then(Value::as_str) {
            out["fields"] = json!(Splitter::new(l)?.split(first));
        }
    }
    out["notes"] = json!(notes);
    Ok(out)
}

const SNIFF_DELIMITERS: [&str; 4] = ["tab", "comma", "semicolon", "pipe"];
const SNIFF_LINES: usize = 30;

/// POST /api/text-sniff … 区切りの見当付け（見本のファイルから、区切りと列を出す）。
pub(crate) fn post_sniff(core: &Core, ask: &Ask, _: &[String]) -> Reply {
    answer_sniff(core, ask).unwrap_or_else(|_| Reply::pass())
}

fn answer_sniff(core: &Core, ask: &Ask) -> R<Reply> {
    let d = body(ask)?;
    let (l0, raw, c) = layout_and_path(core, &d)?;
    if raw.is_empty() {
        return Ok(Reply::json(400, &json!({"ok": false, "error": "見本のファイルを選んでください"})));
    }
    let path = resolve_text(core, &c, &raw)?;
    if let Err(why) = crate::fence::check(&path) {
        return Ok(Reply::json(400, &json!({"ok": false, "error": why})));
    }
    // normalize_layout(dict(layout, mode='delimited'))
    let mut m = l0.as_object().cloned().ok_or(Pass)?;
    m.insert("mode".into(), json!("delimited"));
    let l = config::normalize_layout(&m)?;
    let enc = enc_of(l["encoding"].as_str().unwrap_or("")).ok_or(Pass)?;
    let bytes = match delimiter_problem(&l).map_or_else(|| file_bytes(&path), Err) {
        Ok((b, _)) => b,
        Err(e) => return Ok(Reply::json(400, &json!({"ok": false, "error": e}))),
    };
    let skip_head = int(&l, "skip_head").max(0) as usize;
    let given = matches!(l["delimiter"].as_str(), Some("custom" | "regex")) && !l["delimiter_text"].as_str().unwrap_or("").is_empty();
    // 読むのは、利用者が決めた区切り（無ければ整えた既定）で1件ずつ
    let sp0 = Splitter::new(&l)?;
    let (s, _) = decode(enc, &bytes);
    let mut recs: Vec<String> = records(text_lines(&s), &sp0).into_iter().take(SNIFF_LINES + skip_head).map(|(r, _)| r).collect();
    recs = recs.into_iter().skip(skip_head).filter(|r| !pyish::strip(r).is_empty()).collect();
    if recs.is_empty() {
        return Ok(Reply::json(
            400,
            &json!({"ok": false, "error": "中身のある行が見つかりませんでした（文字コードと、先頭を読み飛ばす行数を確かめてください）"}),
        ));
    }
    let chosen: Value = if given {
        l.clone()
    } else {
        let mut best: Option<((usize, usize), Value)> = None;
        for dlm in SNIFF_DELIMITERS {
            let mut cand = l.clone();
            cand["delimiter"] = json!(dlm);
            cand["collapse"] = json!(false);
            let sp = Splitter::new(&cand)?;
            let counts: Vec<usize> = recs.iter().map(|r| sp.split(r).len()).collect();
            // いちばん多い数（同じ回数の数が 2 つ以上あれば、小さい方）
            let times = |x: usize| counts.iter().filter(|&&c| c == x).count();
            let top = counts.iter().copied().max_by_key(|&c| (times(c), std::cmp::Reverse(c))).unwrap_or(0);
            let most = times(top);
            if top < 2 {
                continue;
            }
            let score = (most, top); // 割合は件数が同じなので回数で比べる
            if best.as_ref().is_none_or(|(b, _)| score > *b) {
                best = Some((score, cand));
            }
        }
        match best {
            Some(((most, _), cand)) if most * 10 >= recs.len() * 8 => cand,
            _ => {
                let mut cand = l.clone();
                cand["delimiter"] = json!("space");
                cand["collapse"] = json!(true);
                cand["quote"] = json!("none");
                cand
            }
        }
    };
    let sp = Splitter::new(&chosen)?;
    let first = sp.split(&recs[0]);
    let second = if recs.len() > 1 { sp.split(&recs[1]) } else { vec![] };
    let head = l["header_row"] == json!(true);
    let mut names: Vec<String> = first
        .iter()
        .enumerate()
        .map(|(i, x)| {
            let t = pyish::strip(x);
            if head && !t.is_empty() {
                t.to_string()
            } else {
                format!("列{}", i + 1)
            }
        })
        .collect();
    let sample = if head { &second } else { &first };
    let mut seen: Vec<(String, usize)> = Vec::new();
    for n in names.iter_mut() {
        let k = match seen.iter_mut().find(|(x, _)| x == n) {
            Some(e) => {
                e.1 += 1;
                e.1
            }
            None => {
                seen.push((n.clone(), 1));
                1
            }
        };
        if k > 1 {
            *n = format!("{n}_{k}");
        }
    }
    let mut cols: Vec<Value> = names
        .iter()
        .enumerate()
        .map(|(i, n)| json!({"name": n, "field": i + 1, "sample": pyish::head(sample.get(i).map(String::as_str).unwrap_or(""), 60)}))
        .collect();
    cols.truncate(4096);
    core.log(&format!(
        "TEXT_SNIFF path={path} delimiter={} collapse={} 列={} 見た件={} 見出し={}",
        chosen["delimiter"].as_str().unwrap_or(""),
        if chosen["collapse"] == json!(true) { "True" } else { "False" },
        cols.len(),
        recs.len(),
        if head { "True" } else { "False" }
    ));
    Ok(Reply::json(
        200,
        &json!({"ok": true, "delimiter": chosen["delimiter"], "delimiter_text": chosen["delimiter_text"], "collapse": chosen["collapse"],
                "quote": chosen["quote"], "columns": cols, "records": recs.len(), "label": masters::delimiter_label(&chosen)}),
    ))
}

/// 見出しと本体（行は字の並び）。
pub(crate) type Table = (Vec<String>, Vec<Vec<String>>);

/// navi_text.read_text_rows の見出しと本体（結合の材料に使う）。Err(Ok(文)) は Python の ValueError の文、Err(Err(Pass)) は決めない。
pub(crate) fn text_rows(path: &str, l: &Value, limit: usize) -> Result<Table, R<String>> {
    if columns(l).is_empty() {
        return Err(Ok("読取マスタに列がありません".into()));
    }
    if let Some(e) = delimiter_problem(l) {
        return Err(Ok(e));
    }
    let (bytes, _) = file_bytes(path).map_err(Ok)?;
    let r = read_rows(&bytes, l, limit).map_err(Err)?;
    Ok((r.headers.iter().map(pyish::py_str).collect(), r.body))
}

/// text_rows の、最後まで読む版（read_text_rows の limit=None。結合の実行の材料）。
pub(crate) fn text_rows_all(path: &str, l: &Value) -> Result<Table, R<String>> {
    let full = read_all(path, l)?;
    Ok((full.headers, full.body))
}

/// 全件を読んだ結果（navi_text.read_text_rows の見出し・本体・読んだ数の内訳）。手元の対象の実行（localrun）が中間 CSV にする。
pub(crate) struct Full {
    pub headers: Vec<String>,
    pub body: Vec<Vec<String>>,
    pub stat: Map<String, Value>,
}

/// 読取マスタで、テキスト 1 本を最後まで読む（大きさの上限なし。プレビューと違い、実行は丸ごと読む）。
/// Err(Ok(文)) は Python の ValueError の文、Err(Err(Pass)) は決められない形。ファイルが読めないときは Err(Ok(文)) に OS の文を入れる。
pub(crate) fn read_all(path: &str, l: &Value) -> Result<Full, R<String>> {
    if columns(l).is_empty() {
        return Err(Ok("読取マスタに列がありません".into()));
    }
    if let Some(e) = delimiter_problem(l) {
        return Err(Ok(e));
    }
    let bytes = std::fs::read(path).map_err(|e| Ok(format!("テキストファイルを読めません: {}", crate::publish::busy_reason(Some(&e)))))?;
    let r = read_rows(&bytes, l, usize::MAX).map_err(Err)?;
    Ok(Full { headers: r.headers.iter().map(pyish::py_str).collect(), body: r.body, stat: r.stat })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cp932_like_cpython() {
        assert_eq!(decode(Enc::Cp932, b"\x82\xa0A\x80\xa0\xb1\xfd").0, "あA\u{80}\u{f8f0}ｱ\u{f8f1}");
        // 読めない先頭のバイトは1バイトだけ置き換え、次のバイトから読み直す
        assert_eq!(decode(Enc::Cp932, b"\x81\x20x"), ("\u{fffd} x".to_string(), true));
        assert_eq!(decode(Enc::Cp932, b"a\x82"), ("a\u{fffd}".to_string(), true));
    }

    #[test]
    fn lines_like_python_files() {
        assert_eq!(text_lines("a\r\nb\rc\n\nd"), vec!["a", "b", "c", "", "d"]);
        assert_eq!(text_lines("a\n"), vec!["a"]);
        assert_eq!(byte_lines(b"a\r\rb\rc\r\n\n"), vec![b"a\r\rb\rc".to_vec(), b"".to_vec()]);
    }

    #[test]
    fn numbers_like_python() {
        let n = |s: &str, sc: usize, i: bool| to_number(s, sc, i);
        assert_eq!(n(" 0012345 ", 2, false).as_deref(), Some("123.45"));
        assert_eq!(n("123-", 0, true).as_deref(), Some("-123"));
        assert_eq!(n("1,234", 0, true).as_deref(), Some("1234"));
        assert_eq!(n("0012.50", 0, false).as_deref(), Some("12.50"));
        assert_eq!(n(".5", 0, false).as_deref(), Some("0.5"));
        assert_eq!(n("5", 3, false).as_deref(), Some("0.005"));
        assert_eq!(n("abc", 0, false), None);
        assert_eq!(n("1e5", 0, false).as_deref(), Some("1e5"));
        assert_eq!(n("-1.5E-3", 0, false).as_deref(), Some("-1.5E-3"));
        assert_eq!(n("１２", 0, true).as_deref(), Some("12"));
        assert_eq!(n("－５", 0, true), None);
        assert_eq!(n("１，２３４．５", 0, false), None);
        assert_eq!(n("１2.５", 0, false).as_deref(), Some("12.5"));
        for bad in ["A", "nan", "inf", "1_000", "--5", "²", "e5", ".e5", "1e", "1e5.5"] {
            assert_eq!(n(bad, 0, false), None, "{bad}");
        }
        assert_eq!(n("", 0, true).as_deref(), Some(""));
    }

    #[test]
    fn quoted_split() {
        let sp = Splitter { regex: None, sep: vec![','], quote: Some('"'), collapse: false };
        assert_eq!(sp.split(r#"a,"b,""c""",x"y",d"#), vec!["a", "b,\"c\"", "x\"y\"", "d"]);
        assert!(sp.scan("a,\"open").1);
    }

    #[test]
    fn regex_split_like_re() {
        let sp = |text: &str, collapse: bool| Splitter { regex: regex_of(text).ok(), sep: vec![], quote: None, collapse };
        assert_eq!(sp(r"\s+", false).split("a  b\u{3000}c "), vec!["a", "b", "c", ""]);
        assert_eq!(sp(r"\s+", true).split(" a  b "), vec!["a", "b"]);
        assert_eq!(sp(r"(;)|,", false).split("a;b,c"), vec!["a", ";", "b", "", "c"]);
        assert!(regex_problem(r"\s*").is_some_and(|m| m.contains("空の文字にも当たります")));
        assert!(regex_problem("(").is_some_and(|m| m.contains("読めません")));
        assert!(regex_problem(r"\s+").is_none());
    }
}
