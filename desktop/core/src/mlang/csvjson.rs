//! M の Csv.Document・Json.Document（lib/navi_msource.py）。バイナリ（またはそのままの文字）を、表・値にして返す。
//!
//! CSV の区切りは、CPython の csv.reader（Modules/_csv.c の状態遷移。方言は既定の excel）と同じ字にする。
//! 下読みの行数の上限（Host.row_cap）は、評価の外側の文脈（Host）を移す段で足す（いまの Rust の評価には Host が無い）。
//!
//! Python と同じに決められない場合は Unsupported（Python へ回す）: 区切りが文字でない・csv が受けない区切り・NUL を含む文・1 つの欄が 131072 字を超える（csv.Error）、
//! JSON が崩れている（Python の誤りの文は位置つきなので）・NaN や Infinity・18 桁を超える整数・深すぎる入れ子・lone surrogate。

use super::binary::decode;
use super::library::Reg;
use super::ops::type_name;
use super::parse::MType;
use super::record::names;
use super::value::{force, merr, EvalErr, MRecord, MTable, Value, R};

fn unsupported<T>() -> R<T> {
    Err(EvalErr::Unsupported)
}

/// csv.field_size_limit() の既定。
const FIELD_LIMIT: usize = 131_072;

/// StringIO(text, newline='') の行（\n・\r・\r\n で分け、終わりの印は残す）。
fn lines_keepends(text: &str) -> Vec<&str> {
    let b = text.as_bytes();
    let (mut out, mut start, mut i) = (Vec::new(), 0, 0);
    while i < b.len() {
        match b[i] {
            b'\n' => {
                out.push(&text[start..=i]);
                start = i + 1;
            }
            b'\r' => {
                let end = if b.get(i + 1) == Some(&b'\n') { i + 1 } else { i };
                out.push(&text[start..=end]);
                i = end;
                start = end + 1;
            }
            _ => {}
        }
        i += 1;
    }
    if start < b.len() {
        out.push(&text[start..]);
    }
    out
}

#[derive(Clone, Copy, PartialEq)]
enum St {
    StartRecord,
    StartField,
    InField,
    InQuotedField,
    QuoteInQuotedField,
    EatCrnl,
}

/// csv.reader(StringIO(text, newline=''), delimiter=delim)（方言は excel: 引用符 "・二重化・厳密でない）。
fn csv_rows(text: &str, delim: char) -> R<Vec<Vec<String>>> {
    let (mut rows, mut fields, mut field, mut st) = (Vec::new(), Vec::<String>::new(), String::new(), St::StartRecord);
    // None は行の終わり（CPython の EOL）
    let feed = |c: Option<char>, fields: &mut Vec<String>, field: &mut String, st: &mut St| -> R<()> {
        let nl = matches!(c, Some('\n') | Some('\r'));
        let save = |fields: &mut Vec<String>, field: &mut String| fields.push(std::mem::take(field));
        let add = |field: &mut String, c: char| -> R<()> {
            if field.chars().count() >= FIELD_LIMIT {
                return unsupported(); // csv.Error: field larger than field limit
            }
            field.push(c);
            Ok(())
        };
        if *st == St::StartRecord {
            if c.is_none() {
                return Ok(()); // 空の行 → []
            }
            if nl {
                *st = St::EatCrnl;
                return Ok(());
            }
            *st = St::StartField;
        }
        match *st {
            St::StartField => {
                if nl || c.is_none() {
                    save(fields, field);
                    *st = if c.is_none() { St::StartRecord } else { St::EatCrnl };
                } else if c == Some('"') {
                    *st = St::InQuotedField;
                } else if c == Some(delim) {
                    save(fields, field);
                } else if let Some(c) = c {
                    add(field, c)?;
                    *st = St::InField;
                }
            }
            St::InField => {
                if nl || c.is_none() {
                    save(fields, field);
                    *st = if c.is_none() { St::StartRecord } else { St::EatCrnl };
                } else if c == Some(delim) {
                    save(fields, field);
                    *st = St::StartField;
                } else if let Some(c) = c {
                    add(field, c)?;
                }
            }
            St::InQuotedField => match c {
                None => {}
                Some('"') => *st = St::QuoteInQuotedField,
                Some(c) => add(field, c)?,
            },
            St::QuoteInQuotedField => {
                if c == Some('"') {
                    add(field, '"')?;
                    *st = St::InQuotedField;
                } else if c == Some(delim) {
                    save(fields, field);
                    *st = St::StartField;
                } else if nl || c.is_none() {
                    save(fields, field);
                    *st = if c.is_none() { St::StartRecord } else { St::EatCrnl };
                } else if let Some(c) = c {
                    add(field, c)?; // 厳密でない: 引用符のあとの字は欄に足して、引用符の無い欄の続きにする
                    *st = St::InField;
                }
            }
            St::EatCrnl => {
                if nl {
                } else if c.is_none() {
                    *st = St::StartRecord;
                } else {
                    return unsupported(); // csv.Error: new-line character seen in unquoted field（行を分ける決まり上は起きない）
                }
            }
            St::StartRecord => {}
        }
        Ok(())
    };
    for line in lines_keepends(text) {
        for c in line.chars() {
            feed(Some(c), &mut fields, &mut field, &mut st)?;
        }
        feed(None, &mut fields, &mut field, &mut st)?;
        if st == St::StartRecord {
            rows.push(std::mem::take(&mut fields));
        }
    }
    // 入力の終わり: 引用符の中で終わった欄・読みかけの欄は、そこまでを欄にして1行にする
    if st != St::StartRecord && (!field.is_empty() || st == St::InQuotedField) {
        fields.push(std::mem::take(&mut field));
        rows.push(fields);
    }
    Ok(rows)
}

