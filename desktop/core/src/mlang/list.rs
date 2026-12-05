//! M の標準の関数のうち、リスト（List.*。lib/navi_mlib.py の「リスト」の節）の、Rust へ移した物（段 6 の第 4 回）。
//!
//! この回は、鍵（_key）・並べ替え（sort_key）・合計（math.fsum）・日付を使わない物。要素は求めずにそのまま持ち回る（Python の list と同じ）。
//! Python の例外は「関数名: 理由」の誤りで、同じ文を返す。同じにできない物は Unsupported（Python へ回す）。

use super::eval::call;
use super::library::{py_err, py_int, Reg};
use super::ops::{num_of_float, sort_cmp, truthy, type_name};
use super::text::{guard_size, occurrence, opt_pos, pslice};
use super::value::{force, merr, EvalErr, Value, R};
use std::collections::{HashMap, HashSet};

/// 1回の関数で作る値の件数の上限（navi_mlib.M_MAX_ITEMS）。
const MAX_ITEMS: i128 = 10_000_000;

/// _lst: リスト（求めた値）。
fn lst(v: &Value, fname: &str) -> R<Vec<Value>> {
    match force(v)? {
        Value::List(items) => Ok(items),
        other => merr(format!(
            "{} にはリストを渡します（{} が渡されました）。",
            if fname.is_empty() { "この関数" } else { fname },
            type_name(&other)
        )),
    }
}

/// _vals: 求めた値の並び。
fn vals(items: &[Value]) -> R<Vec<Value>> {
    items.iter().map(force).collect()
}

/// _fn: 関数。
fn func(v: &Value) -> R<Value> {
    match force(v)? {
        f @ Value::Function(_) => Ok(f),
        other => merr(format!("関数が要るところに {} があります。", type_name(&other))),
    }
}

/// _is_true: null は false、それ以外は真偽でなければ誤り。
pub(super) fn is_true(v: &Value) -> R<bool> {
    match force(v)? {
        Value::Null => Ok(false),
        other => truthy(&other, "条件"),
    }
}

/// _first_n / _skip_n が見る引数: 関数か、数（null は既定）。
enum Count {
    Func(Value),
    Num(Option<i128>),
}

fn count_arg(fname: &str, v: &Value) -> R<Count> {
    Ok(match force(v)? {
        f @ Value::Function(_) => Count::Func(f),
        Value::Null => Count::Num(None),
        other => Count::Num(Some(py_int(fname, &other)?)),
    })
}

fn first_n(xs: &[Value], c: &Count) -> R<Vec<Value>> {
    match c {
        Count::Func(f) => {
            let mut out = Vec::new();
            for x in xs {
                if !truthy(&call(f, vec![x.clone()])?, "条件")? {
                    break;
                }
                out.push(x.clone());
            }
            Ok(out)
        }
        Count::Num(n) => Ok(pslice(xs, None, Some(n.unwrap_or(1)))),
    }
}

fn skip_n(xs: &[Value], c: &Count) -> R<Vec<Value>> {
    match c {
        Count::Func(f) => {
            let mut i = 0;
            while i < xs.len() && truthy(&call(f, vec![xs[i].clone()])?, "条件")? {
                i += 1;
            }
            Ok(xs[i..].to_vec())
        }
        Count::Num(n) => Ok(pslice(xs, Some(n.unwrap_or(1)), None)),
    }
}

fn rev(mut v: Vec<Value>) -> Vec<Value> {
    v.reverse();
    v
}

