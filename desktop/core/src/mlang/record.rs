//! M の標準の関数のうち、レコード（Record.*。lib/navi_mlib.py の「レコード」の節）の、Rust へ移した物（段 6 の第 5 回）。
//!
//! フィールドの値は求めずにそのまま持ち回る（求めるのは Field・FieldValues など、値を返す物だけ）。同じ名前が重なるレコードは、
//! Python の dict と同じく、位置は最初・値はあとの物（MRecord::of）。テーブルを作る・読む ToTable・FromTable と、型を渡す FromList は、まだ移していない。

use super::eval::call;
use super::library::{py_err, py_int, Reg};
use super::ops::type_name;
use super::value::{force, merr, EvalErr, MErr, MRecord, Value, R};

pub(super) fn rec(v: &Value, fname: &str) -> R<MRecord> {
    match force(v)? {
        Value::Record(r) => Ok(r),
        other => merr(format!(
            "{} にはレコードを渡します（{} が渡されました）。",
            if fname.is_empty() { "この関数" } else { fname },
            type_name(&other)
        )),
    }
}

/// 名前として使う値の字（Python の str(x)。字・整数・真偽・null だけ。ほかは repr が要るので Unsupported）。
pub(super) fn name_text(v: &Value) -> R<String> {
    Ok(match v {
        Value::Text(s) => s.clone(),
        Value::Int(i) => i.to_string(),
        Value::Float(f) => crate::pyish::float_repr(*f),
        Value::Bool(b) => (if *b { "True" } else { "False" }).to_string(),
        Value::Null => "None".to_string(),
        _ => return Err(EvalErr::Unsupported),
    })
}

/// _names: 列名の指定（"A" か {"A","B"}）。
pub(super) fn names(v: &Value) -> R<Vec<String>> {
    match force(v)? {
        Value::Null => Ok(Vec::new()),
        Value::Text(s) => Ok(vec![s]),
        Value::List(items) => items.iter().map(|x| force(x).and_then(|x| name_text(&x))).collect(),
        _ => merr("列名は文字か、文字のリストで指定します。"),
    }
}

/// _pairs: {"A", x} か {{"A", x}, {"B", y}}。
pub(super) fn pairs(v: &Value) -> R<Vec<Vec<Value>>> {
    let Value::List(items) = force(v)? else { return merr("{ \"列名\", 値 } の形のリストを渡します。") };
    if let Some(first) = items.first() {
        if !matches!(force(first)?, Value::List(_)) {
            return Ok(vec![items.iter().map(force).collect::<R<_>>()?]);
        }
    }
    items
        .iter()
        .map(|p| match force(p)? {
            Value::List(xs) => xs.iter().map(force).collect::<R<Vec<Value>>>(),
            other => merr(format!("この関数 にはリストを渡します（{} が渡されました）。", type_name(&other))),
        })
        .collect()
}

/// _missing: 見つからないときの扱い（null は 0 = 誤り）。
pub(super) fn missing(fname: &str, v: &Value) -> R<i128> {
    match force(v)? {
        Value::Null => Ok(0),
        other => py_int(fname, &other),
    }
}

fn not_found<T>(name: &str) -> R<T> {
    Err(EvalErr::M(MErr::new(format!("レコードのフィールド「{name}」が見つかりませんでした。"))))
}

fn raw(r: &MRecord, name: &str) -> Option<Value> {
    r.position(name).map(|i| r.vals[i].clone())
}

/// 名前の鍵: 字だけ（ほかは辞書の鍵になれない・字にして探すので Unsupported）。
fn key_text(v: &Value) -> R<String> {
    match v {
        Value::Text(s) => Ok(s.clone()),
        _ => Err(EvalErr::Unsupported),
    }
}

/// MRecord.of(組のリスト): 同じ名前も畳まずにそのまま並べる（辞書を渡したときだけ畳む）。
pub(super) fn of_list(pairs: Vec<(String, Value)>) -> MRecord {
    let (names, vals) = pairs.into_iter().unzip();
    MRecord { names, vals }
}

