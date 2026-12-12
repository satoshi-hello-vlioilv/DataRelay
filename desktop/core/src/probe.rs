//! 関数ごとの突き合わせの口（`datarelay-core call`）。tests/test_rust_paths.py が、いろいろなフォルダーの状態を作って
//! Python の関数（navi_paths・navi_release）と同じ問いを出し、答えを比べる。ルートの答えだけでは、フォルダーの状態で
//! 変わる決まり（データの基準の決める順など）を一通り確かめられないため。配る exe の動きには関わらない。

use crate::naming;
use crate::paths::{self, Bases};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

fn s<'a>(a: &'a Value, k: &str) -> &'a str {
    a.get(k).and_then(Value::as_str).unwrap_or("")
}

/// 値を字に（id・名前は字のことがほとんど。数でもそのまま字にする）。
fn s_of_val(v: &Value) -> String {
    v.as_str().map(String::from).unwrap_or_else(|| crate::pyish::py_str(v))
}

fn opt<'a>(a: &'a Value, k: &str) -> Option<&'a str> {
    a.get(k).and_then(Value::as_str)
}

fn p2s(p: PathBuf) -> String {
    p.to_string_lossy().into_owned()
}

fn bases(a: &Value) -> Bases {
    let b = &a["bases"];
    Bases {
        data_root: paths::py_path(s(b, "data_root")),
        data_source: s(b, "data_source").into(),
        local_root: paths::py_path(s(b, "local_root")),
        program_root: paths::py_path(s(b, "program_root")),
        place: opt(b, "place").map(paths::py_path),
    }
}

fn passed(r: Result<Value, crate::config::Pass>) -> Value {
    r.unwrap_or_else(|_| json!({"pass": true}))
}

/// 引数の日時（"2026-11-01T09:05:07.123456"）。
fn when(a: &Value) -> Result<chrono::NaiveDateTime, String> {
    chrono::NaiveDateTime::parse_from_str(s(a, "dt"), "%Y-%m-%dT%H:%M:%S%.f").map_err(|e| format!("日時を読めません: {e}"))
}

/// 字句の並びを、突き合わせ用の形に（数は {"i": 桁} か {"f": f64 の 16 進のビット}。誤りは {"error": …}）。
fn m_tokenize(src: &str) -> Value {
    use crate::mlang::lex::{tokenize, LexErr, Num, Val};
    match tokenize(src) {
        Ok(toks) => json!({"tokens": toks.iter().map(|t| {
            let v = match &t.value {
                Val::None => Value::Null,
                Val::Str(s) => json!(s),
                Val::Num(Num::Int(i)) => json!({"i": i.to_string()}),
                Val::Num(Num::Big(d)) => json!({"i": d}),
                Val::Num(Num::Float(f)) => json!({"f": format!("{:016x}", f.to_bits())}),
            };
            json!([t.kind, v, t.start, t.end])
        }).collect::<Vec<_>>()}),
        Err(e @ LexErr::Syntax { .. }) => {
            let LexErr::Syntax { line, col, .. } = &e else { unreachable!() };
            json!({"error": {"message": e.message(), "line": line, "col": col}})
        }
        Err(LexErr::ValueError) => json!({"raises": "ValueError"}),
        Err(LexErr::Unsupported) => json!({"unsupported": true}),
    }
}

/// 式の木を、突き合わせ用の JSON に（Python の tuple の木と同じ並び。誤りは m_tokenize と同じ形）。
fn m_parse(src: &str) -> Value {
    use crate::mlang::lex::LexErr;
    match crate::mlang::parse::parse(src) {
        Ok(n) => json!({"ast": n.to_json()}),
        Err(e @ LexErr::Syntax { .. }) => {
            let LexErr::Syntax { line, col, .. } = &e else { unreachable!() };
            json!({"error": {"message": e.message(), "line": line, "col": col}})
        }
        Err(LexErr::ValueError) => json!({"raises": "ValueError"}),
        Err(LexErr::Unsupported) => json!({"unsupported": true}),
    }
}

/// M の値の符号化（突き合わせ用）: null・真偽・字はそのまま、数は {"i": 桁} か {"f": ビット}、リストは配列、
/// レコードは {"r": [[名前, 値]…]}、型は {"type": …}。
fn m_value(v: &Value) -> Option<crate::mlang::value::Value> {
    use crate::mlang::parse::MType;
    use crate::mlang::value::{MRecord, Value as V};
    Some(match v {
        Value::Null => V::Null,
        Value::Bool(b) => V::Bool(*b),
        Value::String(s) => V::Text(s.clone()),
        Value::Array(a) => V::List(a.iter().map(m_value).collect::<Option<Vec<_>>>()?),
        Value::Object(o) => {
            if let Some(d) = o.get("i").and_then(Value::as_str) {
                V::Int(d.parse().ok()?)
            } else if let Some(h) = o.get("f").and_then(Value::as_str) {
                V::Float(f64::from_bits(u64::from_str_radix(h, 16).ok()?))
            } else if let Some(r) = o.get("r").and_then(Value::as_array) {
                let mut names = Vec::new();
                let mut vals = Vec::new();
                for p in r {
                    names.push(p[0].as_str()?.to_string());
                    vals.push(m_value(&p[1])?);
                }
                V::Record(MRecord { names, vals })
            } else {
                let t = o.get("type")?;
                let mut m = MType::new(t["kind"].as_str()?);
                m.nullable = t["nullable"].as_bool()?;
                m.facet = t["facet"].as_str().map(String::from);
                V::Type(m)
            }
        }
        Value::Number(_) => return None,
    })
}

/// 値を、突き合わせ用の JSON に（遅延は求める。レコードのフィールドの誤りは {"err": …}、関数は {"fn": true}）。
fn m_json(v: &crate::mlang::value::Value) -> Result<Value, crate::mlang::value::EvalErr> {
    use crate::mlang::value::{force, EvalErr, Value as V};
    let v = force(v)?;
    Ok(match &v {
        V::Null => Value::Null,
        V::Bool(b) => json!(b),
        V::Int(i) => json!({"i": i.to_string()}),
        V::Float(f) => json!({"f": format!("{:016x}", f.to_bits())}),
        V::Text(s) => json!(s),
        V::List(a) => {
            let mut out = Vec::new();
            for x in a {
                out.push(match m_json(x) {
                    Ok(j) => j,
                    Err(EvalErr::M(e)) => json!({"err": m_err_json(&e)?}),
                    Err(e) => return Err(e),
                });
            }
            Value::Array(out)
        }
        V::Record(r) => {
            let mut out = Vec::new();
            for n in &r.names {
                // Python は v.get(n)（名前で引く。同じ名前が重なれば後ろの値）
                let x = &r.vals[r.position(n).unwrap_or(0)];
                out.push(match m_json(x) {
                    Ok(j) => json!([n, j]),
                    Err(EvalErr::M(e)) => json!([n, {"err": m_err_json(&e)?}]),
                    Err(e) => return Err(e),
                });
            }
            json!({"r": out})
        }
        V::Type(t) => json!({"type": t.to_json()}),
        V::Function(_) => json!({"fn": true}),
        V::ErrorCell(_) => return Err(EvalErr::Unsupported), // force が先に誤りにする
        V::Binary(b) => match &b.path {
            // 場所を持つ物は、中身を読まずに場所で示す（読むとファイルの最終アクセス時刻が動く）
            Some(p) => json!({"binfile": p}),
            None => json!({"bin": b.data()?.iter().map(|x| format!("{x:02x}")).collect::<String>()}),
        },
        V::Date(_) => json!({"d": crate::mlang::temporal_str(&v)}),
        V::Time(_) => json!({"t": crate::mlang::temporal_str(&v)}),
        V::DateTime(_) | V::DateTimeZone(..) => json!({"dt": crate::mlang::temporal_iso(&v)}),
        V::Duration(_) => json!({"dur": crate::mlang::temporal_iso(&v)}),
        V::Table(t) => {
            let mut rows = Vec::new();
            for r in &t.rows {
                let mut row = Vec::new();
                for x in r {
                    row.push(match m_json(x) {
                        Ok(j) => j,
                        Err(EvalErr::M(e)) => json!({"err": m_err_json(&e)?}),
                        Err(e) => return Err(e),
                    });
                }
                rows.push(Value::Array(row));
            }
            let types: Vec<Value> = t.types.iter().map(|x| x.as_ref().map(|t| t.to_json()).unwrap_or(Value::Null)).collect();
            json!({"tbl": {"cols": t.columns, "types": types, "rows": rows}})
        }
        V::Lazy(_) => return Err(EvalErr::Unsupported),
    })
}

fn m_err_json(e: &crate::mlang::value::MErr) -> Result<Value, crate::mlang::value::EvalErr> {
    let detail = e.0.borrow().detail.as_deref().cloned();
    Ok(json!({"message": e.message(), "reason": e.reason(), "text": e.text(),
              "detail": match detail { Some(d) => m_json(&d)?, None => Value::Null }}))
}

/// 式を評価して、結果（または誤り）を突き合わせ用の形に。
fn m_eval(src: &str, row_cap: Option<usize>) -> Value {
    // Python が Host を渡して評価するのに当たる。省いたこと・読んだフォルダーは、あれば答えに添える
    crate::mlang::host::begin(row_cap);
    let mut out = m_eval_inner(src);
    let (notes, files) = crate::mlang::host::end();
    if let Some(o) = out.as_object_mut() {
        if !notes.is_empty() {
            o.insert("notes".into(), json!(notes));
        }
        if !files.is_empty() {
            o.insert("files".into(), json!(files));
        }
    }
    out
}

fn m_eval_inner(src: &str) -> Value {
    use crate::mlang::lex::LexErr;
    use crate::mlang::value::EvalErr;
    let node = match crate::mlang::parse::parse(src) {
        Ok(n) => n,
        Err(e @ LexErr::Syntax { .. }) => {
            let LexErr::Syntax { line, col, .. } = &e else { unreachable!() };
            return json!({"syntax": {"message": e.message(), "line": line, "col": col}});
        }
        Err(LexErr::ValueError) => return json!({"raises": "ValueError"}),
        Err(LexErr::Unsupported) => return json!({"unsupported": true}),
    };
    match crate::mlang::eval::evaluate_expression(&node).and_then(|v| m_json(&v)) {
        Ok(v) => json!({"ok": v}),
        Err(EvalErr::M(e)) => match m_err_json(&e) {
            Ok(j) => json!({"error": j}),
            Err(_) => json!({"unsupported": true}),
        },
        Err(EvalErr::Unsupported) => json!({"unsupported": true}),
    }
}

/// クエリの集まりを評価した答え（Document.evaluate。name・step・取り出した表の式〈input〉は省いてよい）。
fn m_doc_eval(case: &Value) -> Value {
    use crate::mlang::document::{DocErr, Document, INPUT_NAME};
    use crate::mlang::value::EvalErr;
    let doc = match Document::from_text(case["text"].as_str().unwrap_or(""), "クエリ1") {
        Ok(d) => d,
        Err(DocErr::Syntax(m)) => return json!({"syntax": m}),
        Err(DocErr::Unsupported) => return json!({"unsupported": true}),
    };
    let mut inputs = Vec::new();
    if let Some(src) = case["input"].as_str() {
        let node = match crate::mlang::parse::parse(src) {
            Ok(n) => n,
            Err(_) => return json!({"unsupported": true}),
        };
        match crate::mlang::eval::evaluate_expression(&node) {
            Ok(v) => inputs.push((INPUT_NAME.to_string(), v)),
            Err(_) => return json!({"unsupported": true}),
        }
    }
    match doc.evaluate(case["name"].as_str(), case["step"].as_str(), inputs).and_then(|v| m_json(&v)) {
        Ok(v) => json!({"ok": v}),
        Err(EvalErr::M(e)) => match m_err_json(&e) {
            Ok(j) => json!({"error": j}),
            Err(_) => json!({"unsupported": true}),
        },
        Err(EvalErr::Unsupported) => json!({"unsupported": true}),
    }
}

/// クエリの集まりの答え（Python の navi_m.Document と同じ並びの JSON）。
fn m_document(text: &str) -> Value {
    use crate::mlang::document::{DocErr, Document};
    let doc = match Document::from_text(text, "クエリ1") {
        Ok(d) => d,
        Err(DocErr::Syntax(m)) => return json!({"syntax": m}),
        Err(DocErr::Unsupported) => return json!({"unsupported": true}),
    };
    let build = || -> Result<Value, crate::mlang::value::EvalErr> {
        let names = doc.names();
        let mut kinds = serde_json::Map::new();
        let (mut steps, mut spans, mut deps) = (serde_json::Map::new(), serde_json::Map::new(), serde_json::Map::new());
        for n in &names {
            kinds.insert(n.clone(), json!(doc.kind(n)));
            steps.insert(n.clone(), json!(doc.steps(n)));
            spans.insert(n.clone(), json!(doc.step_spans(n).map(|v| v.into_iter().map(|(a, b, c)| json!([a, b, c])).collect::<Vec<_>>())));
            deps.insert(n.clone(), json!(doc.dependencies(n)?));
        }
        Ok(
            json!({"names": names, "main": doc.main_name()?, "helpers": doc.helpers()?, "kinds": kinds, "steps": steps, "spans": spans, "deps": deps,
                  "missing": doc.missing_names(&[]), "uses_input": doc.uses_input()?}),
        )
    };
    match build() {
        Ok(v) => json!({"ok": v}),
        Err(_) => json!({"unsupported": true}),
    }
}