pub(super) fn register(r: &mut Reg) {
    r.add(&["List.Count"], 1, 1, |a| Ok(Value::Int(lst(&a[0], "List.Count")?.len() as i128)));
    r.add(&["List.NonNullCount"], 1, 1, |a| {
        let n = vals(&lst(&a[0], "List.NonNullCount")?)?.iter().filter(|x| !matches!(x, Value::Null)).count();
        Ok(Value::Int(n as i128))
    });
    r.add(&["List.IsEmpty"], 1, 1, |a| Ok(Value::Bool(lst(&a[0], "List.IsEmpty")?.is_empty())));
    r.add(&["List.First"], 1, 2, |a| match lst(&a[0], "List.First")?.first() {
        Some(x) => force(x),
        None => force(&a[1]),
    });
    r.add(&["List.Last"], 1, 2, |a| match lst(&a[0], "List.Last")?.last() {
        Some(x) => force(x),
        None => force(&a[1]),
    });
    r.add(&["List.FirstN"], 2, 2, |a| {
        let xs = lst(&a[0], "List.FirstN")?;
        Ok(Value::List(first_n(&xs, &count_arg("List.FirstN", &a[1])?)?))
    });
    r.add(&["List.LastN"], 1, 2, |a| {
        let xs = lst(&a[0], "List.LastN")?;
        Ok(Value::List(match count_arg("List.LastN", &a[1])? {
            c @ Count::Func(_) => rev(first_n(&rev(xs), &c)?),
            Count::Num(n) => {
                let n = n.unwrap_or(1);
                if n == 0 {
                    Vec::new()
                } else {
                    pslice(&xs, Some(-n), None)
                }
            }
        }))
    });
    r.add(&["List.Skip", "List.RemoveFirstN"], 1, 2, |a| {
        let xs = lst(&a[0], "List.Skip")?;
        Ok(Value::List(skip_n(&xs, &count_arg("List.Skip", &a[1])?)?))
    });
    r.add(&["List.RemoveLastN"], 1, 2, |a| {
        let xs = lst(&a[0], "")?;
        Ok(Value::List(match count_arg("List.RemoveLastN", &a[1])? {
            c @ Count::Func(_) => rev(skip_n(&rev(xs), &c)?),
            Count::Num(n) => {
                let n = n.unwrap_or(1);
                if n == 0 {
                    xs
                } else {
                    pslice(&xs, None, Some(-n))
                }
            }
        }))
    });
    r.add(&["List.Range"], 2, 3, |a| {
        let xs = lst(&a[0], "")?;
        let o = py_int("List.Range", &a[1])?;
        Ok(Value::List(match force(&a[2])? {
            Value::Null => pslice(&xs, Some(o), None),
            c => pslice(&xs, Some(o), Some(o + py_int("List.Range", &c)?)),
        }))
    });
    r.add(&["List.Select"], 2, 2, |a| {
        let f = func(&a[1])?;
        let mut out = Vec::new();
        for x in lst(&a[0], "List.Select")? {
            if is_true(&call(&f, vec![force(&x)?])?)? {
                out.push(x);
            }
        }
        Ok(Value::List(out))
    });
    r.add(&["List.Transform"], 2, 2, |a| {
        let f = func(&a[1])?;
        let mut out = Vec::new();
        for x in lst(&a[0], "List.Transform")? {
            out.push(call(&f, vec![force(&x)?])?);
        }
        Ok(Value::List(out))
    });
    r.add(&["List.TransformMany"], 3, 3, |a| {
        let mut out = Vec::new();
        for x in lst(&a[0], "")? {
            for y in lst(&call(&a[1], vec![force(&x)?])?, "")? {
                out.push(call(&a[2], vec![force(&x)?, force(&y)?])?);
            }
        }
        Ok(Value::List(out))
    });
    r.add(&["List.Accumulate"], 3, 3, |a| {
        let mut acc = force(&a[1])?;
        for x in lst(&a[0], "List.Accumulate")? {
            acc = force(&call(&a[2], vec![acc, force(&x)?])?)?;
        }
        Ok(acc)
    });
    r.add(&["List.Generate"], 3, 4, |a| {
        let mut out = Vec::new();
        let mut v = force(&call(&a[0], vec![])?)?;
        let sel = force(&a[3])?;
        for _ in 0..1_000_000 {
            if !is_true(&call(&a[1], vec![v.clone()])?)? {
                break;
            }
            out.push(if matches!(sel, Value::Null) { v.clone() } else { call(&sel, vec![v.clone()])? });
            v = force(&call(&a[2], vec![v])?)?;
        }
        Ok(Value::List(out))
    });
    r.add(&["List.Reverse"], 1, 1, |a| Ok(Value::List(rev(lst(&a[0], "")?))));
    r.add(&["List.Combine"], 1, 1, |a| {
        let mut out = Vec::new();
        for x in lst(&a[0], "List.Combine")? {
            out.extend(lst(&x, "List.Combine")?);
        }
        Ok(Value::List(out))
    });
    r.add(&["List.Zip"], 1, 1, |a| {
        let ls: Vec<Vec<Value>> = lst(&a[0], "")?.iter().map(|x| lst(x, "")).collect::<R<_>>()?;
        let n = ls.iter().map(Vec::len).max().unwrap_or(0);
        Ok(Value::List((0..n).map(|i| Value::List(ls.iter().map(|x| x.get(i).cloned().unwrap_or(Value::Null)).collect())).collect()))
    });
    r.add(&["List.Numbers"], 2, 3, |a| {
        let s = force(&a[0])?;
        let c = guard_size(py_int("List.Numbers", &a[1])?, MAX_ITEMS, "List.Numbers", "件")?;
        let inc = match force(&a[2])? {
            Value::Null => Value::Int(1),
            v => v,
        };
        let mut out = Vec::new();
        for i in 0..c.max(0) {
            out.push(match (&s, &inc) {
                (Value::Int(s), Value::Int(k)) => Value::Int(i.checked_mul(*k).and_then(|d| s.checked_add(d)).ok_or(EvalErr::Unsupported)?),
                (Value::Int(_) | Value::Float(_), Value::Int(_) | Value::Float(_)) => {
                    let f = |v: &Value| match v {
                        Value::Int(i) => *i as f64,
                        Value::Float(f) => *f,
                        _ => 0.0,
                    };
                    super::ops::num_of_float(f(&s) + i as f64 * f(&inc))
                }
                _ => return Err(EvalErr::Unsupported), // 数でない開始・増分の TypeError
            });
        }
        Ok(Value::List(out))
    });
    r.add(&["List.Positions"], 1, 1, |a| Ok(Value::List((0..lst(&a[0], "")?.len() as i128).map(Value::Int).collect())));
    r.add(&["List.RemoveNulls"], 1, 1, |a| {
        Ok(Value::List(vals(&lst(&a[0], "")?)?.into_iter().filter(|x| !matches!(x, Value::Null)).collect()))
    });
    r.add(&["List.RemoveRange"], 2, 3, |a| {
        let xs = lst(&a[0], "")?;
        let i = py_int("List.RemoveRange", &a[1])?;
        let c = match force(&a[2])? {
            Value::Null => 1,
            c => py_int("List.RemoveRange", &c)?,
        };
        let mut out = pslice(&xs, None, Some(i));
        out.extend(pslice(&xs, Some(i + c), None));
        Ok(Value::List(out))
    });
    r.add(&["List.InsertRange"], 3, 3, |a| {
        let xs = lst(&a[0], "")?;
        let i = py_int("List.InsertRange", &a[1])?;
        let mut out = pslice(&xs, None, Some(i));
        out.extend(lst(&a[2], "")?);
        out.extend(pslice(&xs, Some(i), None));
        Ok(Value::List(out))
    });
    r.add(&["List.ReplaceRange"], 4, 4, |a| {
        let xs = lst(&a[0], "")?;
        let (i, c) = (py_int("List.ReplaceRange", &a[1])?, py_int("List.ReplaceRange", &a[2])?);
        let mut out = pslice(&xs, None, Some(i));
        out.extend(lst(&a[3], "")?);
        out.extend(pslice(&xs, Some(i + c), None));
        Ok(Value::List(out))
    });
    r.add(&["List.ReplaceValue"], 4, 4, |a| {
        let mut out = Vec::new();
        for x in lst(&a[0], "")? {
            out.push(call(&a[3], vec![force(&x)?, force(&a[1])?, force(&a[2])?])?);
        }
        Ok(Value::List(out))
    });
    r.add(&["List.Repeat"], 2, 2, |a| {
        let items = lst(&a[0], "")?;
        let n = py_int("List.Repeat", &a[1])?.max(0);
        guard_size(items.len() as i128 * n, MAX_ITEMS, "List.Repeat", "件")?;
        if n > i128::from(i64::MAX) {
            return py_err("List.Repeat", "cannot fit 'int' into an index-sized integer");
            // 空のリストでも Python は断る
        }
        if items.is_empty() {
            return Ok(Value::List(Vec::new()));
        }
        let mut out = Vec::new();
        for _ in 0..n {
            out.extend(items.iter().cloned());
        }
        Ok(Value::List(out))
    });
    r.add(&["List.Single"], 1, 1, |a| {
        let xs = lst(&a[0], "")?;
        if xs.len() != 1 {
            return merr(format!("List.Single: 要素が1つではありません（{}個）。", xs.len()));
        }
        force(&xs[0])
    });
    r.add(&["List.SingleOrDefault"], 1, 2, |a| {
        let xs = lst(&a[0], "")?;
        if xs.len() > 1 {
            return merr("List.SingleOrDefault: 要素が2つ以上あります。");
        }
        match xs.first() {
            Some(x) => force(x),
            None => force(&a[1]),
        }
    });
    r.add(&["List.AnyTrue"], 1, 1, |a| {
        for x in lst(&a[0], "")? {
            if matches!(force(&x)?, Value::Bool(true)) {
                return Ok(Value::Bool(true));
            }
        }
        Ok(Value::Bool(false))
    });
    r.add(&["List.AllTrue"], 1, 1, |a| {
        for x in lst(&a[0], "")? {
            if !matches!(force(&x)?, Value::Bool(true)) {
                return Ok(Value::Bool(false));
            }
        }
        Ok(Value::Bool(true))
    });
    r.add(&["List.MatchesAll"], 2, 2, |a| {
        for x in lst(&a[0], "")? {
            if !is_true(&call(&a[1], vec![force(&x)?])?)? {
                return Ok(Value::Bool(false));
            }
        }
        Ok(Value::Bool(true))
    });
    r.add(&["List.MatchesAny"], 2, 2, |a| {
        for x in lst(&a[0], "")? {
            if is_true(&call(&a[1], vec![force(&x)?])?)? {
                return Ok(Value::Bool(true));
            }
        }
        Ok(Value::Bool(false))
    });
    r.add(&["List.Split"], 2, 2, |a| {
        let xs = lst(&a[0], "")?;
        let n = py_int("List.Split", &a[1])?;
        if n == 0 {
            return py_err("List.Split", "range() arg 3 must not be zero");
        }
        if n < 0 {
            return Ok(Value::List(Vec::new()));
        }
        Ok(Value::List(xs.chunks(n.min(i128::from(u32::MAX)) as usize).map(|c| Value::List(c.to_vec())).collect()))
    });
    r.add(&["List.Alternate"], 2, 4, |a| {
        let xs = lst(&a[0], "")?;
        let c = py_int("List.Alternate", &a[1])?;
        let ri = force(&a[2])?;
        let off = match force(&a[3])? {
            Value::Null | Value::Bool(false) | Value::Int(0) => 0,
            Value::Float(0.0) => 0,
            v => py_int("List.Alternate", &v)?,
        };
        if matches!(ri, Value::Null) {
            let mut out = pslice(&xs, None, Some(off));
            out.extend(pslice(&xs, Some(off + c), None));
            return Ok(Value::List(out));
        }
        let ri = py_int("List.Alternate", &ri)?;
        if c + ri <= 0 {
            return Err(EvalErr::Unsupported); // 進まずに終わらない（Python は止まらない）
        }
        let mut out = pslice(&xs, None, Some(off));
        let mut i = off;
        while i < xs.len() as i128 {
            i += c;
            out.extend(pslice(&xs, Some(i), Some(i + ri)));
            i += ri;
        }
        Ok(Value::List(out))
    });
    register_keyed(r);
    register_stats(r);
}

