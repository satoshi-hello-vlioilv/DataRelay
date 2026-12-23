//! Excel のブック（.xlsx・.xlsm）を読む（lib/navi_mxlsx.py の速い読み口と、lib/navi_msource.py の Excel.Workbook・Excel.CurrentWorkbook）。
//!
//! Python は、ブックの中の XML を直接読む速い読み口（navi_mxlsx）で読み、その形で読めないブックだけ openpyxl で読む。
//! ここは速い読み口だけを移す。速い読み口が読まない形（Strict Open XML・部品の欠け・壊れた ZIP や XML など）は、
//! Python が openpyxl に任せるので、ここでも Unsupported を返して Python へ回す。
//! openpyxl の関数（日付の書式の判定・シリアル値の変換・ISO 8601 の読み・名前付き範囲の解釈）は、同じ結果になるよう写してある。
//! 同じと言い切れない形（数の書き方の揺れ・非 ASCII の数字・複雑な式の名前付き範囲など）も Unsupported。
//!
//! 下読みの行数の上限（Host.row_cap）は、まだ無い（Python の Host も、下読みの道具からしか渡さない）。

use super::datefmt::py_truthy;
use super::host;
use super::library::Reg;
use super::ops::type_name;
use super::parse::MType;
use super::table::promote_headers;
use super::value::{force, merr, EvalErr, MErr, MTable, Thunk, Value, R};
use super::xmlmini::{parse, read_element, El, Ev, Reader};
use super::zipmini::Zip;
use chrono::{Datelike, Duration as Cd, NaiveDate, NaiveDateTime, NaiveTime, Timelike};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

fn unsupported<T>() -> R<T> {
    Err(EvalErr::Unsupported)
}

const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

fn ns(tag: &str) -> String {
    format!("{{{MAIN}}}{tag}")
}

/// この読み口が作るセルの値（navi_mxlsx の None・int・float・str・bool・日時・XError）。
#[derive(Debug, Clone, PartialEq)]
enum Cell {
    Null,
    Int(i128),
    Float(f64),
    Str(String),
    Bool(bool),
    DateTime(NaiveDateTime),
    Date(NaiveDate),
    Time(NaiveTime),
    /// 時間の長さ（マイクロ秒）
    Span(i128),
    /// 誤りのセル（#N/A など）
    Err(String),
}

type Row = (i64, Vec<(i64, Cell)>);
/// 日付の書式を持つセルの書式番号と、時間の長さの書式を持つ物
type DateStyles = (HashSet<i64>, HashSet<i64>);
/// 使っている範囲（行・列の最小と最大。空なら全部 None）
type RowKey = (String, Option<i64>);
type Used = (Option<i64>, Option<i64>, Option<i64>, Option<i64>);

// ---- Python の int()・文字の決まり ----------------------------------------------------

/// Python の int(s)。読めなければ None（ValueError）。非 ASCII の数字・空白は決まらないので Unsupported。
pub(super) fn py_int(s: &str) -> R<Option<i128>> {
    let s = crate::pyish::ascii_number(s);
    let t = s.trim_matches(|c: char| matches!(c, ' ' | '\t' | '\n' | '\x0b' | '\x0c' | '\r' | '\x1c'..='\x1f'));
    let (neg, d) = match t.as_bytes().first() {
        Some(b'-') => (true, &t[1..]),
        Some(b'+') => (false, &t[1..]),
        _ => (false, t),
    };
    let bytes = d.as_bytes();
    if bytes.is_empty() || !bytes[0].is_ascii_digit() || !bytes[bytes.len() - 1].is_ascii_digit() || d.contains("__") {
        return Ok(None);
    }
    if !bytes.iter().all(|b| b.is_ascii_digit() || *b == b'_') {
        return Ok(None);
    }
    let digits: String = d.chars().filter(|c| *c != '_').collect();
    let n: i128 = digits.parse().map_err(|_| EvalErr::Unsupported)?;
    Ok(Some(if neg { -n } else { n }))
}

/// Python の float(s) が読む、ふつうの形（符号・数字・小数点・指数）だけ。空白・下線・inf・nan は Unsupported 側。
fn plain_float(s: &str) -> Option<f64> {
    let b = s.as_bytes();
    let mut i = 0;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        i += 1;
    }
    let (ds, mut n_int) = (i, 0);
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
        n_int += 1;
    }
    let mut n_frac = 0;
    if i < b.len() && b[i] == b'.' {
        i += 1;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
            n_frac += 1;
        }
    }
    if n_int + n_frac == 0 || ds > b.len() {
        return None;
    }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        i += 1;
        if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
            i += 1;
        }
        let es = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if i == es {
            return None;
        }
    }
    if i != b.len() {
        return None;
    }
    s.parse::<f64>().ok()
}

// ---- 部品の場所・セルの場所 ----------------------------------------------------------

/// navi_mxlsx.part: ブックの中の部品の場所。
fn part(base: &str, target: Option<&str>) -> String {
    let target = target.unwrap_or("");
    if target.starts_with('/') {
        return target.trim_start_matches('/').to_string();
    }
    let mut parts: Vec<&str> = if base.is_empty() { Vec::new() } else { base.split('/').collect() };
    for seg in target.split('/') {
        if seg == ".." {
            parts.pop();
        } else if !seg.is_empty() && seg != "." {
            parts.push(seg);
        }
    }
    parts.join("/")
}

/// navi_mxlsx.col_index: 'AB12' → 28（数字の前の英字だけを見る）。
fn col_index(r: &str) -> R<i64> {
    if !r.is_ascii() {
        return unsupported();
    }
    let mut n: i64 = 0;
    for (k, ch) in r.bytes().enumerate() {
        if ch < 65 {
            break;
        }
        if k > 10 {
            return unsupported();
        }
        n = n * 26 + if ch > 96 { i64::from(ch) - 96 } else { i64::from(ch) - 64 };
    }
    Ok(n)
}

fn row_of(r: &str) -> R<Option<i128>> {
    let i = r.bytes().take_while(|b| b.is_ascii_alphabetic()).count();
    if i >= r.len() {
        return Ok(None);
    }
    match py_int(&r[i..])? {
        Some(n) => Ok(Some(n)),
        None => unsupported(), // int() の ValueError（Python は落ちる）
    }
}

/// navi_mxlsx.parse_ref: 'A1:G9' → (1, 1, 9, 7)。範囲でなければ None。
fn parse_ref(r: Option<&str>) -> R<Option<(i64, i64, i64, i64)>> {
    let r = r.unwrap_or("").replace('$', "");
    if !r.is_ascii() {
        return unsupported();
    }
    let Some((a, b)) = r.split_once(':') else { return Ok(None) };
    let (r1, r2) = (row_of(a)?, row_of(b)?);
    let (Some(r1), Some(r2)) = (r1.filter(|n| *n != 0), r2.filter(|n| *n != 0)) else { return Ok(None) };
    let (r1, r2) = (i64::try_from(r1).map_err(|_| EvalErr::Unsupported)?, i64::try_from(r2).map_err(|_| EvalErr::Unsupported)?);
    Ok(Some((r1, col_index(a)?, r2, col_index(b)?)))
}

// ---- 書式（openpyxl.styles.numbers） ---------------------------------------------------

