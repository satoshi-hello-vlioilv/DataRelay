//! 後処理の手順を M の式に直す・既存の式に足す（2.78.0）。lib/navi_post.py（compile の部品）・lib/navi_mrun.py（add_step・post_starter）・
//! lib/navi_web.py の受け口と同じ答えを返す。
//!
//! 手順の整え方は config.rs、言葉の表・繰り返し列の検出は post.rs、式を読む部分は mlang::document。
//! ここは、手順1つ → [(ステップ名, 式)]、足りないところの言葉、式の最後に手順を足す、後処理のクエリの書き始めを持つ。
//! Python と同じに決められない場合は、書かずに Python へ回す（Pass）: 式が読めたかどうかを決められない式・
//! 画面から来る値の形が Python の例外になる場合。

use crate::config::{self, Pass};
use crate::http::{Ask, Reply};
use crate::mlang::document::{DocErr, Document, INPUT_NAME};
use crate::mlang::parse::Node;
use crate::post::{repeat_problems, OPS};
use crate::{masters, mqueries, pychar, pyish, routes::Core};
use serde_json::{json, Map, Value};
use std::collections::HashSet;

type R<T> = Result<T, Pass>;

/// M の予約語（navi_post._KEYWORDS）。
const KEYWORDS: [&str; 21] = [
    "and",
    "as",
    "each",
    "else",
    "error",
    "false",
    "if",
    "in",
    "is",
    "let",
    "meta",
    "not",
    "null",
    "or",
    "otherwise",
    "section",
    "shared",
    "then",
    "true",
    "try",
    "type",
];

pub(crate) fn m_text(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\"\""))
}

/// ステップ名・列名を M の名前に（Power Query と同じく、いつも #"…" で書く）。
fn m_name(s: &str) -> String {
    format!("#{}", m_text(s))
}

/// ステップを指す名前。そのまま書ける名前（ソース など）は囲まず、記号や空白を含む名前は #"…" で書く（Power Query と同じ）。
fn m_ref(name: &str) -> String {
    let simple = !name.is_empty()
        && name.chars().all(|c| pychar::isalnum(c) || c == '_')
        && !name.chars().next().is_some_and(pychar::isdigit)
        && !KEYWORDS.contains(&name);
    if simple {
        name.to_string()
    } else {
        m_name(name)
    }
}

fn m_list(names: &[String]) -> String {
    format!("{{{}}}", names.iter().map(|n| m_text(n)).collect::<Vec<_>>().join(", "))
}

/// [列名] の中の名前。英数字・空白・_ だけならそのまま、記号を含むときは #"…" で書く。
fn field(name: &str) -> String {
    let simple = name.chars().all(|c| pychar::isalnum(c) || c == '_' || c == ' ')
        && !name.chars().next().is_some_and(pychar::isdigit)
        && pyish::strip(name) == name;
    if simple {
        name.to_string()
    } else {
        m_name(name)
    }
}

fn to_number(prev: &str, cols: &[String]) -> String {
    let items: Vec<String> = cols.iter().map(|c| format!("{{{}, type number}}", m_text(c))).collect();
    format!("Table.TransformColumnTypes({prev}, {{{}}})", items.join(", "))
}

// ==== 手順の足りないところ ================================================

fn texts(v: &Value) -> Vec<String> {
    v.as_array().map(|a| a.iter().map(|x| x.as_str().unwrap_or("").to_string()).collect()).unwrap_or_default()
}

fn s(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

pub(crate) fn op_label(op: &str) -> &'static str {
    OPS.iter().find(|o| o.0 == op).map_or("", |o| o.1)
}

