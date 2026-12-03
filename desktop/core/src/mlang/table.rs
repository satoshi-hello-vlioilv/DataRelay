//! M の標準の関数のうち、テーブル（Table.*。lib/navi_mlib.py の「テーブル」の節）の、Rust へ移した物（段 6 の第 6 回）。
//!
//! 第 1 回は、テーブルを作る・形を知る・取り出す物。セルの値は求めずにそのまま持ち回る（誤りのセルも持てる）。
//! 列の型（MType）は持ち回るだけで、ここでは変えない。Python の例外の文が同じにできない入力は Unsupported（Python へ回す）。

use super::eval::call;
use super::library::{py_int, Reg};
use super::ops::type_name;
use super::parse::MType;
use super::record::{missing, name_text, names, pairs, rec};
use super::value::{force, merr, EvalErr, MErr, MTable, Value, R};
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
    register_columns(r);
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