/// _key: 同じかどうかを辞書で数えるための鍵（Distinct・Contains・Union など）。true と 1 は別、1 と 1.0 は同じ。
/// NaN（Python は同じ物かどうかが物の同一性で決まる）・型・関数は、同じにできないので Unsupported。
pub(super) fn key(v: &Value) -> R<String> {
    key_with(v, false)
}

/// `_key(v, ci)`: ci が真なら、文は casefold で畳んでから鍵にする（大文字小文字を無視する比べ方）。
pub(super) fn key_with(v: &Value, ci: bool) -> R<String> {
    fn part(s: String) -> String {
        format!("{}:{s}", s.len())
    }
    Ok(match force(v)? {
        Value::Null => "n".to_string(),
        Value::Bool(b) => format!("b{}", u8::from(b)),
        Value::Int(i) => format!("x{i}"),
        Value::Float(f) => {
            if f.is_nan() {
                return Err(EvalErr::Unsupported);
            } else if f.is_infinite() {
                format!("xinf{}", if f > 0.0 { "+" } else { "-" })
            } else if f.fract() == 0.0 && f.abs() < 1.0e38 {
                format!("x{}", f as i128)
            } else {
                format!("xf{:016x}", f.to_bits())
            }
        }
        Value::Text(s) => format!("t{}", part(if ci { crate::casefold::casefold(&s) } else { s })),
        Value::List(items) => {
            let mut out = format!("l{}", items.len());
            for x in &items {
                out.push_str(&part(key_with(x, ci)?));
            }
            out
        }
        Value::Record(r) => {
            let mut pairs: Vec<(&String, String)> = Vec::new();
            for (n, x) in r.names.iter().zip(&r.vals) {
                pairs.push((n, key_with(x, ci)?));
            }
            pairs.sort_by(|a, b| a.0.cmp(b.0));
            let mut out = format!("r{}", pairs.len());
            for (n, k) in pairs {
                out.push_str(&part(n.clone()));
                out.push_str(&part(k));
            }
            out
        }
        _ => return Err(EvalErr::Unsupported),
    })
}

