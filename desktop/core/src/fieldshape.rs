//! 本文の項目の形が違うときの、決めた失敗の答え（段 6）。
//!
//! 本文そのものが辞書でないとき（`routes::DICT_BODY_ROUTES`）の、ひとつ内側。本文は辞書だが、ある項目が Python の読み方では必ず落ちる形のとき、
//! Python は例外で落ちる（Flask の 500）。Rust は受け口の手前で、同じ番号 500 の決めた答え（`Reply::bad_field`）を返す。
//! 項目の形ごとの「落ちる条件」はここの 1 か所だけが持つ（受け口ごとに書き写さない）。
//! 決めるのは「Python が必ず落ちる」と言えるものだけ。落ちるか分からないものは決めず、これまでどおり受け口が Python へ回す。

use crate::http::{Ask, Reply};
use crate::pyish;
use serde_json::{Map, Value};

/// Python が項目をどう読むか。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    /// `dict(v or {})`。字・数・真は落ちる。並びは、要素が長さ 2 でなければ落ちる（`secret::py_dict` と同じ決まり）。
    Dict,
    /// `(v or {}).get(…)`。辞書でない真の値は、並びも落ちる。
    HasGet,
    /// `for x in (v or [])`。数・真は落ちる（字は 1 字ずつ、辞書は鍵を回る）。
    Iter,
    /// `set(v or [])`。`Iter` に加え、並びの要素に並び・辞書（鍵にできない）があると落ちる。
    SetOf,
    /// `Path(v)` など、字でなければ落ちる読み方。真の字でない値。
    Str,
    /// `int(v or 既定)`。並び・辞書は落ちる。字は、ASCII だけの字で整数として読めないものが落ちる（ASCII 以外の字は決めない）。
    Int,
}

/// 項目が、その形で Python が必ず落ちる値か。偽の値（無い・null・0・空）は既定が使われるので落ちない。
pub fn fails(v: &Value, shape: Shape) -> bool {
    if !pyish::truthy(v) {
        return false;
    }
    match shape {
        Shape::Dict => crate::secret::py_dict(v).is_err(),
        Shape::HasGet => !matches!(v, Value::Object(_)),
        Shape::Iter => matches!(v, Value::Number(_) | Value::Bool(_)),
        Shape::SetOf => match v {
            Value::Number(_) | Value::Bool(_) => true,
            Value::Array(a) => a.iter().any(|x| matches!(x, Value::Array(_) | Value::Object(_))),
            _ => false,
        },
        Shape::Str => !matches!(v, Value::String(_)),
        Shape::Int => match v {
            Value::Array(_) | Value::Object(_) => true,
            Value::String(s) if s.is_ascii() => matches!(pyish::parse_int(s), Ok(None)),
            _ => false,
        },
    }
}

/// 項目の表（道筋の型 → (項目名, 形) の並び。Python が読む順）の道なら、最初に落ちる項目の決めた答え。
pub fn reply(body: &Map<String, Value>, rules: &[(&str, Shape)]) -> Option<Reply> {
    rules.iter().find(|(k, s)| body.get(*k).is_some_and(|v| fails(v, *s))).map(|(k, _)| Reply::bad_field(k))
}

/// 本文を読んで、`reply` を当てる。本文が辞書でない・読めないときは何も言わない（辞書でない本文は別の番人が答える）。
pub fn check(ask: &Ask, force: bool, rules: &[(&str, Shape)]) -> Option<Reply> {
    match crate::writer::body_json(ask, force) {
        Ok(Some(Value::Object(m))) => reply(&m, rules),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn falsy_values_never_fail() {
        for shape in [Shape::Dict, Shape::HasGet, Shape::Iter, Shape::SetOf, Shape::Str, Shape::Int] {
            for v in [json!(null), json!(0), json!(0.0), json!(""), json!([]), json!({}), json!(false)] {
                assert!(!fails(&v, shape), "{shape:?} {v}");
            }
        }
    }

    #[test]
    fn each_shape_fails_like_python() {
        // dict(...)
        assert!(
            fails(&json!("abc"), Shape::Dict)
                && fails(&json!(5), Shape::Dict)
                && fails(&json!(1.5), Shape::Dict)
                && fails(&json!(true), Shape::Dict)
        );
        assert!(fails(&json!([1]), Shape::Dict) && fails(&json!([[1]]), Shape::Dict));
        assert!(!fails(&json!({"x": 1}), Shape::Dict) && !fails(&json!([["a", 1]]), Shape::Dict) && !fails(&json!(["ab"]), Shape::Dict));
        // (v or {}).get
        assert!(fails(&json!([1]), Shape::HasGet) && fails(&json!("a"), Shape::HasGet) && fails(&json!(5), Shape::HasGet));
        assert!(!fails(&json!({"a": 1}), Shape::HasGet));
        // for x in …
        assert!(fails(&json!(5), Shape::Iter) && fails(&json!(1.5), Shape::Iter) && fails(&json!(true), Shape::Iter));
        assert!(!fails(&json!("abc"), Shape::Iter) && !fails(&json!([1, [2]]), Shape::Iter) && !fails(&json!({"k": 1}), Shape::Iter));
        // set(…)
        assert!(fails(&json!(5), Shape::SetOf) && fails(&json!([[1]]), Shape::SetOf) && fails(&json!([{"x": 1}]), Shape::SetOf));
        assert!(
            !fails(&json!(["a", 1, null]), Shape::SetOf) && !fails(&json!("abc"), Shape::SetOf) && !fails(&json!({"k": [1]}), Shape::SetOf)
        );
        // Path(…)
        assert!(
            fails(&json!(5), Shape::Str)
                && fails(&json!(["a"]), Shape::Str)
                && fails(&json!({"a": 1}), Shape::Str)
                && fails(&json!(true), Shape::Str)
        );
        assert!(!fails(&json!("abc"), Shape::Str));
        // int(…)
        assert!(
            fails(&json!([1]), Shape::Int)
                && fails(&json!({"x": 1}), Shape::Int)
                && fails(&json!("abc"), Shape::Int)
                && fails(&json!("5.5"), Shape::Int)
        );
        assert!(!fails(&json!("5"), Shape::Int) && !fails(&json!(" 7 "), Shape::Int) && !fails(&json!("1_0"), Shape::Int));
        assert!(!fails(&json!(5), Shape::Int) && !fails(&json!(1.5), Shape::Int) && !fails(&json!(true), Shape::Int));
        assert!(!fails(&json!("１２"), Shape::Int), "全角の数字は Python が読める。ASCII 以外の字は決めない");
        assert!(!fails(&json!("あ"), Shape::Int), "ASCII 以外の字は決めない");
    }

    #[test]
    fn reply_names_the_first_failing_field() {
        let rules = [("a", Shape::Iter), ("b", Shape::Int)];
        let body = json!({"a": "x", "b": [1]});
        let r = reply(body.as_object().unwrap(), &rules).unwrap();
        assert_eq!(r.status, 500);
        assert!(String::from_utf8_lossy(&r.body).contains("「b」"));
        assert!(reply(json!({"a": "x", "b": "3"}).as_object().unwrap(), &rules).is_none());
    }
}