/// openpyxl の BUILTIN_FORMATS（番号 → 書式。無い番号は None）。
fn builtin_format(id: i64) -> Option<&'static str> {
    Some(match id {
        0 => "General",
        1 => "0",
        2 => "0.00",
        3 => "#,##0",
        4 => "#,##0.00",
        5 => "\"$\"#,##0_);(\"$\"#,##0)",
        6 => "\"$\"#,##0_);[Red](\"$\"#,##0)",
        7 => "\"$\"#,##0.00_);(\"$\"#,##0.00)",
        8 => "\"$\"#,##0.00_);[Red](\"$\"#,##0.00)",
        9 => "0%",
        10 => "0.00%",
        11 => "0.00E+00",
        12 => "# ?/?",
        13 => "# ??/??",
        14 => "mm-dd-yy",
        15 => "d-mmm-yy",
        16 => "d-mmm",
        17 => "mmm-yy",
        18 => "h:mm AM/PM",
        19 => "h:mm:ss AM/PM",
        20 => "h:mm",
        21 => "h:mm:ss",
        22 => "m/d/yy h:mm",
        37 => "#,##0_);(#,##0)",
        38 => "#,##0_);[Red](#,##0)",
        39 => "#,##0.00_);(#,##0.00)",
        40 => "#,##0.00_);[Red](#,##0.00)",
        41 => "_(* #,##0_);_(* \\(#,##0\\);_(* \"-\"_);_(@_)",
        42 => "_(\"$\"* #,##0_);_(\"$\"* \\(#,##0\\);_(\"$\"* \"-\"_);_(@_)",
        43 => "_(* #,##0.00_);_(* \\(#,##0.00\\);_(* \"-\"??_);_(@_)",
        44 => "_(\"$\"* #,##0.00_)_(\"$\"* \\(#,##0.00\\)_(\"$\"* \"-\"??_)_(@_)",
        45 => "mm:ss",
        46 => "[h]:mm:ss",
        47 => "mmss.0",
        48 => "##0.0E+0",
        49 => "@",
        _ => return None,
    })
}

/// 東アジア版の Excel の組み込みの日付・時刻の書式の番号（27〜36・50〜58）。
fn east_asian_date(id: i64) -> bool {
    (27..=36).contains(&id) || (50..=58).contains(&id)
}

/// STRIP_RE.sub("", fmt): ".*?"（引用）と、[h] [hh] [m] [mm] [s] [ss] 以外の [...] を取り除く。
fn strip_literals(fmt: &str) -> Vec<char> {
    let c: Vec<char> = fmt.chars().collect();
    let mut out = Vec::with_capacity(c.len());
    let mut i = 0;
    while i < c.len() {
        if c[i] == '"' {
            // ".*?": 改行をまたがない最短の引用
            let mut k = i + 1;
            let mut close = None;
            while k < c.len() && c[k] != '\n' {
                if c[k] == '"' {
                    close = Some(k);
                    break;
                }
                k += 1;
            }
            if let Some(k) = close {
                i = k + 1;
                continue;
            }
        } else if c[i] == '[' {
            let rest: String = c[i + 1..].iter().take(3).collect();
            let keeps = ["h]", "hh]", "m]", "mm]", "s]", "ss]"].iter().any(|p| rest.starts_with(p));
            if !keeps {
                if let Some(k) = c[i + 1..].iter().position(|x| *x == ']') {
                    i += k + 2;
                    continue;
                }
            }
        }
        out.push(c[i]);
        i += 1;
    }
    out
}

/// openpyxl の is_date_format。
fn is_date_format(fmt: Option<&str>) -> bool {
    let Some(f) = fmt else { return false };
    let first = f.split(';').next().unwrap_or("");
    let c = strip_literals(first);
    c.iter().enumerate().any(|(i, ch)| "dmhysDMHYS".contains(*ch) && !(i > 0 && matches!(c[i - 1], '_' | '\\')))
}

/// openpyxl の is_timedelta_format（[h] [hh] [m] [mm] [s] [ss] を含むか。大文字小文字は問わない）。
fn is_timedelta_format(fmt: Option<&str>) -> R<bool> {
    let Some(f) = fmt else { return Ok(false) };
    let first = f.split(';').next().unwrap_or("");
    // re.I は「ſ」（長い s）を s と見る。決まらないので Unsupported
    if first.contains('\u{17f}') {
        return unsupported();
    }
    let l = first.to_ascii_lowercase();
    Ok(["[h]", "[hh]", "[m]", "[mm]", "[s]", "[ss]"].iter().any(|p| l.contains(p)))
}

// ---- シリアル値・ISO 8601（openpyxl.utils.datetime） ----------------------------------

const US_DAY: i128 = 86_400_000_000;

/// 数のセル（int か float）。
#[derive(Clone, Copy)]
enum Num {
    I(i128),
    F(f64),
}

/// Python の divmod(v, 1)（float）。
fn divmod1(v: f64) -> (f64, f64) {
    let m = v % 1.0;
    let mut div = v - m;
    let mut modv = m;
    if modv != 0.0 {
        if modv < 0.0 {
            modv += 1.0;
            div -= 1.0;
        }
    } else {
        modv = 0.0_f64.copysign(1.0);
    }
    let floordiv = if div != 0.0 {
        let f = div.floor();
        if div - f > 0.5 {
            f + 1.0
        } else {
            f
        }
    } else {
        0.0_f64.copysign(v)
    };
    (floordiv, modv)
}

/// datetime.timedelta(days=v) のマイクロ秒（float の細かい丸めまで CPython と同じ）。範囲の外は None（OverflowError・ValueError）。
fn timedelta_days(v: Num) -> Option<i128> {
    let x = match v {
        Num::I(i) => {
            if i.abs() > 1_000_000_000 {
                return None;
            }
            i * US_DAY
        }
        Num::F(f) => {
            if !f.is_finite() || f.abs() >= 1e18 {
                return None;
            }
            let ip = f.trunc();
            let fr = f - ip;
            let mut x = (ip as i128) * US_DAY;
            let mut leftover = 0.0_f64;
            if fr != 0.0 {
                let d = US_DAY as f64 * fr;
                let ip2 = d.trunc();
                x += ip2 as i128;
                leftover += d - ip2;
            }
            if leftover != 0.0 {
                let mut whole = leftover.round();
                if (whole - leftover).abs() == 0.5 {
                    let odd = (x & 1) as f64;
                    whole = 2.0 * ((leftover + odd) * 0.5).round() - odd;
                }
                x += whole as i128;
            }
            x
        }
    };
    (x.div_euclid(US_DAY).abs() <= 999_999_999).then_some(x)
}

/// 整数 a / b（b > 0）を、Python の int / int と同じく 1 回だけ丸めた float にする（偶数への丸め）。|a| は 2^100 より小さいこと。
fn ratio_f64(a: i128, b: i128) -> f64 {
    let (num, den) = (a.unsigned_abs(), b as u128);
    let mut k = 0u32;
    while (num << k) / den < 1 << 52 && k < 60 {
        k += 1;
    }
    let (scaled, mut n) = (num << k, 0);
    n += scaled / den;
    let rem = scaled % den;
    if 2 * rem > den || (2 * rem == den && n % 2 == 1) {
        n += 1;
    }
    let v = n as f64 / (1u64 << k) as f64;
    if a < 0 {
        -v
    } else {
        v
    }
}

/// round(n, -3)（整数の、千の位への丸め。ちょうど半分は偶数へ）。
fn round_thousand(us: i128) -> i128 {
    let (q, r) = (us.div_euclid(1000), us.rem_euclid(1000));
    (if r > 500 || (r == 500 && q % 2 != 0) { q + 1 } else { q }) * 1000
}

/// openpyxl.utils.datetime.from_excel。Ok(None) は、Python が OverflowError・ValueError になる値（呼ぶ側が '#VALUE!' にする）。
fn from_excel(v: Num, epoch1904: bool, as_span: bool) -> R<Option<Cell>> {
    if as_span {
        let Some(us) = timedelta_days(v) else { return Ok(None) };
        if us.rem_euclid(1_000_000) == 0 {
            return Ok(Some(Cell::Span(us)));
        }
        // 秒の細かさを千分の一秒に丸める。total_seconds() は浮動小数（整数の割り算を 1 回だけ丸めた値）で、その床を使う
        let secs = ratio_f64(us, 1_000_000).floor() as i128;
        return Ok(Some(Cell::Span(secs * 1_000_000 + round_thousand(us.rem_euclid(1_000_000)))));
    }
    let (day, fraction): (i128, f64) = match v {
        Num::I(i) => (i, 0.0),
        Num::F(f) => {
            if !f.is_finite() {
                return Ok(None);
            }
            let (d, fr) = divmod1(f);
            if d.abs() >= 1e18 {
                return Ok(None);
            }
            (d as i128, fr)
        }
    };
    let diff_ms = (fraction * 86_400.0 * 1000.0).round_ties_even() as i128;
    let in_unit = match v {
        Num::I(i) => i == 0,
        Num::F(f) => (0.0..1.0).contains(&f),
    };
    if in_unit && diff_ms < 86_400_000 {
        let secs = (diff_ms / 1000) as u32;
        let t = NaiveTime::from_hms_micro_opt(secs / 3600, secs / 60 % 60, secs % 60, ((diff_ms % 1000) * 1000) as u32);
        return Ok(t.map(Cell::Time));
    }
    let after_one = match v {
        Num::I(i) => 0 < i && i < 60,
        Num::F(f) => 0.0 < f && f < 60.0,
    };
    let day = if after_one && !epoch1904 { day + 1 } else { day };
    if day.abs() > 999_999_999 || !(-700_000..=3_000_000).contains(&day) {
        return Ok(None);
    }
    let epoch = if epoch1904 { NaiveDate::from_ymd_opt(1904, 1, 1) } else { NaiveDate::from_ymd_opt(1899, 12, 30) };
    let dt = epoch
        .and_then(|d| d.and_hms_opt(0, 0, 0))
        .and_then(|d| d.checked_add_signed(Cd::days(day as i64)))
        .and_then(|d| d.checked_add_signed(Cd::milliseconds(diff_ms as i64)));
    Ok(dt.filter(|d| (1..=9999).contains(&d.year())).map(Cell::DateTime))
}

