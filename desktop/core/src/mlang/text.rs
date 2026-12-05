//! M の標準の関数のうち、文字（Text.*。lib/navi_mlib.py の「文字」の節）の、Rust へ移した物（段 6 の第 3 回）。
//!
//! Python の str と同じに、文字は Unicode の1字（コードポイント）で数える。Python の例外は「関数名: 理由」の誤りになるので同じ文を返し、
//! 理由に Python の言い回し（repr など）が入って同じにできない物は Unsupported（Python へ回す）にする。
//! 比べ方（comparer）が関数の物・文化圏を使う物（Text.From・Text.Format）はまだ移していない。

use super::library::{py_err, py_int, txt, Reg};
use super::list::ignore_case;
use super::ops::type_name;
use super::value::{force, merr, EvalErr, Value, R};
use crate::casefold::casefold;
use crate::pychar;
use std::collections::BTreeSet;

/// 1回の関数で作る値の大きさの上限（navi_mlib.M_MAX_CHARS）。
const MAX_CHARS: i128 = 100_000_000;

fn chars(s: &str) -> Vec<char> {
    s.chars().collect()
}

fn text(v: Vec<char>) -> Value {
    Value::Text(v.into_iter().collect())
}

fn texts(v: Vec<String>) -> Value {
    Value::List(v.into_iter().map(Value::Text).collect())
}

/// Python の t[a:b]（負の数は後ろから数える。範囲の外は切り詰める）。
pub(super) fn pslice<T: Clone>(cs: &[T], a: Option<i128>, b: Option<i128>) -> Vec<T> {
    let len = cs.len() as i128;
    let fix = |i: i128| if i < 0 { (len + i).max(0) } else { i.min(len) };
    let (a, b) = (a.map(fix).unwrap_or(0), b.map(fix).unwrap_or(len));
    if a >= b {
        Vec::new()
    } else {
        cs[a as usize..b as usize].to_vec()
    }
}

fn is_word(c: char) -> bool {
    pychar::isalnum(c) || c == '_'
}

/// Python の x or ''（文か、偽の値）。真の文でない値は TypeError になるので Unsupported。
fn text_or_empty(v: &Value) -> R<String> {
    match v {
        Value::Null | Value::Bool(false) | Value::Int(0) => Ok(String::new()),
        Value::Float(f) if *f == 0.0 => Ok(String::new()),
        Value::Text(s) => Ok(s.clone()),
        _ => Err(EvalErr::Unsupported),
    }
}

/// _trim_chars: 切り落とす字（null は空白）。→ None なら空白。
fn trim_set(v: &Value) -> R<Option<BTreeSet<char>>> {
    match v {
        Value::Null => Ok(None),
        Value::Text(s) => Ok(Some(s.chars().collect())),
        Value::List(items) => {
            let mut set = BTreeSet::new();
            for x in items {
                match force(x)? {
                    Value::Text(s) => set.extend(s.chars()),
                    _ => return Err(EvalErr::Unsupported), // ''.join の TypeError
                }
            }
            Ok(Some(set))
        }
        _ => Err(EvalErr::Unsupported),
    }
}

fn strip(s: &str, set: &Option<BTreeSet<char>>, start: bool, end: bool) -> String {
    let f = |c: char| match set {
        None => pychar::isspace(c),
        Some(x) => x.contains(&c),
    };
    let mut r = s;
    if start {
        r = r.trim_start_matches(f);
    }
    if end {
        r = r.trim_end_matches(f);
    }
    r.to_string()
}