/// 手順1つの足りないところ（画面と保存で同じ言葉を出す）。n は何番目か（1から）。step は整えた手順。
fn step_problems(step: &Value, n: usize) -> Vec<String> {
    let op = s(&step["op"]);
    let head = format!("{n}番目（{}）: ", op_label(op));
    let one = |m: &str| vec![format!("{head}{m}")];
    match op {
        "unpivot" if texts(&step["columns"]).is_empty() => {
            one(&format!("{}を選んでください", if s(&step["mode"]) == "selected" { "解除する列" } else { "残す列（キー）" }))
        }
        "pivot" => {
            let (col, val) = (s(&step["column"]), s(&step["value"]));
            let mut bad = Vec::new();
            if col.is_empty() {
                bad.push(format!("{head}見出しにする列を選んでください"));
            }
            if val.is_empty() {
                bad.push(format!("{head}値の列を選んでください"));
            }
            if !col.is_empty() && col == val {
                bad.push(format!("{head}見出しにする列と値の列は、別の列を選んでください"));
            }
            bad
        }
        "group" => {
            let aggs = step["aggs"].as_array().cloned().unwrap_or_default();
            let mut bad = if texts(&step["keys"]).is_empty() { one("まとめるキーの列を選んでください") } else { vec![] };
            for a in &aggs {
                if s(&a["func"]) != "count" && s(&a["column"]).is_empty() {
                    bad.push(format!("{head}「{}」の元の列を選んでください", s(&a["name"])));
                }
            }
            let names: Vec<String> = texts(&step["keys"]).into_iter().chain(aggs.iter().map(|a| s(&a["name"]).to_string())).collect();
            let mut dup: Vec<&String> = names.iter().filter(|x| names.iter().filter(|y| y == x).count() > 1).collect();
            dup.sort();
            dup.dedup();
            if !dup.is_empty() {
                bad.push(format!("{head}列の名前が重なっています（{}）", dup.iter().map(|x| x.as_str()).collect::<Vec<_>>().join("・")));
            }
            bad
        }
        "select" | "remove" if texts(&step["columns"]).is_empty() => {
            one(&format!("{}を選んでください", if op == "select" { "残す列" } else { "消す列" }))
        }
        "rename" if step["pairs"].as_array().is_none_or(Vec::is_empty) => one("変える列と新しい名前を入れてください"),
        "sort" if step["keys"].as_array().is_none_or(Vec::is_empty) => one("並べ替える列を選んでください"),
        "repeat" => repeat_problems(step, None).into_iter().map(|m| format!("{head}{m}")).collect(),
        "m" if pyish::strip(s(&step["expr"])).is_empty() => one("式を入れてください"),
        _ => vec![],
    }
}

/// 保存してよいか（駄目な理由の一覧）。手順で組む後処理だけを見る（入っていない取り決め・クエリを使う取り決めは問わない）。
pub(crate) fn steps_problems(steps: &[Value]) -> R<Vec<String>> {
    let post = config::normalize_post(&json!({"enabled": true, "mode": "steps", "steps": steps}))?;
    let steps = post["steps"].as_array().cloned().unwrap_or_default();
    if steps.is_empty() {
        return Ok(vec!["後処理: 手順を1つ以上足してください（使わないなら「後処理をしない」にします）".into()]);
    }
    Ok(steps.iter().enumerate().flat_map(|(i, st)| step_problems(st, i + 1)).collect())
}

// ==== 式に直す ============================================================

type Build = Box<dyn Fn(&str) -> String>;

