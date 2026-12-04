//! M の日付・日時・時刻・期間の部品の取り出しと、暦の計算（段 6 の第 8 回）。lib/navi_mlib.py の `_part` 群と Date.Add*・DayOfWeek 系・
//! StartOf*／EndOf*・ToRecord。
//!
//! 現在の時刻（IsInCurrent* など）・文化圏（曜日・月の名前）・文字との変換は、まだ（別の回）。Python が型の違い（Time に Date.Year など）で
//! AttributeError を出す入力、年が 1〜9999 を出る計算は、誤りの文を Python と同じにできないので Unsupported。

use super::library::{py_err, py_int, Reg};
use super::ops::{num_of_float, type_name};
use super::temporal::DAY_US;
use super::value::{force, merr, EvalErr, MRecord, Value, R};
use chrono::{Datelike, Duration as Cd, NaiveDate, NaiveDateTime, NaiveTime, Timelike};

const TWO53: i128 = 1 << 53;

/// 日付・日時・タイムゾーン付き日時（Python では date と datetime〈tzinfo の有無〉）。
#[derive(Clone, Copy)]
enum Dl {
    D(NaiveDate),
    Dt(NaiveDateTime),
    Z(NaiveDateTime, i32),
}

impl Dl {
    fn date(&self) -> NaiveDate {
        match self {
            Dl::D(d) => *d,
            Dl::Dt(t) | Dl::Z(t, _) => t.date(),
        }
    }
    fn is_dt(&self) -> bool {
        !matches!(self, Dl::D(_))
    }
    /// `_keep_kind`: 日付なら日付、日時なら同じ時刻・同じ時差で日付だけ替える。
    fn keep(&self, d: NaiveDate) -> Value {
        match self {
            Dl::D(_) => Value::Date(d),
            Dl::Dt(t) => Value::DateTime(NaiveDateTime::new(d, t.time())),
            Dl::Z(t, o) => Value::DateTimeZone(NaiveDateTime::new(d, t.time()), *o),
        }
    }
    /// 時差を捨てた「その日の頭」（datetime(y, m, d)）。
    fn midnight(d: NaiveDate) -> Value {
        Value::DateTime(NaiveDateTime::new(d, NaiveTime::default()))
    }
    /// `_end_of`: 日付はそのまま、日時は時差なしのその日の終わり。
    fn end(&self, d: NaiveDate) -> Value {
        match self {
            Dl::D(_) => Value::Date(d),
            _ => Value::DateTime(NaiveDateTime::new(d, NaiveTime::from_hms_micro_opt(23, 59, 59, 999_999).unwrap_or_default())),
        }
    }
}

fn unsupported<T>() -> R<T> {
    Err(EvalErr::Unsupported)
}

/// 日付か日時か null。それ以外は Unsupported（Python は AttributeError）。
fn dl(v: &Value) -> R<Option<Dl>> {
    match force(v)? {
        Value::Null => Ok(None),
        Value::Date(d) => Ok(Some(Dl::D(d))),
        Value::DateTime(t) => Ok(Some(Dl::Dt(t))),
        Value::DateTimeZone(t, o) => Ok(Some(Dl::Z(t, o))),
        _ => unsupported(),
    }
}

/// `_date_like`: 日付か日時か null。それ以外は M の誤り。
fn date_like(v: &Value, fname: &str) -> R<Option<Dl>> {
    let v = force(v)?;
    match v {
        Value::Null | Value::Date(_) | Value::DateTime(_) | Value::DateTimeZone(..) => dl(&v),
        other => merr(format!("{fname} には日付か日時を渡します（{} が渡されました）。", type_name(&other))),
    }
}

fn ymd(y: i64, m: u32, d: u32) -> R<NaiveDate> {
    if !(1..=9999).contains(&y) {
        return unsupported();
    }
    NaiveDate::from_ymd_opt(y as i32, m, d).map_or_else(unsupported, Ok)
}

/// `_days_in_month`: Python は「翌月の頭」を date(...) で作るので、その年が 1〜9999 を出れば ValueError（12 月は翌年）。
fn days_in_month(fname: &str, y: i128, m: u32) -> R<u32> {
    let ny = y + i128::from(m == 12);
    if ny.unsigned_abs() >= (1u128 << 31) {
        return unsupported(); // C の int を超える年の OverflowError の文は Python の版に依る
    }
    if !(1..=9999).contains(&ny) {
        return py_err(fname, &format!("year {ny} is out of range"));
    }
    let nm = m % 12 + 1;
    NaiveDate::from_ymd_opt(ny as i32, nm, 1).and_then(|n| n.pred_opt()).map_or_else(unsupported, |d| Ok(d.day()))
}

fn is_leap(y: i32) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