/// `_ignore_case(comparer)`: 名前に IgnoreCase を含む関数だけが、大文字小文字を無視する（ほかの比べ方は使わない）。
pub(super) fn ignore_case(v: &Value) -> R<bool> {
    Ok(matches!(force(v)?, Value::Function(f) if f.name.as_deref().is_some_and(|n| n.contains("IgnoreCase"))))
}

fn keys_of(items: &[Value], ci: bool) -> R<HashSet<String>> {
    items.iter().map(|x| key_with(x, ci)).collect()
}

fn count_of(items: &[Value], ci: bool) -> R<HashMap<String, i64>> {
    let mut m = HashMap::new();
    for x in items {
        *m.entry(key_with(x, ci)?).or_insert(0) += 1;
    }
    Ok(m)
}

fn distinct(items: &[Value], ci: bool) -> R<Vec<Value>> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for x in vals(items)? {
        if seen.insert(key_with(&x, ci)?) {
            out.push(x);
        }
    }
    Ok(out)
}

fn positions(xs: &[Value], ks: &HashSet<String>, occ: &Value, ci: bool) -> R<Value> {
    let mut pos = Vec::new();
    for (i, x) in xs.iter().enumerate() {
        if ks.contains(&key_with(x, ci)?) {
            pos.push(i);
        }
    }
    Ok(match occurrence(occ) {
        2 => Value::List(pos.into_iter().map(|i| Value::Int(i as i128)).collect()),
        1 => opt_pos(pos.last().copied()),
        _ => opt_pos(pos.first().copied()),
    })
}

