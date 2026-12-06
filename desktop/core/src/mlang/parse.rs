//! M 言語の構文解析（lib/navi_m.py の Parser と同じ）。式の木は、Python の tuple の木と同じ並びで持つ
//! （突き合わせの試験が、同じ並びの JSON にして比べる。Node::to_json）。
//!
//! 深すぎる入れ子は、Python は RecursionError で落ちる。ここは一定の深さで Unsupported を返す（Python に回す前提）。

use super::lex::{tokenize, LexErr, Num, Tok, Val};
use crate::pychar;
use serde_json::{json, Value};

const MAX_DEPTH: usize = 300;

pub const PRIMITIVE_TYPES: [&str; 18] = [
    "any",
    "anynonnull",
    "binary",
    "date",
    "datetime",
    "datetimezone",
    "duration",
    "function",
    "list",
    "logical",
    "none",
    "null",
    "number",
    "record",
    "table",
    "text",
    "time",
    "type",
];

/// 型の値（navi_m.MType）。
#[derive(Debug, Clone, PartialEq)]
pub struct MType {
    pub kind: String,
    pub nullable: bool,
    pub facet: Option<String>,
    pub fields: Option<Vec<(String, MType)>>,
    pub item: Option<Box<MType>>,
    pub open: bool,
}

impl MType {
    pub fn new(kind: &str) -> MType {
        MType { kind: kind.into(), nullable: false, facet: None, fields: None, item: None, open: false }
    }

    /// MType.name()（nullable の接頭辞と、Int64.Type などの名前）。
    pub fn name(&self) -> String {
        let base = match &self.facet {
            Some(f) => format!("{f}.Type"),
            None => self.kind.clone(),
        };
        let nullable = self.nullable && self.kind != "any" && self.kind != "null";
        format!("{}{base}", if nullable { "nullable " } else { "" })
    }

    pub fn to_json(&self) -> Value {
        json!({"kind": self.kind, "nullable": self.nullable, "facet": self.facet,
               "fields": self.fields.as_ref().map(|f| f.iter().map(|(n, t)| json!([n, t.to_json()])).collect::<Vec<_>>()),
               "item": self.item.as_ref().map(|t| t.to_json()), "open": self.open})
    }
}

/// Int64.Type などの名前の型（navi_m._NAMED_TYPES。式の中でも型の中でも同じものを指す）。
pub fn named_type(name: &str) -> Option<MType> {
    const NUMBER: [&str; 11] =
        ["Int64", "Int32", "Int16", "Int8", "Byte", "Currency", "Percentage", "Decimal", "Double", "Single", "Number"];
    const KINDS: [(&str, &str); 19] = [
        ("Text", "text"),
        ("Date", "date"),
        ("DateTime", "datetime"),
        ("DateTimeZone", "datetimezone"),
        ("Time", "time"),
        ("Duration", "duration"),
        ("Logical", "logical"),
        ("Binary", "binary"),
        ("List", "list"),
        ("Record", "record"),
        ("Table", "table"),
        ("Function", "function"),
        ("Type", "type"),
        ("Any", "any"),
        ("Null", "null"),
        ("None", "none"),
        ("Character", "text"),
        ("Guid", "text"),
        ("Uri", "text"),
    ];
    let base = name.strip_suffix(".Type")?;
    if let Some(n) = NUMBER.iter().find(|n| **n == base) {
        let mut t = MType::new("number");
        t.facet = (*n != "Number").then(|| (*n).to_string());
        return Some(t);
    }
    if base == "Password" {
        return Some(MType::new("text"));
    }
    KINDS.iter().find(|(n, _)| *n == base).map(|(_, k)| MType::new(k))
}