/// int(x)（数・真偽だけ。文字や型違いは Python が別の決まりで読む・落ちるので Unsupported）。
fn int_of(v: &Value) -> R<i128> {
    match v {
        Value::Int(i) => Ok(*i),
        Value::Float(f) if f.is_finite() => Ok(f.trunc() as i128),
        Value::Bool(b) => Ok(i128::from(*b)),
        _ => unsupported(),
    }
}

fn csv_document(a: &[Value]) -> R<Value> {
    let src = force(&a[0])?;
    let opts = force(&a[1])?;
    let mut enc = force(&a[4])?;
    let mut delim = force(&a[2])?;
    let cols;
    let mut quote = 1i128;
    if let Value::Record(r) = &opts {
        let get = |n: &str, d: Value| -> R<Value> { r.position(n).map_or(Ok(d), |i| force(&r.vals[i])) };
        delim = get("Delimiter", delim)?;
        cols = get("Columns", Value::Null)?;
        enc = get("Encoding", enc)?;
        quote = match get("QuoteStyle", Value::Null)? {
            Value::Null => 1,
            q => int_of(&q)?,
        };
    } else {
        cols = opts;
    }
    let delim = match &delim {
        Value::Null => ",".to_string(),
        Value::Text(s) if s.is_empty() => ",".to_string(),
        Value::Text(s) => s.clone(),
        _ => return unsupported(), // str(delim) は Python の repr
    };
    let text = match &src {
        Value::Text(s) => s.clone(),
        Value::Binary(b) => decode(&b.data()?, &enc)?,
        other => return merr(format!("Csv.Document にはファイルの中身か文字を渡します（{} が渡されました）。", type_name(other))),
    };
    if text.contains('\0') {
        return unsupported(); // NUL の読み方は Python の版による
    }
    let mut chars = delim.chars();
    let single = match (chars.next(), chars.next()) {
        (Some(c), None) => Some(c),
        _ => None,
    };
    let mut rows: Vec<Vec<String>> = match single {
        Some(c) if quote == 1 => {
            if matches!(c, '"' | '\r' | '\n') {
                return unsupported(); // csv が受けない区切り
            }
            csv_rows(&text, c)?
        }
        _ => crate::applog::splitlines(&text).into_iter().map(|l| l.split(delim.as_str()).map(String::from).collect()).collect(),
    };
    // 下読み: 上限の行で止める（Python は読みながら止めるので、その先の行の誤りは出ない）
    let cap = super::host::row_cap();
    if cap > 0 && rows.len() >= cap {
        rows.truncate(cap);
        super::host::note(format!("下読みのため、各ファイルの先頭 {cap} 行だけを読んでいます（実行ではすべて読みます）。"));
    }
    while rows.last().is_some_and(Vec::is_empty) {
        rows.pop();
    }
    let col_names: Vec<String> = match &cols {
        Value::List(_) => names(&cols)?,
        Value::Null => (1..=rows.iter().map(Vec::len).max().unwrap_or(0)).map(|i| format!("Column{i}")).collect(),
        other => {
            let n = int_of(other)?;
            if n > 100_000 {
                return unsupported();
            }
            (1..=n.max(0)).map(|i| format!("Column{i}")).collect()
        }
    };
    let n = col_names.len();
    let rows: Vec<Vec<Value>> = rows
        .into_iter()
        .map(|r| {
            let mut row: Vec<Value> = r.into_iter().take(n).map(Value::Text).collect();
            row.resize(n, Value::Null);
            row
        })
        .collect();
    Ok(Value::Table(std::rc::Rc::new(MTable::new(col_names, rows, Some(vec![Some(MType::new("text")); n]))?)))
}

