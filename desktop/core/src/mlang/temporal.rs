//! M の日付・日時・タイムゾーン付き日時・時刻・期間の値と、その演算（lib/navi_m.py の date・datetime・time・timedelta の扱い）。
//!
//! Python の標準ライブラリの datetime と同じ決まりで作る。年は 1〜9999、時刻は 1 マイクロ秒の細かさ。期間は 1 マイクロ秒を単位にした整数
//! （Python の timedelta と同じく、日数の大きさは 999999999 まで）。同じにできない入力（小数の期間・大きすぎる値）は Unsupported。

use super::library::{py_err, py_int, Reg};
use super::value::{force, merr, EvalErr, Value, R};
use chrono::{Datelike, Duration as Cd, NaiveDate, NaiveDateTime, NaiveTime, Timelike};
use std::cmp::Ordering;

pub const DAY_US: i128 = 86_400_000_000;
const MAX_DAYS: i128 = 999_999_999;

fn overflow<T>() -> R<T> {
    merr("日付・時間の計算が範囲を超えました。")
}

fn year_ok(d: &NaiveDate) -> bool {
    (1..=9999).contains(&d.year())
}

/// 期間の範囲（日数が 999999999 まで）。超えたら Python は OverflowError → 「範囲を超えました」。
fn dur(us: i128) -> R<Value> {
    if us.div_euclid(DAY_US).abs() > MAX_DAYS {
        return overflow();
    }
    Ok(Value::Duration(us))
}

/// 日付に日数・マイクロ秒を足す（年が 1〜9999 を出たら None）。
fn add_us(t: NaiveDateTime, us: i128) -> Option<NaiveDateTime> {
    let (days, rem) = (us.div_euclid(DAY_US), us.rem_euclid(DAY_US));
    let r = t.checked_add_signed(Cd::days(i64::try_from(days).ok()?))?.checked_add_signed(Cd::microseconds(rem as i64))?;
    year_ok(&r.date()).then_some(r)
}

fn epoch() -> NaiveDateTime {
    NaiveDate::from_ymd_opt(1, 1, 1).and_then(|d| d.and_hms_opt(0, 0, 0)).unwrap_or_default()
}

/// 0001-01-01 からのマイクロ秒（局所の時刻）。
fn local_us(t: &NaiveDateTime) -> i128 {
    us_of_date(&t.date()) + time_us(&t.time())
}

fn time_us(t: &NaiveTime) -> i128 {
    i128::from(t.num_seconds_from_midnight()) * 1_000_000 + i128::from(t.nanosecond() / 1000)
}

/// 瞬間（協定世界時のマイクロ秒）。タイムゾーン付きの比べ方・引き算。
fn instant(t: &NaiveDateTime, off: i32) -> i128 {
    local_us(t) - i128::from(off) * 1_000_000
}

fn us_of_date(d: &NaiveDate) -> i128 {
    i128::from(d.signed_duration_since(epoch().date()).num_days()) * DAY_US
}

/// 同じ種類の値どうしの大小（Python の a < b・a == b）。種類が違えば None。
pub fn cmp(a: &Value, b: &Value) -> Option<Ordering> {
    Some(match (a, b) {
        (Value::Date(x), Value::Date(y)) => x.cmp(y),
        (Value::DateTime(x), Value::DateTime(y)) => x.cmp(y),
        (Value::DateTimeZone(x, p), Value::DateTimeZone(y, q)) => instant(x, *p).cmp(&instant(y, *q)),
        (Value::Time(x), Value::Time(y)) => x.cmp(y),
        (Value::Duration(x), Value::Duration(y)) => x.cmp(y),
        _ => return None,
    })
}

