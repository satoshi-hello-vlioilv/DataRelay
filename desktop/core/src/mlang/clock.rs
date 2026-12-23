//! M の「いま」に依る関数（lib/navi_mlib.py の `_now`）: DateTime.LocalNow・FixedLocalNow、DateTimeZone.LocalNow・FixedLocalNow・UtcNow・FixedUtcNow・From、
//! Date.IsInCurrentMonth・IsInCurrentYear・IsInPreviousMonth、DateTime.IsInPreviousNDays。
//!
//! 「いま」は、固定してあればその時刻（Python の `Host(now=…)` に当たる。試験と下読みで使う）、なければこの PC の現地時刻（秒まで）。
//! 現地時刻の時差は PC の設定（TZ・Windows の地域）に依る。曖昧な時刻（夏時間が終わる 1 時間）は早い方、存在しない時刻は切り替えのあとへ進めて読む。

use super::convert::to_datetime;
use super::datefmt::culture_arg;
use super::library::{py_int, Reg};
use super::value::{force, EvalErr, Value, R};
use chrono::{Datelike, Duration as Cd, Local, NaiveDate, NaiveDateTime, TimeZone, Timelike};
use std::cell::RefCell;

thread_local! {
    static NOW: RefCell<Option<NaiveDateTime>> = const { RefCell::new(None) };
}

/// 「いま」を固定する（None で戻す）。
pub fn set_now(t: Option<NaiveDateTime>) {
    NOW.with(|n| *n.borrow_mut() = t);
}

/// `_now()`: 固定した時刻か、この PC の現地時刻。マイクロ秒は 0。
fn now() -> NaiveDateTime {
    let t = NOW.with(|n| *n.borrow()).unwrap_or_else(|| Local::now().naive_local());
    t.with_nanosecond(0).unwrap_or(t)
}

fn unsupported<T>() -> R<T> {
    Err(EvalErr::Unsupported)
}

/// UTC の瞬間 → この PC の現地の時差（秒）。
pub(super) fn offset_at_utc(u: NaiveDateTime) -> i32 {
    Local.offset_from_utc_datetime(&u).local_minus_utc()
}

/// PC の現地時刻 → UTC の瞬間（Python の `naive.astimezone()`）。
/// 「現地時刻 → 時差」は直接引かず、前後 1 日の時差を候補にして、その時差で UTC に直して引き直したときに同じ時差になる物だけを残す
/// （夏時間の切り替えの境目で、曖昧な時刻は 2 つ残り、存在しない時刻は 0 個になる）。曖昧なら早い方の瞬間（Python の fold=0）、
/// 存在しない時刻は切り替え前の時差で読む（切り替えのあとの時刻に進む）。1 年と 9999 年は、時差を引くと日時に書けなくなりうるので決めない。
fn local_to_utc(t: &NaiveDateTime) -> R<NaiveDateTime> {
    if !(2..=9998).contains(&t.year()) {
        return unsupported();
    }
    let around = [*t - Cd::days(1), *t + Cd::days(1)].map(|u| *t - Cd::seconds(i64::from(offset_at_utc(u))));
    let back = |u: &NaiveDateTime| *u + Cd::seconds(i64::from(offset_at_utc(*u))) == *t;
    Ok(around.into_iter().filter(back).min().unwrap_or(around[0].max(around[1])))
}

fn zoned(t: NaiveDateTime) -> R<Value> {
    let u = local_to_utc(&t)?;
    let off = offset_at_utc(u);
    Ok(Value::DateTimeZone(u + Cd::seconds(i64::from(off)), off))
}

/// 年・月を持つ値（日付・日時・タイムゾーン付き日時）。null は None。それ以外は Python の AttributeError。
fn date_of(v: &Value) -> R<Option<NaiveDate>> {
    match v {
        Value::Null => Ok(None),
        Value::Date(d) => Ok(Some(*d)),
        Value::DateTime(t) | Value::DateTimeZone(t, _) => Ok(Some(t.date())),
        _ => unsupported(),
    }
}

pub(super) fn register(r: &mut Reg) {
    r.add(&["DateTime.LocalNow", "DateTime.FixedLocalNow"], 0, 0, |_| Ok(Value::DateTime(now())));
    r.add(&["DateTimeZone.LocalNow", "DateTimeZone.FixedLocalNow"], 0, 0, |_| zoned(now()));
    r.add(&["DateTimeZone.UtcNow", "DateTimeZone.FixedUtcNow"], 0, 0, |_| Ok(Value::DateTimeZone(local_to_utc(&now())?, 0)));
    r.add(&["DateTimeZone.From"], 1, 2, |a| {
        let c = culture_arg(&a[1])?;
        match to_datetime(&force(&a[0])?, &c)? {
            Value::DateTime(t) => zoned(t),
            other => Ok(other),
        }
    });
    r.add(&["Date.IsInCurrentMonth"], 1, 1, |a| {
        let Some(d) = date_of(&force(&a[0])?)? else { return Ok(Value::Null) };
        let t = now();
        Ok(Value::Bool(d.year() == t.year() && d.month() == t.month()))
    });
    r.add(&["Date.IsInCurrentYear"], 1, 1, |a| {
        let Some(d) = date_of(&force(&a[0])?)? else { return Ok(Value::Null) };
        Ok(Value::Bool(d.year() == now().year()))
    });
    r.add(&["Date.IsInPreviousMonth"], 1, 1, |a| {
        let Some(d) = date_of(&force(&a[0])?)? else { return Ok(Value::Null) };
        let t = now();
        let (y, m) = if t.month() == 1 { (t.year() - 1, 12) } else { (t.year(), t.month() - 1) };
        if y < 1 {
            return unsupported(); // 1 年 1 月の「前の月」は date(0, …) の ValueError
        }
        Ok(Value::Bool(d.year() == y && d.month() == m))
    });
    r.add(&["DateTime.IsInPreviousNDays"], 2, 2, |a| {
        let v = force(&a[0])?;
        let Some(d) = date_of(&v)? else { return Ok(Value::Null) };
        let today = now().date();
        let n = py_int("DateTime.IsInPreviousNDays", &force(&a[1])?)?;
        if n.abs() > 999_999_999 {
            return unsupported();
        }
        let Some(from) = i64::try_from(n)
            .ok()
            .and_then(Cd::try_days)
            .and_then(|c| today.checked_sub_signed(c))
            .filter(|x| (1..=9999).contains(&x.year()))
        else {
            return unsupported(); // 日付の範囲を出る OverflowError の文は関数名つき
        };
        Ok(Value::Bool(from <= d && d < today))
    });
}
