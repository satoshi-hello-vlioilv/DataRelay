//! M の数学関数（lib/navi_mlib.py の `_num1` と Number.Log）: Number.Sin・Cos・Tan・Atan・Exp・Ln・Log10・Log。
//!
//! 計算は C の libm（Python の math モジュールと同じ）。コンパイル時に計算されて値が変わらないよう `black_box` を通す。Python の誤り（ValueError・
//! OverflowError）は同じ文で返す。底が 1 の対数（ZeroDivisionError の文が Python の版で違う）・底が数でない値は Unsupported。

use super::library::{numeric, py_err, Reg};
use super::ops::num_of_float;
use super::value::{force, EvalErr, Value, R};
use std::hint::black_box;

fn f64_of(v: &Value) -> f64 {
    match v {
        Value::Int(i) => *i as f64,
        Value::Float(f) => *f,
        _ => f64::NAN,
    }
}

/// 数 1 つを取る関数（null は null）。
fn num1(r: &mut Reg, name: &'static str, f: impl Fn(f64) -> R<f64> + 'static) {
    r.add(&[name], 1, 1, move |a| match numeric(&force(&a[0])?, name)? {
        None => Ok(Value::Null),
        Some(n) => Ok(num_of_float(f(f64_of(&n))?)),
    });
}

fn domain<T>(name: &str) -> R<T> {
    py_err(name, "math domain error")
}

/// math.log(x) の x（正の数だけ。0 以下は ValueError）。
fn py_log(name: &str, x: f64, f: fn(f64) -> f64) -> R<f64> {
    if x.is_nan() {
        return Ok(f64::NAN);
    }
    if x <= 0.0 {
        return domain(name);
    }
    Ok(f(black_box(x)))
}

pub(super) fn register(r: &mut Reg) {
    for (name, f) in [("Number.Sin", f64::sin as fn(f64) -> f64), ("Number.Cos", f64::cos), ("Number.Tan", f64::tan)] {
        num1(r, name, move |x| {
            if x.is_infinite() {
                return domain(name);
            }
            Ok(f(black_box(x)))
        });
    }
    num1(r, "Number.Atan", |x| Ok(black_box(x).atan()));
    num1(r, "Number.Exp", |x| {
        let y = black_box(x).exp();
        if y.is_infinite() && x.is_finite() {
            return py_err("Number.Exp", "math range error");
        }
        Ok(y)
    });
    // 0 以下は誤りにせず、0 は -∞、負は NaN
    for (name, f) in [("Number.Ln", f64::ln as fn(f64) -> f64), ("Number.Log10", f64::log10)] {
        num1(r, name, move |x| {
            if x > 0.0 {
                Ok(f(black_box(x)))
            } else if x == 0.0 {
                Ok(f64::NEG_INFINITY)
            } else {
                Ok(f64::NAN)
            }
        });
    }
    r.add(&["Number.Log"], 1, 2, |a| {
        let name = "Number.Log";
        let Some(n) = numeric(&force(&a[0])?, "")? else { return Ok(Value::Null) };
        let x = f64_of(&n);
        match force(&a[1])? {
            Value::Null => Ok(num_of_float(py_log(name, x, f64::ln)?)),
            b @ (Value::Int(_) | Value::Float(_)) => {
                let num = py_log(name, x, f64::ln)?;
                let den = py_log(name, f64_of(&b), f64::ln)?;
                if den == 0.0 {
                    return Err(EvalErr::Unsupported); // ZeroDivisionError の文は Python の版に依る
                }
                Ok(num_of_float(num / den))
            }
            _ => Err(EvalErr::Unsupported),
        }
    });
}