// ==== JSON ================================================================

struct Json<'a> {
    s: &'a [u8],
    i: usize,
}

const MAX_DEPTH: usize = 150;

impl Json<'_> {
    fn ws(&mut self) {
        while matches!(self.s.get(self.i), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.i += 1;
        }
    }

    fn lit(&mut self, word: &str) -> R<()> {
        if self.s[self.i..].starts_with(word.as_bytes()) {
            self.i += word.len();
            Ok(())
        } else {
            unsupported()
        }
    }

    fn value(&mut self, depth: usize) -> R<Value> {
        if depth > MAX_DEPTH {
            return unsupported();
        }
        self.ws();
        match self.s.get(self.i) {
            Some(b'"') => Ok(Value::Text(self.string()?)),
            Some(b'{') => {
                self.i += 1;
                let mut pairs: Vec<(String, Value)> = Vec::new();
                self.ws();
                if self.s.get(self.i) == Some(&b'}') {
                    self.i += 1;
                    return Ok(Value::Record(MRecord::of(pairs)));
                }
                loop {
                    self.ws();
                    if self.s.get(self.i) != Some(&b'"') {
                        return unsupported();
                    }
                    let k = self.string()?;
                    self.ws();
                    if self.s.get(self.i) != Some(&b':') {
                        return unsupported();
                    }
                    self.i += 1;
                    let v = self.value(depth + 1)?;
                    pairs.push((k, v));
                    self.ws();
                    match self.s.get(self.i) {
                        Some(b',') => self.i += 1,
                        Some(b'}') => {
                            self.i += 1;
                            return Ok(Value::Record(MRecord::of(pairs)));
                        }
                        _ => return unsupported(),
                    }
                }
            }
            Some(b'[') => {
                self.i += 1;
                let mut items = Vec::new();
                self.ws();
                if self.s.get(self.i) == Some(&b']') {
                    self.i += 1;
                    return Ok(Value::List(items));
                }
                loop {
                    items.push(self.value(depth + 1)?);
                    self.ws();
                    match self.s.get(self.i) {
                        Some(b',') => self.i += 1,
                        Some(b']') => {
                            self.i += 1;
                            return Ok(Value::List(items));
                        }
                        _ => return unsupported(),
                    }
                }
            }
            Some(b't') => self.lit("true").map(|_| Value::Bool(true)),
            Some(b'f') => self.lit("false").map(|_| Value::Bool(false)),
            Some(b'n') => self.lit("null").map(|_| Value::Null),
            Some(b'-' | b'0'..=b'9') => self.number(),
            _ => unsupported(), // 崩れた形・NaN・Infinity
        }
    }

    fn digits(&mut self) -> usize {
        let start = self.i;
        while self.s.get(self.i).is_some_and(u8::is_ascii_digit) {
            self.i += 1;
        }
        self.i - start
    }

    fn number(&mut self) -> R<Value> {
        let start = self.i;
        if self.s[self.i] == b'-' {
            self.i += 1;
        }
        match self.s.get(self.i) {
            Some(b'0') => self.i += 1,
            Some(b'1'..=b'9') => {
                self.digits();
            }
            _ => return unsupported(),
        }
        let int_end = self.i;
        let mut float = false;
        if self.s.get(self.i) == Some(&b'.') {
            self.i += 1;
            if self.digits() == 0 {
                return unsupported();
            }
            float = true;
        }
        if matches!(self.s.get(self.i), Some(b'e' | b'E')) {
            self.i += 1;
            if matches!(self.s.get(self.i), Some(b'+' | b'-')) {
                self.i += 1;
            }
            if self.digits() == 0 {
                return unsupported();
            }
            float = true;
        }
        let text = std::str::from_utf8(&self.s[start..self.i]).map_err(|_| EvalErr::Unsupported)?;
        if float {
            return text.parse::<f64>().map(Value::Float).map_err(|_| EvalErr::Unsupported);
        }
        if int_end - start > 18 {
            return unsupported(); // 桁の多い整数は Python が正確に持つ
        }
        text.parse::<i128>().map(Value::Int).map_err(|_| EvalErr::Unsupported)
    }

    fn hex4(&mut self) -> R<u32> {
        let h = self.s.get(self.i..self.i + 4).ok_or(EvalErr::Unsupported)?;
        let h = std::str::from_utf8(h).map_err(|_| EvalErr::Unsupported)?;
        if !h.bytes().all(|b| b.is_ascii_hexdigit()) {
            return unsupported();
        }
        self.i += 4;
        u32::from_str_radix(h, 16).map_err(|_| EvalErr::Unsupported)
    }

    fn string(&mut self) -> R<String> {
        self.i += 1; // 開きの "
        let mut out = String::new();
        loop {
            let b = *self.s.get(self.i).ok_or(EvalErr::Unsupported)?;
            match b {
                b'"' => {
                    self.i += 1;
                    return Ok(out);
                }
                b'\\' => {
                    self.i += 1;
                    let e = *self.s.get(self.i).ok_or(EvalErr::Unsupported)?;
                    self.i += 1;
                    match e {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{8}'),
                        b'f' => out.push('\u{c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let u = self.hex4()?;
                            let c = if (0xd800..0xdc00).contains(&u) {
                                // 上位サロゲートは、続く \uXXXX（下位）と組にする（組にならなければ lone surrogate）
                                if self.s.get(self.i..self.i + 2) != Some(b"\\u") {
                                    return unsupported();
                                }
                                self.i += 2;
                                let lo = self.hex4()?;
                                if !(0xdc00..0xe000).contains(&lo) {
                                    return unsupported();
                                }
                                char::from_u32(0x10000 + ((u - 0xd800) << 10) + (lo - 0xdc00))
                            } else {
                                char::from_u32(u) // 下位サロゲートだけは None（lone surrogate）
                            };
                            out.push(c.ok_or(EvalErr::Unsupported)?);
                        }
                        _ => return unsupported(),
                    }
                }
                0..=0x1f => return unsupported(), // 欄の中の制御文字（Python は strict で誤り）
                _ => {
                    // UTF-8 の1字ぶんをそのまま
                    let len = match b {
                        0..=0x7f => 1,
                        0xc0..=0xdf => 2,
                        0xe0..=0xef => 3,
                        _ => 4,
                    };
                    let chunk = self.s.get(self.i..self.i + len).ok_or(EvalErr::Unsupported)?;
                    out.push_str(std::str::from_utf8(chunk).map_err(|_| EvalErr::Unsupported)?);
                    self.i += len;
                }
            }
        }
    }
}

fn json_document(a: &[Value]) -> R<Value> {
    let src = force(&a[0])?;
    let text = match &src {
        Value::Text(s) => s.clone(),
        Value::Binary(b) => decode(&b.data()?, &force(&a[1])?)?,
        _ => return unsupported(), // .data() が無くて Python が落ちる
    };
    let mut p = Json { s: text.as_bytes(), i: 0 };
    let v = p.value(0)?;
    p.ws();
    if p.i != text.len() {
        return unsupported(); // Extra data
    }
    Ok(v)
}

pub(super) fn register(r: &mut Reg) {
    r.add(&["Csv.Document"], 1, 5, csv_document);
    r.add(&["Json.Document"], 1, 2, json_document);
}