/// 並べ替えの鍵の比べ方（navi_m.sort_key。タイムゾーン付きは timestamp()＝浮動小数）。
pub fn sort_cmp(a: &Value, b: &Value) -> R<Ordering> {
    if let (Value::DateTimeZone(x, p), Value::DateTimeZone(y, q)) = (a, b) {
        let ts = |t: &NaiveDateTime, o: i32| -> R<f64> {
            let us = instant(t, o) - local_us(&unix_epoch());
            if us.unsigned_abs() >= (1u128 << 53) {
                return Err(EvalErr::Unsupported); // 浮動小数に丸めるときの 2 度丸め
            }
            Ok(us as f64 / 1e6)
        };
        return Ok(ts(x, *p)?.partial_cmp(&ts(y, *q)?).unwrap_or(Ordering::Equal));
    }
    Ok(cmp(a, b).unwrap_or(Ordering::Equal))
}

fn unix_epoch() -> NaiveDateTime {
    NaiveDate::from_ymd_opt(1970, 1, 1).and_then(|d| d.and_hms_opt(0, 0, 0)).unwrap_or_default()
}

// ==== 文字にする（Python の str・isoformat） =================================

fn frac(us: u32) -> String {
    if us == 0 {
        String::new()
    } else {
        format!(".{us:06}")
    }
}

fn date_text(d: &NaiveDate) -> String {
    format!("{:04}-{:02}-{:02}", d.year(), d.month(), d.day())
}

fn time_text(t: &NaiveTime) -> String {
    format!("{:02}:{:02}:{:02}{}", t.hour(), t.minute(), t.second(), frac(t.nanosecond() / 1000))
}

fn offset_text(off: i32) -> String {
    let sign = if off < 0 { '-' } else { '+' };
    let o = off.abs();
    let (h, m, s) = (o / 3600, o % 3600 / 60, o % 60);
    if s == 0 {
        format!("{sign}{h:02}:{m:02}")
    } else {
        format!("{sign}{h:02}:{m:02}:{s:02}")
    }
}

/// Python の str(timedelta)。
fn duration_text(us: i128) -> String {
    let (days, rem) = (us.div_euclid(DAY_US), us.rem_euclid(DAY_US));
    let (secs, micro) = (rem / 1_000_000, rem % 1_000_000);
    let (hh, mm, ss) = (secs / 3600, secs % 3600 / 60, secs % 60);
    let mut s = format!("{hh}:{mm:02}:{ss:02}");
    if days != 0 {
        s = format!("{days} day{}, {s}", if days.abs() != 1 { "s" } else { "" });
    }
    if micro != 0 {
        s.push_str(&format!(".{micro:06}"));
    }
    s
}

/// str(v)（誤りの文に値を書くときの形）。日付・時刻の値でなければ None。
pub fn str_of(v: &Value) -> Option<String> {
    Some(match v {
        Value::Date(d) => date_text(d),
        Value::DateTime(t) => format!("{} {}", date_text(&t.date()), time_text(&t.time())),
        Value::DateTimeZone(t, o) => format!("{} {}{}", date_text(&t.date()), time_text(&t.time()), offset_text(*o)),
        Value::Time(t) => time_text(t),
        Value::Duration(us) => duration_text(*us),
        _ => return None,
    })
}

/// isoformat()（突き合わせの出力）。期間は str ではなく、合計のマイクロ秒。
pub fn iso_of(v: &Value) -> Option<String> {
    Some(match v {
        Value::DateTime(t) => format!("{}T{}", date_text(&t.date()), time_text(&t.time())),
        Value::DateTimeZone(t, o) => format!("{}T{}{}", date_text(&t.date()), time_text(&t.time()), offset_text(*o)),
        Value::Duration(us) => us.to_string(),
        other => return str_of(other),
    })
}

// ==== 演算 ==================================================================

fn is_temporal(v: &Value) -> bool {
    matches!(v, Value::Date(_) | Value::DateTime(_) | Value::DateTimeZone(..) | Value::Time(_))
}

