//! 文字から日付・日時・時刻を読む処理（lib/navi_mconv.py の parse_datetime_text・_parse_with_format と、to_date・to_datetime・to_time の文の分）。
//! Date.FromText・DateTime.FromText・Time.FromText と、Date.From などへ文を渡したとき。
//!
//! Python の正規表現（先頭固定の一致・先頭からの探索・後戻り）を、同じ答えになる手順に書き直した。文は NFKC に直して前後の空白を除く。
//! 次は Python と同じにできないので Unsupported: 全角でない他の字種の数字（\d が合う）・「10月1日」（今年を使う）。

use super::convert::data_format_error;
use super::datefmt::{next_token, options, py_truthy, DATE_CULTURES};
use super::value::{force, EvalErr, Value, R};
use crate::pychar;
use chrono::{NaiveDate, NaiveDateTime, NaiveTime};
use std::collections::HashMap;
use unicode_normalization::UnicodeNormalization;

#[derive(Clone, Copy, PartialEq)]
pub enum Want {
    Date,
    DateTime,
    Time,
}

fn what(w: Want) -> &'static str {
    match w {
        Want::Date => "日付",
        Want::DateTime => "日時",
        Want::Time => "時刻",
    }
}

fn unsupported<T>() -> R<T> {
    Err(EvalErr::Unsupported)
}

fn is_ws(c: char) -> bool {
    pychar::isspace(c)
}

fn is_d(c: char) -> bool {
    c.is_ascii_digit()
}

/// 位置 i から続く ASCII の数字の数。
fn run(cs: &[char], i: usize) -> usize {
    cs.get(i..).map_or(0, |s| s.iter().take_while(|c| is_d(**c)).count())
}

fn skip_ws(cs: &[char], mut i: usize) -> usize {
    while i < cs.len() && is_ws(cs[i]) {
        i += 1;
    }
    i
}

fn at(cs: &[char], i: usize) -> Option<char> {
    cs.get(i).copied()
}

fn is_sep(c: Option<char>) -> bool {
    matches!(c, Some('/' | '-' | '.'))
}

fn num(cs: &[char], i: usize, n: usize) -> u32 {
    cs[i..i + n].iter().fold(0u32, |a, c| a * 10 + c.to_digit(10).unwrap_or(0))
}

/// 1〜2 桁の数字の並び（後ろの文字が数字なら、後戻りしても合わない）。(値, 桁数)
fn d12(cs: &[char], i: usize) -> Option<(u32, usize)> {
    let r = run(cs, i);
    (1..=2).contains(&r).then(|| (num(cs, i, r), r))
}

enum Date {
    Found(NaiveDate, usize),
    None,
    Invalid,
}

fn ymd(y: u32, m: u32, d: u32, end: usize) -> Date {
    match NaiveDate::from_ymd_opt(y as i32, m, d) {
        Some(x) if (1..=9999).contains(&y) => Date::Found(x, end),
        _ => Date::Invalid,
    }
}

fn is_latin(c: char) -> bool {
    c.is_ascii_alphabetic() || ('\u{c0}'..='\u{ff}').contains(&c)
}

/// 月の名前 → 月（Python の _MONTH_WORDS。同じ名前は後から入れた方）。
fn month_words() -> HashMap<String, u32> {
    let mut m = HashMap::new();
    for c in &DATE_CULTURES {
        for (i, w) in c.months.iter().enumerate() {
            m.insert(w.to_lowercase(), i as u32 + 1);
        }
        for (i, w) in c.months_abbr.iter().enumerate() {
            m.insert(w.to_lowercase().trim_end_matches('.').to_string(), i as u32 + 1);
        }
    }
    m
}

fn letters(cs: &[char], i: usize) -> usize {
    cs.get(i..).map_or(0, |s| s.iter().take_while(|c| is_latin(**c)).count())
}

