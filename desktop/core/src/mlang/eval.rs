//! M 言語の評価（lib/navi_m.py の compile_node・call・error_record と同じ）。
//!
//! Python と同じく、式の木を「環境を受け取って値を返す関数」に直してから動かす（each を行ごとに速く回すため）。
//! 直す時点の誤り（同じ名前のフィールドが2つあるレコードなど）は、使われない枝でも出る。let のステップとレコードのフィールドは遅延。
//! 関数の名前空間（Table.* など）・標準の関数・日付・表は、あとの段。

use super::lex::Num;
use super::ops;
use super::parse::{Const, ListItem, MType, Node, Param};
use super::value::{force, merr, Code, DepthGuard, EvalErr, MErr, MFunction, MRecord, Thunk, Value, R};
use std::rc::Rc;

fn const_value(c: &Const) -> R<Value> {
    Ok(match c {
        Const::Null => Value::Null,
        Const::Bool(b) => Value::Bool(*b),
        Const::Text(s) => Value::Text(s.clone()),
        Const::Num(Num::Int(i)) => Value::Int(i128::from(*i)),
        Const::Num(Num::Big(d)) => Value::Int(d.parse::<i128>().map_err(|_| EvalErr::Unsupported)?),
        Const::Num(Num::Float(f)) => Value::Float(*f),
        Const::Type(t) => Value::Type(t.clone()),
    })
}

/// str(v)（誤りの文にする値）。リスト・関数の str は Python の repr なので、あとの段。
fn py_str(v: &Value) -> R<String> {
    Ok(match v {
        Value::Null => String::new(),
        Value::Text(s) => s.clone(),
        Value::Bool(b) => if *b { "True" } else { "False" }.into(),
        Value::Int(i) => i.to_string(),
        Value::Float(f) => crate::pyish::float_repr(*f),
        Value::Type(t) => format!("type {}", ops::type_display(t)),
        Value::Record(r) => format!("[{}]", r.names.iter().map(|n| format!("{n}=…")).collect::<Vec<_>>().join(", ")),
        Value::List(_) | Value::Function(_) | Value::Lazy(_) => return Err(EvalErr::Unsupported),
        Value::Table(t) => format!("<table {}行×{}列>", t.rows.len(), t.columns.len()),
        other => super::temporal::str_of(other).ok_or(EvalErr::Unsupported)?,
    })
}

fn as_type(v: &Value) -> R<MType> {
    match force(v)? {
        Value::Type(t) => Ok(t),
        other => merr(format!("型が要るところに {} があります。", ops::type_name(&other))),
    }
}

/// error_record: try の結果・catch に渡す誤りのレコード。
pub fn error_record(e: &MErr) -> Value {
    let d = e.0.borrow();
    Value::Record(MRecord::of(vec![
        ("Reason".into(), Value::Text(d.reason.clone())),
        ("Message".into(), Value::Text(d.message.clone())),
        ("Detail".into(), d.detail.as_deref().cloned().unwrap_or(Value::Null)),
    ]))
}

/// call: 関数を呼ぶ。
pub fn call(f: &Value, args: Vec<Value>) -> R<Value> {
    let f = force(f)?;
    let Value::Function(mf) = &f else {
        return merr(format!("関数ではない値（{}）を呼び出そうとしました。", ops::type_name(&f)));
    };
    let n = args.len();
    if n < mf.min || n > mf.max {
        let want = if mf.min == mf.max { format!("{}", mf.min) } else { format!("{}〜{}", mf.min, mf.max) };
        return merr(format!("{} の引数は {want} 個ですが、{n} 個渡されました。", mf.name.clone().unwrap_or_else(|| "関数".into())));
    }
    if let Some(native) = &mf.native {
        let mut padded = args;
        padded.resize(mf.max, Value::Null);
        return native(&padded);
    }
    let _guard = DepthGuard::enter()?;
    let env = super::value::Env::new(Some(mf.env.clone()));
    for (i, (pname, _)) in mf.params.iter().enumerate() {
        env.set(pname, args.get(i).cloned().unwrap_or(Value::Null));
    }
    (mf.body)(&env)
}

type Opt = Option<String>;

fn code(f: impl Fn(&Rc<super::value::Env>) -> R<Value> + 'static) -> Code {
    Rc::new(f)
}