fn digits_at(b: &[u8], i: usize, n: usize) -> Option<i64> {
    let s = b.get(i..i + n)?;
    if s.iter().all(|c| c.is_ascii_digit()) {
        std::str::from_utf8(s).ok()?.parse().ok()
    } else {
        None
    }
}

/// openpyxl.utils.datetime.from_ISO8601（t="d" のセル）。Python が例外にする形は Unsupported。
fn from_iso8601(v: &str) -> R<Cell> {
    if !v.is_ascii() {
        return unsupported();
    }
    let b = v.as_bytes();
    let mut pos = 0;
    let mut date = None;
    if let (Some(y), Some(mo), Some(d)) = (digits_at(b, 0, 4), digits_at(b, 5, 2), digits_at(b, 8, 2)) {
        if b.get(4) == Some(&b'-') && b.get(7) == Some(&b'-') {
            date = Some((y, mo, d));
            pos = 10;
        }
    }
    if b.get(pos) == Some(&b'T') {
        pos += 1;
    }
    let mut time = None;
    if let (Some(h), Some(mi)) = (digits_at(b, pos, 2), digits_at(b, pos + 3, 2)) {
        if b.get(pos + 2) == Some(&b':') {
            pos += 5;
            let (mut sec, mut micro) = (0, 0);
            if let (Some(s), Some(&b':')) = (digits_at(b, pos + 1, 2), b.get(pos)) {
                sec = s;
                pos += 3;
                if b.get(pos) == Some(&b'.') {
                    let n = b[pos + 1..].iter().take(3).take_while(|c| c.is_ascii_digit()).count();
                    if n >= 1 {
                        let frac: f64 = v[pos..pos + 1 + n].parse().map_err(|_| EvalErr::Unsupported)?;
                        micro = (frac * 1_000_000.0) as i64;
                    }
                }
            }
            time = Some((h, mi, sec, micro));
        }
    }
    if date.is_some() || time.is_some() {
        let ok =
            |t: Option<(i64, i64, i64, i64)>| t.map(|(h, m, s, us)| NaiveTime::from_hms_micro_opt(h as u32, m as u32, s as u32, us as u32));
        return match (date, time) {
            (None, Some(t)) => ok(Some(t)).flatten().map(Cell::Time).ok_or(EvalErr::Unsupported),
            (Some((y, m, d)), None) => NaiveDate::from_ymd_opt(y as i32, m as u32, d as u32).map(Cell::Date).ok_or(EvalErr::Unsupported),
            (Some((y, mo, d)), Some(t)) => {
                let date = NaiveDate::from_ymd_opt(y as i32, mo as u32, d as u32).ok_or(EvalErr::Unsupported)?;
                let time = ok(Some(t)).flatten().ok_or(EvalErr::Unsupported)?;
                Ok(Cell::DateTime(date.and_time(time)))
            }
            (None, None) => unsupported(),
        };
    }
    // PT…H…M…S（時間の長さ）
    if !v.starts_with("PT") {
        return unsupported(); // Python は ValueError
    }
    let mut p = 2;
    let (mut hours, mut minutes, mut seconds) = (0.0_f64, 0.0_f64, 0.0_f64);
    let mut any = false;
    let int_group = |p: &mut usize, unit: u8| -> Option<f64> {
        let n = b[*p..].iter().take_while(|c| c.is_ascii_digit()).count();
        if n == 0 || n > 15 || b.get(*p + n) != Some(&unit) {
            return None;
        }
        let val = v[*p..*p + n].parse().ok()?;
        *p += n + 1;
        Some(val)
    };
    if let Some(h) = int_group(&mut p, b'H') {
        hours = h;
        any = true;
    }
    if let Some(m) = int_group(&mut p, b'M') {
        minutes = m;
        any = true;
    }
    {
        let n = b[p..].iter().take_while(|c| c.is_ascii_digit()).count();
        if n > 0 && n <= 15 {
            let mut end = p + n;
            if b.get(end) == Some(&b'.') {
                let f = b[end + 1..].iter().take(3).take_while(|c| c.is_ascii_digit()).count();
                if f >= 1 {
                    end += 1 + f;
                }
            }
            if b.get(end) == Some(&b'S') {
                seconds = v[p..end].parse().map_err(|_| EvalErr::Unsupported)?;
                any = true;
            }
        }
    }
    if !any {
        return unsupported(); // Python は ValueError
    }
    // timedelta(hours=, minutes=, seconds=): 秒 → 分 → 時の順に足し、細かい端数は最後に丸める
    let mut x: i128 = 0;
    let mut leftover = 0.0_f64;
    for (val, factor) in [(seconds, 1_000_000_i128), (minutes, 60_000_000), (hours, 3_600_000_000)] {
        if val == 0.0 {
            continue;
        }
        let ip = val.trunc();
        x += ip as i128 * factor;
        let fr = val - ip;
        if fr != 0.0 {
            let d = factor as f64 * fr;
            let ip2 = d.trunc();
            x += ip2 as i128;
            leftover += d - ip2;
        }
    }
    if leftover != 0.0 {
        let mut whole = leftover.round();
        if (whole - leftover).abs() == 0.5 {
            let odd = (x & 1) as f64;
            whole = 2.0 * ((leftover + odd) * 0.5).round() - odd;
        }
        x += whole as i128;
    }
    if x.div_euclid(US_DAY).abs() > 999_999_999 {
        return unsupported();
    }
    Ok(Cell::Span(x))
}

// ---- ブック ------------------------------------------------------------------------

/// 中の XML の、<si>・<is> の文字（直下の <t> と <r><t>。ふりがな <rPh> は入れない）。
fn si_text(node: &El) -> String {
    let (t, r) = (ns("t"), ns("r"));
    let mut out = String::new();
    for ch in &node.children {
        if ch.name == t {
            out.push_str(&ch.text);
        } else if ch.name == r {
            if let Some(t) = ch.child(&t) {
                out.push_str(&t.text);
            }
        }
    }
    out
}