/// _char_set の要素: 1字として一致しうる物（文・整数の字）。それ以外の値は、1字と一致しない文字列になる。
pub(super) fn char_set(v: &Value) -> R<BTreeSet<char>> {
    match v {
        Value::Text(s) => Ok(s.chars().collect()),
        Value::List(items) => {
            let mut set = BTreeSet::new();
            for x in items {
                match force(x)? {
                    Value::Text(s) => {
                        let mut it = s.chars();
                        if let (Some(c), None) = (it.next(), it.next()) {
                            set.insert(c);
                        }
                    }
                    Value::Int(i) => {
                        let s = i.to_string();
                        let mut it = s.chars();
                        if let (Some(c), None) = (it.next(), it.next()) {
                            set.insert(c);
                        }
                    }
                    Value::Null | Value::Bool(_) | Value::Float(_) => {} // 'None'・'True'・'1.5' など、1字にならない
                    _ => return Err(EvalErr::Unsupported),
                }
            }
            Ok(set)
        }
        other => merr(format!("この関数 にはリストを渡します（{} が渡されました）。", type_name(other))),
    }
}

fn find_from(a: &[char], b: &[char], start: usize) -> Option<usize> {
    if start > a.len() || b.len() > a.len() {
        return None;
    }
    (start..=a.len() - b.len()).find(|&i| a[i..i + b.len()] == *b)
}

fn rfind(a: &[char], b: &[char]) -> Option<usize> {
    if b.len() > a.len() {
        return None;
    }
    (0..=a.len() - b.len()).rev().find(|&i| a[i..i + b.len()] == *b)
}

fn all_positions(a: &[char], b: &[char]) -> Vec<usize> {
    let mut out = Vec::new();
    let mut i = find_from(a, b, 0);
    while let Some(p) = i {
        out.push(p);
        i = find_from(a, b, p + b.len().max(1));
    }
    out
}

/// occurrence（force(x) or 0 が 1・2 に等しいか）。
pub(super) fn occurrence(v: &Value) -> u8 {
    let n = match v {
        Value::Bool(b) => i128::from(*b),
        Value::Int(i) => *i,
        Value::Float(f) if *f == 1.0 => 1,
        Value::Float(f) if *f == 2.0 => 2,
        _ => 0,
    };
    match n {
        1 => 1,
        2 => 2,
        _ => 0,
    }
}

pub(super) fn opt_pos(p: Option<usize>) -> Value {
    Value::Int(p.map(|i| i as i128).unwrap_or(-1))
}

/// コンマ区切りの数（f'{n:,}'）。
pub(super) fn commas(n: i128) -> String {
    let s = n.abs().to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    if n < 0 {
        format!("-{out}")
    } else {
        out
    }
}

/// _guard_size: 1回の関数で作る値の大きさの上限。
pub(super) fn guard_size(n: i128, limit: i128, fname: &str, unit: &str) -> R<i128> {
    if n > limit {
        return merr(format!("{fname} で作る値が大きすぎます（{}{unit}。{}{unit}まで）。", commas(n), commas(limit)));
    }
    Ok(n)
}

/// _delim_index: 数か {数, RelativePosition.FromEnd}。→ (何番目, 後ろから数えるか)。
fn delim_index(fname: &str, v: &Value) -> R<(i128, bool)> {
    match v {
        Value::Null => Ok((0, false)),
        Value::List(items) => {
            let vals: Vec<Value> = items.iter().map(force).collect::<R<_>>()?;
            let Some(first) = vals.first() else { return py_err(fname, "list index out of range") };
            let from_end = vals.len() > 1 && matches!(&vals[1], Value::Int(1) | Value::Bool(true))
                || matches!(vals.get(1), Some(Value::Float(f)) if *f == 1.0);
            Ok((py_int(fname, first)?, from_end))
        }
        other => Ok((py_int(fname, other)?, false)),
    }
}

/// _find_delim: 区切りの位置（無ければ None）。
fn find_delim(fname: &str, t: &[char], d: &Value, index: &Value) -> R<Option<usize>> {
    let Value::Text(d) = d else { return Err(EvalErr::Unsupported) };
    let (n, from_end) = delim_index(fname, index)?;
    let mut pos = all_positions(t, &chars(d));
    if from_end {
        pos.reverse();
    }
    let len = pos.len() as i128;
    if n < len {
        let i = if n < 0 { len + n } else { n };
        if i < 0 {
            return py_err(fname, "list index out of range");
        }
        Ok(Some(pos[i as usize]))
    } else {
        Ok(None)
    }
}

