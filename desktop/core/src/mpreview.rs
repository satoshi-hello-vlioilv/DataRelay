//! 画面の下読み（POST /api/m-query/preview）。lib/navi_mrun.preview・lib/navi_web.py の受け口と同じ答えを返す。
//!
//! 式・どのクエリ・どのステップ → クエリの並び・ステップ・その時点の表（先頭 200 行）。読めない・評価できないときも ok=false で、
//! どこ（何行目・どのクエリのどのステップ）かを返す。評価は Rust の M。評価の外側の文脈（場所の読み替え・下読みの行数の上限 1000）を渡す。
//! 答えの `elapsed`・`timing`（秒）は測った値。

use crate::config::Pass;
use crate::http::{Ask, Reply};
use crate::mlang::document::{DocErr, Document, INPUT_NAME};
use crate::mlang::parse::MType;
use crate::mlang::value::{force, EvalErr, MErr, Value as MV};
use crate::mlang::{self, host, ops};
use crate::{paths, pyish, routes::Core};
use serde_json::{json, Map, Value};
use std::rc::Rc;
use std::time::Instant;

type R<T> = Result<T, Pass>;

const PREVIEW_ROWS: usize = 200;
const PREVIEW_ROW_CAP: usize = 1000;

fn unsupported<T>() -> Result<T, EvalErr> {
    Err(EvalErr::Unsupported)
}

/// 秒を 3 桁に丸める（Python の round(x, 3)。偶数丸め）。
fn secs(t: f64) -> f64 {
    let scaled = t * 1000.0;
    let r = scaled.round_ties_even();
    r / 1000.0
}

/// _error_view: 誤りの見せ方（どのクエリのどのステップか・もとの場所）。
fn error_view(e: &MErr, syntax: Option<(i64, i64)>) -> Value {
    let (message, reason, query, step, wher) = {
        let d = e.0.borrow();
        (d.message.clone(), d.reason.clone(), d.query.clone().unwrap_or_default(), d.step.clone().unwrap_or_default(), e.where_text())
    };
    let mut out = json!({"message": message, "reason": reason, "query": query, "step": step, "where": wher});
    let origin = e.0.borrow().origin.clone();
    if let Some((oq, os)) = origin {
        if (oq.is_some() || os.is_some()) && (oq.as_deref() != Some(query.as_str()) || os.as_deref() != Some(step.as_str())) {
            out["origin_query"] = json!(oq);
            out["origin_step"] = json!(os);
        }
    }
    if let Some((line, col)) = syntax {
        out["line"] = json!(line);
        out["col"] = json!(col);
    }
    out
}

/// 「N行M文字目: 文」の頭から行・桁を取る（MSyntaxError の line・col）。頭が無ければ 0・0。
fn syntax_position(m: &str) -> (i64, i64) {
    let head = || -> Option<(i64, i64)> {
        let (line, rest) = m.split_once('行')?;
        let (col, _) = rest.split_once("文字目: ")?;
        if line.is_empty() || col.is_empty() || !line.bytes().all(|b| b.is_ascii_digit()) || !col.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        Some((line.parse().ok()?, col.parse().ok()?))
    };
    head().unwrap_or((0, 0))
}

/// column_type: M の列の型 → 出力の列の型（text・integer・numeric・date・datetime）。型を決めていない列は中身から決める。
pub(crate) fn column_type(t: Option<&MType>, values: &[&MV]) -> &'static str {
    if let Some(t) = t.filter(|t| t.kind != "any") {
        return match t.kind.as_str() {
            "number" => {
                if matches!(t.facet.as_deref(), Some("Int64" | "Int32" | "Int16" | "Int8" | "Byte")) {
                    "integer"
                } else {
                    "numeric"
                }
            }
            "date" => "date",
            "datetime" | "datetimezone" => "datetime",
            _ => "text",
        };
    }
    let mut seen = std::collections::BTreeSet::new();
    for v in values {
        match v {
            MV::Null | MV::ErrorCell(_) => {}
            MV::Bool(_) | MV::Text(_) => return "text",
            MV::Int(_) => {
                seen.insert("integer");
            }
            MV::Float(_) => {
                seen.insert("numeric");
            }
            MV::DateTime(_) | MV::DateTimeZone(..) => {
                seen.insert("datetime");
            }
            MV::Date(_) => {
                seen.insert("date");
            }
            _ => return "text",
        }
    }
    let only = |allowed: &[&str]| seen.iter().all(|s| allowed.contains(s));
    if seen.is_empty() {
        "text"
    } else if only(&["integer"]) {
        "integer"
    } else if only(&["integer", "numeric"]) {
        "numeric"
    } else if only(&["date"]) {
        "date"
    } else if only(&["date", "datetime"]) {
        "datetime"
    } else {
        "text"
    }
}