/// 名前付き範囲の中身 → (シート, 範囲)。openpyxl の DefinedName.destinations の先頭。無ければ None。
/// 式の字句（Tokenizer）の細部を持たないので、「シート名!範囲」の 1 つだけの形（と、確実に読み飛ばされる形）に限り、ほかは Unsupported。
fn destination(text: &str) -> R<Option<(String, String)>> {
    const SPECIAL: &str = "\"'[#{()}; ,+-*/^&=><%\n";
    if text.is_empty() {
        return Ok(None); // 字句が 1 つも無く、Python は IndexError で読み飛ばす
    }
    let (sheet, rest): (String, &str) = if let Some(body) = text.strip_prefix('\'') {
        // 引用のシート名: '(…''…)'（二重の ' は 1 文字）
        let b = body.as_bytes();
        let mut i = 0;
        let close = loop {
            match body[i..].find('\'') {
                None => return Ok(None), // 閉じていない引用: Python の字句が誤りにして読み飛ばす
                Some(k) => {
                    let at = i + k;
                    if b.get(at + 1) == Some(&b'\'') {
                        i = at + 2;
                    } else {
                        break at;
                    }
                }
            }
        };
        let after = &body[close + 1..];
        let Some(cells) = after.strip_prefix('!') else { return Ok(None) };
        (body[..close].to_string(), cells)
    } else {
        if text.chars().any(|c| SPECIAL.contains(c)) {
            return unsupported();
        }
        match text.split_once('!') {
            None => return Ok(None), // 範囲でなく、Python は一致せず読み飛ばす
            // 引用でない名前が空だと、openpyxl の `notquoted or quoted` が None になり、シートの名前が決まらない
            Some(("", _)) => return unsupported(),
            Some((n, cells)) => (n.to_string(), cells),
        }
    };
    if rest.chars().any(|c| SPECIAL.contains(c)) || !rest.is_ascii() {
        return unsupported();
    }
    // RANGE_EXPR の、先頭から長く取れるだけ（どの部分も省ける）
    let b = rest.as_bytes();
    let mut i = 0;
    let part = |i: &mut usize| {
        if b.get(*i) == Some(&b'$') {
            *i += 1;
        }
        let l = b[*i..].iter().take(3).take_while(|c| c.is_ascii_alphabetic()).count();
        *i += l;
        if b.get(*i) == Some(&b'$') {
            *i += 1;
        }
        *i += b[*i..].iter().take_while(|c| c.is_ascii_digit()).count();
    };
    part(&mut i);
    if b.get(i) == Some(&b':') {
        i += 1;
        part(&mut i);
    }
    Ok(Some((sheet, rest[..i].to_string())))
}

pub(super) struct Book {
    data: Rc<Vec<u8>>,
    epoch1904: bool,
    /// (名前, 状態, 部品の場所)
    sheets: Vec<(String, String, String)>,
    /// ブックに書いてある <sheet> の数（シートでない物を含む）
    sheet_elements: usize,
    defined: Vec<(Option<String>, String)>,
    parts: HashMap<String, String>,
    strings: RefCell<Option<Rc<Vec<String>>>>,
    dates: RefCell<Option<Rc<DateStyles>>>,
    cache: RefCell<HashMap<RowKey, Rc<Vec<Row>>>>,
}

impl Book {
    /// navi_mxlsx.Book(...)。この読み方で読まない形（Python は openpyxl に任せる）は Unsupported。
    pub(super) fn open(data: Rc<Vec<u8>>) -> R<Book> {
        let (wb, rels) = {
            let z = Zip::open(&data)?;
            (
                parse(&z.read("xl/workbook.xml")?.ok_or(EvalErr::Unsupported)?)?,
                parse(&z.read("xl/_rels/workbook.xml.rels")?.ok_or(EvalErr::Unsupported)?)?,
            )
        };
        if wb.name != ns("workbook") {
            return unsupported();
        }
        let epoch1904 = wb.child(&ns("workbookPr")).is_some_and(|p| matches!(p.get("date1904"), Some("1" | "true")));
        // {Id: (Type, 場所)}。同じ Id は、あとの物で置き換わる（位置は最初のまま）
        let mut rel: Vec<(Option<String>, (String, String))> = Vec::new();
        for x in &rels.children {
            let v = (x.get("Type").unwrap_or("").to_string(), part("xl", x.get("Target")));
            let id = x.get("Id").map(String::from);
            match rel.iter_mut().find(|(k, _)| *k == id) {
                Some(slot) => slot.1 = v,
                None => rel.push((id, v)),
            }
        }
        let mut all = Vec::new();
        wb.descendants(&mut all);
        let rid = format!("{{{REL}}}id");
        let mut sheets = Vec::new();
        let sheet_elements = all.iter().filter(|e| e.name == ns("sheet")).count();
        {
            let z = Zip::open(&data)?;
            for sh in all.iter().filter(|e| e.name == ns("sheet")) {
                let key = sh.get(&rid).map(String::from);
                let (typ, path) = rel.iter().find(|(k, _)| *k == key).map(|(_, v)| v.clone()).unwrap_or_default();
                if typ.ends_with("/worksheet") {
                    if !z.has(&path) {
                        return unsupported();
                    }
                    let name = sh.get("name").ok_or(EvalErr::Unsupported)?.to_string();
                    let state = sh.get("state").filter(|s| !s.is_empty()).unwrap_or("visible").to_string();
                    sheets.push((name, state, path));
                }
            }
        }
        let defined = all
            .iter()
            .filter(|e| e.name == ns("definedName"))
            .filter(|d| d.get("localSheetId").is_none() && !matches!(d.get("hidden"), Some("1" | "true")))
            .map(|d| {
                if !d.children.is_empty() {
                    return unsupported();
                }
                Ok((d.get("name").map(String::from), d.text.clone()))
            })
            .collect::<R<Vec<_>>>()?;
        let mut parts = HashMap::new();
        for (_, (t, p)) in &rel {
            parts.insert(t.rsplit('/').next().unwrap_or("").to_string(), p.clone());
        }
        Ok(Book {
            data,
            sheet_elements,
            epoch1904,
            sheets,
            defined,
            parts,
            strings: RefCell::new(None),
            dates: RefCell::new(None),
            cache: RefCell::new(HashMap::new()),
        })
    }

