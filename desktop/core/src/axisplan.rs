//! 行を分ける軸の割り当て（app.py の balance_values・split_period_range・axis_usable_parts・plan_axis_split。段 N4-9）。
//!
//! 軸の値（または期間）を、片（パート）の数へ配る。ここへ渡す軸は、実行の直前にサーバーから読み直したものを使う
//! （事前に調べた一覧のまま配ると、中身が動くものでは取りこぼす）。値の配り方は、重みの合計が揃うように重い値から軽い組へ。
//! Python と同じ答えになるか分からない物（全角の数字を含む期間・負の年・1000 年より前など）は `Unsure` で返し、呼ぶ側が Python へ回す。
//! まだ実行から呼ばれない（分割で取る道を Rust へ移す段で使う）。
use crate::splitmodel::round_n;
use crate::{pyish, rowaxis};
use chrono::{Datelike, Duration, NaiveDate};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};

/// Python と同じ答えになるか分からない。
#[derive(Debug, PartialEq)]
pub struct Unsure;

type R<T> = Result<T, Unsure>;

/// 値の組 1 つ。
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    pub values: Vec<String>,
    pub weight: f64,
}

/// 値を parts 組へ配る（balance_values）。重み（その値の行数の目安）があれば、重みの合計が均等になるように配る。
/// 重みが分からない値は「よくある大きさ」＝中央値として扱う（平均だと、ひとつの値が全体の大半を占める軸で実態から離れる）。
pub fn balance_values(values: &[String], parts: i64, weights: Option<&Map<String, Value>>) -> R<Option<Vec<Group>>> {
    let parts = parts.max(1) as usize;
    if values.len() < parts {
        return Ok(None);
    }
    let set: HashSet<&String> = values.iter().collect();
    let mut w: HashMap<String, f64> = HashMap::new();
    for (k, v) in weights.into_iter().flatten() {
        if set.contains(k) {
            // float(v)。数でない物は Python は例外（TypeError・ValueError）なので、同じには決められない
            let f = match v {
                Value::Number(n) => n.as_f64().ok_or(Unsure)?,
                Value::Bool(b) => f64::from(u8::from(*b)),
                _ => return Err(Unsure),
            };
            w.insert(k.clone(), f);
        }
    }
    let mut fill = 1.0f64;
    if !w.is_empty() {
        let mut s: Vec<f64> = w.values().copied().collect();
        s.sort_by(f64::total_cmp);
        let m = s.len();
        let mid = if m % 2 == 1 { s[m / 2] } else { (s[m / 2 - 1] + s[m / 2]) / 2.0 };
        fill = mid.max(1.0);
    }
    let mut items: Vec<(f64, &String)> = values.iter().map(|v| (w.get(v).copied().unwrap_or(fill), v)).collect();
    items.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(b.1)));
    let mut bins: Vec<(f64, Vec<String>)> = (0..parts).map(|_| (0.0, vec![])).collect();
    for (wt, v) in items {
        let mut best = 0usize;
        for (i, b) in bins.iter().enumerate().skip(1) {
            let cur = &bins[best];
            if b.0 < cur.0 || (b.0 == cur.0 && b.1.len() < cur.1.len()) {
                best = i;
            }
        }
        bins[best].0 += wt;
        bins[best].1.push(v.clone());
    }
    if bins.iter().any(|b| b.1.is_empty()) {
        return Ok(None);
    }
    Ok(Some(bins.into_iter().map(|(wt, values)| Group { values, weight: round_n(wt, 1) }).collect()))
}

fn text_of(v: &Value) -> String {
    if pyish::truthy(v) {
        pyish::py_str(v)
    } else {
        String::new()
    }
}

