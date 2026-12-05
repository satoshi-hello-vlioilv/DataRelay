//! M の日付・日時・時刻・期間への変換（Date.From・DateTime.From・Time.From・Duration.From・FromText・ToText・Date.FromRecord）。
//! lib/navi_mconv.py の to_date・to_datetime・to_time・to_duration と format_duration。
//!
//! 文字から日付・日時・時刻を読む処理（文化圏・書式の指定）と、通し番号の小数部（丸め）、DateTimeZone.From（実行する PC の時差）は、まだ
//! Python のまま（Unsupported）。値どうしの変換・整数の通し番号・期間の文字（`d.hh:mm:ss.fff`）は、Python と同じ答えと誤りの文で返す。

use super::conv::{round_number, to_number};
use super::datefmt::culture_arg;
use super::library::{py_err, py_int, txt, Reg};
use super::ops::type_name;
use super::parse::MType;
use super::record::rec;
use super::temporal::{c_int, check_date, DAY_US};
use super::value::{force, EvalErr, MErr, MRecord, Value, R};
use crate::pychar;
use chrono::{Datelike, Duration as Cd, NaiveDate, NaiveDateTime, NaiveTime};

fn unsupported<T>() -> R<T> {
    Err(EvalErr::Unsupported)
}

/// 通し番号の起点（1899-12-30）。
fn serial_epoch() -> NaiveDate {
    NaiveDate::from_ymd_opt(1899, 12, 30).unwrap_or_default()
}

fn m_err<T>(msg: String) -> R<T> {
    Err(EvalErr::M(MErr::new(msg)))
}

/// 「…に変換できません」（型が合わない）。
fn cannot<T>(v: &Value, what: &str) -> R<T> {
    m_err(format!("{} を{what}に変換できません。", type_name(v)))
}

/// 整数の通し番号（小数を含む数は丸めが要るので Unsupported。整数で表せる小数は整数と同じ）。
fn whole(v: &Value) -> R<Option<i128>> {
    Ok(match v {
        Value::Int(i) => Some(*i),
        Value::Float(f) if f.is_finite() && f.fract() == 0.0 && f.abs() < 9.0e15 => Some(*f as i128),
        Value::Float(_) => return unsupported(),
        _ => None,
    })
}

/// 通し番号の日（起点 + n 日。年が 1〜9999 を出れば Unsupported）。
fn serial_day(n: i128) -> R<NaiveDate> {
    let d = i64::try_from(n).ok().and_then(Cd::try_days).and_then(|d| serial_epoch().checked_add_signed(d));
    match d {
        Some(d) if (1..=9999).contains(&d.year()) => Ok(d),
        _ => unsupported(),
    }
}

fn midnight(d: NaiveDate) -> NaiveDateTime {
    NaiveDateTime::new(d, NaiveTime::default())
}

pub(super) fn data_format_error<T>(msg: String, text: &str) -> R<T> {
    let e = MErr::new(msg);
    {
        let mut d = e.0.borrow_mut();
        d.reason = "DataFormat.Error".into();
        d.detail = Some(Box::new(Value::Text(text.to_string())));
    }
    Err(EvalErr::M(e))
}

pub(super) fn to_date(v: &Value, cult: &Value) -> R<Value> {
    Ok(match v {
        Value::Null => Value::Null,
        Value::Date(_) => v.clone(),
        Value::DateTime(t) | Value::DateTimeZone(t, _) => Value::Date(t.date()),
        Value::Text(t) => super::datetext::convert(t, cult, super::datetext::Want::Date)?,
        other => match whole(other)? {
            Some(n) => Value::Date(serial_day(n)?),
            None => return cannot(other, "日付"),
        },
    })
}

pub(super) fn to_datetime(v: &Value, cult: &Value) -> R<Value> {
    Ok(match v {
        Value::Null => Value::Null,
        Value::DateTime(_) => v.clone(),
        Value::DateTimeZone(t, _) => Value::DateTime(*t),
        Value::Date(d) => Value::DateTime(midnight(*d)),
        Value::Time(t) => Value::DateTime(NaiveDateTime::new(serial_epoch(), *t)),
        Value::Text(t) => super::datetext::convert(t, cult, super::datetext::Want::DateTime)?,
        other => match whole(other)? {
            Some(n) => Value::DateTime(midnight(serial_day(n)?)),
            None => return cannot(other, "日時"),
        },
    })
}

pub(super) fn to_time(v: &Value, cult: &Value) -> R<Value> {
    Ok(match v {
        Value::Null => Value::Null,
        Value::Time(_) => v.clone(),
        Value::DateTime(t) | Value::DateTimeZone(t, _) => Value::Time(t.time()),
        Value::Text(t) => super::datetext::convert(t, cult, super::datetext::Want::Time)?,
        other => match whole(other)? {
            Some(n) => {
                if n < 0 {
                    serial_day(n)?; // 負の通し番号は日付を作る（範囲を出ると誤り）
                }
                Value::Time(NaiveTime::default())
            }
            None => return cannot(other, "時刻"),
        },
    })
}