/// 日数を足す（timedelta の日数は 999999999 まで。結果の年は 1〜9999）。
fn add_days(d: NaiveDate, n: i128) -> R<NaiveDate> {
    if n.abs() > 999_999_999 {
        return unsupported();
    }
    let r = d.checked_add_signed(Cd::days(n as i64)).map_or_else(unsupported, Ok)?;
    if !(1..=9999).contains(&r.year()) {
        return unsupported();
    }
    Ok(r)
}

fn add_to(v: &Dl, n: i128) -> R<Value> {
    Ok(match v {
        Dl::D(d) => Value::Date(add_days(*d, n)?),
        Dl::Dt(t) => Value::DateTime(NaiveDateTime::new(add_days(t.date(), n)?, t.time())),
        Dl::Z(t, o) => Value::DateTimeZone(NaiveDateTime::new(add_days(t.date(), n)?, t.time()), *o),
    })
}

/// `_add_months`: 月末は縮める。
fn add_months(fname: &str, v: &Dl, n: i128) -> R<Value> {
    let d = v.date();
    let mo = i128::from(d.month()) - 1 + n;
    let y = i128::from(d.year()) + mo.div_euclid(12);
    let m = mo.rem_euclid(12) as u32 + 1;
    let last = days_in_month(fname, y, m)?;
    Ok(v.keep(ymd(y as i64, m, d.day().min(last))?))
}

fn m_weekday(d: &NaiveDate) -> i128 {
    i128::from(d.weekday().num_days_from_sunday())
}

/// 週の最初の曜日の引数（null は 0）。
fn first_day(fname: &str, v: &Value) -> R<i128> {
    match force(v)? {
        Value::Null => Ok(0),
        other => py_int(fname, &other),
    }
}

fn start_of_week(v: &Dl, back: i128) -> R<Value> {
    let d = add_days(v.date(), -back)?;
    Ok(if v.is_dt() { Dl::midnight(d) } else { Value::Date(d) })
}

fn second_value(t: &NaiveTime) -> Value {
    num_of_float(f64::from(t.second()) + f64::from(t.nanosecond() / 1000) / 1e6)
}

/// 時・分・秒を持つ値（時刻・日時・タイムゾーン付き日時）。日付は AttributeError。
#[derive(Clone, Copy)]
enum Clk {
    T(NaiveTime),
    Dt(NaiveDateTime),
    Z(NaiveDateTime, i32),
}

impl Clk {
    fn time(&self) -> NaiveTime {
        match self {
            Clk::T(t) => *t,
            Clk::Dt(t) | Clk::Z(t, _) => t.time(),
        }
    }
}

fn clock(v: &Value) -> R<Option<Clk>> {
    match force(v)? {
        Value::Null => Ok(None),
        Value::Time(t) => Ok(Some(Clk::T(t))),
        Value::DateTime(t) => Ok(Some(Clk::Dt(t))),
        Value::DateTimeZone(t, o) => Ok(Some(Clk::Z(t, o))),
        _ => unsupported(),
    }
}

fn duration(v: &Value) -> R<Option<i128>> {
    match force(v)? {
        Value::Null => Ok(None),
        Value::Duration(us) => Ok(Some(us)),
        _ => unsupported(),
    }
}

/// total_seconds()（整数 / 10**6 は 1 回だけ丸める。2^53 以上の整数は 2 度丸めになるので回す）。
fn total_seconds(us: i128) -> R<f64> {
    if us.abs() >= TWO53 {
        return unsupported();
    }
    Ok(us as f64 / 1e6)
}

fn int(n: i128) -> Value {
    Value::Int(n)
}

/// 日付の部品を 1 つ返す関数（null は null）。
fn part(r: &mut Reg, name: &'static str, f: impl Fn(&Dl) -> R<Value> + 'static) {
    r.add(&[name], 1, 1, move |a| dl(&a[0])?.map_or(Ok(Value::Null), |v| f(&v)));
}

fn clock_part(r: &mut Reg, name: &'static str, f: impl Fn(&Clk) -> R<Value> + 'static) {
    r.add(&[name], 1, 1, move |a| clock(&a[0])?.map_or(Ok(Value::Null), |v| f(&v)));
}

fn duration_part(r: &mut Reg, name: &'static str, f: impl Fn(i128) -> R<Value> + 'static) {
    r.add(&[name], 1, 1, move |a| duration(&a[0])?.map_or(Ok(Value::Null), &f));
}

fn quarter_first(m: u32) -> u32 {
    (m - 1) / 3 * 3 + 1
}

