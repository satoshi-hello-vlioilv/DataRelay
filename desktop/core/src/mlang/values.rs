//! M の値・型の問い合わせ（lib/navi_mlib.py の「値・型・誤り」の節）: Value.Is・As・Type・Equals・NullableEquals・Compare・ReplaceType・Metadata・FromText、
//! Type.Is・TableColumn・ListItem・NonNullable、Error.Record、Diagnostics.Trace、Function.Invoke・InvokeAfter。
//!
//! 型でない値を型として渡すと Python は AttributeError になるので、その入力は Unsupported（Python へ回す）。

use super::datefmt::py_truthy;
use super::datetext::{parse as parse_text, Want};
use super::eval::call;
use super::library::{txt, Reg};
use super::ops::{equal, is_type, sort_cmp, type_name};
use super::parse::MType;
use super::record::name_text;
use super::value::{force, merr, EvalErr, MRecord, MTable, Value, R};
use std::cmp::Ordering;
use std::rc::Rc;

fn unsupported<T>() -> R<T> {
    Err(EvalErr::Unsupported)
}

/// 型の値（それ以外は Python の AttributeError なので Unsupported）。
fn type_of(v: &Value) -> R<MType> {
    match force(v)? {
        Value::Type(t) => Ok(t),
        _ => unsupported(),
    }
}

/// MType.name()。
fn type_label(t: &MType) -> String {
    let base = t.facet.as_ref().map_or_else(|| t.kind.clone(), |f| format!("{f}.Type"));
    let prefix = if t.nullable && t.kind != "any" && t.kind != "null" { "nullable " } else { "" };
    format!("{prefix}{base}")
}

fn any_type() -> MType {
    MType::new("any")
}

fn value_type(v: &Value) -> Value {
    if let Value::Table(t) = v {
        let mut ty = MType::new("table");
        ty.fields = Some(t.columns.iter().zip(&t.types).map(|(c, ft)| (c.clone(), ft.clone().unwrap_or_else(any_type))).collect());
        return Value::Type(ty);
    }
    Value::Type(MType::new(type_name(v)))
}

fn replace_type(v: &Value, t: &Value) -> R<Value> {
    if let (Value::Table(tb), Value::Type(ty)) = (v, t) {
        if ty.kind == "table" {
            if let Some(fields) = ty.fields.as_ref().filter(|f| !f.is_empty()) {
                if fields.len() != tb.columns.len() {
                    return merr(format!("型の列の数（{}）とテーブルの列の数（{}）が合いません。", fields.len(), tb.columns.len()));
                }
                let types = fields.iter().map(|(_, ft)| Some(ft.clone())).collect();
                return Ok(Value::Table(Rc::new(MTable::new(
                    fields.iter().map(|(n, _)| n.clone()).collect(),
                    tb.rows.clone(),
                    Some(types),
                )?)));
            }
        }
    }
    Ok(v.clone())
}

fn register_values(r: &mut Reg) {
    r.add(&["Value.Is"], 2, 2, |a| Ok(Value::Bool(is_type(&force(&a[0])?, &type_of(&a[1])?))));
    r.add(&["Value.As"], 2, 2, |a| {
        let v = force(&a[0])?;
        let t = type_of(&a[1])?;
        if !is_type(&v, &t) {
            return merr(format!("{} の値を {} として扱えません。", type_name(&v), type_label(&t)));
        }
        Ok(v)
    });
    r.add(&["Value.Type"], 1, 1, |a| Ok(value_type(&force(&a[0])?)));
    r.add(&["Value.Equals", "Value.NullableEquals"], 2, 3, |a| Ok(Value::Bool(equal(&force(&a[0])?, &force(&a[1])?)?)));
    r.add(&["Value.Compare"], 2, 3, |a| {
        let (x, y) = (force(&a[0])?, force(&a[1])?);
        if equal(&x, &y)? {
            return Ok(Value::Int(0));
        }
        Ok(Value::Int(if sort_cmp(&x, &y)? == Ordering::Less { -1 } else { 1 }))
    });
    r.add(&["Value.ReplaceType"], 2, 2, |a| replace_type(&force(&a[0])?, &force(&a[1])?));
    r.add(&["Value.Metadata"], 1, 1, |_| Ok(Value::Record(MRecord::of(Vec::new()))));
    r.add(&["Value.FromText"], 1, 2, |a| {
        let Some(s) = txt(&force(&a[0])?, "")? else { return Ok(Value::Null) };
        let cult = force(&a[1])?;
        if let Some(n) = super::conv::parse_number(&s, &cult)? {
            return Ok(n);
        }
        if let Some(d) = parse_text(&s, &cult, Want::DateTime)? {
            return Ok(d);
        }
        Ok(match s.to_lowercase().as_str() {
            "true" => Value::Bool(true),
            "false" => Value::Bool(false),
            _ => Value::Text(s),
        })
    });
}

fn register_types(r: &mut Reg) {
    r.add(&["Type.Is"], 2, 2, |a| {
        let (x, y) = (type_of(&a[0])?, type_of(&a[1])?);
        Ok(Value::Bool(y.kind == "any" || x.kind == y.kind))
    });
    r.add(&["Type.TableColumn"], 2, 2, |a| {
        let t = type_of(&a[0])?;
        let column = force(&a[1])?;
        if let Value::Text(c) = &column {
            if let Some((_, ft)) = t.fields.iter().flatten().find(|(n, _)| n == c) {
                return Ok(Value::Type(ft.clone()));
            }
        }
        merr(format!("型に列「{}」がありません。", name_text(&column)?))
    });
    r.add(&["Type.ListItem"], 1, 1, |a| {
        let t = type_of(&a[0])?;
        Ok(Value::Type(t.item.map_or_else(any_type, |b| *b)))
    });
    r.add(&["Type.NonNullable"], 1, 1, |a| {
        let t = type_of(&a[0])?;
        Ok(Value::Type(MType { kind: t.kind, nullable: false, facet: t.facet, fields: t.fields, item: t.item, open: false }))
    });
}

fn register_errors_and_calls(r: &mut Reg) {
    r.add(&["Error.Record"], 1, 3, |a| {
        Ok(Value::Record(MRecord::of(vec![
            ("Reason".into(), force(&a[0])?),
            ("Message".into(), force(&a[1])?),
            ("Detail".into(), force(&a[2])?),
        ])))
    });
    r.add(&["Diagnostics.Trace"], 3, 4, |a| {
        let v = force(&a[2])?;
        if matches!(v, Value::Function(_)) && py_truthy(&force(&a[3])?)? {
            return call(&v, vec![]);
        }
        Ok(v)
    });
    r.add(&["Function.Invoke"], 2, 2, |a| {
        let Value::List(items) = force(&a[1])? else {
            return merr(format!("この関数 にはリストを渡します（{} が渡されました）。", type_name(&force(&a[1])?)));
        };
        let args: Vec<Value> = items.iter().map(force).collect::<R<_>>()?;
        call(&a[0], args)
    });
    r.add(&["Function.InvokeAfter"], 2, 2, |a| call(&a[0], vec![]));
}

pub(super) fn register(r: &mut Reg) {
    register_values(r);
    register_types(r);
    register_errors_and_calls(r);
}
