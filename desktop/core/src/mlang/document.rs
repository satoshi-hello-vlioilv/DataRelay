//! クエリの集まり（Power Query の詳細エディターに貼る式。lib/navi_m.py の Query・read_queries・Document）。
//!
//! 貼り付けた文字を、`section` の文書か、`// 名前` の行で区切った複数のクエリか、1 本のクエリに読み分ける。名前・主のクエリ・補助クエリ・
//! 種類（関数・パラメーター・表）・適用したステップ・ステップの場所・足りない名前を答える。評価は eval.rs。

use super::libnames::LIBRARY_NAMES;
use super::parse::{named_type, parse, ListItem, Node};
use super::value::{force, merr, Env, EvalErr, MErr, MRecord, Thunk, Value, R};
use crate::pychar;
use fancy_regex::Regex;
use std::collections::BTreeSet;

pub const INPUT_NAME: &str = "取り出した表";
const EXTERNAL_NAMES: [&str; 1] = [INPUT_NAME];

pub struct Query {
    pub name: String,
    pub text: String,
    pub node: Node,
    /// 式の木の位置の原点（貼り付けた全体の中）。
    pub offset: usize,
    /// この式の文字の始まり（全体の中）。
    pub start: usize,
}

/// 読めなかったときの理由。`Syntax` は Python の MSyntaxError の文字（「N行M文字目: …」つき）。
pub enum DocErr {
    Syntax(String),
    Unsupported,
}

impl From<EvalErr> for DocErr {
    fn from(_: EvalErr) -> DocErr {
        DocErr::Unsupported
    }
}

fn syntax_text(line: usize, col: usize, message: &str) -> String {
    if line > 0 {
        format!("{line}行{col}文字目: {message}")
    } else {
        message.to_string()
    }
}

/// 式を読む（読めなければ、MSyntaxError の文字と何行目・何文字目）。
fn parse_text(text: &str) -> Result<Node, (String, usize, usize)> {
    match parse(text) {
        Ok(n) => Ok(n),
        Err(super::lex::LexErr::Syntax { message, line, col }) => Err((syntax_text(line, col, &message), line, col)),
        Err(_) => Err((String::new(), 0, 0)), // ValueError・Unsupported は呼び元で Unsupported にする
    }
}

fn is_ws(c: char) -> bool {
    pychar::isspace(c)
}

/// `// 名前` の行（行頭）で区切った複数のクエリ（名前・式・式の始まり）。区切りが無ければ None。
fn split_queries(text: &str) -> Option<Vec<(String, String, usize)>> {
    let lines = crate::applog::splitlines(text);
    let mut heads: Vec<(usize, String)> = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        if line.starts_with("//") && !line.starts_with("///") {
            let name = line[2..].trim_matches(is_ws).to_string();
            if !name.is_empty() && !name.starts_with('/') {
                heads.push((i, name));
            }
        }
    }
    if heads.is_empty() {
        return None;
    }
    let lead = lines[..heads[0].0].join("\n");
    if !lead.trim_matches(is_ws).is_empty() {
        return None; // 区切りの前に式があるなら、コメントはただのコメント
    }
    let mut starts = vec![0usize];
    for l in &lines {
        starts.push(starts[starts.len() - 1] + l.chars().count() + 1);
    }
    let mut chunks = Vec::new();
    for (k, (i, name)) in heads.iter().enumerate() {
        let end = heads.get(k + 1).map_or(lines.len(), |h| h.0);
        let raw = lines[i + 1..end].join("\n");
        let body = raw.trim_matches(is_ws).to_string();
        if body.is_empty() {
            continue;
        }
        let lead_ws = raw.chars().take_while(|c| is_ws(*c)).count();
        chunks.push((name.clone(), body, starts[i + 1] + lead_ws));
    }
    (!chunks.is_empty()).then_some(chunks)
}

/// 区切ったクエリの 1 つ目の読めなかった理由（クエリの名前・行・文字・読めなかった理由の文）。
type FirstErr = (String, usize, usize, String);