fn register_parts(r: &mut Reg) {
    part(r, "Date.Year", |v| Ok(int(v.date().year().into())));
    part(r, "Date.Month", |v| Ok(int(v.date().month().into())));
    part(r, "Date.Day", |v| Ok(int(v.date().day().into())));
    part(r, "Date.DayOfYear", |v| Ok(int(v.date().ordinal().into())));
    part(r, "Date.QuarterOfYear", |v| Ok(int(((v.date().month() - 1) / 3 + 1).into())));
    part(r, "Date.DaysInMonth", |v| Ok(int(days_in_month("Date.DaysInMonth", v.date().year().into(), v.date().month())?.into())));
    part(r, "Date.IsLeapYear", |v| Ok(Value::Bool(is_leap(v.date().year()))));
    part(r, "Date.StartOfMonth", |v| {
        let d = v.date();
        let s = ymd(d.year().into(), d.month(), 1)?;
        Ok(if v.is_dt() { Dl::midnight(s) } else { Value::Date(s) })
    });
    part(r, "Date.StartOfYear", |v| {
        let s = ymd(v.date().year().into(), 1, 1)?;
        Ok(if v.is_dt() { Dl::midnight(s) } else { Value::Date(s) })
    });
    part(r, "Date.StartOfQuarter", |v| {
        let d = v.date();
        let s = ymd(d.year().into(), quarter_first(d.month()), 1)?;
        Ok(if v.is_dt() { Dl::midnight(s) } else { Value::Date(s) })
    });
    part(r, "Date.StartOfDay", |v| Ok(if v.is_dt() { Dl::midnight(v.date()) } else { Value::Date(v.date()) }));
    part(r, "Date.EndOfMonth", |v| {
        let d = v.date();
        Ok(v.end(ymd(d.year().into(), d.month(), days_in_month("Date.EndOfMonth", d.year().into(), d.month())?)?))
    });
    part(r, "Date.EndOfYear", |v| Ok(v.end(ymd(v.date().year().into(), 12, 31)?)));
    part(r, "Date.EndOfQuarter", |v| {
        let d = v.date();
        let m = quarter_first(d.month()) + 2;
        Ok(v.end(ymd(d.year().into(), m, days_in_month("Date.EndOfQuarter", d.year().into(), m)?)?))
    });
    part(r, "Date.EndOfDay", |v| Ok(v.end(v.date())));
    part(r, "DateTime.Date", |v| Ok(Value::Date(v.date())));
    r.add(&["DateTime.Time"], 1, 1, |a| match force(&a[0])? {
        Value::Null => Ok(Value::Null),
        Value::Date(_) => Ok(Value::Time(NaiveTime::default())),
        Value::DateTime(t) | Value::DateTimeZone(t, _) => Ok(Value::Time(t.time())),
        _ => unsupported(),
    });
    r.add(&["DateTimeZone.RemoveZone"], 1, 1, |a| match force(&a[0])? {
        Value::Null => Ok(Value::Null),
        Value::DateTime(t) | Value::DateTimeZone(t, _) => Ok(Value::DateTime(t)),
        _ => unsupported(),
    });
    r.add(&["DateTimeZone.ZoneHours"], 1, 1, |a| match force(&a[0])? {
        Value::Null => Ok(Value::Null),
        Value::DateTime(_) | Value::Time(_) => Ok(Value::Null),
        Value::DateTimeZone(_, o) => Ok(int(i128::from(o).div_euclid(3600))),
        _ => unsupported(),
    });
    clock_part(r, "Time.Hour", |c| Ok(int(c.time().hour().into())));
    clock_part(r, "Time.Minute", |c| Ok(int(c.time().minute().into())));
    clock_part(r, "Time.Second", |c| Ok(second_value(&c.time())));
    clock_part(r, "Time.StartOfHour", |c| {
        let cut = |t: NaiveDateTime| t.date().and_hms_opt(t.hour(), 0, 0).unwrap_or(t);
        Ok(match c {
            Clk::T(t) => Value::Time(NaiveTime::from_hms_opt(t.hour(), 0, 0).unwrap_or(*t)),
            Clk::Dt(t) => Value::DateTime(cut(*t)),
            Clk::Z(t, o) => Value::DateTimeZone(cut(*t), *o),
        })
    });
}

fn register_durations(r: &mut Reg) {
    let sign = |us: i128| if us >= 0 { 1 } else { -1 };
    duration_part(r, "Duration.Days", move |us| Ok(int(sign(us) * (us.abs() / DAY_US))));
    duration_part(r, "Duration.Hours", move |us| Ok(int(sign(us) * (us.abs() % DAY_US / 3_600_000_000))));
    duration_part(r, "Duration.Minutes", move |us| Ok(int(sign(us) * (us.abs() % 3_600_000_000 / 60_000_000))));
    duration_part(r, "Duration.Seconds", move |us| {
        let a = us.abs() % 60_000_000;
        let secs = (a / 1_000_000) as f64 + (a % 1_000_000) as f64 / 1e6;
        Ok(num_of_float(secs * sign(us) as f64))
    });
    duration_part(r, "Duration.TotalDays", |us| Ok(num_of_float(total_seconds(us)? / 86400.0)));
    duration_part(r, "Duration.TotalHours", |us| Ok(num_of_float(total_seconds(us)? / 3600.0)));
    duration_part(r, "Duration.TotalMinutes", |us| Ok(num_of_float(total_seconds(us)? / 60.0)));
    duration_part(r, "Duration.TotalSeconds", |us| Ok(num_of_float(total_seconds(us)?)));
}

