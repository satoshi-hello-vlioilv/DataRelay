//! M の標準の関数のうち、テーブル（Table.*。lib/navi_mlib.py の「テーブル」の節）の、Rust へ移した物（段 6 の第 6 回）。
//!
//! 第 1 回は、テーブルを作る・形を知る・取り出す物。セルの値は求めずにそのまま持ち回る（誤りのセルも持てる）。
//! 列の型（MType）は持ち回るだけで、ここでは変えない。Python の例外の文が同じにできない入力は Unsupported（Python へ回す）。

use super::eval::call;
use super::library::{py_int, Reg};
use super::ops::type_name;
use super::parse::MType;
use super::record::{missing, names, rec};
use super::value::{force, merr, EvalErr, MTable, Value, R};
use std::rc::Rc;

fn tbl(v: &Value, fname: &str) -> R<Rc<MTable>> {
    match force(v)? {
        Value::Table(t) => Ok(t),
        other => merr(format!(
            "{} にはテーブルを渡します（{} が渡されました）。",
            if fname.is_empty() { "この関数" } else { fname },
            type_name(&other)
        )),
    }
}

fn lst_named(v: &Value, fname: &str) -> R<Vec<Value>> {
    match force(v)? {
        Value::List(items) => Ok(items),
        other => merr(format!(
            "{} にはリストを渡します（{} が渡されました）。",
            if fname.is_empty() { "この関数" } else { fname },
            type_name(&other)
        )),
    }
}

fn lst(v: &Value) -> R<Vec<Value>> {
    lst_named(v, "")
}

fn is_list(v: &Value) -> bool {
    matches!(v, Value::List(_))
}

type Spec = (Vec<String>, Option<Vec<Option<MType>>>);

/// _column_spec: 列の指定（数・名前のリスト・テーブルの型）→ (名前, 型)。
fn column_spec(cols: &Value) -> R<Spec> {
    match force(cols)? {
        Value::Type(t) => {
            let f = t.fields.clone().unwrap_or_default();
            Ok((f.iter().map(|(n, _)| n.clone()).collect(), Some(f.into_iter().map(|(_, t)| Some(t)).collect())))
        }
        n @ (Value::Int(_) | Value::Float(_)) => {
            let k = py_int("", &n)?;
            if k > 10_000_000 {
                return Err(EvalErr::Unsupported);
            }
            Ok(((0..k.max(0)).map(|i| format!("Column{}", i + 1)).collect(), None))
        }
        other => Ok((names(&other)?, None)),
    }
}

fn generic_names(n: usize) -> Vec<String> {
    (0..n).map(|i| format!("Column{}", i + 1)).collect()
}

/// MType.name()。
fn type_label(t: &MType) -> String {
    let base = match &t.facet {
        Some(f) => format!("{f}.Type"),
        None => t.kind.clone(),
    };
    let nullable = if t.nullable && t.kind != "any" && t.kind != "null" { "nullable " } else { "" };
    format!("{nullable}{base}")
}

