//! M の値の変換（lib/navi_mconv.py のうち、数の読み取り・丸め・変換）。文化圏は数の読み方に要る部分だけ。日付・時刻・書式は、あとの段。
//!
//! 丸めは Python の decimal（Decimal(repr(x)).quantize）と同じ: 有効桁 28 桁に収まらなければ、丸めずに元の値を返す。

use super::ops::{num_of_float, type_name};
use super::value::{merr, EvalErr, MErr, Value, R};
use crate::pychar;
use unicode_normalization::UnicodeNormalization;

pub struct Culture {
    pub(super) dec: char,
    pub(super) grp: char,
    pub(super) cur: char,
}

const CULTURES: [(&str, Culture); 5] = [
    ("ja-JP", Culture { dec: '.', grp: ',', cur: '¥' }),
    ("en-US", Culture { dec: '.', grp: ',', cur: '$' }),
    ("en-GB", Culture { dec: '.', grp: ',', cur: '£' }),
    ("de-DE", Culture { dec: ',', grp: '.', cur: '€' }),
    ("fr-FR", Culture { dec: ',', grp: '\u{202f}', cur: '€' }),
];

/// culture(name) の位置（CULTURES の添字）: 名前 → 文化圏。見つからなければ、言語の頭（ja・en・de・fr）が合う最初の物、それも無ければ ja-JP。
pub fn culture_index(name: &Value) -> usize {
    let Value::Text(n) = name else { return 0 }; // 字でない値の str() は、どの文化圏とも合わない
    if n.is_empty() {
        return 0;
    }
    if let Some(i) = CULTURES.iter().position(|(k, _)| k == n) {
        return i;
    }
    let head = n.split('-').next().unwrap_or("").to_lowercase();
    CULTURES.iter().position(|(k, _)| k.split('-').next().unwrap_or("").to_lowercase() == head).unwrap_or(0)
}

pub fn culture(name: &Value) -> &'static Culture {
    &CULTURES[culture_index(name)].1
}

fn is_decimal(c: char) -> bool {
    pychar::isdecimal(c)
}

/// 正規表現 `[+-]?(\d+\.?\d*|\.\d+)([eE][+-]?\d+)?` の全体の一致（\d は Unicode の十進の数字）。
fn matches_number(s: &[char]) -> bool {
    let mut i = 0;
    if matches!(s.first(), Some('+' | '-')) {
        i = 1;
    }
    let digits = |i: &mut usize| {
        let st = *i;
        while *i < s.len() && is_decimal(s[*i]) {
            *i += 1;
        }
        *i - st
    };
    let lead = digits(&mut i);
    if lead > 0 {
        if i < s.len() && s[i] == '.' {
            i += 1;
        }
        digits(&mut i);
    } else if i < s.len() && s[i] == '.' {
        i += 1;
        if digits(&mut i) == 0 {
            return false;
        }
    } else {
        return false;
    }
    if i < s.len() && matches!(s[i], 'e' | 'E') {
        i += 1;
        if i < s.len() && matches!(s[i], '+' | '-') {
            i += 1;
        }
        if digits(&mut i) == 0 {
            return false;
        }
    }
    i == s.len()
}

fn ascii_digits(s: &[char]) -> String {
    s.iter().map(|&c| if is_decimal(c) { pychar::digit_value(c).map_or('0', |v| char::from(b'0' + v)) } else { c }).collect()
}

