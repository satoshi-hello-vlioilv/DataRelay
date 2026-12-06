//! XML を読む最小の部品（Python の xml.etree.ElementTree と同じ木になる形だけ）。
//!
//! 名前は名前空間つきの「{URI}名前」にする（ElementTree と同じ）。文字の参照・組み込みの 5 つの実体・CDATA・コメントを読む。
//! ElementTree が誤りにする形はもちろん、同じ答えか言い切れない形（DOCTYPE・UTF-8 以外の文字コード・非 ASCII の名前・未知の実体）も
//! Unsupported にして Python へ回す。

use super::value::{EvalErr, R};

fn unsupported<T>() -> R<T> {
    Err(EvalErr::Unsupported)
}

/// 属性（名前は名前空間つき。名前空間の宣言〈xmlns〉は含めない）。
pub(super) type Attrs = Vec<(String, String)>;

/// 要素。text は最初の子要素より前の文字（ElementTree の .text）。
#[derive(Debug, Default)]
pub(super) struct El {
    pub name: String,
    pub attrs: Attrs,
    pub text: String,
    pub children: Vec<El>,
    text_open: bool,
}

impl El {
    pub(super) fn get(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }

    /// 直下の最初の子（ElementTree の find(tag)）。
    pub(super) fn child(&self, name: &str) -> Option<&El> {
        self.children.iter().find(|c| c.name == name)
    }

    /// 自分を含め、文書の順（子より先に親。ElementTree の iter()）に辿る。
    pub(super) fn descendants<'a>(&'a self, out: &mut Vec<&'a El>) {
        out.push(self);
        for c in &self.children {
            c.descendants(out);
        }
    }
}

pub(super) enum Ev {
    Start(String, Attrs),
    End,
    Text(String),
}

pub(super) struct Reader<'a> {
    s: &'a str,
    pos: usize,
    /// 開いている要素の、名前空間の宣言の数と、閉じ方の照合用の名前
    stack: Vec<(String, usize)>,
    ns: Vec<(String, String)>,
    pending_end: bool,
    seen_root: bool,
    finished: bool,
}

const XML_NS: &str = "http://www.w3.org/XML/1998/namespace";
const MAX_DEPTH: usize = 400;

/// XML の Char（0x9・0xA・0xD・0x20 以上の、文字として使える範囲）。
fn is_char(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r' | '\u{20}'..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..='\u{10ffff}')
}

fn is_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r')
}

fn is_name_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_'
}

fn is_name_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.')
}

impl<'a> Reader<'a> {
    pub(super) fn new(bytes: &'a [u8]) -> R<Reader<'a>> {
        // UTF-16 の印（BOM や「<」の次の 0）は読まない。UTF-8 の BOM は読み飛ばす（expat と同じ）
        let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
        if bytes.starts_with(b"\xff\xfe") || bytes.starts_with(b"\xfe\xff") || bytes.first() == Some(&0) || bytes.get(1) == Some(&0) {
            return unsupported();
        }
        let s = std::str::from_utf8(bytes).map_err(|_| EvalErr::Unsupported)?;
        let mut r = Reader { s, pos: 0, stack: Vec::new(), ns: Vec::new(), pending_end: false, seen_root: false, finished: false };
        r.declaration()?;
        Ok(r)
    }

    fn b(&self) -> &'a [u8] {
        self.s.as_bytes()
    }

    fn peek(&self, lit: &str) -> bool {
        self.b()[self.pos..].starts_with(lit.as_bytes())
    }

    fn skip_space(&mut self) {
        while self.pos < self.b().len() && is_space(self.b()[self.pos]) {
            self.pos += 1;
        }
    }