fn register_keyed(r: &mut Reg) {
    r.add(&["List.Distinct"], 1, 2, |a| {
        let ci = ignore_case(&a[1])?;
        Ok(Value::List(distinct(&lst(&a[0], "List.Distinct")?, ci)?))
    });
    r.add(&["List.IsDistinct"], 1, 2, |a| {
        let ci = ignore_case(&a[1])?;
        let xs = lst(&a[0], "")?;
        Ok(Value::Bool(distinct(&xs, ci)?.len() == xs.len()))
    });
    r.add(&["List.Contains"], 2, 3, |a| {
        let ci = ignore_case(&a[2])?;
        let k = key_with(&a[1], ci)?;
        for x in lst(&a[0], "List.Contains")? {
            if key_with(&x, ci)? == k {
                return Ok(Value::Bool(true));
            }
        }
        Ok(Value::Bool(false))
    });
    r.add(&["List.ContainsAny"], 2, 3, |a| {
        let ci = ignore_case(&a[2])?;
        let have = keys_of(&lst(&a[0], "")?, ci)?;
        for v in lst(&a[1], "")? {
            if have.contains(&key_with(&v, ci)?) {
                return Ok(Value::Bool(true));
            }
        }
        Ok(Value::Bool(false))
    });
    r.add(&["List.ContainsAll"], 2, 3, |a| {
        let ci = ignore_case(&a[2])?;
        let have = keys_of(&lst(&a[0], "")?, ci)?;
        for v in lst(&a[1], "")? {
            if !have.contains(&key_with(&v, ci)?) {
                return Ok(Value::Bool(false));
            }
        }
        Ok(Value::Bool(true))
    });
    r.add(&["List.PositionOf"], 2, 4, |a| {
        let ci = ignore_case(&a[3])?;
        let ks = HashSet::from([key_with(&a[1], ci)?]);
        positions(&lst(&a[0], "")?, &ks, &a[2], ci)
    });
    r.add(&["List.PositionOfAny"], 2, 4, |a| {
        let ci = ignore_case(&a[3])?;
        let ks = keys_of(&lst(&a[1], "")?, ci)?;
        positions(&lst(&a[0], "")?, &ks, &a[2], ci)
    });
    r.add(&["List.RemoveItems", "List.RemoveMatchingItems"], 2, 3, |a| {
        let ci = ignore_case(&a[2])?;
        let ks = keys_of(&lst(&a[1], "")?, ci)?;
        let mut out = Vec::new();
        for x in lst(&a[0], "")? {
            if !ks.contains(&key_with(&x, ci)?) {
                out.push(x);
            }
        }
        Ok(Value::List(out))
    });
    r.add(&["List.Union"], 1, 2, |a| {
        let ci = ignore_case(&a[1])?;
        let (mut out, mut counts) = (Vec::new(), HashMap::<String, i64>::new());
        for l in lst(&a[0], "")? {
            let mut here = HashMap::<String, i64>::new();
            for x in lst(&l, "")? {
                let k = key_with(&x, ci)?;
                let h = here.entry(k.clone()).or_insert(0);
                *h += 1;
                if *h > counts.get(&k).copied().unwrap_or(0) {
                    counts.insert(k, *h);
                    out.push(x);
                }
            }
        }
        Ok(Value::List(out))
    });
    r.add(&["List.Intersect"], 1, 2, |a| {
        let ci = ignore_case(&a[1])?;
        let ls: Vec<Vec<Value>> = lst(&a[0], "")?.iter().map(|x| lst(x, "")).collect::<R<_>>()?;
        let Some((first, rest)) = ls.split_first() else { return Ok(Value::List(Vec::new())) };
        let others: Vec<HashSet<String>> = rest.iter().map(|l| keys_of(l, ci)).collect::<R<_>>()?;
        let (mut out, mut seen) = (Vec::new(), HashSet::new());
        for x in first {
            let k = key_with(x, ci)?;
            if !seen.contains(&k) && others.iter().all(|o| o.contains(&k)) {
                seen.insert(k);
                out.push(x.clone());
            }
        }
        Ok(Value::List(out))
    });
    r.add(&["List.Difference"], 2, 3, |a| {
        let ci = ignore_case(&a[2])?;
        let mut remove = count_of(&lst(&a[1], "")?, ci)?;
        let mut out = Vec::new();
        for x in lst(&a[0], "")? {
            let k = key_with(&x, ci)?;
            match remove.get_mut(&k) {
                Some(n) if *n > 0 => *n -= 1,
                _ => out.push(x),
            }
        }
        Ok(Value::List(out))
    });
    r.add(&["List.ReplaceMatchingItems"], 2, 3, |a| {
        let mut pairs = Vec::new();
        for x in lst(&a[1], "")? {
            let p = lst(&x, "")?;
            let (Some(old), Some(new)) = (p.first(), p.get(1)) else {
                return py_err("List.ReplaceMatchingItems", "list index out of range");
            };
            pairs.push((key(&force(old)?)?, force(new)?));
        }
        let mut out = Vec::new();
        for x in lst(&a[0], "")? {
            let k = key(&x)?;
            out.push(pairs.iter().find(|(pk, _)| *pk == k).map(|(_, nv)| nv.clone()).unwrap_or(x));
        }
        Ok(Value::List(out))
    });
}

