//! M の標準の定数（Order.Ascending など）と、関数を作る関数（Splitter・Combiner・Comparer・Replacer）と、それを使うテーブルの関数
//! （Table.FromList・ToList）の、Rust へ移した物（段 6 の第 7 回）。lib/navi_mlib.py の「定数」「比べ方」「分割・結合・置換の関数を作る関数」の節。
//!
//! 作る関数は、Python と同じく名前が Splitter・Combiner（誤りの文の頭）で、引数は 1 つ。Text.From が要る文字への変換は、
//! 文・真偽・数・日付・期間・null（文化圏の書式は datefmt・numfmt）。大文字小文字を無視する比べ方は casefold（表は gen_casefold.py の生成物）で畳んでから比べる。

use super::datefmt::py_truthy;
use super::eval::call;
use super::library::{native_fn, py_err, py_int, Reg};
use super::ops::{compare, equal, truthy, type_name};
use super::text::{char_set, pslice};
use super::value::{force, merr, EvalErr, MTable, Value, R};
use crate::casefold::casefold;
use crate::pychar;
use std::rc::Rc;

fn lst(v: &Value) -> R<Vec<Value>> {
    match force(v)? {
        Value::List(items) => Ok(items),
        other => merr(format!("この関数 にはリストを渡します（{} が渡されました）。", type_name(&other))),
    }
}

/// C.to_text（数の書式はまだ。数は Unsupported）。null は null。
fn to_text(v: &Value) -> R<Option<String>> {
    super::datefmt::to_text(&force(v)?, &Value::Null)
}

/// 区切りなどの文字の引数（null は偽の値＝空と同じ扱い。ほかの文でない値は Unsupported）。
fn delim(v: &Value) -> R<String> {
    match force(v)? {
        Value::Text(s) => Ok(s),
        Value::Null => Ok(String::new()),
        _ => Err(EvalErr::Unsupported),
    }
}

fn texts(v: Vec<String>) -> Value {
    Value::List(v.into_iter().map(Value::Text).collect())
}

fn null_list() -> Value {
    Value::List(vec![Value::Null])
}

/// _split_csv: 引用符（"）の中の区切りでは切らない。
fn split_csv(t: &str, d: &str) -> Vec<String> {
    let cs: Vec<char> = t.chars().collect();
    let dc: Vec<char> = d.chars().collect();
    let (mut out, mut cur, mut q, mut i) = (Vec::new(), String::new(), false, 0);
    while i < cs.len() {
        let ch = cs[i];
        if q {
            if ch == '"' {
                if i + 1 < cs.len() && cs[i + 1] == '"' {
                    cur.push('"');
                    i += 1;
                } else {
                    q = false;
                }
            } else {
                cur.push(ch);
            }
        } else if ch == '"' && cur.is_empty() {
            q = true;
        } else if !dc.is_empty() && cs[i..].starts_with(&dc) {
            out.push(std::mem::take(&mut cur));
            i += dc.len();
            continue;
        } else {
            cur.push(ch);
        }
        i += 1;
    }
    out.push(cur);
    out
}

