//! M の小さな関数（lib/navi_mlib.py）: Record.ToTable・FromTable、Lines.FromText・ToText、Character.FromNumber・ToNumber、Logical.From、
//! List.Dates 系、Text.Format、そのまま返す物（Table.Buffer など）。
//!
//! Python の例外の文が同じにできない入力（範囲外の日付・版に依る OverflowError の文・字の repr が要る誤り）は Unsupported。

use super::convert::to_logical;
use super::datefmt::{culture_arg, to_text};
use super::library::{py_err, py_int, txt, Reg};
use super::record::{name_text, of_list, rec};
use super::table::tbl;
use super::temporal::{add_dur, DAY_US};
use super::value::{force, merr, EvalErr, MErr, MTable, Value, R};
use std::rc::Rc;

fn unsupported<T>() -> R<T> {
    Err(EvalErr::Unsupported)
}

fn list_arg(v: &Value) -> R<Vec<Value>> {
    match force(v)? {
        Value::List(items) => Ok(items),
        other => merr(format!("この関数 にはリストを渡します（{} が渡されました）。", super::ops::type_name(&other))),
    }
}

/// `str(x)`（文・整数・小数・真偽・null だけ。ほかは repr が要る）。
fn py_str(v: &Value) -> R<String> {
    name_text(v)
}

fn register_records(r: &mut Reg) {
    r.add(&["Record.ToTable"], 1, 1, |a| {
        let rc = rec(&a[0], "")?;
        let rows: Vec<Vec<Value>> =
            rc.names.iter().map(|n| vec![Value::Text(n.clone()), rc.position(n).map_or(Value::Null, |i| rc.vals[i].clone())]).collect();
        Ok(Value::Table(Rc::new(MTable::new(vec!["Name".into(), "Value".into()], rows, None)?)))
    });
    r.add(&["Record.FromTable"], 1, 1, |a| {
        let t = tbl(&a[0], "")?;
        let (ni, vi) = (t.col("Name")?, t.col("Value")?);
        let mut pairs = Vec::new();
        for row in &t.rows {
            let Value::Text(n) = force(&row[ni])? else { return unsupported() }; // 名前が文でなければ、レコードの鍵の扱いが違う
            pairs.push((n, row[vi].clone()));
        }
        Ok(Value::Record(of_list(pairs)))
    });
}

fn register_lines(r: &mut Reg) {
    r.add(&["Lines.FromText"], 1, 3, |a| {
        let t = txt(&force(&a[0])?, "")?.unwrap_or_default();
        Ok(Value::List(crate::applog::splitlines(&t).into_iter().map(|s| Value::Text(s.to_string())).collect()))
    });
    r.add(&["Lines.ToText"], 1, 2, |a| {
        let items = list_arg(&a[0])?;
        let vals: Vec<Value> = items.iter().map(force).collect::<R<_>>()?;
        let sep = match force(&a[1])? {
            Value::Null => "\r\n".to_string(),
            Value::Text(s) => s,
            _ if vals.is_empty() => String::new(),
            _ => return unsupported(), // 文でない区切りは str + 数 の TypeError
        };
        let mut out = String::new();
        for v in &vals {
            out.push_str(&py_str(v)?);
            out.push_str(&sep);
        }
        Ok(Value::Text(out))
    });
}

fn register_characters(r: &mut Reg) {
    r.add(&["Character.FromNumber"], 1, 1, |a| {
        let v = force(&a[0])?;
        if matches!(v, Value::Null) {
            return Ok(Value::Null);
        }
        let n = py_int("Character.FromNumber", &v)?;
        if n.unsigned_abs() >= (1u128 << 31) {
            return unsupported(); // C の int を超える OverflowError の文は Python の版に依る
        }
        if !(0..0x11_0000).contains(&n) {
            return py_err("Character.FromNumber", "chr() arg not in range(0x110000)");
        }
        match char::from_u32(n as u32) {
            Some(c) => Ok(Value::Text(c.to_string())),
            None => unsupported(), // 単独のサロゲートは Rust の文字にできない
        }
    });
    r.add(&["Character.ToNumber"], 1, 1, |a| match force(&a[0])? {
        Value::Null => Ok(Value::Null),
        Value::Text(s) => {
            let mut it = s.chars();
            match (it.next(), it.next()) {
                (Some(c), None) => Ok(Value::Int(i128::from(u32::from(c)))),
                _ => py_err("Character.ToNumber", &format!("ord() expected a character, but string of length {} found", s.chars().count())),
            }
        }
        _ => unsupported(),
    });
}