    fn zip(&self) -> R<Zip<'_>> {
        Zip::open(&self.data)
    }

    fn read_part(&self, path: &str) -> R<Vec<u8>> {
        self.zip()?.read(path)?.ok_or(EvalErr::Unsupported)
    }

    fn sheet_path(&self, name: &str) -> Option<&str> {
        self.sheets.iter().rev().find(|(n, _, _)| n == name).map(|(_, _, p)| p.as_str())
    }

    fn has(&self, name: &str) -> bool {
        self.sheet_path(name).is_some()
    }

    fn strings(&self) -> R<Rc<Vec<String>>> {
        if let Some(s) = self.strings.borrow().as_ref() {
            return Ok(s.clone());
        }
        let mut out = Vec::new();
        if let Some(p) = self.parts.get("sharedStrings") {
            let bytes = self.read_part(p)?;
            let mut r = Reader::new(&bytes)?;
            let si = ns("si");
            while let Some(ev) = r.next()? {
                if let Ev::Start(name, attrs) = ev {
                    if name == si {
                        let el = read_element(&mut r, name, attrs)?;
                        let mut all = Vec::new();
                        el.descendants(&mut all);
                        if all.iter().skip(1).any(|e| e.name == si) {
                            return unsupported();
                        }
                        out.push(si_text(&el).replace("x005F_", ""));
                    }
                }
            }
        }
        let rc = Rc::new(out);
        *self.strings.borrow_mut() = Some(rc.clone());
        Ok(rc)
    }

    /// 日付・時間の長さの書式を持つセルの書式番号。
    fn date_styles(&self) -> R<Rc<DateStyles>> {
        if let Some(d) = self.dates.borrow().as_ref() {
            return Ok(d.clone());
        }
        let (mut dates, mut spans) = (HashSet::new(), HashSet::new());
        if let Some(p) = self.parts.get("styles") {
            let st = parse(&self.read_part(p)?)?;
            let mut custom: HashMap<i64, Option<String>> = HashMap::new();
            if let Some(nf) = st.child(&ns("numFmts")) {
                for x in &nf.children {
                    let Some(id) = x.get("numFmtId") else { continue };
                    let Some(id) = py_int(id)? else { continue };
                    custom.insert(i64::try_from(id).map_err(|_| EvalErr::Unsupported)?, x.get("formatCode").map(String::from));
                }
            }
            if let Some(xfs) = st.child(&ns("cellXfs")) {
                for (i, xf) in xfs.children.iter().enumerate() {
                    let fid = match xf.get("numFmtId") {
                        None => 0,
                        Some(s) => py_int(s)?.unwrap_or(0),
                    };
                    let fid = i64::try_from(fid).map_err(|_| EvalErr::Unsupported)?;
                    let fmt = match custom.get(&fid) {
                        Some(f) => f.as_deref(),
                        None => builtin_format(fid),
                    };
                    if is_date_format(fmt) || (!custom.contains_key(&fid) && east_asian_date(fid)) {
                        dates.insert(i as i64);
                    }
                    if is_timedelta_format(fmt)? {
                        spans.insert(i as i64);
                    }
                }
            }
        }
        let rc = Rc::new((dates, spans));
        *self.dates.borrow_mut() = Some(rc.clone());
        Ok(rc)
    }

    /// シートが書いている使っている範囲（<dimension>）。sheetData より前だけを読む。
    fn dimension(&self, name: &str) -> R<Option<(i64, i64, i64, i64)>> {
        let bytes = self.read_part(self.sheet_path(name).ok_or(EvalErr::Unsupported)?)?;
        let mut r = Reader::new(&bytes)?;
        let (dim, data) = (ns("dimension"), ns("sheetData"));
        while let Some(ev) = r.next()? {
            if let Ev::Start(n, attrs) = ev {
                if n == dim {
                    return parse_ref(attrs.iter().find(|(k, _)| k == "ref").map(|(_, v)| v.as_str()));
                }
                if n == data {
                    return Ok(None);
                }
            }
        }
        Ok(None)
    }

    fn cell(&self, c: &El, strings: &mut Option<Rc<Vec<String>>>, dates: &DateStyles) -> R<Cell> {
        let t = c.get("t");
        if t == Some("inlineStr") {
            return Ok(c.child(&ns("is")).map_or(Cell::Null, |n| Cell::Str(si_text(n))));
        }
        let v = match c.child(&ns("v")) {
            Some(v) if !v.children.is_empty() => return unsupported(),
            Some(v) if !v.text.is_empty() => v.text.as_str(),
            _ => return Ok(Cell::Null),
        };
        Ok(match t {
            None | Some("n") => {
                let num = if v.contains(['.', 'E', 'e']) {
                    Num::F(plain_float(v).ok_or(EvalErr::Unsupported)?)
                } else {
                    Num::I(py_int(v)?.ok_or(EvalErr::Unsupported)?)
                };
                let style = match c.get("s") {
                    Some(s) if !s.is_empty() && !dates.0.is_empty() => Some(py_int(s)?.ok_or(EvalErr::Unsupported)?),
                    _ => None,
                };
                match style.and_then(|s| i64::try_from(s).ok()) {
                    Some(s) if dates.0.contains(&s) => {
                        from_excel(num, self.epoch1904, dates.1.contains(&s))?.unwrap_or_else(|| Cell::Err("#VALUE!".into()))
                    }
                    _ => match num {
                        Num::I(i) => Cell::Int(i),
                        Num::F(f) => Cell::Float(f),
                    },
                }
            }
            Some("s") => {
                let list = match strings {
                    Some(l) => l.clone(),
                    None => {
                        let l = self.strings()?;
                        *strings = Some(l.clone());
                        l
                    }
                };
                let i = py_int(v)?.ok_or(EvalErr::Unsupported)?;
                // 負の番号は Python では後ろから数える。範囲の外は IndexError。どちらも決まらないので Unsupported
                Cell::Str(list.get(usize::try_from(i).map_err(|_| EvalErr::Unsupported)?).ok_or(EvalErr::Unsupported)?.clone())
            }
            Some("b") => Cell::Bool(py_int(v)?.ok_or(EvalErr::Unsupported)? != 0),
            Some("e") => Cell::Err(v.to_string()),
            Some("d") => from_iso8601(v)?,
            Some(_) => Cell::Str(v.to_string()),
        })
    }

    /// [(行番号, [(列番号, 値)])]。stop の行を超えたら読むのをやめる。
    fn rows(&self, name: &str, stop: Option<i64>) -> R<Rc<Vec<Row>>> {
        let key = (name.to_string(), stop);
        if let Some(r) = self.cache.borrow().get(&key) {
            return Ok(r.clone());
        }
        let full = self.cache.borrow().get(&(name.to_string(), None)).cloned();
        if let Some(got) = full {
            let sub: Vec<Row> = got.iter().filter(|r| stop.is_none_or(|s| r.0 <= s)).cloned().collect();
            if stop.is_none() {
                return Ok(got);
            }
            let mut out = sub.clone();
            out.extend(got.iter().skip(sub.len()).take(1).cloned());
            return Ok(Rc::new(out));
        }
        let path = self.sheet_path(name).ok_or(EvalErr::Unsupported)?.to_string();
        let bytes = self.read_part(&path)?;
        let dates = self.date_styles()?;
        let mut strings: Option<Rc<Vec<String>>> = None;
        let (row_tag, c_tag) = (ns("row"), ns("c"));
        let mut out: Vec<Row> = Vec::new();
        let mut r_no: i64 = 0;
        let mut r = Reader::new(&bytes)?;
        while let Some(ev) = r.next()? {
            let Ev::Start(n, attrs) = ev else { continue };
            if n != row_tag {
                continue;
            }
            let el = read_element(&mut r, n, attrs)?;
            let mut all = Vec::new();
            el.descendants(&mut all);
            if all.iter().skip(1).any(|e| e.name == row_tag) {
                return unsupported();
            }
            r_no = match el.get("r") {
                Some(s) if !s.is_empty() => {
                    if !s.bytes().all(|b| b.is_ascii_digit()) || s.len() > 15 {
                        return unsupported();
                    }
                    s.parse().map_err(|_| EvalErr::Unsupported)?
                }
                _ => r_no + 1,
            };
            if stop.is_some_and(|s| r_no > s) {
                out.push((r_no, Vec::new()));
                break;
            }
            let mut cells = Vec::new();
            let mut c_no: i64 = 0;
            for c in el.children.iter().filter(|c| c.name == c_tag) {
                c_no = match c.get("r") {
                    Some(s) if !s.is_empty() => col_index(s)?,
                    _ => c_no + 1,
                };
                cells.push((c_no, self.cell(c, &mut strings, &dates)?));
            }
            out.push((r_no, cells));
        }
        let rc = Rc::new(out);
        self.cache.borrow_mut().insert(key, rc.clone());
        Ok(rc)
    }

    /// 使っている範囲。<dimension> を使い、無い・1 セルなら中身から（空の文字は使っていない扱い）。
    fn used(&self, name: &str) -> R<Used> {
        if let Some(d) = self.dimension(name)? {
            if d != (1, 1, 1, 1) {
                return Ok((Some(d.0), Some(d.1), Some(d.2), Some(d.3)));
            }
        }
        let (mut lo_r, mut lo_c, mut hi_r, mut hi_c): (Option<i64>, Option<i64>, Option<i64>, Option<i64>) = (None, None, None, None);
        for (r, cells) in self.rows(name, None)?.iter() {
            for (c, v) in cells {
                if matches!(v, Cell::Null) || matches!(v, Cell::Str(s) if s.is_empty()) {
                    continue;
                }
                lo_r = Some(lo_r.map_or(*r, |x| x.min(*r)));
                hi_r = Some(hi_r.map_or(*r, |x| x.max(*r)));
                lo_c = Some(lo_c.map_or(*c, |x| x.min(*c)));
                hi_c = Some(hi_c.map_or(*c, |x| x.max(*c)));
            }
        }
        Ok((lo_r, lo_c, hi_r, hi_c))
    }

    /// 範囲の表（行のリスト）。openpyxl の iter_rows と同じ行を返す（間の抜けた行は空で埋める）。
    fn grid(&self, name: &str, lo_r: i64, lo_c: i64, hi_r: i64, hi_c: i64) -> R<Vec<Vec<Cell>>> {
        // 下読みの上限（Host.row_cap）。0 は上限なし
        let cap = host::row_cap() as i64;
        let width = (hi_c - lo_c + 1).max(0);
        // 上端・下端の離れた範囲（作りかけの dimension など）で、行を埋めるだけで巨大になる形は Python と同じ重さになるので任せる
        if (hi_r - lo_r + 1).max(0).saturating_mul(width.max(1)) > 20_000_000 {
            return unsupported();
        }
        let last = if cap > 0 { hi_r.min(lo_r + cap - 1) } else { hi_r };
        let mut out: Vec<Vec<Cell>> = Vec::new();
        let mut n = lo_r;
        let mut broke = false;
        for (r, cells) in self.rows(name, Some(last))?.iter() {
            if *r > last {
                broke = true;
                break;
            }
            while n < *r {
                out.push(vec![Cell::Null; width as usize]);
                n += 1;
            }
            if n == *r {
                let mut row = vec![Cell::Null; width as usize];
                for (c, v) in cells {
                    if lo_c <= *c && *c <= hi_c {
                        row[(*c - lo_c) as usize] = v.clone();
                    }
                }
                out.push(row);
                n += 1;
            }
        }
        if broke {
            while n <= last {
                out.push(vec![Cell::Null; width as usize]);
                n += 1;
            }
        }
        if cap > 0 && out.len() as i64 >= cap {
            host::note(format!("下読みのため、各シートの先頭 {cap} 行だけを読んでいます（実行ではすべて読みます）。"));
        }
        Ok(out)
    }

    fn make_table(&self, grid: Vec<Vec<Cell>>, width: i64, headers: bool) -> R<Value> {
        let cols: Vec<String> = (0..width.max(0)).map(|i| format!("Column{}", i + 1)).collect();
        let rows: Vec<Vec<Value>> = grid.into_iter().map(|r| r.into_iter().map(to_value).collect()).collect();
        let t = MTable::new(cols, rows, None)?;
        let t = if headers && !t.rows.is_empty() { promote_headers(&t, true, &Value::Null)? } else { t };
        Ok(Value::Table(Rc::new(t)))
    }

    fn sheet_table(&self, name: &str, headers: bool) -> R<Value> {
        if !self.has(name) {
            return merr(format!("シート「{name}」がありません。"));
        }
        let (lo_r, lo_c, hi_r, hi_c) = self.used(name)?;
        let (Some(hi_r), Some(lo_r), Some(lo_c), Some(hi_c)) = (hi_r, lo_r, lo_c, hi_c) else {
            return Ok(Value::Table(Rc::new(MTable::new(Vec::new(), Vec::new(), None)?)));
        };
        let grid = self.grid(name, lo_r, lo_c, hi_r, hi_c)?;
        self.make_table(grid, hi_c - lo_c + 1, headers)
    }

    fn range_table(&self, sheet: &str, reference: &str, headers: bool) -> R<Value> {
        let r: String = reference.replace('$', "");
        if !r.is_ascii() || r.contains('\n') {
            return unsupported();
        }
        // 長い数字は Python の int が読める。ここでは決めない
        if r.split(|c: char| !c.is_ascii_digit()).any(|d| d.len() > 9) {
            return unsupported();
        }
        let b = r.as_bytes();
        let cell = |i: &mut usize| -> Option<(i64, i64)> {
            let l = b[*i..].iter().take_while(|c| c.is_ascii_alphabetic()).count();
            if !(1..=3).contains(&l) {
                return None;
            }
            let d = b[*i + l..].iter().take_while(|c| c.is_ascii_digit()).count();
            if d == 0 || d > 9 {
                return None;
            }
            let col = b[*i..*i + l].iter().fold(0i64, |n, c| n * 26 + i64::from(c.to_ascii_uppercase() - 64));
            let row: i64 = r[*i + l..*i + l + d].parse().ok()?;
            *i += l + d;
            Some((col, row))
        };
        let mut i = 0;
        let first = cell(&mut i);
        let second = match (first, b.get(i)) {
            (Some(_), Some(b':')) => {
                i += 1;
                cell(&mut i).map(Some)
            }
            (Some(_), None) => Some(None),
            _ => None,
        };
        let (Some((c1, r1)), Some(second)) = (first, second) else {
            return Err(EvalErr::M(MErr::new(format!("範囲「{reference}」が読めません。"))));
        };
        if i != b.len() {
            return Err(EvalErr::M(MErr::new(format!("範囲「{reference}」が読めません。"))));
        }
        let (c2, r2) = second.unwrap_or((c1, r1));
        if !self.has(sheet) {
            return merr(format!("シート「{sheet}」がありません。"));
        }
        let grid = self.grid(sheet, r1, c1, r2, c2)?;
        self.make_table(grid, c2 - c1 + 1, headers)
    }

    /// テーブル（Excel の「テーブルとして書式設定」）: (名前, シート, 範囲)。中の XML を読む。
    fn tables(&self) -> R<Vec<(String, String, String)>> {
        let z = self.zip()?;
        let wb = parse(&z.read("xl/workbook.xml")?.ok_or(EvalErr::Unsupported)?)?;
        let rels = parse(&z.read("xl/_rels/workbook.xml.rels")?.ok_or(EvalErr::Unsupported)?)?;
        let mut target: Vec<(Option<&str>, Option<&str>)> = Vec::new();
        for x in &rels.children {
            let (id, t) = (x.get("Id"), x.get("Target"));
            match target.iter_mut().find(|(k, _)| *k == id) {
                Some(slot) => slot.1 = t,
                None => target.push((id, t)),
            }
        }
        let rid = format!("{{{REL}}}id");
        let mut out = Vec::new();
        for sheets in wb.children.iter().filter(|c| c.name == ns("sheets")) {
            for sh in sheets.children.iter().filter(|c| c.name == ns("sheet")) {
                let key = sh.get(&rid);
                let t = target.iter().find(|(k, _)| *k == key).and_then(|(_, t)| *t);
                let path = part("xl", t);
                // 場所に「/」が無いと Python は IndexError で落ちる
                let Some((dir, file)) = path.rsplit_once('/') else { return unsupported() };
                let rel_path = format!("{dir}/_rels/{file}.rels");
                if !z.has(&rel_path) {
                    continue;
                }
                let srels = parse(&z.read(&rel_path)?.ok_or(EvalErr::Unsupported)?)?;
                for x in &srels.children {
                    if !x.get("Type").unwrap_or("").ends_with("/table") {
                        continue;
                    }
                    let tp = part(dir, x.get("Target"));
                    if !z.has(&tp) {
                        continue;
                    }
                    let tx = parse(&z.read(&tp)?.ok_or(EvalErr::Unsupported)?)?;
                    let name = tx.get("displayName").filter(|s| !s.is_empty()).or_else(|| tx.get("name")).ok_or(EvalErr::Unsupported)?;
                    out.push((
                        name.to_string(),
                        sh.get("name").ok_or(EvalErr::Unsupported)?.to_string(),
                        tx.get("ref").ok_or(EvalErr::Unsupported)?.to_string(),
                    ));
                }
            }
        }
        Ok(out)
    }

    /// 名前付き範囲 → [(名前, シート, 範囲)]。
    fn destinations(&self) -> R<Vec<(String, String, String)>> {
        let mut out = Vec::new();
        for (name, text) in &self.defined {
            let Some(name) = name.as_deref().filter(|n| !n.is_empty() && !n.starts_with("_xlnm")) else { continue };
            if let Some((sheet, cells)) = destination(text)? {
                out.push((name.to_string(), sheet, cells));
            }
        }
        Ok(out)
    }
}