/// 先頭の日付の部分（_parse_date_part）。order は文化圏の並び（'y' 年が先・'m' 月が先・'d' 日が先）。
fn date_part(cs: &[char], order: char) -> R<Date> {
    // 年が先
    if run(cs, 0) >= 4 {
        // ^(\d{4})[/\-.](\d{1,2})[/\-.](\d{1,2})
        if is_sep(at(cs, 4)) {
            let r = run(cs, 5);
            if (1..=2).contains(&r) && is_sep(at(cs, 5 + r)) {
                let dr = run(cs, 6 + r).min(2);
                if dr >= 1 {
                    return Ok(ymd(num(cs, 0, 4), num(cs, 5, r), num(cs, 6 + r, dr), 6 + r + dr));
                }
            }
        }
        // ^(\d{4})年\s*(\d{1,2})月\s*(\d{1,2})日
        if at(cs, 4) == Some('年') {
            let i = skip_ws(cs, 5);
            if let Some((mo, r)) = d12(cs, i) {
                if at(cs, i + r) == Some('月') {
                    let j = skip_ws(cs, i + r + 1);
                    if let Some((d, dr)) = d12(cs, j) {
                        if at(cs, j + dr) == Some('日') {
                            return Ok(ymd(num(cs, 0, 4), mo, d, j + dr + 1));
                        }
                    }
                }
            }
        }
    }
    // ^(\d{4})(\d{2})(\d{2})(?=$|[T\s])
    if run(cs, 0) == 8 && matches!(at(cs, 8), None | Some('T')) || run(cs, 0) == 8 && at(cs, 8).is_some_and(is_ws) {
        return Ok(ymd(num(cs, 0, 4), num(cs, 4, 2), num(cs, 6, 2), 8));
    }
    // 年が後ろ ^(\d{1,2})[/\-.](\d{1,2})[/\-.](\d{4})
    if let Some((a, ra)) = d12(cs, 0) {
        if is_sep(at(cs, ra)) {
            if let Some((b, rb)) = d12(cs, ra + 1) {
                let k = ra + 1 + rb;
                if is_sep(at(cs, k)) && run(cs, k + 1) >= 4 {
                    let y = num(cs, k + 1, 4);
                    let (mo, d) = if order == 'm' { (a, b) } else { (b, a) };
                    return Ok(ymd(y, mo, d, k + 5));
                }
            }
        }
    }
    // 年と月だけ
    if run(cs, 0) >= 4 {
        if at(cs, 4) == Some('年') {
            let i = skip_ws(cs, 5);
            if let Some((mo, r)) = d12(cs, i) {
                if at(cs, i + r) == Some('月') {
                    let j = skip_ws(cs, i + r + 1);
                    if !(j < cs.len() && is_d(cs[j])) {
                        return Ok(ymd(num(cs, 0, 4), mo, 1, i + r + 1));
                    }
                }
            }
        }
        if is_sep(at(cs, 4)) {
            if let Some((mo, r)) = d12(cs, 5) {
                if at(cs, 5 + r).is_none_or(is_ws) {
                    return Ok(ymd(num(cs, 0, 4), mo, 1, 5 + r));
                }
            }
        }
    }
    // 2 桁の年（年が先の文化圏だけ）
    if order == 'y' && run(cs, 0) >= 2 && is_sep(at(cs, 2)) {
        if let Some((mo, r)) = d12(cs, 3) {
            if is_sep(at(cs, 3 + r)) {
                if let Some((d, dr)) = d12(cs, 4 + r) {
                    let end = 4 + r + dr;
                    if matches!(at(cs, end), None | Some('T')) || at(cs, end).is_some_and(is_ws) {
                        let yy = num(cs, 0, 2);
                        return Ok(ymd(if yy <= 29 { 2000 + yy } else { 1900 + yy }, mo, d, end));
                    }
                }
            }
        }
    }
    // 月と日だけ（10月1日）は今年を使う
    if let Some((_, r)) = d12(cs, 0) {
        if at(cs, r) == Some('月') {
            let j = skip_ws(cs, r + 1);
            if let Some((_, dr)) = d12(cs, j) {
                if at(cs, j + dr) == Some('日') {
                    return unsupported();
                }
            }
        }
    }
    let words = month_words();
    // ^(\d{1,2})\.?\s+([A-Za-zÀ-ÿ]+)\.?\s+(\d{4})
    if let Some((d, r)) = d12(cs, 0) {
        let mut i = r;
        if at(cs, i) == Some('.') {
            i += 1;
        }
        let j = skip_ws(cs, i);
        if j > i {
            let n = letters(cs, j);
            if n > 0 {
                let mut k = j + n;
                if at(cs, k) == Some('.') {
                    k += 1;
                }
                let l = skip_ws(cs, k);
                if l > k && run(cs, l) >= 4 {
                    let w: String = cs[j..j + n].iter().collect::<String>().to_lowercase();
                    if let Some(mo) = words.get(&w) {
                        return Ok(ymd(num(cs, l, 4), *mo, d, l + 4));
                    }
                }
            }
        }
    }
    // ^([A-Za-zÀ-ÿ]+)\.?\s+(\d{1,2}),?\s+(\d{4})
    let n = letters(cs, 0);
    if n > 0 {
        let mut i = n;
        if at(cs, i) == Some('.') {
            i += 1;
        }
        let j = skip_ws(cs, i);
        if j > i {
            if let Some((d, dr)) = d12(cs, j) {
                let mut k = j + dr;
                if at(cs, k) == Some(',') {
                    k += 1;
                }
                let l = skip_ws(cs, k);
                if l > k && run(cs, l) >= 4 {
                    let w: String = cs[..n].iter().collect::<String>().to_lowercase();
                    if let Some(mo) = words.get(&w) {
                        return Ok(ymd(num(cs, l, 4), *mo, d, l + 4));
                    }
                }
            }
        }
    }
    Ok(Date::None)
}

