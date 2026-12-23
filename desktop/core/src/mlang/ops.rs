//! M 言語の値の扱いと演算（lib/navi_m.py の type_name・is_type・equal・compare・sort_key・truthy・_arith・concat・_not・_neg・
//! item_of・field_of・project・_show）。文の文言は Python と同じ。日付・表・関数は、あとの段で足す。

use super::parse::MType;
use super::value::{force, merr, EvalErr, MErr, MRecord, Value, R};
use std::cmp::Ordering;

const TWO53: f64 = 9_007_199_254_740_992.0;

pub fn type_name(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "logical",
        Value::Int(_) | Value::Float(_) => "number",
        Value::Text(_) => "text",
        Value::List(_) => "list",
        Value::Record(_) => "record",
        Value::Type(_) => "type",
        Value::Function(_) => "function",
        Value::Lazy(_) | Value::ErrorCell(_) => "any", // 呼ぶ前に force する
        Value::Date(_) => "date",
        Value::DateTime(_) => "datetime",
        Value::DateTimeZone(..) => "datetimezone",
        Value::Time(_) => "time",
        Value::Duration(_) => "duration",
        Value::Table(_) => "table",
        Value::Binary(_) => "binary",
    }
}

/// v is t。数の細かい型（Int64.Type）は number として見る（Power Query と同じ）。
pub fn is_type(v: &Value, t: &MType) -> bool {
    let k = t.kind.as_str();
    if k == "any" {
        return true;
    }
    if matches!(v, Value::Null) {
        return k == "null" || t.nullable;
    }
    if k == "anynonnull" {
        return true;
    }
    type_name(v) == k
}

fn is_number(v: &Value) -> bool {
    matches!(v, Value::Int(_) | Value::Float(_))
}

/// navi_m.num: 整数で表せる小数は整数にそろえる。
pub fn num_of_float(f: f64) -> Value {
    if f.is_finite() && f.fract() == 0.0 && f.abs() < TWO53 {
        Value::Int(f as i128)
    } else {
        Value::Float(f)
    }
}

/// 整数と小数の大小（Python は丸めずに厳密に比べる）。NaN は比べられない（None）。
fn cmp_int_float(i: i128, f: f64) -> Option<Ordering> {
    if f.is_nan() {
        return None;
    }
    if f.is_infinite() {
        return Some(if f > 0.0 { Ordering::Less } else { Ordering::Greater });
    }
    if f >= 1.0e38 {
        return Some(Ordering::Less);
    }
    if f <= -1.0e38 {
        return Some(Ordering::Greater);
    }
    let fl = f.floor();
    let fi = fl as i128;
    match i.cmp(&fi) {
        Ordering::Equal => Some(if f > fl { Ordering::Less } else { Ordering::Equal }),
        o => Some(o),
    }
}

/// 数どうしの大小（Python の a < b・a == b）。NaN が絡めば None。
fn cmp_num(a: &Value, b: &Value) -> Option<Ordering> {
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => Some(x.cmp(y)),
        (Value::Float(x), Value::Float(y)) => x.partial_cmp(y),
        (Value::Int(x), Value::Float(y)) => cmp_int_float(*x, *y),
        (Value::Float(x), Value::Int(y)) => cmp_int_float(*y, *x).map(Ordering::reverse),
        _ => None,
    }
}