/// 貼り付けた文字から、クエリの並びを作る。
pub fn read_queries(text: &str, default_name: &str) -> Result<Vec<Query>, DocErr> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let text = text.trim_start_matches('\u{feff}').to_string();
    if text.trim_matches(is_ws).is_empty() {
        return Err(DocErr::Syntax("式がありません。Power Query の詳細エディターの中身を貼り付けてください。".into()));
    }
    let head = text.trim_start_matches(is_ws);
    let rest: Vec<char> = head.chars().skip(7).collect();
    if head.starts_with("section") && (rest.is_empty() || !super::lex::id_part(rest[0])) {
        return match parse_text(&text) {
            Ok(Node::Section(ms)) => {
                Ok(ms.into_iter().map(|m| Query { name: m.name, text: m.text, node: m.expr, offset: 0, start: m.offset }).collect())
            }
            Ok(_) => Err(DocErr::Unsupported),
            Err((m, 0, 0)) if m.is_empty() => Err(DocErr::Unsupported),
            Err((m, _, _)) => Err(DocErr::Syntax(m)),
        };
    }
    if let Some(chunks) = split_queries(&text) {
        let (mut out, mut first_err): (Vec<Query>, Option<FirstErr>) = (Vec::new(), None);
        for (name, body, offset) in &chunks {
            match parse_text(body) {
                Ok(node) => out.push(Query { name: name.clone(), text: body.clone(), node, offset: *offset, start: *offset }),
                Err((m, l, c)) => {
                    if m.is_empty() && l == 0 {
                        return Err(DocErr::Unsupported);
                    }
                    first_err = Some((name.clone(), l, c, m));
                    break;
                }
            }
        }
        if first_err.is_none() {
            let mut dup: BTreeSet<String> = BTreeSet::new();
            for q in &out {
                if out.iter().filter(|x| x.name == q.name).count() > 1 {
                    dup.insert(q.name.clone());
                }
            }
            if !dup.is_empty() {
                return Err(DocErr::Syntax(format!("同じ名前のクエリが2つあります: {}", dup.into_iter().collect::<Vec<_>>().join(", "))));
            }
            return Ok(out);
        }
        // 区切りで分けて読めないときは、全体を 1 本として読んでみる（区切りに見えたのがただのコメントだった）
        return match parse_text(&text) {
            Ok(node) => {
                let name = if chunks.len() == 1 { chunks[0].0.clone() } else { default_name.to_string() };
                Ok(vec![Query { name, text: text.clone(), node, offset: 0, start: 0 }])
            }
            Err((m, 0, 0)) if m.is_empty() => Err(DocErr::Unsupported),
            Err(_) => {
                let (name, l, c, m) = first_err.unwrap_or_default();
                Err(DocErr::Syntax(syntax_text(l, c, &format!("クエリ「{name}」の {m}"))))
            }
        };
    }
    match parse_text(&text) {
        Ok(node) => Ok(vec![Query { name: default_name.to_string(), text, node, offset: 0, start: 0 }]),
        Err((m, 0, 0)) if m.is_empty() => Err(DocErr::Unsupported),
        Err((m, _, _)) => Err(DocErr::Syntax(m)),
    }
}