/// 数として集める列は、Power Query と同じく先に「変更された型」のステップを挟む（取り出した表は文字なので）。
fn builders(step: &Value) -> Vec<(String, Build)> {
    let op = s(&step["op"]);
    let base = OPS.iter().find(|o| o.0 == op).map_or("", |o| o.2).to_string();
    let step = step.clone();
    let b = |f: Build| vec![(base.clone(), f)];
    match op {
        "repeat" => vec![(base.clone(), repeat_build(&step))],
        "unpivot" => {
            let f = if s(&step["mode"]) == "selected" { "Table.Unpivot" } else { "Table.UnpivotOtherColumns" };
            let (cols, attr, val) = (m_list(&texts(&step["columns"])), m_text(s(&step["attr"])), m_text(s(&step["value"])));
            b(Box::new(move |p| format!("{f}({p}, {cols}, {attr}, {val})")))
        }
        "pivot" => {
            let (list, num) = match s(&step["agg"]) {
                "sum" => ("List.Sum", true),
                "count" => ("List.Count", false),
                "average" => ("List.Average", true),
                "min" => ("List.Min", true),
                "max" => ("List.Max", true),
                "first" => ("List.First", false),
                _ => ("", false),
            };
            let tail = if list.is_empty() { String::new() } else { format!(", {list}") };
            // 見出しは出てきた値の順（Power Query の「ピボット列」と同じ List.Distinct）。見出しの列は先に文字にそろえ、
            // null は空の見出しにまとめる（数や日付の値も、列名になる文字で突き合わせる）
            let (col, val, fld) = (m_text(s(&step["column"])), m_text(s(&step["value"])), field(s(&step["column"])));
            let pivot: Build = Box::new(move |p| {
                format!(
                    "let 見出し = Table.TransformColumns({p}, {{{{{col}, each if _ = null then \"\" else Text.From(_), type text}}}}) in\n        \
                     Table.Pivot(見出し, List.Distinct(見出し[{fld}]), {col}, {val}{tail})"
                )
            });
            let value = s(&step["value"]).to_string();
            let mut out: Vec<(String, Build)> = Vec::new();
            if num {
                out.push(("変更された型".into(), Box::new(move |p| to_number(p, std::slice::from_ref(&value)))));
            }
            out.push((base.clone(), pivot));
            out
        }
        "group" => {
            let aggs = step["aggs"].as_array().cloned().unwrap_or_default();
            let mut nums: Vec<String> = Vec::new();
            for a in &aggs {
                let c = s(&a["column"]).to_string();
                if ["sum", "average", "min", "max"].contains(&s(&a["func"])) && !nums.contains(&c) {
                    nums.push(c);
                }
            }
            let items: Vec<String> = aggs
                .iter()
                .map(|a| {
                    let (f, name, col) = (s(&a["func"]), m_text(s(&a["name"])), field(s(&a["column"])));
                    match f {
                        "count" => format!("{{{name}, each Table.RowCount(_), Int64.Type}}"),
                        "count_distinct" => format!("{{{name}, each List.Count(List.Distinct([{col}])), Int64.Type}}"),
                        // 型は付けない（整数だけなら整数、小数があれば小数として書く。navi_mrun.column_type が中身から決める）
                        _ => {
                            let func = match f {
                                "sum" => "List.Sum",
                                "average" => "List.Average",
                                "min" => "List.Min",
                                _ => "List.Max",
                            };
                            format!("{{{name}, each {func}([{col}])}}")
                        }
                    }
                })
                .collect();
            let (keys, joined) = (m_list(&texts(&step["keys"])), items.join(", "));
            let group: Build = Box::new(move |p| format!("Table.Group({p}, {keys}, {{{joined}}})"));
            let mut out: Vec<(String, Build)> = Vec::new();
            if !nums.is_empty() {
                out.push(("変更された型".into(), Box::new(move |p| to_number(p, &nums))));
            }
            out.push((base.clone(), group));
            out
        }
        "select" | "remove" => {
            let f = if op == "select" { "Table.SelectColumns" } else { "Table.RemoveColumns" };
            let cols = m_list(&texts(&step["columns"]));
            b(Box::new(move |p| format!("{f}({p}, {cols})")))
        }
        "rename" => {
            let pairs: Vec<String> = step["pairs"]
                .as_array()
                .map(|a| a.iter().map(|x| format!("{{{}, {}}}", m_text(s(&x[0])), m_text(s(&x[1])))).collect())
                .unwrap_or_default();
            let pairs = pairs.join(", ");
            b(Box::new(move |p| format!("Table.RenameColumns({p}, {{{pairs}}})")))
        }
        "sort" => {
            let keys: Vec<String> = step["keys"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .map(|x| {
                            format!("{{{}, {}}}", m_text(s(&x[0])), if s(&x[1]) == "desc" { "Order.Descending" } else { "Order.Ascending" })
                        })
                        .collect()
                })
                .unwrap_or_default();
            let keys = keys.join(", ");
            b(Box::new(move |p| format!("Table.Sort({p}, {{{keys}}})")))
        }
        _ => {
            let expr = pyish::strip(s(&step["expr"])).to_string();
            b(Box::new(move |p| format!("let 前 = {p} in\n        {expr}")))
        }
    }
}