pub fn equal(a: &Value, b: &Value) -> R<bool> {
    let (a, b) = (force(a)?, force(b)?);
    Ok(match (&a, &b) {
        (Value::Null, _) | (_, Value::Null) => matches!((&a, &b), (Value::Null, Value::Null)),
        (Value::Bool(_), _) | (_, Value::Bool(_)) => matches!((&a, &b), (Value::Bool(x), Value::Bool(y)) if x == y),
        _ if is_number(&a) && is_number(&b) => cmp_num(&a, &b) == Some(Ordering::Equal),
        _ if type_name(&a) != type_name(&b) => false,
        (Value::List(x), Value::List(y)) => {
            if x.len() != y.len() {
                return Ok(false);
            }
            for (p, q) in x.iter().zip(y) {
                if !equal(p, q)? {
                    return Ok(false);
                }
            }
            true
        }
        (Value::Record(x), Value::Record(y)) => {
            fn set(r: &MRecord) -> std::collections::BTreeSet<&String> {
                r.names.iter().collect()
            }
            if set(x) != set(y) {
                return Ok(false);
            }
            for n in &x.names {
                let (p, q) = (&x.vals[x.position(n).unwrap_or(0)], &y.vals[y.position(n).unwrap_or(0)]);
                if !equal(p, q)? {
                    return Ok(false);
                }
            }
            true
        }
        (Value::Table(x), Value::Table(y)) => {
            if x.columns != y.columns || x.rows.len() != y.rows.len() {
                return Ok(false);
            }
            for (ra, rb) in x.rows.iter().zip(&y.rows) {
                for (p, q) in ra.iter().zip(rb) {
                    if !equal(p, q)? {
                        return Ok(false);
                    }
                }
            }
            true
        }
        (Value::Type(x), Value::Type(y)) => x.kind == y.kind && x.facet == y.facet && x.nullable == y.nullable,
        (Value::Text(x), Value::Text(y)) => x == y,
        (Value::Function(x), Value::Function(y)) => std::rc::Rc::ptr_eq(x, y),
        (Value::Binary(x), Value::Binary(y)) => *x.data()? == *y.data()?,
        _ if super::temporal::cmp(&a, &b).is_some() => super::temporal::cmp(&a, &b) == Some(Ordering::Equal),
        _ => false,
    })
}

const ORDERABLE: [&str; 8] = ["number", "text", "logical", "date", "datetime", "datetimezone", "time", "duration"];

/// < > のための比べ方。どちらかが null なら None。NaN が絡めば 0（Python は a<b も a>b も偽 → 0）。
pub fn compare(a: &Value, b: &Value) -> R<Option<i8>> {
    let (a, b) = (&force(a)?, &force(b)?);
    if matches!(a, Value::Null) || matches!(b, Value::Null) {
        return Ok(None);
    }
    let (ta, tb) = (type_name(a), type_name(b));
    if ta != tb || !ORDERABLE.contains(&ta) {
        return merr(format!("{ta} と {tb} は大小を比べられません。"));
    }
    let o = match (a, b) {
        (Value::Text(x), Value::Text(y)) => Some(x.cmp(y)),
        (Value::Bool(x), Value::Bool(y)) => Some(x.cmp(y)),
        _ if super::temporal::cmp(a, b).is_some() => super::temporal::cmp(a, b),
        _ => cmp_num(a, b),
    };
    Ok(Some(match o {
        Some(Ordering::Less) => -1,
        Some(Ordering::Greater) => 1,
        _ => 0,
    }))
}

/// 並べ替えの順（navi_m.sort_key の順）。null がいちばん前、次に logical・number・text。ほかの種類は Unsupported。
pub fn sort_cmp(a: &Value, b: &Value) -> R<Ordering> {
    fn rank(v: &Value) -> R<u8> {
        Ok(match v {
            Value::Null => 0,
            Value::Bool(_) => 1,
            Value::Int(_) | Value::Float(_) => 2,
            Value::Date(_) => 3,
            Value::DateTime(_) => 4,
            Value::DateTimeZone(..) => 5,
            Value::Time(_) => 6,
            Value::Duration(_) => 7,
            Value::Text(_) => 8,
            _ => return Err(EvalErr::Unsupported),
        })
    }
    let (ra, rb) = (rank(a)?, rank(b)?);
    if ra != rb {
        return Ok(ra.cmp(&rb));
    }
    Ok(match (a, b) {
        (Value::Bool(x), Value::Bool(y)) => x.cmp(y),
        (Value::Text(x), Value::Text(y)) => x.cmp(y),
        (Value::Null, Value::Null) => Ordering::Equal,
        _ if rank_of_temporal(a) => return super::temporal::sort_cmp(a, b),
        _ => {
            // NaN は -inf として並べる
            let fix = |v: &Value| match v {
                Value::Float(f) if f.is_nan() => Value::Float(f64::NEG_INFINITY),
                other => other.clone(),
            };
            cmp_num(&fix(a), &fix(b)).unwrap_or(Ordering::Equal)
        }
    })
}