/// 型名の頭だけ大文字（str.capitalize。ほかは小文字）。
pub(crate) fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + &c.as_str().to_lowercase(),
        None => String::new(),
    }
}

/// _show: 画面に出すセル。null は null、誤りは {"e": 説明}、入れ子は {"n": "Table"} など。
fn show(v: &MV) -> Result<Value, EvalErr> {
    Ok(match v {
        MV::Lazy(t) => match t.get() {
            Ok(x) => return show(&x),
            Err(EvalErr::M(e)) => json!({"e": e.message()}),
            Err(e) => return Err(e),
        },
        MV::ErrorCell(e) => json!({"e": e.message()}),
        MV::Null => Value::Null,
        MV::Bool(b) => json!(b),
        // JSON の数に収まらない整数は、小数で渡す（画面の JavaScript の数と同じ精度）
        MV::Int(i) => {
            i64::try_from(*i).map(Value::from).or_else(|_| u64::try_from(*i).map(Value::from)).unwrap_or_else(|_| json!(*i as f64))
        }
        MV::Text(s) => json!(s),
        MV::Float(f) => {
            if f.is_finite() {
                json!(f)
            } else {
                json!("") // cell_text: 無限大・NaN は空
            }
        }
        MV::Table(_) | MV::Record(_) | MV::List(_) | MV::Function(_) | MV::Type(_) | MV::Binary(_) => {
            json!({"n": capitalize(ops::type_name(v))})
        }
        other => json!(mlang::to_text_default(other)?.unwrap_or_default()),
    })
}

/// 表の形（列名・行・列の型）。
type Shape = (Vec<String>, Vec<Vec<MV>>, Vec<Option<MType>>);

/// as_table: クエリの結果を表（列名・行・列の型）にする。
pub(crate) fn as_table(v: MV) -> Result<Shape, EvalErr> {
    Ok(match force(&v)? {
        MV::Table(t) => (t.columns.clone(), t.rows.clone(), t.types.clone()),
        MV::List(items) => (vec!["Column1".into()], items.into_iter().map(|x| vec![x]).collect(), vec![None]),
        MV::Record(r) => (
            vec!["Name".into(), "Value".into()],
            r.names.iter().cloned().zip(r.vals.iter().cloned()).map(|(n, v)| vec![MV::Text(n), v]).collect(),
            vec![None, None],
        ),
        MV::Function(_) => return unsupported(),
        other => (vec!["Column1".into()], vec![vec![other]], vec![None]),
    })
}

/// クエリの下読み。計算できない形の式も、ほかの誤りと同じに、理由を error に書いて返す（ok は false）。
pub(crate) fn preview(
    core: &Core,
    code: &str,
    name: &str,
    query: Option<&str>,
    step: Option<&str>,
    full: bool,
    inputs: &[(String, MV)],
) -> Value {
    evaluate(core, code, name, query, step, full, inputs).unwrap_or_else(|e| {
        host::end();
        host::set_resolver(None);
        let e = match e {
            EvalErr::M(e) => e,
            EvalErr::Unsupported => MErr::new(crate::queryrun::NOT_HERE.to_string()),
        };
        json!({"ok": false, "queries": [], "query": query.unwrap_or(""), "step": step.unwrap_or(""), "columns": [], "rows": [], "row_count": 0,
               "error_cells": 0, "notes": [], "kind": "", "main": "", "missing": [], "uses_input": !inputs.is_empty(), "error": error_view(&e, None)})
    })
}