/// 繰り返し列の展開の式。組ごとに「ほかの組の列を除く → 番号を除いた名前に変える → 番号を足す」を表のまま行い（1行ずつの関数より速い）、
/// 積んでから元の行の順・番号の順に並べ直す。共通の列は、元の表で最初の繰り返しの列より左のものを左に、ほかを右に置く。
fn repeat_build(step: &Value) -> Build {
    let groups: Vec<String> = step["groups"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|g| {
                    let cols: Vec<String> = g
                        .as_array()
                        .map(|g| g.iter().map(|c| c.as_str().filter(|c| !c.is_empty()).map_or("null".to_string(), m_text)).collect())
                        .unwrap_or_default();
                    format!("{{{}}}", cols.join(", "))
                })
                .collect()
        })
        .unwrap_or_default();
    let groups = groups.join(",\n                ");
    let nums = format!(
        "{{{}}}",
        step["numbers"].as_array().map(|a| a.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(", ")).unwrap_or_default()
    );
    let idx = m_text(s(&step["index"]));
    let names = texts(&step["names"]);
    let keep = if step["drop_empty"] == json!(true) {
        let any: Vec<String> = names.iter().map(|n| format!("[{}] <> null", field(n))).collect();
        format!("\n            空を除く = Table.SelectRows(積む, each {}),", any.join(" or "))
    } else {
        "\n            空を除く = 積む,".to_string()
    };
    let names = m_list(&names);
    Box::new(move |p| {
        format!(
            "let\n            組 = {{\n                {groups}}},\n            番号の値 = {nums},\n            名前 = {names},\n\
             \x20           全列 = List.RemoveNulls(List.Combine(組)),\n            列 = Table.ColumnNames({p}),\n\
             \x20           行番号 = Table.AddIndexColumn({p}, \"__行\", 0, 1),\n\
             \x20           各組 = List.Transform(List.Positions(組), (i) => Table.AddColumn(Table.RenameColumns(\
             Table.RemoveColumns(行番号, List.RemoveItems(全列, 組{{i}})), List.Select(List.Zip({{組{{i}}, 名前}}), each _{{0}} <> null)), \
             {idx}, each 番号の値{{i}}, Int64.Type)),\n            積む = Table.Combine(各組),{keep}\n\
             \x20           並べる = Table.Sort(空を除く, {{{{\"__行\", Order.Ascending}}, {{{idx}, Order.Ascending}}}}),\n\
             \x20           左 = List.FirstN(列, each not List.Contains(全列, _))\n        in\n\
             \x20           Table.SelectColumns(並べる, 左 & {{{idx}}} & 名前 & List.RemoveItems(列, 左 & 全列))"
        )
    })
}

/// 手順1つ → [(ステップ名, 式)]。ステップ名は used（そのクエリのステップ名）と重ならないように「 1」「 2」を付ける。
/// ref_ は1つ前のステップを指す名前（M の書き方）。足した名前は used に入れる。
fn step_parts(step: &Value, used: &mut HashSet<String>, mut ref_: String) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for (base, build) in builders(step) {
        let (mut name, mut k) = (base.clone(), 1);
        while used.contains(&name) {
            name = format!("{base} {k}");
            k += 1;
        }
        used.insert(name.clone());
        out.push((name.clone(), build(&ref_)));
        ref_ = m_name(&name);
    }
    out
}

// ==== 既存の式に手順を足す ================================================

/// code[from..to]（文字の位置）。
fn chars_between(code: &[char], from: usize, to: usize) -> String {
    code[from.min(code.len())..to.min(code.len())].iter().collect()
}

/// `^(\s*,?\s*)in\b` に読めるか（最後のステップのあとから、クエリの終わりまで）。\b は次が単語の字でないこと。
fn has_in_tail(tail: &str) -> bool {
    let t = tail.trim_start_matches(pychar::isspace);
    let t = t.strip_prefix(',').unwrap_or(t).trim_start_matches(pychar::isspace);
    t.strip_prefix("in").is_some_and(|r| !r.chars().next().is_some_and(|c| pychar::isalnum(c) || c == '_'))
}

enum Added {
    Ok { code: String, query: String, step: String, added: Vec<String> },
    No(String),
}