fn digits8(s: &str) -> R<bool> {
    if s.chars().count() != 8 {
        return Ok(false);
    }
    if s.chars().all(|c| c.is_ascii_digit()) {
        return Ok(true);
    }
    // 全角などの数字は Python の isdigit が真になり int() も通る。同じには決められない
    if s.chars().any(|c| !c.is_ascii() && pyish::digit(c).is_some()) {
        return Err(Unsure);
    }
    Ok(false)
}

fn int_of(s: &str) -> i64 {
    s.parse().unwrap_or(0)
}

/// YYYYMMDD の期間を parts 等分する（split_period_range）。月度指定（末尾 00）はその形のまま返す。割れなければ None。
pub fn split_period_range(start: &Value, end: &Value, parts: i64) -> R<Option<Vec<(String, String)>>> {
    let (start, end) = (text_of(start), text_of(end));
    if !digits8(&start)? || !digits8(&end)? {
        return Ok(None);
    }
    let n = parts;
    if n < 1 {
        return Err(Unsure); // Python は 0 で割る・空の範囲
    }
    let month = start.ends_with("00") && end.ends_with("00");
    if month {
        let a = int_of(&start[..4]) * 12 + int_of(&start[4..6]) - 1;
        let b = int_of(&end[..4]) * 12 + int_of(&end[4..6]) - 1;
        if b <= a {
            return Ok(None);
        }
        let step = (b - a + 1) as f64 / n as f64;
        let mut out = vec![];
        for i in 0..n {
            let lo = a + (i as f64 * step).round_ties_even() as i64;
            let mut hi = a + ((i + 1) as f64 * step).round_ties_even() as i64 - 1;
            if i == n - 1 {
                hi = b;
            }
            if hi < lo {
                return Ok(None);
            }
            if lo < 0 {
                return Err(Unsure);
            }
            out.push((format!("{:04}{:02}00", lo / 12, lo % 12 + 1), format!("{:04}{:02}00", hi / 12, hi % 12 + 1)));
        }
        return Ok(Some(out));
    }
    let ymd = |s: &str| -> Option<NaiveDate> {
        let y = int_of(&s[..4]);
        if y < 1 {
            return None;
        }
        NaiveDate::from_ymd_opt(y as i32, int_of(&s[4..6]) as u32, int_of(&s[6..8]) as u32)
    };
    let (Some(a), Some(b)) = (ymd(&start), ymd(&end)) else { return Ok(None) };
    let days = (b - a).num_days();
    if days < n {
        return Ok(None);
    }
    let fmt = |d: NaiveDate| -> R<String> {
        if d.year() < 1000 {
            return Err(Unsure); // strftime('%Y') の 0 埋めは環境で違う
        }
        Ok(d.format("%Y%m%d").to_string())
    };
    let mut out = vec![];
    for i in 0..n {
        let lo = a + Duration::days((i as f64 * days as f64 / n as f64).round_ties_even() as i64);
        let hi = if i < n - 1 { a + Duration::days(((i + 1) as f64 * days as f64 / n as f64).round_ties_even() as i64 - 1) } else { b };
        if hi < lo {
            return Ok(None);
        }
        out.push((fmt(lo)?, fmt(hi)?));
    }
    Ok(Some(out))
}

/// その軸で実際に何分割できるか（axis_usable_parts）。頼まれた数に届かなければ、届く数まで落とす。
pub fn axis_usable_parts(axis: &Map<String, Value>, want: i64) -> R<i64> {
    let want = want.max(1);
    if pyish::truthy(axis.get("is_time").unwrap_or(&Value::Null)) {
        let period = axis.get("period").filter(|v| pyish::truthy(v)).and_then(Value::as_object);
        let (f, t) = (period.and_then(|p| p.get("from")).unwrap_or(&Value::Null), period.and_then(|p| p.get("to")).unwrap_or(&Value::Null));
        let mut n = want;
        while n > 1 {
            if split_period_range(f, t, n)?.is_some() {
                return Ok(n);
            }
            n -= 1;
        }
        return Ok(1);
    }
    let cats = axis.get("categories").and_then(Value::as_array).map_or(0, Vec::len) as i64;
    Ok(want.min(cats).max(1))
}

