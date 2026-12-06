//! M の標準の関数（lib/navi_mlib.py）のうち、Rust へ移した物。移していない名前は、環境に無く、評価器が Unsupported と答える
//! （Python にある名前の一覧は libnames.rs）。
//!
//! 登録は Python の `@m(名前, …)` と同じ: 関数は最初の名前を持ち、別名は同じ関数を指す。引数の数（最小・最大）は Python の定義の
//! 引数（既定値のある物は省略できる）に合わせて、ここに書く。誤りの文は Python と同じ。Python の例外（TypeError・ValueError・
//! OverflowError）は、Python の `call` が「関数名: 理由」の M の誤りにして返すので、ここも同じ文を返す。
//! 第 3 回: 文字（text.rs）。
//! 第 2 回: 数の変換・丸め（Number.From 系・Int64.From 系・Currency.From・Number.FromText・Number.Round 系）。
//! 第 1 回: 定数（#infinity・#nan・Number.PI など）と、Logical.FromText・ToText と、Number のうち libm に頼らない物（Abs・Sign・Sqrt・IsNaN・IsEven・IsOdd・Mod・IntegerDivide・
//! BitwiseAnd・BitwiseOr・Factorial・Power〈整数の冪だけ〉）。

use super::conv;
use super::ops::{num_of_float, type_name};
use super::value::{merr, Env, EvalErr, MErr, MFunction, Native, Value, R};
use crate::pychar;
use std::rc::Rc;

pub(super) fn py_err<T>(fname: &str, reason: &str) -> R<T> {
    Err(EvalErr::M(MErr::new(format!("{fname}: {reason}"))))
}

/// _txt: 文か null。
pub(super) fn txt(v: &Value, fname: &str) -> R<Option<String>> {
    match v {
        Value::Null => Ok(None),
        Value::Text(s) => Ok(Some(s.clone())),
        other => merr(format!("{} には文字を渡します（{} が渡されました）。", or_this(fname), type_name(other))),
    }
}

pub(super) fn or_this(fname: &str) -> &str {
    if fname.is_empty() {
        "この関数"
    } else {
        fname
    }
}

/// _num: 数か null。
pub(super) fn numeric(v: &Value, fname: &str) -> R<Option<Value>> {
    match v {
        Value::Null => Ok(None),
        Value::Int(_) | Value::Float(_) => Ok(Some(v.clone())),
        other => merr(format!("{} には数を渡します（{} が渡されました）。", or_this(fname), type_name(other))),
    }
}

fn f64_of(v: &Value) -> f64 {
    match v {
        Value::Int(i) => *i as f64,
        Value::Float(f) => *f,
        _ => 0.0,
    }
}

/// Python の int(x)（x は数・真偽・文）。例外は「関数名: 理由」の誤りに。
pub(super) fn py_int(fname: &str, v: &Value) -> R<i128> {
    match v {
        Value::Int(i) => Ok(*i),
        Value::Bool(b) => Ok(i128::from(*b)),
        Value::Float(f) => {
            if f.is_nan() {
                return py_err(fname, "cannot convert float NaN to integer");
            }
            if f.is_infinite() {
                return py_err(fname, "cannot convert float infinity to integer");
            }
            if f.abs() >= 1.0e38 {
                return Err(EvalErr::Unsupported); // i128 に収まらない
            }
            Ok(f.trunc() as i128)
        }
        Value::Text(s) => match crate::pyish::int_text(s) {
            Ok(Some(n)) => Ok(i128::from(n)),
            _ => Err(EvalErr::Unsupported), // 読めない字の ValueError は、字の repr を含むので Python へ
        },
        other => {
            let class = match other {
                Value::Null => "NoneType",
                Value::List(_) => "list",
                Value::Record(_) => "MRecord",
                Value::Type(_) => "MType",
                Value::Function(_) => "MFunction",
                _ => return Err(EvalErr::Unsupported),
            };
            py_err(fname, &format!("int() argument must be a string, a bytes-like object or a real number, not '{class}'"))
        }
    }
}