/// 期間の文字（`-1.02:03:04.5` など）。Python の正規表現
/// `\s*(-)?(?:(\d+)\.)?(\d{1,2}):(\d{1,2})(?::(\d{1,2})(?:\.(\d+))?)?\s*` の全体一致。ASCII だけ（Unicode の数字・空白は Unsupported）。
fn parse_duration(s: &str) -> R<Option<i128>> {
    if !s.is_ascii() {
        return unsupported();
    }
    let ws = |c: char| matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0b' | '\x0c' | '\x1c' | '\x1d' | '\x1e' | '\x1f');
    let t = s.trim_start_matches(ws);
    let (neg, t) = t.strip_prefix('-').map_or((false, t), |r| (true, r));
    let digits = |x: &str| x.bytes().take_while(u8::is_ascii_digit).count();
    // 日の部分: 数字の並びのあとに「.」が続くときだけ
    let n = digits(t);
    let (days, rest) = if n > 0 && t[n..].starts_with('.') && digits(&t[n + 1..]) > 0 { (&t[..n], &t[n + 1..]) } else { ("", t) };
    fn two(x: &str) -> Option<(&str, &str)> {
        let k = x.bytes().take_while(u8::is_ascii_digit).count().min(2);
        (k > 0).then(|| x.split_at(k))
    }
    let Some((h, rest)) = two(rest) else { return Ok(None) };
    let Some(rest) = rest.strip_prefix(':') else { return Ok(None) };
    // 分は 1〜2 桁（3 桁以上の並びは、あとの文字が合わず不一致）
    let Some((m, rest)) = two(rest) else { return Ok(None) };
    let (mut sec, mut frac, mut tail) = ("", "", rest);
    if let Some(r) = rest.strip_prefix(':') {
        if let Some((sx, r2)) = two(r) {
            sec = sx;
            tail = r2;
            if let Some(r3) = r2.strip_prefix('.') {
                let k = digits(r3);
                if k > 0 {
                    frac = &r3[..k];
                    tail = &r3[k..];
                }
            }
        }
    }
    if !tail.trim_start_matches(ws).is_empty() {
        return Ok(None);
    }
    let num = |x: &str| -> R<i128> {
        if x.is_empty() {
            Ok(0)
        } else {
            x.parse::<i128>().or_else(|_| unsupported())
        }
    };
    let us = {
        let mut f = frac.to_string();
        f.push_str("000000");
        f[..6].parse::<i128>().unwrap_or(0)
    };
    let total = num(days)?
        .checked_mul(DAY_US)
        .and_then(|d| d.checked_add(num(h).ok()? * 3_600_000_000 + num(m).ok()? * 60_000_000 + num(sec).ok()? * 1_000_000 + us))
        .ok_or(EvalErr::Unsupported)?;
    if total.div_euclid(DAY_US) > 999_999_999 {
        return unsupported();
    }
    Ok(Some(if neg { -total } else { total }))
}

fn duration_of(text: &str) -> R<Value> {
    match parse_duration(text)? {
        Some(us) => Ok(Value::Duration(us)),
        None => data_format_error(format!("「{text}」を期間に変換できませんでした。"), text),
    }
}

pub(super) fn to_duration(v: &Value) -> R<Value> {
    Ok(match v {
        Value::Null => Value::Null,
        Value::Duration(_) => v.clone(),
        Value::Text(t) => duration_of(t)?,
        other => match whole(other)? {
            Some(n) => {
                if n.abs() > 999_999_999 {
                    return unsupported();
                }
                Value::Duration(n * DAY_US)
            }
            None => return cannot(other, "期間"),
        },
    })
}

/// レコードの欄（無ければ Python の MError。`r.get(name)`）。
fn field(r: &MRecord, name: &str) -> R<Value> {
    match r.position(name) {
        Some(i) => force(&r.vals[i]),
        None => Err(EvalErr::M(MErr::with_detail(format!("レコードのフィールド「{name}」が見つかりませんでした。"), "Field", name))),
    }
}