fn delim_len(d: &Value) -> usize {
    match d {
        Value::Text(s) => s.chars().count(),
        _ => 0,
    }
}

pub(super) fn register(r: &mut Reg) {
    r.add(&["Text.Length"], 1, 1, |a| Ok(txt(&a[0], "Text.Length")?.map(|t| Value::Int(t.chars().count() as i128)).unwrap_or(Value::Null)));
    r.add(&["Text.Upper"], 1, 2, |a| Ok(txt(&a[0], "Text.Upper")?.map(|t| Value::Text(t.to_uppercase())).unwrap_or(Value::Null)));
    r.add(&["Text.Lower"], 1, 2, |a| Ok(txt(&a[0], "Text.Lower")?.map(|t| Value::Text(t.to_lowercase())).unwrap_or(Value::Null)));
    r.add(&["Text.Proper"], 1, 2, |a| {
        let Some(t) = txt(&a[0], "Text.Proper")? else { return Ok(Value::Null) };
        let cs = chars(&t);
        let mut out = String::new();
        let mut i = 0;
        while i < cs.len() {
            if is_word(cs[i]) {
                let mut j = i;
                while j < cs.len() && is_word(cs[j]) {
                    j += 1;
                }
                out.push_str(&cs[i].to_string().to_uppercase());
                out.push_str(&cs[i + 1..j].iter().collect::<String>().to_lowercase());
                i = j;
            } else {
                out.push(cs[i]);
                i += 1;
            }
        }
        Ok(Value::Text(out))
    });
    for (name, start, end) in [("Text.Trim", true, true), ("Text.TrimStart", true, false), ("Text.TrimEnd", false, true)] {
        r.add(&[name], 1, 2, move |a| {
            let Some(t) = txt(&a[0], name)? else { return Ok(Value::Null) };
            Ok(Value::Text(strip(&t, &trim_set(&a[1])?, start, end)))
        });
    }
    r.add(&["Text.Clean"], 1, 1, |a| {
        let Some(t) = txt(&a[0], "Text.Clean")? else { return Ok(Value::Null) };
        Ok(Value::Text(t.chars().filter(|c| !(*c <= '\u{1f}' || ('\u{7f}'..='\u{9f}').contains(c))).collect()))
    });
    // 比べ方（comparer）は、名前に IgnoreCase を含む関数のときだけ、両方の文を casefold で畳んでから比べる（Python の _ci_text）
    let fold = |ci: bool, s: String| if ci { casefold(&s) } else { s };
    r.add(&["Text.Contains"], 2, 3, move |a| {
        let (t, sub) = (txt(&a[0], "Text.Contains")?, txt(&a[1], "Text.Contains")?);
        let Some(t) = t else { return Ok(Value::Null) };
        let ci = ignore_case(&a[2])?;
        match sub {
            Some(s) => Ok(Value::Bool(fold(ci, t).contains(&fold(ci, s)))),
            None => Err(EvalErr::Unsupported), // None in str の TypeError
        }
    });
    r.add(&["Text.StartsWith"], 2, 3, move |a| {
        let (t, sub) = (txt(&a[0], "Text.StartsWith")?, txt(&a[1], "Text.StartsWith")?);
        let Some(t) = t else { return Ok(Value::Null) };
        let ci = ignore_case(&a[2])?;
        match sub {
            Some(s) => Ok(Value::Bool(fold(ci, t).starts_with(&fold(ci, s)))),
            None => Err(EvalErr::Unsupported),
        }
    });
    r.add(&["Text.EndsWith"], 2, 3, move |a| {
        let (t, sub) = (txt(&a[0], "Text.EndsWith")?, txt(&a[1], "Text.EndsWith")?);
        let Some(t) = t else { return Ok(Value::Null) };
        let ci = ignore_case(&a[2])?;
        match sub {
            Some(s) => Ok(Value::Bool(fold(ci, t).ends_with(&fold(ci, s)))),
            None => Err(EvalErr::Unsupported),
        }
    });
    r.add(&["Text.Start"], 2, 2, |a| {
        let Some(t) = txt(&a[0], "Text.Start")? else { return Ok(Value::Null) };
        let n = py_int("Text.Start", &a[1])?;
        Ok(text(pslice(&chars(&t), None, Some(n))))
    });
    r.add(&["Text.End"], 2, 2, |a| {
        let t = txt(&a[0], "Text.End")?;
        let n = py_int("Text.End", &a[1])?;
        let Some(t) = t else { return Ok(Value::Null) };
        Ok(if n == 0 { Value::Text(String::new()) } else { text(pslice(&chars(&t), Some(-n), None)) })
    });
    r.add(&["Text.Middle"], 2, 3, |a| {
        let Some(t) = txt(&a[0], "Text.Middle")? else { return Ok(Value::Null) };
        let cs = chars(&t);
        let s = py_int("Text.Middle", &a[1])?;
        if s > cs.len() as i128 {
            return merr("Text.Middle: 開始位置が文字の長さを超えています。");
        }
        Ok(match &a[2] {
            Value::Null => text(pslice(&cs, Some(s), None)),
            c => text(pslice(&cs, Some(s), Some(s + py_int("Text.Middle", c)?))),
        })
    });
    r.add(&["Text.Range"], 2, 3, |a| {
        let Some(t) = txt(&a[0], "Text.Range")? else { return Ok(Value::Null) };
        let cs = chars(&t);
        let len = cs.len() as i128;
        let s = py_int("Text.Range", &a[1])?;
        let end = match &a[2] {
            Value::Null => None,
            c => Some(s + py_int("Text.Range", c)?),
        };
        if s > len || end.is_some_and(|e| e > len) {
            return merr("Text.Range: 範囲が文字の長さを超えています。");
        }
        Ok(text(pslice(&cs, Some(s), end)))
    });
    r.add(&["Text.At"], 2, 2, |a| {
        let t = txt(&a[0], "Text.At")?;
        let i = py_int("Text.At", &a[1])?;
        let Some(t) = t else { return Ok(Value::Null) };
        let cs = chars(&t);
        if i < 0 || i >= cs.len() as i128 {
            return merr("Text.At: 位置が文字の長さを超えています。");
        }
        Ok(Value::Text(cs[i as usize].to_string()))
    });
    r.add(&["Text.Replace"], 3, 3, |a| {
        let Some(t) = txt(&a[0], "Text.Replace")? else { return Ok(Value::Null) };
        let old = txt(&a[1], "Text.Replace")?;
        match old {
            Some(o) if !o.is_empty() => {
                let new = txt(&a[2], "Text.Replace")?.unwrap_or_default();
                Ok(Value::Text(t.replace(&o, &new)))
            }
            _ => Ok(Value::Text(t)),
        }
    });
    r.add(&["Text.ReplaceRange"], 4, 4, |a| {
        let Some(t) = txt(&a[0], "")? else { return Ok(Value::Null) };
        let (o, c) = (py_int("Text.ReplaceRange", &a[1])?, py_int("Text.ReplaceRange", &a[2])?);
        let cs = chars(&t);
        let mut out = pslice(&cs, None, Some(o));
        out.extend(text_or_empty(&a[3])?.chars());
        out.extend(pslice(&cs, Some(o + c), None));
        Ok(text(out))
    });
    r.add(&["Text.RemoveRange"], 2, 3, |a| {
        let Some(t) = txt(&a[0], "")? else { return Ok(Value::Null) };
        let o = py_int("Text.RemoveRange", &a[1])?;
        let c = if matches!(a[2], Value::Null) { 1 } else { py_int("Text.RemoveRange", &a[2])? };
        let cs = chars(&t);
        let mut out = pslice(&cs, None, Some(o));
        out.extend(pslice(&cs, Some(o + c), None));
        Ok(text(out))
    });
    r.add(&["Text.Insert"], 3, 3, |a| {
        let Some(t) = txt(&a[0], "")? else { return Ok(Value::Null) };
        let o = py_int("Text.Insert", &a[1])?;
        let cs = chars(&t);
        let mut out = pslice(&cs, None, Some(o));
        out.extend(text_or_empty(&a[2])?.chars());
        out.extend(pslice(&cs, Some(o), None));
        Ok(text(out))
    });
    r.add(&["Text.Remove"], 2, 2, |a| {
        let Some(t) = txt(&a[0], "Text.Remove")? else { return Ok(Value::Null) };
        let s = char_set(&a[1])?;
        Ok(Value::Text(t.chars().filter(|c| !s.contains(c)).collect()))
    });
    r.add(&["Text.Select"], 2, 2, |a| {
        let Some(t) = txt(&a[0], "Text.Select")? else { return Ok(Value::Null) };
        let s = char_set(&a[1])?;
        Ok(Value::Text(t.chars().filter(|c| s.contains(c)).collect()))
    });
    r.add(&["Text.Split"], 2, 2, |a| {
        let Some(t) = txt(&a[0], "Text.Split")? else { return Ok(Value::Null) };
        Ok(match txt(&a[1], "")? {
            Some(sep) if !sep.is_empty() => texts(t.split(sep.as_str()).map(String::from).collect()),
            _ => texts(t.chars().map(String::from).collect()),
        })
    });
    r.add(&["Text.SplitAny"], 2, 2, |a| {
        let Some(t) = txt(&a[0], "Text.SplitAny")? else { return Ok(Value::Null) };
        match &a[1] {
            Value::Null | Value::Bool(false) | Value::Int(0) => Ok(texts(vec![t])),
            Value::Float(f) if *f == 0.0 => Ok(texts(vec![t])),
            Value::Text(s) if s.is_empty() => Ok(texts(vec![t])),
            Value::Text(s) => {
                let set: BTreeSet<char> = s.chars().collect();
                Ok(texts(t.split(|c| set.contains(&c)).map(String::from).collect()))
            }
            _ => Err(EvalErr::Unsupported),
        }
    });
    r.add(&["Text.Combine"], 1, 2, |a| {
        let Value::List(items) = &a[0] else {
            return merr(format!("Text.Combine にはリストを渡します（{} が渡されました）。", type_name(&a[0])));
        };
        let mut parts = Vec::new();
        for x in items {
            match force(x)? {
                Value::Null => {}
                Value::Text(s) => parts.push(s),
                other => return merr(format!("Text.Combine には文字のリストを渡します（{} が入っています）。", type_name(&other))),
            }
        }
        Ok(Value::Text(parts.join(&text_or_empty(&a[1])?)))
    });
    for (name, left) in [("Text.PadStart", true), ("Text.PadEnd", false)] {
        r.add(&[name], 2, 3, move |a| {
            let Some(t) = txt(&a[0], name)? else { return Ok(Value::Null) };
            let n = guard_size(py_int(name, &a[1])?, MAX_CHARS, name, "文字")?;
            let fill = match &a[2] {
                Value::Text(s) if s.chars().count() == 1 => s.chars().next().unwrap_or(' '),
                Value::Null | Value::Bool(false) | Value::Int(0) => ' ',
                Value::Text(s) if s.is_empty() => ' ',
                _ => return Err(EvalErr::Unsupported), // 1字でない埋め字の TypeError
            };
            let have = t.chars().count() as i128;
            if n <= have {
                return Ok(Value::Text(t));
            }
            let pad: String = std::iter::repeat_n(fill, (n - have) as usize).collect();
            Ok(Value::Text(if left { pad + &t } else { t + &pad }))
        });
    }
    r.add(&["Text.Repeat"], 2, 2, |a| {
        let Some(t) = txt(&a[0], "")? else { return Ok(Value::Null) };
        let n = py_int("Text.Repeat", &a[1])?.max(0);
        guard_size(t.chars().count() as i128 * n, MAX_CHARS, "Text.Repeat", "文字")?;
        if n > i128::from(i64::MAX) {
            return py_err("Text.Repeat", "cannot fit 'int' into an index-sized integer");
            // 空の文でも Python は断る
        }
        Ok(Value::Text(t.repeat(n as usize)))
    });
    r.add(&["Text.Reverse"], 1, 1, |a| Ok(txt(&a[0], "")?.map(|t| Value::Text(t.chars().rev().collect())).unwrap_or(Value::Null)));
    r.add(&["Text.ToList"], 1, 1, |a| Ok(texts(txt(&a[0], "")?.unwrap_or_default().chars().map(String::from).collect())));
    r.add(&["Text.PositionOf"], 2, 4, |a| {
        let (t, sub) = (txt(&a[0], "")?, txt(&a[1], "")?);
        let Some(t) = t else { return Ok(Value::Null) };
        let ci = ignore_case(&a[3])?;
        let Some(sub) = sub else { return Err(EvalErr::Unsupported) };
        let (ac, bc) = (chars(&if ci { casefold(&t) } else { t }), chars(&if ci { casefold(&sub) } else { sub }));
        Ok(match occurrence(&a[2]) {
            1 => opt_pos(rfind(&ac, &bc)),
            2 => Value::List(all_positions(&ac, &bc).into_iter().map(|i| Value::Int(i as i128)).collect()),
            _ => opt_pos(find_from(&ac, &bc, 0)),
        })
    });
    r.add(&["Text.PositionOfAny"], 2, 3, |a| {
        let Some(t) = txt(&a[0], "")? else { return Ok(Value::Null) };
        let s = char_set(&a[1])?;
        let pos: Vec<usize> = t.chars().enumerate().filter(|(_, c)| s.contains(c)).map(|(i, _)| i).collect();
        Ok(match occurrence(&a[2]) {
            2 => Value::List(pos.into_iter().map(|i| Value::Int(i as i128)).collect()),
            1 => opt_pos(pos.last().copied()),
            _ => opt_pos(pos.first().copied()),
        })
    });
    r.add(&["Text.BeforeDelimiter"], 2, 3, |a| {
        let name = "Text.BeforeDelimiter";
        let Some(t) = txt(&a[0], name)? else { return Ok(Value::Null) };
        let cs = chars(&t);
        Ok(match find_delim(name, &cs, &a[1], &a[2])? {
            None => Value::Text(t),
            Some(p) => text(pslice(&cs, None, Some(p as i128))),
        })
    });
    r.add(&["Text.AfterDelimiter"], 2, 3, |a| {
        let name = "Text.AfterDelimiter";
        let Some(t) = txt(&a[0], name)? else { return Ok(Value::Null) };
        let cs = chars(&t);
        Ok(match find_delim(name, &cs, &a[1], &a[2])? {
            None => Value::Text(String::new()),
            Some(p) => text(pslice(&cs, Some((p + delim_len(&a[1])) as i128), None)),
        })
    });
    r.add(&["Text.BetweenDelimiters"], 3, 5, |a| {
        let name = "Text.BetweenDelimiters";
        let Some(t) = txt(&a[0], name)? else { return Ok(Value::Null) };
        let cs = chars(&t);
        let Some(p) = find_delim(name, &cs, &a[1], &a[3])? else { return Ok(Value::Text(String::new())) };
        let rest = pslice(&cs, Some((p + delim_len(&a[1])) as i128), None);
        Ok(match find_delim(name, &rest, &a[2], &a[4])? {
            None => text(rest),
            Some(q) => text(pslice(&rest, None, Some(q as i128))),
        })
    });
}