fn rank_of_temporal(v: &Value) -> bool {
    matches!(v, Value::Date(_) | Value::DateTime(_) | Value::DateTimeZone(..) | Value::Time(_) | Value::Duration(_))
}

pub fn truthy(v: &Value, whence: &str) -> R<bool> {
    match &force(v)? {
        Value::Bool(b) => Ok(*b),
        other => merr(format!("{whence}が true／false ではありません（{}）。", type_name(other))),
    }
}

fn to_f64(v: &Value) -> f64 {
    match v {
        Value::Int(i) => *i as f64,
        Value::Float(f) => *f,
        _ => 0.0,
    }
}

fn is_zero(v: &Value) -> bool {
    match v {
        Value::Int(i) => *i == 0,
        Value::Float(f) => *f == 0.0,
        _ => false,
    }
}

fn is_positive(v: &Value) -> bool {
    match v {
        Value::Int(i) => *i > 0,
        Value::Float(f) => *f > 0.0,
        _ => false,
    }
}

/// 数の四則（navi_m._arith の数のところ）。
fn arith_num(op: &str, a: &Value, b: &Value) -> R<Value> {
    if let (Value::Int(x), Value::Int(y)) = (a, b) {
        let r = match op {
            "+" => x.checked_add(*y),
            "-" => x.checked_sub(*y),
            "*" => x.checked_mul(*y),
            _ => None,
        };
        if op != "/" {
            return r.map(Value::Int).ok_or(EvalErr::Unsupported);
        }
    }
    match op {
        "+" => Ok(num_of_float(to_f64(a) + to_f64(b))),
        "-" => Ok(num_of_float(to_f64(a) - to_f64(b))),
        "*" => Ok(num_of_float(to_f64(a) * to_f64(b))),
        _ => {
            if is_zero(b) {
                if is_zero(a) || matches!(a, Value::Float(f) if f.is_nan()) {
                    return Ok(Value::Float(f64::NAN));
                }
                return Ok(Value::Float(if is_positive(a) { f64::INFINITY } else { f64::NEG_INFINITY }));
            }
            // 整数どうしの割り算は Python は丸めを1度だけにする。2^53 以上の整数は、2度丸めると食い違うので決めない
            for v in [a, b] {
                if matches!(v, Value::Int(i) if i.unsigned_abs() >= (1u128 << 53)) {
                    return Err(EvalErr::Unsupported);
                }
            }
            Ok(num_of_float(to_f64(a) / to_f64(b)))
        }
    }
}

pub fn arith(op: &str, a: &Value, b: &Value) -> R<Value> {
    let (a, b) = (&force(a)?, &force(b)?);
    if matches!(a, Value::Null) || matches!(b, Value::Null) {
        return Ok(Value::Null);
    }
    if is_number(a) && is_number(b) {
        return arith_num(op, a, b);
    }
    if let Some(r) = super::temporal::arith(op, a, b) {
        return r;
    }
    let (ta, tb) = (type_name(a), type_name(b));
    let hint = if op == "+" && (ta == "text" || tb == "text") { "（文字をつなぐときは & を使います）" } else { "" };
    merr(format!("演算子 {op} は {ta} と {tb} に使えません{hint}。"))
}

pub fn concat(a: &Value, b: &Value) -> R<Value> {
    let (a, b) = (&force(a)?, &force(b)?);
    if matches!(a, Value::Null) || matches!(b, Value::Null) {
        return Ok(Value::Null);
    }
    match (a, b) {
        (Value::Text(x), Value::Text(y)) => Ok(Value::Text(format!("{x}{y}"))),
        (Value::List(x), Value::List(y)) => Ok(Value::List(x.iter().chain(y).cloned().collect())),
        (Value::Record(x), Value::Record(y)) => {
            // Python は {n: a.raw(n)} → 同じ名前は index（あとの位置）の値
            let first: Vec<(String, Value)> = x.names.iter().map(|n| (n.clone(), x.vals[x.position(n).unwrap_or(0)].clone())).collect();
            let second: Vec<(String, Value)> = y.names.iter().map(|n| (n.clone(), y.vals[y.position(n).unwrap_or(0)].clone())).collect();
            Ok(Value::Record(MRecord::of(first.into_iter().chain(second).collect())))
        }
        (Value::Table(x), Value::Table(y)) => Ok(Value::Table(std::rc::Rc::new(super::table::combine(&[x.clone(), y.clone()], None)?))),
        _ => match super::temporal::concat(a, b) {
            Some(v) => Ok(v),
            None => merr(format!("演算子 & は {} と {} に使えません。", type_name(a), type_name(b))),
        },
    }
}