/// 式の中のクエリの最後に、手順（手順1つ）を足す。Power Query エディターで「変換」の札を押したときと同じく、いちばん最後のステップのあとに足し、
/// in をそのステップにする。let で書かれていないクエリ（1つの式だけ）は、それを「ソース」にして let に包む。
fn add_step(code: &str, name: &str, query: Option<&str>, step: &Value) -> R<Added> {
    let Some(st) = config::normalize_step(step)? else { return Ok(Added::No("手順が分かりません".into())) };
    if let Some(first) = step_problems(&st, 1).first() {
        return Ok(Added::No(first.split_once(": ").map_or(first.as_str(), |(_, r)| r).to_string()));
    }
    let label = if name.is_empty() { "クエリ1" } else { name };
    let doc = match Document::from_text(code, label) {
        Ok(d) => d,
        Err(DocErr::Syntax(m)) => return Ok(Added::No(format!("式が読めません: {m}"))),
        Err(DocErr::Unsupported) => return Err(Pass),
    };
    let qn = match query {
        Some(q) if doc.names().iter().any(|n| n == q) => q.to_string(),
        _ => doc.main_name().map_err(|_| Pass)?,
    };
    let q = doc.by_name(&qn).ok_or(Pass)?;
    let steps = doc.steps(&qn).ok_or(Pass)?;
    let chars: Vec<char> = code.chars().collect();
    let (q_start, q_end) = (q.start, q.start + q.text.chars().count());
    let last_is_body = matches!(&q.node, Node::Let(_, body) if matches!(&**body, Node::Id(id, _) if Some(id) == steps.last()));
    let (new, parts) = if last_is_body {
        let last_end = doc.step_spans(&qn).ok_or(Pass)?.last().ok_or(Pass)?.2;
        if !has_in_tail(&chars_between(&chars, last_end, q_end)) {
            return Ok(Added::No("クエリの終わり（in のあと）を読めません。詳細エディターで直してください".into()));
        }
        let parts = step_parts(&st, &mut steps.iter().cloned().collect(), m_ref(steps.last().ok_or(Pass)?));
        let add: String = parts.iter().map(|(n, x)| format!(",\n    {} = {x}", m_name(n))).collect();
        let new = format!(
            "{}{add}\nin\n    {}{}",
            chars_between(&chars, 0, last_end),
            m_name(&parts.last().ok_or(Pass)?.0),
            chars_between(&chars, q_end, chars.len())
        );
        (new, parts)
    } else {
        // let でない（または in が最後のステップでない）クエリは、全体を「ソース」にして包む
        let body = chars_between(&chars, q_start, q_end);
        let parts = step_parts(&st, &mut HashSet::from(["ソース".to_string()]), "ソース".into());
        let mut lines = vec![format!("    ソース = {}", pyish::strip(&body).replace('\n', "\n    "))];
        lines.extend(parts.iter().map(|(n, x)| format!("    {} = {x}", m_name(n))));
        let new = format!(
            "{}let\n{}\nin\n    {}{}",
            chars_between(&chars, 0, q_start),
            lines.join(",\n"),
            m_name(&parts.last().ok_or(Pass)?.0),
            chars_between(&chars, q_end, chars.len())
        );
        (new, parts)
    };
    match Document::from_text(&new, label) {
        Ok(_) => {}
        Err(DocErr::Syntax(m)) => return Ok(Added::No(format!("足したあとの式が読めません: {m}"))),
        Err(DocErr::Unsupported) => return Err(Pass),
    }
    let last = parts.last().ok_or(Pass)?.0.clone();
    Ok(Added::Ok { code: new, query: qn, step: last, added: parts.into_iter().map(|p| p.0).collect() })
}

/// navi_post.compile_steps: 手順の並び → (M の式, [(手順の番号 0〜, ステップ名)])。ステップ名は重なったら「 1」「 2」を付ける。
pub(crate) fn compile_steps(steps: &[Value]) -> (String, Vec<(usize, String)>) {
    let mut lines = vec![format!("    ソース = {INPUT_NAME}")];
    let (mut made, mut used) = (Vec::new(), HashSet::from(["ソース".to_string()]));
    let mut reference = "ソース".to_string();
    for (i, st) in steps.iter().enumerate() {
        for (base, build) in builders(st) {
            let (mut name, mut k) = (base.clone(), 1);
            while used.contains(&name) {
                name = format!("{base} {k}");
                k += 1;
            }
            used.insert(name.clone());
            lines.push(format!("    {} = {}", m_name(&name), build(&reference)));
            reference = m_name(&name);
            made.push((i, name));
        }
    }
    (format!("let\n{}\nin\n    {reference}", lines.join(",\n")), made)
}

/// 後処理のクエリの書き始め（取り出した表を「ソース」に受け取る）。steps を渡すと、その手順を足した式。
fn post_starter(steps: &[Value]) -> R<String> {
    let mut code = format!("let\n    ソース = {INPUT_NAME}\nin\n    ソース");
    for st in steps {
        if let Added::Ok { code: c, .. } = add_step(&code, "後処理", None, st)? {
            code = c;
        }
    }
    Ok(code)
}

fn body(ask: &Ask) -> R<Map<String, Value>> {
    crate::writer::body_object(ask, true)
}