enum Tm {
    Found(NaiveTime),
    None,
    Invalid,
}

/// 午前・午後・AM・PM（接尾は a.m.・p.m. も）。(語, 長さ)
fn ampm(cs: &[char], i: usize, suffix: bool) -> Option<(String, usize)> {
    let mut words = vec!["午前", "午後", "AM", "PM", "am", "pm"];
    if suffix {
        words.extend(["a.m.", "p.m."]);
    }
    words.into_iter().find_map(|w| {
        let n = w.chars().count();
        (cs.len() >= i + n && cs[i..i + n].iter().copied().eq(w.chars())).then(|| (w.to_string(), n))
    })
}

/// 位置 p から時刻の本体（`(AM|PM)?\s*(\d{1,2})[:時](\d{1,2})(?:…)?\s*(AM|PM)?`）。
fn time_at(cs: &[char], p: usize) -> Option<Tm> {
    let mut i = p;
    let mut g1 = None;
    if let Some((w, n)) = ampm(cs, i, false) {
        g1 = Some(w);
        i += n;
    }
    i = skip_ws(cs, i);
    let (h, hr) = d12(cs, i)?;
    i += hr;
    if !matches!(at(cs, i), Some(':' | '時')) {
        return None;
    }
    i += 1;
    let mr = run(cs, i).min(2);
    if mr == 0 {
        return None;
    }
    let mi = num(cs, i, mr);
    i += mr;
    let (mut se, mut frac) = (0u32, String::new());
    if matches!(at(cs, i), Some(':' | '分')) && run(cs, i + 1) >= 1 {
        let sr = run(cs, i + 1).min(2);
        se = num(cs, i + 1, sr);
        i += 1 + sr;
        if at(cs, i) == Some('秒') {
            i += 1;
        }
        if matches!(at(cs, i), Some('.' | ',')) && run(cs, i + 1) >= 1 {
            let fr = run(cs, i + 1).min(7);
            frac = cs[i + 1..i + 1 + fr].iter().collect();
            i += 1 + fr;
        }
    }
    i = skip_ws(cs, i);
    let g6 = ampm(cs, i, true).map(|(w, _)| w);
    let ap = g1.or(g6);
    let mut h = h;
    if let Some(a) = ap {
        let pm = a.to_lowercase().starts_with('p') || a == "午後";
        if pm && h < 12 {
            h += 12;
        }
        if !pm && h == 12 {
            h = 0;
        }
    }
    let us: u32 = format!("{frac}000000")[..6].parse().unwrap_or(0);
    Some(match NaiveTime::from_hms_micro_opt(h, mi, se, us) {
        Some(t) => Tm::Found(t),
        None => Tm::Invalid,
    })
}