/// dict 風（最初の位置・あとの値）。
fn dict_set(d: &mut Vec<(String, Value)>, k: String, v: Value) {
    match d.iter().position(|(n, _)| *n == k) {
        Some(i) => d[i].1 = v,
        None => d.push((k, v)),
    }
}

pub(super) fn register(r: &mut Reg) {
    r.add(&["Record.Field"], 2, 2, |a| {
        let rc = rec(&a[0], "Record.Field")?;
        let name = key_text(&force(&a[1])?)?;
        match rc.position(&name) {
            Some(i) => force(&rc.vals[i]),
            None => Err(EvalErr::M(MErr::with_detail(format!("レコードのフィールド「{name}」が見つかりませんでした。"), "Field", &name))),
        }
    });
    r.add(&["Record.FieldOrDefault"], 2, 3, |a| {
        let rv = force(&a[0])?;
        if matches!(rv, Value::Null) {
            return force(&a[2]);
        }
        let rc = rec(&rv, "")?;
        let name = key_text(&force(&a[1])?)?;
        match rc.position(&name) {
            Some(i) => force(&rc.vals[i]),
            None => force(&a[2]),
        }
    });
    r.add(&["Record.FieldNames"], 1, 1, |a| Ok(Value::List(rec(&a[0], "Record.FieldNames")?.names.into_iter().map(Value::Text).collect())));
    r.add(&["Record.FieldValues", "Record.ToList"], 1, 1, |a| {
        let rc = rec(&a[0], "")?;
        let mut out = Vec::new();
        for n in &rc.names {
            out.push(force(&rc.vals[rc.position(n).unwrap_or(0)])?);
        }
        Ok(Value::List(out))
    });
    r.add(&["Record.FieldCount"], 1, 1, |a| Ok(Value::Int(rec(&a[0], "")?.names.len() as i128)));
    r.add(&["Record.HasFields"], 2, 2, |a| {
        let rc = rec(&a[0], "")?;
        Ok(Value::Bool(names(&a[1])?.iter().all(|n| rc.has(n))))
    });
    r.add(&["Record.AddField"], 3, 4, |a| {
        let rc = rec(&a[0], "")?;
        let name = key_text(&force(&a[1])?)?;
        if rc.has(&name) {
            return merr(format!("フィールド「{name}」はもうあります。"));
        }
        let (mut ns, mut vs) = (rc.names.clone(), rc.vals.clone());
        ns.push(name);
        vs.push(a[2].clone());
        Ok(Value::Record(MRecord { names: ns, vals: vs }))
    });
    r.add(&["Record.SelectFields"], 2, 3, |a| {
        let rc = rec(&a[0], "")?;
        let ns = names(&a[1])?;
        let miss = missing("Record.SelectFields", &a[2])?;
        let mut out = Vec::new();
        for n in ns {
            match raw(&rc, &n) {
                Some(v) => out.push((n, v)),
                None if miss == 2 => out.push((n, Value::Null)),
                None if miss == 0 => return not_found(&n),
                None => {}
            }
        }
        Ok(Value::Record(of_list(out)))
    });
    r.add(&["Record.RemoveFields"], 2, 3, |a| {
        let rc = rec(&a[0], "")?;
        let drop = names(&a[1])?;
        if missing("Record.RemoveFields", &a[2])? == 0 {
            if let Some(n) = drop.iter().find(|n| !rc.has(n)) {
                return not_found(n);
            }
        }
        Ok(Value::Record(of_list(
            rc.names.iter().filter(|n| !drop.contains(n)).map(|n| (n.clone(), raw(&rc, n).unwrap_or(Value::Null))).collect(),
        )))
    });
    r.add(&["Record.RenameFields"], 2, 3, |a| {
        let rc = rec(&a[0], "")?;
        let mut mp: Vec<(String, Value)> = Vec::new();
        for p in pairs(&a[1])? {
            match p.as_slice() {
                [x, y] => dict_set(&mut mp, name_text(x)?, Value::Text(name_text(y)?)),
                xs if xs.len() < 2 => {
                    return py_err("Record.RenameFields", &format!("not enough values to unpack (expected 2, got {})", xs.len()))
                }
                _ => return py_err("Record.RenameFields", "too many values to unpack (expected 2)"),
            }
        }
        if missing("Record.RenameFields", &a[2])? == 0 {
            if let Some((n, _)) = mp.iter().find(|(n, _)| !rc.has(n)) {
                return not_found(n);
            }
        }
        let to = |n: &String| match mp.iter().find(|(k, _)| k == n) {
            Some((_, Value::Text(s))) => s.clone(),
            _ => n.clone(),
        };
        Ok(Value::Record(of_list(rc.names.iter().map(|n| (to(n), raw(&rc, n).unwrap_or(Value::Null))).collect())))
    });
    r.add(&["Record.ReorderFields"], 2, 3, |a| {
        let rc = rec(&a[0], "")?;
        let order = names(&a[1])?;
        let mut slots: Vec<usize> = order.iter().filter(|n| rc.has(n)).filter_map(|n| rc.names.iter().position(|x| x == n)).collect();
        slots.sort_unstable();
        let want: Vec<&String> = order.iter().filter(|n| rc.has(n)).collect();
        let mut out = rc.names.clone();
        for (pos, n) in slots.iter().zip(want) {
            out[*pos] = n.clone();
        }
        Ok(Value::Record(of_list(out.iter().map(|n| (n.clone(), raw(&rc, n).unwrap_or(Value::Null))).collect())))
    });
    r.add(&["Record.TransformFields"], 2, 3, |a| {
        let rc = rec(&a[0], "")?;
        let mut d: Vec<(String, Value)> = Vec::new();
        for n in &rc.names {
            dict_set(&mut d, n.clone(), raw(&rc, n).unwrap_or(Value::Null));
        }
        for op in pairs(&a[1])? {
            let (Some(n), Some(f)) = (op.first(), op.get(1)) else { return py_err("Record.TransformFields", "list index out of range") };
            let name = match n {
                Value::Text(s) => s.clone(),
                Value::Int(i) => i.to_string(),
                _ => return Err(EvalErr::Unsupported),
            };
            match d.iter().position(|(k, _)| *k == name) {
                None => {
                    if missing("Record.TransformFields", &a[2])? == 0 {
                        return not_found(&name);
                    }
                }
                Some(i) => {
                    if !matches!(n, Value::Text(_)) {
                        return Err(EvalErr::Unsupported); // 整数の名前は、字の名前と別の鍵
                    }
                    let cur = force(&d[i].1)?;
                    d[i].1 = call(f, vec![cur])?;
                }
            }
        }
        Ok(Value::Record(MRecord::of(d)))
    });
    r.add(&["Record.Combine"], 1, 1, |a| {
        let Value::List(items) = force(&a[0])? else {
            return merr(format!("Record.Combine にはリストを渡します（{} が渡されました）。", type_name(&force(&a[0])?)));
        };
        let mut d: Vec<(String, Value)> = Vec::new();
        for x in items {
            let rc = rec(&x, "")?;
            for n in &rc.names {
                dict_set(&mut d, n.clone(), raw(&rc, n).unwrap_or(Value::Null));
            }
        }
        Ok(Value::Record(MRecord::of(d)))
    });
    r.add(&["Record.FromList"], 2, 2, |a| {
        let Value::List(vs) = force(&a[0])? else {
            return merr(format!("この関数 にはリストを渡します（{} が渡されました）。", type_name(&force(&a[0])?)));
        };
        if matches!(force(&a[1])?, Value::Type(_)) {
            return Err(EvalErr::Unsupported);
        }
        let ns = names(&a[1])?;
        if vs.len() != ns.len() {
            return merr("Record.FromList: 値と名前の数が合いません。");
        }
        Ok(Value::Record(MRecord { names: ns, vals: vs }))
    });
}
