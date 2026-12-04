//! M の数の書式（lib/navi_mconv.py の format_number・plain_number・_custom_number）と、それを使う Number.ToText・Text.From の数。
//!
//! 書式は .NET の書き方（N2・F0・P1・D3・E3・X・0.00・#,##0・%・‰・';' で区切る正負ゼロの形・'…'・\x）。丸めは Python の Decimal（Decimal(repr(x)).quantize、
//! ROUND_HALF_UP）。有効桁 28 に収まらない物・浮動小数に直すと 2 度丸めになる大きな整数・書式が文でも null でもない値は Unsupported。

use super::conv::{culture, fixed};
use super::datefmt::{culture_arg, options, py_truthy};
use super::library::Reg;
use super::value::{force, merr, EvalErr, Value, R};
use crate::{pychar, pyish};

fn unsupported<T>() -> R<T> {
    Err(EvalErr::Unsupported)
}

const TWO53: i128 = 1 << 53;

/// 3 桁ごとに区切る（_group）。
fn group(int_text: &str, sep: char) -> String {
    let cs: Vec<char> = int_text.chars().collect();
    let mut parts: Vec<String> = Vec::new();
    let mut end = cs.len();
    while end > 3 {
        parts.push(cs[end - 3..end].iter().collect());
        end -= 3;
    }
    parts.push(cs[..end].iter().collect());
    parts.reverse();
    parts.join(&sep.to_string())
}

/// `_fixed(abs(x), digits)` の x（正の数）の文。
fn magnitude_text(x: &Value) -> Option<String> {
    match x {
        Value::Int(i) => Some(i.unsigned_abs().to_string()),
        Value::Float(f) => Some(pyish::float_repr(f.abs())),
        _ => None,
    }
}

fn fixed_of(x: &Value, digits: i64) -> R<String> {
    magnitude_text(x).and_then(|t| fixed(&t, digits)).map_or_else(unsupported, Ok)
}

/// plain_number（素の形: 1・0.5・1E-05。小数点は文化圏の物）。
fn plain_number(x: &Value, dec: char) -> String {
    let r = match x {
        Value::Int(i) => return i.to_string(),
        Value::Float(f) => pyish::float_repr(*f),
        _ => String::new(),
    };
    let r = if r.contains(['e', 'E']) {
        let up = r.to_uppercase();
        let (mant, exp) = up.split_once('E').unwrap_or((&up, ""));
        let sign = if exp.starts_with(['+', '-']) { &exp[..1] } else { "+" };
        let digits = exp.trim_start_matches(['+', '-']).trim_start_matches('0');
        let digits = if digits.is_empty() { "0" } else { digits };
        format!("{mant}E{sign}{digits:0>2}")
    } else if let Some(t) = r.strip_suffix(".0") {
        t.to_string()
    } else {
        r
    };
    if dec == '.' {
        r
    } else {
        r.replace('.', &dec.to_string())
    }
}

fn is_neg(x: &Value) -> bool {
    match x {
        Value::Int(i) => *i < 0,
        Value::Float(f) => *f < 0.0,
        _ => false,
    }
}

/// int(x)（小数は 0 の方へ切り捨て）。
fn int_of(x: &Value) -> R<i128> {
    match x {
        Value::Int(i) => Ok(*i),
        Value::Float(f) if f.abs() < 1.0e38 => Ok(f.trunc() as i128),
        _ => unsupported(),
    }
}

fn standard(c: &super::conv::Culture, x: &Value, kind: char, lower_x: bool, p: Option<usize>) -> R<String> {
    let width = |s: String, w: usize| format!("{s:0>w$}");
    match kind {
        'D' => {
            let n = int_of(x)?;
            let s = width(n.unsigned_abs().to_string(), p.filter(|p| *p > 0).unwrap_or(1));
            Ok(format!("{}{s}", if n < 0 { "-" } else { "" }))
        }
        'X' => {
            let n = int_of(x)?;
            let h = if lower_x { format!("{:x}", n.unsigned_abs()) } else { format!("{:X}", n.unsigned_abs()) };
            let s = format!("{}{h}", if n < 0 { "-" } else { "" });
            Ok(width(s, p.filter(|p| *p > 0).unwrap_or(1)))
        }
        'F' | 'N' | 'C' | 'P' => {
            let v = if kind == 'P' {
                match x {
                    Value::Int(i) => Value::Int(i.checked_mul(100).ok_or(EvalErr::Unsupported)?),
                    Value::Float(f) => Value::Float(f * 100.0),
                    _ => return unsupported(),
                }
            } else {
                x.clone()
            };
            let digits = p.unwrap_or(2);
            let s = fixed_of(&v, digits as i64)?;
            let (ip, fp) = s.split_once('.').unwrap_or((&s, ""));
            let ip = if kind == 'F' { ip.to_string() } else { group(ip, c.grp) };
            let mut body = ip;
            if !fp.is_empty() {
                body.push(c.dec);
                body.push_str(fp);
            }
            let neg = is_neg(&v) && s.chars().any(|ch| ch != '0' && ch != '.');
            if kind == 'P' {
                body.push('%');
            }
            if kind == 'C' {
                body.insert(0, c.cur);
            }
            Ok(format!("{}{body}", if neg { "-" } else { "" }))
        }
        'E' => {
            let f = match x {
                Value::Int(i) => *i as f64,
                Value::Float(f) => *f,
                _ => return unsupported(),
            };
            let s = format!("{:.*E}", p.unwrap_or(6), f);
            let (mant, exp) = s.split_once('E').unwrap_or((&s, "0"));
            let e: i64 = exp.parse().map_err(|_| EvalErr::Unsupported)?;
            Ok(format!("{}E{}{:0>3}", mant.replace('.', &c.dec.to_string()), if e < 0 { '-' } else { '+' }, e.abs()))
        }
        _ => Ok(plain_number(x, c.dec)),
    }
}