/// _culture: 文化圏の引数（名前の字か、[Culture = "…"] のレコード）。
fn culture_arg(v: &Value) -> R<Value> {
    match v {
        Value::Record(r) => match r.position("Culture") {
            Some(i) => super::value::force(&r.vals[i]),
            None => Ok(Value::Null),
        },
        other => Ok(other.clone()),
    }
}

pub(super) struct Reg(pub(super) Vec<(String, Value)>);

/// Rust で書いた組み込みの関数の値（呼ぶとき足りない引数は null で埋める。名前は誤りの文の頭に出る）。
pub(super) fn native_fn(name: &str, min: usize, max: usize, f: impl Fn(&[Value]) -> R<Value> + 'static) -> Value {
    let native: Native = Rc::new(f);
    Value::Function(Rc::new(MFunction {
        name: Some(name.to_string()),
        params: vec![],
        body: Rc::new(|_| Err(EvalErr::Unsupported)),
        env: Env::new(None),
        min,
        max,
        native: Some(native),
    }))
}

impl Reg {
    pub(super) fn add(&mut self, names: &[&str], min: usize, max: usize, f: impl Fn(&[Value]) -> R<Value> + 'static) {
        let native: Native = Rc::new(f);
        let func = Value::Function(Rc::new(MFunction {
            name: Some(names[0].to_string()),
            params: vec![],
            body: Rc::new(|_| Err(EvalErr::Unsupported)),
            env: Env::new(None),
            min,
            max,
            native: Some(native),
        }));
        for n in names {
            self.0.push(((*n).to_string(), func.clone()));
        }
    }
}