fn need<'a>(axis: &'a Map<String, Value>, k: &str) -> R<&'a Value> {
    axis.get(k).ok_or(Unsure)
}

/// 軸をパートへ割り当てる（plan_axis_split）。時間型は期間を等分し、それ以外は値を組に配る。割れなければ None。
pub fn plan_axis_split(
    axis: &Map<String, Value>,
    parts: i64,
    weights: Option<&Map<String, Value>>,
    total_rows: i64,
) -> R<Option<Vec<Value>>> {
    let parts = parts.max(1);
    if parts < 2 {
        return Ok(None);
    }
    if pyish::truthy(axis.get("is_time").unwrap_or(&Value::Null)) {
        let period = axis.get("period").filter(|v| pyish::truthy(v)).and_then(Value::as_object);
        let (f, t) = (period.and_then(|p| p.get("from")).unwrap_or(&Value::Null), period.and_then(|p| p.get("to")).unwrap_or(&Value::Null));
        let Some(cuts) = split_period_range(f, t, parts)? else { return Ok(None) };
        let each = if total_rows != 0 { total_rows / parts } else { 0 };
        let mut out = vec![];
        for (i, (from, to)) in cuts.into_iter().enumerate() {
            out.push(json!({"index": i + 1, "row_axis": {
                "kind": "period", "column": need(axis, "name")?, "locate": need(axis, "locate")?, "location": need(axis, "location")?,
                "index": need(axis, "index")?, "part": i + 1, "parts": parts, "from": from, "to": to, "total_rows": total_rows, "expect_rows": each}}));
        }
        return Ok(Some(out));
    }
    let vals: Vec<String> = axis.get("categories").and_then(Value::as_array).map_or(vec![], |a| a.iter().map(pyish::py_str).collect());
    let Some(groups) = balance_values(&vals, parts, weights)? else { return Ok(None) };
    // 行数の見込み。所要時間の記録がまだ無い RNE では total_rows=0 で渡ってくるため、直近の出力から数えた重みの合計で代える
    let mut total_rows = total_rows;
    if total_rows == 0 {
        if let Some(w) = weights.filter(|w| !w.is_empty()) {
            let mut sum = 0.0f64;
            for v in w.values() {
                sum += match v {
                    Value::Number(n) => n.as_f64().ok_or(Unsure)?,
                    Value::Bool(b) => f64::from(u8::from(*b)),
                    _ => return Err(Unsure),
                };
            }
            total_rows = sum.trunc() as i64;
        }
    }
    let total_w: f64 = groups.iter().map(|g| g.weight).sum();
    let mut out = vec![];
    for (i, g) in groups.iter().enumerate() {
        let mine: HashSet<&String> = g.values.iter().collect();
        let expect = if total_rows != 0 && total_w != 0.0 { (total_rows as f64 * g.weight / total_w).round_ties_even() as i64 } else { 0 };
        let others: Vec<&String> = vals.iter().filter(|v| !mine.contains(v)).collect();
        out.push(json!({"index": i + 1, "row_axis": {
            "kind": "category", "column": need(axis, "name")?, "locate": need(axis, "locate")?, "location": need(axis, "location")?,
            "index": need(axis, "index")?, "part": i + 1, "parts": parts, "values": g.values, "others": others,
            "total_rows": total_rows, "expect_rows": expect, "weight": g.weight}}));
    }
    let _ = rowaxis::axis_priority; // 軸の選び方は rowaxis.rs
    Ok(Some(out))
}

/// 試験の入り口用。
pub fn groups_json(g: Option<Vec<Group>>) -> Value {
    match g {
        None => Value::Null,
        Some(v) => Value::Array(v.into_iter().map(|x| json!({"values": x.values, "weight": x.weight})).collect()),
    }
}