/// parse_number: 文字 → 数。読めなければ None。
pub fn parse_number(text: &str, cult: &Value) -> R<Option<Value>> {
    let c = culture(cult);
    let norm: String = text.nfkc().collect();
    let mut s = norm.trim_matches(pychar::isspace).to_string();
    if s.is_empty() {
        return Ok(None);
    }
    let mut neg = false;
    if s.starts_with('(') && s.ends_with(')') && s.chars().count() >= 2 {
        neg = true;
        let inner: String = s.chars().skip(1).take(s.chars().count() - 2).collect();
        s = inner.trim_matches(pychar::isspace).to_string();
    }
    let pct = s.ends_with('%');
    if pct {
        s.pop();
        s = s.trim_matches(pychar::isspace).to_string();
    }
    for sym in ['¥', '￥', '$', '€', '£', c.cur] {
        s = s.replace(sym, "");
    }
    s = s.chars().filter(|&ch| !pychar::isspace(ch)).collect();
    if s.ends_with('-') && !s.starts_with('-') {
        neg = !neg;
        s.pop();
    }
    s = s.replace(c.grp, "");
    if c.dec != '.' {
        s = s.replace('.', "").replace(c.dec, ".");
    }
    let low = s.to_lowercase();
    let chars: Vec<char> = s.chars().collect();
    let mut v = if matches!(low.as_str(), "infinity" | "∞" | "+infinity") {
        Value::Float(f64::INFINITY)
    } else if matches!(low.as_str(), "-infinity" | "-∞") {
        Value::Float(f64::NEG_INFINITY)
    } else if low == "nan" {
        Value::Float(f64::NAN)
    } else if matches_number(&chars) {
        let ascii = ascii_digits(&chars);
        if chars.iter().any(|ch| matches!(ch, '.' | 'e' | 'E')) {
            Value::Float(ascii.parse::<f64>().map_err(|_| EvalErr::Unsupported)?)
        } else {
            Value::Int(ascii.parse::<i128>().map_err(|_| EvalErr::Unsupported)?)
        }
    } else if chars.len() > 2 && chars[0] == '0' && matches!(chars[1], 'x' | 'X') && chars[2..].iter().all(char::is_ascii_hexdigit) {
        Value::Int(i128::from_str_radix(&s[2..], 16).map_err(|_| EvalErr::Unsupported)?)
    } else {
        return Ok(None);
    };
    if pct {
        v = match v {
            Value::Int(i) if i.unsigned_abs() < (1u128 << 53) => Value::Float(i as f64 / 100.0),
            Value::Int(_) => return Err(EvalErr::Unsupported),
            Value::Float(f) => Value::Float(f / 100.0),
            other => other,
        };
    }
    if neg {
        v = match v {
            Value::Int(i) => Value::Int(i.checked_neg().ok_or(EvalErr::Unsupported)?),
            Value::Float(f) => Value::Float(-f),
            other => other,
        };
    }
    Ok(Some(match v {
        Value::Float(f) => num_of_float(f),
        other => other,
    }))
}

/// to_number: 値 → 数（日付・時刻・期間は、あとの段）。
pub fn to_number(v: &Value, cult: &Value, what: &str) -> R<Option<Value>> {
    match v {
        Value::Null => Ok(None),
        Value::Bool(b) => Ok(Some(Value::Int(i128::from(*b)))),
        Value::Int(_) | Value::Float(_) => Ok(Some(v.clone())),
        Value::Text(t) => match parse_number(t, cult)? {
            Some(n) => Ok(Some(n)),
            None => {
                let e = MErr::new(format!("「{t}」を{what}に変換できませんでした。"));
                {
                    let mut d = e.0.borrow_mut();
                    d.reason = "DataFormat.Error".into();
                    d.detail = Some(Box::new(Value::Text(t.clone())));
                }
                Err(EvalErr::M(e))
            }
        },
        Value::Date(d) => Ok(Some(Value::Int(i128::from(d.signed_duration_since(serial_epoch()).num_days())))),
        Value::DateTime(t) | Value::DateTimeZone(t, _) => {
            let days = t.date().signed_duration_since(serial_epoch()).num_days();
            Ok(Some(num_of_float(days as f64 + day_fraction(&t.time()))))
        }
        Value::Time(t) => Ok(Some(num_of_float(day_fraction(t)))),
        Value::Duration(us) => {
            if us.abs() >= (1i128 << 53) {
                return Err(EvalErr::Unsupported); // total_seconds() の 2 度丸め
            }
            Ok(Some(num_of_float(*us as f64 / 1e6 / 86400.0)))
        }
        other => {
            let e = MErr::new(format!("{} を{what}に変換できません。", type_name(other)));
            Err(EvalErr::M(e))
        }
    }
}

/// 通し番号の起点（1899-12-30。Excel・Power Query）。
fn serial_epoch() -> chrono::NaiveDate {
    chrono::NaiveDate::from_ymd_opt(1899, 12, 30).unwrap_or_default()
}

/// 時刻が 1 日のどれだけか（(時*3600 + 分*60 + 秒 + マイクロ秒/1e6) / 86400）。
fn day_fraction(t: &chrono::NaiveTime) -> f64 {
    use chrono::Timelike;
    let whole = i64::from(t.hour()) * 3600 + i64::from(t.minute()) * 60 + i64::from(t.second());
    (whole as f64 + f64::from(t.nanosecond() / 1000) / 1e6) / 86400.0
}

// ---- 丸め（decimal.Decimal の quantize と同じ）-------------------------------------
const PRECISION: usize = 28;

#[derive(Clone, Copy, PartialEq)]
pub enum Rounding {
    HalfUp,
    HalfDown,
    HalfEven,
    Ceiling,
    Floor,
    Down,
}

struct Dec {
    neg: bool,
    /// 係数（先頭の 0 は無い。ゼロは [0]）
    digits: Vec<u8>,
    exp: i64,
}