/// _parse_time_part: 文の中の最初の時刻（`(?:^|[T\s])` のあとから）。
fn time_part(cs: &[char]) -> Tm {
    for i in 0..cs.len() {
        if i == 0 {
            if let Some(t) = time_at(cs, 0) {
                return t;
            }
        }
        if cs[i] == 'T' || is_ws(cs[i]) {
            if let Some(t) = time_at(cs, i + 1) {
                return t;
            }
        }
    }
    if cs.is_empty() {
        if let Some(t) = time_at(cs, 0) {
            return t;
        }
    }
    Tm::None
}

fn order_of(cult: &Value) -> char {
    match super::conv::culture_index(cult) {
        0 => 'y',
        1 => 'm',
        _ => 'd',
    }
}

/// 数字の字種を確かめる（ASCII 以外の十進数字が残れば、\d の扱いが違うので回す）。
fn check_digits(cs: &[char]) -> R<()> {
    if cs.iter().any(|c| !c.is_ascii() && pychar::isdecimal(*c)) {
        return unsupported();
    }
    Ok(())
}

/// parse_datetime_text。読めなければ None。
pub(super) fn parse(text: &str, cult: &Value, want: Want) -> R<Option<Value>> {
    let norm: String = text.nfkc().collect();
    let cs: Vec<char> = norm.trim_matches(is_ws).chars().collect();
    if cs.is_empty() {
        return Ok(None);
    }
    check_digits(&cs)?;
    let (d, end) = match date_part(&cs, order_of(cult))? {
        Date::Invalid => return Ok(None),
        Date::Found(d, e) => (Some(d), e),
        Date::None => (None, 0),
    };
    if want == Want::Time {
        return Ok(match time_part(&cs) {
            Tm::Found(t) => Some(Value::Time(t)),
            Tm::None | Tm::Invalid => None,
        });
    }
    let Some(d) = d else { return Ok(None) };
    if want == Want::Date {
        return Ok(Some(Value::Date(d)));
    }
    let rest = &cs[end..];
    let t = if rest.iter().all(|c| is_ws(*c)) {
        NaiveTime::default()
    } else {
        match time_part(rest) {
            Tm::Found(t) => t,
            Tm::None => NaiveTime::default(),
            Tm::Invalid => return Ok(None),
        }
    };
    Ok(Some(Value::DateTime(NaiveDateTime::new(d, t))))
}

/// to_date・to_datetime・to_time の文: 読めなければ「…に変換できませんでした」。
pub(super) fn convert(text: &str, cult: &Value, want: Want) -> R<Value> {
    match parse(text, cult, want)? {
        Some(v) => Ok(v),
        None => data_format_error(format!("「{text}」を{}に変換できませんでした。", what(want)), text),
    }
}

