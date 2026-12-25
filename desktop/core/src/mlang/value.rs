//! M 言語の値（lib/navi_m.py の値: None・bool・int・float・str・list・MRecord・MType・MFunction・Thunk）。
//!
//! 日付・時刻・期間・表・バイナリは、あとの段で足す。Python の整数は桁に限りが無い。ここは i128 までで、
//! それを超える計算は Unsupported。
//! 遅延（Thunk）は Python と同じ作り: let のステップ・レコードのフィールドは、使われたときに 1 回だけ求めて覚える（誤りも覚える）。

use super::parse::MType;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

/// M の誤り（navi_m.MError）。Python と同じく、同じ誤りの値を複数の場所が持ち、どのステップで起きたかは最初に気づいた let が書く。
#[derive(Debug, Clone)]
pub struct MErr(pub Rc<RefCell<MErrData>>);

#[derive(Debug, Clone, PartialEq)]
pub struct MErrData {
    pub message: String,
    pub reason: String,
    pub detail: Option<Box<Value>>,
    pub query: Option<String>,
    pub step: Option<String>,
    /// セルの誤りとして運ばれてきたとき、もとはどのクエリ・ステップで起きたか（navi_m.MError.origin）
    pub origin: Option<(Option<String>, Option<String>)>,
}

impl PartialEq for MErr {
    fn eq(&self, other: &MErr) -> bool {
        *self.0.borrow() == *other.0.borrow()
    }
}

impl MErr {
    pub fn new(message: impl Into<String>) -> MErr {
        MErr(Rc::new(RefCell::new(MErrData {
            message: message.into(),
            reason: "Expression.Error".into(),
            detail: None,
            query: None,
            step: None,
            origin: None,
        })))
    }

    /// MError(message, reason, detail) の、詳細が文字のとき。
    pub fn with_reason(message: impl Into<String>, reason: &str, detail: &str) -> MErr {
        let e = MErr::new(message);
        {
            let mut d = e.0.borrow_mut();
            d.reason = reason.to_string();
            d.detail = Some(Box::new(Value::Text(detail.to_string())));
        }
        e
    }

    pub fn with_detail(message: impl Into<String>, key: &str, value: &str) -> MErr {
        let e = MErr::new(message);
        e.0.borrow_mut().detail = Some(Box::new(Value::Record(MRecord::of(vec![(key.to_string(), Value::Text(value.to_string()))]))));
        e
    }

    pub fn message(&self) -> String {
        self.0.borrow().message.clone()
    }

    pub fn reason(&self) -> String {
        self.0.borrow().reason.clone()
    }

    /// MError.where: 「クエリ「q」 の ステップ「s」」
    pub fn where_text(&self) -> String {
        let d = self.0.borrow();
        let mut bits = Vec::new();
        if let Some(q) = &d.query {
            bits.push(format!("クエリ「{q}」"));
        }
        if let Some(s) = &d.step {
            bits.push(format!("ステップ「{s}」"));
        }
        let mut out = bits.join(" の ");
        if let Some((oq, ost)) = &d.origin {
            // origin が (None, None) のときは Python では None（置かれていない）と同じ
            if (oq.is_some() || ost.is_some()) && (oq, ost) != (&d.query, &d.step) {
                if let Some(st) = ost {
                    let q = match oq {
                        Some(q) if d.query.as_ref() != Some(q) => format!("クエリ「{q}」の "),
                        _ => String::new(),
                    };
                    out.push_str(&format!("（もとは{q}ステップ「{st}」で起きた誤り）"));
                }
            }
        }
        out
    }

    /// MError.mark_origin: セルの誤りとして残すとき、いま求めているステップを、もとの場所として覚える。
    pub fn mark_origin(&self) -> MErr {
        let mut d = self.0.borrow_mut();
        if d.origin.is_none() {
            d.origin = Some(STEP.with(|s| s.borrow().clone()).map(|(q, st)| (Some(q), Some(st))).unwrap_or((None, None)));
        }
        drop(d);
        self.clone()
    }

    /// str(MError)
    pub fn text(&self) -> String {
        let w = self.where_text();
        if w.is_empty() {
            self.message()
        } else {
            format!("{w}: {}", self.message())
        }
    }
}

/// 評価の失敗。M の誤りか、この版の Rust では扱えないか。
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
    /// 値（遅延のままのこともある）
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

