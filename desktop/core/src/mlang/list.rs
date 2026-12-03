//! M の標準の関数のうち、リスト（List.*。lib/navi_mlib.py の「リスト」の節）の、Rust へ移した物（段 6 の第 4 回）。
//!
//! この回は、鍵（_key）・並べ替え（sort_key）・合計（math.fsum）・日付を使わない物。要素は求めずにそのまま持ち回る（Python の list と同じ）。
//! Python の例外は「関数名: 理由」の誤りで、同じ文を返す。同じにできない物は Unsupported（Python へ回す）。

use super::eval::call;
use super::library::{py_err, py_int, Reg};
use super::ops::{truthy, type_name};
use super::text::{guard_size, pslice};
use super::value::{force, merr, EvalErr, Value, R};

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
fn is_true(v: &Value) -> R<bool> {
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
}