/// 日付・時刻に期間を足す（navi_m._add_dur）。
pub(super) fn add_dur(a: &Value, d: i128) -> R<Value> {
    match a {
        Value::Time(t) => {
            // date(2000,1,1) の日時に足して時刻だけを取る。日付の範囲を出たら誤り
            let base = NaiveDate::from_ymd_opt(2000, 1, 1).and_then(|x| x.and_hms_opt(0, 0, 0)).unwrap_or_default();
            let total = time_us(t) + d;
            if add_us(base, total - time_us(t)).is_none() && add_us(base, total).is_none() {
                return overflow();
            }
            let r = total.rem_euclid(DAY_US);
            Ok(Value::Time(
                NaiveTime::from_num_seconds_from_midnight_opt((r / 1_000_000) as u32, ((r % 1_000_000) * 1000) as u32).unwrap_or_default(),
            ))
        }
        Value::DateTime(t) => add_us(*t, d).map(Value::DateTime).map_or_else(overflow, Ok),
        Value::DateTimeZone(t, o) => add_us(*t, d).map(|r| Value::DateTimeZone(r, *o)).map_or_else(overflow, Ok),
        Value::Date(x) => {
            // 日付 + 期間は日付のまま（時刻のぶんは切り捨てる）
            let days = d.div_euclid(DAY_US);
            i64::try_from(days)
                .ok()
                .and_then(|n| x.checked_add_signed(Cd::days(n)))
                .filter(year_ok)
                .map(Value::Date)
                .map_or_else(overflow, Ok)
        }
        _ => Err(EvalErr::Unsupported),
    }
}

/// Python の divmod（商は床、あまりは割る数と同じ向き）。
fn floor_divmod(a: i128, b: i128) -> (i128, i128) {
    let (mut q, mut r) = (a / b, a % b);
    if r != 0 && ((r < 0) != (b < 0)) {
        q -= 1;
        r += b;
    }
    (q, r)
}

/// Python の _divide_and_round（四捨五入。ちょうど半分は偶数へ）。
fn divide_and_round(a: i128, b: i128) -> R<i128> {
    if b == 0 {
        return Err(EvalErr::Unsupported);
    }
    let (mut q, r) = floor_divmod(a, b);
    let r2 = r * 2;
    let greater = if b > 0 { r2 > b } else { r2 < b };
    if greater || (r2 == b && q.rem_euclid(2) == 1) {
        q += 1;
    }
    Ok(q)
}

/// float.as_integer_ratio()（分母が大きすぎる・無限大・NaN は Unsupported）。
fn ratio(f: f64) -> R<(i128, i128)> {
    if !f.is_finite() {
        return Err(EvalErr::Unsupported);
    }
    if f == 0.0 {
        return Ok((0, 1));
    }
    let bits = f.to_bits();
    let (sign, exp, frac) =
        (if bits >> 63 == 1 { -1i128 } else { 1 }, ((bits >> 52) & 0x7ff) as i32, i128::from(bits & ((1u64 << 52) - 1)));
    let (mut m, e) = if exp == 0 { (frac, -1074) } else { (frac | (1i128 << 52), exp - 1075) };
    let mut e = e;
    while m % 2 == 0 && e < 0 {
        m /= 2;
        e += 1;
    }
    if e >= 0 {
        if e > 60 {
            return Err(EvalErr::Unsupported);
        }
        return Ok((sign * (m << e), 1));
    }
    if -e > 60 {
        return Err(EvalErr::Unsupported);
    }
    Ok((sign * m, 1i128 << -e))
}

/// 日付・時刻・期間が絡む四則。そうでなければ None（数どうし・ふつうの誤りは呼び元が決める）。
pub fn arith(op: &str, a: &Value, b: &Value) -> Option<R<Value>> {
    let number = |v: &Value| matches!(v, Value::Int(_) | Value::Float(_));
    Some(match op {
        "+" => match (a, b) {
            (x, Value::Duration(d)) if is_temporal(x) => add_dur(x, *d),
            (Value::Duration(d), x) if is_temporal(x) => add_dur(x, *d),
            (Value::Duration(x), Value::Duration(y)) => dur(x + y),
            _ => return None,
        },
        "-" => match (a, b) {
            (x, Value::Duration(d)) if is_temporal(x) => add_dur(x, -*d),
            (Value::Date(x), Value::Date(y)) => dur(us_of_date(x) - us_of_date(y)),
            (Value::DateTime(x), Value::DateTime(y)) => dur(local_us(x) - local_us(y)),
            (Value::DateTimeZone(x, p), Value::DateTimeZone(y, q)) => dur(instant(x, *p) - instant(y, *q)),
            (Value::Time(x), Value::Time(y)) => dur(time_us(x) - time_us(y)),
            (Value::Duration(x), Value::Duration(y)) => dur(x - y),
            _ => return None,
        },
        "*" => match (a, b) {
            (Value::Duration(d), n) if number(n) => scale(*d, n),
            (n, Value::Duration(d)) if number(n) => scale(*d, n),
            _ => return None,
        },
        "/" => match (a, b) {
            (Value::Duration(d), n) if number(n) => unscale(*d, n),
            (Value::Duration(x), Value::Duration(y)) => {
                if *y == 0 || x.unsigned_abs() >= (1u128 << 53) || y.unsigned_abs() >= (1u128 << 53) {
                    return Some(Err(EvalErr::Unsupported));
                }
                Ok(super::ops::num_of_float(*x as f64 / *y as f64))
            }
            _ => return None,
        },
        _ => return None,
    })
}