/// 環境（名前の置き場の連なり。内側 → 外側）。
#[derive(Debug)]
pub struct Env {
    pub vars: RefCell<HashMap<String, Value>>,
    pub parent: Option<Rc<Env>>,
}

impl Env {
    pub fn new(parent: Option<Rc<Env>>) -> Rc<Env> {
        Rc::new(Env { vars: RefCell::new(HashMap::new()), parent })
    }

    pub fn set(&self, name: &str, v: Value) {
        self.vars.borrow_mut().insert(name.to_string(), v);
    }

    /// Env.lookup: 内側から探して、求めた値を返す。
    pub fn lookup(&self, name: &str) -> R<Value> {
        let mut cur: Option<&Env> = Some(self);
        while let Some(e) = cur {
            let found = e.vars.borrow().get(name).cloned();
            if let Some(v) = found {
                return force(&v);
            }
            cur = e.parent.as_deref();
        }
        if super::libnames::LIBRARY_NAMES.binary_search(&name).is_ok() {
            return Err(EvalErr::Unsupported); // Python にはある名前。まだ Rust に移していない
        }
        if let Some((space, _)) = name.split_once('.') {
            if super::libnames::NAMESPACES.contains(&space) {
                return Err(EvalErr::M(MErr::with_detail(format!("関数「{name}」はこのアプリではまだ使えません。"), "Name", name)));
            }
        }
        Err(EvalErr::M(MErr::with_detail(
            format!("名前「{name}」が見つかりませんでした。綴りと、参照先のクエリも一緒に貼り付けたかを確かめてください。"),
            "Name",
            name,
        )))
    }
}

pub type Code = Rc<dyn Fn(&Rc<Env>) -> R<Value>>;

/// Rust で書いた組み込みの関数（引数は求めた値。足りない引数は null で埋めて渡す）。
pub type Native = Rc<dyn Fn(&[Value]) -> R<Value>>;

/// 利用者が書いた関数（params・body・env）。
pub struct MFunction {
    pub name: Option<String>,
    pub params: Vec<(String, bool)>,
    pub body: Code,
    pub env: Rc<Env>,
    pub min: usize,
    pub max: usize,
    pub native: Option<Native>,
}

impl std::fmt::Debug for MFunction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "<function {}>", self.name.clone().unwrap_or_default())
    }
}

enum TState {
    Pending(Box<dyn FnOnce() -> R<Value>>),
    Running,
    Done(Value),
    Failed(MErr),
}

/// まだ求めていない値（let のステップ・レコードのフィールド）。1 回だけ求めて覚える（誤りも覚える）。
pub struct Thunk {
    state: RefCell<TState>,
    pub name: Option<String>,
    pub query: Option<String>,
}

impl std::fmt::Debug for Thunk {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "<thunk {}>", self.name.clone().unwrap_or_default())
    }
}

thread_local! {
    static DEPTH: Cell<usize> = const { Cell::new(0) };
    /// いま求めているステップ（クエリ名, ステップ名）。navi_m._STEP
    static STEP: RefCell<Option<(String, String)>> = const { RefCell::new(None) };
}

/// 入れ子の評価の深さの上限。Python は RecursionError で落ちる深さ（式の入れ子・再帰）。ここは先に Unsupported を返す。
pub const MAX_DEPTH: usize = 120;

pub struct DepthGuard;

impl DepthGuard {
    pub fn enter() -> R<DepthGuard> {
        let d = DEPTH.with(|c| {
            c.set(c.get() + 1);
            c.get()
        });
        if d > MAX_DEPTH {
            DEPTH.with(|c| c.set(c.get() - 1));
            return Err(EvalErr::Unsupported);
        }
        Ok(DepthGuard)
    }
}

impl Drop for DepthGuard {
    fn drop(&mut self) {
        DEPTH.with(|c| c.set(c.get().saturating_sub(1)));
    }
}

impl Thunk {
    pub fn new(f: impl FnOnce() -> R<Value> + 'static, name: Option<&str>, query: Option<&str>) -> Rc<Thunk> {
        Rc::new(Thunk { state: RefCell::new(TState::Pending(Box::new(f))), name: name.map(String::from), query: query.map(String::from) })
    }