    /// 先頭の `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>`。UTF-8 以外の指定や 1.1 は Unsupported。
    fn declaration(&mut self) -> R<()> {
        if !self.peek("<?xml") || self.b().get(5).is_none_or(|&c| !is_space(c)) {
            return Ok(());
        }
        let end = self.s[self.pos..].find("?>").ok_or(EvalErr::Unsupported)? + self.pos;
        let body = &self.s[self.pos + 5..end];
        self.pos = end + 2;
        let mut rest = body;
        let mut first = true;
        let mut got_encoding = false;
        loop {
            let t = rest.trim_start_matches([' ', '\t', '\r', '\n']);
            if t.is_empty() {
                break;
            }
            let eq = t.find('=').ok_or(EvalErr::Unsupported)?;
            let key = t[..eq].trim_matches([' ', '\t', '\r', '\n']);
            let after = t[eq + 1..].trim_start_matches([' ', '\t', '\r', '\n']);
            let q = after.chars().next().filter(|c| *c == '"' || *c == '\'').ok_or(EvalErr::Unsupported)?;
            let close = after[1..].find(q).ok_or(EvalErr::Unsupported)?;
            let val = &after[1..1 + close];
            match (key, first) {
                ("version", true) if val == "1.0" => {}
                ("encoding", false) if !got_encoding && val.eq_ignore_ascii_case("utf-8") => got_encoding = true,
                ("standalone", false) if matches!(val, "yes" | "no") => {}
                _ => return unsupported(),
            }
            first = false;
            rest = &after[1 + close + 1..];
        }
        if first {
            return unsupported();
        }
        Ok(())
    }

    fn bump_checked(&mut self, text: &str) -> R<()> {
        if !text.chars().all(is_char) {
            return unsupported();
        }
        Ok(())
    }