fn bx(n: &Option<Box<Node>>, q: &Opt) -> R<Option<Code>> {
    n.as_ref().map(|x| compile(x, q.as_deref())).transpose()
}

/// compile_node: 式の木を、環境を受け取って値を返す関数へ直す。
pub fn compile(node: &Node, query: Option<&str>) -> R<Code> {
    let q: Opt = query.map(String::from);
    let sub = |n: &Node| compile(n, query);
    Ok(match node {
        Node::Const(c) => {
            let v = const_value(c)?;
            code(move |_| Ok(v.clone()))
        }
        Node::Id(name, _) => {
            let name = name.clone();
            code(move |env| env.lookup(&name))
        }
        Node::Let(binds, body) => {
            let mut compiled = Vec::new();
            for b in binds {
                compiled.push((b.name.clone(), sub(&b.expr)?));
            }
            let body = sub(body)?;
            code(move |env| {
                let e = super::value::Env::new(Some(env.clone()));
                for (n, c) in &compiled {
                    let (e2, c2) = (e.clone(), c.clone());
                    e.set(n, Value::Lazy(Thunk::new(move || c2(&e2), Some(n), q.as_deref())));
                }
                body(&e)
            })
        }
        Node::If(c, a, b) => {
            let (c, a, b) = (sub(c)?, sub(a)?, sub(b)?);
            code(move |env| if ops::truthy(&c(env)?, "if の条件")? { a(env) } else { b(env) })
        }
        Node::Fn(params, body, tag) => {
            let body = sub(body)?;
            let params: Vec<(String, bool)> = params.iter().map(|Param { name, optional, .. }| (name.clone(), *optional)).collect();
            let label = tag.map(String::from);
            let (min, max) = (params.iter().filter(|p| !p.1).count(), params.len());
            code(move |env| {
                Ok(Value::Function(Rc::new(MFunction {
                    name: label.clone(),
                    params: params.clone(),
                    body: body.clone(),
                    env: env.clone(),
                    min,
                    max,
                    native: None,
                })))
            })
        }
        Node::Error(inner) => {
            let inner = sub(inner)?;
            code(move |env| {
                let v = force(&inner(env)?)?;
                if let Value::Record(r) = &v {
                    let get = |name: &str, default: Value| -> R<Value> {
                        match r.position(name) {
                            Some(i) => force(&r.vals[i]),
                            None => Ok(default),
                        }
                    };
                    let message = py_str(&get("Message", Value::Text(String::new()))?)?;
                    let reason = py_str(&get("Reason", Value::Text(String::new()))?)?;
                    let detail = get("Detail", Value::Null)?;
                    let e = MErr::new(if message.is_empty() { "エラー".to_string() } else { message });
                    {
                        let mut d = e.0.borrow_mut();
                        d.reason = if reason.is_empty() { "Expression.Error".into() } else { reason };
                        d.detail = if matches!(detail, Value::Null) { None } else { Some(Box::new(detail)) };
                    }
                    return Err(EvalErr::M(e));
                }
                let text = if matches!(v, Value::Null) { "エラー".to_string() } else { py_str(&v)? };
                Err(EvalErr::M(MErr::new(text)))
            })
        }
        Node::Try(inner, other, catch) => {
            let inner = sub(inner)?;
            let other = bx(other, &q)?;
            let catch = bx(catch, &q)?;
            code(move |env| match inner(env).and_then(|v| force(&v)) {
                Err(EvalErr::M(e)) => {
                    if let Some(o) = &other {
                        return o(env);
                    }
                    if let Some(c) = &catch {
                        let f = c(env)?;
                        let max = match &f {
                            Value::Function(m) => m.max,
                            _ => return Err(EvalErr::Unsupported),
                        };
                        return call(&f, if max >= 1 { vec![error_record(&e)] } else { vec![] });
                    }
                    Ok(Value::Record(MRecord::of(vec![("HasError".into(), Value::Bool(true)), ("Error".into(), error_record(&e))])))
                }
                Err(other_err) => Err(other_err),
                Ok(v) => {
                    if other.is_some() || catch.is_some() {
                        return Ok(v);
                    }
                    Ok(Value::Record(MRecord::of(vec![("HasError".into(), Value::Bool(false)), ("Value".into(), v)])))
                }
            })
        }
        Node::Coalesce(a, b) => {
            let (a, b) = (sub(a)?, sub(b)?);
            code(move |env| {
                let v = force(&a(env)?)?;
                if matches!(v, Value::Null) {
                    b(env)
                } else {
                    Ok(v)
                }
            })
        }
        Node::Or(a, b) => {
            let (a, b) = (sub(a)?, sub(b)?);
            code(move |env| {
                let x = force(&a(env)?)?;
                if x == Value::Bool(true) {
                    return Ok(Value::Bool(true));
                }
                if !matches!(x, Value::Null | Value::Bool(_)) {
                    ops::truthy(&x, "or の左")?;
                }
                let y = force(&b(env)?)?;
                if y == Value::Bool(true) {
                    return Ok(Value::Bool(true));
                }
                if !matches!(y, Value::Null | Value::Bool(_)) {
                    ops::truthy(&y, "or の右")?;
                }
                Ok(if matches!(x, Value::Null) || matches!(y, Value::Null) { Value::Null } else { Value::Bool(false) })
            })
        }
        Node::And(a, b) => {
            let (a, b) = (sub(a)?, sub(b)?);
            code(move |env| {
                let x = force(&a(env)?)?;
                if x == Value::Bool(false) {
                    return Ok(Value::Bool(false));
                }
                if !matches!(x, Value::Null | Value::Bool(_)) {
                    ops::truthy(&x, "and の左")?;
                }
                let y = force(&b(env)?)?;
                if y == Value::Bool(false) {
                    return Ok(Value::Bool(false));
                }
                if !matches!(y, Value::Null | Value::Bool(_)) {
                    ops::truthy(&y, "and の右")?;
                }
                Ok(if matches!(x, Value::Null) || matches!(y, Value::Null) { Value::Null } else { Value::Bool(true) })
            })
        }
        Node::Not(a) => {
            let a = sub(a)?;
            code(move |env| ops::not(&a(env)?))
        }
        Node::Neg(a) => {
            let a = sub(a)?;
            code(move |env| ops::neg(&a(env)?))
        }
        Node::Pos(a) => {
            let a = sub(a)?;
            code(move |env| force(&a(env)?))
        }
        Node::Bin(op, a, b) => {
            let (a, b) = (sub(a)?, sub(b)?);
            let op = op.clone();
            code(move |env| {
                let (x, y) = (a(env)?, b(env)?);
                match op.as_str() {
                    "=" => Ok(Value::Bool(ops::equal(&x, &y)?)),
                    "<>" => Ok(Value::Bool(!ops::equal(&x, &y)?)),
                    "<" | ">" | "<=" | ">=" => Ok(match ops::compare(&x, &y)? {
                        None => Value::Null,
                        Some(r) => Value::Bool(match op.as_str() {
                            "<" => r < 0,
                            ">" => r > 0,
                            "<=" => r <= 0,
                            _ => r >= 0,
                        }),
                    }),
                    "&" => ops::concat(&x, &y),
                    _ => ops::arith(&op, &x, &y),
                }
            })
        }
        Node::Is(a, t) => {
            let (a, t) = (sub(a)?, sub(t)?);
            code(move |env| {
                let v = force(&a(env)?)?;
                let tt = as_type(&t(env)?)?;
                Ok(Value::Bool(ops::is_type(&v, &tt)))
            })
        }
        Node::As(a, t) => {
            let (a, t) = (sub(a)?, sub(t)?);
            code(move |env| {
                let v = force(&a(env)?)?;
                let tt = as_type(&t(env)?)?;
                if !ops::is_type(&v, &tt) {
                    return merr(format!("{} の値を {} として扱えません。", ops::type_name(&v), ops::type_display(&tt)));
                }
                Ok(v)
            })
        }
        Node::Nullable(a) => {
            let a = sub(a)?;
            code(move |env| {
                let t = as_type(&a(env)?)?;
                Ok(Value::Type(MType { kind: t.kind, nullable: true, facet: t.facet, fields: t.fields, item: t.item, open: false }))
            })
        }
        // メタデータは持たない（値だけ使う。パラメーターの印など）。右側は求めず、直しもしない
        Node::Meta(a, _) => sub(a)?,
        Node::List(items) => {
            enum Part {
                One(Code),
                Range(Code, Code),
            }
            let mut parts = Vec::new();
            for it in items {
                parts.push(match it {
                    ListItem::Range(x, y) => Part::Range(sub(x)?, sub(y)?),
                    ListItem::One(x) => Part::One(sub(x)?),
                });
            }
            code(move |env| {
                let mut out = Vec::new();
                for p in &parts {
                    match p {
                        Part::One(a) => out.push(a(env)?),
                        Part::Range(a, b) => {
                            let (lo, hi) = (force(&a(env)?)?, force(&b(env)?)?);
                            if let (Value::Text(l), Value::Text(h)) = (&lo, &hi) {
                                let (lc, hc): (Vec<char>, Vec<char>) = (l.chars().collect(), h.chars().collect());
                                if lc.len() == 1 && hc.len() == 1 {
                                    let (x, y) = (lc[0] as u32, hc[0] as u32);
                                    if y >= x {
                                        if (x..=y).any(|c| (0xD800..0xE000).contains(&c)) || y - x > 1_000_000 {
                                            return Err(EvalErr::Unsupported);
                                        }
                                        out.extend((x..=y).filter_map(char::from_u32).map(|c| Value::Text(c.to_string())));
                                    }
                                    continue;
                                }
                            }
                            let int_of = |v: &Value| -> R<i128> {
                                match v {
                                    Value::Int(i) => Ok(*i),
                                    Value::Float(f) if f.is_finite() && f.abs() < 1.0e15 => Ok(f.trunc() as i128),
                                    Value::Float(_) => Err(EvalErr::Unsupported), // int(nan)・int(inf) は Python が落ちる
                                    _ => merr("{a..b} は整数か1文字で書きます。"),
                                }
                            };
                            let (x, y) = (int_of(&lo)?, int_of(&hi)?);
                            if y - x > 5_000_000 {
                                return Err(EvalErr::Unsupported);
                            }
                            out.extend((x..=y).map(Value::Int));
                        }
                    }
                }
                Ok(Value::List(out))
            })
        }
        Node::Record(fields) => {
            let mut compiled = Vec::new();
            for (n, e) in fields {
                compiled.push((n.clone(), sub(e)?));
            }
            let names: Vec<String> = compiled.iter().map(|(n, _)| n.clone()).collect();
            let uniq: std::collections::BTreeSet<&String> = names.iter().collect();
            if uniq.len() != names.len() {
                return merr("レコードに同じ名前のフィールドが2つあります。");
            }
            code(move |env| {
                let e = super::value::Env::new(Some(env.clone()));
                let mut vals = Vec::new();
                for (n, c) in &compiled {
                    let (e2, c2) = (e.clone(), c.clone());
                    let th = Value::Lazy(Thunk::new(move || c2(&e2), None, None));
                    e.set(n, th.clone());
                    vals.push(th);
                }
                Ok(Value::Record(MRecord { names: names.clone(), vals }))
            })
        }
        Node::Field(target, name, optional) => {
            let (name, optional) = (name.clone(), *optional);
            match bx(target, &q)? {
                None => code(move |env| ops::field_of(&env.lookup("_")?, &name, optional)),
                Some(t) => code(move |env| ops::field_of(&t(env)?, &name, optional)),
            }
        }
        Node::Proj(target, names, optional) => {
            let (names, optional) = (names.clone(), *optional);
            match bx(target, &q)? {
                None => code(move |env| ops::project(&env.lookup("_")?, &names, optional)),
                Some(t) => code(move |env| ops::project(&t(env)?, &names, optional)),
            }
        }
        Node::Item(t, key, optional) => {
            let (t, key, optional) = (sub(t)?, sub(key)?, *optional);
            code(move |env| ops::item_of(&t(env)?, &key(env)?, optional))
        }
        Node::Call(f, args) => {
            let f = sub(f)?;
            let mut compiled = Vec::new();
            for a in args {
                compiled.push(sub(a)?);
            }
            code(move |env| {
                let fv = force(&f(env)?)?;
                let mut vals = Vec::new();
                for a in &compiled {
                    vals.push(force(&a(env)?)?);
                }
                call(&fv, vals)
            })
        }
        Node::Section(_) => return merr("評価できない式です（section）"),
    })
}

/// 式の文字を評価する（1本の式。root は空の環境。標準の関数・名前空間は、あとの段）。
pub fn evaluate_expression(node: &Node) -> R<Value> {
    let c = compile(node, None)?;
    let root = super::library::root_env();
    force(&c(&root)?)
}
