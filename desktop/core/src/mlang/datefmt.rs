//! M の日付・日時・時刻の書式（lib/navi_mconv.py の format_datetime と、文化圏の日付の表）と、それを使う Date.ToText・DateTime.ToText・
//! DateTimeZone.ToText・Time.ToText・Date.DayOfWeekName・Date.MonthName・Text.From（日付・時刻・期間・文・真偽・null。数は数の書式の段）。
//!
//! 書式は .NET の書き方（yyyy/MM/dd・H:mm:ss・tt・'…'・\x）。字句の切り方は Python の正規表現の選択肢の順どおり（最長ではなく先に合った物）。
//! 書式が文字でも null でもない（TypeError・AttributeError になる）入力は Unsupported。

use super::conv::culture_index;
use super::library::Reg;
use super::ops::type_name;
use super::value::{force, merr, EvalErr, MRecord, Value, R};
use chrono::{Datelike, NaiveDate, NaiveDateTime, NaiveTime, Timelike};

pub(super) struct DateCulture {
    d: &'static str,
    long_d: &'static str,
    t: &'static str,
    long_t: &'static str,
    md: &'static str,
    ym: &'static str,
    pub(super) months: [&'static str; 12],
    pub(super) months_abbr: [&'static str; 12],
    days: [&'static str; 7],
    days_abbr: [&'static str; 7],
    am: &'static str,
    pm: &'static str,
}

/// 文化圏の順は conv.rs の CULTURES と同じ（ja-JP・en-US・en-GB・de-DE・fr-FR）。
pub(super) static DATE_CULTURES: [DateCulture; 5] = [
    DateCulture {
        d: "yyyy/MM/dd",
        long_d: "yyyy年M月d日",
        t: "H:mm",
        long_t: "H:mm:ss",
        md: "M月d日",
        ym: "yyyy年M月",
        months: ["1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月"],
        months_abbr: ["1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月"],
        days: ["月曜日", "火曜日", "水曜日", "木曜日", "金曜日", "土曜日", "日曜日"],
        days_abbr: ["月", "火", "水", "木", "金", "土", "日"],
        am: "午前",
        pm: "午後",
    }, // ja-JP
    DateCulture {
        d: "M/d/yyyy",
        long_d: "dddd, MMMM d, yyyy",
        t: "h:mm tt",
        long_t: "h:mm:ss tt",
        md: "MMMM d",
        ym: "MMMM yyyy",
        months: ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"],
        months_abbr: ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"],
        days: ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"],
        days_abbr: ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"],
        am: "AM",
        pm: "PM",
    }, // en-US
    DateCulture {
        d: "dd/MM/yyyy",
        long_d: "dd MMMM yyyy",
        t: "HH:mm",
        long_t: "HH:mm:ss",
        md: "d MMMM",
        ym: "MMMM yyyy",
        months: ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"],
        months_abbr: ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"],
        days: ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"],
        days_abbr: ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"],
        am: "am",
        pm: "pm",
    }, // en-GB
    DateCulture {
        d: "dd.MM.yyyy",
        long_d: "dddd, d. MMMM yyyy",
        t: "HH:mm",
        long_t: "HH:mm:ss",
        md: "d. MMMM",
        ym: "MMMM yyyy",
        months: ["Januar", "Februar", "März", "April", "Mai", "Juni", "Juli", "August", "September", "Oktober", "November", "Dezember"],
        months_abbr: ["Jan", "Feb", "Mär", "Apr", "Mai", "Jun", "Jul", "Aug", "Sep", "Okt", "Nov", "Dez"],
        days: ["Montag", "Dienstag", "Mittwoch", "Donnerstag", "Freitag", "Samstag", "Sonntag"],
        days_abbr: ["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"],
        am: "",
        pm: "",
    }, // de-DE
    DateCulture {
        d: "dd/MM/yyyy",
        long_d: "dddd d MMMM yyyy",
        t: "HH:mm",
        long_t: "HH:mm:ss",
        md: "d MMMM",
        ym: "MMMM yyyy",
        months: ["janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre", "novembre", "décembre"],
        months_abbr: ["janv.", "févr.", "mars.", "avri.", "mai.", "juin.", "juil.", "août.", "sept.", "octo.", "nove.", "déce."],
        days: ["lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche"],
        days_abbr: ["lun.", "mar.", "mer.", "jeu.", "ven.", "sam.", "dim."],
        am: "",
        pm: "",
    }, // fr-FR
];

fn unsupported<T>() -> R<T> {
    Err(EvalErr::Unsupported)
}

/// 日付・日時・時刻の中身（Python の date・datetime・time）。
#[derive(Clone, Copy)]
enum Tv {
    Date(NaiveDate),
    Dt(NaiveDateTime),
    Z(NaiveDateTime, i32),
    Time(NaiveTime),
}

fn temporal(v: &Value) -> Option<Tv> {
    match v {
        Value::Date(d) => Some(Tv::Date(*d)),
        Value::DateTime(t) => Some(Tv::Dt(*t)),
        Value::DateTimeZone(t, o) => Some(Tv::Z(*t, *o)),
        Value::Time(t) => Some(Tv::Time(*t)),
        _ => None,
    }
}

/// 字句。先頭から、Python の正規表現の選択肢を順に試す。
const LITERALS: [&str; 38] = [
    "yyyy", "yyy", "yy", "y", "MMMM", "MMM", "MM", "M", "dddd", "ddd", "dd", "d", "HH", "H", "hh", "h", "mm", "m", "ss", "s", "fffffff",
    "ffffff", "fffff", "ffff", "fff", "ff", "f", "FFF", "FF", "F", "tt", "t", "gg", "g", "zzz", "zz", "z", "K",
];

pub(super) fn next_token(cs: &[char], i: usize) -> usize {
    for lit in LITERALS {
        let n = lit.chars().count();
        if cs.len() - i >= n && cs[i..i + n].iter().copied().eq(lit.chars()) {
            return n;
        }
    }
    let c = cs[i];
    if c == '\'' || c == '"' {
        if let Some(k) = cs[i + 1..].iter().position(|x| *x == c) {
            return k + 2;
        }
    }
    if c == '\\' && i + 1 < cs.len() {
        return 2;
    }
    1
}

fn format_with(c: &DateCulture, idx: usize, v: Tv, fmt: &str) -> String {
    let (d, t) = match v {
        Tv::Date(d) => (d, NaiveTime::default()),
        Tv::Dt(x) | Tv::Z(x, _) => (x.date(), x.time()),
        Tv::Time(t) => (NaiveDate::from_ymd_opt(1, 1, 1).unwrap_or_default(), t),
    };
    let cs: Vec<char> = fmt.chars().collect();
    let (mut out, mut i) = (String::new(), 0);
    let hour12 = if t.hour() % 12 == 0 { 12 } else { t.hour() % 12 };
    while i < cs.len() {
        let n = next_token(&cs, i);
        let tok: String = cs[i..i + n].iter().collect();
        i += n;
        let wd = d.weekday().num_days_from_monday() as usize;
        let ampm = if t.hour() >= 12 { c.pm } else { c.am };
        match tok.as_str() {
            "yyyy" | "yyy" => out.push_str(&format!("{:04}", d.year())),
            "yy" => out.push_str(&format!("{:02}", d.year() % 100)),
            "y" => out.push_str(&(d.year() % 100).to_string()),
            "MMMM" => out.push_str(c.months[d.month0() as usize]),
            "MMM" => out.push_str(c.months_abbr[d.month0() as usize]),
            "MM" => out.push_str(&format!("{:02}", d.month())),
            "M" => out.push_str(&d.month().to_string()),
            "dddd" => out.push_str(c.days[wd]),
            "ddd" => out.push_str(c.days_abbr[wd]),
            "dd" => out.push_str(&format!("{:02}", d.day())),
            "d" => out.push_str(&d.day().to_string()),
            "HH" => out.push_str(&format!("{:02}", t.hour())),
            "H" => out.push_str(&t.hour().to_string()),
            "hh" => out.push_str(&format!("{hour12:02}")),
            "h" => out.push_str(&hour12.to_string()),
            "mm" => out.push_str(&format!("{:02}", t.minute())),
            "m" => out.push_str(&t.minute().to_string()),
            "ss" => out.push_str(&format!("{:02}", t.second())),
            "s" => out.push_str(&t.second().to_string()),
            "tt" => out.push_str(ampm),
            "t" => out.extend(ampm.chars().take(1)),
            "gg" | "g" => out.push_str(if idx == 0 { "西暦" } else { "A.D." }),
            "zzz" | "zz" | "z" | "K" => {
                if let Tv::Z(_, off) = v {
                    let mins = i64::from(off).div_euclid(60);
                    let sign = if mins >= 0 { '+' } else { '-' };
                    let mins = mins.abs();
                    if tok == "zzz" || tok == "K" {
                        out.push_str(&format!("{sign}{:02}:{:02}", mins / 60, mins % 60));
                    } else {
                        out.push_str(&format!("{sign}{:02}", mins / 60));
                    }
                }
            }
            s if s.starts_with('f') || s.starts_with('F') => {
                let digits: String = format!("{:06}0", t.nanosecond() / 1000).chars().take(s.len()).collect();
                out.push_str(if s.starts_with('F') { digits.trim_end_matches('0') } else { &digits });
            }
            s if s.chars().count() >= 2 && (s.starts_with('\'') || s.starts_with('"')) => {
                let inner: Vec<char> = s.chars().collect();
                out.extend(&inner[1..inner.len() - 1]);
            }
            s if s.chars().count() == 2 && s.starts_with('\\') => out.extend(s.chars().skip(1)),
            other => out.push_str(other),
        }
    }
    out
}

/// format_datetime(v, fmt, cult)。fmt は null か文（空も既定）。
fn format_temporal(v: Tv, fmt: &Value, cult: &Value) -> R<String> {
    let idx = culture_index(cult);
    let c = &DATE_CULTURES[idx];
    let fmt = match fmt {
        Value::Null => "",
        Value::Text(s) => s.as_str(),
        _ => return unsupported(),
    };
    let default = || match v {
        Tv::Dt(_) | Tv::Z(..) => format!("{} {}", c.d, c.long_t),
        Tv::Date(_) => c.d.to_string(),
        Tv::Time(_) => c.long_t.to_string(),
    };
    let mut f = if fmt.is_empty() { default() } else { fmt.to_string() };
    if f.chars().count() == 1 {
        let std = match f.as_str() {
            "d" => Some(c.d.to_string()),
            "D" => Some(c.long_d.to_string()),
            "t" => Some(c.t.to_string()),
            "T" => Some(c.long_t.to_string()),
            "g" => Some(format!("{} {}", c.d, c.t)),
            "G" => Some(format!("{} {}", c.d, c.long_t)),
            "f" => Some(format!("{} {}", c.long_d, c.t)),
            "F" => Some(format!("{} {}", c.long_d, c.long_t)),
            "M" | "m" => Some(c.md.to_string()),
            "Y" | "y" => Some(c.ym.to_string()),
            "s" => Some("yyyy'-'MM'-'dd'T'HH':'mm':'ss".into()),
            "u" => Some("yyyy'-'MM'-'dd HH':'mm':'ss'Z'".into()),
            "o" | "O" => Some("yyyy'-'MM'-'dd'T'HH':'mm':'ss'.'fffffff".into()),
            _ => None,
        };
        if let Some(s) = std {
            f = s;
        }
    }
    Ok(format_with(c, idx, v, &f))
}

/// 期間の文字（format_duration）。
pub(super) fn duration_text(us: i128) -> String {
    const DAY: i128 = 86_400_000_000;
    let sign = if us < 0 { "-" } else { "" };
    let a = us.abs();
    let (days, rem) = (a / DAY, a % DAY);
    let (h, mi, se, micro) = (rem / 3_600_000_000, rem % 3_600_000_000 / 60_000_000, rem % 60_000_000 / 1_000_000, rem % 1_000_000);
    let frac = if micro != 0 { format!(".{micro:06}0") } else { String::new() };
    if days != 0 {
        format!("{sign}{days}.{h:02}:{mi:02}:{se:02}{frac}")
    } else {
        format!("{sign}{h:02}:{mi:02}:{se:02}{frac}")
    }
}

/// to_text（Text.From）。数は数の書式の段（Unsupported）。null は null。
pub(super) fn to_text(v: &Value, cult: &Value) -> R<Option<String>> {
    match v {
        Value::Null => Ok(None),
        Value::Text(s) => Ok(Some(s.clone())),
        Value::Bool(b) => Ok(Some((if *b { "true" } else { "false" }).into())),
        Value::Int(_) | Value::Float(_) => Ok(Some(super::numfmt::number_text(v, cult)?)),
        Value::Duration(us) => Ok(Some(duration_text(*us))),
        Value::Binary(b) => Ok(Some(super::binary::b64encode(&b.data()?))),
        other => match temporal(other) {
            Some(t) => Ok(Some(format_temporal(t, &Value::Null, cult)?)),
            None => merr(format!("{} を文字に変換できません。", type_name(other))),
        },
    }
}

/// C.options: 書式の引数 → (書式, 文化圏)。レコードなら Format・Culture の欄。
pub(super) fn options(v: &Value) -> R<(Value, Value)> {
    match force(v)? {
        Value::Record(r) => Ok((field(&r, "Format")?, field(&r, "Culture")?)),
        other => Ok((other, Value::Null)),
    }
}

fn field(r: &MRecord, name: &str) -> R<Value> {
    r.position(name).map_or(Ok(Value::Null), |i| force(&r.vals[i]))
}

/// _culture: 文化圏の引数（名前の文か [Culture = "…"] のレコード）。
pub(super) fn culture_arg(v: &Value) -> R<Value> {
    match force(v)? {
        Value::Record(r) => field(&r, "Culture"),
        other => Ok(other),
    }
}

/// Python の真偽（`a or b` の判定）。数・文・真偽・null だけ。ほかは Unsupported。
pub(super) fn py_truthy(v: &Value) -> R<bool> {
    Ok(match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Int(i) => *i != 0,
        Value::Float(f) => *f != 0.0,
        Value::Text(s) => !s.is_empty(),
        Value::List(l) => !l.is_empty(),
        _ => return unsupported(),
    })
}

/// 日付の部分（日付・日時・タイムゾーン付き日時。null は None。時刻などは Python が AttributeError なので Unsupported）。
fn day_of(v: &Value) -> R<Option<NaiveDate>> {
    match v {
        Value::Null => Ok(None),
        Value::Date(d) => Ok(Some(*d)),
        Value::DateTime(x) | Value::DateTimeZone(x, _) => Ok(Some(x.date())),
        _ => unsupported(),
    }
}

fn to_text_fn(a: &[Value]) -> R<Value> {
    let v = force(&a[0])?;
    let Some(t) = temporal(&v) else {
        return if matches!(v, Value::Null) { Ok(Value::Null) } else { unsupported() };
    };
    let (f, c2) = options(&a[1])?;
    let cv = culture_arg(&a[2])?;
    let pick = if py_truthy(&cv)? { cv } else { c2 };
    Ok(Value::Text(format_temporal(t, &f, &pick)?))
}

pub(super) fn register(r: &mut Reg) {
    r.add(&["Date.ToText", "DateTime.ToText", "DateTimeZone.ToText", "Time.ToText"], 1, 3, to_text_fn);
    r.add(&["Date.DayOfWeekName"], 1, 2, |a| {
        let v = force(&a[0])?;
        let cv = culture_arg(&a[1])?;
        Ok(day_of(&v)?.map_or(Value::Null, |d| {
            Value::Text(DATE_CULTURES[culture_index(&cv)].days[d.weekday().num_days_from_monday() as usize].into())
        }))
    });
    r.add(&["Date.MonthName"], 1, 2, |a| {
        let v = force(&a[0])?;
        let cv = culture_arg(&a[1])?;
        Ok(day_of(&v)?.map_or(Value::Null, |d| Value::Text(DATE_CULTURES[culture_index(&cv)].months[d.month0() as usize].into())))
    });
    r.add(&["Text.From"], 1, 2, |a| {
        let cv = culture_arg(&a[1])?;
        Ok(to_text(&force(&a[0])?, &cv)?.map_or(Value::Null, Value::Text))
    });
}