    fn name(&mut self) -> R<&'a str> {
        let b = self.b();
        let start = self.pos;
        if start >= b.len() || !is_name_start(b[start]) {
            return unsupported();
        }
        let mut i = start + 1;
        while i < b.len() && (is_name_char(b[i]) || b[i] == b':') {
            i += 1;
        }
        self.pos = i;
        let n = &self.s[start..i];
        // 「:」は前置きと名前の間に 1 つだけ
        if n.matches(':').count() > 1 || n.starts_with(':') || n.ends_with(':') {
            return unsupported();
        }
        if let Some((p, l)) = n.split_once(':') {
            if !is_name_start(l.as_bytes()[0]) || !is_name_start(p.as_bytes()[0]) {
                return unsupported();
            }
        }
        Ok(n)
    }

    /// 実体・文字の参照を読み、& の次から ; までを進める。
    fn reference(&mut self) -> R<char> {
        // self.pos は「&」の位置
        let rest = &self.s[self.pos + 1..];
        let semi = rest.find(';').ok_or(EvalErr::Unsupported)?;
        let body = &rest[..semi];
        let c = match body {
            "lt" => '<',
            "gt" => '>',
            "amp" => '&',
            "quot" => '"',
            "apos" => '\'',
            _ => {
                let n = if let Some(h) = body.strip_prefix("#x") {
                    if h.is_empty() || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
                        return unsupported();
                    }
                    u32::from_str_radix(h, 16).map_err(|_| EvalErr::Unsupported)?
                } else if let Some(d) = body.strip_prefix('#') {
                    if d.is_empty() || !d.bytes().all(|b| b.is_ascii_digit()) {
                        return unsupported();
                    }
                    d.parse::<u32>().map_err(|_| EvalErr::Unsupported)?
                } else {
                    return unsupported(); // 未知の実体
                };
                char::from_u32(n).filter(|c| is_char(*c)).ok_or(EvalErr::Unsupported)?
            }
        };
        self.pos += 1 + semi + 1;
        Ok(c)
    }

    fn attr_value(&mut self) -> R<String> {
        let q = *self.b().get(self.pos).ok_or(EvalErr::Unsupported)?;
        if q != b'"' && q != b'\'' {
            return unsupported();
        }
        self.pos += 1;
        let mut out = String::new();
        loop {
            let b = *self.b().get(self.pos).ok_or(EvalErr::Unsupported)?;
            if b == q {
                self.pos += 1;
                return Ok(out);
            }
            match b {
                b'<' => return unsupported(),
                b'&' => out.push(self.reference()?),
                b'\r' => {
                    // 改行の正規化（\r\n と \r は \n）のあと、属性では \n が空白になる
                    self.pos += if self.b().get(self.pos + 1) == Some(&b'\n') { 2 } else { 1 };
                    out.push(' ');
                }
                b'\t' | b'\n' => {
                    self.pos += 1;
                    out.push(' ');
                }
                _ => {
                    let c = self.s[self.pos..].chars().next().ok_or(EvalErr::Unsupported)?;
                    if !is_char(c) {
                        return unsupported();
                    }
                    out.push(c);
                    self.pos += c.len_utf8();
                }
            }
        }
    }

    fn lookup(&self, prefix: &str) -> R<String> {
        if prefix == "xml" {
            return Ok(XML_NS.to_string());
        }
        self.ns.iter().rev().find(|(p, _)| p == prefix).map(|(_, u)| u.clone()).ok_or(EvalErr::Unsupported)
    }

    /// 開始タグ（「<」の次から）。
    fn start_tag(&mut self) -> R<Ev> {
        let raw = self.name()?;
        let mut raw_attrs: Vec<(&str, String)> = Vec::new();
        let self_closing;
        loop {
            let had_space = self.b().get(self.pos).is_some_and(|&c| is_space(c));
            self.skip_space();
            match self.b().get(self.pos) {
                Some(b'>') => {
                    self.pos += 1;
                    self_closing = false;
                    break;
                }
                Some(b'/') if self.b().get(self.pos + 1) == Some(&b'>') => {
                    self.pos += 2;
                    self_closing = true;
                    break;
                }
                Some(_) if had_space => {
                    let n = self.name()?;
                    self.skip_space();
                    if self.b().get(self.pos) != Some(&b'=') {
                        return unsupported();
                    }
                    self.pos += 1;
                    self.skip_space();
                    let v = self.attr_value()?;
                    if raw_attrs.iter().any(|(k, _)| *k == n) {
                        return unsupported(); // 属性の重なり
                    }
                    raw_attrs.push((n, v));
                }
                _ => return unsupported(),
            }
        }
        // 名前空間の宣言を先に取り込む
        let mark = self.ns.len();
        let mut rest: Vec<(&str, String)> = Vec::new();
        for (n, v) in raw_attrs {
            if n == "xmlns" {
                self.ns.push((String::new(), v));
            } else if let Some(p) = n.strip_prefix("xmlns:") {
                if p == "xmlns" || p == "xml" || v.is_empty() {
                    return unsupported();
                }
                self.ns.push((p.to_string(), v));
            } else {
                rest.push((n, v));
            }
        }
        let expanded = match raw.split_once(':') {
            Some((p, l)) => {
                if p == "xmlns" {
                    return unsupported();
                }
                format!("{{{}}}{}", self.lookup(p)?, l)
            }
            None => match self.ns.iter().rev().find(|(p, _)| p.is_empty()) {
                Some((_, u)) if !u.is_empty() => format!("{{{u}}}{raw}"),
                _ => raw.to_string(),
            },
        };
        let mut attrs: Attrs = Vec::new();
        for (n, v) in rest {
            let name = match n.split_once(':') {
                Some((p, l)) => format!("{{{}}}{}", self.lookup(p)?, l),
                None => n.to_string(),
            };
            if attrs.iter().any(|(k, _)| *k == name) {
                return unsupported();
            }
            attrs.push((name, v));
        }
        if self.stack.len() >= MAX_DEPTH {
            return unsupported();
        }
        self.stack.push((raw.to_string(), mark));
        self.pending_end = self_closing;
        Ok(Ev::Start(expanded, attrs))
    }

    fn end_tag(&mut self) -> R<Ev> {
        // 「</」の次から
        let n = self.name()?;
        self.skip_space();
        if self.b().get(self.pos) != Some(&b'>') {
            return unsupported();
        }
        self.pos += 1;
        self.close_top(Some(n))
    }

    fn close_top(&mut self, name: Option<&str>) -> R<Ev> {
        let (open, mark) = self.stack.pop().ok_or(EvalErr::Unsupported)?;
        if name.is_some_and(|n| n != open) {
            return unsupported();
        }
        self.ns.truncate(mark);
        if self.stack.is_empty() {
            self.seen_root = true;
        }
        Ok(Ev::End)
    }

    fn comment(&mut self) -> R<()> {
        // 「<!--」の位置
        let rest = &self.s[self.pos + 4..];
        let end = rest.find("--").ok_or(EvalErr::Unsupported)?;
        if !rest[end..].starts_with("-->") {
            return unsupported(); // 中に「--」
        }
        self.bump_checked(&rest[..end])?;
        self.pos += 4 + end + 3;
        Ok(())
    }

    fn pi(&mut self) -> R<()> {
        let rest = &self.s[self.pos + 2..];
        let end = rest.find("?>").ok_or(EvalErr::Unsupported)?;
        let body = &rest[..end];
        let target: &str = body.split([' ', '\t', '\r', '\n']).next().unwrap_or("");
        if target.is_empty()
            || !is_name_start(target.as_bytes()[0])
            || !target.bytes().all(is_name_char)
            || target.eq_ignore_ascii_case("xml")
        {
            return unsupported();
        }
        self.bump_checked(body)?;
        self.pos += 2 + end + 2;
        Ok(())
    }

    /// 次の出来事。文書の終わりまで進めたら、その後ろ（コメント・空白だけであること）も確かめて None。
    pub(super) fn next(&mut self) -> R<Option<Ev>> {
        if self.pending_end {
            self.pending_end = false;
            return self.close_top(None).map(Some);
        }
        if self.finished {
            return Ok(None);
        }
        loop {
            if self.stack.is_empty() {
                // 根の前後: 空白・コメント・処理命令だけ
                self.skip_space();
                if self.pos >= self.b().len() {
                    if !self.seen_root {
                        return unsupported();
                    }
                    self.finished = true;
                    return Ok(None);
                }
                if self.peek("<!--") {
                    self.comment()?;
                } else if self.peek("<?") {
                    self.pi()?;
                } else if self.peek("<") && !self.seen_root && self.b().get(self.pos + 1).is_some_and(|&c| is_name_start(c)) {
                    self.pos += 1;
                    return self.start_tag().map(Some);
                } else {
                    return unsupported(); // DOCTYPE・根の後ろの要素や文字
                }
                continue;
            }
            let b = self.b();
            if self.pos >= b.len() {
                return unsupported(); // 閉じていない
            }
            if b[self.pos] == b'<' {
                if self.peek("</") {
                    self.pos += 2;
                    return self.end_tag().map(Some);
                } else if self.peek("<!--") {
                    self.comment()?;
                } else if self.peek("<![CDATA[") {
                    let rest = &self.s[self.pos + 9..];
                    let end = rest.find("]]>").ok_or(EvalErr::Unsupported)?;
                    let text = rest[..end].replace("\r\n", "\n").replace('\r', "\n");
                    self.bump_checked(&text)?;
                    self.pos += 9 + end + 3;
                    return Ok(Some(Ev::Text(text)));
                } else if self.peek("<?") {
                    self.pi()?;
                } else if self.peek("<!") {
                    return unsupported();
                } else {
                    self.pos += 1;
                    return self.start_tag().map(Some);
                }
                continue;
            }
            // 文字（次の「<」まで）
            let mut out = String::new();
            while self.pos < b.len() && b[self.pos] != b'<' {
                match b[self.pos] {
                    b'&' => out.push(self.reference()?),
                    b'\r' => {
                        self.pos += if b.get(self.pos + 1) == Some(&b'\n') { 2 } else { 1 };
                        out.push('\n');
                    }
                    b']' if self.peek("]]>") => return unsupported(),
                    _ => {
                        let c = self.s[self.pos..].chars().next().ok_or(EvalErr::Unsupported)?;
                        if !is_char(c) {
                            return unsupported();
                        }
                        out.push(c);
                        self.pos += c.len_utf8();
                    }
                }
            }
            return Ok(Some(Ev::Text(out)));
        }
    }
}