/// 期間 × 数。
fn scale(d: i128, n: &Value) -> R<Value> {
    match n {
        Value::Int(k) => dur(d.checked_mul(*k).ok_or(EvalErr::Unsupported)?),
        Value::Float(f) => {
            let (a, b) = ratio(*f)?;
            dur(divide_and_round(a.checked_mul(d).ok_or(EvalErr::Unsupported)?, b)?)
        }
        _ => Err(EvalErr::Unsupported),
    }
}

/// 期間 ÷ 数。
fn unscale(d: i128, n: &Value) -> R<Value> {
    match n {
        Value::Int(k) => dur(divide_and_round(d, *k)?),
        Value::Float(f) => {
            let (a, b) = ratio(*f)?;
            dur(divide_and_round(b.checked_mul(d).ok_or(EvalErr::Unsupported)?, a)?)
        }
        _ => Err(EvalErr::Unsupported),
    }
}

/// date & time → 日時。
pub fn concat(a: &Value, b: &Value) -> Option<Value> {
    match (a, b) {
        (Value::Date(d), Value::Time(t)) => Some(Value::DateTime(NaiveDateTime::new(*d, *t))),
        _ => None,
    }
}

pub fn neg(v: &Value) -> Option<R<Value>> {
    match v {
        Value::Duration(d) => Some(dur(-*d)),
        _ => None,
    }
}

// ==== コンストラクター（#date・#datetime・#datetimezone・#time・#duration） ===============

/// C の int に収まる整数（収まらない場合の OverflowError の文は Python の版に依るので決めない）。
pub(super) fn c_int(fname: &str, v: &Value) -> R<i64> {
    let n = py_int(fname, &force(v)?)?;
    if n.unsigned_abs() >= (1u128 << 31) {
        return Err(EvalErr::Unsupported);
    }
    Ok(n as i64)
}

/// 秒（整数か小数）を、整数の秒とマイクロ秒に分ける。`sec = int(s); us = round((s - sec) * 1e6)`。
fn split_seconds(fname: &str, s: &Value) -> R<(i64, i128)> {
    let s = force(s)?;
    let sec = py_int(fname, &s)?;
    if sec.unsigned_abs() >= (1u128 << 31) {
        return Err(EvalErr::Unsupported);
    }
    let us = match s {
        Value::Int(_) | Value::Bool(_) => 0,
        Value::Float(f) => ((f - sec as f64) * 1e6).round_ties_even() as i128,
        _ => return Err(EvalErr::Unsupported), // 字を整数にした秒の引き算は TypeError
    };
    Ok((sec as i64, us))
}

/// date(y, mo, d) の検査（CPython の check_date_args の順と文）。
pub(super) fn check_date(y: i64, mo: i64, d: i64) -> Result<NaiveDate, String> {
    if !(1..=9999).contains(&y) {
        return Err(format!("year {y} is out of range"));
    }
    if !(1..=12).contains(&mo) {
        return Err("month must be in 1..12".into());
    }
    NaiveDate::from_ymd_opt(y as i32, mo as u32, u32::try_from(d).unwrap_or(0)).ok_or_else(|| "day is out of range for month".to_string())
}