// ==== 合計・並べ替え ==========================================================

/// math.fsum（CPython の math_fsum と同じ手順。正確な和を求めて、最後に1回だけ丸める）。
fn fsum(name: &str, xs: &[f64]) -> R<f64> {
    let mut p: Vec<f64> = Vec::new();
    let (mut special, mut inf_sum) = (0.0f64, 0.0f64);
    for &x0 in xs {
        let (mut x, xsave) = (x0, x0);
        let mut i = 0;
        for j in 0..p.len() {
            let mut y = p[j];
            if x.abs() < y.abs() {
                std::mem::swap(&mut x, &mut y);
            }
            let hi = x + y;
            let yr = hi - x;
            let lo = y - yr;
            if lo != 0.0 {
                p[i] = lo;
                i += 1;
            }
            x = hi;
        }
        p.truncate(i);
        if x != 0.0 {
            if !x.is_finite() {
                if xsave.is_finite() {
                    return py_err(name, "intermediate overflow in fsum");
                }
                if xsave.is_infinite() {
                    inf_sum += xsave;
                }
                special += xsave;
                p.clear();
            } else {
                p.push(x);
            }
        }
    }
    if special != 0.0 {
        if inf_sum.is_nan() {
            return py_err(name, "-inf + inf in fsum");
        }
        return Ok(special);
    }
    let mut hi = 0.0;
    if let Some(top) = p.pop() {
        hi = top;
        let mut lo = 0.0;
        while let Some(y) = p.pop() {
            let x = hi;
            hi = x + y;
            let yr = hi - x;
            lo = y - yr;
            if lo != 0.0 {
                break; // y は hi に足し込み済み。下の半端（p の末尾）が、丸める向きの判定に使われる
            }
        }
        if let Some(&below) = p.last() {
            // 半分に丸める向きを、複数の半端をまたいで合わせる
            let n_gt = (lo < 0.0 && below < 0.0) || (lo > 0.0 && below > 0.0);
            if n_gt {
                let y = lo * 2.0;
                let x = hi + y;
                let yr = x - hi;
                if y == yr {
                    hi = x;
                }
            }
        }
    }
    Ok(hi)
}

/// _nums: 数のリスト（null は飛ばす。真偽・文などは誤り）。
fn nums(v: &Value, name: &str) -> R<Vec<Value>> {
    let mut out = Vec::new();
    for x in vals(&lst(v, name)?)? {
        match x {
            Value::Null => {}
            Value::Int(_) | Value::Float(_) => out.push(x),
            other => return merr(format!("{name} には数のリストを渡します（{} が入っています）。", type_name(&other))),
        }
    }
    Ok(out)
}

fn as_f64(v: &Value) -> f64 {
    match v {
        Value::Int(i) => *i as f64,
        Value::Float(f) => *f,
        _ => 0.0,
    }
}

/// 並べ替え・最大・最小の鍵の順（sort_key）で、並べ替えのできる値だけ。ほかは Unsupported。
fn sort_vals(xs: &mut [Value], descending: bool) -> R<()> {
    let mut err = None;
    xs.sort_by(|a, b| {
        let (a, b) = if descending { (b, a) } else { (a, b) };
        sort_cmp(a, b).unwrap_or_else(|e| {
            err.get_or_insert(e);
            std::cmp::Ordering::Equal
        })
    });
    err.map_or(Ok(()), Err)
}