/// 開始の出来事を受けて、その要素の終わりまでを木にする（ElementTree の木と同じ。text は最初の子より前だけ）。
pub(super) fn read_element(r: &mut Reader, name: String, attrs: Attrs) -> R<El> {
    let mut stack: Vec<El> = vec![El { name, attrs, text_open: true, ..El::default() }];
    loop {
        match r.next()? {
            None => return unsupported(),
            Some(Ev::Start(name, attrs)) => {
                if let Some(top) = stack.last_mut() {
                    top.text_open = false;
                }
                stack.push(El { name, attrs, text_open: true, ..El::default() });
            }
            Some(Ev::Text(t)) => {
                if let Some(top) = stack.last_mut() {
                    if top.text_open {
                        top.text.push_str(&t);
                    }
                }
            }
            Some(Ev::End) => {
                let done = stack.pop().ok_or(EvalErr::Unsupported)?;
                match stack.last_mut() {
                    Some(parent) => parent.children.push(done),
                    None => return Ok(done),
                }
            }
        }
    }
}

/// 文書全体を木にする（ElementTree.fromstring）。
pub(super) fn parse(bytes: &[u8]) -> R<El> {
    let mut r = Reader::new(bytes)?;
    let root = match r.next()? {
        Some(Ev::Start(n, a)) => read_element(&mut r, n, a)?,
        _ => return unsupported(),
    };
    // 根の後ろも確かめる（ElementTree は文書の終わりまで読む）
    while r.next()?.is_some() {}
    Ok(root)
}