/// 移した関数の一覧（名前 → 関数）。
pub fn functions() -> Vec<(String, Value)> {
    let mut r = Reg(Vec::new());
    for (n, v) in [
        ("#infinity", f64::INFINITY),
        ("#nan", f64::NAN),
        ("Number.PI", std::f64::consts::PI),
        ("Number.E", std::f64::consts::E),
        ("Number.Epsilon", f64::from_bits(1)),
        ("Number.MaxValue", f64::MAX),
        ("Number.MinValue", -f64::MAX),
        ("Number.PositiveInfinity", f64::INFINITY),
        ("Number.NegativeInfinity", f64::NEG_INFINITY),
        ("Number.NaN", f64::NAN),
    ] {
        r.0.push((n.to_string(), Value::Float(v)));
    }
    r.add(&["Logical.FromText"], 1, 1, |a| {
        let Some(v) = txt(&a[0], "")? else { return Ok(Value::Null) };
        let s = v.trim_matches(pychar::isspace).to_lowercase();
        match s.as_str() {
            "true" => Ok(Value::Bool(true)),
            "false" => Ok(Value::Bool(false)),
            _ => {
                let e = MErr::new(format!("「{v}」を true／false に変換できませんでした。"));
                {
                    let mut d = e.0.borrow_mut();
                    d.reason = "DataFormat.Error".into();
                    d.detail = Some(Box::new(Value::Text(v.clone())));
                }
                Err(EvalErr::M(e))
            }
        }
    });
    r.add(&["Logical.ToText"], 1, 1, |a| match &a[0] {
        Value::Null => Ok(Value::Null),
        v => Ok(Value::Text(if super::ops::truthy(v, "条件")? { "true" } else { "false" }.into())),
    });
    r.add(&["Number.From", "Decimal.From", "Double.From", "Single.From", "Percentage.From"], 1, 3, |a| {
        Ok(conv::to_number(&a[0], &culture_arg(&a[1])?, "数値")?.unwrap_or(Value::Null))
    });
    r.add(&["Int64.From", "Int32.From", "Int16.From", "Int8.From", "Byte.From"], 1, 3, |a| {
        let Some(n) = conv::to_number(&a[0], &culture_arg(&a[1])?, "数値")? else { return Ok(Value::Null) };
        let rounded = conv::round_number("Int64.From", &n, &Value::Int(0), &a[2])?;
        Ok(Value::Int(py_int("Int64.From", &rounded)?))
    });
    r.add(&["Currency.From"], 1, 3, |a| {
        let Some(n) = conv::to_number(&a[0], &culture_arg(&a[1])?, "数値")? else { return Ok(Value::Null) };
        conv::round_number("Currency.From", &n, &Value::Int(4), &a[2])
    });
    r.add(&["Number.FromText"], 1, 2, |a| {
        let Some(t) = txt(&a[0], "Number.FromText")? else { return Ok(Value::Null) };
        Ok(conv::to_number(&Value::Text(t), &culture_arg(&a[1])?, "数値")?.unwrap_or(Value::Null))
    });
    r.add(&["Number.Round"], 1, 3, |a| {
        let Some(n) = numeric(&a[0], "Number.Round")? else { return Ok(Value::Null) };
        conv::round_number("Number.Round", &n, &a[1], &a[2])
    });
    r.add(&["Number.RoundUp"], 1, 2, |a| {
        let Some(n) = numeric(&a[0], "Number.RoundUp")? else { return Ok(Value::Null) };
        conv::round_direction("Number.RoundUp", &n, &a[1], true)
    });
    r.add(&["Number.RoundDown"], 1, 2, |a| {
        let Some(n) = numeric(&a[0], "Number.RoundDown")? else { return Ok(Value::Null) };
        conv::round_direction("Number.RoundDown", &n, &a[1], false)
    });
    r.add(&["Number.RoundTowardZero"], 1, 2, |a| {
        let Some(n) = numeric(&a[0], "")? else { return Ok(Value::Null) };
        conv::round_toward_zero("Number.RoundTowardZero", &n, &a[1])
    });
    r.add(&["Number.RoundAwayFromZero"], 1, 2, |a| {
        let Some(n) = numeric(&a[0], "")? else { return Ok(Value::Null) };
        let up = f64_of(&n) >= 0.0 || matches!(n, Value::Int(i) if i >= 0);
        conv::round_direction("Number.RoundAwayFromZero", &n, &a[1], up)
    });
    r.add(&["Number.Abs"], 1, 1, |a| {
        Ok(match numeric(&a[0], "Number.Abs")? {
            None => Value::Null,
            Some(Value::Int(i)) => Value::Int(i.checked_abs().ok_or(EvalErr::Unsupported)?),
            Some(v) => num_of_float(f64_of(&v).abs()),
        })
    });
    r.add(&["Number.Sign"], 1, 1, |a| {
        Ok(match numeric(&a[0], "Number.Sign")? {
            None => Value::Null,
            Some(Value::Int(i)) => Value::Int(i.signum()),
            Some(v) => {
                let f = f64_of(&v);
                Value::Int(i128::from(f > 0.0) - i128::from(f < 0.0))
            }
        })
    });
    r.add(&["Number.Sqrt"], 1, 1, |a| {
        Ok(match numeric(&a[0], "Number.Sqrt")? {
            None => Value::Null,
            Some(v) => {
                let f = f64_of(&v);
                num_of_float(if f >= 0.0 { f.sqrt() } else { f64::NAN })
            }
        })
    });
    r.add(&["Number.IsNaN"], 1, 1, |a| Ok(Value::Bool(matches!(&a[0], Value::Float(f) if f.is_nan()))));
    r.add(&["Number.IsEven"], 1, 1, |a| {
        let n = numeric(&a[0], "")?.unwrap_or(Value::Null);
        Ok(Value::Bool(py_int("Number.IsEven", &n)?.rem_euclid(2) == 0))
    });
    r.add(&["Number.IsOdd"], 1, 1, |a| {
        let n = numeric(&a[0], "")?.unwrap_or(Value::Null);
        Ok(Value::Bool(py_int("Number.IsOdd", &n)?.rem_euclid(2) == 1))
    });
    r.add(&["Number.Mod"], 2, 3, |a| {
        let (Some(n), Some(d)) = (numeric(&a[0], "")?, numeric(&a[1], "")?) else { return Ok(Value::Null) };
        if f64_of(&d) == 0.0 {
            return merr("0 で割った余りは求められません。");
        }
        let (x, y) = (f64_of(&n), f64_of(&d));
        // math.fmod: 無限大を割られる数にすると ValueError（NaN は通す）
        if x.is_infinite() && !y.is_nan() {
            return py_err("Number.Mod", "math domain error");
        }
        let r = x % y;
        if matches!(n, Value::Float(_)) || matches!(d, Value::Float(_)) {
            Ok(num_of_float(r))
        } else {
            Ok(Value::Int(py_int("Number.Mod", &Value::Float(r))?))
        }
    });
    r.add(&["Number.IntegerDivide"], 2, 3, |a| {
        let (Some(n), Some(d)) = (numeric(&a[0], "")?, numeric(&a[1], "")?) else { return Ok(Value::Null) };
        if f64_of(&d) == 0.0 {
            return merr("0 で割りました。");
        }
        for v in [&n, &d] {
            if matches!(v, Value::Int(i) if i.unsigned_abs() >= (1u128 << 53)) {
                return Err(EvalErr::Unsupported); // 整数どうしの割り算は Python は丸めを 1 度にする
            }
        }
        Ok(Value::Int(py_int("Number.IntegerDivide", &Value::Float(f64_of(&n) / f64_of(&d)))?))
    });
    r.add(&["Number.BitwiseAnd"], 2, 2, |a| Ok(Value::Int(py_int("Number.BitwiseAnd", &a[0])? & py_int("Number.BitwiseAnd", &a[1])?)));
    r.add(&["Number.BitwiseOr"], 2, 2, |a| Ok(Value::Int(py_int("Number.BitwiseOr", &a[0])? | py_int("Number.BitwiseOr", &a[1])?)));
    r.add(&["Number.Factorial"], 1, 1, |a| {
        let Some(n) = numeric(&a[0], "Number.Factorial")? else { return Ok(Value::Null) };
        let k = py_int("Number.Factorial", &n)?;
        if k < 0 {
            return py_err("Number.Factorial", "factorial() not defined for negative values");
        }
        if k > 33 {
            return Err(EvalErr::Unsupported); // i128 に収まらない
        }
        Ok(Value::Int((1..=k).product()))
    });
    r.add(&["Number.Power"], 2, 2, |a| {
        let (Some(n), Some(p)) = (numeric(&a[0], "")?, numeric(&a[1], "")?) else { return Ok(Value::Null) };
        match (&n, &p) {
            (Value::Int(x), Value::Int(y)) if *y >= 0 && *y <= 200 => {
                let mut acc: i128 = 1;
                for _ in 0..*y {
                    acc = acc.checked_mul(*x).ok_or(EvalErr::Unsupported)?;
                }
                Ok(Value::Int(acc))
            }
            _ => Err(EvalErr::Unsupported), // libm の pow・複素数・ZeroDivisionError は、あとの段
        }
    });
    super::text::register(&mut r);
    super::list::register(&mut r);
    super::record::register(&mut r);
    super::temporal::register(&mut r);
    super::table::register(&mut r);
    super::build::register(&mut r);
    super::calendar::register(&mut r);
    super::convert::register(&mut r);
    super::datefmt::register(&mut r);
    super::numfmt::register(&mut r);
    super::misc::register(&mut r);
    super::unavailable::register(&mut r);
    super::binary::register(&mut r);
    super::csvjson::register(&mut r);
    super::files::register(&mut r);
    super::xlsx::register(&mut r);
    super::mathfn::register(&mut r);
    super::values::register(&mut r);
    super::clock::register(&mut r);
    r.0
}

/// 評価の根の環境（移した関数だけが入る）。
pub fn root_env() -> Rc<Env> {
    let env = Env::new(None);
    for (n, f) in functions() {
        env.set(&n, f);
    }
    env
}