fn evaluate(
    core: &Core,
    code: &str,
    name: &str,
    query: Option<&str>,
    step: Option<&str>,
    full: bool,
    inputs: &[(String, MV)],
) -> Result<Value, EvalErr> {
    let started = Instant::now();
    let mut lap_at = started;
    let mut laps: Vec<(&'static str, f64)> = Vec::new();
    let mut lap = |name: &'static str| {
        let now = Instant::now();
        let d = now.duration_since(lap_at).as_secs_f64();
        lap_at = now;
        match laps.iter_mut().find(|(k, _)| *k == name) {
            Some(slot) => slot.1 += d,
            None => laps.push((name, d)),
        }
    };
    let mut out = json!({"ok": false, "queries": [], "query": "", "step": "", "columns": [], "rows": [], "row_count": 0, "error_cells": 0, "notes": [], "kind": ""});
    let doc = match Document::from_text(code, name) {
        Ok(d) => d,
        Err(DocErr::Syntax(m)) => {
            let e = MErr::new(m.clone());
            e.0.borrow_mut().reason = "Expression.SyntaxError".into();
            out["error"] = error_view(&e, Some(syntax_position(&m)));
            return Ok(out);
        }
        Err(DocErr::Unsupported) => return unsupported(),
    };
    lap("parse");
    out["uses_input"] = json!(doc.uses_input()?);
    let main = doc.main_name()?;
    let helpers = doc.helpers()?;
    out["main"] = json!(main);
    let names = doc.names();
    let mut queries = Vec::new();
    for n in &names {
        let steps = doc.steps(n).ok_or(EvalErr::Unsupported)?;
        let spans = doc.step_spans(n).ok_or(EvalErr::Unsupported)?;
        queries.push(json!({"name": n, "steps": steps, "deps": doc.dependencies(n)?, "main": *n == main, "kind": doc.kind(n),
                            "spans": spans.iter().map(|(_, a, b)| json!([a, b])).collect::<Vec<_>>(), "helper": helpers.contains(n)}));
    }
    out["queries"] = json!(queries);
    let input_names: Vec<String> = inputs.iter().map(|(n, _)| n.clone()).collect();
    let missing = doc.missing_names(&input_names);
    out["missing"] = json!(missing);
    let mut notes: Vec<String> = Vec::new();
    if !missing.is_empty() {
        let shown = missing.iter().take(5).cloned().collect::<Vec<_>>().join("」「") + if missing.len() > 5 { "」ほか" } else { "」" };
        notes.push(format!(
            "この式は「{shown}を使っていますが、ここに入っていません。詳細エディターからはメインのクエリしか写せないので、Excel の「接続ファイルのエクスポート」（.odc）か、ブック（.xlsx）を「取り込み」で読み込むと、補助のクエリも一緒に入ります（クエリの一覧で各クエリを選んで「// 名前」の行に続けて貼っても入ります）。"
        ));
    }
    out["notes"] = json!(notes);
    let qn = match query {
        Some(q) if names.iter().any(|n| n == q) => q.to_string(),
        _ => main.clone(),
    };
    let steps = doc.steps(&qn).ok_or(EvalErr::Unsupported)?;
    let st: Option<&str> = step.filter(|s| steps.iter().any(|x| x == s));
    out["query"] = json!(qn);
    out["step"] = json!(st.map(String::from).unwrap_or_else(|| steps.last().cloned().unwrap_or_default()));
    // 評価の外側の文脈（場所の読み替え・下読みの行数の上限）
    let bases = core.bases().ok_or(EvalErr::Unsupported)?;
    host::set_resolver(Some(Rc::new(move |p: &str| bases.resolve_path(Some(&paths::expand(p)), None))));
    host::begin(if full { None } else { Some(PREVIEW_ROW_CAP) });
    for n in &notes {
        host::note(n.clone());
    }
    let mut host_notes = Vec::new();
    build(&doc, &qn, st, inputs, &mut out, &mut lap, &mut host_notes)?;
    out["notes"] = json!(host_notes);
    out["elapsed"] = json!(secs(started.elapsed().as_secs_f64()));
    if out["ok"] == json!(true) {
        out["timing"] = Value::Object(laps.iter().map(|(k, v)| (k.to_string(), json!(secs(*v)))).collect::<Map<_, _>>());
    }
    Ok(out)
}

/// _forced_rows: セルの遅延の値を求めておく（誤りはセルの誤りのまま）。
pub(crate) fn force_rows(rows: Vec<Vec<MV>>) -> Result<Vec<Vec<MV>>, EvalErr> {
    let mut forced: Vec<Vec<MV>> = Vec::with_capacity(rows.len());
    for r in rows {
        let mut row = Vec::with_capacity(r.len());
        for c in r {
            row.push(match c {
                MV::Lazy(t) => match t.get() {
                    Ok(x) => x,
                    Err(EvalErr::M(e)) => MV::ErrorCell(e),
                    Err(e) => return Err(e),
                },
                other => other,
            });
        }
        forced.push(row);
    }
    Ok(forced)
}

