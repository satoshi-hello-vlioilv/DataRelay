//! M の標準の関数のうち、テーブル（Table.*。lib/navi_mlib.py の「テーブル」の節）の、Rust へ移した物（段 6 の第 6 回）。
//!
//! 第 1 回は、テーブルを作る・形を知る・取り出す物。セルの値は求めずにそのまま持ち回る（誤りのセルも持てる）。
//! 列の型（MType）は持ち回るだけで、ここでは変えない。Python の例外の文が同じにできない入力は Unsupported（Python へ回す）。

use super::eval::call;
use super::library::{py_int, Reg};
use super::list::{ignore_case, is_true, key, key_with};
use super::ops::sort_cmp;
use super::ops::type_name;
use super::parse::MType;
use super::record::{missing, name_text, names, pairs, rec};
use super::text::pslice;
use super::value::{force, merr, EvalErr, MErr, MTable, Value, R};
use std::rc::Rc;

pub(super) fn tbl(v: &Value, fname: &str) -> R<Rc<MTable>> {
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
pub(super) fn column_spec(cols: &Value) -> R<Spec> {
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
    register_columns(r);
    register_rows(r);
    register_shape(r);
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

// ==== 列 ====================================================================

fn col_missing<T>(fname: &str, n: &str) -> R<T> {
    Err(EvalErr::M(MErr::with_detail(format!("{fname}: テーブルの列「{n}」が見つかりませんでした。"), "Column", n)))
}

/// _resolve_cols: 列名のうち、あるものだけ（miss==0 のとき、無ければ誤り）。
fn resolve_cols(t: &MTable, ns: &[String], miss: i128, fname: &str) -> R<Vec<String>> {
    let mut out = Vec::new();
    for n in ns {
        if t.index(n).is_some() {
            out.push(n.clone());
        } else if miss == 0 {
            return col_missing(fname, n);
        }
    }
    Ok(out)
}

fn func(v: &Value) -> R<Value> {
    match force(v)? {
        f @ Value::Function(_) => Ok(f),
        other => merr(format!("関数が要るところに {} があります。", type_name(&other))),
    }
}

/// _cell: セル1つぶんの計算。失敗はセルの誤りとして残す（クエリ全体は止めない）。
fn cell(f: &Value, args: Vec<Value>) -> R<Value> {
    match call(f, args).and_then(|v| force(&v)) {
        Ok(v) => Ok(v),
        Err(EvalErr::M(e)) => Ok(Value::ErrorCell(e.mark_origin())),
        Err(e) => Err(e),
    }
}

fn text_of(v: &Value) -> R<String> {
    match force(v)? {
        Value::Text(s) => Ok(s),
        _ => Err(EvalErr::Unsupported), // 文でない名前は辞書の鍵・文字の連結の Python の振る舞いが要る
    }
}

/// 列の型の引数（型か null）。
fn type_arg(v: &Value) -> R<Option<MType>> {
    match force(v)? {
        Value::Null => Ok(None),
        Value::Type(t) => Ok(Some(t)),
        _ => Err(EvalErr::Unsupported),
    }
}

fn is_error_cell(v: &Value) -> bool {
    matches!(v, Value::ErrorCell(_))
}

fn new_table(cols: Vec<String>, rows: Vec<Vec<Value>>, types: Vec<Option<MType>>) -> R<Value> {
    Ok(Value::Table(Rc::new(MTable::new(cols, rows, Some(types))?)))
}

/// 変換の指定を (列名, 関数, 型) の並びに（_transform_ops）。
fn transform_ops(v: &Value) -> R<Vec<(Value, Value, Value)>> {
    let Value::List(mut ops) = force(v)? else { return merr("Table.TransformColumns の変換の指定が読めません。") };
    if matches!(ops.first().map(force).transpose()?, Some(Value::Text(_))) {
        ops = vec![Value::List(ops)];
    }
    let mut out = Vec::new();
    for op in ops {
        let Value::List(items) = force(&op)? else {
            return merr(format!("この関数 にはリストを渡します（{} が渡されました）。", type_name(&force(&op)?)));
        };
        let vals: Vec<Value> = items.iter().map(force).collect::<R<_>>()?;
        let (Some(a), Some(b)) = (vals.first(), vals.get(1)) else {
            return super::library::py_err("Table.TransformColumns", "list index out of range");
        };
        out.push((a.clone(), b.clone(), vals.get(2).cloned().unwrap_or(Value::Null)));
    }
    Ok(out)
}

fn register_columns(r: &mut Reg) {
    r.add(&["Table.SelectColumns"], 2, 3, |a| {
        let t = tbl(&a[0], "Table.SelectColumns")?;
        let ns = names(&a[1])?;
        let miss = missing("Table.SelectColumns", &a[2])?;
        let mut idx: Vec<Option<usize>> = Vec::new();
        for n in &ns {
            match t.index(n) {
                Some(i) => idx.push(Some(i)),
                None if miss == 2 => idx.push(None),
                None if miss == 0 => return col_missing("Table.SelectColumns", n),
                None => {}
            }
        }
        let keep: Vec<String> = ns.iter().filter(|n| t.index(n).is_some() || miss == 2).cloned().collect();
        let rows = t.rows.iter().map(|r| idx.iter().map(|i| i.map(|i| r[i].clone()).unwrap_or(Value::Null)).collect()).collect();
        new_table(keep, rows, idx.iter().map(|i| i.and_then(|i| t.types[i].clone())).collect())
    });
    r.add(&["Table.RemoveColumns"], 2, 3, |a| {
        let t = tbl(&a[0], "Table.RemoveColumns")?;
        let ns = names(&a[1])?;
        let drop = resolve_cols(&t, &ns, missing("Table.RemoveColumns", &a[2])?, "Table.RemoveColumns")?;
        let keep: Vec<usize> = (0..t.columns.len()).filter(|&i| !drop.contains(&t.columns[i])).collect();
        new_table(
            keep.iter().map(|&i| t.columns[i].clone()).collect(),
            t.rows.iter().map(|r| keep.iter().map(|&i| r[i].clone()).collect()).collect(),
            keep.iter().map(|&i| t.types[i].clone()).collect(),
        )
    });
    r.add(&["Table.RenameColumns"], 2, 3, |a| {
        let t = tbl(&a[0], "Table.RenameColumns")?;
        let mut mp: Vec<(String, String)> = Vec::new();
        for p in pairs(&a[1])? {
            if p.len() != 2 {
                return merr("Table.RenameColumns: { \"古い名前\", \"新しい名前\" } の形で書きます。");
            }
            let (k, v) = (name_text(&p[0])?, name_text(&p[1])?);
            match mp.iter().position(|(x, _)| *x == k) {
                Some(i) => mp[i].1 = v,
                None => mp.push((k, v)),
            }
        }
        let keys: Vec<String> = mp.iter().map(|(k, _)| k.clone()).collect();
        resolve_cols(&t, &keys, missing("Table.RenameColumns", &a[2])?, "Table.RenameColumns")?;
        let cols = t.columns.iter().map(|c| mp.iter().find(|(k, _)| k == c).map(|(_, v)| v.clone()).unwrap_or_else(|| c.clone())).collect();
        new_table(cols, t.rows.clone(), t.types.clone())
    });
    r.add(&["Table.ReorderColumns"], 2, 3, |a| {
        let t = tbl(&a[0], "Table.ReorderColumns")?;
        let ns = names(&a[1])?;
        let want = resolve_cols(&t, &ns, missing("Table.ReorderColumns", &a[2])?, "Table.ReorderColumns")?;
        let mut slots: Vec<usize> = want.iter().map(|n| t.col(n)).collect::<R<_>>()?;
        slots.sort_unstable();
        let mut out = t.columns.clone();
        for (pos, n) in slots.iter().zip(&want) {
            out[*pos] = n.clone();
        }
        let idx: Vec<usize> = out.iter().map(|n| t.col(n)).collect::<R<_>>()?;
        new_table(
            out,
            t.rows.iter().map(|r| idx.iter().map(|&i| r[i].clone()).collect()).collect(),
            idx.iter().map(|&i| t.types[i].clone()).collect(),
        )
    });
    r.add(&["Table.TransformColumnNames"], 2, 3, |a| {
        let t = tbl(&a[0], "")?;
        let mut ns = Vec::new();
        for c in &t.columns {
            ns.push(text_of(&call(&a[1], vec![Value::Text(c.clone())])?)?);
        }
        new_table(ns, t.rows.clone(), t.types.clone())
    });
    r.add(&["Table.PrefixColumns"], 2, 2, |a| {
        let t = tbl(&a[0], "")?;
        let p = name_text(&force(&a[1])?)?;
        new_table(t.columns.iter().map(|c| format!("{p}.{c}")).collect(), t.rows.clone(), t.types.clone())
    });
    r.add(&["Table.DuplicateColumn"], 3, 4, |a| {
        let t = tbl(&a[0], "Table.DuplicateColumn")?;
        let i = t.col(&text_of(&a[1])?)?;
        let new = text_of(&a[2])?;
        let typ = type_arg(&a[3])?;
        let mut cols = t.columns.clone();
        cols.push(new);
        let mut types = t.types.clone();
        types.push(typ.or_else(|| t.types[i].clone()));
        new_table(cols, t.rows.iter().map(|r| r.iter().cloned().chain(std::iter::once(r[i].clone())).collect()).collect(), types)
    });
    r.add(&["Table.AddColumn"], 3, 4, |a| {
        let t = tbl(&a[0], "Table.AddColumn")?;
        let f = func(&a[2])?;
        let mut rows = Vec::new();
        for r in &t.rows {
            let mut row = r.clone();
            row.push(cell(&f, vec![Value::Record(t.record(r))])?);
            rows.push(row);
        }
        let mut cols = t.columns.clone();
        cols.push(text_of(&a[1])?);
        let mut types = t.types.clone();
        types.push(type_arg(&a[3])?);
        new_table(cols, rows, types)
    });
    r.add(&["Table.AddIndexColumn"], 2, 5, |a| {
        let t = tbl(&a[0], "Table.AddIndexColumn")?;
        let num_or = |v: &Value, d: i128| -> R<Value> {
            Ok(match force(v)? {
                Value::Null => Value::Int(d),
                x @ (Value::Int(_) | Value::Float(_)) => x,
                _ => return Err(EvalErr::Unsupported),
            })
        };
        let (s, st) = (num_or(&a[2], 0)?, num_or(&a[3], 1)?);
        let mut rows = Vec::new();
        for (i, r) in t.rows.iter().enumerate() {
            let i = i as i128;
            let v = match (&s, &st) {
                (Value::Int(s), Value::Int(k)) => Value::Int(i.checked_mul(*k).and_then(|d| s.checked_add(d)).ok_or(EvalErr::Unsupported)?),
                _ => {
                    let f = |v: &Value| match v {
                        Value::Int(x) => *x as f64,
                        Value::Float(x) => *x,
                        _ => 0.0,
                    };
                    let step_total = match &st {
                        Value::Int(k) => {
                            let p = i.checked_mul(*k).ok_or(EvalErr::Unsupported)?;
                            if p.unsigned_abs() >= (1u128 << 53) {
                                return Err(EvalErr::Unsupported);
                            }
                            p as f64
                        }
                        other => i as f64 * f(other),
                    };
                    super::ops::num_of_float(f(&s) + step_total)
                }
            };
            let mut row = r.clone();
            row.push(v);
            rows.push(row);
        }
        let mut cols = t.columns.clone();
        cols.push(text_of(&a[1])?);
        let mut types = t.types.clone();
        types.push(Some(type_arg(&a[4])?.unwrap_or_else(|| {
            let mut m = MType::new("number");
            m.facet = Some("Int64".into());
            m
        })));
        new_table(cols, rows, types)
    });
    r.add(&["Table.TransformColumns"], 2, 4, |a| {
        let t = tbl(&a[0], "Table.TransformColumns")?;
        let mut rows = t.rows.clone();
        let mut types = t.types.clone();
        let mut done: Vec<usize> = Vec::new();
        for (name, f, typ) in transform_ops(&a[1])? {
            let key = match &name {
                Value::Text(s) => s.clone(),
                _ => return Err(EvalErr::Unsupported),
            };
            let Some(i) = t.index(&key) else {
                if missing("Table.TransformColumns", &a[3])? == 0 {
                    return col_missing("Table.TransformColumns", &key);
                }
                continue;
            };
            done.push(i);
            let f = func(&f)?;
            for r in &mut rows {
                if !is_error_cell(&r[i]) {
                    r[i] = cell(&f, vec![r[i].clone()])?;
                }
            }
            if !matches!(typ, Value::Null) {
                types[i] = Some(type_arg(&typ)?.ok_or(EvalErr::Unsupported)?);
            }
        }
        if !matches!(force(&a[2])?, Value::Null) {
            let d = func(&a[2])?;
            for i in 0..t.columns.len() {
                if done.contains(&i) {
                    continue;
                }
                for r in &mut rows {
                    if !is_error_cell(&r[i]) {
                        r[i] = cell(&d, vec![r[i].clone()])?;
                    }
                }
            }
        }
        new_table(t.columns.clone(), rows, types)
    });
    r.add(&["Table.TransformColumnTypes"], 2, 3, |a| {
        let fname = "Table.TransformColumnTypes";
        let t = tbl(&a[0], fname)?;
        // 3 つ目の引数: 文化圏の名前か [Culture = …, MissingField = …]
        let (culture, miss) = match force(&a[2])? {
            Value::Record(o) => {
                let get = |n: &str| o.position(n).map_or(Ok(Value::Null), |i| force(&o.vals[i]));
                let culture = get("Culture")?;
                let miss = missing(fname, &get("MissingField")?)?;
                (culture, miss)
            }
            other => (other, 0),
        };
        let mut rows = t.rows.clone();
        let mut types = t.types.clone();
        for p in pairs(&a[1])? {
            let (Some(n), Some(typ)) = (p.first(), p.get(1)) else {
                return super::library::py_err(fname, "list index out of range");
            };
            let name = name_text(n)?;
            let Some(i) = t.index(&name) else {
                if miss == 0 {
                    return col_missing(fname, &name);
                }
                continue;
            };
            let Value::Type(ty) = typ else { return merr("型が要るところに型ではない値があります。") };
            for r in &mut rows {
                if is_error_cell(&r[i]) || matches!(r[i], Value::Null) {
                    continue;
                }
                r[i] = match super::convert::convert_to(ty, &r[i], &culture) {
                    Ok(v) => v,
                    Err(EvalErr::M(e)) => Value::ErrorCell(e.mark_origin()),
                    Err(e) => return Err(e),
                };
            }
            types[i] = Some(ty.clone());
        }
        new_table(t.columns.clone(), rows, types)
    });
    r.add(&["Table.CombineColumns"], 4, 4, |a| {
        let t = tbl(&a[0], "Table.CombineColumns")?;
        let ns = names(&a[1])?;
        let idx: Vec<usize> = ns.iter().map(|n| t.col(n)).collect::<R<_>>()?;
        let keep: Vec<usize> = (0..t.columns.len()).filter(|i| !idx.contains(i)).collect();
        let at = idx.iter().copied().min().unwrap_or(t.columns.len());
        let insert = keep.iter().filter(|&&i| i < at).count();
        let cb = func(&a[2])?;
        let mut out_cols: Vec<String> = keep.iter().map(|&i| t.columns[i].clone()).collect();
        out_cols.insert(insert, text_of(&a[3])?);
        let mut out_types: Vec<Option<MType>> = keep.iter().map(|&i| t.types[i].clone()).collect();
        out_types.insert(insert, None);
        let mut rows = Vec::new();
        for r in &t.rows {
            let mut row: Vec<Value> = keep.iter().map(|&i| r[i].clone()).collect();
            row.insert(insert, cell(&cb, vec![Value::List(idx.iter().map(|&i| r[i].clone()).collect())])?);
            rows.push(row);
        }
        new_table(out_cols, rows, out_types)
    });
    r.add(&["Table.SplitColumn"], 3, 6, |a| {
        let t = tbl(&a[0], "Table.SplitColumn")?;
        let name = text_of(&a[1])?;
        let i = t.col(&name)?;
        let sp = func(&a[2])?;
        let mut parts: Vec<Result<Vec<Value>, Value>> = Vec::new();
        for r in &t.rows {
            if is_error_cell(&r[i]) {
                parts.push(Err(r[i].clone()));
                continue;
            }
            let v = force(&r[i])?;
            parts.push(Ok(if matches!(v, Value::Null) {
                vec![Value::Null]
            } else {
                lst(&call(&sp, vec![v])?)?.iter().map(force).collect::<R<_>>()?
            }));
        }
        let new: Vec<String> = match force(&a[3])? {
            Value::Null => {
                let n = parts.iter().filter_map(|p| p.as_ref().ok()).map(Vec::len).max().unwrap_or(1);
                (0..n).map(|k| format!("{name}.{}", k + 1)).collect()
            }
            n @ (Value::Int(_) | Value::Float(_)) => {
                let k = py_int("Table.SplitColumn", &n)?;
                if k > 10_000_000 {
                    return Err(EvalErr::Unsupported);
                }
                (0..k.max(0)).map(|k| format!("{name}.{}", k + 1)).collect()
            }
            other => names(&other)?,
        };
        let d = force(&a[4])?;
        let mut rows = Vec::new();
        for (r, p) in t.rows.iter().zip(&parts) {
            let cells: Vec<Value> = match p {
                Err(e) => vec![e.clone(); new.len()],
                Ok(p) => p.iter().cloned().chain(std::iter::repeat(d.clone())).take(new.len()).collect(),
            };
            let mut row: Vec<Value> = r[..i].to_vec();
            row.extend(cells);
            row.extend(r[i + 1..].iter().cloned());
            rows.push(row);
        }
        let mut cols: Vec<String> = t.columns[..i].to_vec();
        cols.extend(new.iter().cloned());
        cols.extend(t.columns[i + 1..].iter().cloned());
        let mut types: Vec<Option<MType>> = t.types[..i].to_vec();
        types.extend(std::iter::repeat_n(None, new.len()));
        types.extend(t.types[i + 1..].iter().cloned());
        new_table(cols, rows, types)
    });
}

// ==== 行 ====================================================================

fn with_rows(t: &MTable, rows: Vec<Vec<Value>>) -> R<Value> {
    Ok(Value::Table(Rc::new(MTable { columns: t.columns.clone(), rows, types: t.types.clone() })))
}

/// 数か条件の引数（FirstN・Skip など）。
enum Cnt {
    Func(Value),
    Num(Option<i128>),
}

fn cnt(fname: &str, v: &Value) -> R<Cnt> {
    Ok(match force(v)? {
        f @ Value::Function(_) => Cnt::Func(f),
        Value::Null => Cnt::Num(None),
        other => Cnt::Num(Some(py_int(fname, &other)?)),
    })
}

/// FirstN・LastN・Skip・RemoveLastN の、条件の関数を見る道（行をレコードにして渡す）。
fn row_true(t: &MTable, f: &Value, row: &[Value]) -> R<bool> {
    is_true(&call(f, vec![Value::Record(t.record(row))])?)
}

/// 行の中に、触ると誤りになるセルがあるか（_row_has_error）。
fn row_has_error(row: &[Value], idx: &[usize]) -> R<bool> {
    for &i in idx {
        match force(&row[i]) {
            Ok(_) => {}
            Err(EvalErr::M(_)) => return Ok(true),
            Err(e) => return Err(e),
        }
    }
    Ok(false)
}

fn error_cols(t: &MTable, cols: &Value) -> R<Vec<usize>> {
    if matches!(force(cols)?, Value::Null) {
        Ok((0..t.columns.len()).collect())
    } else {
        names(cols)?.iter().map(|n| t.col(n)).collect()
    }
}

/// 並べ方の指定（_sort_specs）: (鍵を作る道, 降順か)。
enum SortKey {
    Column(usize),
    Func(Value),
}

fn sort_specs(who: &str, t: &MTable, crit: &Value) -> R<Vec<(SortKey, bool)>> {
    let mut crit = force(crit)?;
    if let Value::List(c) = &crit {
        if c.len() == 2 && !matches!(force(&c[0])?, Value::List(_)) && matches!(force(&c[1])?, Value::Int(_) | Value::Float(_)) {
            crit = Value::List(vec![crit.clone()]);
        }
    }
    let items = match crit {
        Value::List(c) => c,
        other => vec![other],
    };
    let mut specs = Vec::new();
    for c in items {
        let c = force(&c)?;
        let (sel, order) = match &c {
            Value::List(parts) => {
                let Some(first) = parts.first() else { return super::library::py_err(who, "list index out of range") };
                let order = match parts.get(1) {
                    Some(o) => py_int(who, &force(o)?)?,
                    None => 0,
                };
                (force(first)?, order)
            }
            other => (other.clone(), 0),
        };
        match sel {
            Value::Text(s) => specs.push((SortKey::Column(t.col(&s)?), order == 1)),
            Value::Function(f) => {
                if f.max >= 2 {
                    return Err(EvalErr::Unsupported); // 比べる順が Python の並べ方に依る
                }
                specs.push((SortKey::Func(Value::Function(f)), order == 1));
            }
            _ => return merr("Table.Sort の並べ方の指定が読めません。"),
        }
    }
    Ok(specs)
}

fn sort_rows(who: &str, t: &MTable, crit: &Value) -> R<Vec<Vec<Value>>> {
    let mut rows = t.rows.clone();
    for (key_of, desc) in sort_specs(who, t, crit)?.into_iter().rev() {
        let mut keys = Vec::new();
        for r in &rows {
            keys.push(match &key_of {
                SortKey::Column(i) => force(&r[*i])?,
                SortKey::Func(f) => force(&call(f, vec![Value::Record(t.record(r))])?)?,
            });
        }
        let mut pairs: Vec<(Value, Vec<Value>)> = keys.into_iter().zip(rows).collect();
        let mut err = None;
        pairs.sort_by(|a, b| {
            let (x, y) = if desc { (&b.0, &a.0) } else { (&a.0, &b.0) };
            sort_cmp(x, y).unwrap_or_else(|e| {
                err.get_or_insert(e);
                std::cmp::Ordering::Equal
            })
        });
        if let Some(e) = err {
            return Err(e);
        }
        for (k, _) in &pairs {
            sort_cmp(k, k)?; // 並べられない種類は Python へ
        }
        rows = pairs.into_iter().map(|(_, r)| r).collect();
    }
    Ok(rows)
}

fn distinct_rows(t: &MTable, crit: &Value) -> R<Vec<Vec<Value>>> {
    let crit = force(crit)?;
    let mut cols: Option<Vec<String>> = None;
    let mut ci = false; // 比べ方が IgnoreCase の関数なら、文を casefold で畳んで比べる
    match &crit {
        Value::Function(_) => ci = ignore_case(&crit)?,
        Value::List(c) if c.len() == 2 && matches!(force(&c[1])?, Value::Function(_)) => {
            ci = ignore_case(&c[1])?;
            cols = Some(names(&c[0])?);
        }
        Value::Null => {}
        other => cols = Some(names(other)?),
    }
    let idx: Vec<usize> = match cols {
        Some(c) if !c.is_empty() => c.iter().map(|n| t.col(n)).collect::<R<_>>()?,
        _ => (0..t.columns.len()).collect(),
    };
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for r in &t.rows {
        let mut k = String::new();
        for &i in &idx {
            let part = key_with(&r[i], ci)?;
            k.push_str(&format!("{}:{part}", part.len()));
        }
        if seen.insert(k) {
            out.push(r.clone());
        }
    }
    Ok(out)
}

fn register_rows(r: &mut Reg) {
    r.add(&["Table.SelectRows"], 2, 2, |a| {
        let t = tbl(&a[0], "Table.SelectRows")?;
        let f = func(&a[1])?;
        let mut out = Vec::new();
        for row in &t.rows {
            match force(&call(&f, vec![Value::Record(t.record(row))])?)? {
                Value::Bool(true) => out.push(row.clone()),
                Value::Null | Value::Bool(false) => {}
                other => return merr(format!("行を選ぶ条件が true／false になりません（{}）。", type_name(&other))),
            }
        }
        with_rows(&t, out)
    });
    r.add(&["Table.FirstN", "Table.Top"], 2, 2, |a| {
        let t = tbl(&a[0], "Table.FirstN")?;
        match cnt("Table.FirstN", &a[1])? {
            Cnt::Func(f) => {
                let mut out = Vec::new();
                for row in &t.rows {
                    if !row_true(&t, &f, row)? {
                        break;
                    }
                    out.push(row.clone());
                }
                with_rows(&t, out)
            }
            Cnt::Num(None) => py_int("Table.FirstN", &Value::Null).map(|_| Value::Null), // int(None) の TypeError
            Cnt::Num(Some(n)) => with_rows(&t, pslice(&t.rows, None, Some(n))),
        }
    });
    r.add(&["Table.LastN"], 2, 2, |a| {
        let t = tbl(&a[0], "Table.LastN")?;
        match cnt("Table.LastN", &a[1])? {
            Cnt::Func(f) => {
                let mut out = Vec::new();
                for row in t.rows.iter().rev() {
                    if !row_true(&t, &f, row)? {
                        break;
                    }
                    out.push(row.clone());
                }
                out.reverse();
                with_rows(&t, out)
            }
            Cnt::Num(None) => py_int("Table.LastN", &Value::Null).map(|_| Value::Null),
            Cnt::Num(Some(n)) => with_rows(&t, if n == 0 { Vec::new() } else { pslice(&t.rows, Some(-n), None) }),
        }
    });
    r.add(&["Table.Skip", "Table.RemoveFirstN"], 1, 2, |a| {
        let t = tbl(&a[0], "Table.Skip")?;
        match cnt("Table.Skip", &a[1])? {
            Cnt::Func(f) => {
                let mut i = 0;
                while i < t.rows.len() && row_true(&t, &f, &t.rows[i])? {
                    i += 1;
                }
                with_rows(&t, t.rows[i..].to_vec())
            }
            Cnt::Num(n) => with_rows(&t, pslice(&t.rows, Some(n.unwrap_or(1)), None)),
        }
    });
    r.add(&["Table.RemoveLastN"], 1, 2, |a| {
        let t = tbl(&a[0], "Table.RemoveLastN")?;
        match cnt("Table.RemoveLastN", &a[1])? {
            Cnt::Func(f) => {
                let mut i = t.rows.len();
                while i > 0 && row_true(&t, &f, &t.rows[i - 1])? {
                    i -= 1;
                }
                with_rows(&t, t.rows[..i].to_vec())
            }
            Cnt::Num(n) => {
                let n = n.unwrap_or(1);
                with_rows(&t, if n == 0 { t.rows.clone() } else { pslice(&t.rows, None, Some(-n)) })
            }
        }
    });
    r.add(&["Table.Range"], 2, 3, |a| {
        let t = tbl(&a[0], "Table.Range")?;
        let o = py_int("Table.Range", &a[1])?;
        match force(&a[2])? {
            Value::Null => with_rows(&t, pslice(&t.rows, Some(o), None)),
            c => with_rows(&t, pslice(&t.rows, Some(o), Some(o + py_int("Table.Range", &c)?))),
        }
    });
    r.add(&["Table.RemoveRows"], 2, 3, |a| {
        let t = tbl(&a[0], "Table.RemoveRows")?;
        let o = py_int("Table.RemoveRows", &a[1])?;
        let c = match force(&a[2])? {
            Value::Null => 1,
            c => py_int("Table.RemoveRows", &c)?,
        };
        let mut out = pslice(&t.rows, None, Some(o));
        out.extend(pslice(&t.rows, Some(o + c), None));
        with_rows(&t, out)
    });
    r.add(&["Table.AlternateRows"], 4, 4, |a| {
        let t = tbl(&a[0], "")?;
        let (o, s, k) =
            (py_int("Table.AlternateRows", &a[1])?, py_int("Table.AlternateRows", &a[2])?, py_int("Table.AlternateRows", &a[3])?);
        if s + k <= 0 && (o < t.rows.len() as i128) {
            return Err(EvalErr::Unsupported); // 進まずに終わらない（Python は止まらない）
        }
        let mut out = pslice(&t.rows, None, Some(o));
        let mut i = o;
        while i < t.rows.len() as i128 {
            i += s;
            out.extend(pslice(&t.rows, Some(i), Some(i + k)));
            i += k;
        }
        with_rows(&t, out)
    });
    r.add(&["Table.ReverseRows"], 1, 1, |a| {
        let t = tbl(&a[0], "")?;
        with_rows(&t, t.rows.iter().rev().cloned().collect())
    });
    r.add(&["Table.Repeat"], 2, 2, |a| {
        let t = tbl(&a[0], "")?;
        let n = py_int("Table.Repeat", &a[1])?.max(0);
        if (t.rows.len() as i128).saturating_mul(n) > 10_000_000 {
            return Err(EvalErr::Unsupported);
        }
        with_rows(&t, (0..n).flat_map(|_| t.rows.iter().cloned()).collect())
    });
    r.add(&["Table.First"], 1, 2, |a| {
        let t = tbl(&a[0], "Table.First")?;
        match t.rows.first() {
            Some(row) => Ok(Value::Record(t.record(row))),
            None => force(&a[1]),
        }
    });
    r.add(&["Table.Last"], 1, 2, |a| {
        let t = tbl(&a[0], "Table.Last")?;
        match t.rows.last() {
            Some(row) => Ok(Value::Record(t.record(row))),
            None => force(&a[1]),
        }
    });
    r.add(&["Table.FirstValue"], 1, 2, |a| {
        let t = tbl(&a[0], "")?;
        match (t.rows.first(), t.columns.is_empty()) {
            (Some(row), false) => force(&row[0]),
            _ => force(&a[1]),
        }
    });
    r.add(&["Table.SingleRow"], 1, 1, |a| {
        let t = tbl(&a[0], "")?;
        if t.rows.len() != 1 {
            return merr(format!("Table.SingleRow: 行が1行ではありません（{}行）。", t.rows.len()));
        }
        Ok(Value::Record(t.record(&t.rows[0])))
    });
    r.add(&["Table.InsertRows"], 3, 3, |a| {
        let t = tbl(&a[0], "")?;
        let o = py_int("Table.InsertRows", &a[1])?;
        let mut new = Vec::new();
        for x in lst(&a[2])? {
            if t.columns.is_empty() {
                new.push(Vec::new()); // 列が無ければ、Python は要素を読まない（レコードでなくても誤りにならない）
                continue;
            }
            let rc = rec(&x, "")?;
            new.push(t.columns.iter().map(|c| rc.position(c).map(|i| rc.vals[i].clone()).unwrap_or(Value::Null)).collect::<Vec<_>>());
        }
        let mut out = pslice(&t.rows, None, Some(o));
        out.extend(new);
        out.extend(pslice(&t.rows, Some(o), None));
        with_rows(&t, out)
    });
    r.add(&["Table.RemoveRowsWithErrors"], 1, 2, |a| {
        let t = tbl(&a[0], "Table.RemoveRowsWithErrors")?;
        let idx = error_cols(&t, &a[1])?;
        let mut out = Vec::new();
        for row in &t.rows {
            if !row_has_error(row, &idx)? {
                out.push(row.clone());
            }
        }
        with_rows(&t, out)
    });
    r.add(&["Table.SelectRowsWithErrors"], 1, 2, |a| {
        let t = tbl(&a[0], "Table.SelectRowsWithErrors")?;
        let idx = error_cols(&t, &a[1])?;
        let mut out = Vec::new();
        for row in &t.rows {
            if row_has_error(row, &idx)? {
                out.push(row.clone());
            }
        }
        with_rows(&t, out)
    });
    r.add(&["Table.ReplaceErrorValues"], 2, 2, |a| {
        let t = tbl(&a[0], "Table.ReplaceErrorValues")?;
        let mut rows = t.rows.clone();
        for p in pairs(&a[1])? {
            let Some(first) = p.first() else { return super::library::py_err("Table.ReplaceErrorValues", "list index out of range") };
            let i = t.col(&name_text(first)?)?;
            for row in &mut rows {
                if is_error_cell(&row[i]) {
                    let Some(v) = p.get(1) else { return super::library::py_err("Table.ReplaceErrorValues", "list index out of range") };
                    row[i] = v.clone();
                }
            }
        }
        with_rows(&t, rows)
    });
    r.add(&["Table.ReplaceValue"], 5, 5, |a| {
        let t = tbl(&a[0], "Table.ReplaceValue")?;
        let rp = func(&a[3])?;
        let idx: Vec<usize> = names(&a[4])?.iter().map(|n| t.col(n)).collect::<R<_>>()?;
        let (old, new) = (force(&a[1])?, force(&a[2])?);
        let mut rows = Vec::new();
        for row in &t.rows {
            let rc = if matches!(old, Value::Function(_)) || matches!(new, Value::Function(_)) {
                Some(Value::Record(t.record(row)))
            } else {
                None
            };
            let o = if matches!(old, Value::Function(_)) { call(&old, vec![rc.clone().unwrap_or(Value::Null)])? } else { old.clone() };
            let n = if matches!(new, Value::Function(_)) { call(&new, vec![rc.clone().unwrap_or(Value::Null)])? } else { new.clone() };
            let mut out = row.clone();
            for &i in &idx {
                if is_error_cell(&out[i]) {
                    continue;
                }
                out[i] = cell(&rp, vec![force(&out[i])?, o.clone(), n.clone()])?;
            }
            rows.push(out);
        }
        with_rows(&t, rows)
    });
    for (name, down) in [("Table.FillDown", true), ("Table.FillUp", false)] {
        r.add(&[name], 2, 2, move |a| {
            let t = tbl(&a[0], "")?;
            let idx: Vec<usize> = names(&a[1])?.iter().map(|n| t.col(n)).collect::<R<_>>()?;
            let mut rows = t.rows.clone();
            let mut last: std::collections::HashMap<usize, Value> = idx.iter().map(|&i| (i, Value::Null)).collect();
            let order: Vec<usize> = if down { (0..rows.len()).collect() } else { (0..rows.len()).rev().collect() };
            for ri in order {
                for &i in &idx {
                    let v = rows[ri][i].clone();
                    if !is_error_cell(&v) && matches!(force(&v)?, Value::Null) {
                        rows[ri][i] = last[&i].clone();
                    } else {
                        last.insert(i, v);
                    }
                }
            }
            with_rows(&t, rows)
        });
    }
    r.add(&["Table.Sort"], 2, 2, |a| {
        let t = tbl(&a[0], "Table.Sort")?;
        with_rows(&t, sort_rows("Table.Sort", &t, &a[1])?)
    });
    r.add(&["Table.Distinct"], 1, 2, |a| {
        let t = tbl(&a[0], "Table.Distinct")?;
        with_rows(&t, distinct_rows(&t, &a[1])?)
    });
    r.add(&["Table.IsDistinct"], 1, 2, |a| {
        let t = tbl(&a[0], "")?;
        Ok(Value::Bool(distinct_rows(&t, &a[1])?.len() == t.rows.len()))
    });
    r.add(&["Table.MatchesAllRows"], 2, 2, |a| {
        let t = tbl(&a[0], "")?;
        for row in &t.rows {
            if !is_true(&call(&a[1], vec![Value::Record(t.record(row))])?)? {
                return Ok(Value::Bool(false));
            }
        }
        Ok(Value::Bool(true))
    });
    r.add(&["Table.MatchesAnyRows"], 2, 2, |a| {
        let t = tbl(&a[0], "")?;
        for row in &t.rows {
            if is_true(&call(&a[1], vec![Value::Record(t.record(row))])?)? {
                return Ok(Value::Bool(true));
            }
        }
        Ok(Value::Bool(false))
    });
    r.add(&["Table.FindText"], 2, 2, |a| {
        let t = tbl(&a[0], "")?;
        let Value::Text(s) = force(&a[1])? else { return Err(EvalErr::Unsupported) };
        let mut out = Vec::new();
        for row in &t.rows {
            let mut hit = false;
            for v in row {
                if is_error_cell(v) {
                    continue;
                }
                if matches!(force(v)?, Value::Text(x) if x.contains(&s)) {
                    hit = true;
                    break;
                }
            }
            if hit {
                out.push(row.clone());
            }
        }
        with_rows(&t, out)
    });
    for (name, order) in [("Table.Max", 1), ("Table.Min", 0)] {
        r.add(&[name], 2, 3, move |a| {
            let t = tbl(&a[0], "")?;
            if t.rows.is_empty() {
                return force(&a[2]);
            }
            let rows = sort_rows(name, &t, &Value::List(vec![a[1].clone(), Value::Int(order)]))?;
            Ok(Value::Record(t.record(&rows[0])))
        });
    }
    r.add(&["Table.Split"], 2, 2, |a| {
        let t = tbl(&a[0], "")?;
        let n = py_int("Table.Split", &a[1])?;
        if n == 0 {
            return super::library::py_err("Table.Split", "range() arg 3 must not be zero");
        }
        if n < 0 {
            return Ok(Value::List(Vec::new()));
        }
        let size = n.min(i128::from(u32::MAX)) as usize;
        let mut out = Vec::new();
        for chunk in t.rows.chunks(size) {
            out.push(with_rows(&t, chunk.to_vec())?);
        }
        Ok(Value::List(out))
    });
}

// ==== 見出し・転置・結合・展開・グループ化・ピボット =========================================

fn row_key(r: &[Value], idx: &[usize], ci: bool) -> R<String> {
    let mut k = String::new();
    for &i in idx {
        let part = key_with(&r[i], ci)?;
        k.push_str(&format!("{}:{part}", part.len()));
    }
    Ok(k)
}

/// `_join_ci`: 結合の比べ方（1 つか、キーごとのリスト）のどれかが IgnoreCase の関数なら、大文字小文字を無視する。
fn join_ci(v: &Value) -> R<bool> {
    match force(v)? {
        Value::List(items) => {
            let mut any = false;
            for x in &items {
                any |= ignore_case(x)?;
            }
            Ok(any)
        }
        other => ignore_case(&other),
    }
}

fn type_value() -> Option<MType> {
    Some(MType::new("table"))
}

/// Table.Combine の本体（`&` も使う）。
pub(super) fn combine(ts: &[Rc<MTable>], columns: Option<Vec<String>>) -> R<MTable> {
    let names: Vec<String> = match columns {
        Some(n) => n,
        None => {
            let mut out: Vec<String> = Vec::new();
            for x in ts {
                for c in &x.columns {
                    if !out.contains(c) {
                        out.push(c.clone());
                    }
                }
            }
            out
        }
    };
    let mut types = Vec::new();
    for c in &names {
        let got: Vec<Option<MType>> = ts.iter().filter_map(|x| x.index(c).map(|i| x.types[i].clone())).collect();
        let first = got.first().cloned().flatten();
        let same = first.as_ref().is_some_and(|f| {
            got.iter().all(|g| g.as_ref().is_some_and(|g| g.kind == f.kind && g.facet == f.facet)) && got.len() == ts.len()
        });
        types.push(if same { first } else { None });
    }
    let mut rows = Vec::new();
    for x in ts {
        let idx: Vec<Option<usize>> = names.iter().map(|c| x.index(c)).collect();
        for r in &x.rows {
            rows.push(idx.iter().map(|i| i.map(|i| r[i].clone()).unwrap_or(Value::Null)).collect());
        }
    }
    MTable::new(names, rows, Some(types))
}

fn expand_names(spec: &Value, new_names: &Value) -> R<(Vec<String>, Vec<String>)> {
    let ns = names(spec)?;
    let new = if matches!(force(new_names)?, Value::Null) { ns.clone() } else { names(new_names)? };
    if new.len() != ns.len() {
        return merr("展開する列の名前と、新しい名前の数が合いません。");
    }
    Ok((ns, new))
}

fn nulls(n: usize) -> Vec<Value> {
    vec![Value::Null; n]
}

fn unpivot(t: &MTable, piv: &[usize], attr: &Value, value: &Value) -> R<Value> {
    let (attr, value) = (text_of(attr)?, text_of(value)?);
    let keep: Vec<usize> = (0..t.columns.len()).filter(|i| !piv.contains(i)).collect();
    let mut rows = Vec::new();
    for r in &t.rows {
        let base: Vec<Value> = keep.iter().map(|&i| r[i].clone()).collect();
        for &i in piv {
            let v = &r[i];
            if !is_error_cell(v) && matches!(force(v)?, Value::Null) {
                continue; // 値が null のセルは出さない
            }
            let mut row = base.clone();
            row.push(Value::Text(t.columns[i].clone()));
            row.push(v.clone());
            rows.push(row);
        }
    }
    let mut cols: Vec<String> = keep.iter().map(|&i| t.columns[i].clone()).collect();
    cols.push(attr);
    cols.push(value);
    let mut types: Vec<Option<MType>> = keep.iter().map(|&i| t.types[i].clone()).collect();
    types.push(Some(MType::new("text")));
    types.push(None);
    new_table(cols, rows, types)
}

/// Table.PromoteHeaders の本体（1 行目を列名にする。Excel.Workbook の見出しの行も同じ）。行が無ければそのまま。
pub(super) fn promote_headers(t: &MTable, all_scalars: bool, cult: &Value) -> R<MTable> {
    if t.rows.is_empty() {
        return Ok(t.clone());
    }
    let mut ns: Vec<String> = Vec::new();
    for (i, v) in t.rows[0].iter().enumerate() {
        let v = if is_error_cell(v) { Value::Null } else { force(v)? };
        let n = match &v {
            Value::Text(s) if !s.is_empty() => s.clone(),
            Value::Null | Value::Text(_) | Value::List(_) | Value::Record(_) | Value::Table(_) => format!("Column{}", i + 1),
            _ if all_scalars => super::datefmt::to_text(&v, cult)?.unwrap_or_default(),
            _ => format!("Column{}", i + 1),
        };
        let (base, mut k) = (n.clone(), 0);
        let mut n = n;
        while ns.contains(&n) {
            k += 1;
            n = format!("{base}_{k}");
        }
        ns.push(n);
    }
    let len = ns.len();
    MTable::new(ns, t.rows[1..].to_vec(), Some(vec![None; len]))
}

fn register_shape(r: &mut Reg) {
    r.add(&["Table.PromoteHeaders"], 1, 2, |a| {
        let t = tbl(&a[0], "Table.PromoteHeaders")?;
        if t.rows.is_empty() {
            return Ok(Value::Table(t));
        }
        let (mut all_scalars, mut cult) = (false, Value::Null);
        if let Value::Record(o) = force(&a[1])? {
            if let Some(i) = o.position("PromoteAllScalars") {
                all_scalars = match force(&o.vals[i])? {
                    Value::Null | Value::Bool(false) | Value::Int(0) => false,
                    Value::Bool(true) | Value::Int(_) => true,
                    Value::Text(s) => !s.is_empty(),
                    _ => return Err(EvalErr::Unsupported),
                };
            }
            if let Some(i) = o.position("Culture") {
                cult = force(&o.vals[i])?;
            }
        }
        Ok(Value::Table(Rc::new(promote_headers(&t, all_scalars, &cult)?)))
    });
    r.add(&["Table.DemoteHeaders"], 1, 1, |a| {
        let t = tbl(&a[0], "Table.DemoteHeaders")?;
        let mut rows = vec![t.columns.iter().cloned().map(Value::Text).collect::<Vec<_>>()];
        rows.extend(t.rows.iter().cloned());
        new_table(generic_names(t.columns.len()), rows, Vec::new())
    });
    r.add(&["Table.Transpose"], 1, 2, |a| {
        let t = tbl(&a[0], "Table.Transpose")?;
        let n = t.rows.len();
        let ns = if matches!(force(&a[1])?, Value::Null) { generic_names(n) } else { column_spec(&a[1])?.0 };
        let rows = (0..t.columns.len()).map(|c| (0..n).map(|r| t.rows[r][c].clone()).collect()).collect();
        new_table(ns, rows, Vec::new())
    });
    r.add(&["Table.Combine"], 1, 2, |a| {
        let mut ts = Vec::new();
        for x in lst_named(&a[0], "Table.Combine")? {
            ts.push(tbl(&x, "Table.Combine")?);
        }
        let cols = if matches!(force(&a[1])?, Value::Null) { None } else { Some(column_spec(&a[1])?.0) };
        Ok(Value::Table(Rc::new(combine(&ts, cols)?)))
    });
    r.add(&["Table.ExpandTableColumn"], 3, 4, |a| {
        let t = tbl(&a[0], "Table.ExpandTableColumn")?;
        let i = t.col(&text_of(&a[1])?)?;
        let (ns, new) = expand_names(&a[2], &a[3])?;
        if let Some(c) = new.iter().find(|n| t.index(n).is_some() && **n != t.columns[i]) {
            return merr(format!("展開した列の名前「{c}」が、もとの列と重なっています。"));
        }
        let mut rows = Vec::new();
        let mut types: Option<Vec<Option<MType>>> = None;
        for r in &t.rows {
            let (head, tail) = (&r[..i], &r[i + 1..]);
            let plain = |mid: Vec<Value>| -> Vec<Value> { head.iter().cloned().chain(mid).chain(tail.iter().cloned()).collect() };
            match force(&r[i])? {
                Value::Null => rows.push(plain(nulls(ns.len()))),
                Value::Table(v) => {
                    let idx: Vec<Option<usize>> = ns.iter().map(|n| v.index(n)).collect();
                    if types.is_none() {
                        types = Some(idx.iter().map(|j| j.and_then(|j| v.types[j].clone())).collect());
                    }
                    if v.rows.is_empty() {
                        rows.push(plain(nulls(ns.len())));
                    }
                    for nr in &v.rows {
                        rows.push(plain(idx.iter().map(|j| j.map(|j| nr[j].clone()).unwrap_or(Value::Null)).collect()));
                    }
                }
                other => return merr(format!("列「{}」の中身がテーブルではありません（{}）。", t.columns[i], type_name(&other))),
            }
        }
        let mut cols: Vec<String> = t.columns[..i].to_vec();
        cols.extend(new.iter().cloned());
        cols.extend(t.columns[i + 1..].iter().cloned());
        let mut ty: Vec<Option<MType>> = t.types[..i].to_vec();
        ty.extend(types.unwrap_or_else(|| vec![None; new.len()]));
        ty.extend(t.types[i + 1..].iter().cloned());
        new_table(cols, rows, ty)
    });
    r.add(&["Table.ExpandRecordColumn"], 3, 4, |a| {
        let t = tbl(&a[0], "Table.ExpandRecordColumn")?;
        let i = t.col(&text_of(&a[1])?)?;
        let (ns, new) = expand_names(&a[2], &a[3])?;
        let mut rows = Vec::new();
        for r in &t.rows {
            let cells: Vec<Value> = match force(&r[i])? {
                Value::Null => nulls(ns.len()),
                Value::Record(v) => ns.iter().map(|n| v.position(n).map(|p| v.vals[p].clone()).unwrap_or(Value::Null)).collect(),
                other => return merr(format!("列「{}」の中身がレコードではありません（{}）。", t.columns[i], type_name(&other))),
            };
            rows.push(r[..i].iter().cloned().chain(cells).chain(r[i + 1..].iter().cloned()).collect());
        }
        let mut cols: Vec<String> = t.columns[..i].to_vec();
        cols.extend(new.iter().cloned());
        cols.extend(t.columns[i + 1..].iter().cloned());
        let mut ty: Vec<Option<MType>> = t.types[..i].to_vec();
        ty.extend(std::iter::repeat_n(None, new.len()));
        ty.extend(t.types[i + 1..].iter().cloned());
        new_table(cols, rows, ty)
    });
    r.add(&["Table.ExpandListColumn"], 2, 2, |a| {
        let t = tbl(&a[0], "Table.ExpandListColumn")?;
        let i = t.col(&text_of(&a[1])?)?;
        let mut rows = Vec::new();
        for r in &t.rows {
            let mk =
                |x: Value| -> Vec<Value> { r[..i].iter().cloned().chain(std::iter::once(x)).chain(r[i + 1..].iter().cloned()).collect() };
            match force(&r[i])? {
                Value::Null => rows.push(mk(Value::Null)),
                Value::List(v) if v.is_empty() => rows.push(mk(Value::Null)),
                Value::List(v) => rows.extend(v.into_iter().map(mk)),
                other => return merr(format!("列「{}」の中身がリストではありません（{}）。", t.columns[i], type_name(&other))),
            }
        }
        let mut ty = t.types[..i].to_vec();
        ty.push(None);
        ty.extend(t.types[i + 1..].iter().cloned());
        new_table(t.columns.clone(), rows, ty)
    });
    r.add(&["Table.AggregateTableColumn"], 3, 3, |a| {
        let t = tbl(&a[0], "")?;
        let i = t.col(&text_of(&a[1])?)?;
        let mut specs: Vec<Vec<Value>> = Vec::new();
        for s in lst(&a[2])? {
            specs.push(lst(&s)?.iter().map(force).collect::<R<_>>()?);
        }
        let mut rows = Vec::new();
        for r in &t.rows {
            let v = force(&r[i])?;
            let mut cells = Vec::new();
            for s in &specs {
                let (Some(col), Some(f)) = (s.first(), s.get(1)) else {
                    return super::library::py_err("Table.AggregateTableColumn", "list index out of range");
                };
                let vals = if matches!(v, Value::Null) {
                    Vec::new()
                } else {
                    let tv = tbl(&v, "Table.Column")?;
                    let c = tv.col(&text_of(col)?)?;
                    tv.rows.iter().map(|r| r[c].clone()).collect()
                };
                cells.push(cell(f, vec![Value::List(vals)])?);
            }
            rows.push(r[..i].iter().cloned().chain(cells).chain(r[i + 1..].iter().cloned()).collect());
        }
        let mut cols: Vec<String> = t.columns[..i].to_vec();
        for s in &specs {
            let Some(n) = s.get(2) else { return super::library::py_err("Table.AggregateTableColumn", "list index out of range") };
            cols.push(text_of(n)?);
        }
        cols.extend(t.columns[i + 1..].iter().cloned());
        new_table(cols, rows, Vec::new())
    });
    r.add(&["Table.NestedJoin"], 5, 7, |a| {
        let (ta, tb) = (tbl(&a[0], "Table.NestedJoin")?, tbl(&a[2], "Table.NestedJoin")?);
        let (k1, k2) = (names(&a[1])?, names(&a[3])?);
        if k1.len() != k2.len() {
            return merr("Table.NestedJoin: キーの列の数が左右で違います。");
        }
        let kind = match force(&a[5])? {
            Value::Null => 1,
            k => py_int("Table.NestedJoin", &k)?,
        };
        let ci = join_ci(&a[6])?;
        let ia: Vec<usize> = k1.iter().map(|k| ta.col(k)).collect::<R<_>>()?;
        let ib: Vec<usize> = k2.iter().map(|k| tb.col(k)).collect::<R<_>>()?;
        let mut index: std::collections::HashMap<String, Vec<usize>> = std::collections::HashMap::new();
        for (n, r) in tb.rows.iter().enumerate() {
            index.entry(row_key(r, &ib, ci)?).or_default().push(n);
        }
        let name = text_of(&a[4])?;
        if ta.index(&name).is_some() {
            return merr(format!("列「{name}」はもうあります。"));
        }
        let sub = |hits: &[usize]| {
            Value::Table(Rc::new(MTable {
                columns: tb.columns.clone(),
                rows: hits.iter().map(|&h| tb.rows[h].clone()).collect(),
                types: tb.types.clone(),
            }))
        };
        let mut used = std::collections::HashSet::new();
        let mut rows: Vec<Vec<Value>> = Vec::new();
        for r in &ta.rows {
            let hits = index.get(&row_key(r, &ia, ci)?).cloned().unwrap_or_default();
            used.extend(hits.iter().copied());
            if (kind == 0 && hits.is_empty()) || (kind == 4 && !hits.is_empty()) || kind == 2 || kind == 5 {
                continue;
            }
            let mut row = r.clone();
            row.push(sub(&hits));
            rows.push(row);
        }
        if matches!(kind, 2 | 3 | 5) {
            if kind == 2 {
                rows = Vec::new();
                for r in &ta.rows {
                    let hits = index.get(&row_key(r, &ia, ci)?).cloned().unwrap_or_default();
                    if !hits.is_empty() {
                        let mut row = r.clone();
                        row.push(sub(&hits));
                        rows.push(row);
                    }
                }
            }
            for (n, r) in tb.rows.iter().enumerate() {
                if !used.contains(&n) {
                    let mut row = nulls(ta.columns.len());
                    row.push(Value::Table(Rc::new(MTable { columns: tb.columns.clone(), rows: vec![r.clone()], types: tb.types.clone() })));
                    rows.push(row);
                }
            }
        }
        let mut cols = ta.columns.clone();
        cols.push(name);
        let mut ty = ta.types.clone();
        ty.push(type_value());
        new_table(cols, rows, ty)
    });
    r.add(&["Table.Join"], 4, 7, |a| {
        let (ta, tb) = (tbl(&a[0], "Table.Join")?, tbl(&a[2], "Table.Join")?);
        let (k1, k2) = (names(&a[1])?, names(&a[3])?);
        if let Some(c) = tb.columns.iter().find(|c| ta.index(c).is_some()) {
            return merr(format!(
                "Table.Join: 左右のテーブルに同じ名前の列「{c}」があります（先に名前を変えるか、NestedJoin を使ってください）。"
            ));
        }
        let kind = match force(&a[4])? {
            Value::Null => 0,
            k => py_int("Table.Join", &k)?,
        };
        let ci = join_ci(&a[6])?;
        let ia: Vec<usize> = k1.iter().map(|k| ta.col(k)).collect::<R<_>>()?;
        let ib: Vec<usize> = k2.iter().map(|k| tb.col(k)).collect::<R<_>>()?;
        let mut index: std::collections::HashMap<String, Vec<usize>> = std::collections::HashMap::new();
        for (n, r) in tb.rows.iter().enumerate() {
            index.entry(row_key(r, &ib, ci)?).or_default().push(n);
        }
        let mut used = std::collections::HashSet::new();
        let mut rows: Vec<Vec<Value>> = Vec::new();
        for r in &ta.rows {
            let hits = index.get(&row_key(r, &ia, ci)?).cloned().unwrap_or_default();
            used.extend(hits.iter().copied());
            if !hits.is_empty() {
                if matches!(kind, 4 | 5) {
                    continue;
                }
                for h in hits {
                    rows.push(r.iter().cloned().chain(tb.rows[h].iter().cloned()).collect());
                }
            } else if matches!(kind, 1 | 3 | 4) {
                rows.push(r.iter().cloned().chain(nulls(tb.columns.len())).collect());
            }
        }
        if matches!(kind, 2 | 3 | 5) {
            for (n, r) in tb.rows.iter().enumerate() {
                if !used.contains(&n) {
                    rows.push(nulls(ta.columns.len()).into_iter().chain(r.iter().cloned()).collect());
                }
            }
        }
        if kind == 5 {
            rows.retain(|r| r[..ta.columns.len()].iter().all(|x| matches!(x, Value::Null)));
        }
        let cols = ta.columns.iter().chain(&tb.columns).cloned().collect();
        let ty = ta.types.iter().chain(&tb.types).cloned().collect();
        new_table(cols, rows, ty)
    });
    r.add(&["Table.Group"], 3, 5, |a| {
        let t = tbl(&a[0], "Table.Group")?;
        let kn = names(&a[1])?;
        let kidx: Vec<usize> = kn.iter().map(|k| t.col(k)).collect::<R<_>>()?;
        let mut aggs = match force(&a[2])? {
            Value::List(x) => x,
            _ => return Err(EvalErr::Unsupported),
        };
        if let Some(first) = aggs.first() {
            if !matches!(force(first)?, Value::List(_)) {
                aggs = vec![Value::List(aggs.clone())];
            }
        }
        let mut specs: Vec<Vec<Value>> = Vec::new();
        for s in &aggs {
            specs.push(lst(s)?.iter().map(force).collect::<R<_>>()?);
        }
        let ci = ignore_case(&a[4])?; // Table.Group は、リストの比べ方は使わない（_ignore_case(list) は偽）
        let local = matches!(force(&a[3])?, Value::Int(0) | Value::Bool(false)) || matches!(force(&a[3])?, Value::Float(f) if f == 0.0);
        let mut order: Vec<(String, Vec<Vec<Value>>)> = Vec::new();
        let mut at: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
        for r in &t.rows {
            let k = row_key(r, &kidx, ci)?;
            if local {
                match order.last_mut() {
                    Some(last) if last.0 == k => last.1.push(r.clone()),
                    _ => order.push((k, vec![r.clone()])),
                }
            } else {
                match at.get(&k) {
                    Some(&i) => order[i].1.push(r.clone()),
                    None => {
                        at.insert(k.clone(), order.len());
                        order.push((k, vec![r.clone()]));
                    }
                }
            }
        }
        let mut rows = Vec::new();
        for (_, members) in &order {
            let sub = Value::Table(Rc::new(MTable { columns: t.columns.clone(), rows: members.clone(), types: t.types.clone() }));
            let mut row: Vec<Value> = kidx.iter().map(|&i| members[0][i].clone()).collect();
            for s in &specs {
                let Some(f) = s.get(1) else { return super::library::py_err("Table.Group", "list index out of range") };
                row.push(cell(f, vec![sub.clone()])?);
            }
            rows.push(row);
        }
        let mut cols = kn.clone();
        let mut ty: Vec<Option<MType>> = kidx.iter().map(|&i| t.types[i].clone()).collect();
        for s in &specs {
            let Some(n) = s.first() else { return super::library::py_err("Table.Group", "list index out of range") };
            cols.push(text_of(n)?);
            ty.push(match s.get(2) {
                None | Some(Value::Null) => None,
                Some(Value::Type(x)) => Some(x.clone()),
                _ => return Err(EvalErr::Unsupported),
            });
        }
        new_table(cols, rows, ty)
    });
    for (name, other) in [("Table.Unpivot", false), ("Table.UnpivotOtherColumns", true)] {
        r.add(&[name], 4, 4, move |a| {
            let t = tbl(&a[0], name)?;
            let ns = names(&a[1])?;
            let mut uniq: Vec<String> = Vec::new();
            for n in ns {
                if !uniq.contains(&n) {
                    uniq.push(n);
                }
            }
            let missing_cols: Vec<&String> = uniq.iter().filter(|c| t.index(c).is_none()).collect();
            if missing_cols.len() > 1 {
                return Err(EvalErr::Unsupported); // Python は集合の順で最初の誤りを返す（順が決まらない）
            }
            if let Some(c) = missing_cols.first() {
                return t.col(c).map(|_| Value::Null);
            }
            let piv: Vec<usize> = (0..t.columns.len()).filter(|&i| uniq.contains(&t.columns[i]) != other).collect();
            unpivot(&t, &piv, &force(&a[2])?, &force(&a[3])?)
        });
    }
    r.add(&["Table.Pivot"], 4, 5, |a| {
        let t = tbl(&a[0], "Table.Pivot")?;
        let ai = t.col(&text_of(&a[2])?)?;
        let vi = t.col(&text_of(&a[3])?)?;
        let pv: Vec<Value> = lst(&a[1])?.iter().map(force).collect::<R<_>>()?;
        let mut ns = Vec::new();
        for x in &pv {
            ns.push(match x {
                Value::Null => String::new(),
                Value::Text(s) => s.clone(),
                _ => return Err(EvalErr::Unsupported), // 文化圏の書式で文字にする
            });
        }
        let mut pos: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
        for (n, x) in pv.iter().enumerate() {
            pos.insert(key(x)?, n);
        }
        let others: Vec<usize> = (0..t.columns.len()).filter(|&i| i != ai && i != vi).collect();
        let mut order: Vec<(Vec<Value>, Vec<Vec<Value>>)> = Vec::new();
        let mut at: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
        for r in &t.rows {
            let k = row_key(r, &others, false)?;
            let gi = match at.get(&k) {
                Some(&i) => i,
                None => {
                    at.insert(k, order.len());
                    order.push((r.clone(), vec![Vec::new(); pv.len()]));
                    order.len() - 1
                }
            };
            if let Some(&p) = pos.get(&key(&r[ai])?) {
                order[gi].1[p].push(r[vi].clone());
            }
        }
        let f = force(&a[4])?;
        let mut rows = Vec::new();
        for (first, cells) in &order {
            let mut row: Vec<Value> = others.iter().map(|&i| first[i].clone()).collect();
            for vals in cells {
                if !matches!(f, Value::Null) {
                    row.push(cell(&f, vec![Value::List(vals.clone())])?);
                } else if vals.len() > 1 {
                    row.push(Value::ErrorCell(MErr::new("列の値が多すぎます（集計の関数を指定してください）。").mark_origin()));
                } else {
                    row.push(vals.first().cloned().unwrap_or(Value::Null));
                }
            }
            rows.push(row);
        }
        let mut cols: Vec<String> = others.iter().map(|&i| t.columns[i].clone()).collect();
        cols.extend(ns.iter().cloned());
        let mut ty: Vec<Option<MType>> = others.iter().map(|&i| t.types[i].clone()).collect();
        ty.extend(std::iter::repeat_n(None, ns.len()));
        new_table(cols, rows, ty)
    });
}