fn register_arith(r: &mut Reg) {
    for (name, per) in [("Date.AddDays", 1), ("Date.AddWeeks", 7)] {
        r.add(&[name], 2, 2, move |a| {
            let Some(v) = date_like(&a[0], name)? else { return Ok(Value::Null) };
            let n = py_int(name, &force(&a[1])?)?;
            add_to(&v, n * per)
        });
    }
    for (name, per) in [("Date.AddMonths", 1), ("Date.AddQuarters", 3), ("Date.AddYears", 12)] {
        r.add(&[name], 2, 2, move |a| {
            let Some(v) = date_like(&a[0], name)? else { return Ok(Value::Null) };
            let n = py_int(name, &force(&a[1])?)?;
            add_months(name, &v, n * per)
        });
    }
    r.add(&["Date.DayOfWeek"], 1, 2, |a| {
        let Some(v) = dl(&a[0])? else { return Ok(Value::Null) };
        let f = first_day("Date.DayOfWeek", &a[1])?;
        Ok(int((m_weekday(&v.date()) - f).rem_euclid(7)))
    });
    r.add(&["Date.WeekOfYear"], 1, 2, |a| {
        let Some(v) = dl(&a[0])? else { return Ok(Value::Null) };
        let f = first_day("Date.WeekOfYear", &a[1])?;
        let d = v.date();
        let jan1 = ymd(d.year().into(), 1, 1)?;
        let offset = (m_weekday(&jan1) - f).rem_euclid(7);
        Ok(int((i128::from(d.ordinal()) - 1 + offset) / 7 + 1))
    });
    r.add(&["Date.WeekOfMonth"], 1, 2, |a| {
        let Some(v) = dl(&a[0])? else { return Ok(Value::Null) };
        let f = first_day("Date.WeekOfMonth", &a[1])?;
        let d = v.date();
        let first = ymd(d.year().into(), d.month(), 1)?;
        let offset = (m_weekday(&first) - f).rem_euclid(7);
        Ok(int((i128::from(d.day()) - 1 + offset) / 7 + 1))
    });
    r.add(&["Date.StartOfWeek"], 1, 2, |a| {
        let Some(v) = dl(&a[0])? else { return Ok(Value::Null) };
        let f = first_day("Date.StartOfWeek", &a[1])?;
        start_of_week(&v, (m_weekday(&v.date()) - f).rem_euclid(7))
    });
    r.add(&["Date.EndOfWeek"], 1, 2, |a| {
        let Some(v) = dl(&a[0])? else { return Ok(Value::Null) };
        let f = first_day("Date.EndOfWeek", &a[1])?;
        let start = match start_of_week(&v, (m_weekday(&v.date()) - f).rem_euclid(7))? {
            Value::Date(d) => d,
            Value::DateTime(t) => t.date(),
            _ => return unsupported(),
        };
        Ok(v.end(add_days(start, 6)?))
    });
}

fn record(pairs: Vec<(&str, Value)>) -> Value {
    Value::Record(MRecord::of(pairs.into_iter().map(|(n, v)| (n.to_string(), v)).collect()))
}

fn register_records(r: &mut Reg) {
    r.add(&["Date.ToRecord"], 1, 1, |a| match dl(&a[0])? {
        Some(v) => {
            let d = v.date();
            Ok(record(vec![("Year", int(d.year().into())), ("Month", int(d.month().into())), ("Day", int(d.day().into()))]))
        }
        None => unsupported(), // None.year は AttributeError
    });
    r.add(&["DateTime.ToRecord"], 1, 1, |a| match force(&a[0])? {
        Value::DateTime(t) | Value::DateTimeZone(t, _) => Ok(record(vec![
            ("Year", int(t.year().into())),
            ("Month", int(t.month().into())),
            ("Day", int(t.day().into())),
            ("Hour", int(t.hour().into())),
            ("Minute", int(t.minute().into())),
            ("Second", second_value(&t.time())),
        ])),
        _ => unsupported(),
    });
    r.add(&["Time.ToRecord"], 1, 1, |a| match clock(&a[0])? {
        Some(c) => {
            let t = c.time();
            Ok(record(vec![("Hour", int(t.hour().into())), ("Minute", int(t.minute().into())), ("Second", second_value(&t))]))
        }
        None => unsupported(),
    });
}

pub(super) fn register(r: &mut Reg) {
    register_parts(r);
    register_durations(r);
    register_arith(r);
    register_records(r);
}