    pub fn get(&self) -> R<Value> {
        let pending = {
            let mut st = self.state.borrow_mut();
            match &*st {
                TState::Done(v) => return Ok(v.clone()),
                TState::Failed(e) => return Err(EvalErr::M(e.clone())),
                TState::Running => {
                    return Err(EvalErr::M(MErr::new(match &self.name {
                        Some(n) => format!("「{n}」が自分自身を参照しています（循環参照）"),
                        None => "循環参照です".to_string(),
                    })))
                }
                TState::Pending(_) => {}
            }
            std::mem::replace(&mut *st, TState::Running)
        };
        let TState::Pending(f) = pending else { return Err(EvalErr::Unsupported) };
        let _guard = DepthGuard::enter()?;
        // 名前と属するクエリがあり、同じ名前でなければ、求めている間のステップとして覚える（誤りのセルが、もとの場所を残すため）
        let prev = STEP.with(|s| {
            let set = matches!((&self.name, &self.query), (Some(n), Some(q)) if n != q);
            if set {
                s.replace(Some((self.query.clone().unwrap_or_default(), self.name.clone().unwrap_or_default())))
            } else {
                s.borrow().clone()
            }
        });
        let restore = prev;
        let r = f().and_then(|v| force(&v));
        STEP.with(|s| *s.borrow_mut() = restore);
        match r {
            Ok(v) => {
                *self.state.borrow_mut() = TState::Done(v.clone());
                Ok(v)
            }
            Err(EvalErr::M(e)) => {
                {
                    // どこで起きたかは、最初に気づいたステップが書く（クエリそのものの Thunk はクエリ名だけ）
                    let mut d = e.0.borrow_mut();
                    let step_named = self.name.is_some() && self.name != self.query;
                    if step_named && d.step.is_none() {
                        d.step = self.name.clone();
                        d.query = self.query.clone();
                    } else if self.query.is_some() && d.query.is_none() {
                        d.query = self.query.clone();
                    }
                }
                *self.state.borrow_mut() = TState::Failed(e.clone());
                Err(EvalErr::M(e))
            }
            Err(EvalErr::Unsupported) => Err(EvalErr::Unsupported),
        }
    }
}

#[derive(Debug, Clone)]
pub enum Value {
    Null,
    Bool(bool),
    Int(i128),
    Float(f64),
    Text(String),
    List(Vec<Value>),
    Record(MRecord),
    Type(MType),
    Function(Rc<MFunction>),
    Lazy(Rc<Thunk>),
    /// 日付（年 1〜9999）
    Date(chrono::NaiveDate),
    /// 日時（タイムゾーンなし。1 マイクロ秒の細かさ）
    DateTime(chrono::NaiveDateTime),
    /// タイムゾーン付きの日時（局所の日時と、UTC からのずれの秒）
    DateTimeZone(chrono::NaiveDateTime, i32),
    /// 時刻
    Time(chrono::NaiveTime),
    /// 期間（マイクロ秒。Python の timedelta と同じく日数は 999999999 まで）
    Duration(i128),
    /// テーブル（列名・行・列の型）
    Table(Rc<MTable>),
    /// テーブルのセルに入った誤り（触ったときに初めて誤りになる。navi_m.ErrorCell）
    ErrorCell(MErr),
    /// バイナリ（navi_msource.MBinary）。中身のバイト列か、ファイルの場所（読むときに初めて読む）
    Binary(Rc<MBinary>),
}

/// バイナリの値。ファイルの場所だけを持ち、中身は読むときに初めて読む（フォルダーの全ファイルを先に読まない）。
#[derive(Debug)]
pub struct MBinary {
    pub path: Option<String>,
    data: RefCell<Option<Rc<Vec<u8>>>>,
}

impl MBinary {
    pub fn from_data(data: Vec<u8>) -> MBinary {
        MBinary { path: None, data: RefCell::new(Some(Rc::new(data))) }
    }

    pub fn from_path(path: String) -> MBinary {
        MBinary { path: Some(path), data: RefCell::new(None) }
    }