/// _split_sections: ';' で正・負・ゼロの形に分ける（引用の中・逃がしの後ろは分けない）。
fn split_sections(fmt: &[char]) -> Vec<Vec<char>> {
    let (mut out, mut cur, mut q, mut i) = (Vec::new(), Vec::new(), None::<char>, 0);
    while i < fmt.len() {
        let ch = fmt[i];
        if let Some(open) = q {
            cur.push(ch);
            if ch == open {
                q = None;
            }
        } else if ch == '\'' || ch == '"' {
            q = Some(ch);
            cur.push(ch);
        } else if ch == '\\' && i + 1 < fmt.len() {
            cur.push(ch);
            cur.push(fmt[i + 1]);
            i += 1;
        } else if ch == ';' {
            out.push(std::mem::take(&mut cur));
        } else {
            cur.push(ch);
        }
        i += 1;
    }
    out.push(cur);
    out
}

/// 数の並びの型（`[0#][0#,]*(?:\.[0#]*)?|\.[0#]+` の最初の一致）。(始まり, 終わり)。
fn find_spec(core: &[char]) -> Option<(usize, usize)> {
    let digit = |c: char| c == '0' || c == '#';
    for i in 0..core.len() {
        if digit(core[i]) {
            let mut j = i + 1;
            while j < core.len() && (digit(core[j]) || core[j] == ',') {
                j += 1;
            }
            if j < core.len() && core[j] == '.' {
                j += 1;
                while j < core.len() && digit(core[j]) {
                    j += 1;
                }
            }
            return Some((i, j));
        }
        if core[i] == '.' && i + 1 < core.len() && digit(core[i + 1]) {
            let mut j = i + 1;
            while j < core.len() && digit(core[j]) {
                j += 1;
            }
            return Some((i, j));
        }
    }
    None
}