#[derive(Debug, Clone, PartialEq)]
pub enum Const {
    Null,
    Bool(bool),
    Num(Num),
    Text(String),
    Type(MType),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Param {
    pub name: String,
    pub optional: bool,
    pub ty: Option<Box<Node>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Bind {
    pub name: String,
    pub expr: Node,
    /// (名前の始まり, 式の始まり, 式の終わり)
    pub span: (usize, usize, usize),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Member {
    pub name: String,
    pub expr: Node,
    pub text: String,
    pub offset: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ListItem {
    One(Node),
    Range(Node, Node),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    Section(Vec<Member>),
    Const(Const),
    Id(String, usize),
    Let(Vec<Bind>, Box<Node>),
    If(Box<Node>, Box<Node>, Box<Node>),
    /// 関数。タグは each のとき Some("each")
    Fn(Vec<Param>, Box<Node>, Option<&'static str>),
    Error(Box<Node>),
    Try(Box<Node>, Option<Box<Node>>, Option<Box<Node>>),
    Coalesce(Box<Node>, Box<Node>),
    Or(Box<Node>, Box<Node>),
    And(Box<Node>, Box<Node>),
    Is(Box<Node>, Box<Node>),
    As(Box<Node>, Box<Node>),
    Bin(String, Box<Node>, Box<Node>),
    Meta(Box<Node>, Box<Node>),
    Neg(Box<Node>),
    Pos(Box<Node>),
    Not(Box<Node>),
    Item(Box<Node>, Box<Node>, bool),
    Proj(Option<Box<Node>>, Vec<String>, bool),
    Field(Option<Box<Node>>, String, bool),
    Call(Box<Node>, Vec<Node>),
    List(Vec<ListItem>),
    Record(Vec<(String, Node)>),
    Nullable(Box<Node>),
}

fn b(n: &Node) -> Value {
    n.to_json()
}

fn bb(n: &Option<Box<Node>>) -> Value {
    n.as_ref().map_or(Value::Null, |x| x.to_json())
}

impl Const {
    pub fn to_json(&self) -> Value {
        match self {
            Const::Null => Value::Null,
            Const::Bool(v) => json!(v),
            Const::Text(s) => json!(s),
            Const::Num(Num::Int(i)) => json!({"i": i.to_string()}),
            Const::Num(Num::Big(d)) => json!({"i": d}),
            Const::Num(Num::Float(f)) => json!({"f": format!("{:016x}", f.to_bits())}),
            Const::Type(t) => json!({"type": t.to_json()}),
        }
    }
}

impl Node {
    /// Python の tuple の木と同じ並びの JSON。
    pub fn to_json(&self) -> Value {
        match self {
            Node::Section(ms) => {
                json!(["section", ms.iter().map(|m| json!([m.name, m.expr.to_json(), m.text, m.offset])).collect::<Vec<_>>()])
            }
            Node::Const(c) => json!(["const", c.to_json()]),
            Node::Id(n, p) => json!(["id", n, p]),
            Node::Let(bs, body) => {
                json!([
                    "let",
                    bs.iter().map(|x| json!([x.name, x.expr.to_json(), [x.span.0, x.span.1, x.span.2]])).collect::<Vec<_>>(),
                    b(body)
                ])
            }
            Node::If(c, x, y) => json!(["if", b(c), b(x), b(y)]),
            Node::Fn(ps, body, tag) => json!([
                "fn",
                ps.iter().map(|p| json!([p.name, p.optional, p.ty.as_ref().map(|t| t.to_json())])).collect::<Vec<_>>(),
                Value::Null,
                b(body),
                tag
            ]),
            Node::Error(e) => json!(["error", b(e)]),
            Node::Try(e, o, c) => json!(["try", b(e), bb(o), bb(c)]),
            Node::Coalesce(x, y) => json!(["coalesce", b(x), b(y)]),
            Node::Or(x, y) => json!(["or", b(x), b(y)]),
            Node::And(x, y) => json!(["and", b(x), b(y)]),
            Node::Is(x, y) => json!(["is", b(x), b(y)]),
            Node::As(x, y) => json!(["as", b(x), b(y)]),
            Node::Bin(op, x, y) => json!(["bin", op, b(x), b(y)]),
            Node::Meta(x, y) => json!(["meta", b(x), b(y)]),
            Node::Neg(x) => json!(["neg", b(x)]),
            Node::Pos(x) => json!(["pos", b(x)]),
            Node::Not(x) => json!(["not", b(x)]),
            Node::Item(x, k, q) => json!(["item", b(x), b(k), q]),
            Node::Proj(x, names, q) => json!(["proj", bb(x), names, q]),
            Node::Field(x, name, q) => json!(["field", bb(x), name, q]),
            Node::Call(f, args) => json!(["call", b(f), args.iter().map(Node::to_json).collect::<Vec<_>>()]),
            Node::List(items) => json!([
                "list",
                items
                    .iter()
                    .map(|i| match i {
                        ListItem::One(n) => n.to_json(),
                        ListItem::Range(x, y) => json!(["range", x.to_json(), y.to_json()]),
                    })
                    .collect::<Vec<_>>()
            ]),
            Node::Record(fs) => json!(["record", fs.iter().map(|(n, e)| json!([n, e.to_json()])).collect::<Vec<_>>()]),
            Node::Nullable(x) => json!(["nullable", b(x)]),
        }
    }
}

type R<T> = Result<T, LexErr>;

fn bx(n: Node) -> Box<Node> {
    Box::new(n)
}

pub struct Parser {
    src: Vec<char>,
    toks: Vec<Tok>,
    i: usize,
    depth: usize,
}

fn is_open(v: &str) -> bool {
    matches!(v, "(" | "[" | "{")
}

fn is_close(v: &str) -> bool {
    matches!(v, ")" | "]" | "}")
}

impl Parser {
    pub fn new(source: &str) -> R<Parser> {
        Ok(Parser { src: source.chars().collect(), toks: tokenize(source)?, i: 0, depth: 0 })
    }

    // ---- 字句の読み進め ----
    fn peek(&self, k: usize) -> &Tok {
        &self.toks[(self.i + k).min(self.toks.len() - 1)]
    }

    fn next(&mut self) -> Tok {
        let t = self.toks[self.i].clone();
        if t.kind != "eof" {
            self.i += 1;
        }
        t
    }

    fn sval(t: &Tok) -> &str {
        match &t.value {
            Val::Str(s) => s,
            _ => "",
        }
    }

    fn at(&self, kind: &str, value: Option<&str>, k: usize) -> bool {
        let t = self.peek(k);
        t.kind == kind && value.is_none_or(|v| matches!(&t.value, Val::Str(s) if s == v))
    }

    fn at_op(&self, v: &str, k: usize) -> bool {
        self.at("op", Some(v), k)
    }

    fn at_kw(&self, v: &str) -> bool {
        self.at("kw", Some(v), 0)
    }

    fn take_op(&mut self, v: &str) -> bool {
        let hit = self.at_op(v, 0);
        if hit {
            self.next();
        }
        hit
    }

    fn describe(&self) -> String {
        let t = self.peek(0);
        if t.kind == "eof" {
            "式の終わり".into()
        } else {
            self.src[t.start..t.end].iter().collect()
        }
    }

    fn fail<T>(&self, message: &str) -> R<T> {
        self.fail_at(self.peek(0).start, message)
    }

    fn fail_at<T>(&self, pos: usize, message: &str) -> R<T> {
        let line = self.src[..pos].iter().filter(|&&c| c == '\n').count() + 1;
        let col = pos - self.src[..pos].iter().rposition(|&c| c == '\n').map_or(0, |i| i + 1) + 1;
        Err(LexErr::Syntax { message: message.into(), line, col })
    }

    fn expect_op(&mut self, v: &str, what: Option<&str>) -> R<()> {
        if !self.take_op(v) {
            let tail = what.map(|w| format!("（{w}）")).unwrap_or_default();
            return self.fail(&format!("「{v}」が要るところに「{}」があります{tail}", self.describe()));
        }
        Ok(())
    }

    fn expect_kw(&mut self, v: &str) -> R<()> {
        if !self.at_kw(v) {
            return self.fail(&format!("「{v}」が要るところに「{}」があります", self.describe()));
        }
        self.next();
        Ok(())
    }

    fn enter(&mut self) -> R<()> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(LexErr::Unsupported);
        }
        Ok(())
    }

    // ---- 文書 ----
    pub fn parse_document(&mut self) -> R<Node> {
        if self.at_kw("section") {
            return self.parse_section();
        }
        let e = self.parse_expression()?;
        if !self.at("eof", None, 0) {
            return self.fail(&format!("式の終わりのあとに「{}」が続いています（カンマや括弧の数を確かめてください）", self.describe()));
        }
        Ok(e)
    }

    fn parse_section(&mut self) -> R<Node> {
        self.expect_kw("section")?;
        if self.at("id", None, 0) || self.at("qid", None, 0) {
            self.next();
        }
        self.expect_op(";", None)?;
        let mut members = Vec::new();
        while !self.at("eof", None, 0) {
            if self.at_op("[", 0) {
                // 属性 [ … ] は読み飛ばす
                let mut depth = 0i64;
                loop {
                    let t = self.next();
                    if t.kind == "eof" {
                        return self.fail("[ が閉じていません");
                    }
                    if t.kind == "op" && Self::sval(&t) == "[" {
                        depth += 1;
                    } else if t.kind == "op" && Self::sval(&t) == "]" {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                }
            }
            if self.at_kw("shared") {
                self.next();
            }
            let name = self.parse_name("クエリの名前")?;
            self.expect_op("=", None)?;
            let start = self.peek(0).start; // 式の文字は = のあとから（名前を含めると、取り出した式が自分を参照する）
            let e = self.parse_expression()?;
            let end = self.peek(0).start;
            self.expect_op(";", Some("section の各クエリは ; で終わります"))?;
            let raw: Vec<char> = self.src[start..end].to_vec();
            let lead = raw.iter().take_while(|&&c| pychar::isspace(c)).count();
            let text: String = raw.iter().collect::<String>().trim_matches(pychar::isspace).to_string();
            members.push(Member { name, expr: e, text, offset: start + lead });
        }
        Ok(Node::Section(members))
    }

    fn parse_name(&mut self, what: &str) -> R<String> {
        let t = self.peek(0).clone();
        if t.kind == "id" || t.kind == "qid" {
            self.next();
            return Ok(Self::sval(&t).to_string());
        }
        if t.kind == "kw" && matches!(Self::sval(&t), "shared" | "section" | "catch") {
            self.next();
            return Ok(Self::sval(&t).to_string());
        }
        self.fail(&format!("{what}が要るところに「{}」があります", self.describe()))
    }

    // ---- 式 ----
    pub fn parse_expression(&mut self) -> R<Node> {
        self.enter()?;
        let r = self.parse_expression_inner();
        self.depth -= 1;
        r
    }

    fn parse_expression_inner(&mut self) -> R<Node> {
        let t = self.peek(0).clone();
        if t.kind == "kw" {
            match Self::sval(&t) {
                "let" => return self.parse_let(),
                "if" => return self.parse_if(),
                "each" => {
                    self.next();
                    let body = self.parse_expression()?;
                    return Ok(Node::Fn(vec![Param { name: "_".into(), optional: false, ty: None }], bx(body), Some("each")));
                }
                "error" => {
                    self.next();
                    return Ok(Node::Error(bx(self.parse_expression()?)));
                }
                "try" => return self.parse_try(),
                _ => {}
            }
        }
        if t.kind == "op" && Self::sval(&t) == "(" && self.function_ahead() {
            return self.parse_function();
        }
        self.parse_coalesce()
    }

    fn parse_let(&mut self) -> R<Node> {
        self.expect_kw("let")?;
        let mut binds = Vec::new();
        loop {
            let t = self.peek(0).clone();
            let name = self.parse_name("ステップの名前")?;
            self.expect_op("=", Some(&format!("ステップ「{name}」")))?;
            let e_start = self.peek(0).start;
            let e = self.parse_expression()?;
            binds.push(Bind { name: name.clone(), expr: e, span: (t.start, e_start, self.toks[self.i - 1].end) });
            if self.take_op(",") {
                continue;
            }
            if self.at_kw("in") {
                break;
            }
            return self.fail(&format!("ステップ「{name}」のあとに「,」か「in」が要るところに「{}」があります", self.describe()));
        }
        self.expect_kw("in")?;
        Ok(Node::Let(binds, bx(self.parse_expression()?)))
    }

    fn parse_if(&mut self) -> R<Node> {
        self.expect_kw("if")?;
        let c = self.parse_expression()?;
        self.expect_kw("then")?;
        let a = self.parse_expression()?;
        self.expect_kw("else")?;
        Ok(Node::If(bx(c), bx(a), bx(self.parse_expression()?)))
    }

    fn parse_try(&mut self) -> R<Node> {
        self.expect_kw("try")?;
        let e = self.parse_expression()?;
        if self.at_kw("otherwise") {
            self.next();
            return Ok(Node::Try(bx(e), Some(bx(self.parse_expression()?)), None));
        }
        if self.at_kw("catch") {
            self.next();
            if !self.function_ahead() {
                return self.fail("catch のあとには (e) => … の形の関数を書きます");
            }
            return Ok(Node::Try(bx(e), None, Some(bx(self.parse_function()?))));
        }
        Ok(Node::Try(bx(e), None, None))
    }

    /// いまの ( が関数の引数の並びか（対になる ) のあとに => か as … => が来るか）。
    fn function_ahead(&self) -> bool {
        if !self.at_op("(", 0) {
            return false;
        }
        let (mut depth, mut k) = (0i64, 0usize);
        loop {
            let t = self.peek(k);
            if t.kind == "eof" {
                return false;
            }
            if t.kind == "op" {
                let v = Self::sval(t);
                if is_open(v) {
                    depth += 1;
                } else if is_close(v) {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
            }
            k += 1;
        }
        let nx = self.peek(k + 1);
        if nx.kind == "op" && Self::sval(nx) == "=>" {
            return true;
        }
        if nx.kind == "kw" && Self::sval(nx) == "as" {
            let mut j = k + 2;
            if self.peek(j).kind == "id" && Self::sval(self.peek(j)) == "nullable" {
                j += 1;
            }
            return self.peek(j + 1).kind == "op" && Self::sval(self.peek(j + 1)) == "=>";
        }
        false
    }

    fn parse_function(&mut self) -> R<Node> {
        self.expect_op("(", None)?;
        let mut params = Vec::new();
        if !self.at_op(")", 0) {
            loop {
                let mut optional = false;
                if self.at("id", Some("optional"), 0) && matches!(self.peek(1).kind, "id" | "qid") {
                    self.next();
                    optional = true;
                }
                let name = self.parse_name("引数の名前")?;
                let mut ty = None;
                if self.at_kw("as") {
                    self.next();
                    ty = Some(bx(self.parse_type_ref()?));
                }
                params.push(Param { name, optional, ty });
                if !self.take_op(",") {
                    break;
                }
            }
        }
        self.expect_op(")", None)?;
        if self.at_kw("as") {
            self.next();
            self.parse_type_ref()?;
        }
        self.expect_op("=>", None)?;
        Ok(Node::Fn(params, bx(self.parse_expression()?), None))
    }

    fn parse_coalesce(&mut self) -> R<Node> {
        let a = self.parse_or()?;
        if self.take_op("??") {
            self.enter()?;
            let r = self.parse_coalesce();
            self.depth -= 1;
            return Ok(Node::Coalesce(bx(a), bx(r?)));
        }
        Ok(a)
    }

    fn parse_or(&mut self) -> R<Node> {
        let mut a = self.parse_and()?;
        while self.at_kw("or") {
            self.next();
            a = Node::Or(bx(a), bx(self.parse_and()?));
        }
        Ok(a)
    }

    fn parse_and(&mut self) -> R<Node> {
        let mut a = self.parse_is()?;
        while self.at_kw("and") {
            self.next();
            a = Node::And(bx(a), bx(self.parse_is()?));
        }
        Ok(a)
    }

    fn parse_is(&mut self) -> R<Node> {
        let mut a = self.parse_as()?;
        while self.at_kw("is") {
            self.next();
            a = Node::Is(bx(a), bx(self.parse_type_ref()?));
        }
        Ok(a)
    }

    fn parse_as(&mut self) -> R<Node> {
        let mut a = self.parse_eq()?;
        while self.at_kw("as") {
            self.next();
            a = Node::As(bx(a), bx(self.parse_type_ref()?));
        }
        Ok(a)
    }

    fn binary(&mut self, ops: &[&str], sub: fn(&mut Parser) -> R<Node>) -> R<Node> {
        let mut a = sub(self)?;
        while self.at("op", None, 0) && ops.contains(&Self::sval(self.peek(0))) {
            let op = Self::sval(&self.next()).to_string();
            a = Node::Bin(op, bx(a), bx(sub(self)?));
        }
        Ok(a)
    }

    fn parse_eq(&mut self) -> R<Node> {
        self.binary(&["=", "<>"], Parser::parse_rel)
    }

    fn parse_rel(&mut self) -> R<Node> {
        self.binary(&["<", ">", "<=", ">="], Parser::parse_add)
    }

    fn parse_add(&mut self) -> R<Node> {
        self.binary(&["+", "-", "&"], Parser::parse_mul)
    }

    fn parse_mul(&mut self) -> R<Node> {
        self.binary(&["*", "/"], Parser::parse_meta)
    }

    fn parse_meta(&mut self) -> R<Node> {
        let mut a = self.parse_unary()?;
        while self.at_kw("meta") {
            self.next();
            a = Node::Meta(bx(a), bx(self.parse_unary()?));
        }
        Ok(a)
    }

    fn parse_unary(&mut self) -> R<Node> {
        self.enter()?;
        let r = self.parse_unary_inner();
        self.depth -= 1;
        r
    }

    fn parse_unary_inner(&mut self) -> R<Node> {
        let t = self.peek(0).clone();
        let v = Self::sval(&t).to_string();
        if t.kind == "op" && (v == "+" || v == "-") {
            self.next();
            let e = self.parse_unary()?;
            return Ok(if v == "-" { Node::Neg(bx(e)) } else { Node::Pos(bx(e)) });
        }
        if t.kind == "kw" {
            match v.as_str() {
                "not" => {
                    self.next();
                    return Ok(Node::Not(bx(self.parse_unary()?)));
                }
                "type" => {
                    self.next();
                    return Ok(Node::Const(Const::Type(self.parse_type_expr()?)));
                }
                "let" | "if" | "each" | "error" | "try" => return self.parse_expression(),
                _ => {}
            }
        }
        if t.kind == "op" && v == "(" && self.function_ahead() {
            return self.parse_function();
        }
        self.parse_postfix()
    }

    fn parse_postfix(&mut self) -> R<Node> {
        let mut e = self.parse_primary()?;
        loop {
            if self.at_op("{", 0) {
                self.next();
                let key = self.parse_expression()?;
                self.expect_op("}", None)?;
                let q = self.take_op("?");
                e = Node::Item(bx(e), bx(key), q);
            } else if self.at_op("[", 0) {
                if self.at_op("[", 1) {
                    let names = self.parse_projection()?;
                    let q = self.take_op("?");
                    e = Node::Proj(Some(bx(e)), names, q);
                } else {
                    self.next();
                    let name = self.parse_general_name(&["]"])?;
                    self.expect_op("]", None)?;
                    let q = self.take_op("?");
                    e = Node::Field(Some(bx(e)), name, q);
                }
            } else if self.at_op("(", 0) {
                self.next();
                let mut args = Vec::new();
                if !self.at_op(")", 0) {
                    loop {
                        args.push(self.parse_expression()?);
                        if !self.take_op(",") {
                            break;
                        }
                    }
                }
                self.expect_op(")", Some("関数の引数の終わり"))?;
                e = Node::Call(bx(e), args);
            } else {
                return Ok(e);
            }
        }
    }

    fn parse_projection(&mut self) -> R<Vec<String>> {
        self.expect_op("[", None)?;
        let mut names = Vec::new();
        loop {
            self.expect_op("[", None)?;
            names.push(self.parse_general_name(&["]"])?);
            self.expect_op("]", None)?;
            if !self.take_op(",") {
                break;
            }
        }
        self.expect_op("]", None)?;
        Ok(names)
    }

    /// [ ] の中の名前（空白・ドットを含んでよい: [Date accessed]・[Source.Name]）。元の綴りのまま取る。
    fn parse_general_name(&mut self, stops: &[&str]) -> R<String> {
        let t = self.peek(0).clone();
        if t.kind == "qid" {
            self.next();
            return Ok(Self::sval(&t).to_string());
        }
        let (mut first, mut last): (Option<Tok>, Option<Tok>) = (None, None);
        loop {
            let t = self.peek(0).clone();
            let v = Self::sval(&t);
            if t.kind == "eof" || (t.kind == "op" && stops.contains(&v)) {
                break;
            }
            if t.kind == "op" && matches!(v, "," | "[" | "]" | "{" | "}") && !stops.contains(&v) {
                break;
            }
            if first.is_none() {
                first = Some(t.clone());
            }
            last = Some(t);
            self.next();
        }
        match (first, last) {
            (Some(f), Some(l)) => {
                let raw: String = self.src[f.start..l.end].iter().collect();
                Ok(raw.trim_matches(pychar::isspace).to_string())
            }
            _ => self.fail(&format!("名前が要るところに「{}」があります", self.describe())),
        }
    }

    /// [ のあと、] より先に = が来るならレコードの書き方、来なければ _ のフィールド。
    fn record_ahead(&self) -> bool {
        let (mut depth, mut k) = (0i64, 1usize);
        loop {
            let t = self.peek(k);
            if t.kind == "eof" {
                return false;
            }
            if t.kind == "op" {
                let v = Self::sval(t);
                if is_open(v) {
                    depth += 1;
                } else if v == ")" || v == "}" {
                    depth -= 1;
                } else if v == "]" {
                    if depth == 0 {
                        return false;
                    }
                    depth -= 1;
                } else if (v == "=" || v == ",") && depth == 0 {
                    return true;
                }
            }
            k += 1;
        }
    }

    fn parse_primary(&mut self) -> R<Node> {
        let t = self.peek(0).clone();
        let v = Self::sval(&t).to_string();
        match t.kind {
            "num" | "text" => {
                self.next();
                return Ok(Node::Const(match &t.value {
                    Val::Num(n) => Const::Num(n.clone()),
                    _ => Const::Text(v),
                }));
            }
            "kw" => match v.as_str() {
                "true" | "false" => {
                    self.next();
                    return Ok(Node::Const(Const::Bool(v == "true")));
                }
                "null" => {
                    self.next();
                    return Ok(Node::Const(Const::Null));
                }
                _ => {}
            },
            "id" | "qid" => {
                self.next();
                return Ok(Node::Id(v, t.start));
            }
            "op" => match v.as_str() {
                "@" => {
                    self.next();
                    return Ok(Node::Id(self.parse_name("名前")?, t.start));
                }
                "(" => {
                    self.next();
                    let e = self.parse_expression()?;
                    self.expect_op(")", Some("括弧の終わり"))?;
                    return Ok(e);
                }
                "{" => return self.parse_list(),
                "[" => {
                    if self.at_op("[", 1) {
                        let names = self.parse_projection()?;
                        let q = self.take_op("?");
                        return Ok(Node::Proj(None, names, q));
                    }
                    if self.at_op("]", 1) {
                        self.next();
                        self.next();
                        return Ok(Node::Record(vec![]));
                    }
                    if self.record_ahead() {
                        return self.parse_record();
                    }
                    self.next();
                    let name = self.parse_general_name(&["]"])?;
                    self.expect_op("]", None)?;
                    let q = self.take_op("?");
                    return Ok(Node::Field(None, name, q));
                }
                "..." => {
                    self.next();
                    return Ok(Node::Error(bx(Node::Const(Const::Text("まだ書かれていない式（...）です".into())))));
                }
                _ => {}
            },
            _ => {}
        }
        self.fail(&format!("ここに「{}」は書けません", self.describe()))
    }

    fn parse_list(&mut self) -> R<Node> {
        self.expect_op("{", None)?;
        let mut items = Vec::new();
        if !self.at_op("}", 0) {
            loop {
                let a = self.parse_expression()?;
                if self.take_op("..") {
                    items.push(ListItem::Range(a, self.parse_expression()?));
                } else {
                    items.push(ListItem::One(a));
                }
                if !self.take_op(",") {
                    break;
                }
            }
        }
        self.expect_op("}", Some("リストの終わり"))?;
        Ok(Node::List(items))
    }

    fn parse_record(&mut self) -> R<Node> {
        self.expect_op("[", None)?;
        let mut fields = Vec::new();
        loop {
            let name = self.parse_general_name(&["="])?;
            self.expect_op("=", Some(&format!("フィールド「{name}」")))?;
            fields.push((name, self.parse_expression()?));
            if !self.take_op(",") {
                break;
            }
        }
        self.expect_op("]", Some("レコードの終わり"))?;
        Ok(Node::Record(fields))
    }

    // ---- 型 ----
    /// as・is のあとの型（nullable 付きの基本の型。ほかは式として読み、評価して型にする）。
    fn parse_type_ref(&mut self) -> R<Node> {
        let mut nullable = false;
        if self.at("id", Some("nullable"), 0) {
            self.next();
            nullable = true;
        }
        let t = self.peek(0).clone();
        if matches!(t.kind, "id" | "kw") && PRIMITIVE_TYPES.contains(&Self::sval(&t)) {
            self.next();
            let mut m = MType::new(Self::sval(&t));
            m.nullable = nullable;
            return Ok(Node::Const(Const::Type(m)));
        }
        let e = self.parse_postfix()?;
        Ok(if nullable { Node::Nullable(bx(e)) } else { e })
    }

    /// type のあとの型。基本の型・nullable・{型}・[a = 型]・table [ … ]・function (…) as 型。
    fn parse_type_expr(&mut self) -> R<MType> {
        self.enter()?;
        let r = self.parse_type_expr_inner();
        self.depth -= 1;
        r
    }

    fn parse_type_expr_inner(&mut self) -> R<MType> {
        let t = self.peek(0).clone();
        let v = Self::sval(&t).to_string();
        if t.kind == "id" && v == "nullable" {
            self.next();
            let mut inner = self.parse_type_expr()?;
            inner.nullable = true; // 名前の型は複製（Rust は値渡し）なので、共有の型を書き換えない
            return Ok(inner);
        }
        if matches!(t.kind, "id" | "kw") && PRIMITIVE_TYPES.contains(&v.as_str()) {
            self.next();
            if v == "table" && self.at_op("[", 0) {
                let rec = self.parse_record_type()?;
                let mut m = MType::new("table");
                m.fields = rec.fields;
                return Ok(m);
            }
            if v == "function" && self.at_op("(", 0) {
                self.skip_balanced()?;
                if self.at_kw("as") {
                    self.next();
                    self.parse_type_expr()?;
                }
                return Ok(MType::new("function"));
            }
            return Ok(MType::new(&v));
        }
        if self.at_op("{", 0) {
            self.next();
            let item = self.parse_type_expr()?;
            self.expect_op("}", None)?;
            let mut m = MType::new("list");
            m.item = Some(Box::new(item));
            return Ok(m);
        }
        if self.at_op("[", 0) {
            return self.parse_record_type();
        }
        if self.at_op("(", 0) {
            self.next();
            let inner = self.parse_type_expr()?;
            self.expect_op(")", None)?;
            return Ok(inner);
        }
        // Int64.Type などの名前。評価しないと分からないので、型の名前だけ見て決める
        if matches!(t.kind, "id" | "qid") {
            self.next();
            return Ok(named_type(&v).unwrap_or_else(|| MType::new("any")));
        }
        self.fail(&format!("型が要るところに「{}」があります", self.describe()))
    }

    fn parse_record_type(&mut self) -> R<MType> {
        self.expect_op("[", None)?;
        let (mut fields, mut open) = (Vec::new(), false);
        if !self.at_op("]", 0) {
            loop {
                if self.at_op("...", 0) {
                    self.next();
                    open = true;
                    break;
                }
                if self.at("id", Some("optional"), 0) && !self.at_op("=", 1) {
                    self.next();
                }
                let name = self.parse_general_name(&["=", ",", "]"])?;
                let mut ft = MType::new("any");
                if self.take_op("=") {
                    ft = self.parse_type_expr()?;
                }
                fields.push((name, ft));
                if !self.take_op(",") {
                    break;
                }
            }
        }
        self.expect_op("]", None)?;
        let mut m = MType::new("record");
        m.fields = Some(fields);
        m.open = open;
        Ok(m)
    }

    fn skip_balanced(&mut self) -> R<()> {
        let mut depth = 0i64;
        loop {
            let t = self.next();
            if t.kind == "eof" {
                return self.fail("括弧が閉じていません");
            }
            if t.kind == "op" {
                let v = Self::sval(&t);
                if is_open(v) {
                    depth += 1;
                } else if is_close(v) {
                    depth -= 1;
                    if depth == 0 {
                        return Ok(());
                    }
                }
            }
        }
    }
}

/// parse: 式の字の並びを、式の木にする。
pub fn parse(src: &str) -> R<Node> {
    Parser::new(src)?.parse_document()
}