    /// 中身のバイト列。ファイルが読めなければ、理由（使用中・アクセス拒否など）つきの誤り。
    pub fn data(&self) -> R<Rc<Vec<u8>>> {
        if let Some(d) = self.data.borrow().as_ref() {
            return Ok(d.clone());
        }
        let path = self.path.as_ref().ok_or(EvalErr::Unsupported)?;
        // 一覧にした後で開く物（Folder.Files の [Content]）も、開く直前に確かめる
        crate::fence::check(path).map_err(|e| EvalErr::M(MErr::with_reason(e, "DataSource.Error", path)))?;
        let d = Rc::new(std::fs::read(path).map_err(|e| unreadable("ファイル", path, &e))?);
        *self.data.borrow_mut() = Some(d.clone());
        Ok(d)
    }
}

/// 読めなかったファイル・フォルダーの誤り。理由の文は、公開先を差し替えられないときと同じ物を使う（使用中の WinError 32 など）。
pub(super) fn unreadable(what: &str, path: &str, e: &std::io::Error) -> EvalErr {
    let why = crate::publish::busy_reason(Some(e));
    EvalErr::M(MErr::with_reason(format!("{what}を読めませんでした: {path}（{why}）"), "DataSource.Error", path))
}

/// テーブル（navi_m.MTable）。値は求めずにそのまま持つ（誤りのセルも持てる）。
#[derive(Debug, Clone, PartialEq)]
pub struct MTable {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Value>>,
    pub types: Vec<Option<MType>>,
}

impl MTable {
    /// MTable(columns, rows, types)。列名が重なれば誤り。types が短ければ any（None）で埋め、長ければ切る。
    pub fn new(columns: Vec<String>, rows: Vec<Vec<Value>>, types: Option<Vec<Option<MType>>>) -> R<MTable> {
        let mut types = types.unwrap_or_default();
        types.resize(columns.len(), None);
        let mut dup: Vec<&String> = columns.iter().filter(|c| columns.iter().filter(|d| d == c).count() > 1).collect();
        dup.sort();
        dup.dedup();
        if !dup.is_empty() {
            let shown: Vec<&str> = dup.iter().take(5).map(|s| s.as_str()).collect();
            return merr(format!("列名が重なっています: {}", shown.join(", ")));
        }
        Ok(MTable { columns, rows, types })
    }

    pub fn index(&self, name: &str) -> Option<usize> {
        self.columns.iter().position(|c| c == name)
    }

    /// MTable.col: 列の位置。無ければ誤り（詳細は {Column: 名前}）。
    pub fn col(&self, name: &str) -> R<usize> {
        match self.index(name) {
            Some(i) => Ok(i),
            None => Err(EvalErr::M(MErr::with_detail(format!("テーブルの列「{name}」が見つかりませんでした。"), "Column", name))),
        }
    }

    /// MTable.record: 行をレコードに（値はそのまま）。
    pub fn record(&self, row: &[Value]) -> MRecord {
        MRecord { names: self.columns.clone(), vals: row.to_vec() }
    }
}

impl PartialEq for Value {
    fn eq(&self, other: &Value) -> bool {
        match (self, other) {
            (Value::Null, Value::Null) => true,
            (Value::Bool(a), Value::Bool(b)) => a == b,
            (Value::Int(a), Value::Int(b)) => a == b,
            (Value::Float(a), Value::Float(b)) => a == b,
            (Value::Text(a), Value::Text(b)) => a == b,
            (Value::List(a), Value::List(b)) => a == b,
            (Value::Record(a), Value::Record(b)) => a == b,
            (Value::Type(a), Value::Type(b)) => a == b,
            (Value::Function(a), Value::Function(b)) => Rc::ptr_eq(a, b),
            (Value::Lazy(a), Value::Lazy(b)) => Rc::ptr_eq(a, b),
            (Value::Date(a), Value::Date(b)) => a == b,
            (Value::DateTime(a), Value::DateTime(b)) => a == b,
            (Value::DateTimeZone(a, p), Value::DateTimeZone(b, q)) => a == b && p == q,
            (Value::Time(a), Value::Time(b)) => a == b,
            (Value::Duration(a), Value::Duration(b)) => a == b,
            (Value::Table(a), Value::Table(b)) => Rc::ptr_eq(a, b) || **a == **b,
            (Value::ErrorCell(a), Value::ErrorCell(b)) => a == b,
            _ => false,
        }
    }
}

/// force: 遅延の値を、ふつうの値にする。
pub fn force(v: &Value) -> R<Value> {
    match v {
        Value::Lazy(t) => t.get(),
        Value::ErrorCell(e) => Err(EvalErr::M(e.clone())),
        other => Ok(other.clone()),
    }
}