impl Dec {
    /// Decimal("123.45")・Decimal("1.5e-05")・Decimal("1E+16")
    fn parse(s: &str) -> Option<Dec> {
        let (neg, rest) = match s.strip_prefix('-') {
            Some(r) => (true, r),
            None => (false, s.strip_prefix('+').unwrap_or(s)),
        };
        let (mant, e) = match rest.split_once(['e', 'E']) {
            Some((m, e)) => (m, e.parse::<i64>().ok()?),
            None => (rest, 0),
        };
        let (int_part, frac) = mant.split_once('.').unwrap_or((mant, ""));
        let mut digits: Vec<u8> =
            int_part.bytes().chain(frac.bytes()).map(|b| b.checked_sub(b'0').filter(|d| *d <= 9)).collect::<Option<Vec<_>>>()?;
        let lead = digits.iter().take_while(|&&d| d == 0).count().min(digits.len().saturating_sub(1));
        digits.drain(..lead);
        if digits.is_empty() {
            digits.push(0);
        }
        Some(Dec { neg, digits, exp: e - frac.len() as i64 })
    }

    fn is_zero(&self) -> bool {
        self.digits.iter().all(|&d| d == 0)
    }

    /// quantize(10^q): 結果の係数が有効桁（28）を超えれば InvalidOperation（None）。
    fn quantize(&self, q: i64, rounding: Rounding) -> Option<Dec> {
        if self.exp >= q {
            let shift = (self.exp - q) as usize;
            let mut digits = self.digits.clone();
            if !self.is_zero() {
                digits.extend(std::iter::repeat_n(0, shift));
            }
            if digits.len() > PRECISION {
                return None;
            }
            return Some(Dec { neg: self.neg, digits, exp: q });
        }
        let drop = (q - self.exp) as usize;
        let len = self.digits.len();
        let (kept, dropped): (Vec<u8>, Vec<u8>) = if drop >= len {
            let mut d = vec![0u8; drop - len];
            d.extend(&self.digits);
            (vec![0], d)
        } else {
            (self.digits[..len - drop].to_vec(), self.digits[len - drop..].to_vec())
        };
        // 捨てる部分と「ちょうど半分」の比べ
        let exact = dropped.iter().all(|&d| d == 0);
        let half = {
            let first = dropped.first().copied().unwrap_or(0);
            if first > 5 || (first == 5 && dropped[1..].iter().any(|&d| d != 0)) {
                std::cmp::Ordering::Greater
            } else if first == 5 {
                std::cmp::Ordering::Equal
            } else {
                std::cmp::Ordering::Less
            }
        };
        let last_odd = kept.last().is_some_and(|d| d % 2 == 1);
        let inc = !exact
            && match rounding {
                Rounding::HalfUp => half != std::cmp::Ordering::Less,
                Rounding::HalfDown => half == std::cmp::Ordering::Greater,
                Rounding::HalfEven => half == std::cmp::Ordering::Greater || (half == std::cmp::Ordering::Equal && last_odd),
                Rounding::Ceiling => !self.neg,
                Rounding::Floor => self.neg,
                Rounding::Down => false,
            };
        let mut digits = kept;
        if inc {
            let mut i = digits.len();
            loop {
                if i == 0 {
                    digits.insert(0, 1);
                    break;
                }
                i -= 1;
                if digits[i] == 9 {
                    digits[i] = 0;
                } else {
                    digits[i] += 1;
                    break;
                }
            }
        }
        let lead = digits.iter().take_while(|&&d| d == 0).count().min(digits.len().saturating_sub(1));
        digits.drain(..lead);
        if digits.len() > PRECISION {
            return None;
        }
        Some(Dec { neg: self.neg, digits, exp: q })
    }

    fn to_f64(&self) -> Option<f64> {
        let digits: String = self.digits.iter().map(|d| char::from(b'0' + d)).collect();
        format!("{}{}E{}", if self.neg { "-" } else { "" }, digits, self.exp).parse().ok()
    }

    /// int(d)（指数が 0 以上のとき）
    fn to_int(&self) -> R<i128> {
        let mut v: i128 = 0;
        for d in &self.digits {
            v = v.checked_mul(10).and_then(|x| x.checked_add(i128::from(*d))).ok_or(EvalErr::Unsupported)?;
        }
        for _ in 0..self.exp {
            v = v.checked_mul(10).ok_or(EvalErr::Unsupported)?;
        }
        Ok(if self.neg { -v } else { v })
    }
}