/// POST /api/m-query/add-step … Power Query エディターの「変換」の札: 選んだクエリの最後に、手順を1つ足した式を返す。
pub(crate) fn post_add_step(core: &Core, ask: &Ask, _: &[String]) -> Reply {
    answer_add_step(core, ask).unwrap_or_else(|_| Reply::pass())
}

fn answer_add_step(core: &Core, ask: &Ask) -> R<Reply> {
    let d = body(ask)?;
    let code = pyish::text_or_empty(d.get("code"));
    let name = d.get("name").filter(|v| pyish::truthy(v)).map_or("クエリ1".to_string(), pyish::py_str);
    // 選ぶクエリは文字だけ（ほかの型は「式の中の名前にない」ので、既定のクエリになる）
    let query = d.get("query").and_then(Value::as_str).filter(|q| !q.is_empty());
    let step = d.get("step").cloned().unwrap_or(Value::Null);
    if !matches!(step, Value::Object(_) | Value::Null) && pyish::truthy(&step) {
        return Err(Pass); // 辞書でない手順は、記録に書くときに Python が落ちる
    }
    Ok(match add_step(&code, &name, query, &step)? {
        Added::No(why) => Reply::json(400, &json!({"ok": false, "error": why})),
        Added::Ok { code, query, step: last, added } => {
            let op = step.get("op").map_or("None".to_string(), pyish::py_str);
            core.log(&format!("M_QUERY_ADD_STEP query={query} op={op} added={}", masters::py_list(&added)));
            Reply::json(200, &json!({"ok": true, "code": code, "query": query, "step": last, "added": added}))
        }
    })
}

/// POST /api/post/to-query … 後処理のクエリを作る（共通設定 → Power Query に入る）。取り出した表を「ソース」に受け取る式に、渡された手順（無くてよい）を足す。
pub(crate) fn post_to_query(core: &Core, ask: &Ask, _: &[String]) -> Reply {
    answer_to_query(core, ask).unwrap_or_else(|_| Reply::pass())
}

fn answer_to_query(core: &Core, ask: &Ask) -> R<Reply> {
    let d = body(ask)?;
    let raw: Vec<Value> = match d.get("post") {
        Some(p) if pyish::truthy(p) => {
            let m = p.as_object().ok_or(Pass)?; // 辞書でない後処理は .get で Python が落ちる
            match m.get("steps") {
                Some(v) if pyish::truthy(v) => pyish::py_iter(Some(v)).ok_or(Pass)?,
                _ => pyish::py_iter(d.get("steps")).ok_or(Pass)?,
            }
        }
        _ => pyish::py_iter(d.get("steps")).ok_or(Pass)?,
    };
    let mut steps = Vec::new();
    for x in raw {
        if config::normalize_step(&x)?.is_some() {
            steps.push(x);
        }
    }
    let bad = if steps.is_empty() { vec![] } else { steps_problems(&steps)? };
    if !bad.is_empty() {
        return Ok(Reply::json(400, &json!({"ok": false, "error": bad.join("／")})));
    }
    let code = post_starter(&steps)?;
    let given = pyish::text_or_empty(d.get("name"));
    let base = if pyish::strip(&given).is_empty() { "後処理".to_string() } else { pyish::strip(&given).to_string() };
    let taken: Vec<String> = masters::list(&config::read(core)?, "m_queries").iter().map(|q| s(&q["name"]).to_string()).collect();
    let (mut name, mut k) = (base.clone(), 2);
    while taken.contains(&name) {
        name = format!("{base} ({k})");
        k += 1;
    }
    let job = pyish::head(&pyish::text_or_empty(d.get("job_name")), 60);
    let q = config::normalize_query(&Map::from_iter([
        ("name".to_string(), json!(name)),
        ("code".to_string(), json!(code)),
        ("description".to_string(), json!(format!("対象「{job}」の後処理。取り出した表を「{INPUT_NAME}」で受け取ります"))),
    ]));
    let saved = match mqueries::save_checked(core, &q)? {
        Err(why) => return Ok(Reply::json(400, &json!({"ok": false, "error": why}))),
        Ok(saved) => saved,
    };
    let job_name = d.get("job_name").map_or("None".to_string(), pyish::py_str);
    core.log(&format!("POST_TO_QUERY job={job_name} query={} steps={}", s(&saved["name"]), steps.len()));
    Ok(Reply::json(200, &json!({"ok": true, "query": saved})))
}