pub(super) fn register(r: &mut Reg) {
    r.add(&["#table", "Table.FromRows"], 1, 2, |a| {
        let (x, y) = (force(&a[0])?, force(&a[1])?);
        // 引数の並びは #table(列, 行) と Table.FromRows(行, 列) で逆。Python の見分け方（navi_mlib.table_from_rows）と同じ
        let first_is_list = |v: &Value| -> R<bool> {
            Ok(match v {
                Value::List(items) => match items.first() {
                    None => true, // 空
                    Some(f) => is_list(&force(f)?),
                },
                _ => false,
            })
        };
        let a_nonempty = matches!(&x, Value::List(items) if !items.is_empty());
        let cond1 = is_list(&x) && first_is_list(&x)? && !is_list(&y);
        let cond2 = is_list(&x) && is_list(&y) && a_nonempty && first_is_list(&x)?;
        let (rows_src, colspec) = if cond1 || cond2 { (x, y) } else { (y, x) };
        let rows_src = if matches!(rows_src, Value::Null) { Value::List(Vec::new()) } else { rows_src };
        let rows: Vec<Vec<Value>> = lst(&rows_src)?.iter().map(lst).collect::<R<_>>()?;
        let (cols, types) = if matches!(colspec, Value::Null) {
            (generic_names(rows.iter().map(Vec::len).max().unwrap_or(0)), None)
        } else {
            column_spec(&colspec)?
        };
        for row in &rows {
            if row.len() != cols.len() {
                return merr(format!("行の値の数（{}）と列の数（{}）が合いません。", row.len(), cols.len()));
            }
        }
        Ok(Value::Table(Rc::new(MTable::new(cols, rows, types)?)))
    });
    r.add(&["Table.FromRecords"], 1, 3, |a| {
        let mut recs = Vec::new();
        for x in lst_named(&a[0], "Table.FromRecords")? {
            recs.push(rec(&x, "")?);
        }
        let given = !matches!(force(&a[1])?, Value::Null);
        let (mut cols, types) = if given {
            column_spec(&a[1])?
        } else {
            let mut ns: Vec<String> = recs.first().map(|r| r.names.clone()).unwrap_or_default();
            for r in recs.iter().skip(1) {
                for n in &r.names {
                    if !ns.contains(n) {
                        if missing("Table.FromRecords", &a[2])? == 0 {
                            return merr(format!("レコードのフィールドがそろっていません（「{n}」）。"));
                        }
                        ns.push(n.clone());
                    }
                }
            }
            (ns, None)
        };
        let mut rows = Vec::new();
        for rc in &recs {
            let mut row = Vec::new();
            for n in &cols {
                match rc.position(n) {
                    Some(i) => row.push(rc.vals[i].clone()),
                    None if matches!(missing("Table.FromRecords", &a[2])?, 1 | 2) || !given => row.push(Value::Null),
                    None => return merr(format!("レコードのフィールド「{n}」が見つかりませんでした。")),
                }
            }
            rows.push(row);
        }
        let _ = &mut cols;
        Ok(Value::Table(Rc::new(MTable::new(cols, rows, types)?)))
    });
    r.add(&["Table.FromColumns"], 1, 2, |a| {
        let ls: Vec<Vec<Value>> = lst(&a[0])?.iter().map(lst).collect::<R<_>>()?;
        let n = ls.iter().map(Vec::len).max().unwrap_or(0);
        let (cols, types) = if matches!(force(&a[1])?, Value::Null) { (generic_names(ls.len()), None) } else { column_spec(&a[1])? };
        let rows = (0..n).map(|i| ls.iter().map(|x| x.get(i).cloned().unwrap_or(Value::Null)).collect()).collect();
        Ok(Value::Table(Rc::new(MTable::new(cols, rows, types)?)))
    });
    r.add(&["Table.FromValue"], 1, 2, |a| {
        let t = match force(&a[0])? {
            Value::Record(rc) => MTable::new(
                vec!["Name".into(), "Value".into()],
                rc.names.iter().map(|n| vec![Value::Text(n.clone()), rc.vals[rc.position(n).unwrap_or(0)].clone()]).collect(),
                None,
            )?,
            Value::List(items) => MTable::new(vec!["Value".into()], items.into_iter().map(|x| vec![x]).collect(), None)?,
            other => MTable::new(vec!["Value".into()], vec![vec![other]], None)?,
        };
        Ok(Value::Table(Rc::new(t)))
    });
    r.add(&["Table.ColumnNames"], 1, 1, |a| {
        Ok(Value::List(tbl(&a[0], "Table.ColumnNames")?.columns.iter().cloned().map(Value::Text).collect()))
    });
    r.add(&["Table.ColumnCount"], 1, 1, |a| Ok(Value::Int(tbl(&a[0], "")?.columns.len() as i128)));
    r.add(&["Table.RowCount", "Table.ApproximateRowCount"], 1, 1, |a| Ok(Value::Int(tbl(&a[0], "Table.RowCount")?.rows.len() as i128)));
    r.add(&["Table.IsEmpty"], 1, 1, |a| Ok(Value::Bool(tbl(&a[0], "")?.rows.is_empty())));
    r.add(&["Table.HasColumns"], 2, 2, |a| {
        let t = tbl(&a[0], "")?;
        Ok(Value::Bool(names(&a[1])?.iter().all(|c| t.index(c).is_some())))
    });
    r.add(&["Table.Column"], 2, 2, |a| {
        let t = tbl(&a[0], "Table.Column")?;
        let Value::Text(c) = force(&a[1])? else { return Err(EvalErr::Unsupported) };
        let i = t.col(&c)?;
        Ok(Value::List(t.rows.iter().map(|r| r[i].clone()).collect()))
    });
    r.add(&["Table.ToRows"], 1, 1, |a| Ok(Value::List(tbl(&a[0], "")?.rows.iter().cloned().map(Value::List).collect())));
    r.add(&["Table.ToRecords"], 1, 1, |a| {
        let t = tbl(&a[0], "")?;
        Ok(Value::List(t.rows.iter().map(|r| Value::Record(t.record(r))).collect()))
    });
    r.add(&["Table.ToColumns"], 1, 1, |a| {
        let t = tbl(&a[0], "")?;
        Ok(Value::List((0..t.columns.len()).map(|i| Value::List(t.rows.iter().map(|r| r[i].clone()).collect())).collect()))
    });
    r.add(&["Table.TransformRows"], 2, 2, |a| {
        let t = tbl(&a[0], "")?;
        let mut out = Vec::new();
        for row in &t.rows {
            out.push(call(&a[1], vec![Value::Record(t.record(row))])?);
        }
        Ok(Value::List(out))
    });
    r.add(&["Table.ColumnsOfType"], 2, 2, |a| {
        let t = tbl(&a[0], "")?;
        let mut want = Vec::new();
        for x in lst(&a[1])? {
            match force(&x)? {
                Value::Type(w) => want.push(w),
                _ => return Err(EvalErr::Unsupported), // MType でない値の .kind は AttributeError
            }
        }
        let any = MType::new("any");
        let mut out = Vec::new();
        for (c, ty) in t.columns.iter().zip(&t.types) {
            let ty = ty.as_ref().unwrap_or(&any);
            if want.iter().any(|w| w.kind == ty.kind && (w.facet.is_none() || w.facet == ty.facet) && w.nullable == ty.nullable) {
                out.push(Value::Text(c.clone()));
            }
        }
        Ok(Value::List(out))
    });
    r.add(&["Table.Schema"], 1, 1, |a| {
        let t = tbl(&a[0], "")?;
        let any = MType::new("any");
        let rows = t
            .columns
            .iter()
            .zip(&t.types)
            .enumerate()
            .map(|(i, (c, ty))| {
                let ty = ty.as_ref().unwrap_or(&any);
                vec![
                    Value::Text(c.clone()),
                    Value::Int(i as i128),
                    Value::Text(type_label(ty)),
                    Value::Text(ty.kind.clone()),
                    Value::Bool(ty.nullable),
                ]
            })
            .collect();
        let cols = ["Name", "Position", "TypeName", "Kind", "IsNullable"].iter().map(|s| s.to_string()).collect();
        Ok(Value::Table(Rc::new(MTable::new(cols, rows, None)?)))
    });
}