/// `referenced_names`: 式の中で名前として参照しているもの（Python の汎用の木歩きと同じ）。
/// 名前が `id` の束縛・欄・引数は、Python の木歩きが「id の節」と取り違えて落ちる／飛ばすので、Unsupported。
pub fn referenced_names(node: &Node, acc: &mut BTreeSet<String>) -> R<()> {
    let w = |n: &Node, acc: &mut BTreeSet<String>| referenced_names(n, acc);
    let named = |name: &str| -> R<()> {
        if name == "id" {
            Err(EvalErr::Unsupported)
        } else {
            Ok(())
        }
    };
    match node {
        Node::Section(ms) => {
            for m in ms {
                named(&m.name)?;
                w(&m.expr, acc)?;
            }
        }
        Node::Const(_) => {}
        Node::Id(n, _) => {
            acc.insert(n.clone());
        }
        Node::Let(bs, body) => {
            for b in bs {
                named(&b.name)?;
                w(&b.expr, acc)?;
            }
            w(body, acc)?;
        }
        Node::If(c, x, y) => {
            w(c, acc)?;
            w(x, acc)?;
            w(y, acc)?;
        }
        Node::Fn(ps, body, _) => {
            for p in ps {
                named(&p.name)?;
                if let Some(t) = &p.ty {
                    w(t, acc)?;
                }
            }
            w(body, acc)?;
        }
        Node::Error(x) | Node::Neg(x) | Node::Pos(x) | Node::Not(x) | Node::Nullable(x) => w(x, acc)?,
        Node::Try(e, o, c) => {
            w(e, acc)?;
            for x in [o, c].into_iter().flatten() {
                w(x, acc)?;
            }
        }
        Node::Coalesce(x, y)
        | Node::Or(x, y)
        | Node::And(x, y)
        | Node::Is(x, y)
        | Node::As(x, y)
        | Node::Meta(x, y)
        | Node::Bin(_, x, y) => {
            w(x, acc)?;
            w(y, acc)?;
        }
        Node::Item(x, k, _) => {
            w(x, acc)?;
            w(k, acc)?;
        }
        Node::Proj(x, _, _) | Node::Field(x, _, _) => {
            if let Some(x) = x {
                w(x, acc)?;
            }
        }
        Node::Call(f, args) => {
            w(f, acc)?;
            for a in args {
                w(a, acc)?;
            }
        }
        Node::List(items) => {
            for i in items {
                match i {
                    ListItem::One(n) => w(n, acc)?,
                    ListItem::Range(x, y) => {
                        w(x, acc)?;
                        w(y, acc)?;
                    }
                }
            }
        }
        Node::Record(fs) => {
            for (n, e) in fs {
                named(n)?;
                w(e, acc)?;
            }
        }
    }
    Ok(())
}

/// `is_helper_name`: Excel の「フォルダーから結合」が作る補助クエリの名前か。
pub fn is_helper_name(name: &str) -> bool {
    use std::sync::OnceLock;
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(
            r"^(?:サンプル ファイル(?:の変換)?|ファイルの変換|パラメーター\d+|Sample File|Transform Sample File|Transform File|Parameter\d+)(?: \(\d+\))?(?: から .+| from .+)?(?=\n?\z)",
        )
        .unwrap_or_else(|_| Regex::new("a^").unwrap_or_else(|_| unreachable!()))
    });
    re.is_match(name).unwrap_or(false)
}

pub struct Document {
    pub queries: Vec<Query>,
}

impl Document {
    pub fn from_text(text: &str, default_name: &str) -> Result<Document, DocErr> {
        Ok(Document { queries: read_queries(text, default_name)? })
    }

    pub fn names(&self) -> Vec<String> {
        self.queries.iter().map(|q| q.name.clone()).collect()
    }

    /// 名前 → クエリ（同じ名前が重なれば、あとの物。Python の辞書と同じ）。
    pub fn by_name(&self, name: &str) -> Option<&Query> {
        self.queries.iter().rev().find(|q| q.name == name)
    }

    fn refs_of(&self, q: &Query) -> R<BTreeSet<String>> {
        let mut acc = BTreeSet::new();
        referenced_names(&q.node, &mut acc)?;
        Ok(acc.into_iter().filter(|n| self.by_name(n).is_some() && *n != q.name).collect())
    }

    fn used(&self) -> R<BTreeSet<String>> {
        let mut used = BTreeSet::new();
        for q in &self.queries {
            used.extend(self.refs_of(q)?);
        }
        Ok(used)
    }

    /// 出力に使うクエリの既定: ほかから参照されていない、補助でも関数でもないクエリの最後のもの。
    pub fn main_name(&self) -> R<String> {
        let used = self.used()?;
        let free: Vec<String> = self.queries.iter().filter(|q| !used.contains(&q.name)).map(|q| q.name.clone()).collect();
        let best: Vec<&String> = free.iter().filter(|n| !is_helper_name(n) && self.kind(n) == "query").collect();
        let names = self.names();
        let pick: &[String] = if !best.is_empty() {
            return Ok(best[best.len() - 1].clone());
        } else if !free.is_empty() {
            &free
        } else {
            &names
        };
        pick.last().cloned().ok_or(EvalErr::Unsupported) // 空の並びの最後は、Python では IndexError
    }