/// 鍵を先に作ってから、同じ順序で安定に並べる（Python の sorted(key=…, reverse=…) と同じ。同じ鍵は元の並びのまま）。
fn sort_by_keys(items: Vec<Value>, keys: Vec<Value>, descending: bool) -> R<Vec<Value>> {
    let mut pairs: Vec<(Value, Value)> = keys.into_iter().zip(items).collect();
    let mut err = None;
    pairs.sort_by(|a, b| {
        let (a, b) = if descending { (&b.0, &a.0) } else { (&a.0, &b.0) };
        sort_cmp(a, b).unwrap_or_else(|e| {
            err.get_or_insert(e);
            std::cmp::Ordering::Equal
        })
    });
    if let Some(e) = err {
        return Err(e);
    }
    Ok(pairs.into_iter().map(|(_, v)| v).collect())
}

fn non_null(v: &Value) -> R<Vec<Value>> {
    Ok(vals(&lst(v, "")?)?.into_iter().filter(|x| !matches!(x, Value::Null)).collect())
}

fn register_stats(r: &mut Reg) {
    r.add(&["List.Sum"], 1, 2, |a| {
        let xs = nums(&a[0], "List.Sum")?;
        if xs.is_empty() {
            return Ok(Value::Null);
        }
        if xs.iter().any(|x| matches!(x, Value::Float(_))) {
            let f: Vec<f64> = xs.iter().map(as_f64).collect();
            return Ok(num_of_float(fsum("List.Sum", &f)?));
        }
        let mut s: i128 = 0;
        for x in &xs {
            if let Value::Int(i) = x {
                s = s.checked_add(*i).ok_or(EvalErr::Unsupported)?;
            }
        }
        Ok(Value::Int(s))
    });
    r.add(&["List.Product"], 1, 2, |a| {
        let xs = nums(&a[0], "List.Product")?;
        if xs.is_empty() {
            return Ok(Value::Null);
        }
        let mut acc = Value::Int(1);
        for x in &xs {
            acc = match (&acc, x) {
                (Value::Int(p), Value::Int(q)) => Value::Int(p.checked_mul(*q).ok_or(EvalErr::Unsupported)?),
                _ => Value::Float(as_f64(&acc) * as_f64(x)),
            };
        }
        Ok(match acc {
            Value::Float(f) => num_of_float(f),
            v => v,
        })
    });
    r.add(&["List.Average"], 1, 2, |a| {
        let xs = nums(&a[0], "List.Average")?;
        if xs.is_empty() {
            return Ok(Value::Null);
        }
        let f: Vec<f64> = xs.iter().map(as_f64).collect();
        Ok(num_of_float(fsum("List.Average", &f)? / xs.len() as f64))
    });
    r.add(&["List.StandardDeviation"], 1, 1, |a| {
        let xs = nums(&a[0], "List.StandardDeviation")?;
        if xs.len() < 2 {
            return Ok(Value::Null);
        }
        let f: Vec<f64> = xs.iter().map(as_f64).collect();
        let mean = fsum("List.StandardDeviation", &f)? / f.len() as f64;
        let mut sq = Vec::new();
        for x in &f {
            let d = x - mean;
            let q = d.powf(std::hint::black_box(2.0)); // Python の ** と同じ libm の pow（x*x に置き換えさせない）
            if d.is_finite() && q.is_infinite() {
                // Python の ** は、あふれると OverflowError(34, strerror(ERANGE))。文は OS が決める
                let why = if cfg!(windows) { "(34, 'Result too large')" } else { "(34, 'Numerical result out of range')" };
                return py_err("List.StandardDeviation", why);
            }
            sq.push(q);
        }
        Ok(Value::Float((fsum("List.StandardDeviation", &sq)? / (f.len() - 1) as f64).sqrt()))
        // Python は num() を通さない（1.0 のまま）
    });
    r.add(&["List.Median"], 1, 2, |a| {
        let mut xs = non_null(&a[0])?;
        if xs.is_empty() {
            return Ok(Value::Null);
        }
        // sorted(): 数どうし・文どうし・真偽どうしの並びだけ（混ざる並びの TypeError の文・NaN の並びは Python へ）
        let all = |f: fn(&Value) -> bool| xs.iter().all(f);
        let numeric = all(|v| matches!(v, Value::Int(_) | Value::Float(_)));
        if !(numeric || all(|v| matches!(v, Value::Text(_))) || all(|v| matches!(v, Value::Bool(_))))
            || xs.iter().any(|v| matches!(v, Value::Float(f) if f.is_nan()))
        {
            return Err(EvalErr::Unsupported);
        }
        sort_vals(&mut xs, false)?;
        let n = xs.len();
        if n % 2 == 1 {
            return Ok(xs[n / 2].clone());
        }
        let (x, y) = (&xs[n / 2 - 1], &xs[n / 2]);
        Ok(match (x, y) {
            (Value::Int(p), Value::Int(q)) => num_of_float(p.checked_add(*q).ok_or(EvalErr::Unsupported)? as f64 / 2.0),
            _ if numeric => num_of_float((as_f64(x) + as_f64(y)) / 2.0),
            _ => x.clone(),
        })
    });
    r.add(&["List.Mode"], 1, 2, |a| {
        let xs = vals(&lst(&a[0], "")?)?;
        if xs.is_empty() {
            return merr("List.Mode: 空のリストです。");
        }
        let mut order: Vec<(String, Value, i64)> = Vec::new();
        let mut index: HashMap<String, usize> = HashMap::new();
        for x in xs {
            let k = key(&x)?;
            match index.get(&k) {
                Some(&i) => order[i].2 += 1,
                None => {
                    index.insert(k.clone(), order.len());
                    order.push((k, x, 1));
                }
            }
        }
        let best = order.iter().map(|c| c.2).max().unwrap_or(0);
        Ok(order.into_iter().find(|c| c.2 == best).map(|c| c.1).unwrap_or(Value::Null))
    });
    for (name, want_max) in [("List.Max", true), ("List.Min", false)] {
        r.add(&[name], 1, 4, move |a| {
            let xs = non_null(&a[0])?;
            if xs.is_empty() {
                return force(&a[1]);
            }
            // Python は、関数の比べ方を実際に使う（2 引数なら比べる関数・1 引数なら鍵の関数）ので、名前に関わらず Python へ回す
            if matches!(force(&a[2])?, Value::Function(_)) {
                return Err(EvalErr::Unsupported);
            }
            let mut best = xs[0].clone();
            for x in &xs[1..] {
                let o = sort_cmp(x, &best)?;
                if (want_max && o == std::cmp::Ordering::Greater) || (!want_max && o == std::cmp::Ordering::Less) {
                    best = x.clone();
                }
            }
            sort_cmp(&best, &best)?; // 1つだけのときも、並べ替えられない種類は Python へ
            Ok(best)
        });
    }
    for (name, descending) in [("List.MaxN", true), ("List.MinN", false)] {
        r.add(&[name], 2, 4, move |a| {
            let mut xs = non_null(&a[0])?;
            sort_vals(&mut xs, descending)?;
            for x in &xs {
                sort_cmp(x, x)?;
            }
            Ok(Value::List(first_n(&xs, &count_arg(name, &a[1])?)?))
        });
    }
    r.add(&["List.Sort"], 1, 2, |a| {
        let xs = vals(&lst(&a[0], "List.Sort")?)?;
        match force(&a[1])? {
            Value::Null => {
                let mut xs = xs;
                sort_vals(&mut xs, false)?;
                for x in &xs {
                    sort_cmp(x, x)?;
                }
                Ok(Value::List(xs))
            }
            Value::Int(n) => {
                let mut xs = xs;
                sort_vals(&mut xs, n == 1)?;
                for x in &xs {
                    sort_cmp(x, x)?;
                }
                Ok(Value::List(xs))
            }
            Value::Float(f) => {
                let mut xs = xs;
                sort_vals(&mut xs, f == 1.0)?;
                for x in &xs {
                    sort_cmp(x, x)?;
                }
                Ok(Value::List(xs))
            }
            Value::Function(f) => {
                let fv = Value::Function(f.clone());
                if f.max >= 2 {
                    return Err(EvalErr::Unsupported); // 並べ方を決める関数: 比べる順が Python の並べ方（timsort）に依る
                }
                let keys: Vec<Value> = xs.iter().map(|x| call(&fv, vec![x.clone()]).and_then(|k| force(&k))).collect::<R<_>>()?;
                Ok(Value::List(sort_by_keys(xs, keys, false)?))
            }
            Value::List(crit) => {
                let Some(sel) = crit.first() else { return py_err("List.Sort", "list index out of range") };
                let sel = force(sel)?;
                let order = match crit.get(1) {
                    None => 0,
                    Some(o) => py_int("List.Sort", &force(o)?)?,
                };
                let keys: Vec<Value> = xs.iter().map(|x| call(&sel, vec![x.clone()]).and_then(|k| force(&k))).collect::<R<_>>()?;
                Ok(Value::List(sort_by_keys(xs, keys, order == 1)?))
            }
            _ => merr("List.Sort の並べ方の指定が読めません。"),
        }
    });
}
