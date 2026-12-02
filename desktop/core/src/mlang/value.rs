//! M 言語の値（lib/navi_m.py の値: None・bool・int・float・str・list・MRecord・MType）。
//!
//! 日付・時刻・期間・表・関数・バイナリ・遅延（Thunk）は、あとの段で足す。Python の整数は桁に限りが無い。ここは i128 までで、
//! それを超える計算は Unsupported（Python へ回す前提）。

use super::parse::MType;

/// M の誤り（navi_m.MError の message と reason）。
#[derive(Debug, Clone, PartialEq)]
pub struct MErr {
    pub message: String,
    pub reason: String,
}

impl MErr {
    pub fn new(message: impl Into<String>) -> MErr {
        MErr { message: message.into(), reason: "Expression.Error".into() }
    }
}

/// 評価の失敗。M の誤りか、この版の Rust では扱えない（Python へ回す）か。
#[derive(Debug, Clone, PartialEq)]
pub enum EvalErr {
    M(MErr),
    Unsupported,
}

impl From<MErr> for EvalErr {
    fn from(e: MErr) -> EvalErr {
        EvalErr::M(e)
    }
}

pub type R<T> = Result<T, EvalErr>;

pub fn merr<T>(message: impl Into<String>) -> R<T> {
    Err(EvalErr::M(MErr::new(message)))
}

#[derive(Debug, Clone, PartialEq)]
pub struct MRecord {
    pub names: Vec<String>,
    pub vals: Vec<Value>,
}

impl MRecord {
    /// 名前から位置（同じ名前が重なれば、あとの方。Python の {n: i} と同じ）
    pub fn position(&self, name: &str) -> Option<usize> {
        self.names.iter().rposition(|n| n == name)
    }

    pub fn has(&self, name: &str) -> bool {
        self.position(name).is_some()
    }

    /// MRecord.of(辞書): 同じ名前は最初の位置に、あとの値が入る。
    pub fn of(pairs: Vec<(String, Value)>) -> MRecord {
        let mut names: Vec<String> = Vec::new();
        let mut vals: Vec<Value> = Vec::new();
        for (n, v) in pairs {
            match names.iter().position(|x| *x == n) {
                Some(i) => vals[i] = v,
                None => {
                    names.push(n);
                    vals.push(v);
                }
            }
        }
        MRecord { names, vals }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Int(i128),
    Float(f64),
    Text(String),
    List(Vec<Value>),
    Record(MRecord),
    Type(MType),
}