/// 評価して、表（先頭の行）か値を答えに書く。評価の誤りは答えの error に書いて返す（ok は false のまま）。
///
/// Python は、評価（Document.evaluate）が戻ると評価の外側の文脈（Host）を外す。そのあとで求めるセルの値は、文脈なしで求まる
/// （場所は読み替えず、行数の上限も無い）。ここも同じに、評価が戻ったところで文脈を外し、そのときの書き留めを notes に返す。
fn build(
    doc: &Document,
    qn: &str,
    st: Option<&str>,
    inputs: &[(String, MV)],
    out: &mut Value,
    lap: &mut impl FnMut(&'static str),
    notes: &mut Vec<String>,
) -> Result<(), EvalErr> {
    let evaluated = doc.evaluate(Some(qn), st, inputs.to_vec());
    *notes = host::end().0;
    host::set_resolver(None);
    let v = match evaluated.and_then(|v| force(&v)) {
        Ok(v) => v,
        Err(EvalErr::M(e)) => {
            out["error"] = error_view(&e, None);
            return Ok(());
        }
        Err(e) => return Err(e),
    };
    lap("evaluate");
    out["kind"] = json!(ops::type_name(&v));
    if matches!(v, MV::Table(_) | MV::List(_) | MV::Record(_)) {
        let (cols, rows, types) = as_table(v)?;
        let forced = force_rows(rows)?;
        lap("cells");
        let mut columns = Vec::new();
        for (i, c) in cols.iter().enumerate() {
            let ty = types.get(i).and_then(|t| t.as_ref());
            let values: Vec<&MV> = forced.iter().map(|r| &r[i]).collect();
            columns.push(json!({"name": c, "type": ty.map_or_else(|| "any".to_string(), MType::name), "out": column_type(ty, &values)}));
        }
        out["columns"] = json!(columns);
        out["row_count"] = json!(forced.len());
        out["error_cells"] = json!(forced.iter().flatten().filter(|x| matches!(x, MV::ErrorCell(_))).count());
        let mut shown = Vec::new();
        for r in forced.iter().take(PREVIEW_ROWS) {
            shown.push(Value::Array(r.iter().map(show).collect::<Result<Vec<_>, _>>()?));
        }
        out["rows"] = json!(shown);
    } else {
        out["value"] = show(&v)?;
    }
    lap("show");
    out["ok"] = json!(true);
    Ok(())
}

/// POST /api/m-query/preview … 画面の下読み。式・どのクエリ・どのステップ → クエリの並び・ステップ・その時点の表（先頭 200 行）。
pub(crate) fn post_preview(core: &Core, ask: &Ask, _: &[String]) -> Reply {
    answer(core, ask).unwrap_or_else(|_| Reply::pass())
}

fn answer(core: &Core, ask: &Ask) -> R<Reply> {
    let d = crate::writer::body_object(ask, true)?;
    let code = pyish::text_or_empty(d.get("code"));
    // 後処理のクエリ（取り出した表を参照する式）は、使っている対象の見本を「取り出した表」に入れて下読みする。
    // 見本が無ければ、「取り出した表」の無いまま読む（参照した所の誤りとして出る）
    let (inputs, info) = if code.contains(INPUT_NAME) {
        let (job, qid) = (pyish::text_or_empty(d.get("sample_job")), pyish::text_or_empty(d.get("query_id")));
        match crate::postpreview::inputs_for(core, &job, &qid)? {
            Some((table, info)) => (vec![(INPUT_NAME.to_string(), table)], info),
            None => (vec![], Value::Null),
        }
    } else {
        (vec![], Value::Null)
    };
    let name = pyish::text_or_empty(d.get("name"));
    // 字でない値は、どの名前とも合わないので、選ばれていないのと同じ
    let opt = |k: &str| d.get(k).and_then(Value::as_str).filter(|s| !s.is_empty());
    let (query, step) = (opt("query"), opt("step"));
    let full = d.get("full").is_some_and(pyish::truthy);
    let mut out = preview(core, &code, if name.is_empty() { "クエリ1" } else { &name }, query, step, full, &inputs);
    out["input_sample"] = info;
    if out["ok"] != json!(true) {
        core.log(&format!(
            "M_QUERY_PREVIEW_ERROR query={} step={} error={}",
            pyish::py_str(&out["error"]["query"]),
            pyish::py_str(&out["error"]["step"]),
            pyish::py_str(&out["error"]["message"])
        ));
    }
    Ok(Reply::json(200, &out))
}