/// `_fixed`: 正の数の文（repr か str）を、小数点以下 digits 桁（0 以下は整数）へ四捨五入（ROUND_HALF_UP）して、固定小数点の文字にする
/// （Decimal.quantize → format(d, 'f')）。有効桁（28）に収まらなければ None（Python は InvalidOperation）。
pub(super) fn fixed(text: &str, digits: i64) -> Option<String> {
    let d = Dec::parse(text)?;
    let q = if digits > 0 { -digits } else { 0 };
    let r = d.quantize(q, Rounding::HalfUp)?;
    let mut s: String = r.digits.iter().map(|d| char::from(b'0' + d)).collect();
    let scale = (-r.exp) as usize;
    if scale > 0 {
        while s.len() <= scale {
            s.insert(0, '0');
        }
        s.insert(s.len() - scale, '.');
    }
    Some(s)
}

/// _quantize: 小数点以下 digits 桁へ丸める。収まらなければ元の値を返す。
fn quantize(x: &Value, digits: i64, rounding: Rounding) -> R<Value> {
    if digits.abs() > 100_000 {
        return Err(EvalErr::Unsupported); // Python は scaleb が InvalidOperation で落ちる
    }
    let text = match x {
        Value::Float(f) => {
            if f.is_nan() {
                return Ok(Value::Float(f64::NAN));
            }
            if f.is_infinite() {
                return Ok(x.clone());
            }
            crate::pyish::float_repr(*f)
        }
        Value::Int(i) => i.to_string(),
        _ => return Err(EvalErr::Unsupported),
    };
    let Some(d) = Dec::parse(&text) else { return Err(EvalErr::Unsupported) };
    let Some(r) = d.quantize(-digits, rounding) else { return Ok(x.clone()) };
    if digits > 0 {
        Ok(num_of_float(r.to_f64().ok_or(EvalErr::Unsupported)?))
    } else {
        Ok(Value::Int(r.to_int()?))
    }
}

/// int(force(v) or 0)（桁数・丸めの型の指定）
pub fn int_or_zero(fname: &str, v: &Value) -> R<i64> {
    let truthy = match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Int(i) => *i != 0,
        Value::Float(f) => *f != 0.0,
        Value::Text(s) => !s.is_empty(),
        Value::List(l) => !l.is_empty(),
        Value::Record(r) => !r.names.is_empty(),
        _ => true,
    };
    if !truthy {
        return Ok(0);
    }
    let n = super::library::py_int(fname, v)?;
    i64::try_from(n).map_err(|_| EvalErr::Unsupported)
}

/// round_number（Number.Round）。mode: 0=Up 1=Down 2=AwayFromZero 3=TowardZero 4=ToEven
pub fn round_number(fname: &str, x: &Value, digits: &Value, mode: &Value) -> R<Value> {
    if matches!(x, Value::Null) {
        return Ok(Value::Null);
    }
    if !matches!(x, Value::Int(_) | Value::Float(_)) {
        return merr(format!("{} は丸められません。", type_name(x)));
    }
    if matches!(x, Value::Float(f) if f.is_nan() || f.is_infinite()) {
        return Ok(x.clone());
    }
    let digits = int_or_zero(fname, digits)?;
    let mode = if matches!(mode, Value::Null) {
        4
    } else {
        super::library::py_int(fname, mode).and_then(|m| i64::try_from(m).map_err(|_| EvalErr::Unsupported))?
    };
    let nonneg = match x {
        Value::Int(i) => *i >= 0,
        Value::Float(f) => *f >= 0.0,
        _ => true,
    };
    let rounding = match mode {
        0 => {
            if nonneg {
                Rounding::HalfUp
            } else {
                Rounding::HalfDown
            }
        }
        1 => {
            if nonneg {
                Rounding::HalfDown
            } else {
                Rounding::HalfUp
            }
        }
        2 => Rounding::HalfUp,
        3 => Rounding::HalfDown,
        _ => Rounding::HalfEven,
    };
    quantize(x, digits, rounding)
}

/// round_direction（Number.RoundUp・RoundDown）
pub fn round_direction(fname: &str, x: &Value, digits: &Value, up: bool) -> R<Value> {
    if matches!(x, Value::Null) {
        return Ok(Value::Null);
    }
    if matches!(x, Value::Float(f) if f.is_nan() || f.is_infinite()) {
        return Ok(x.clone());
    }
    quantize(x, int_or_zero(fname, digits)?, if up { Rounding::Ceiling } else { Rounding::Floor })
}

/// round_toward_zero
pub fn round_toward_zero(fname: &str, x: &Value, digits: &Value) -> R<Value> {
    if matches!(x, Value::Null) {
        return Ok(Value::Null);
    }
    quantize(x, int_or_zero(fname, digits)?, Rounding::Down)
}