fn custom_number(c: &super::conv::Culture, x: &Value, fmt: &str) -> R<String> {
    if fmt.contains('\0') {
        return unsupported(); // Python の置き換えの目印と重なる
    }
    let sections = split_sections(&fmt.chars().collect::<Vec<_>>());
    let zero = matches!(x, Value::Int(0)) || matches!(x, Value::Float(f) if *f == 0.0);
    let (chosen, x) = if sections.len() >= 2 && is_neg(x) {
        let neg = match x {
            Value::Int(i) => Value::Int(i.checked_neg().ok_or(EvalErr::Unsupported)?),
            Value::Float(f) => Value::Float(-f),
            _ => return unsupported(),
        };
        (&sections[1], neg)
    } else if sections.len() >= 3 && zero {
        (&sections[2], x.clone())
    } else {
        (&sections[0], x.clone())
    };
    // 引用・逃がしの中身を目印（\0）に替えて取り出す
    let (mut core, mut lits, mut i) = (Vec::new(), Vec::new(), 0);
    while i < chosen.len() {
        let ch = chosen[i];
        if ch == '\'' || ch == '"' {
            if let Some(k) = chosen[i + 1..].iter().position(|x| *x == ch) {
                lits.push(chosen[i + 1..i + 1 + k].iter().collect::<String>());
                core.push('\0');
                i += k + 2;
                continue;
            }
        } else if ch == '\\' && i + 1 < chosen.len() && chosen[i + 1] != '\n' {
            lits.push(chosen[i + 1].to_string());
            core.push('\0');
            i += 2;
            continue;
        }
        core.push(ch);
        i += 1;
    }
    let pct = core.iter().filter(|c| **c == '%').count();
    if pct > 10 {
        return unsupported();
    }
    // Python は 100 ** pct を先に計算して 1 回だけかける（小数は 1 回で丸める）
    let mult = 100i128.pow(pct as u32);
    let mut v = match x {
        Value::Int(i) => Value::Int(i.checked_mul(mult).ok_or(EvalErr::Unsupported)?),
        Value::Float(f) => Value::Float(f * mult as f64),
        _ => return unsupported(),
    };
    if core.contains(&'‰') {
        v = match v {
            Value::Int(i) => Value::Int(i.checked_mul(1000).ok_or(EvalErr::Unsupported)?),
            Value::Float(f) => Value::Float(f * 1000.0),
            _ => return unsupported(),
        };
    }
    let out: String = match find_spec(&core) {
        None => core.iter().collect(),
        Some((st, en)) => {
            let spec: String = core[st..en].iter().collect();
            let (ip, fp) = spec.split_once('.').unwrap_or((&spec, ""));
            let grouping = ip.trim_matches(',').contains(',');
            let scale_commas = ip.len() - ip.trim_end_matches(',').len();
            if scale_commas > 7 {
                return unsupported();
            }
            // v / 1000**k は真の割り算（整数でも小数になる）。2^53 以上の整数は 2 度丸めになるので回す
            let f = match v {
                Value::Int(i) if i.abs() < TWO53 => i as f64,
                Value::Float(f) => f,
                _ => return unsupported(),
            };
            let vf = f / 1000f64.powi(scale_commas as i32);
            let ip = ip.replace(',', "");
            let min_int = ip.matches('0').count();
            let (min_frac, max_frac) = (fp.matches('0').count(), fp.chars().count());
            let s = fixed_of(&Value::Float(vf), max_frac as i64)?;
            let (a, b) = s.split_once('.').unwrap_or((&s, ""));
            let mut b = b.trim_end_matches('0').to_string();
            while b.chars().count() < min_frac {
                b.push('0');
            }
            let mut a = a.trim_start_matches('0').to_string();
            if min_int > 0 {
                a = format!("{a:0>min_int$}");
            }
            if grouping && !a.is_empty() {
                a = group(&a, c.grp);
            }
            let mut body = a.clone();
            if !b.is_empty() {
                body.push(c.dec);
                body.push_str(&b);
            }
            if body.is_empty() && min_int == 0 && b.is_empty() {
                body = "0".into();
            }
            let nonzero = !a.trim_matches(|ch| ch == '0' || ch == c.grp).is_empty() || !b.trim_matches('0').is_empty();
            let neg = vf < 0.0 && nonzero && sections.len() < 2;
            let mut out: String = core[..st].iter().collect();
            if neg {
                out.push('-');
            }
            out.push_str(&body);
            out.extend(&core[en..]);
            out
        }
    };
    let mut it = lits.into_iter();
    let mut res = String::new();
    for ch in out.chars() {
        if ch == '\0' {
            res.push_str(&it.next().unwrap_or_default());
        } else {
            res.push(ch);
        }
    }
    Ok(res)
}

/// format_number(x, fmt, cult)。x は数、fmt は null か文。
pub(super) fn format_number(x: &Value, fmt: &Value, cult: &Value) -> R<String> {
    let c = culture(cult);
    if let Value::Float(f) = x {
        if f.is_nan() {
            return Ok("NaN".into());
        }
        if f.is_infinite() {
            return Ok(if *f > 0.0 { "∞" } else { "-∞" }.into());
        }
    }
    let fmt = match fmt {
        Value::Null => "",
        Value::Text(s) => s.as_str(),
        _ => return unsupported(),
    };
    if fmt.is_empty() {
        return Ok(plain_number(x, c.dec));
    }
    let cs: Vec<char> = fmt.chars().collect();
    if "CcDdEeFfGgNnPpRrXx".contains(cs[0]) {
        let rest = &cs[1..];
        if rest.len() <= 2 && rest.iter().all(|ch| pychar::isdecimal(*ch)) {
            if !rest.iter().all(char::is_ascii_digit) {
                return unsupported(); // Unicode の数字も \d に合う
            }
            let p = if rest.is_empty() { None } else { rest.iter().collect::<String>().parse::<usize>().ok() };
            return standard(c, x, cs[0].to_ascii_uppercase(), cs[0] == 'x', p);
        }
    }
    custom_number(c, x, fmt)
}

fn to_text_with(x: &Value, fmt: &Value, cult: &Value) -> R<Value> {
    Ok(Value::Text(format_number(x, fmt, cult)?))
}

/// Text.From の数（書式なし）。
pub(super) fn number_text(x: &Value, cult: &Value) -> R<String> {
    format_number(x, &Value::Null, cult)
}

pub(super) fn register(r: &mut Reg) {
    r.add(&["Number.ToText"], 1, 3, |a| {
        let x = match force(&a[0])? {
            Value::Null => return Ok(Value::Null),
            x @ (Value::Int(_) | Value::Float(_)) => x,
            other => return merr(format!("Number.ToText には数を渡します（{} が渡されました）。", super::ops::type_name(&other))),
        };
        let (f, c2) = options(&a[1])?;
        let cv = culture_arg(&a[2])?;
        let pick = if py_truthy(&cv)? { cv } else { c2 };
        to_text_with(&x, &f, &pick)
    });
}