/// navi_msource._x_value: 誤りのセルは Error、空の文字は null。
fn to_value(c: Cell) -> Value {
    match c {
        Cell::Null => Value::Null,
        Cell::Int(i) => Value::Int(i),
        Cell::Float(f) => Value::Float(f),
        Cell::Str(s) if s.is_empty() => Value::Null,
        Cell::Str(s) => Value::Text(s),
        Cell::Bool(b) => Value::Bool(b),
        Cell::DateTime(d) => Value::DateTime(d),
        Cell::Date(d) => Value::Date(d),
        Cell::Time(t) => Value::Time(t),
        Cell::Span(us) => Value::Duration(us),
        Cell::Err(code) => {
            Value::ErrorCell(MErr::with_reason(format!("セルの値が誤りです（{code}）。"), "DataFormat.Error", &code).mark_origin())
        }
    }
}

fn excel_workbook(a: &[Value]) -> R<Value> {
    let b = match force(&a[0])? {
        Value::Binary(b) => b,
        other => {
            return merr(format!(
                "Excel.Workbook にはファイルの中身（File.Contents や [Content]）を渡します（{} が渡されました）。",
                type_name(&other)
            ))
        }
    };
    let wher = b.path.clone().unwrap_or_else(|| "（メモリー上のブック）".to_string());
    if b.path.as_ref().is_some_and(|p| p.len() >= 4 && p.is_char_boundary(p.len() - 4) && p[p.len() - 4..].eq_ignore_ascii_case(".xls")) {
        return Err(EvalErr::M(MErr::with_reason(
            format!("古い形式の Excel（.xls）は読めません: {wher}。Excel で .xlsx として保存し直してください。"),
            "DataFormat.Error",
            &wher,
        )));
    }
    let mut headers = force(a.get(1).unwrap_or(&Value::Null))?;
    if let Value::Record(o) = &headers {
        headers = match o.position("UseHeaders") {
            Some(i) => force(&o.vals[i])?,
            None => Value::Null,
        };
    }
    let headers = py_truthy(&headers)?;
    let book = Rc::new(Book::open(b.data()?)?);
    let mut rows: Vec<Vec<Value>> = Vec::new();
    for (name, state, _) in &book.sheets {
        let (bk, n) = (book.clone(), name.clone());
        rows.push(vec![
            Value::Text(name.clone()),
            Value::Lazy(Thunk::new(move || bk.sheet_table(&n, headers), None, None)),
            Value::Text(name.clone()),
            Value::Text("Sheet".into()),
            Value::Bool(state != "visible"),
        ]);
    }
    for (name, sheet, reference) in book.tables()? {
        let bk = book.clone();
        let (s, r) = (sheet, reference);
        rows.push(vec![
            Value::Text(name.clone()),
            Value::Lazy(Thunk::new(move || bk.range_table(&s, &r, true), None, None)),
            Value::Text(name),
            Value::Text("Table".into()),
            Value::Bool(false),
        ]);
    }
    for (name, sheet, reference) in book.destinations()? {
        let bk = book.clone();
        let (s, r) = (sheet, reference);
        rows.push(vec![
            Value::Text(name.clone()),
            Value::Lazy(Thunk::new(move || bk.range_table(&s, &r, headers), None, None)),
            Value::Text(name),
            Value::Text("DefinedName".into()),
            Value::Bool(false),
        ]);
    }
    let columns = ["Name", "Data", "Item", "Kind", "Hidden"].iter().map(|s| s.to_string()).collect();
    let types = ["text", "table", "text", "text", "logical"].iter().map(|k| Some(MType::new(k))).collect();
    Ok(Value::Table(Rc::new(MTable::new(columns, rows, Some(types))?)))
}