    pub fn helpers(&self) -> R<Vec<String>> {
        let used = self.used()?;
        Ok(self.names().into_iter().filter(|n| is_helper_name(n) || used.contains(n)).collect())
    }

    pub fn dependencies(&self, name: &str) -> R<Vec<String>> {
        match self.by_name(name) {
            Some(q) => Ok(self.refs_of(q)?.into_iter().collect()),
            None => Err(EvalErr::Unsupported), // Python は KeyError
        }
    }

    /// 'function'・'parameter'・'query'。
    pub fn kind(&self, name: &str) -> &'static str {
        let Some(q) = self.by_name(name) else { return "query" };
        match &q.node {
            Node::Meta(..) => "parameter",
            Node::Fn(..) => "function",
            Node::Let(bs, body) => match &**body {
                Node::Id(id, _) if bs.iter().any(|b| b.name == *id && matches!(b.expr, Node::Fn(..))) => "function",
                _ => "query",
            },
            _ => "query",
        }
    }

    /// 評価する（Document.evaluate）。name が無ければ主のクエリ。step を渡すと、そのステップまでの値。
    /// inputs は外から渡す値（後処理では「取り出した表」）。渡されていない外の名前は、使ったときに理由を言って止める。
    pub fn evaluate(&self, name: Option<&str>, step: Option<&str>, inputs: Vec<(String, Value)>) -> R<Value> {
        // `name or self.main_name()`（空の名前も主のクエリ）
        let name = match name {
            Some(n) if !n.is_empty() => n.to_string(),
            _ => self.main_name()?,
        };
        let Some(q) = self.by_name(&name) else {
            return merr(format!("クエリ「{name}」がありません（あるのは {}）。", self.names().join(", ")));
        };
        let outside = Env::new(Some(super::library::root_env()));
        for n in EXTERNAL_NAMES {
            let msg = format!(
                "「{n}」は、対象の後処理として使うときに、取り出した表が入る名前です。ここでは表が渡されていません（下読みには、見本にする対象を選んでください）。"
            );
            let given = n.to_string();
            outside.set(
                n,
                Value::Lazy(Thunk::new(
                    move || {
                        let e = MErr::new(msg.clone());
                        e.0.borrow_mut().detail =
                            Some(Box::new(Value::Record(MRecord::of(vec![("Name".to_string(), Value::Text(given.clone()))]))));
                        Err(EvalErr::M(e))
                    },
                    Some(n),
                    Some(n),
                )),
            );
        }
        for (n, v) in inputs {
            outside.set(&n, v);
        }
        let env = Env::new(Some(outside));
        for q in &self.queries {
            let (node, qname, e2) = (q.node.clone(), q.name.clone(), env.clone());
            env.set(
                &q.name,
                Value::Lazy(Thunk::new(move || super::eval::compile(&node, Some(&qname))?(&e2), Some(&q.name), Some(&q.name))),
            );
        }
        if let (Some(step), Node::Let(binds, _)) = (step, &q.node) {
            if binds.iter().any(|b| b.name == step) {
                let e = Env::new(Some(env.clone()));
                let compiled =
                    binds.iter().map(|b| Ok((b.name.clone(), super::eval::compile(&b.expr, Some(&name))?))).collect::<R<Vec<_>>>()?;
                for (n, f) in compiled {
                    let e2 = e.clone();
                    e.set(&n, Value::Lazy(Thunk::new(move || f(&e2), Some(&n), Some(&name))));
                }
                let v = e.vars.borrow().get(step).cloned().ok_or(EvalErr::Unsupported)?;
                return force(&v);
            }
        }
        let v = env.vars.borrow().get(&name).cloned().ok_or(EvalErr::Unsupported)?;
        match force(&v) {
            Err(EvalErr::M(e)) => {
                if e.0.borrow().query.is_none() {
                    e.0.borrow_mut().query = Some(name.clone());
                }
                Err(EvalErr::M(e))
            }
            other => other,
        }
    }

    /// 適用したステップ（いちばん外の let の各ステップ）。let でなければ 1 つだけ。
    pub fn steps(&self, name: &str) -> Option<Vec<String>> {
        let q = self.by_name(name)?;
        Some(match &q.node {
            Node::Let(bs, _) => bs.iter().map(|b| b.name.clone()).collect(),
            _ => vec![name.to_string()],
        })
    }

    /// ステップごとの式の場所（貼り付けた全体の中の [始まり, 終わり)）。
    pub fn step_spans(&self, name: &str) -> Option<Vec<(String, usize, usize)>> {
        let q = self.by_name(name)?;
        Some(match &q.node {
            Node::Let(bs, _) => bs.iter().map(|b| (b.name.clone(), q.offset + b.span.1, q.offset + b.span.2)).collect(),
            _ => vec![(name.to_string(), q.start, q.start + q.text.chars().count())],
        })
    }

    /// 式の中で使っているのに、どこにも無い名前（関数でもステップでも引数でもクエリでもない）。
    pub fn missing_names(&self, inputs: &[String]) -> Vec<String> {
        let mut used: BTreeSet<String> = BTreeSet::new();
        let mut bound: BTreeSet<String> = self.queries.iter().map(|q| q.name.clone()).collect();
        bound.insert("_".into());
        for q in &self.queries {
            walk_missing(&q.node, &mut used, &mut bound);
        }
        used.into_iter()
            .filter(|n| {
                !bound.contains(n)
                    && !LIBRARY_NAMES.contains(&n.as_str())
                    && named_type(n).is_none()
                    && !EXTERNAL_NAMES.contains(&n.as_str())
                    && !inputs.contains(n)
            })
            .collect()
    }

    /// 外から渡す名前（取り出した表）を使っているか。
    pub fn uses_input(&self) -> R<bool> {
        let mut used = BTreeSet::new();
        for q in &self.queries {
            referenced_names(&q.node, &mut used)?;
        }
        Ok(EXTERNAL_NAMES.iter().any(|n| used.contains(*n) && self.by_name(n).is_none()))
    }
}