pub(super) fn register(r: &mut Reg) {
    // 文化圏の引数は、値より先に評価される（誤りがあれば先に出る）。
    r.add(&["Date.From"], 1, 2, |a| {
        let c = culture_arg(&a[1])?;
        to_date(&force(&a[0])?, &c)
    });
    r.add(&["DateTime.From"], 1, 2, |a| {
        let c = culture_arg(&a[1])?;
        to_datetime(&force(&a[0])?, &c)
    });
    r.add(&["Time.From"], 1, 2, |a| {
        let c = culture_arg(&a[1])?;
        to_time(&force(&a[0])?, &c)
    });
    r.add(&["Time.FromText"], 1, 2, |a| {
        let c = culture_arg(&a[1])?;
        match txt(&force(&a[0])?, "")? {
            None => Ok(Value::Null),
            Some(t) => to_time(&Value::Text(t), &c),
        }
    });
    for (name, want) in [("Date.FromText", super::datetext::Want::Date), ("DateTime.FromText", super::datetext::Want::DateTime)] {
        r.add(&[name], 1, 2, move |a| {
            let Some(t) = txt(&force(&a[0])?, name)? else { return Ok(Value::Null) };
            super::datetext::from_text(&t, &a[1], want)
        });
    }
    r.add(&["Duration.From"], 1, 1, |a| to_duration(&force(&a[0])?));
    r.add(&["Duration.FromText"], 1, 1, |a| match txt(&force(&a[0])?, "")? {
        None => Ok(Value::Null),
        Some(t) => duration_of(&t),
    });
    r.add(&["Duration.ToText"], 1, 2, |a| match force(&a[0])? {
        Value::Null => Ok(Value::Null),
        Value::Duration(us) => Ok(Value::Text(super::datefmt::duration_text(us))),
        _ => unsupported(), // timedelta でなければ AttributeError
    });
    r.add(&["Date.FromRecord"], 1, 1, |a| {
        let rc = rec(&a[0], "")?;
        let name = "Date.FromRecord";
        let y = py_int(name, &field(&rc, "Year")?)?;
        let m = py_int(name, &field(&rc, "Month")?)?;
        let d = py_int(name, &field(&rc, "Day")?)?;
        let (y, m, d) = (c_int(name, &Value::Int(y))?, c_int(name, &Value::Int(m))?, c_int(name, &Value::Int(d))?);
        match check_date(y, m, d) {
            Ok(x) => Ok(Value::Date(x)),
            Err(e) => py_err(name, &e),
        }
    });
}

/// to_logical: 真偽（数は 0 かどうか、文は true・yes／false・no）。
pub(super) fn to_logical(v: &Value) -> R<Value> {
    Ok(match v {
        Value::Null => Value::Null,
        Value::Bool(_) => v.clone(),
        Value::Int(i) => Value::Bool(*i != 0),
        Value::Float(f) => Value::Bool(*f != 0.0),
        Value::Text(t) => {
            let s = t.trim_matches(pychar::isspace).to_lowercase();
            match s.as_str() {
                "true" | "yes" => Value::Bool(true),
                "false" | "no" => Value::Bool(false),
                _ => return data_format_error(format!("「{t}」を true／false に変換できませんでした。"), t),
            }
        }
        other => return m_err(format!("{} を true／false に変換できません。", type_name(other))),
    })
}

/// to_int64: 整数（小数は偶数丸め。NaN・∞は誤り）。
fn to_int64(v: &Value, cult: &Value) -> R<Value> {
    let Some(n) = to_number(v, cult, "整数")? else { return Ok(Value::Null) };
    let Value::Float(f) = n else { return Ok(n) };
    if f.is_nan() || f.is_infinite() {
        let e = MErr::new("整数に変換できない数です。");
        {
            let mut d = e.0.borrow_mut();
            d.reason = "DataFormat.Error".into();
            d.detail = Some(Box::new(Value::Float(f)));
        }
        return Err(EvalErr::M(e));
    }
    match round_number("", &n, &Value::Int(0), &Value::Int(4))? {
        Value::Float(r) if r.abs() < 1.0e38 => Ok(Value::Int(r.trunc() as i128)),
        Value::Int(i) => Ok(Value::Int(i)),
        _ => unsupported(),
    }
}

/// converter(t, cult) で作る変換を、値 1 つに使う（Table.TransformColumnTypes の 1 セル）。失敗は M の誤り（呼ぶ側がセルの誤りにする）。
pub(super) fn convert_to(t: &MType, v: &Value, cult: &Value) -> R<Value> {
    let v = force(v)?;
    let facet = t.facet.as_deref();
    match t.kind.as_str() {
        "text" => Ok(super::datefmt::to_text(&v, cult)?.map_or(Value::Null, Value::Text)),
        "number" => match facet {
            Some("Int64" | "Int32" | "Int16" | "Int8" | "Byte") => to_int64(&v, cult),
            Some("Currency") => match to_number(&v, cult, "数値")? {
                None => Ok(Value::Null),
                Some(n) => round_number("", &n, &Value::Int(4), &Value::Int(4)),
            },
            _ => Ok(to_number(&v, cult, "数値")?.unwrap_or(Value::Null)),
        },
        "date" => to_date(&v, cult),
        "datetime" | "datetimezone" => to_datetime(&v, cult),
        "time" => to_time(&v, cult),
        "duration" => to_duration(&v),
        "logical" => to_logical(&v),
        "any" | "anynonnull" | "null" | "none" => Ok(v),
        k => {
            if !matches!(v, Value::Null) && type_name(&v) != k {
                return m_err(format!("{} を {k} に変換できません。", type_name(&v)));
            }
            Ok(v)
        }
    }
}