/// 日付・日時・時刻・期間の並び（`s + i * step`）。
fn register_sequences(r: &mut Reg) {
    r.add(&["List.Dates", "List.DateTimes", "List.Durations", "List.Times"], 3, 3, |a| {
        let fname = "List.Dates";
        let s = force(&a[0])?;
        let c = py_int(fname, &force(&a[1])?)?;
        let st = force(&a[2])?;
        if c <= 0 {
            return Ok(Value::List(Vec::new()));
        }
        if c > 1_000_000 {
            return unsupported();
        }
        let Value::Duration(step) = st else { return unsupported() };
        let mut out = Vec::with_capacity(c as usize);
        for i in 0..c {
            let d = i.checked_mul(step).ok_or(EvalErr::Unsupported)?;
            if d.div_euclid(DAY_US).abs() > 999_999_999 {
                return unsupported();
            }
            out.push(match &s {
                Value::Duration(base) => {
                    let t = base + d;
                    if t.div_euclid(DAY_US).abs() > 999_999_999 {
                        return unsupported();
                    }
                    Value::Duration(t)
                }
                Value::Date(_) | Value::DateTime(_) | Value::DateTimeZone(..) | Value::Time(_) => match add_dur(&s, d) {
                    Ok(v) => v,
                    Err(EvalErr::M(_)) => return unsupported(), // 範囲外の OverflowError の文は関数名つき
                    Err(e) => return Err(e),
                },
                _ => return unsupported(),
            });
        }
        Ok(Value::List(out))
    });
}

/// `#{0}`・`#[名前]`（Text.Format）。
fn text_format(a: &[Value]) -> R<Value> {
    let fname = "Text.Format";
    let Some(fmt) = txt(&force(&a[0])?, "")? else { return unsupported() }; // None への re.sub は TypeError（文は版に依る）
    let args = force(&a[1])?;
    let cs: Vec<char> = fmt.chars().collect();
    let (mut out, mut i) = (String::new(), 0);
    while i < cs.len() {
        let mut m: Option<(String, bool, usize)> = None; // (鍵, 番号の形か, 一致の終わり)
        if cs[i] == '#' {
            match cs.get(i + 1) {
                Some('{') => {
                    let n = cs[i + 2..].iter().take_while(|c| c.is_ascii_digit()).count();
                    if cs.get(i + 2).is_some_and(|c| !c.is_ascii() && crate::pychar::isdecimal(*c)) {
                        return unsupported(); // \d は Unicode の数字にも合う
                    }
                    if n > 0 && cs.get(i + 2 + n) == Some(&'}') {
                        m = Some((cs[i + 2..i + 2 + n].iter().collect(), true, i + 3 + n));
                    }
                }
                Some('[') => {
                    let n = cs[i + 2..].iter().take_while(|c| **c != ']').count();
                    if n > 0 && cs.get(i + 2 + n) == Some(&']') {
                        m = Some((cs[i + 2..i + 2 + n].iter().collect(), false, i + 3 + n));
                    }
                }
                _ => {}
            }
        }
        let Some((key, numeric, end)) = m else {
            out.push(cs[i]);
            i += 1;
            continue;
        };
        let v = match &args {
            Value::Record(rc) => match rc.position(&key) {
                Some(p) => force(&rc.vals[p])?,
                None => {
                    return Err(EvalErr::M(MErr::with_detail(
                        format!("レコードのフィールド「{key}」が見つかりませんでした。"),
                        "Field",
                        &key,
                    )))
                }
            },
            Value::List(items) => {
                let huge = || py_err(fname, "cannot fit 'int' into an index-sized integer");
                let idx = if numeric {
                    match key.parse::<i128>() {
                        Ok(n) => n,
                        Err(_) => return huge(), // 数字だけなので、i128 を超える大きさ
                    }
                } else {
                    match crate::pyish::int_text(&key) {
                        Ok(Some(n)) => i128::from(n),
                        _ => return unsupported(), // int() の誤りの文は文字の repr を含む
                    }
                };
                if idx > i128::from(i64::MAX) || idx < i128::from(i64::MIN) {
                    return huge();
                }
                let pos = if idx < 0 { idx + items.len() as i128 } else { idx };
                if pos < 0 || pos >= items.len() as i128 {
                    return py_err(fname, "list index out of range");
                }
                force(&items[pos as usize])?
            }
            _ => return unsupported(),
        };
        let cv = culture_arg(&a[2])?;
        out.push_str(&to_text(&v, &cv)?.unwrap_or_default());
        i = end;
    }
    Ok(Value::Text(out))
}

pub(super) fn register(r: &mut Reg) {
    register_records(r);
    register_lines(r);
    register_characters(r);
    register_sequences(r);
    r.add(&["Logical.From"], 1, 2, |a| to_logical(&force(&a[0])?));
    r.add(&["Text.Format"], 2, 3, text_format);
    r.add(
        &["Value.RemoveMetadata", "Table.Buffer", "List.Buffer", "Binary.Buffer", "Table.StopFolding", "Table.ConformToPageReader"],
        1,
        2,
        |a| force(&a[0]),
    );
}