/// `missing_names` の木歩き（let・fn・record・list・call・section 以外は、直接の子の節だけ）。
fn walk_missing(node: &Node, used: &mut BTreeSet<String>, bound: &mut BTreeSet<String>) {
    let w = |n: &Node, used: &mut BTreeSet<String>, bound: &mut BTreeSet<String>| walk_missing(n, used, bound);
    match node {
        Node::Id(n, _) => {
            used.insert(n.clone());
        }
        Node::Let(bs, body) => {
            for b in bs {
                bound.insert(b.name.clone());
                w(&b.expr, used, bound);
            }
            w(body, used, bound);
        }
        Node::Fn(ps, body, _) => {
            bound.extend(ps.iter().map(|p| p.name.clone()));
            w(body, used, bound);
        }
        Node::Record(fs) => {
            for (n, e) in fs {
                bound.insert(n.clone());
                w(e, used, bound);
            }
        }
        Node::List(items) => {
            for i in items {
                match i {
                    ListItem::One(n) => w(n, used, bound),
                    ListItem::Range(x, y) => {
                        w(x, used, bound);
                        w(y, used, bound);
                    }
                }
            }
        }
        Node::Call(f, args) => {
            w(f, used, bound);
            for a in args {
                w(a, used, bound);
            }
        }
        Node::Section(ms) => {
            for m in ms {
                w(&m.expr, used, bound);
            }
        }
        Node::Const(_) => {}
        Node::If(c, x, y) => {
            w(c, used, bound);
            w(x, used, bound);
            w(y, used, bound);
        }
        Node::Error(x) | Node::Neg(x) | Node::Pos(x) | Node::Not(x) | Node::Nullable(x) => w(x, used, bound),
        Node::Try(e, o, c) => {
            w(e, used, bound);
            for x in [o, c].into_iter().flatten() {
                w(x, used, bound);
            }
        }
        Node::Coalesce(x, y)
        | Node::Or(x, y)
        | Node::And(x, y)
        | Node::Is(x, y)
        | Node::As(x, y)
        | Node::Meta(x, y)
        | Node::Bin(_, x, y) => {
            w(x, used, bound);
            w(y, used, bound);
        }
        Node::Item(x, k, _) => {
            w(x, used, bound);
            w(k, used, bound);
        }
        Node::Proj(x, _, _) | Node::Field(x, _, _) => {
            if let Some(x) = x {
                w(x, used, bound);
            }
        }
    }
}