pub(super) fn register(r: &mut Reg) {
    r.add(&["Excel.Workbook"], 1, 3, excel_workbook);
    r.add(&["Excel.CurrentWorkbook"], 0, 0, |_| {
        merr("Excel.CurrentWorkbook() は、Excel の中で動くときだけ使えます。このアプリでは、ブックを Excel.Workbook(File.Contents(\"ファイルの場所\"), null, true) の形で読む式に書き換えてください。")
    });
}

/// 画面「フォルダーから作る」の、ブックのシート名（openpyxl の読み取り専用の worksheets と同じ並び）。
/// 同じと言い切れない形（読めない・シートでない物がある・名前が重なる）は None。
pub fn sheet_titles(data: Rc<Vec<u8>>) -> Option<Vec<String>> {
    // openpyxl は、[Content_Types].xml の Override に書かれたブックの部品から読む（無ければ読めない）。
    // 優先は テンプレート・マクロ付きテンプレート・マクロ付き・ふつうの順。先に見つかった物の PartName が /xl/workbook.xml のときだけ同じと言える
    let ct = {
        let z = Zip::open(&data).ok()?;
        parse(&z.read("[Content_Types].xml").ok()??).ok()?
    };
    let types = [
        "application/vnd.ms-excel.template.macroEnabled.main+xml",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.template.main+xml",
        "application/vnd.ms-excel.sheet.macroEnabled.main+xml",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml",
    ];
    let override_tag = "{http://schemas.openxmlformats.org/package/2006/content-types}Override";
    let found = types.iter().find_map(|t| ct.children.iter().find(|c| c.name == override_tag && c.get("ContentType") == Some(t)));
    if found?.get("PartName") != Some("/xl/workbook.xml") {
        return None;
    }
    let b = Book::open(data).ok()?;
    let names: Vec<String> = b.sheets.iter().map(|(n, _, _)| n.clone()).collect();
    let unique: HashSet<&String> = names.iter().collect();
    (b.sheet_elements == names.len() && unique.len() == names.len()).then_some(names)
}

/// 出力ファイルの見出し（app.read_header_names の XLSX。openpyxl の読み取り専用で、選んだシートの 1 行目の空でないセルを並べる）。
/// 選ぶシートは、wanted がシート名にあればそれ、無ければ先頭（`wb[job.sheet] if job.sheet in wb.sheetnames else wb[wb.sheetnames[0]]`）。
/// 同じと言い切れない形は None（親は Python へ回す）。すべて文字のセルで、空・制御文字・`_x` を含む文字（エスケープの読み方が分かれる）が無いときだけ答える。
/// 数・日付・真偽・誤りのセルがある、1 行目が無い、シートが読めない・名前が重なるブックも None。
pub fn header_names(data: Rc<Vec<u8>>, wanted: Option<&str>) -> Option<Vec<String>> {
    let titles = sheet_titles(data.clone())?;
    let first = titles.first()?;
    let name = wanted.filter(|w| titles.iter().any(|t| t == w)).unwrap_or(first.as_str());
    let book = Book::open(data).ok()?;
    let rows = book.rows(name, Some(1)).ok()?;
    let row = rows.iter().find(|r| r.0 == 1)?;
    let mut out = Vec::new();
    for (_, cell) in &row.1 {
        match cell {
            Cell::Null => {}
            Cell::Str(t) if header_text_is_plain(t) => out.push(t.clone()),
            _ => return None,
        }
    }
    Some(out)
}

/// 1 つのセルの字（Python の openpyxl の値の `str()` と同じ形。空のセルは空）。
fn cell_text(c: &Cell) -> String {
    let time = |t: NaiveTime| {
        let micro = t.nanosecond() / 1000;
        t.format(if micro == 0 { "%H:%M:%S" } else { "%H:%M:%S%.6f" }).to_string()
    };
    match c {
        Cell::Null => String::new(),
        Cell::Int(i) => i.to_string(),
        Cell::Float(f) => serde_json::Number::from_f64(*f).map(|n| crate::pyish::py_str(&n.into())).unwrap_or_default(),
        Cell::Str(t) | Cell::Err(t) => t.clone(),
        Cell::Bool(b) => if *b { "True" } else { "False" }.into(),
        Cell::DateTime(d) => format!("{} {}", d.date().format("%Y-%m-%d"), time(d.time())),
        Cell::Date(d) => d.format("%Y-%m-%d").to_string(),
        Cell::Time(t) => time(*t),
        Cell::Span(us) => {
            let (days, rest) = (us.div_euclid(86_400_000_000), us.rem_euclid(86_400_000_000));
            let (sec, micro) = (rest / 1_000_000, rest % 1_000_000);
            let head = match days {
                0 => String::new(),
                1 | -1 => format!("{days} day, "),
                _ => format!("{days} days, "),
            };
            let tail = if micro == 0 { String::new() } else { format!(".{micro:06}") };
            format!("{head}{}:{:02}:{:02}{tail}", sec / 3600, sec / 60 % 60, sec % 60)
        }
    }
}

/// 表のかたちで読んだシート。
pub struct SheetTable {
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
    /// 見出しを除いた行の数（limit で切る前）
    pub total: usize,
    /// ブックのシートの名前（並びどおり）
    pub sheets: Vec<String>,
}