/// 数の定数（Order・JoinKind など）。navi_mlib の const の並び。
fn constants() -> Vec<(String, Value)> {
    let groups: [(&str, &[&str]); 16] = [
        ("Order", &["Ascending", "Descending"]),
        ("JoinKind", &["Inner", "LeftOuter", "RightOuter", "FullOuter", "LeftAnti", "RightAnti"]),
        ("JoinAlgorithm", &["Dynamic", "PairwiseHash", "SortMerge", "LeftHash", "RightHash", "LeftIndex", "RightIndex"]),
        ("JoinSide", &["Left", "Right"]),
        ("MissingField", &["Error", "Ignore", "UseNull"]),
        ("QuoteStyle", &["None", "Csv"]),
        ("CsvStyle", &["QuoteAfterDelimiter", "QuoteAlways"]),
        ("ExtraValues", &["List", "Error", "Ignore"]),
        ("GroupKind", &["Local", "Global"]),
        ("Occurrence", &["First", "Last", "All"]),
        ("RoundingMode", &["Up", "Down", "AwayFromZero", "TowardZero", "ToEven"]),
        ("Day", &["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"]),
        ("RelativePosition", &["FromStart", "FromEnd"]),
        ("Precision", &["Double", "Decimal"]),
        ("TraceLevel", &["Critical", "Error", "Warning", "Information", "Verbose"]),
        ("PercentileMode", &["ExcelInclusive", "ExcelExclusive", "SqlDisc", "SqlCont"]),
    ];
    let mut out = Vec::new();
    for (ns, items) in groups {
        for (i, n) in items.iter().enumerate() {
            out.push((format!("{ns}.{n}"), Value::Int(i as i128)));
        }
    }
    for (n, v) in [
        ("Utf8", 65001),
        ("Utf16", 1200),
        ("Unicode", 1200),
        ("BigEndianUnicode", 1201),
        ("Ascii", 20127),
        ("Windows", 1252),
        ("Utf32", 12000),
    ] {
        out.push((format!("TextEncoding.{n}"), Value::Int(v)));
    }
    out.push(("Culture.Current".into(), Value::Text("ja-JP".into())));
    // Int64.Type などの名前の型（Python の named_types()。式の中でも型の中でも同じ物）
    for n in NAMED_TYPES {
        if let Some(t) = super::parse::named_type(n) {
            out.push(((*n).to_string(), Value::Type(t)));
        }
    }
    out
}

/// Python の `_NAMED_TYPES` の名前（navi_m.py。登録順）。
const NAMED_TYPES: [&str; 31] = [
    "Int64.Type",
    "Int32.Type",
    "Int16.Type",
    "Int8.Type",
    "Byte.Type",
    "Currency.Type",
    "Percentage.Type",
    "Decimal.Type",
    "Double.Type",
    "Single.Type",
    "Number.Type",
    "Text.Type",
    "Date.Type",
    "DateTime.Type",
    "DateTimeZone.Type",
    "Time.Type",
    "Duration.Type",
    "Logical.Type",
    "Binary.Type",
    "List.Type",
    "Record.Type",
    "Table.Type",
    "Function.Type",
    "Type.Type",
    "Any.Type",
    "Null.Type",
    "None.Type",
    "Character.Type",
    "Guid.Type",
    "Uri.Type",
    "Password.Type",
];

/// 比べ方の関数: ci が真なら、文どうしは casefold で畳んでから比べる。0（同じ）・-1・1。
fn comparer(name: &str, ci: bool) -> Value {
    native_fn(name, 2, 2, move |a| {
        let (x, y) = (force(&a[0])?, force(&a[1])?);
        let (x, y) = match (&x, &y) {
            (Value::Text(p), Value::Text(q)) if ci => (Value::Text(casefold(p)), Value::Text(casefold(q))),
            _ => (x, y),
        };
        Ok(Value::Int(if equal(&x, &y)? { 0 } else { i128::from(compare(&x, &y)?.unwrap_or(0)) }))
    })
}

fn splitter(f: impl Fn(&str) -> R<Value> + 'static) -> Value {
    native_fn("Splitter", 1, 1, move |a| match to_text(&a[0])? {
        None => Ok(null_list()),
        Some(t) => f(&t),
    })
}

/// 結合の関数（リストの要素は、使うぶんだけ文にする。Python は generator で遅延して変換する）。
fn combiner_raw(f: impl Fn(Vec<Value>) -> R<Value> + 'static) -> Value {
    native_fn("Combiner", 1, 1, move |a| f(lst(&a[0])?))
}

fn combiner(f: impl Fn(Vec<String>) -> R<Value> + 'static) -> Value {
    combiner_raw(move |items| {
        let mut vals = Vec::new();
        for x in &items {
            vals.push(to_text(x)?.unwrap_or_default());
        }
        f(vals)
    })
}

fn int_list(v: &Value, fname: &str) -> R<Vec<i128>> {
    lst(v)?.iter().map(|x| py_int(fname, &force(x)?)).collect()
}