pub fn not(a: &Value) -> R<Value> {
    let a = &force(a)?;
    if matches!(a, Value::Null) {
        return Ok(Value::Null);
    }
    Ok(Value::Bool(!truthy(a, "not の値")?))
}

pub fn neg(a: &Value) -> R<Value> {
    match &force(a)? {
        Value::Null => Ok(Value::Null),
        Value::Int(i) => i.checked_neg().map(Value::Int).ok_or(EvalErr::Unsupported),
        Value::Float(f) => Ok(num_of_float(-f)),
        other => match super::temporal::neg(other) {
            Some(r) => r,
            None => merr(format!("- は {} に使えません。", type_name(other))),
        },
    }
}

/// x{…}（リストだけ。表はあとの段）。
pub fn item_of(target: &Value, key: &Value, optional: bool) -> R<Value> {
    let (target, key) = (&force(target)?, &force(key)?);
    match target {
        Value::List(items) => {
            if !is_number(key) {
                return merr("リストの要素は番号で指定します。");
            }
            let i: i128 = match key {
                Value::Int(i) => *i,
                Value::Float(f) if f.is_finite() && f.abs() < 1.0e30 => f.trunc() as i128, // int(2.7) = 2
                _ => return Err(EvalErr::Unsupported),                                     // int(nan)・int(inf) は Python が落ちる
            };
            if i >= 0 && (i as usize) < items.len() {
                return force(&items[i as usize]);
            }
            if optional {
                return Ok(Value::Null);
            }
            merr(format!("リストの要素が足りません（{i}番目を読もうとしましたが、{}個しかありません）。", items.len()))
        }
        Value::Table(t) => {
            if is_number(key) {
                let i: i128 = match key {
                    Value::Int(i) => *i,
                    Value::Float(f) if f.is_finite() && f.abs() < 1.0e30 => f.trunc() as i128,
                    _ => return Err(EvalErr::Unsupported),
                };
                if i >= 0 && (i as usize) < t.rows.len() {
                    return Ok(Value::Record(t.record(&t.rows[i as usize])));
                }
                if optional {
                    return Ok(Value::Null);
                }
                return merr(format!("テーブルの行が足りません（{i}番目を読もうとしましたが、{}行しかありません）。", t.rows.len()));
            }
            if let Value::Record(k) = key {
                let mut cols = Vec::new();
                for n in &k.names {
                    cols.push((t.col(n)?, force(&k.vals[k.position(n).unwrap_or(0)])?));
                }
                let mut hits = Vec::new();
                for r in &t.rows {
                    let mut all = true;
                    for (i, v) in &cols {
                        if !equal(&r[*i], v)? {
                            all = false;
                            break;
                        }
                    }
                    if all {
                        hits.push(r);
                    }
                }
                return match hits.len() {
                    1 => Ok(Value::Record(t.record(hits[0]))),
                    0 if optional => Ok(Value::Null),
                    0 => {
                        let mut what = Vec::new();
                        for n in &k.names {
                            what.push(format!("{n}={}", show(&k.vals[k.position(n).unwrap_or(0)])?));
                        }
                        let hint = if k.names.iter().any(|n| n == "Item") {
                            "シート名・テーブル名が合っているか確かめてください。"
                        } else {
                            ""
                        };
                        merr(format!("キーに一致する行がありませんでした（{}）。{hint}", what.join(", ")))
                    }
                    _ => merr("キーに一致する行が複数ありました。"),
                };
            }
            merr("テーブルの行は番号かレコードで指定します。")
        }
        Value::Null if optional => Ok(Value::Null),
        other => merr(format!("{} に {{…}} は使えません。", type_name(other))),
    }
}