/// 演算 1 件（{"op": 名前, "args": [値…]}）。誤りは {"error": {"message","reason"}}、扱えなければ {"unsupported": true}。
fn m_op(case: &Value) -> Value {
    use crate::mlang::ops;
    use crate::mlang::value::{EvalErr, Value as V};
    let args: Vec<V> = match case["args"].as_array().map(|a| a.iter().map(m_value).collect::<Option<Vec<_>>>()) {
        Some(Some(a)) => a,
        _ => return json!({"unsupported": true}),
    };
    let op = case["op"].as_str().unwrap_or("");
    let extra = case["extra"].as_str().unwrap_or("");
    let flag = case["flag"].as_bool().unwrap_or(false);
    let r: Result<Value, EvalErr> = (|| {
        let (a, b) = (args.first().cloned().unwrap_or(V::Null), args.get(1).cloned().unwrap_or(V::Null));
        Ok(match op {
            "type_name" => json!(ops::type_name(&a)),
            "is_type" => match &b {
                V::Type(t) => json!(ops::is_type(&a, t)),
                _ => return Err(EvalErr::Unsupported),
            },
            "equal" => json!(ops::equal(&a, &b)?),
            "compare" => json!(ops::compare(&a, &b)?),
            "truthy" => json!(ops::truthy(&a, "条件")?),
            "arith" => m_json(&ops::arith(extra, &a, &b)?)?,
            "concat" => m_json(&ops::concat(&a, &b)?)?,
            "not" => m_json(&ops::not(&a)?)?,
            "neg" => m_json(&ops::neg(&a)?)?,
            "item" => m_json(&ops::item_of(&a, &b, flag)?)?,
            "field" => m_json(&ops::field_of(&a, extra, flag)?)?,
            "project" => m_json(&ops::project(&a, &extra.split('\u{1}').map(String::from).collect::<Vec<_>>(), flag)?)?,
            "show" => json!(ops::show(&a)?),
            "sort" => {
                let mut idx: Vec<usize> = (0..args.len()).collect();
                let mut fail = None;
                idx.sort_by(|&x, &y| match ops::sort_cmp(&args[x], &args[y]) {
                    Ok(o) => o,
                    Err(e) => {
                        fail = Some(e);
                        std::cmp::Ordering::Equal
                    }
                });
                if let Some(e) = fail {
                    return Err(e);
                }
                json!(idx)
            }
            _ => return Err(EvalErr::Unsupported),
        })
    })();
    match r {
        Ok(v) => json!({"ok": v}),
        Err(EvalErr::M(e)) => match m_err_json(&e) {
            Ok(j) => json!({"error": j}),
            Err(_) => json!({"unsupported": true}),
        },
        Err(EvalErr::Unsupported) => json!({"unsupported": true}),
    }
}

fn strings(step: &Value, key: &str) -> Vec<String> {
    step.get(key).and_then(Value::as_array).map(|a| a.iter().map(|v| v.as_str().unwrap_or("").to_string()).collect()).unwrap_or_default()
}

fn cond_of(v: &Value) -> crate::navi::Cond {
    let mut c = crate::navi::Cond::new(int(v, "condition"));
    let n = |k: &str, d: i32| v.get(k).and_then(Value::as_i64).map_or(d, |n| n as i32);
    (c.search, c.nonmatch, c.rng, c.lcheck, c.rcheck) = (n("search", 0), n("nonmatch", 0), n("rng", 0), n("lcheck", 0), n("rcheck", 0));
    (c.key, c.lvalue, c.rvalue, c.reserve) = (s(v, "key").into(), s(v, "lvalue").into(), s(v, "rvalue").into(), s(v, "reserve").into());
    c
}

fn cp_of(step: &Value) -> i32 {
    step.get("cp").and_then(Value::as_i64).unwrap_or(0) as i32
}

fn int(step: &Value, key: &str) -> i32 {
    step.get(key).and_then(Value::as_i64).unwrap_or(0) as i32
}

fn period_json(p: Option<crate::navi::Period>) -> Value {
    match p {
        Some(p) => json!({"condition": p.condition, "from": p.from, "to": p.to}),
        None => json!(null),
    }
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len() / 2).filter_map(|i| u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).ok()).collect()
}

/// 試験用の表のメモリ（番地・中身）。
struct Table(Vec<(usize, Vec<u8>)>);

impl crate::navi::Mem for Table {
    fn span(&self, addr: usize, limit: usize) -> usize {
        self.0.iter().find(|(a, d)| *a <= addr && addr < *a + d.len()).map_or(0, |(a, d)| limit.min(*a + d.len() - addr))
    }
    unsafe fn read(&self, addr: usize, n: usize) -> Vec<u8> {
        let bytes = self
            .0
            .iter()
            .find(|(a, d)| *a <= addr && addr < *a + d.len())
            .map_or(Vec::new(), |(a, d)| d[addr - a..(addr - a + n).min(d.len())].to_vec());
        bytes.split(|&b| b == 0).next().unwrap_or(&[]).to_vec()
    }
}

/// 出力文字列の読み方の判定（decode_out）。cases … [{"raw": 16 進, "mem": [[番地, 16 進]…]}…] → [[文字列, 読み方]…]
fn navi_decode_out(a: &Value) -> Value {
    use crate::navi::{decode_out, Codec};
    let cases = a.get("cases").and_then(Value::as_array).cloned().unwrap_or_default();
    json!(cases
        .iter()
        .map(|c| {
            let mem = Table(
                c.get("mem")
                    .and_then(Value::as_array)
                    .map(|v| v.iter().map(|m| (m[0].as_u64().unwrap_or(0) as usize, unhex(m[1].as_str().unwrap_or("")))).collect())
                    .unwrap_or_default(),
            );
            let (text, how) = decode_out(&unhex(s(c, "raw")), &Codec::CP932, &mem);
            json!([text, how])
        })
        .collect::<Vec<_>>())
}

/// 時間型の管理ポイントの選び方（pick_time_point）。cases … [{"points": [{location,index,name}…], "unit": 数 or null}…] → [選んだ位置 or null …]
fn navi_pick(a: &Value) -> Value {
    use crate::navi::{pick_time_point, TimePoint};
    let cases = a.get("cases").and_then(Value::as_array).cloned().unwrap_or_default();
    json!(cases
        .iter()
        .map(|c| {
            let points: Vec<TimePoint> = c["points"]
                .as_array()
                .map(|v| v.as_slice())
                .unwrap_or(&[])
                .iter()
                .map(|p| TimePoint {
                    location: match s(p, "location") {
                        "条件" => "条件",
                        "表側" => "表側",
                        "表頭" => "表頭",
                        _ => "?",
                    },
                    index: int(p, "index"),
                    name: s(p, "name").to_string(),
                    ctype: None,
                    is_time: true,
                })
                .collect();
            let unit = c.get("unit").and_then(Value::as_i64).map(|n| n as i32);
            pick_time_point(&points, unit).and_then(|p| points.iter().position(|q| std::ptr::eq(q, p)))
        })
        .collect::<Vec<_>>())
}

/// DLL を読み込まない探索・判定（naviscan.rs）。tests/test_rust_naviscan.py が、Python の navigator_api と同じ答えかを比べる。
/// ops … [{"op": 名前, …}…] → 操作ごとの答え
fn navi_scan(a: &Value) -> Value {
    use crate::naviscan as ns;
    use std::path::{Path, PathBuf};
    let list = |v: &Value, k: &str| -> Vec<PathBuf> {
        v.get(k).and_then(Value::as_array).map(|x| x.iter().map(|p| PathBuf::from(p.as_str().unwrap_or(""))).collect()).unwrap_or_default()
    };
    let out: Vec<Value> = a["ops"]
        .as_array()
        .map(|v| v.as_slice())
        .unwrap_or(&[])
        .iter()
        .map(|o| match s(o, "op") {
            "pe_bits" => json!(ns::pe_bits(Path::new(s(o, "path")))),
            "pe_exports" => json!(ns::pe_exports(Path::new(s(o, "path")))),
            "describe_dll_folder" => ns::describe_dll_folder(s(o, "name")).unwrap_or(Value::Null),
            "requirement" => {
                let roots: Option<Vec<String>> =
                    o.get("roots").and_then(Value::as_array).map(|x| x.iter().map(|p| p.as_str().unwrap_or("").to_string()).collect());
                ns::dll_requirement(o.get("base").and_then(Value::as_str).map(Path::new), roots.as_deref())
            }
            "is_network_path" => json!(ns::is_network_path(s(o, "path"))),
            "dll_refusal" => json!(ns::dll_refusal(s(o, "path"))),
            "windows_is_absolute" => json!(ns::windows_is_absolute(s(o, "path"))),
            "default_roots" => json!(ns::default_search_roots(o.get("base").and_then(Value::as_str).map(Path::new))
                .iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect::<Vec<_>>()),
            "scan" => ns::scan_dll_roots(
                &list(o, "roots"),
                o.get("depth").and_then(Value::as_u64).unwrap_or(3) as usize,
                o.get("limit").and_then(Value::as_u64).unwrap_or(200) as usize,
            ),
            "candidates" => {
                let search = o.get("search_roots").map(|_| list(o, "search_roots"));
                json!(ns::candidate_dlls(
                    o.get("configured").and_then(Value::as_str),
                    &list(o, "extra"),
                    o.get("local_only").and_then(Value::as_bool).unwrap_or(false),
                    o.get("local_root").and_then(Value::as_str).map(Path::new),
                    search.as_deref()
                )
                .iter()
                .map(|p| ns::path_text(p))
                .collect::<Vec<_>>())
            }
            other => json!({"unknown": other}),
        })
        .collect();
    json!(out)
}

/// 診断の結果の解釈（navistatus.rs）。tests/test_rust_navistatus.py が、Python の navi_diag と同じ答えかを比べる。
/// cases … [{"kind": "issues"|"readiness", …}…] → 答えの並び
fn navi_status(a: &Value) -> Value {
    use crate::navistatus as st;
    let out: Vec<Value> = a["cases"]
        .as_array()
        .map(|v| v.as_slice())
        .unwrap_or(&[])
        .iter()
        .map(|c| match s(c, "kind") {
            "issues" => {
                // 条件が空なら、Python は自分で求める（試験では決まった値を渡して、同じ値を Rust にも渡す）
                let fallback = c.get("default_requirement").cloned().unwrap_or(json!({}));
                let req = c.get("requirement").filter(|r| crate::pyish::truthy(r)).cloned().unwrap_or(fallback);
                let attempts = c.get("attempts").and_then(Value::as_array).cloned().unwrap_or_default();
                json!(st::dll_diagnostic_issues(&attempts, c.get("python_bits"), c.get("exports"), c.get("bound"), &req, 64))
            }
            "readiness" => st::api_readiness(&c["info"]),
            other => json!({"unknown": other}),
        })
        .collect();
    json!(out)
}