/// time(h, mi, s, us) の検査（check_time_args の順と文）。
fn check_time(h: i64, mi: i64, s: i64, us: i128) -> Result<NaiveTime, String> {
    if !(0..=23).contains(&h) {
        return Err("hour must be in 0..23".into());
    }
    if !(0..=59).contains(&mi) {
        return Err("minute must be in 0..59".into());
    }
    if !(0..=59).contains(&s) {
        return Err("second must be in 0..59".into());
    }
    if !(0..=999_999).contains(&us) {
        return Err("microsecond must be in 0..999999".into());
    }
    NaiveTime::from_hms_micro_opt(h as u32, mi as u32, s as u32, us as u32).ok_or_else(|| "time".to_string())
}

fn make_datetime(fname: &str, a: &[Value]) -> R<NaiveDateTime> {
    let (sec, us) = split_seconds(fname, &a[5])?;
    let (y, mo, d, h, mi) = (c_int(fname, &a[0])?, c_int(fname, &a[1])?, c_int(fname, &a[2])?, c_int(fname, &a[3])?, c_int(fname, &a[4])?);
    let bad = |e: String| -> R<NaiveDateTime> { merr(format!("#datetime: 日時として正しくありません（{e}）。")) };
    let date = match check_date(y, mo, d) {
        Ok(x) => x,
        Err(e) => return bad(e),
    };
    match check_time(h, mi, sec, us) {
        Ok(t) => Ok(NaiveDateTime::new(date, t)),
        Err(e) => bad(e),
    }
}

pub(super) fn register(r: &mut Reg) {
    r.add(&["#date"], 3, 3, |a| {
        let (y, mo, d) = (c_int("#date", &a[0])?, c_int("#date", &a[1])?, c_int("#date", &a[2])?);
        match check_date(y, mo, d) {
            Ok(x) => Ok(Value::Date(x)),
            Err(e) => merr(format!("#date: 日付として正しくありません（{e}）。")),
        }
    });
    r.add(&["#datetime"], 6, 6, |a| Ok(Value::DateTime(make_datetime("#datetime", a)?)));
    r.add(&["#datetimezone"], 8, 8, |a| {
        let t = make_datetime("#datetimezone", a)?;
        let (oh, om) = (c_int("#datetimezone", &a[6])?, c_int("#datetimezone", &a[7])?);
        let minutes = oh * 60 + om;
        if minutes.abs() >= 1440 {
            return Err(EvalErr::Unsupported); // timezone() の誤りの文に repr が入る
        }
        Ok(Value::DateTimeZone(t, (minutes * 60) as i32))
    });
    r.add(&["#time"], 3, 3, |a| {
        let (sec, us) = split_seconds("#time", &a[2])?;
        let h = c_int("#time", &a[0])?;
        if h == 24 {
            return Ok(Value::Time(NaiveTime::default()));
        }
        let mi = c_int("#time", &a[1])?;
        match check_time(h, mi, sec, us) {
            Ok(t) => Ok(Value::Time(t)),
            Err(e) => py_err("#time", &e),
        }
    });
    r.add(&["#duration"], 4, 4, |a| {
        let mut total: i128 = 0;
        for (v, unit) in a.iter().zip([DAY_US, 3_600_000_000, 60_000_000, 1_000_000]) {
            let n = match force(v)? {
                Value::Int(i) => i,
                Value::Bool(b) => i128::from(b),
                _ => return Err(EvalErr::Unsupported), // 小数・字・null は timedelta の丸め・誤りの文が要る
            };
            total = n.checked_mul(unit).and_then(|x| total.checked_add(x)).ok_or(EvalErr::Unsupported)?;
        }
        let days = total.div_euclid(DAY_US);
        if days.abs() > MAX_DAYS {
            if days.abs() >= (1i128 << 62) {
                return Err(EvalErr::Unsupported);
            }
            return py_err("#duration", &format!("days={days}; must have magnitude <= {MAX_DAYS}"));
        }
        Ok(Value::Duration(total))
    });
}