/// EXCEL の 1 シートを、1 行目を見出しにした表で読む（データビュワー・結合の材料・後処理の見本）。
/// シートは、wanted の名前があればそれ、無ければ先頭。行は先頭の limit 行まで。
pub fn sheet_table(data: Vec<u8>, wanted: &str, limit: usize) -> Result<SheetTable, String> {
    let why = |e: EvalErr| match e {
        EvalErr::M(m) => m.message(),
        EvalErr::Unsupported => "EXCEL のブックとして読めません（壊れているか、対応していない形です）".to_string(),
    };
    let book = Book::open(Rc::new(data)).map_err(why)?;
    let sheets: Vec<String> = book.sheets.iter().map(|(n, _, _)| n.clone()).collect();
    let name = sheets.iter().find(|n| n.as_str() == wanted).or(sheets.first()).ok_or("このブックには、読めるシートがありません")?;
    // 書いてある使っている範囲があれば、行の数はそこから分かる（後ろの行は読まない）
    let used = book.dimension(name).map_err(why)?.filter(|d| d.2 > 1 || d.3 > 1);
    let rows = book.rows(name, used.map(|_| limit as i64 + 1)).map_err(why)?;
    let last = used.map(|d| d.2).unwrap_or(0).max(rows.last().map_or(0, |r| r.0));
    let width = rows.iter().flat_map(|r| r.1.last()).map(|c| c.0).max().unwrap_or(0).max(used.map_or(0, |d| d.3));
    let width = usize::try_from(width).unwrap_or(0).min(16_384);
    let line = |cells: &[(i64, Cell)]| {
        let mut out = vec![String::new(); width];
        for (c, v) in cells {
            if let Some(slot) = usize::try_from(*c - 1).ok().and_then(|i| out.get_mut(i)) {
                *slot = cell_text(v);
            }
        }
        out
    };
    // 行番号の抜けは、空の行として数える
    let shown = usize::try_from(last - 1).unwrap_or(0).min(limit);
    let mut body = vec![Vec::new(); shown];
    let mut headers = Vec::new();
    for (n, cells) in rows.iter() {
        if *n == 1 {
            headers = line(cells);
        } else if let Some(slot) = usize::try_from(*n - 2).ok().and_then(|i| body.get_mut(i)) {
            *slot = line(cells);
        }
    }
    for b in body.iter_mut().filter(|b| b.is_empty()) {
        *b = line(&[]);
    }
    if headers.is_empty() {
        headers = line(&[]);
    }
    Ok(SheetTable { headers, rows: body, total: usize::try_from(last - 1).unwrap_or(0), sheets })
}

/// マスタの EXCEL（lib/navi_book._read_sheet）。シートの 1 行目を見出しに、2 行目から「見出し→文字」の辞書の並びにする。
/// 値は Python の `str(値)` と同じ文字（文字のセルと整数のセルだけ。小数・真偽・日付・誤り・空の文字・制御文字と `_x` を含む文字は決まらないので None）。
/// 空のセルは辞書に入れない（Python は None で、`_pick` は無いのと同じに扱う）。見出しが空の列は読まない。
/// シートが無いブックは空の並び（Python と同じ）。同じと言い切れない形（読めない・シート名の重なり・見出しの重なり・1 行目が無い・行の並びが乱れた物）は None。
pub fn text_sheet_rows(data: Rc<Vec<u8>>, sheets: &[&str]) -> Option<Vec<Vec<HashMap<String, String>>>> {
    let titles = sheet_titles(data.clone())?;
    let book = Book::open(data).ok()?;
    sheets.iter().map(|name| if titles.iter().any(|t| t == name) { text_rows(&book, name) } else { Some(Vec::new()) }).collect()
}

/// 1 つのセルの `str()`（読み方が決まる形だけ）。
fn plain_text(c: &Cell) -> Option<Option<String>> {
    match c {
        Cell::Null => Some(None),
        Cell::Int(i) => Some(Some(i.to_string())),
        Cell::Str(t) if header_text_is_plain(t) => Some(Some(t.clone())),
        _ => None,
    }
}

fn text_rows(book: &Book, name: &str) -> Option<Vec<HashMap<String, String>>> {
    let rows = book.rows(name, None).ok()?;
    let mut last = 0;
    for (r, cells) in rows.iter() {
        if *r <= last || cells.windows(2).any(|w| w[0].0 >= w[1].0) || cells.iter().any(|(c, _)| *c < 1) {
            return None;
        }
        last = *r;
    }
    // 書いてある使っている範囲（<dimension>）の外のセルがあると、openpyxl の読み取り専用は読まない・数え方が変わるので回す
    if let Some((lo_r, lo_c, hi_r, hi_c)) = book.dimension(name).ok()? {
        if lo_r != 1 || lo_c != 1 || rows.iter().any(|(r, cells)| cells.iter().any(|(c, _)| *r > hi_r || *c > hi_c)) {
            return None;
        }
    }
    let first = rows.first()?;
    // 1 行目が無い（2 行目から始まる）シートは、openpyxl の行の数え方に合わせられないので回す。何も無いシートは空
    if first.0 != 1 {
        return None;
    }
    let mut head: Vec<(i64, String)> = Vec::new();
    for (c, cell) in &first.1 {
        if let Some(t) = plain_text(cell)? {
            let t = crate::pyish::strip(&t).to_string();
            if !t.is_empty() {
                head.push((*c, t));
            }
        }
    }
    if head.is_empty() {
        return Some(Vec::new());
    }
    for (i, (_, h)) in head.iter().enumerate() {
        if head[..i].iter().any(|(_, g)| g == h) {
            return None; // 見出しの重なり（あとの物が勝つ・空のセルで消える）は Python の列の数え方に頼るので回す
        }
    }
    let mut out = Vec::new();
    for (_, cells) in rows.iter().skip(1) {
        let mut texts = Vec::new();
        for (c, cell) in cells {
            texts.push((*c, plain_text(cell)?));
        }
        // 空の行（全部が空か、空白だけ）は飛ばす
        if !texts.iter().any(|(_, t)| t.as_deref().is_some_and(|t| !crate::pyish::strip(t).is_empty())) {
            continue;
        }
        let mut row = HashMap::new();
        for (c, t) in texts {
            if let (Some(t), Some((_, h))) = (t, head.iter().find(|(hc, _)| *hc == c)) {
                row.insert(h.clone(), t);
            }
        }
        out.push(row);
    }
    Some(out)
}

/// 見出しの文字を、openpyxl と同じに読めると言える形（空でない・制御文字（タブと改行を除く）と `_x` が無い）。
fn header_text_is_plain(t: &str) -> bool {
    !t.is_empty() && !t.contains("_x") && !t.chars().any(|c| c.is_control() && !matches!(c, '\t' | '\n'))
}

#[cfg(test)]
mod header_tests {
    use super::*;

    fn written(name: &str, sheet: &str, headers: &[&str]) -> Rc<Vec<u8>> {
        let h: Vec<String> = headers.iter().map(|s| s.to_string()).collect();
        let path = std::env::temp_dir().join(format!("hdr_{}_{name}.xlsx", std::process::id()));
        crate::export::write_xlsx_direct(&path, sheet, &h, &[vec!["x".to_string(); h.len()]], &vec!["text"; h.len()]).ok().unwrap();
        let bytes = std::fs::read(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        Rc::new(bytes)
    }

    #[test]
    fn reads_the_header_this_app_writes() {
        let b = written("a", "集計", &["受注日", "品番", "数量"]);
        assert_eq!(header_names(b.clone(), None), Some(vec!["受注日".into(), "品番".into(), "数量".into()]));
        // 指定のシートが無ければ先頭のシート（1 枚しか無いので同じ）
        assert_eq!(header_names(b.clone(), Some("無い")), header_names(b, Some("集計")));
    }

    #[test]
    fn declines_forms_it_cannot_promise_to_read_like_openpyxl() {
        assert_eq!(header_names(Rc::new(b"PK\x03\x04dummy".to_vec()), None), None);
        assert_eq!(header_names(Rc::new(Vec::new()), None), None);
        assert_eq!(header_names(written("b", "s", &["a_x000D_b"]), None), None);
        assert_eq!(header_names(written("d", "s", &[""]), None), None);
        assert!(!header_text_is_plain("a_x005F_b") && !header_text_is_plain("a\u{1}b") && header_text_is_plain("a\tb\nc"));
    }
}