/// 問い（関数の名前と引数）に答える。
/// Navigator API の操作の並びを、偽の DLL へ流す（tests/test_rust_navi.py が、Python の NavigatorApi と同じ並びを流して比べる）。
/// 操作 {"op": 名前, …} の並び。結果は操作ごとの {"ok": …} か {"error": 文}。時間（秒）は測った値なので出さない。
fn navi_run(a: &Value) -> Result<Value, String> {
    use crate::navi::{Codec, Fail, Navi};
    use std::path::Path;
    let mut api = Navi::load(Path::new(s(a, "dll"))).map_err(|e| e.to_string())?.with_encoding(Codec::CP932);
    let mut out = Vec::new();
    for step in a.get("ops").and_then(Value::as_array).cloned().unwrap_or_default() {
        let h = step.get("h").and_then(Value::as_i64).unwrap_or(api.catalog.into()) as i32;
        let r: Result<Value, Fail> = match s(&step, "op") {
            "open_session" => api.open_session(s(&step, "user"), s(&step, "password"), s(&step, "server")).map(|_| json!(null)),
            "open_catalog" => api.open_catalog(Path::new(s(&step, "path"))).map(|(h, _)| json!(h)),
            "execute" => api.execute(h).map(|(n, _)| json!(n)),
            "execute_deferred" => api.execute_deferred(h).map(|(n, _)| json!(n)),
            "execute_header_only" => api
                .execute_header_only(h, Path::new(s(&step, "path")), step.get("rows").and_then(Value::as_i64).unwrap_or(1) as i32)
                .map(|(_, got, n)| json!([got, n])),
            "terminate_download" => Ok(json!(api.terminate_download(h))),
            "dimensions" => api.dimensions(h).map(|(r, c)| json!([r, c])),
            "save_csv" => api
                .save_csv(h, Path::new(s(&step, "path")), step.get("repeat").and_then(Value::as_bool).unwrap_or(false))
                .map(|_| json!(null)),
            "save_txt" => api.save_txt(h, Path::new(s(&step, "path"))).map(|_| json!(null)),
            "save_xlsx" => api.save_xlsx(h, Path::new(s(&step, "path"))).map(|_| json!(null)),
            "save_xls" => api.save_xls(h, Path::new(s(&step, "path"))).map(|_| json!(null)),
            "supports_period_change" => Ok(json!(api.supports_period_change())),
            "connect_data_source" => api.connect_data_source(&step["profile"]).map(|_| json!(null)),
            "get_time_control_point" => api
                .get_time_control_point(h, s(&step, "label"), step.get("order").and_then(Value::as_i64).unwrap_or(0) as i32, step.get("unit").and_then(Value::as_i64).map(|n| n as i32))
                .map(|(cp, place)| json!([cp, place])),
            "list_time_control_points" => api.list_time_control_points(h, true).map(|v| {
                json!(v
                    .iter()
                    .map(|p| json!({"location": p.location, "index": p.index, "name": p.name, "type": p.ctype, "type_name": crate::navi::type_name(p.ctype), "is_time": p.is_time}))
                    .collect::<Vec<_>>())
            }),
            "get_name_cp" => Ok(json!(api.get_name_cp(cp_of(&step)))),
            "get_period" => Ok(period_json(api.get_period(cp_of(&step)))),
            "change_period" => api
                .change_period(cp_of(&step), int(&step, "condition"), s(&step, "from"), s(&step, "to"), s(&step, "beginning"))
                .map(|_| json!(null)),
            "apply_period" => api.apply_period(h, s(&step, "label"), int(&step, "condition"), s(&step, "from"), s(&step, "to")).map(|r| {
                json!({"handle": r.handle, "locate": r.locate, "label": r.label, "before": period_json(r.before), "after": period_json(r.after)})
            }),
            "list_control_points" => api
                .list_control_points(h, true, step.get("with_categories").and_then(Value::as_i64).unwrap_or(0))
                .map(|v| json!(v.iter().map(|p| p.to_json()).collect::<Vec<_>>())),
            "reload_categories" => api
                .reload_categories(cp_of(&step), s(&step, "key"), step.get("search").and_then(Value::as_i64).unwrap_or(0) as i32)
                .map(|l| json!([l.loaded, l.form, l.tried])),
            "category_number" => api.category_number(cp_of(&step), int(&step, "locate")).map(|(n, e)| json!([n, e])),
            "list_categories" => api
                .list_categories(
                    cp_of(&step),
                    step.get("limit").and_then(Value::as_i64).unwrap_or(2000),
                    int(&step, "locate"),
                    step.get("reload").and_then(Value::as_bool).unwrap_or(true),
                    s(&step, "key"),
                )
                .map(|c| json!([c.count, c.values, c.error])),
            "axis_categories" => {
                api.axis_categories(h, &crate::navi::Spec::from_json(&step["spec"]), step.get("limit").and_then(Value::as_i64).unwrap_or(8000))
            }
            "probe_category_prefix" => api.probe_category_prefix(cp_of(&step), s(&step, "key")).map(|p| p.to_json()),
            "control_point_handle" => api.control_point_handle(h, &crate::navi::Spec::from_json(&step["spec"])).map(|(cp, how)| json!([cp, how])),
            "apply_row_categories" => api.apply_row_categories(h, &crate::navi::Spec::from_json(&step["spec"])),
            "change_condition_cp" => api.change_condition_cp(cp_of(&step), s(&step, "category"), int(&step, "target")).map(|_| json!(true)),
            "apply_row_period" => api.apply_row_period(h, &crate::navi::Spec::from_json(&step["spec"])),
            "supports_column_split" => Ok(json!(api.supports_column_split())),
            "supports_data_item_enum" => Ok(json!(api.supports_data_item_enum())),
            "supports_row_split" => Ok(json!(api.supports_row_split())),
            "get_name_di" => {
                let (name, why) = api.get_name_di(int(&step, "di"));
                Ok(json!([name, why]))
            }
            "field_number" => {
                let (n, why) = api.field_number(h);
                Ok(json!([n, why]))
            }
            "get_data_item" => api.get_data_item(h, s(&step, "label"), step.get("locate").and_then(Value::as_i64).unwrap_or(4) as i32, int(&step, "order")).map(|v| json!(v)),
            "remove_data_item" => api.remove_data_item(h, int(&step, "di")).map(|_| json!(null)),
            "list_data_items" => api.list_data_items(h, true).map(|v| json!(v.iter().map(|d| d.to_json()).collect::<Vec<_>>())),
            "di_diag" => Ok(json!(api.di_diag())),
            "classify_columns" => Ok(json!(api.classify_columns(h, &strings(&step, "names")))),
            "column_layout" => api.column_layout(h, &strings(&step, "columns"), true),
            "apply_column_split" => api.apply_column_split(h, &strings(&step, "drop")).map(|v| json!(v)),
            "change_condition_di" => api.change_condition_di(int(&step, "di"), &cond_of(&step["cond"])).map(|_| json!(true)),
            "get_condition_di" => Ok(json!(api.get_condition_di(int(&step, "di")).map(|c| c.to_json()))),
            "change_cond_period" => api.change_cond_period(int(&step, "di"), step["spec"].as_object().unwrap_or(&Default::default())).map(|_| json!(true)),
            "cond_period_forms" => api
                .cond_period_forms(step["spec"].as_object().unwrap_or(&Default::default()))
                .map(|v| json!(v.into_iter().map(|(a, b, c, d)| json!([a, b, c, d])).collect::<Vec<_>>())),
            "apply_cond_period" => {
                let period = crate::period::normalize(step["period"].as_object().unwrap_or(&Default::default())).map_err(|_| "期間が正しくありません".to_string())?;
                let today = crate::period::parse_date(s(&step, "today")).ok_or("today が読めません")?;
                api.apply_cond_period(h, s(&step, "item"), &|sample| crate::period::compute(&period, today, sample).ok().flatten().unwrap_or_default())
            }
            "period_flow" => {
                // 期間を当てて（apply_dynamic_period）、実行の直前に確かめ直す（ensure_period_before_execute）
                let conds = if s(&step, "rne_path").is_empty() {
                    None
                } else {
                    crate::rnelayout::read_conditions(s(&step, "rne_path")).map_err(|_| "RNE の条件欄を読めません".to_string())?
                };
                let now = crate::period::parse_date(s(&step, "today"))
                    .and_then(|d| chrono::NaiveDate::from_ymd_opt(d.year as i32, d.month, d.day))
                    .and_then(|d| d.and_hms_opt(9, 0, 0))
                    .ok_or("today が読めません")?;
                let job = step["job"].as_object().cloned().unwrap_or_default();
                let mut log = Vec::new();
                let flow = (|| -> Result<Value, crate::export::ExportErr> {
                    let mut spec = crate::periodrun::apply_dynamic_period(&api, h, &job, now, conds.as_deref(), "線", &mut log)?;
                    if step.get("disturb").and_then(Value::as_bool).unwrap_or(false) {
                        // 条件の付け替えなどで期間が元に戻った場面（DLL の期間をわざと戻す）
                        if let Some(sp) = spec.as_ref() {
                            if let Some(hi) = sp.get("h_item").and_then(Value::as_i64) {
                                let back = json!({"range": "between", "lvalue": "2020/01/01", "rvalue": "2020/01/02"});
                                let _ = api.change_cond_period(hi as i32, back.as_object().unwrap_or(&Default::default()));
                            } else if let Some(hc) = sp.get("h_cp").and_then(Value::as_i64) {
                                let _ = api.change_period(hc as i32, 0, "20250400", "20250600", "");
                            }
                        }
                    }
                    if step.get("ensure").and_then(Value::as_bool).unwrap_or(false) {
                        crate::periodrun::ensure_period_before_execute(&api, spec.as_mut(), "線", &mut log)?;
                    }
                    Ok(spec.map_or(Value::Null, Value::Object))
                })();
                flow.map_err(|e| match e {
                    crate::export::ExportErr::Fail(m) => Fail::Other(m),
                    crate::export::ExportErr::Unsure => Fail::Other("unsure".into()),
                })
            }
            "apply_row_condition" => api.apply_row_condition(h, step["spec"].as_object().unwrap_or(&Default::default())),
            "relax_condition" => api.relax_condition(h, s(&step, "item"), s(&step, "hint")),
            "log" => Ok(json!(api.take_log())),
            "close_catalog" => {
                api.close_catalog();
                Ok(json!(null))
            }
            "close_session" => {
                api.close_session();
                Ok(json!(null))
            }
            other => return Err(format!("未対応の操作: {other}")),
        };
        out.push(match r {
            Ok(v) => json!({"ok": v}),
            Err(e) => json!({"error": e.to_string()}),
        });
    }
    Ok(json!(out))
}