pub fn field_of(target: &Value, name: &str, optional: bool) -> R<Value> {
    match &force(target)? {
        Value::Record(r) => {
            if optional && !r.has(name) {
                return Ok(Value::Null);
            }
            match r.position(name) {
                Some(i) => force(&r.vals[i]),
                None => Err(EvalErr::M(missing_field(name))),
            }
        }
        Value::Table(t) => {
            if optional && t.index(name).is_none() {
                return Ok(Value::Null);
            }
            let i = t.col(name)?;
            Ok(Value::List(t.rows.iter().map(|r| r[i].clone()).collect()))
        }
        Value::Null if optional => Ok(Value::Null),
        other => merr(format!("{} から [{name}] は読めません（レコードかテーブルではありません）。", type_name(other))),
    }
}

pub fn project(target: &Value, names: &[String], optional: bool) -> R<Value> {
    match &force(target)? {
        Value::Record(r) => {
            let mut pairs = Vec::new();
            for n in names {
                match r.position(n) {
                    Some(i) => pairs.push((n.clone(), r.vals[i].clone())),
                    None if optional => pairs.push((n.clone(), Value::Null)),
                    None => return Err(EvalErr::M(missing_field(n))),
                }
            }
            Ok(Value::Record(MRecord::of(pairs)))
        }
        other => merr(format!("{} に [[…]] は使えません。", type_name(other))),
    }
}

fn missing_field(name: &str) -> MErr {
    MErr::with_detail(format!("レコードのフィールド「{name}」が見つかりませんでした。"), "Field", name)
}

/// 型の名前（MType.name）。
pub fn type_display(t: &MType) -> String {
    let base = match &t.facet {
        Some(f) => format!("{f}.Type"),
        None => t.kind.clone(),
    };
    let nullable = if t.nullable && t.kind != "any" && t.kind != "null" { "nullable " } else { "" };
    format!("{nullable}{base}")
}

/// 誤りの文に値を書くときの形（navi_m._show）。リスト・レコードの str は Python の repr なので、あとの段。
pub fn show(v: &Value) -> R<String> {
    let v = match force(v) {
        Ok(v) => v,
        Err(EvalErr::M(_)) => return Ok("Error".into()),
        Err(e) => return Err(e),
    };
    Ok(match &v {
        Value::Null => "null".into(),
        Value::Text(s) => format!("\"{s}\""),
        Value::Bool(b) => if *b { "True" } else { "False" }.into(),
        Value::Int(i) => i.to_string(),
        Value::Float(f) => crate::pyish::float_repr(*f),
        Value::Type(t) => format!("type {}", type_display(t)),
        Value::Record(r) => format!("[{}]", r.names.iter().map(|n| format!("{n}=…")).collect::<Vec<_>>().join(", ")),
        Value::List(_) | Value::Function(_) | Value::Lazy(_) => return Err(EvalErr::Unsupported),
        Value::Table(t) => format!("<table {}行×{}列>", t.rows.len(), t.columns.len()),
        other => super::temporal::str_of(other).ok_or(EvalErr::Unsupported)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn i(n: i128) -> Value {
        Value::Int(n)
    }

    #[test]
    fn numbers_like_python() {
        assert_eq!(arith("/", &i(6), &i(3)).unwrap(), i(2), "6/3 は整数");
        assert_eq!(arith("+", &i(1), &Value::Float(0.5)).unwrap(), Value::Float(1.5));
        assert_eq!(arith("*", &Value::Float(0.5), &i(4)).unwrap(), i(2));
        assert!(matches!(arith("/", &i(1), &i(0)).unwrap(), Value::Float(f) if f.is_infinite() && f > 0.0));
        assert!(matches!(arith("/", &i(0), &i(0)).unwrap(), Value::Float(f) if f.is_nan()));
        assert!(equal(&i(1), &Value::Float(1.0)).unwrap() && !equal(&Value::Bool(true), &i(1)).unwrap());
        assert!(!equal(&i((1 << 53) + 1), &Value::Float(9_007_199_254_740_992.0)).unwrap(), "整数と小数は丸めずに比べる");
        assert_eq!(compare(&Value::Float(f64::NAN), &i(1)).unwrap(), Some(0), "NaN は 0（Python の a<b も a>b も偽）");
        assert_eq!(compare(&i(1), &Value::Text("a".into())).unwrap_err(), EvalErr::M(MErr::new("number と text は大小を比べられません。")));
    }
}