/// 書式の指定（[Format="yyyyMMdd"]）で読む: 書式の字の並びを数字の並びに直して全体一致。
enum Piece {
    Lit(Vec<char>),
    Digits(usize, usize, &'static str),
}

fn matches_at(ps: &[Piece], pi: usize, cs: &[char], pos: usize, caps: &mut Vec<(usize, usize)>) -> bool {
    let Some(p) = ps.get(pi) else { return pos == cs.len() };
    match p {
        Piece::Lit(l) => cs.len() >= pos + l.len() && cs[pos..pos + l.len()] == l[..] && matches_at(ps, pi + 1, cs, pos + l.len(), caps),
        Piece::Digits(lo, hi, _) => {
            let r = run(cs, pos);
            for n in (*lo..=(*hi).min(r)).rev() {
                caps.push((pos, n));
                if matches_at(ps, pi + 1, cs, pos + n, caps) {
                    return true;
                }
                caps.pop();
            }
            false
        }
    }
}

fn with_format(text: &str, fmt: &str, want: Want) -> R<Value> {
    let fcs: Vec<char> = fmt.chars().collect();
    let mut ps: Vec<Piece> = Vec::new();
    let mut i = 0;
    while i < fcs.len() {
        let n = next_token(&fcs, i);
        let tok: String = fcs[i..i + n].iter().collect();
        i += n;
        match tok.as_str() {
            "yyyy" => ps.push(Piece::Digits(4, 4, "y")),
            "yy" => ps.push(Piece::Digits(2, 2, "yy")),
            "MM" => ps.push(Piece::Digits(2, 2, "MM")),
            "dd" => ps.push(Piece::Digits(2, 2, "dd")),
            "HH" => ps.push(Piece::Digits(2, 2, "HH")),
            "hh" => ps.push(Piece::Digits(2, 2, "hh")),
            "mm" => ps.push(Piece::Digits(2, 2, "mm")),
            "ss" => ps.push(Piece::Digits(2, 2, "ss")),
            "M" => ps.push(Piece::Digits(1, 2, "MM")),
            "d" => ps.push(Piece::Digits(1, 2, "dd")),
            "H" => ps.push(Piece::Digits(1, 2, "HH")),
            "h" => ps.push(Piece::Digits(1, 2, "hh")),
            "m" => ps.push(Piece::Digits(1, 2, "mm")),
            "s" => ps.push(Piece::Digits(1, 2, "ss")),
            t if t.starts_with('\'') || t.starts_with('"') => {
                let cs: Vec<char> = t.chars().collect();
                let inner = if cs.len() >= 2 { cs[1..cs.len() - 1].to_vec() } else { vec![] };
                ps.push(Piece::Lit(inner));
            }
            t => ps.push(Piece::Lit(t.chars().collect())),
        }
    }
    let cs: Vec<char> = text.trim_matches(is_ws).chars().collect();
    check_digits(&cs)?;
    let mut caps = Vec::new();
    if !matches_at(&ps, 0, &cs, 0, &mut caps) {
        return data_format_error(format!("「{text}」は書式「{fmt}」に合いません。"), text);
    }
    let mut got: HashMap<&str, u32> = [("y", 1900), ("MM", 1), ("dd", 1), ("HH", 0), ("mm", 0), ("ss", 0)].into_iter().collect();
    let digit_pieces = ps.iter().filter_map(|p| if let Piece::Digits(_, _, g) = p { Some(*g) } else { None });
    for (g, (st, n)) in digit_pieces.zip(caps.iter()) {
        let v = num(&cs, *st, *n);
        match g {
            "yy" => {
                got.insert("y", if v <= 29 { 2000 + v } else { 1900 + v });
            }
            "hh" => {
                got.insert("HH", v);
            }
            other => {
                got.insert(other, v);
            }
        }
    }
    let dt = NaiveDate::from_ymd_opt(got["y"] as i32, got["MM"], got["dd"])
        .filter(|_| (1..=9999).contains(&got["y"]))
        .and_then(|d| d.and_hms_opt(got["HH"], got["mm"], got["ss"]));
    match dt {
        Some(x) if want == Want::Date => Ok(Value::Date(x.date())),
        Some(x) => Ok(Value::DateTime(x)),
        None => data_format_error(format!("「{text}」は日付として正しくありません。"), text),
    }
}

/// Date.FromText・DateTime.FromText: 引数は文化圏の名前か [Format = …, Culture = …]。
pub(super) fn from_text(text: &str, cult: &Value, want: Want) -> R<Value> {
    let cv = force(cult)?;
    let (f, c2) = options(&cv)?;
    let is_rec = matches!(cv, Value::Record(_));
    if is_rec && py_truthy(&f)? {
        return match &f {
            Value::Text(s) => with_format(text, s, want),
            _ => unsupported(),
        };
    }
    convert(text, &if is_rec { c2 } else { cv }, want)
}