/// 既定の区切り「,」の分割・結合（Table.FromList・ToList が使う）。
fn comma_splitter() -> Value {
    splitter(|t| Ok(texts(t.split(',').map(String::from).collect())))
}

fn comma_combiner() -> Value {
    combiner(|v| Ok(Value::Text(v.join(","))))
}

pub(super) fn register(r: &mut Reg) {
    r.0.extend(constants());
    // ---- 比べ方（Python の _comparer(name, ci)）----
    r.0.push(("Comparer.Ordinal".into(), comparer("Comparer.Ordinal", false)));
    r.0.push(("Comparer.OrdinalIgnoreCase".into(), comparer("Comparer.OrdinalIgnoreCase", true)));
    r.add(&["Comparer.FromCulture"], 1, 2, |a| {
        let ci = py_truthy(&force(&a[1])?)?;
        Ok(comparer(if ci { "Comparer.FromCulture.IgnoreCase" } else { "Comparer.FromCulture" }, ci))
    });
    r.add(&["Comparer.Equals"], 3, 3, |a| {
        let r = call(&a[0], vec![a[1].clone(), a[2].clone()])?;
        Ok(Value::Bool(matches!(force(&r)?, Value::Int(0)) || matches!(force(&r)?, Value::Float(f) if f == 0.0)))
    });
    // ---- 分割 ----
    r.add(&["Splitter.SplitTextByDelimiter"], 1, 3, |a| {
        let d = delim(&a[0])?;
        let csv = matches!(force(&a[1])?, Value::Int(1)) || matches!(force(&a[1])?, Value::Float(f) if f == 1.0);
        Ok(splitter(move |t| {
            Ok(texts(if csv {
                split_csv(t, &d)
            } else if d.is_empty() {
                vec![t.to_string()]
            } else {
                t.split(d.as_str()).map(String::from).collect()
            }))
        }))
    });
    r.add(&["Splitter.SplitTextByEachDelimiter"], 1, 3, |a| {
        let mut ds = Vec::new();
        for x in lst(&a[0])? {
            ds.push(delim(&x)?);
        }
        let from_end = !matches!(force(&a[2])?, Value::Null | Value::Bool(false) | Value::Int(0));
        Ok(splitter(move |t| {
            let mut t = t.to_string();
            let mut out: Vec<String> = Vec::new();
            if from_end {
                for d in &ds {
                    let Some(i) = t.rfind(d.as_str()) else { break };
                    out.insert(0, t[i + d.len()..].to_string());
                    t.truncate(i);
                }
                out.insert(0, t);
                return Ok(texts(out));
            }
            for d in &ds {
                let Some(i) = t.find(d.as_str()) else { break };
                out.push(t[..i].to_string());
                t = t[i + d.len()..].to_string();
            }
            out.push(t);
            Ok(texts(out))
        }))
    });
    r.add(&["Splitter.SplitTextByAnyDelimiter"], 1, 3, |a| {
        let mut ds: Vec<Vec<char>> = Vec::new();
        for x in lst(&a[0])? {
            ds.push(delim(&x)?.chars().collect());
        }
        if !ds.is_empty() && ds.iter().all(Vec::is_empty) {
            return Err(EvalErr::Unsupported); // 空の正規表現は文字の間ごとに切る
        }
        ds.sort_by_key(|d| std::cmp::Reverse(d.len()));
        ds.retain(|d| !d.is_empty());
        Ok(splitter(move |t| {
            let cs: Vec<char> = t.chars().collect();
            let (mut out, mut start, mut i) = (Vec::new(), 0, 0);
            while i < cs.len() {
                if let Some(d) = ds.iter().find(|d| cs[i..].starts_with(d)) {
                    out.push(cs[start..i].iter().collect::<String>());
                    i += d.len();
                    start = i;
                } else {
                    i += 1;
                }
            }
            out.push(cs[start..].iter().collect::<String>());
            Ok(texts(out))
        }))
    });
    r.add(&["Splitter.SplitTextByPositions"], 1, 2, |a| {
        let pos = int_list(&a[0], "Splitter.SplitTextByPositions")?;
        Ok(splitter(move |t| {
            let cs: Vec<char> = t.chars().collect();
            let len = cs.len() as i128;
            let mut cuts = pos.clone();
            cuts.push(len);
            Ok(Value::List(
                (0..pos.len())
                    .map(|i| {
                        if cuts[i] <= len {
                            Value::Text(pslice(&cs, Some(cuts[i]), Some(cuts[i + 1])).into_iter().collect())
                        } else {
                            Value::Null
                        }
                    })
                    .collect(),
            ))
        }))
    });
    r.add(&["Splitter.SplitTextByLengths"], 1, 2, |a| {
        let lens = int_list(&a[0], "Splitter.SplitTextByLengths")?;
        Ok(splitter(move |t| {
            let cs: Vec<char> = t.chars().collect();
            let (mut out, mut i) = (Vec::new(), 0i128);
            for &n in &lens {
                out.push(if i < cs.len() as i128 {
                    Value::Text(pslice(&cs, Some(i), Some(i + n)).into_iter().collect())
                } else {
                    Value::Null
                });
                i += n;
            }
            Ok(Value::List(out))
        }))
    });
    r.add(&["Splitter.SplitTextByRepeatedLengths"], 1, 2, |a| {
        let n = py_int("Splitter.SplitTextByRepeatedLengths", &a[0])?;
        Ok(splitter(move |t| {
            if n == 0 {
                return py_err("Splitter", "range() arg 3 must not be zero");
            }
            let cs: Vec<char> = t.chars().collect();
            let parts: Vec<String> =
                if n < 0 { Vec::new() } else { cs.chunks(n.min(i128::from(u32::MAX)) as usize).map(|c| c.iter().collect()).collect() };
            Ok(texts(if parts.is_empty() { vec![String::new()] } else { parts }))
        }))
    });
    r.add(&["Splitter.SplitByNothing"], 0, 0, |_| Ok(native_fn("Splitter", 1, 1, |a| Ok(Value::List(vec![force(&a[0])?])))));
    r.add(&["Splitter.SplitTextByCharacterTransition"], 2, 2, |a| {
        enum Test {
            Func(Value),
            Set(std::collections::BTreeSet<char>),
        }
        let test = |v: &Value| -> R<Test> {
            Ok(match force(v)? {
                f @ Value::Function(_) => Test::Func(f),
                other => Test::Set(char_set(&other)?),
            })
        };
        let (b, af) = (test(&a[0])?, test(&a[1])?);
        let check = |t: &Test, ch: char| -> R<bool> {
            match t {
                Test::Func(f) => truthy(&call(f, vec![Value::Text(ch.to_string())])?, "条件"),
                Test::Set(s) => Ok(s.contains(&ch)),
            }
        };
        Ok(splitter(move |t| {
            let cs: Vec<char> = t.chars().collect();
            let (mut out, mut start) = (Vec::new(), 0);
            for i in 1..cs.len() {
                if check(&b, cs[i - 1])? && check(&af, cs[i])? {
                    out.push(cs[start..i].iter().collect::<String>());
                    start = i;
                }
            }
            out.push(cs[start..].iter().collect::<String>());
            Ok(texts(out))
        }))
    });
    r.add(&["Splitter.SplitTextByWhitespace"], 0, 1, |_| {
        Ok(native_fn("Splitter", 1, 1, |a| match to_text(&a[0])? {
            None => Ok(Value::Null),
            Some(t) => Ok(texts(t.split(pychar::isspace).filter(|s| !s.is_empty()).map(String::from).collect())),
        }))
    });
    // ---- 結合 ----
    r.add(&["Combiner.CombineTextByDelimiter"], 1, 2, |a| {
        let d = match force(&a[0])? {
            Value::Text(s) => s,
            _ => return Err(EvalErr::Unsupported),
        };
        Ok(combiner(move |v| Ok(Value::Text(v.join(&d)))))
    });
    r.add(&["Combiner.CombineTextByEachDelimiter"], 1, 2, |a| {
        let mut ds = Vec::new();
        for x in lst(&a[0])? {
            ds.push(force(&x)?);
        }
        let ds: Vec<String> =
            ds.into_iter().map(|d| if let Value::Text(s) = d { Ok(s) } else { Err(EvalErr::Unsupported) }).collect::<R<_>>()?;
        Ok(combiner(move |vals| {
            let mut out = vals.first().cloned().unwrap_or_default();
            for (i, v) in vals.iter().skip(1).enumerate() {
                out.push_str(ds.get(i).map(String::as_str).unwrap_or(""));
                out.push_str(v);
            }
            Ok(Value::Text(out))
        }))
    });
    r.add(&["Combiner.CombineTextByLengths"], 1, 2, |a| {
        let lens = int_list(&a[0], "Combiner.CombineTextByLengths")?;
        Ok(combiner_raw(move |items| {
            let mut out = String::new();
            for (x, &n) in items.iter().zip(&lens) {
                let v = to_text(x)?.unwrap_or_default();
                let cs: Vec<char> = v.chars().collect();
                let mut piece: String = pslice(&cs, None, Some(n)).into_iter().collect();
                let have = piece.chars().count() as i128;
                if n > have {
                    piece.push_str(&" ".repeat((n - have) as usize));
                }
                out.push_str(&piece);
            }
            Ok(Value::Text(out))
        }))
    });
    // ---- 置換 ----
    r.add(&["Replacer.ReplaceText"], 3, 3, |a| {
        let Value::Text(v) = force(&a[0])? else { return force(&a[0]) };
        match force(&a[1])? {
            Value::Text(old) if !old.is_empty() => {
                let new = match force(&a[2])? {
                    Value::Text(s) => s,
                    Value::Null | Value::Bool(false) | Value::Int(0) => String::new(),
                    _ => return Err(EvalErr::Unsupported),
                };
                Ok(Value::Text(v.replace(&old, &new)))
            }
            Value::Text(_) | Value::Null => Ok(Value::Text(v)),
            _ => Err(EvalErr::Unsupported),
        }
    });
    r.add(&["Replacer.ReplaceValue"], 3, 3, |a| if equal(&a[0], &a[1])? { force(&a[2]) } else { force(&a[0]) });
    // ---- テーブル ----
    r.add(&["Table.FromList"], 1, 5, |a| {
        let xs = lst(&a[0])?;
        let sp = match force(&a[1])? {
            Value::Null => comma_splitter(),
            other => other,
        };
        let mut parts: Vec<Vec<Value>> = Vec::new();
        for x in &xs {
            let got = call(&sp, vec![force(x)?])?;
            parts.push(lst(&got)?.iter().map(force).collect::<R<_>>()?);
        }
        let (names, types) = if matches!(force(&a[2])?, Value::Null) {
            ((0..parts.iter().map(Vec::len).max().unwrap_or(1)).map(|i| format!("Column{}", i + 1)).collect::<Vec<_>>(), None)
        } else {
            super::table::column_spec(&a[2])?
        };
        let d = force(&a[3])?;
        let extra_error = matches!(force(&a[4])?, Value::Null | Value::Int(1));
        let mut rows = Vec::new();
        for p in parts {
            if p.len() > names.len() && extra_error {
                return merr("Table.FromList: 列より多い値があります。");
            }
            rows.push(p.into_iter().chain(std::iter::repeat(d.clone())).take(names.len()).collect::<Vec<_>>());
        }
        Ok(Value::Table(Rc::new(MTable::new(names, rows, types)?)))
    });
    r.add(&["Table.ToList"], 1, 2, |a| {
        let t = super::table::tbl(&a[0], "")?;
        let cb = match force(&a[1])? {
            Value::Null | Value::Bool(false) | Value::Int(0) => comma_combiner(),
            other => other,
        };
        let mut out = Vec::new();
        for row in &t.rows {
            out.push(call(&cb, vec![Value::List(row.clone())])?);
        }
        Ok(Value::List(out))
    });
}