/// 調べる（inspect::catalog_inspect）を、偽の DLL へ流す。tests/test_rust_inspect.py が、Python の process_catalog_inspect と答えを比べる。
fn navi_inspect(a: &Value) -> Result<Value, String> {
    use crate::inspect::{catalog_inspect, Ask};
    use crate::navi::{Codec, Navi};
    use std::path::Path;
    let mut api = Navi::load(Path::new(s(a, "dll"))).map_err(|e| e.to_string())?.with_encoding(Codec::CP932);
    api.open_session("ok", "pw", "").map_err(|e| e.to_string())?;
    let (h, _) = api.open_catalog(Path::new(s(a, "path"))).map_err(|e| e.to_string())?;
    let strings = |k: &str| -> Vec<String> {
        a.get(k).and_then(Value::as_array).map(|v| v.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default()
    };
    let (want, known) = (strings("want"), strings("known"));
    let ask = Ask {
        want: &want,
        known: &known,
        read_names: a.get("read_names").and_then(Value::as_bool).unwrap_or(true),
        axis: a.get("axis"),
        limit: a.get("limit").and_then(Value::as_i64).unwrap_or(8000),
    };
    Ok(match catalog_inspect(&api, h, &ask) {
        Ok(d) => {
            let mut out = d.out;
            out.insert("ok".into(), json!(true));
            Value::Object(out)
        }
        Err(e) => json!({"ok": false, "error": e.to_string()}),
    })
}

/// 別プロセスでの読み取り（inspectrun::run_inspect_worker）。tests/test_rust_inspectrun.py が使う。
fn inspect_worker(a: &Value) -> Result<Value, String> {
    use std::time::Duration;
    let core = crate::routes::Core::with_program(std::path::Path::new(s(a, "program")));
    let obj = |k: &str| a.get(k).and_then(Value::as_object).cloned().unwrap_or_default();
    let want: Vec<String> = a
        .get("want")
        .and_then(Value::as_array)
        .map(|v| v.iter().filter_map(|x| x.as_str().map(String::from)).collect())
        .unwrap_or_default();
    let exe = std::path::PathBuf::from(s(a, "exe"));
    let secs = a.get("timeout").and_then(Value::as_u64).unwrap_or(60);
    Ok(Value::Object(crate::inspectrun::run_inspect_worker(&core, &exe, &obj("job"), &obj("cfg"), &want, Duration::from_secs(secs))))
}

/// 出力ファイルの見出し（inspectroutes::read_header_names）。Rust で読めない形は {"pass": true}。
fn header_names(a: &Value) -> Value {
    let job = a.get("job").and_then(Value::as_object).cloned().unwrap_or_default();
    match crate::inspectroutes::read_header_names(s(a, "path"), &job) {
        Ok(v) => json!({"names": v}),
        Err(_) => json!({"pass": true}),
    }
}

/// 行分割の下調べの計算（rowplan）。tests/test_rust_rowplan.py が、Python の同じ関数と比べる。
fn row_plan(a: &Value) -> Value {
    use crate::rowplan as r;
    let job = a.get("job").and_then(Value::as_object).cloned().unwrap_or_default();
    let strs = |k: &str| -> Vec<String> {
        a.get(k).and_then(Value::as_array).map(|v| v.iter().map(|x| x.as_str().unwrap_or("").to_string()).collect()).unwrap_or_default()
    };
    let pass = || json!({"pass": true});
    match s(a, "fn") {
        "scores" => match r::axis_balance_scores(s(a, "path"), &job, &strs("names")) {
            Ok(m) => Value::Object(
                m.into_iter()
                    .map(|(k, v)| {
                        (k, json!({"top_share": v.top_share, "distinct": v.distinct, "rows": v.rows, "blank_rows": v.blank_rows}))
                    })
                    .collect::<Map<String, Value>>(),
            ),
            Err(_) => pass(),
        },
        "candidates" => match r::row_split_candidates(
            s(a, "path"),
            &job,
            &strs("columns"),
            &strs("removable"),
            a.get("parts").and_then(Value::as_i64).unwrap_or(2),
        ) {
            Ok(Some(v)) => v,
            Ok(None) => Value::Null,
            Err(_) => pass(),
        },
        "breakdown" => r::row_split_breakdown(a.get("timing").and_then(Value::as_object)),
        _ => pass(),
    }
}

/// 行分割の軸を選ぶ規則（rowaxis）。tests/test_rust_rowaxis.py が、Python の同じ関数と比べる。
fn row_axis(a: &Value) -> Value {
    use crate::rowaxis as r;
    let axes: Vec<Map<String, Value>> =
        a.get("axes").and_then(Value::as_array).map(|v| v.iter().filter_map(|x| x.as_object().cloned()).collect()).unwrap_or_default();
    let parts = a.get("parts").and_then(Value::as_i64).unwrap_or(2);
    let blocked: r::Blocked = a
        .get("blocked")
        .and_then(Value::as_object)
        .map(|m| {
            m.iter()
                .map(|(k, v)| {
                    (
                        k.clone(),
                        v.get("reason")
                            .map(|x| if crate::pyish::truthy(x) { crate::pyish::py_str(x) } else { String::new() })
                            .unwrap_or_default(),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    let scores: std::collections::HashMap<String, r::Score> = a
        .get("scores")
        .and_then(Value::as_object)
        .map(|m| {
            m.iter()
                .map(|(k, v)| {
                    (
                        k.clone(),
                        r::Score {
                            top_share: v["top_share"].as_f64().unwrap_or(0.0),
                            distinct: v["distinct"].as_i64().unwrap_or(0),
                            rows: v["rows"].as_i64().unwrap_or(0),
                            blank_rows: v["blank_rows"].as_i64().unwrap_or(0),
                        },
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    let pass = || json!({"pass": true});
    match s(a, "fn") {
        "usable" => match axes.first().map(|x| r::axis_usable(x, parts)) {
            Some(Ok((ok, why))) => json!([ok, why]),
            _ => pass(),
        },
        "cost" => match axes.first().map(|x| r::row_filter_cost(x, parts)) {
            Some(Ok((n, c))) => json!([n, c]),
            _ => pass(),
        },
        "toolong" => match axes.first().map(|x| r::axis_filter_too_long(x, parts)) {
            Some(Ok(t)) => json!(t),
            _ => pass(),
        },
        "pick" => match r::pick_row_axis(&axes, parts, s(a, "prefer"), &blocked) {
            Ok((best, ranked)) => json!([best, ranked]),
            Err(_) => pass(),
        },
        "pick_mode" => match r::pick_row_axis_by_mode(
            &axes,
            parts,
            s(a, "mode"),
            a.get("index").and_then(Value::as_i64).unwrap_or(1),
            s(a, "name"),
            &scores,
            &blocked,
        ) {
            Ok((best, ranked, why)) => json!([best, ranked, why]),
            Err(_) => pass(),
        },
        "choice" => {
            let data = a.get("data").and_then(Value::as_object).cloned().unwrap_or_default();
            let job = a.get("job").and_then(Value::as_object).cloned().unwrap_or_default();
            let c = r::row_axis_choice(&data, &job);
            json!({"mode": c.mode, "index": c.index, "name": c.name})
        }
        _ => pass(),
    }
}

/// 保存済みの実測と出力ファイルの重み（splitdata）。tests/test_rust_splitdata.py が、Python の同じ関数と比べる。
fn split_data(a: &Value) -> Value {
    use crate::splitdata as d;
    let key = a.get("key").and_then(Value::as_str);
    let conn = || rusqlite::Connection::open_with_flags(s(a, "db"), rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).ok();
    match s(a, "fn") {
        "trials" => match conn() {
            Some(c) => json!(d::load_split_trials(&c, key)
                .iter()
                .map(|t| json!({"parts": t.parts, "observed_speedup": t.observed, "samples": t.samples}))
                .collect::<Vec<_>>()),
            None => json!({"pass": true}),
        },
        "incompatible" => match conn() {
            Some(c) => json!(d::split_incompatible(&c, key.unwrap_or(""))),
            None => json!({"pass": true}),
        },
        "link" => match conn().map(|c| d::split_link_profile(&c, key)) {
            Some(Ok(v)) => v,
            _ => json!({"pass": true}),
        },
        "weights" => {
            let job = a.get("job").and_then(Value::as_object).cloned().unwrap_or_default();
            let cols: Vec<String> = a
                .get("columns")
                .and_then(Value::as_array)
                .map(|v| v.iter().map(|x| x.as_str().unwrap_or("").to_string()).collect())
                .unwrap_or_default();
            match d::column_weights(s(a, "path"), &job, &cols) {
                Ok(Some(w)) => json!({"rows": w.rows, "total_bytes": w.total_bytes,
                    "columns": w.columns.iter().map(|(k, v)| (k.clone(), json!({"bytes": v.0, "fill_ratio": v.1}))).collect::<Map<String, Value>>(),
                    "masks": w.masks.iter().map(|(k, v)| (k.clone(), json!(v))).collect::<Map<String, Value>>()}),
                Ok(None) => Value::Null,
                Err(_) => json!({"pass": true}),
            }
        }
        _ => json!({"pass": true}),
    }
}

/// 列分割の見積もり（splitmodel）。tests/test_rust_splitmodel.py が、Python の同じ関数と比べる。
fn split_model(a: &Value) -> Value {
    use crate::splitmodel as m;
    let strs = |k: &str| -> Vec<String> {
        a.get(k).and_then(Value::as_array).map(|v| v.iter().map(|x| x.as_str().unwrap_or("").to_string()).collect()).unwrap_or_default()
    };
    let (columns, removable) = (strs("columns"), strs("removable"));
    let weights = a.get("weights").and_then(m::Weights::from_json);
    let timing = a.get("timing").and_then(m::Timing::from_json);
    let headroom = a.get("link").and_then(m::headroom_of);
    let parts = a.get("parts").and_then(Value::as_i64).unwrap_or(2);
    let settings = a.get("settings").and_then(Value::as_object).cloned().unwrap_or_default();
    let trials: Vec<m::Trial> = a
        .get("trials")
        .and_then(Value::as_array)
        .map(|v| {
            v.iter()
                .map(|t| m::Trial {
                    parts: t["parts"].as_i64().unwrap_or(0),
                    observed: t["observed_speedup"].as_f64().unwrap_or(0.0),
                    samples: 0,
                })
                .collect()
        })
        .unwrap_or_default();
    match s(a, "fn") {
        "payload" => m::split_payload_profile(&columns, &removable, weights.as_ref()).to_json(),
        "ratio" => json!(m::split_transfer_ratio(&columns, &removable, parts, weights.as_ref())),
        "gain" => json!(m::predict_split_gain(&columns, &removable, parts, timing.as_ref(), weights.as_ref(), headroom)),
        "cap" => {
            let (cap, note) = m::split_volume_cap(
                weights.as_ref(),
                timing.as_ref(),
                a["min_part_mb"].as_f64().unwrap_or(2.0),
                a["min_gain_seconds"].as_f64().unwrap_or(5.0),
            );
            json!([cap, note])
        }
        "recommend" => match m::recommend_split_parts(
            &columns,
            &removable,
            a.get("max_parts").and_then(Value::as_i64).unwrap_or(4),
            &trials,
            timing.as_ref(),
            weights.as_ref(),
            &settings,
            headroom,
        ) {
            Some((best, gain, details)) => json!([best, gain, details]),
            None => json!({"pass": true}),
        },
        "reason" => m::split_gain_reason(&columns, &removable, parts, timing.as_ref(), weights.as_ref()),
        "anchors" => {
            let (c, cov) = m::pick_anchor_columns(&removable, weights.as_ref(), a.get("limit").and_then(Value::as_i64).unwrap_or(3));
            json!([c, cov])
        }
        "useful" => json!(m::split_useful_parts(headroom)),
        "breakeven" => json!(m::split_breakeven_share(a.get("slope").and_then(Value::as_f64))),
        _ => json!({"pass": true}),
    }
}

pub fn call(name: &str, a: &Value) -> Result<Value, String> {
    let env_map: Map<String, Value> = a.get("env").and_then(Value::as_object).cloned().unwrap_or_default();
    let env = move |k: &str| env_map.get(k).and_then(Value::as_str).map(String::from);
    Ok(match name {
        "navi_run" => navi_run(a)?,
        "navi_inspect" => navi_inspect(a)?,
        "inspect_worker" => inspect_worker(a)?,
        "header_names" => header_names(a),
        "read_extract" => {
            let strings = |v: &Value| -> Vec<String> {
                v.as_array().map(|x| x.iter().map(|y| y.as_str().unwrap_or("").to_string()).collect()).unwrap_or_default()
            };
            let layout = a["layout"].as_object().map(|l| crate::rnelayout::Layout {
                crosstab: true,
                side: strings(&l["side"]),
                head: strings(&l["head"]),
                data: strings(&l["data"]),
                detail_only: false,
            });
            let job = a["job"].as_object().cloned().unwrap_or_default();
            let shape = crate::extract::header_shape(job.get("type"), layout.as_ref());
            let enc = job.get("_intermediate_encoding").and_then(Value::as_str).unwrap_or("");
            match crate::extract::read_extract(
                std::path::Path::new(s(a, "path")),
                &shape,
                enc,
                a["reject"] == json!(true),
                a["expected_rows"].as_i64(),
                a["expected_cols"].as_i64(),
            ) {
                Ok(x) => json!({"headers": x.headers, "body": x.body}),
                Err(crate::export::ExportErr::Fail(m)) => json!({"error": m}),
                Err(crate::export::ExportErr::Unsure) => json!({"unsure": true}),
            }
        }
        "period_pure" => {
            let conds_of = |v: &Value| -> Option<Vec<crate::rnelayout::Cond>> {
                v.as_array().map(|a| {
                    a.iter()
                        .map(|c| crate::rnelayout::Cond {
                            name: c["name"].as_str().unwrap_or("").to_string(),
                            keys: Vec::new(),
                            code: 0,
                            id: 0,
                            value: c["value"].as_str().unwrap_or("").to_string(),
                            range: c["range"].as_i64().unwrap_or(0),
                            date: c["date"].as_bool().unwrap_or(false),
                        })
                        .collect()
                })
            };
            let mut out = Vec::new();
            for c in a["cases"].as_array().cloned().unwrap_or_default() {
                let r = match c["kind"].as_str().unwrap_or("") {
                    "cond_readback" => json!(crate::periodrun::cond_readback_verdict(
                        c["spec"].as_object().unwrap_or(&Default::default()),
                        c.get("got").filter(|g| !g.is_null())
                    )),
                    "period_readback" => {
                        let mut spec = c["spec"].as_object().cloned().unwrap_or_default();
                        let got = c.get("got").filter(|g| !g.is_null()).map(|g| crate::navi::Period {
                            condition: g["condition"].as_i64().unwrap_or(0) as i32,
                            from: g["from"].as_str().unwrap_or("").to_string(),
                            to: g["to"].as_str().unwrap_or("").to_string(),
                        });
                        let mut log = Vec::new();
                        let v = crate::periodrun::period_readback(&mut spec, c["stage"].as_str().unwrap_or(""), got.as_ref(), "", &mut log);
                        json!([v, spec.get("_before").cloned().unwrap_or(Value::Null)])
                    }
                    _ => {
                        let conds = conds_of(&c["conds"]);
                        let (item, why) = crate::periodrun::resolve_cond_item(c["saved"].as_str().unwrap_or(""), conds.as_deref());
                        json!([item, why])
                    }
                };
                out.push(r);
            }
            json!(out)
        }
        "publish" => {
            use crate::publish as pb;
            let path = |k: &str| std::path::PathBuf::from(s(a, k));
            let roots = pb::Roots { local_root: path("local_root"), local_backup: path("local_backup") };
            let mut opts = pb::Opts::new(a["generations"].as_i64().unwrap_or(3));
            opts.backup_enabled = a["backup_enabled"].as_bool().unwrap_or(true);
            opts.retention_days = a["retention_days"].as_i64().unwrap_or(30);
            opts.backup_mode = a["backup_mode"].as_str().unwrap_or("generations").to_string();
            opts.busy_first = a["busy_first"].as_u64().unwrap_or(0) as u32;
            opts.timing = pb::Timing {
                grace: a["grace"].as_f64().unwrap_or(0.0),
                deadline: a["deadline"].as_f64().unwrap_or(1.0),
                backoff: a["backoff"].as_array().map(|x| x.iter().filter_map(Value::as_f64).collect()).unwrap_or_else(|| vec![0.05]),
            };
            let now = chrono::NaiveDate::from_ymd_opt(2026, 12, 11).and_then(|d| d.and_hms_opt(9, 5, 7)).unwrap_or_default();
            let mut log = Vec::new();
            let r = match s(a, "fn") {
                "apply_pending" => pb::apply_pending(&path("dst"), &path("backup_root"), &roots, &opts, now, None, None, &mut log)
                    .map(|x| json!({"applied": x.map(|p| p.to_string_lossy().into_owned())})),
                _ => pb::publish(
                    &path("src"),
                    &path("dst"),
                    &path("backup_root"),
                    &roots,
                    &opts,
                    a["from_pending"].as_bool().unwrap_or(false),
                    now,
                    None,
                    &mut log,
                )
                .map(|p| match p {
                    pb::Published::Done { path } => json!({"published": true, "path": path}),
                    pb::Published::Pending { path, pending, reason, winerror, waited, attempts, advice } => json!({
                        "published": false, "path": path, "pending": pending, "reason": reason, "winerror": winerror, "waited": waited,
                        "attempts": attempts, "advice": advice
                    }),
                }),
            };
            match r {
                Ok(v) => json!({"ok": v}),
                Err(pb::PublishErr::Permission(m)) => json!({"error": m, "kind": "permission"}),
                Err(pb::PublishErr::Io(m)) => json!({"error": m, "kind": "io"}),
                Err(pb::PublishErr::Unsure) => json!({"unsure": true}),
            }
        }
        "fingerprint" => {
            use crate::publish as pb;
            let roots = pb::Roots { local_root: std::path::PathBuf::from(s(a, "local_root")), local_backup: std::path::PathBuf::new() };
            let target = std::path::PathBuf::from(s(a, "target"));
            match s(a, "op") {
                "digest" => json!(pb::intermediate_fingerprint(std::path::Path::new(s(a, "path")))),
                "remember" => {
                    pb::remember_published(
                        &roots,
                        &target,
                        s(a, "digest"),
                        a["rows"].as_i64().unwrap_or(0),
                        a["cols"].as_i64().unwrap_or(0),
                        "2026-12-11T09:05:07",
                    );
                    json!(null)
                }
                _ => json!(pb::unchanged_since_last(&roots, &target, s(a, "digest"))),
            }
        }
        "export_data" => {
            let strings = |v: &Value| -> Vec<String> {
                v.as_array().map(|x| x.iter().map(|y| y.as_str().unwrap_or("").to_string()).collect()).unwrap_or_default()
            };
            let headers = strings(&a["headers"]);
            let body: Vec<Vec<String>> = a["body"].as_array().map(|r| r.iter().map(strings).collect()).unwrap_or_default();
            let job = a["job"].as_object().cloned().unwrap_or_default();
            let now = chrono::NaiveDate::from_ymd_opt(2026, 12, 10).and_then(|d| d.and_hms_opt(9, 5, 7)).unwrap_or_default();
            match crate::export::export_data(std::path::Path::new(s(a, "dst")), &job, &headers, &body, now) {
                Ok((r, c)) => json!({"ok": [r, c]}),
                Err(crate::export::ExportErr::Fail(m)) => json!({"error": m}),
                Err(crate::export::ExportErr::Unsure) => json!({"unsure": true}),
            }
        }
        "accdb_prepare" => {
            let strings = |v: &Value| -> Vec<String> {
                v.as_array().map(|x| x.iter().map(|y| y.as_str().unwrap_or("").to_string()).collect()).unwrap_or_default()
            };
            let headers = strings(&a["headers"]);
            let body: Vec<Vec<String>> = a["body"].as_array().map(|r| r.iter().map(strings).collect()).unwrap_or_default();
            let kinds_owned = strings(&a["kinds"]);
            let kinds: Vec<&str> = kinds_owned.iter().map(String::as_str).collect();
            let hex = |b: Vec<u8>| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
            let table = s(a, "table");
            match (crate::accdb::bulk_csv(&headers, &body), crate::accdb::schema_ini(&headers, &kinds)) {
                (Ok(c), Ok(i)) => json!({
                    "csv": hex(c),
                    "schema": hex(i),
                    "ddl": crate::accdb::create_table_sql_by_kind(table, &headers, &kinds),
                    "insert": crate::accdb::insert_select_sql(table, s(a, "dir")),
                    "count": crate::accdb::count_sql(table),
                    "bulk_dir": crate::accdb::bulk_dir_of(std::path::Path::new(s(a, "dst"))).to_string_lossy(),
                }),
                (Err(e), _) | (_, Err(e)) => json!({"error": e}),
            }
        }
        "cp932_encode" => json!(a["texts"]
            .as_array()
            .map(|v| v
                .iter()
                .map(|t| match crate::navi::cp932_encode(t.as_str().unwrap_or("")) {
                    Ok(b) => json!(b.iter().map(|x| format!("{x:02x}")).collect::<String>()),
                    Err(_) => Value::Null,
                })
                .collect::<Vec<_>>())
            .unwrap_or_default()),
        "count_csv" => match crate::variantscount::count_csv(std::path::Path::new(s(a, "path")), s(a, "item")) {
            Ok(v) => v,
            Err(e) => json!({"error": e}),
        },
        "split_model" => split_model(a),
        "split_data" => split_data(a),
        "row_axis" => row_axis(a),
        "row_plan" => row_plan(a),
        "data_source_profiles" => {
            json!(crate::inspect::data_source_profiles(a.get("conn").filter(|v| !v.is_null()), s(a, "user"), s(a, "password")))
        }
        "navi_decode_out" => navi_decode_out(a),
        "navi_scan" => navi_scan(a),
        "navi_status" => navi_status(a),
        "navi_hints" => json!(a["codes"]
            .as_array()
            .map(|v| v.as_slice())
            .unwrap_or(&[])
            .iter()
            .map(|c| crate::navi::error_hint(c.as_i64().unwrap_or(0)))
            .collect::<Vec<_>>()),
        "navi_pick" => navi_pick(a),
        // M 言語の字句解析（tests/test_rust_mlex.py）。字の仕分けの表は全コードポイントで、字句は式ごとに Python と比べる
        "pychar_ranges" => {
            use crate::pychar as pc;
            let r = |f: &dyn Fn(char) -> bool| json!(pc::ranges_of(f));
            json!({"version": pc::UNICODE_VERSION, "isalpha": r(&pc::isalpha), "isdigit": r(&pc::isdigit), "isdecimal": r(&pc::isdecimal),
                   "isnumeric": r(&pc::isnumeric), "isalnum": r(&pc::isalnum), "isspace": r(&pc::isspace), "id_extra": r(&pc::is_id_extra),
                   "unassigned": r(&pc::is_unassigned),
                   "digit_value": (0..0x110000u32).filter_map(|cp| char::from_u32(cp).and_then(|c| pc::digit_value(c).map(|v| json!([cp, v])))).collect::<Vec<_>>()})
        }
        "m_tokenize" => json!(a["sources"]
            .as_array()
            .map(|v| v.as_slice())
            .unwrap_or(&[])
            .iter()
            .map(|s| m_tokenize(s.as_str().unwrap_or("")))
            .collect::<Vec<_>>()),
        "m_parse" => json!(a["sources"]
            .as_array()
            .map(|v| v.as_slice())
            .unwrap_or(&[])
            .iter()
            .map(|s| m_parse(s.as_str().unwrap_or("")))
            .collect::<Vec<_>>()),
        // クエリの集まり（mlang/document.rs）。文ごとに、名前・主・補助・種類・ステップ・ステップの場所・つながり・足りない名前
        "m_document" => json!(a["texts"]
            .as_array()
            .map(|v| v.as_slice())
            .unwrap_or(&[])
            .iter()
            .map(|x| m_document(x.as_str().unwrap_or("")))
            .collect::<Vec<_>>()),
        // 文を casefold で畳む（Python の str.casefold との突き合わせ用）
        "casefold" => json!(a["texts"]
            .as_array()
            .map(|v| v.as_slice())
            .unwrap_or(&[])
            .iter()
            .map(|x| crate::casefold::casefold(x.as_str().unwrap_or("")))
            .collect::<Vec<_>>()),
        "m_libnames" => json!({"names": crate::mlang::libnames::LIBRARY_NAMES, "namespaces": crate::mlang::libnames::NAMESPACES,
                               "ported": crate::mlang::library::functions().iter().map(|(n, _)| n.clone()).collect::<Vec<_>>()}),
        "m_eval" => {
            // 「いま」を固定して評価する（"now": "2026-03-15T10:20:30"。Python の Host(now=…) に当たる）
            let now = a["now"].as_str().and_then(|t| chrono::NaiveDateTime::parse_from_str(t, "%Y-%m-%dT%H:%M:%S%.f").ok());
            crate::mlang::clock::set_now(now);
            let out = json!(a["sources"]
                .as_array()
                .map(|v| v.as_slice())
                .unwrap_or(&[])
                .iter()
                .map(|s| m_eval(s.as_str().unwrap_or(""), a["row_cap"].as_u64().map(|n| n as usize)))
                .collect::<Vec<_>>());
            crate::mlang::clock::set_now(None);
            out
        }
        "m_doc_eval" => json!(a["cases"].as_array().map(|v| v.as_slice()).unwrap_or(&[]).iter().map(m_doc_eval).collect::<Vec<_>>()),
        "m_ops" => json!(a["cases"].as_array().map(|v| v.as_slice()).unwrap_or(&[]).iter().map(m_op).collect::<Vec<_>>()),
        "data_root" => {
            let place = opt(a, "place").map(PathBuf::from);
            let (root, src) = paths::data_root(Path::new(s(a, "base")), &env, place.as_deref());
            json!([p2s(root), src])
        }
        "update_dir" => {
            let (root, src) = paths::update_dir_with(Path::new(s(a, "app_root")), opt(a, "shared"));
            json!([p2s(root), src])
        }
        "release_root" => json!(p2s(paths::release_root(Path::new(&paths::py_path(s(a, "path")))))),
        "path_kind" => json!(paths::path_kind(s(a, "value"))),
        "expand" => json!(paths::expand(s(a, "value"))),
        "portable" => json!(paths::portable(s(a, "value"), opt(a, "home").map(Path::new))),
        "users_root" => json!(p2s(paths::users_root(Path::new(s(a, "place"))))),
        "user_dir" => json!(paths::user_dir(opt(a, "place").map(Path::new), &env).map(p2s)),
        "logon_name" => json!(paths::logon_name(&env)),
        "py_path" => json!(paths::py_path(s(a, "value"))),
        // Windows の流儀（OS によらず）: Linux の試験でも Python の PureWindowsPath・ntpath と比べる
        "py_path_nt" => json!(paths::py_path_nt(s(a, "value"))),
        "expand_user_nt" => json!(paths::expand_user_nt(s(a, "value"), &env)),
        "resolve" => json!(paths::resolve(s(a, "value"))),
        "rel_bases" => json!(bases(a).rel_bases()),
        "resolve_path" => json!(bases(a).resolve_path(opt(a, "value"), opt(a, "base"))),
        "resolve_in" => json!(bases(a).resolve_in(s(a, "value"), opt(a, "folder"))),
        "locate" => Value::Object(bases(a).locate(s(a, "value"), opt(a, "folder"))),
        "to_relative" => json!(bases(a).to_relative(s(a, "path"), a["inside_only"].as_bool().unwrap_or(false))),
        // symnavim.conf の読み方（configparser と同じ決まり）。書き方の誤りは種類だけ（Python の例外の文言は同じにならない）
        "parse_conf" => match crate::secret::parse_conf(s(a, "text")) {
            Ok(d) => json!({"ok": d}),
            Err(Ok(_)) => json!({"syntax": true}),
            Err(Err(m)) => json!({"error": m}),
        },
        "read_conf_text" => match crate::secret::read_conf_text(
            &a["bytes"].as_array().map(|v| v.iter().filter_map(|x| x.as_u64()).map(|x| x as u8).collect::<Vec<u8>>()).unwrap_or_default(),
        ) {
            Ok(t) => json!({"ok": t}),
            Err(m) => json!({"error": m}),
        },
        // Windows の資格情報マネージャー（試験用の名前で）。Rust が書いた物を Python が読めるか、その逆も
        #[cfg(windows)]
        "win_vault" => {
            let v = crate::secret::Vault::Windows(s(a, "target").into());
            match s(a, "op") {
                "save" => json!(v.save(a["data"].as_object().ok_or("data が辞書ではありません")?).map_err(|e| e.to_string())?),
                "load" => v.load()?.unwrap_or(Value::Null),
                "delete" => json!(v.delete()?),
                op => return Err(format!("知らない操作: {op}")),
            }
        }
        // 設定の読み出し（config.rs・naming.rs）。Python だけが読める形のときは {"pass": true}
        "py_str" => json!(crate::pyish::py_str(&a["v"])),
        "normalize_variants" => passed(crate::config::normalize_variants(&a["v"])),
        "normalize_viewer" => passed(crate::config::normalize_viewer(&a["v"])),
        "normalize_post" => passed(crate::config::normalize_post(&a["v"])),
        "normalize_group" => json!(crate::config::normalize_group(a.get("v"))),
        "normalize_layout" => passed(crate::config::normalize_layout(a["d"].as_object().ok_or("d が辞書ではありません")?)),
        "normalize_recipe" => passed(crate::config::normalize_recipe(a["d"].as_object().ok_or("d が辞書ではありません")?)),
        "normalize_query" => crate::config::normalize_query(a["d"].as_object().ok_or("d が辞書ではありません")?),
        "normalize_output_format" => json!(naming::normalize_output_format(a.get("value"), a.get("filename"))),
        "canonical_output_file" => json!(naming::canonical_output_file(a.get("filename"), s(a, "fmt"))),
        "job_extra_formats" => match naming::job_extra_formats(a["job"].as_object().ok_or("job が辞書ではありません")?) {
            Some(v) => json!(v),
            None => json!({"pass": true}),
        },
        "strftime" => match naming::strftime(when(a)?, s(a, "fmt")) {
            Ok(t) => json!(t),
            Err(_) => json!({"error": true}),
        },
        "format_custom_datetime" => json!(naming::format_custom_datetime(when(a)?, s(a, "pattern"))),
        "apply_date_offset" => match naming::apply_date_offset(when(a)?, s(a, "offset")) {
            Ok(t) => json!(t.format("%Y-%m-%dT%H:%M:%S%.6f").to_string()),
            Err(_) => json!({"error": true}),
        },
        "apply_text_op" => json!(naming::apply_text_op(s(a, "value"), s(a, "arg"))),
        "split_source_offset" => json!(naming::split_source_offset(s(a, "key"))),
        "has_template_variables" => json!(naming::has_template_variables(s(a, "pattern"))),
        "render_filename_template" | "render_filename_segments" => {
            let job = a["job"].as_object().cloned().unwrap_or_default();
            let t = naming::Tokens::new(&job, opt(a, "rne_path"), when(a)?);
            let r = if name == "render_filename_template" {
                naming::render_filename_template(s(a, "template"), &t).map(|x| json!(x))
            } else {
                naming::render_filename_segments(s(a, "template"), &t)
                    .map(|v| json!(v.into_iter().map(|(t, v)| json!({"text": t, "var": v})).collect::<Vec<_>>()))
            };
            r.unwrap_or_else(|_| json!({"error": true}))
        }
        "render_path_template" => {
            let job = a["job"].as_object().cloned().unwrap_or_default();
            let t = naming::Tokens::new(&job, opt(a, "rne_path"), when(a)?);
            crate::variants::render_path_template(s(a, "template"), &t).map(|x| json!(x)).unwrap_or_else(|_| json!({"error": true}))
        }
        "suggest_keys" => {
            let strs =
                |v: &Value| -> Vec<String> { v.as_array().into_iter().flatten().map(|x| x.as_str().unwrap_or("").to_string()).collect() };
            let rows = |v: &Value| -> Vec<Vec<String>> { v.as_array().into_iter().flatten().map(strs).collect() };
            json!(crate::joinrun::suggest_keys(&strs(&a["lh"]), &rows(&a["lr"]), &strs(&a["rh"]), &rows(&a["rr"]), 5))
        }
        "csv_row" => {
            let row: Vec<String> = a["row"].as_array().into_iter().flatten().map(|x| x.as_str().unwrap_or("").to_string()).collect();
            json!(crate::viewer::csv_row(&row, if s(a, "delimiter") == "\t" { '\t' } else { ',' }))
        }
        // 実行の記録（runs.rs）。設定の写しへ書く。日時は DATARELAY_FIXED_NOW で決める
        "record_job_run" | "record_rne_result" | "record_local_result" => {
            let mut core = crate::routes::Core::with_program(Path::new(s(a, "base")));
            if let Ok(t) = std::env::var("DATARELAY_FIXED_NOW") {
                core.fixed_now = chrono::NaiveDateTime::parse_from_str(&t, "%Y-%m-%dT%H:%M:%S%.f").ok();
            }
            let job = a["job"].as_object().cloned().unwrap_or_default();
            let result = a["result"].as_object().cloned().unwrap_or_default();
            let trigger = s(a, "trigger");
            let (one, rec) = match name {
                "record_rne_result" => {
                    let (one, rec) = crate::runs::from_rne_result(&job, &result, trigger);
                    (one, rec)
                }
                "record_local_result" => (Value::Null, crate::runs::from_local_result(&job, &result, trigger)),
                _ => {
                    let r = &a["record"];
                    let rec = crate::runs::JobRecord {
                        job_id: r["job_id"].clone(),
                        job_name: r["job_name"].clone(),
                        status: s(r, "status").into(),
                        trigger: s(r, "trigger").into(),
                        detail: s(r, "detail").into(),
                        rows: r["rows"].clone(),
                        cols: r["cols"].clone(),
                        output_file: s(r, "output_file").into(),
                        metrics: r["metrics"].clone(),
                    };
                    (Value::Null, rec)
                }
            };
            let written = crate::runs::record_job_run(&core, &rec).is_ok();
            core.settle_writes("probe");
            json!({"one": one, "written": written})
        }
        // RNE 単位の控え（runs.rs）と、その鍵・指紋・端末
        "rne_notes" => {
            let mut core = crate::routes::Core::with_program(Path::new(s(a, "base")));
            if let Ok(t) = std::env::var("DATARELAY_FIXED_NOW") {
                core.fixed_now = chrono::NaiveDateTime::parse_from_str(&t, "%Y-%m-%dT%H:%M:%S%.f").ok();
            }
            let mut out = vec![];
            for op in a["ops"].as_array().into_iter().flatten() {
                let job = op["job"].as_object().cloned().unwrap_or_default();
                let rp = s(op, "rne_path");
                let r = match s(op, "fn") {
                    "record_rne_run" => crate::runs::record_rne_run(
                        &core,
                        rp,
                        &job,
                        s(op, "status"),
                        s(op, "trigger"),
                        &op["metrics"].as_object().cloned().unwrap_or_default(),
                        s(op, "engine"),
                        s(op, "fmt"),
                    )
                    .map(|x| json!(x)),
                    "save_column_cache" => {
                        crate::runs::save_column_cache(&core, rp, &op["columns"], &op["rows"], s(op, "source"), &job).map(|x| json!(x))
                    }
                    _ => crate::runs::save_rne_timing(&core, rp, &op["execute"], &op["save"], &op["total"], &op["rows"], &op["cols"])
                        .map(|x| json!(x)),
                };
                out.push(r.unwrap_or_else(|_| json!({"pass": true})));
            }
            core.settle_writes("probe");
            json!({"results": out, "keys": a["paths"].as_array().into_iter().flatten().map(|p| {
                let p = s_of_val(p);
                json!([crate::runs::rne_key(&p), crate::runs::rne_signature(&p)])
            }).collect::<Vec<_>>(), "cpu": crate::runs::cpu_count()})
        }
        // 材料の関係（joinplan::dependencies）。クエリの対象が入っていれば Python へ回す
        "job_dependencies" => {
            let mut core = crate::routes::Core::with_program(Path::new(s(a, "base")));
            if let Ok(t) = std::env::var("DATARELAY_FIXED_NOW") {
                core.fixed_now = chrono::NaiveDateTime::parse_from_str(&t, "%Y-%m-%dT%H:%M:%S%.f").ok();
            }
            let b = core.bases().ok_or("置き場が分からない")?;
            let Ok((c, runs)) = crate::config::read_with(&core, |_, conn| crate::schedule::job_runs(conn)) else {
                return Ok(json!({"pass": true}));
            };
            let want: Vec<String> = a["ids"].as_array().into_iter().flatten().map(s_of_val).collect();
            let run_jobs: Vec<Map<String, Value>> = c
                .get("jobs")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|j| j.as_object().cloned())
                .filter(|j| want.is_empty() || want.contains(&j.get("id").map(s_of_val).unwrap_or_default()))
                .collect();
            match crate::joinplan::dependencies(&core, &b, &c, &runs, &run_jobs, &|_| None) {
                Ok(d) => json!(d.into_iter().collect::<std::collections::BTreeMap<_, _>>()),
                Err(_) => json!({"pass": true}),
            }
        }
        // 実行の直前に軸と値を読み直す（axisnow.rs）
        "axis_now" => {
            let core = crate::routes::Core::with_program(Path::new(s(a, "base")));
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let cfg = a["cfg"].as_object().cloned().unwrap_or_default();
            let job = a["job"].as_object().cloned().unwrap_or_default();
            let mut log = vec![];
            let r = crate::axisnow::resolve_axis_now(
                &core,
                &exe,
                &job,
                &cfg,
                s(a, "rne"),
                a["parts"].as_i64().unwrap_or(2),
                s(a, "prefer"),
                a["hint"].as_object(),
                s(a, "line"),
                a["choice"].as_object(),
                &mut log,
            );
            match r {
                Ok(out) => json!({"out": out, "log": log}),
                Err(_) => json!({"unsure": true}),
            }
        }
        // 実行で分かったことの後始末（axisblock.rs）。写しの中身は呼んだあとの行を返して比べる
        "axis_block" => {
            let mut core = crate::routes::Core::with_program(Path::new(s(a, "base")));
            if let Ok(t) = std::env::var("DATARELAY_FIXED_NOW") {
                core.fixed_now = chrono::NaiveDateTime::parse_from_str(&t, "%Y-%m-%dT%H:%M:%S%.f").ok();
            }
            let r = match s(a, "op") {
                "block" => crate::axisblock::block_row_axis(
                    &core,
                    s(a, "rne"),
                    s(a, "axis"),
                    s(a, "reason"),
                    s(a, "message"),
                    a["parts"].as_i64().unwrap_or(0),
                    a["values"].as_i64().unwrap_or(0),
                )
                .map(|b| json!(b)),
                _ => crate::axisblock::drop_split_plans(&core, s(a, "rne"), s(a, "reason")).map(|n| json!(n)),
            };
            match r {
                Ok(v) => json!({"v": v}),
                Err(_) => json!({"unsure": true}),
            }
        }
        // 指定した取り方を同時に起こして、終わった順に集める（racers.rs）。試験用の ワーカーで動かす
        "racers" => {
            let specs: Vec<crate::racers::RacerSpec> = a["specs"]
                .as_array()
                .map(|v| {
                    v.iter()
                        .map(|x| crate::racers::RacerSpec {
                            index: x["index"].as_i64().unwrap_or(0),
                            label: x["label"].as_str().unwrap_or("").into(),
                            group: x["group"].as_str().unwrap_or("").into(),
                            payload: x["payload"].clone(),
                        })
                        .collect()
                })
                .unwrap_or_default();
            let run = crate::racers::Run {
                python: Path::new(s(a, "python")),
                program_root: Path::new(s(a, "base")),
                work: Path::new(s(a, "work")),
                timeout: a["timeout"].as_i64().unwrap_or(1800),
                limit: a["limit"].as_u64().map(|n| n as usize),
            };
            let first_ok = s(a, "stop") == "first_ok";
            let cancel = a["cancel"].as_bool().unwrap_or(false);
            let stop = |d: &[&Map<String, Value>]| first_ok && d.iter().any(|m| m.get("ok").and_then(Value::as_bool) == Some(true));
            match run.run(&specs, &stop, &|| cancel, None) {
                Ok(v) => json!({"v": v}),
                Err(_) => json!({"unsure": true}),
            }
        }
        // 分割で取る道（splitrun.rs）。片は Rust のワーカー（この実行ファイルの --navi-worker）で動かす
        "split_run" => {
            let core = crate::routes::Core::with_program(Path::new(s(a, "base")));
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let cfg = a["cfg"].as_object().cloned().unwrap_or_default();
            let job = a["job"].as_object().cloned().unwrap_or_default();
            let env = crate::splitrun::Env {
                core: &core,
                exe: &exe,
                python: Path::new(s(a, "python")),
                program_root: Path::new(s(a, "base")),
                rust_worker: true,
            };
            let mut log = vec![];
            if a["race"].as_bool().unwrap_or(false) {
                return Ok(
                    match crate::splitrun::run_race_extraction(
                        &env,
                        &job,
                        &cfg,
                        s(a, "user"),
                        s(a, "server"),
                        Path::new(s(a, "work")),
                        &a["chosen"],
                        Path::new(s(a, "dest")),
                        s(a, "line"),
                        &mut log,
                    ) {
                        Ok(d) => json!({"rows": d.rows, "cols": d.cols, "winner": d.winner, "stats": d.stats}),
                        Err(crate::splitrun::SplitErr::Fail(m)) => json!({"error": m}),
                        Err(crate::splitrun::SplitErr::Unsure) => json!({"unsure": true}),
                    },
                );
            }
            match crate::splitrun::run_split_extraction(
                &env,
                &job,
                &cfg,
                s(a, "user"),
                s(a, "server"),
                Path::new(s(a, "work")),
                &a["chosen"],
                Path::new(s(a, "dest")),
                s(a, "line"),
                &mut log,
            ) {
                Ok(d) => json!({"rows": d.rows, "cols": d.cols, "stats": d.stats}),
                Err(crate::splitrun::SplitErr::Fail(m)) => json!({"error": m}),
                Err(crate::splitrun::SplitErr::Unsure) => json!({"unsure": true}),
            }
        }
        // 影実行（分け方を試す）の本体 1 本（splittrialrun.rs）。片は Rust のワーカーで動かす
        "split_trial" => {
            let core = crate::routes::Core::with_program(Path::new(s(a, "base")));
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let cfg = a["cfg"].as_object().cloned().unwrap_or_default();
            let job = a["job"].as_object().cloned().unwrap_or_default();
            let data = a["data"].as_object().cloned().unwrap_or_default();
            let env = crate::splitrun::Env {
                core: &core,
                exe: &exe,
                python: Path::new(s(a, "python")),
                program_root: Path::new(s(a, "base")),
                rust_worker: true,
            };
            Value::Object(crate::splittrialrun::run(&env, &data, &cfg, &job))
        }
        // 値ごとに分ける取り方の振り分けと判定（variantsplit.rs）
        "variant_split" => {
            use crate::variantsplit as vs;
            let strs = |k: &str| -> Vec<String> {
                a[k].as_array().map(|v| v.iter().map(|x| x.as_str().unwrap_or("").to_string()).collect()).unwrap_or_default()
            };
            let (values, keys, found) = (strs("values"), strs("keys"), strs("found"));
            let every = a["every"].as_bool().unwrap_or(false);
            match s(a, "op") {
                "need_relax" => json!({"v": vs::need_relax(&values, &keys, every)}),
                "relax_hint" => json!({"v": vs::relax_hint(&values, &keys)}),
                "relaxed" => json!({"v": vs::relaxed(&found, &keys, &values, every)}),
                "summary" => json!({"v": vs::summary(a["results"].as_array().map(Vec::as_slice).unwrap_or(&[]))}),
                _ => {
                    let want = if a["values"].is_null() { None } else { Some(values.as_slice()) };
                    match vs::split_csv(
                        Path::new(s(a, "path")),
                        s(a, "item"),
                        want,
                        Path::new(s(a, "out")),
                        a["limit"].as_i64().unwrap_or(300),
                    ) {
                        Ok(r) => json!({"v": r.to_json()}),
                        Err(e) => json!({"error": e}),
                    }
                }
            }
        }
        // 値ごとに別のワーカーを起こす親（variantsrun.rs）。進み具合の最初と最後の更新も返す
        "variants_parallel" => {
            let core = crate::routes::Core::with_program(Path::new(s(a, "base")));
            let cfg = a["cfg"].as_object().cloned().unwrap_or_default();
            let job = a["job"].as_object().cloned().unwrap_or_default();
            let ov = a["ov"].as_object().cloned().unwrap_or_default();
            let parts: Vec<Map<String, Value>> =
                a["parts"].as_array().map(|v| v.iter().filter_map(|x| x.as_object().cloned()).collect()).unwrap_or_default();
            let run = crate::racers::Run {
                python: Path::new(s(a, "python")),
                program_root: Path::new(s(a, "base")),
                work: Path::new(s(a, "work")),
                timeout: 1800,
                limit: None,
            };
            let updates = std::cell::RefCell::new(Vec::<Value>::new());
            let line = |u: &crate::variantsrun::LineUpdate| {
                updates
                    .borrow_mut()
                    .push(json!({"state": u.state, "percent": u.percent, "phase": u.phase, "detail": u.detail, "variants": u.variants,
                                                  "has_elapsed": u.elapsed.is_some()}));
            };
            let cancel = a["cancel"].as_bool().unwrap_or(false);
            match crate::variantsrun::variants_in_parallel(
                &core,
                &run,
                &job,
                &parts,
                &ov,
                a["job_index"].as_i64().unwrap_or(0),
                a["total_jobs"].as_i64().unwrap_or(1),
                &cfg,
                s(a, "user"),
                s(a, "server"),
                s(a, "backup"),
                s(a, "line"),
                s(a, "rne"),
                a["rust_exe"].as_str().map(Path::new),
                &|| cancel,
                &line,
            ) {
                Ok(r) => {
                    let u = updates.borrow();
                    json!({"result": r, "first": u.first(), "last": u.last()})
                }
                Err(_) => json!({"unsure": true}),
            }
        }
        // 値 1 つぶんの 変換 → 公開（variantfile.rs）。通った段の並びも返す
        "variant_file" => {
            let mut core = crate::routes::Core::with_program(Path::new(s(a, "base")));
            if let Ok(t) = std::env::var("DATARELAY_FIXED_NOW") {
                core.fixed_now = chrono::NaiveDateTime::parse_from_str(&t, "%Y-%m-%dT%H:%M:%S%.f").ok();
            }
            let now = core.now();
            let cfg = a["cfg"].as_object().cloned().unwrap_or_default();
            let one = a["one"].as_object().cloned().unwrap_or_default();
            let timing = crate::publish::Timing { grace: 0.0, ..Default::default() };
            let inp = crate::variantfile::Input {
                core: &core,
                one: &one,
                cfg: &cfg,
                part_path: Path::new(s(a, "part_path")),
                part_rows: a["part_rows"].as_i64().unwrap_or(0),
                backup: Path::new(s(a, "backup")),
                local_export: Path::new(s(a, "local_export")),
                stamp: s(a, "stamp"),
                expected_cols: a["expected_cols"].as_i64().unwrap_or(0),
                line: s(a, "line"),
                now,
                timing,
            };
            let stages = std::cell::RefCell::new(Vec::<String>::new());
            let turns = crate::gates::TurnGate::new();
            let share = crate::gates::ShareGate::new(a["limit"].as_u64().unwrap_or(1) as usize);
            let turn = turns.turn(0);
            let mut log = vec![];
            match crate::variantfile::variant_file(&inp, &|st| stages.borrow_mut().push(st.to_string()), &turn, &share, &mut log) {
                Ok(m) => json!({"result": m, "stages": stages.into_inner()}),
                Err(_) => json!({"unsure": true}),
            }
        }
        // 値ごとに分けて出す回の問い合わせ条件（variantcond.rs）。偽の DLL へ、セッション・カタログを開いてから当てる
        "variant_conditions" => {
            use crate::navi::{Codec, Navi};
            let mut api = Navi::load(Path::new(s(a, "dll"))).map_err(|e| e.to_string())?.with_encoding(Codec::CP932);
            api.open_session("ok", "pw", "").map_err(|e| e.to_string())?;
            let (h, _) = api.open_catalog(Path::new(s(a, "rne"))).map_err(|e| e.to_string())?;
            let ov = a["ov"].as_object().cloned().unwrap_or_default();
            let mut log = vec![];
            match crate::variantcond::variant_conditions(&api, h, "見本", &ov, "ライン 1", &mut log) {
                Ok(note) => json!({"note": note, "log": log}),
                Err(e) => json!({"error": e}),
            }
        }
        // まとめて受け取った中間 CSV を値ごとに分けて 変換 → 公開（finishvariants.rs）。進み具合の更新の全部も返す
        "finish_variants" => {
            let mut core = crate::routes::Core::with_program(Path::new(s(a, "base")));
            if let Ok(t) = std::env::var("DATARELAY_FIXED_NOW") {
                core.fixed_now = chrono::NaiveDateTime::parse_from_str(&t, "%Y-%m-%dT%H:%M:%S%.f").ok();
            }
            let now = core.now();
            let cfg = a["cfg"].as_object().cloned().unwrap_or_default();
            let job = a["job"].as_object().cloned().unwrap_or_default();
            let metrics = a["metrics"].as_object().cloned().unwrap_or_default();
            let mut note = a["note"].as_object().cloned().unwrap_or_default();
            let updates = std::sync::Mutex::new(Vec::<Value>::new());
            let line = |u: &crate::variantsrun::LineUpdate| {
                updates.lock().unwrap().push(
                    json!({"state": u.state, "percent": u.percent, "phase": u.phase, "detail": u.detail, "variants": u.variants, "has_elapsed": u.elapsed.is_some()}),
                );
            };
            let env = crate::finishvariants::Env {
                core: &core,
                job: &job,
                cfg: &cfg,
                intermediate: Path::new(s(a, "intermediate")),
                backup: Path::new(s(a, "backup")),
                local_export: Path::new(s(a, "local_export")),
                stamp: s(a, "stamp"),
                fmt: s(a, "fmt"),
                expected_cols: a["expected_cols"].as_i64().unwrap_or(0),
                job_started: std::time::Instant::now(),
                line_name: s(a, "line"),
                rp: s(a, "rp"),
                metrics: &metrics,
                now,
                timing: crate::publish::Timing { grace: 0.0, ..Default::default() },
            };
            let mut log = vec![];
            match crate::finishvariants::finish_variants(&env, &mut note, &line, &mut log) {
                Ok(r) => json!({"result": r, "note": note, "updates": updates.into_inner().unwrap(), "log": log}),
                Err(None) => json!({"unsure": true}),
                Err(Some(e)) => json!({"error": e, "note": note, "updates": updates.into_inner().unwrap()}),
            }
        }
        // 行の片の割り当ての準備（axisnow.rs の prepare_row_parts）
        "prepare_row" => {
            let core = crate::routes::Core::with_program(Path::new(s(a, "base")));
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let cfg = a["cfg"].as_object().cloned().unwrap_or_default();
            let job = a["job"].as_object().cloned().unwrap_or_default();
            let mut log = vec![];
            match crate::axisnow::prepare_row_parts(&core, &exe, &job, &cfg, s(a, "rne"), &a["chosen"], s(a, "line"), &mut log) {
                Ok(p) => json!({"axis": p.axis, "ap": p.ap}),
                Err(crate::axisnow::PrepErr::Fail(m)) => json!({"error": m}),
                Err(crate::axisnow::PrepErr::Unsure) => json!({"unsure": true}),
            }
        }
        // 行を分ける軸の割り当て（axisplan.rs）
        "axis_plan" => {
            use crate::axisplan as ap;
            let weights = a["weights"].as_object();
            let axis = a["axis"].as_object().cloned().unwrap_or_default();
            let unsure = || json!({"unsure": true});
            match s(a, "op") {
                "balance" => {
                    let vals: Vec<String> = a["values"]
                        .as_array()
                        .map(|v| v.iter().map(|x| x.as_str().unwrap_or("").to_string()).collect())
                        .unwrap_or_default();
                    ap::balance_values(&vals, a["parts"].as_i64().unwrap_or(2), weights)
                        .map_or_else(|_| unsure(), |g| json!({"v": ap::groups_json(g)}))
                }
                "period" => ap::split_period_range(&a["from"], &a["to"], a["parts"].as_i64().unwrap_or(2))
                    .map_or_else(|_| unsure(), |r| json!({"v": r.map(|v| v.into_iter().map(|(x, y)| json!([x, y])).collect::<Vec<_>>())})),
                "usable" => ap::axis_usable_parts(&axis, a["parts"].as_i64().unwrap_or(2)).map_or_else(|_| unsure(), |n| json!({"v": n})),
                _ => ap::plan_axis_split(&axis, a["parts"].as_i64().unwrap_or(2), weights, a["total_rows"].as_i64().unwrap_or(0))
                    .map_or_else(|_| unsure(), |r| json!({"v": r})),
            }
        }
        // 分割した片の割り当てと結合（splitmerge.rs）
        "split_merge" => {
            use crate::splitmerge as sm;
            let paths = |k: &str| -> Vec<PathBuf> {
                a[k].as_array().map(|v| v.iter().map(|x| PathBuf::from(x.as_str().unwrap_or(""))).collect()).unwrap_or_default()
            };
            let strs = |k: &str| -> Vec<String> {
                a[k].as_array().map(|v| v.iter().map(|x| x.as_str().unwrap_or("").to_string()).collect()).unwrap_or_default()
            };
            let mut log = vec![];
            match s(a, "op") {
                "specs" => {
                    let ap: Vec<Value> = a["ap"].as_array().cloned().unwrap_or_default();
                    let (specs, total, text) = sm::split_part_specs(s(a, "kind"), &a["chosen"], &ap, Path::new(s(a, "work")));
                    let list: Vec<Value> = specs
                        .iter()
                        .map(|x| {
                            json!({"index": x.index, "label": x.label, "drop": x.drop, "row_axis": x.row_axis, "row_group": x.row_group,
                                   "col_group": x.col_group, "out_csv": x.out_csv.to_string_lossy()})
                        })
                        .collect();
                    json!({"specs": list, "total": total, "text": text})
                }
                "row" => sm::result_json(sm::merge_row_parts(&paths("files"), Path::new(s(a, "dest"))), &log),
                "column" => {
                    let r = sm::merge_column_parts(&paths("files"), Path::new(s(a, "dest")), &strs("keys"), &strs("order"), &mut log);
                    sm::result_json(r, &log)
                }
                _ => {
                    let ap: Vec<Value> = a["ap"].as_array().cloned().unwrap_or_default();
                    let work = Path::new(s(a, "work"));
                    let (specs, _, _) = sm::split_part_specs(s(a, "kind"), &a["chosen"], &ap, work);
                    let r = sm::merge_split_results(
                        s(a, "kind"),
                        &specs,
                        &paths("files"),
                        &a["chosen"],
                        work,
                        Path::new(s(a, "dest")),
                        &mut log,
                    );
                    sm::result_json(r, &log)
                }
            }
        }
        // 対象を Rust のワーカーへ回してよいか（jobrun::route）
        "job_route" => {
            let core = crate::routes::Core::with_program(Path::new(s(a, "base")));
            let cfg = a["cfg"].as_object().cloned().unwrap_or_default();
            let job = a["job"].as_object().cloned().unwrap_or_default();
            match crate::jobrun::route(&core, &cfg, &job) {
                Ok(()) => json!({"rust": true}),
                Err(why) => json!({"rust": false, "why": why}),
            }
        }
        // ワーカーを起こして終わりまで見守る（worker.rs）。見えた工程の様子を順に返す
        "run_worker" => {
            let payload = a["payload"].clone();
            let spawn = crate::worker::Spawn {
                python: Path::new(s(a, "python")),
                program_root: Path::new(s(a, "program_root")),
                dir: Path::new(s(a, "dir")),
                payload: &payload,
                line: s(a, "line"),
            };
            let mut w = crate::worker::Worker::spawn(&spawn).map_err(|e| e.to_string())?;
            let limit = a["limit_seconds"].as_f64().map(std::time::Duration::from_secs_f64);
            let mut seen: Vec<Value> = Vec::new();
            let end = loop {
                if let Some(st) = w.status() {
                    let st = Value::Object(st);
                    if seen.last() != Some(&st) {
                        seen.push(st);
                    }
                }
                if let Some(end) = w.poll(limit) {
                    break end;
                }
                std::thread::sleep(std::time::Duration::from_millis(30));
            };
            json!({"result": end.result, "code": end.code, "timed_out": end.timed_out, "statuses": seen, "line": w.line})
        }
        // 予定実行の巡回（scheduler.rs）。巡回のたびに予定の状態を読み直し、待機キューへ入った指令を取り出して返す
        "scheduler" => {
            let core = crate::routes::Core::with_program(Path::new(s(a, "base")));
            let runner = crate::runner::Runner::new(
                "test",
                crate::runner::Env {
                    python: PathBuf::from("python3"),
                    program_root: PathBuf::from("."),
                    work: PathBuf::from("."),
                    tick: std::time::Duration::from_millis(40),
                },
            );
            let at = |k: &str, op: &Value| chrono::NaiveDateTime::parse_from_str(s(op, k), "%Y-%m-%dT%H:%M:%S").map_err(|e| e.to_string());
            let mut out = vec![];
            for op in a["ops"].as_array().into_iter().flatten() {
                let r = match s(op, "op") {
                    "tick" => {
                        let now = at("now", op)?;
                        let cfg = crate::config::read(&core).map_err(|_| "設定を読めない")?;
                        let mut st = crate::scheduler::load_state(&core).map_err(|_| "状態を読めない")?;
                        match crate::scheduler::tick(&core, &runner, &cfg, &mut st, now) {
                            Ok(mut v) => {
                                let q = runner.lock_cmds(|c| std::mem::take(&mut c.queue));
                                v["queued"] = json!(q
                                    .iter()
                                    .map(|x| json!([x["job_ids"], x["trigger"], x["parallel_lines"], x["attempt"]]))
                                    .collect::<Vec<_>>());
                                v
                            }
                            Err(_) => json!({"pass": true}),
                        }
                    }
                    "retry" => {
                        let now = at("now", op)?;
                        let cfg = crate::config::read(&core).map_err(|_| "設定を読めない")?;
                        let ids = op["job_ids"].as_array().cloned().unwrap_or_default();
                        let names = op["names"].as_array().cloned().unwrap_or_default();
                        let att = op["attempt"].as_i64().unwrap_or(1);
                        runner.lock_cmds(|c| c.schedule_retry(&ids, &names, &op["lines"], att, &cfg, now)).map_err(|_| "取り直し")?;
                        Value::Null
                    }
                    "pause" => {
                        crate::scheduler::save_state(&core, crate::scheduler::PAUSE_KEY, s(op, "value")).map_err(|_| "書けない")?;
                        Value::Null
                    }
                    "missed" => {
                        let cfg = crate::config::read(&core).map_err(|_| "設定を読めない")?;
                        let st = crate::scheduler::load_state(&core).map_err(|_| "状態を読めない")?;
                        json!(crate::scheduler::missed(&cfg, &st, at("since", op)?, at("now", op)?, op["catchup"].as_i64().unwrap_or(30)))
                    }
                    "alerts" => json!(runner.lock_cmds(|c| c
                        .alerts
                        .iter()
                        .map(|x| json!([x["kind"], x["title"], x["detail"]]))
                        .collect::<Vec<_>>())),
                    "key" => {
                        let rule = op["rule"].as_object().cloned().unwrap_or_default();
                        match crate::scheduler::schedule_key(&rule, at("now", op)?, op["grace"].as_i64().unwrap_or(0)) {
                            Ok(k) => json!(k),
                            Err(_) => json!({"pass": true}),
                        }
                    }
                    other => return Err(format!("知らない op: {other}")),
                };
                out.push(r);
            }
            core.settle_writes("probe");
            let st = crate::scheduler::load_state(&core).unwrap_or_default();
            json!({"out": out, "state": st})
        }
        // 実行の受け付けと流す役（runner.rs）。流す役と見張りを別のスレッドで回し、決めた時刻に実行を入れる・中止する
        "run_commands" => {
            use std::time::{Duration, Instant};
            let core = crate::routes::Core::with_program(Path::new(s(a, "base")));
            let env = crate::runner::Env {
                python: PathBuf::from(s(a, "python")),
                program_root: PathBuf::from(s(a, "program_root")),
                work: PathBuf::from(s(a, "work")),
                tick: Duration::from_millis(40),
            };
            let runner = crate::runner::Runner::new("test", env);
            let stop = std::sync::atomic::AtomicBool::new(false);
            let t0 = Instant::now();
            let mut enq = vec![];
            let mut dispatched = 0usize;
            std::thread::scope(|sc| {
                let h = sc.spawn(|| {
                    let mut n = 0;
                    while !stop.load(std::sync::atomic::Ordering::SeqCst) {
                        if runner.dispatch_one(&core) {
                            n += 1;
                        } else {
                            std::thread::sleep(Duration::from_millis(30));
                        }
                    }
                    n
                });
                for op in a["ops"].as_array().into_iter().flatten() {
                    let at = Duration::from_secs_f64(op["at"].as_f64().unwrap_or(0.0));
                    if let Some(w) = at.checked_sub(t0.elapsed()) {
                        std::thread::sleep(w);
                    }
                    match s(op, "op") {
                        "cancel" => {
                            // "wait_active": 走り始めるまで待ってから中止する（遅い PC では、決まった秒数では走り始める前に中止が届いてしまう）
                            if op["wait_active"].as_bool().unwrap_or(false) {
                                let limit = Instant::now() + Duration::from_secs(15);
                                while Instant::now() < limit {
                                    let active = runner.st.lock().unwrap_or_else(|e| e.into_inner()).cmds.active.is_some();
                                    if active {
                                        break;
                                    }
                                    std::thread::sleep(Duration::from_millis(20));
                                }
                            }
                            let (was, cleared, _workers) = runner.cancel();
                            enq.push(json!({"cancel": was, "cleared": cleared}));
                        }
                        _ => {
                            let ids: Vec<String> = op["ids"].as_array().into_iter().flatten().map(s_of_val).collect();
                            enq.push(match runner.enqueue(&core, &ids, s(op, "trigger"), op.get("lines"), 0) {
                                Ok((item, pos)) => {
                                    json!({"joined": item.get("joined").is_some(), "position": pos, "t": t0.elapsed().as_secs_f64()})
                                }
                                Err(e) => json!({"error": e}),
                            });
                        }
                    }
                }
                let give_up = Duration::from_secs_f64(a["timeout"].as_f64().unwrap_or(30.0));
                loop {
                    let idle = {
                        let st = runner.st.lock().unwrap_or_else(|e| e.into_inner());
                        st.cmds.active.is_none() && st.cmds.queue.is_empty()
                    };
                    if idle || t0.elapsed() > give_up {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
                stop.store(true, std::sync::atomic::Ordering::SeqCst);
                dispatched = h.join().unwrap_or(0);
            });
            core.settle_writes("probe");
            let alerts = runner.alerts_view();
            let st = runner.st.lock().unwrap_or_else(|e| e.into_inner());
            json!({"enq": enq, "dispatched": dispatched, "status": st.status, "alerts": alerts, "queue": st.cmds.snapshot()})
        }
        // 実行の指令の待機キュー・知らせ・取り直し（commands.rs）。ops を順に当て、それぞれの答えを返す。
        // 消す・動かす・読んだ知らせは、いまの並びの何番目かで指す（id は作るたびに違うので）
        "commands" => {
            let cfg = a["cfg"].as_object().cloned().unwrap_or_default();
            let mut c = crate::commands::Commands::default();
            let mut out = vec![];
            for op in a["ops"].as_array().into_iter().flatten() {
                let now = chrono::NaiveDateTime::parse_from_str(s(op, "now"), "%Y-%m-%dT%H:%M:%S").map_err(|e| e.to_string())?;
                let qid = |c: &crate::commands::Commands| {
                    op["index"]
                        .as_u64()
                        .and_then(|i| c.queue.get(i as usize))
                        .and_then(|x| x["id"].as_str().map(String::from))
                        .unwrap_or_default()
                };
                let r = match s(op, "op") {
                    "enqueue" => {
                        let ids: Vec<String> = op["job_ids"].as_array().into_iter().flatten().map(s_of_val).collect();
                        let lines = op.get("lines");
                        match crate::commands::Commands::new_item(
                            &cfg,
                            &ids,
                            s(op, "trigger"),
                            lines,
                            op["attempt"].as_i64().unwrap_or(0),
                            now,
                        ) {
                            Ok(item) => json!({"position": c.enqueue(item)}),
                            Err(e) => json!({"error": e}),
                        }
                    }
                    "start" => {
                        c.active = if c.queue.is_empty() { None } else { Some(c.queue.remove(0)) };
                        Value::Null
                    }
                    "join" => {
                        if let Some(x) = c.active.as_mut() {
                            for (k, v) in [("joined_ids", &op["ids"]), ("joined_names", &op["names"])] {
                                let mut cur = x.get(k).and_then(Value::as_array).cloned().unwrap_or_default();
                                cur.extend(v.as_array().cloned().unwrap_or_default());
                                x.insert(k.into(), json!(cur));
                            }
                        }
                        Value::Null
                    }
                    "finish" => {
                        let item = c.active.take().unwrap_or_default();
                        let st = op["status"].as_object().cloned().unwrap_or_default();
                        c.after_command(&item, &st, s(op, "error"), op["cancelled"].as_bool().unwrap_or(false), &cfg, now);
                        Value::Null
                    }
                    "snapshot" => c.snapshot(),
                    "delete" => {
                        let id = qid(&c);
                        json!(c.delete(&id).is_some())
                    }
                    "move" => {
                        let id = qid(&c);
                        json!(c.move_item(&id, &op["direction"]).is_some())
                    }
                    "clear" => json!(c.clear_queue()),
                    "alert" => {
                        let jobs = op["jobs"].as_array().cloned().unwrap_or_default();
                        c.add_alert(s(op, "kind"), s(op, "title"), s(op, "detail"), &jobs, now);
                        Value::Null
                    }
                    "alerts" => c.alerts_view(),
                    "ack" => {
                        let ids: Vec<Value> = op["indexes"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(|i| c.alerts.get(i.as_u64().unwrap_or(0) as usize).map(|x| x["id"].clone()))
                            .collect();
                        let (removed, count) = c.ack(&ids);
                        json!({"removed": removed, "count": count})
                    }
                    "retry" => {
                        let ids = op["job_ids"].as_array().cloned().unwrap_or_default();
                        let names = op["names"].as_array().cloned().unwrap_or_default();
                        match c.schedule_retry(&ids, &names, &op["lines"], op["attempt"].as_i64().unwrap_or(0), &cfg, now) {
                            Ok(due) => json!(due.map(|d| d.format("%Y-%m-%dT%H:%M:%S").to_string())),
                            Err(_) => json!({"pass": true}),
                        }
                    }
                    "due" => json!(c
                        .due_retries(now)
                        .into_iter()
                        .map(|r| json!({"job_ids": r.job_ids, "names": r.names, "lines": r.lines, "attempt": r.attempt}))
                        .collect::<Vec<_>>()),
                    "cancel_retries" => json!(c.cancel_retries()),
                    "clamp" => json!(crate::commands::clamp_lines(op.get("value"), &cfg, 1)),
                    other => return Err(format!("知らない op: {other}")),
                };
                out.push(r);
            }
            json!(out)
        }
        // 実行の黒板（board.rs）を偽のワーカーで最後まで回す。札の移り変わり・締め・記録を返す
        "run_board" => {
            use std::collections::{BTreeSet, HashMap};
            use std::time::{Duration, Instant};
            let mut core = crate::routes::Core::with_program(Path::new(s(a, "base")));
            if let Ok(t) = std::env::var("DATARELAY_FIXED_NOW") {
                core.fixed_now = chrono::NaiveDateTime::parse_from_str(&t, "%Y-%m-%dT%H:%M:%S%.f").ok();
            }
            let strs = |v: &Value| -> BTreeSet<String> { v.as_array().into_iter().flatten().map(s_of_val).collect() };
            let map_sets = |v: &Value| -> HashMap<String, BTreeSet<String>> {
                v.as_object().into_iter().flatten().map(|(k, v)| (k.clone(), strs(v))).collect()
            };
            let map_strs = |v: &Value| -> HashMap<String, String> {
                v.as_object().into_iter().flatten().map(|(k, v)| (k.clone(), s_of_val(v))).collect()
            };
            let objs = |v: &Value| -> Vec<Map<String, Value>> {
                v.as_array().into_iter().flatten().filter_map(|j| j.as_object().cloned()).collect()
            };
            let secs = |k: &str, d: f64| Duration::from_secs_f64(a[k].as_f64().unwrap_or(d));
            let settings = crate::board::Settings {
                python: PathBuf::from(s(a, "python")),
                program_root: PathBuf::from(s(a, "program_root")),
                work: PathBuf::from(s(a, "work")),
                backup: PathBuf::from(s(a, "work")).join("backup"),
                cfg: a["cfg"].clone(),
                api_lines: a["api_lines"].as_u64().unwrap_or(2) as usize,
                local_lines: a["local_lines"].as_u64().unwrap_or(1) as usize,
                cap: a["cap"].as_u64().unwrap_or(4) as usize,
                trigger: s(a, "trigger").into(),
                worker_limit: a["limit_seconds"].as_f64().map(Duration::from_secs_f64),
                stagger: secs("stagger_seconds", 0.0),
                login: a["login"].as_array().map(|x| (s_of_val(&x[0]), s_of_val(&x[1]))),
                wait_enabled: a["wait_enabled"].as_bool().unwrap_or(true),
                max_wait: secs("max_wait_seconds", 30.0),
                poll: secs("poll_seconds", 0.05),
            };
            let cells: HashMap<String, i64> =
                a["cells"].as_object().into_iter().flatten().map(|(k, v)| (k.clone(), v.as_i64().unwrap_or(0))).collect();
            let mut board = crate::board::Board::new(settings, objs(&a["jobs"]), &map_sets(&a["deps"]), &map_strs(&a["kinds"]), &cells);
            // 待つ理由: 対象 id → 何回見直すまで待たせるか
            let waits = std::cell::RefCell::new(
                a["waits"]
                    .as_object()
                    .into_iter()
                    .flatten()
                    .map(|(k, v)| (k.clone(), v.as_i64().unwrap_or(0)))
                    .collect::<HashMap<String, i64>>(),
            );
            let waiter = |j: &Map<String, Value>| -> Vec<Value> {
                let id = j.get("id").map(s_of_val).unwrap_or_default();
                let mut w = waits.borrow_mut();
                match w.get_mut(&id) {
                    Some(n) if *n > 0 => {
                        *n -= 1;
                        vec![json!({"kind": "running", "job": "上流", "job_id": "up"})]
                    }
                    _ => vec![],
                }
            };
            let t0 = Instant::now();
            let mut joins = objs(&a["joins"]);
            let cancel_at = a["cancel_after_seconds"].as_f64();
            let mut joined: Vec<Value> = vec![];
            let mut seen: Vec<Value> = vec![];
            let mut peak = 0usize;
            loop {
                let t = t0.elapsed().as_secs_f64();
                while joins.first().is_some_and(|j| j["after_seconds"].as_f64().unwrap_or(0.0) <= t) {
                    let j = joins.remove(0);
                    joined.push(json!(board.join(
                        &core,
                        objs(&j["jobs"]),
                        &map_sets(&j["deps"]),
                        &map_strs(&j["kinds"]),
                        s(&Value::Object(j.clone()), "trigger")
                    )));
                }
                if cancel_at.is_some_and(|c| c <= t) {
                    board.cancel();
                }
                let more = board.tick(&core, &waiter);
                let st = board.status();
                peak = peak.max(st["queue_active"].as_u64().unwrap_or(0) as usize);
                let brief =
                    json!({"running": st["queue_running_ids"], "done": st["queue_completed_ids"], "failed": st["queue_failed_ids"]});
                if seen.last() != Some(&brief) {
                    seen.push(brief);
                }
                if !more || t > a["give_up_seconds"].as_f64().unwrap_or(60.0) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            core.settle_writes("probe");
            json!({"status": board.status(), "outcome": board.outcome(), "steps": seen, "peak": peak, "joined": joined})
        }
        // ラインの割り当ての決まり（lane.rs）をまとめて1回で
        "lane_all" => {
            use std::collections::{BTreeSet, HashMap};
            let strs = |v: &Value| -> BTreeSet<String> { v.as_array().into_iter().flatten().map(s_of_val).collect() };
            let jobs: Vec<(String, String)> =
                a["jobs"].as_array().into_iter().flatten().map(|j| (s_of_val(&j["id"]), s_of_val(&j["name"]))).collect();
            let deps: HashMap<String, BTreeSet<String>> =
                a["deps"].as_object().into_iter().flatten().map(|(k, v)| (k.clone(), strs(v))).collect();
            let kinds: HashMap<String, String> =
                a["kinds"].as_object().into_iter().flatten().map(|(k, v)| (k.clone(), s_of_val(v))).collect();
            let (done, started, failed) = (strs(&a["done"]), strs(&a["started"]), strs(&a["failed"]));
            let plan = crate::lane::build_plan(&jobs, &deps, &kinds);
            let ids = |v: Vec<&crate::lane::Entry>| json!(v.iter().map(|e| e.id.clone()).collect::<Vec<_>>());
            let ids_vec: Vec<String> = jobs.iter().map(|(i, _)| i.clone()).collect();
            let (order, _cycle) = crate::lane::order_jobs(&ids_vec, &deps);
            json!({
                "plan": plan.iter().map(|e| json!({"id": e.id, "kind": e.kind, "tier": e.tier, "order": e.order, "needs": e.needs})).collect::<Vec<_>>(),
                "ready": ids(crate::lane::ready(&plan, &done, &started, None)),
                "ready_local": ids(crate::lane::ready(&plan, &done, &started, Some(&crate::lane::LOCAL_KINDS))),
                "unreachable": ids(crate::lane::unreachable(&plan, &failed, &done)),
                "names": crate::lane::names_of(&strs(&a["some"]), &plan),
                "blocking": plan.iter().map(|e| crate::lane::blocking_names(e, &plan, &done)).collect::<Vec<_>>(),
                "plan_text": crate::lane::plan_text(&plan),
                "wait_text": crate::lane::wait_text(&plan),
                "order": order,
                "upstream": jobs.iter().map(|(i, _)| crate::lane::upstream_of(i, &deps, 6)).collect::<Vec<_>>(),
                "local_lines": crate::lane::local_lines(&a["configured"], a["batch_lines"].as_i64().unwrap_or(0), a["local_count"].as_i64().unwrap_or(0)),
                "reason_text": crate::lane::reason_text(a["reasons"].as_array().map(Vec::as_slice).unwrap_or(&[])),
            })
        }
        "wait_reasons" => {
            use std::collections::{BTreeSet, HashMap};
            let strs = |v: &Value| -> BTreeSet<String> { v.as_array().into_iter().flatten().map(s_of_val).collect() };
            let deps: HashMap<String, BTreeSet<String>> =
                a["deps"].as_object().into_iter().flatten().map(|(k, v)| (k.clone(), strs(v))).collect();
            let next = a["next"].as_object().cloned().unwrap_or_default();
            let at = |v: &Value| chrono::NaiveDateTime::parse_from_str(v.as_str().unwrap_or(""), "%Y-%m-%dT%H:%M:%S").ok();
            let inputs: Vec<String> = a["inputs"].as_array().into_iter().flatten().map(s_of_val).collect();
            json!(crate::lane::wait_reasons(
                s(a, "job"),
                &deps,
                &strs(&a["running"]),
                &strs(&a["queued"]),
                |o| next.get(o).and_then(at),
                &inputs,
                when(a)?,
                a["lookahead"].as_i64().unwrap_or(60),
                |o| format!("名{o}"),
            ))
        }
        "trim_to_line" => {
            let b: Vec<u8> = a["bytes"].as_array().into_iter().flatten().map(|x| x.as_u64().unwrap_or(0) as u8).collect();
            json!(crate::localcopy::trim_to_line(&b))
        }
        "variants_has_token" => json!(crate::variants::has_token(s(a, "text"))),
        "variants_plan" => {
            let job = a["job"].as_object().cloned().unwrap_or_default();
            let v = match crate::config::normalize_variants(job.get("variants").unwrap_or(&Value::Null)) {
                Ok(v) => v,
                Err(_) => return Ok(json!({"pass": true})),
            };
            let at = when(a)?;
            let tokens = |value: &str| {
                let mut j = job.clone();
                j.insert("_variant_value".into(), json!(value));
                naming::Tokens::new(&j, None, at)
            };
            let values: Vec<String> = a["values"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|x| x.as_str().map(String::from).unwrap_or_else(|| crate::pyish::py_str(x)))
                .collect();
            match crate::variants::plan(&job, &v, tokens, s(a, "base"), s(a, "folder"), &values) {
                Ok(xs) => json!(xs.into_iter().map(|x| json!({"value": x.value, "stem": x.stem, "folder": x.folder})).collect::<Vec<_>>()),
                Err(_) => json!({"error": true}),
            }
        }
        "py_name" => json!(paths::py_name(s(a, "value"))),
        "py_name_nt" => json!(paths::py_name_nt(s(a, "value"))),
        "py_stem" => json!(paths::py_stem(s(a, "value"))),
        "py_suffix" => json!(paths::py_suffix(s(a, "value"))),
        "foreign_profile_path" => json!(crate::config::foreign_profile_path(s(a, "value"))),
        // 予定の決まり（schedule.rs）。Python が落ちる値は {"pass": true}
        "next_occurrence" => match crate::schedule::next_occurrence(&a["rule"], when(a)?) {
            Ok(v) => json!(v.map(|t| t.format("%Y-%m-%dT%H:%M:%S").to_string())),
            Err(_) => json!({"pass": true}),
        },
        "expand_rule_occurrences" => {
            let at = |k: &str| chrono::NaiveDateTime::parse_from_str(s(a, k), "%Y-%m-%dT%H:%M:%S").map_err(|e| e.to_string());
            match crate::schedule::expand_rule_occurrences(&a["rule"], at("start")?, at("end")?, 400) {
                Ok((p, d)) => json!([
                    p.iter().map(|t| t.format("%Y-%m-%dT%H:%M:%S").to_string()).collect::<Vec<_>>(),
                    d.iter()
                        .map(|x| json!({"date": x.date.format("%Y-%m-%d").to_string(), "minutes": x.minutes, "count": x.count}))
                        .collect::<Vec<_>>()
                ]),
                Err(_) => json!({"pass": true}),
            }
        }
        "job_schedule_preview" => passed(crate::schedule::job_schedule_preview(&a["job"], when(a)?).map(Value::Object)),
        "schedule_pause" => passed(
            crate::schedule::schedule_pause(a["state"].as_object().ok_or("state が辞書ではありません")?, when(a)?).map(Value::Object),
        ),
        // datetime.fromisoformat(v).isoformat()。Python も断る形は null、Python へ回す形は "pass"
        "from_iso" => match crate::schedule::from_iso(s(a, "value")) {
            Some(Ok(t)) => json!(t
                .format(if t.and_utc().timestamp_subsec_nanos() == 0 { "%Y-%m-%dT%H:%M:%S" } else { "%Y-%m-%dT%H:%M:%S%.6f" })
                .to_string()),
            Some(Err(())) => Value::Null,
            None => json!("pass"),
        },
        // bytes.decode(enc, errors='replace')。hex は16進の並び。Python と同じに読めると言えない文字コードは "pass"
        "decode" => {
            let hex = s(a, "hex");
            let b: Vec<u8> = (0..hex.len() / 2).filter_map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok()).collect();
            match crate::textread::enc_of(s(a, "enc")) {
                Some(e) => json!(crate::textread::decode(e, &b).0),
                None => json!("pass"),
            }
        }
        // list(csv.reader(io.StringIO(text, newline=''), delimiter=d))。Python と同じに読めると言えない物は "pass"
        "csv" => match crate::viewer::read_csv(s(a, "text"), s(a, "delimiter").chars().next().unwrap_or(',')) {
            Ok(rows) => json!(rows),
            Err(_) => json!("pass"),
        },
        "last_run_info" => passed(crate::schedule::last_run_info(a["run"].as_object()).map(Value::Object)),
        "seconds_in" => json!(crate::schedule::seconds_in(s(a, "detail"))),
        _ => return Err(format!("知らない問い: {name}")),
    })
}
