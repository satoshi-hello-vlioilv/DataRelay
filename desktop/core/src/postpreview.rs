//! 後処理の下読み（POST /api/post/preview）。lib/navi_mrun.preview_post・post_sample・input_table・_step_info と、lib/navi_web.py の受け口と同じ答えを返す。
//!
//! 対象の見本（後処理の前の表）に、画面でいま組んでいる後処理を当てる。step は何番目の手順まで（0 から）。
//! 見本は、この PC で後処理を当てた回の控え（post_sample の JSON）。控えが無く、対象にいま後処理が掛かっていなければ、
//! いまの出力ファイルの先頭。評価は Rust の M。

use crate::config::{self, Pass};
use crate::http::{Ask, Reply};
use crate::mlang::parse::MType;
use crate::mlang::value::{MTable, Value as MV};
use crate::mlang::{self, host};
use crate::mpreview::{as_table, column_type, force_rows, preview};
use crate::postrun::SAMPLE_ROWS;
use crate::poststeps::{compile_steps, steps_problems};
use crate::{masters, paths, pyish, routes::Core};
use chrono::{NaiveDate, NaiveDateTime};
use serde_json::{json, Map, Value};
use std::path::PathBuf;
use std::rc::Rc;

type R<T> = Result<T, Pass>;

/// 対象ごとの最後の実行（schedule::job_runs）。
type Runs = [(Value, Map<String, Value>)];

/// 見本（後処理の前の表の先頭と、控えの情報）。
struct Sample {
    headers: Vec<String>,
    rows: Vec<Vec<Value>>,
    types: Map<String, Value>,
    raw: Map<String, Value>,
}

/// _safe_id: 対象の id を、ファイル名に使える形へ（英数字・_・- 以外は _。80 字まで。空なら job）。
pub(crate) fn safe_id(id: &str) -> String {
    let s: String = id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' }).take(80).collect();
    if s.is_empty() {
        "job".into()
    } else {
        s
    }
}

pub(crate) fn sample_path(job_id: &str) -> PathBuf {
    paths::local_root().join("runtime").join("post_sample").join(format!("{}.json", safe_id(job_id)))
}

/// navi_post.active: この対象に後処理が掛かるか（入っていて、中身がある）。
fn post_active(job: &Value) -> R<bool> {
    let p = config::normalize_post(job.get("post").unwrap_or(&Value::Null))?;
    if p["enabled"] != json!(true) {
        return Ok(false);
    }
    Ok(if p["mode"] == json!("steps") {
        p["steps"].as_array().is_some_and(|s| !s.is_empty())
    } else {
        !p["query_id"].as_str().unwrap_or("").is_empty()
    })
}

/// この PC に控えた見本。壊れていて読めなければ None。
fn saved_sample(id: &str) -> Option<Sample> {
    let text = std::fs::read_to_string(sample_path(id)).ok()?;
    let mut raw = serde_json::from_str::<Value>(&text).ok()?.as_object()?.clone();
    raw.insert("source".into(), json!("sample"));
    let headers = raw.get("headers")?.as_array()?.iter().map(|x| x.as_str().map(String::from)).collect::<Option<_>>()?;
    let rows = raw.get("rows")?.as_array()?.iter().map(|r| r.as_array().cloned()).collect::<Option<_>>()?;
    let types = raw.get("types").and_then(Value::as_object).cloned().unwrap_or_default();
    Some(Sample { headers, rows, types, raw })
}

/// post_sample: 後処理の下読みに使う、後処理の前の表。
/// この PC で後処理を当てた回の控え（いちばん確か）→ 後処理を使っていない対象なら、いまの出力ファイル（＝後処理の前の表）。どちらも無ければ None。
fn post_sample(core: &Core, cfg: &Map<String, Value>, runs: &Runs, job: &Value) -> R<Option<Sample>> {
    let id = pyish::text_or_empty(job.get("id"));
    if let Some(s) = saved_sample(&id) {
        return Ok(Some(s));
    }
    if post_active(job)? {
        return Ok(None);
    }
    let Value::Object(j) = job else { return Ok(None) };
    let (value, path, d) = match crate::viewer::current_output(core, cfg, runs, j, SAMPLE_ROWS) {
        Ok(Some(x)) => x,
        Ok(None) => return Ok(None),
        Err(e) => {
            core.log(&format!("POST_SAMPLE_OUTPUT_UNREADABLE job={} error={e}", pyish::text_or_empty(j.get("name"))));
            return Ok(None);
        }
    };
    let total = d.total;
    let saved_at = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
    let saved_at = saved_at.map(|t| chrono::DateTime::<chrono::Local>::from(t).format("%Y-%m-%dT%H:%M:%S").to_string());
    let (headers, rows) = d.into_table();
    let raw = [("total_rows", json!(total)), ("source", json!("output")), ("saved_at", json!(saved_at)), ("value", json!(value))];
    Ok(Some(Sample {
        headers,
        rows: rows.into_iter().map(|r| r.into_iter().map(Value::String).collect()).collect(),
        types: Map::new(),
        raw: raw.into_iter().map(|(k, v)| (k.to_string(), v)).collect(),
    }))
}

/// 見本のセル（文字・null だけ。ほかは Python の str() の形が決まらないので Pass）→ Python の str(v)。null は空。
fn cell_text(row: &[Value], i: usize) -> R<String> {
    match row.get(i) {
        None | Some(Value::Null) => Ok(String::new()),
        Some(Value::String(s)) => Ok(s.clone()),
        Some(_) => Err(Pass),
    }
}

/// _typed: 中間 CSV の文字を、列の型の値へ戻す。戻せなければ文字のまま。
fn typed(v: &str, kind: &str) -> MV {
    let plain = v.replace(',', "");
    match kind {
        "integer" => mlang::py_int(&plain).ok().flatten().map_or_else(|| MV::Text(v.to_string()), MV::Int),
        "numeric" => match mlang::py_float(&plain).ok().flatten() {
            None => MV::Text(v.to_string()),
            Some(x) => {
                // 38 桁を超える整数は、小数として持つ
                if x.fract() == 0.0 && x.abs() < 1.0e38 && !v.contains('.') && !v.to_lowercase().contains('e') {
                    MV::Int(x as i128)
                } else {
                    MV::Float(x)
                }
            }
        },
        "datetime" | "date" => {
            let t = v.replace('/', "-");
            match iso_datetime(&t) {
                Some(dt) if kind == "date" => MV::Date(dt.date()),
                Some(dt) => MV::DateTime(dt),
                None => MV::Text(v.to_string()),
            }
        }
        _ => MV::Text(v.to_string()),
    }
}

/// datetime.fromisoformat（YYYYMMDD・YYYY-MM-DD と、続く「 」か「T」の時刻 HH:MM[:SS[.f…]]）。ほかの形は None（文字のまま）。
fn iso_datetime(t: &str) -> Option<NaiveDateTime> {
    let b = t.as_bytes();
    let num = |i: usize, n: usize| -> Option<u32> {
        let s = b.get(i..i + n)?;
        if s.iter().all(u8::is_ascii_digit) {
            std::str::from_utf8(s).ok()?.parse().ok()
        } else {
            None
        }
    };
    let shape_ok = (|| {
        num(0, 4)?;
        (b.get(4) == Some(&b'-') && b.get(7) == Some(&b'-')).then_some(())?;
        let (_, _) = (num(5, 2)?, num(8, 2)?);
        if b.len() == 10 {
            return Some((0, 0, 0, 0));
        }
        (matches!(b.get(10), Some(b' ') | Some(b'T')) && b.get(13) == Some(&b':')).then_some(())?;
        let (h, mi) = (num(11, 2)?, num(14, 2)?);
        let mut s = 0;
        let mut micro = 0;
        let mut end = 16;
        if b.len() > 16 {
            (b.get(16) == Some(&b':')).then_some(())?;
            s = num(17, 2)?;
            end = 19;
            if b.len() > 19 {
                (b.get(19) == Some(&b'.')).then_some(())?;
                let frac = &t[20..];
                if frac.is_empty() || frac.len() > 6 || !frac.bytes().all(|c| c.is_ascii_digit()) {
                    return None;
                }
                micro = format!("{frac:0<6}").parse().ok()?;
                end = b.len();
            }
        }
        (end == b.len()).then_some((h, mi, s, micro))
    })();
    if b.len() == 8 && num(0, 8).is_some() {
        return NaiveDate::from_ymd_opt(num(0, 4)? as i32, num(4, 2)?, num(6, 2)?)?.and_hms_opt(0, 0, 0);
    }
    let (h, mi, s, micro) = shape_ok?;
    NaiveDate::from_ymd_opt(num(0, 4)? as i32, num(5, 2)?, num(8, 2)?)?.and_hms_micro_opt(h, mi, s, micro)
}

/// 列の型（読取マスタ・クエリの入力で決めた型。無ければ text）。
fn kinds_of(headers: &[String], types: &Map<String, Value>) -> R<Vec<String>> {
    headers
        .iter()
        .map(|h| match types.get(h) {
            None | Some(Value::Null) => Ok("text".to_string()),
            Some(Value::String(k)) if k.is_empty() => Ok("text".to_string()),
            Some(Value::String(k)) => Ok(k.clone()),
            Some(_) => Err(Pass),
        })
        .collect()
}

/// 見出し・列の型・行（どれも文字）→ M の表。空のセルは null。型が分かっている列はその型の値に戻して型も付ける。
fn build_table(headers: &[String], kinds: &[String], rows_in: Vec<Vec<String>>) -> R<MV> {
    let mut rows = Vec::with_capacity(rows_in.len());
    for r in rows_in {
        let mut row = Vec::with_capacity(kinds.len());
        for (i, k) in kinds.iter().enumerate() {
            let v = r.get(i).cloned().unwrap_or_default();
            row.push(if v.is_empty() {
                MV::Null
            } else if k == "text" {
                MV::Text(v)
            } else {
                typed(&v, k)
            });
        }
        rows.push(row);
    }
    let mtypes: Vec<Option<MType>> = kinds
        .iter()
        .map(|k| {
            let (kind, facet) = match k.as_str() {
                "integer" => ("number", Some("Int64")),
                "numeric" => ("number", None),
                "date" => ("date", None),
                "datetime" => ("datetime", None),
                _ => return None,
            };
            let mut t = MType::new(kind);
            t.nullable = true;
            t.facet = facet.map(String::from);
            Some(t)
        })
        .collect();
    let t = MTable::new(headers.to_vec(), rows, Some(mtypes)).map_err(|_| Pass)?;
    Ok(MV::Table(Rc::new(t)))
}

/// input_table: 取り出した表（中間データの見出しと行。どれも文字）→ M の表。空のセルは null。列の型が分かっている列はその型の値に戻す。
fn input_table(s: &Sample) -> R<MV> {
    let kinds = kinds_of(&s.headers, &s.types)?;
    let mut rows = Vec::with_capacity(s.rows.len());
    for r in &s.rows {
        rows.push((0..kinds.len()).map(|i| cell_text(r, i)).collect::<R<Vec<_>>>()?);
    }
    build_table(&s.headers, &kinds, rows)
}

/// 実行のとき（post_process）の input_table。見出しと行（読み出した中間データ）と、対象の列の型から作る。
pub(crate) fn table_of(headers: &[String], body: &[Vec<String>], types: &Map<String, Value>) -> R<MV> {
    let kinds = kinds_of(headers, types)?;
    build_table(headers, &kinds, body.to_vec())
}

/// post_inputs_for: クエリの編集で「取り出した表」を下読みするための見本。→（取り出した表, 見本の説明）。
/// 対象を指定されればその対象の見本、無ければこのクエリを後処理に使っている対象のうち、見本があるもの。見つからなければ None（Python も None）。
pub(crate) fn inputs_for(core: &Core, job_id: &str, query_id: &str) -> R<Option<(MV, Value)>> {
    let (cfg, runs) = config::read_with(core, |_, conn| crate::schedule::job_runs(conn))?;
    let jobs = masters::jobs(&cfg);
    let mut cands: Vec<&Value> =
        if job_id.is_empty() { vec![] } else { jobs.iter().filter(|j| j.get("id").and_then(Value::as_str) == Some(job_id)).collect() };
    if cands.is_empty() && !query_id.is_empty() {
        for j in jobs {
            if config::normalize_post(j.get("post").unwrap_or(&Value::Null))?["query_id"].as_str() == Some(query_id) {
                cands.push(j);
            }
        }
    }
    for j in cands {
        let Some(s) = post_sample(core, &cfg, &runs, j)? else { continue };
        let pick = |k: &str| s.raw.get(k).cloned().unwrap_or(Value::Null);
        let value = s.raw.get("value").filter(|v| pyish::truthy(v)).cloned().unwrap_or(json!(""));
        let info = json!({"job": j.get("name").cloned().unwrap_or(json!("")), "job_id": j.get("id").cloned().unwrap_or(Value::Null),
                          "rows": s.rows.len(), "total_rows": pick("total_rows"), "source": pick("source"),
                          "saved_at": pick("saved_at"), "value": value});
        return Ok(Some((input_table(&s)?, info)));
    }
    Ok(None)
}

/// input_cell: 見本の 1 セルを、型を見積もるための値に（数に見える文字は数に）。
fn input_cell(row: &[Value], i: usize) -> R<MV> {
    let v = cell_text(row, i)?;
    if v.is_empty() {
        return Ok(MV::Null);
    }
    let plain = v.replace(',', "");
    if let Some(n) = mlang::py_int(&plain).ok().flatten() {
        return Ok(MV::Int(n));
    }
    Ok(match mlang::py_float(&plain).ok().flatten() {
        Some(f) => MV::Float(f),
        None => MV::Text(v),
    })
}

/// _step_info: 手順ごとの、当てたあとの表の大きさと列。止まった手順から先は null。
fn step_info(
    core: &Core,
    code: &str,
    made: &[(usize, String)],
    count: usize,
    inputs: &[(String, MV)],
    stop: Option<usize>,
) -> R<Vec<Value>> {
    let mut info = vec![Value::Null; count];
    if inputs.is_empty() {
        return Ok(info);
    }
    let doc = match mlang::document::Document::from_text(code, "後処理") {
        Ok(d) => d,
        Err(_) => return Ok(info),
    };
    let mut last = std::collections::HashMap::new();
    for (i, n) in made {
        last.insert(*i, n.clone());
    }
    let bases = core.bases().ok_or(Pass)?;
    for (i, slot) in info.iter_mut().enumerate() {
        if stop.is_some_and(|s| i >= s) {
            break;
        }
        let Some(step) = last.get(&i) else { break };
        let b = bases.clone();
        host::set_resolver(Some(Rc::new(move |p: &str| b.resolve_path(Some(&paths::expand(p)), None))));
        host::begin(Some(1000));
        let r = doc.evaluate(Some("後処理"), Some(step), inputs.to_vec());
        host::end();
        host::set_resolver(None);
        // 計算できなければ、ここまで（どこで止まったかは、下読みの答えの error に出る）
        let Ok((cols, rows, types)) = r.and_then(as_table) else { break };
        let nrows = rows.len();
        let Ok(forced) = force_rows(rows) else { break };
        let kinds: Vec<&str> = (0..cols.len())
            .map(|k| {
                let vals: Vec<&MV> = forced.iter().map(|r| &r[k]).collect();
                column_type(types.get(k).and_then(|t| t.as_ref()), &vals)
            })
            .collect();
        *slot = json!({"rows": nrows, "columns": cols, "types": kinds});
    }
    Ok(info)
}

fn to_index(v: &Value) -> R<Option<i64>> {
    Ok(match v {
        Value::Null => None,
        Value::Bool(b) => Some(i64::from(*b)),
        Value::Number(n) => match n.as_i64() {
            Some(i) => Some(i),
            None => {
                let f = n.as_f64().ok_or(Pass)?;
                if !f.is_finite() || f.abs() > 1e15 {
                    return Err(Pass);
                }
                Some(f.trunc() as i64)
            }
        },
        Value::String(s) => Some(i64::try_from(mlang::py_int(s).map_err(|_| Pass)?.ok_or(Pass)?).map_err(|_| Pass)?),
        _ => return Err(Pass),
    })
}

fn preview_post(core: &Core, cfg: &Map<String, Value>, post: &Value, sample: Option<&Sample>, step: &Value) -> R<Value> {
    let p = config::normalize_post(post)?;
    let table = match sample {
        Some(s) => Some(input_table(s)?),
        None => None,
    };
    let inputs: Vec<(String, MV)> = table.map(|t| vec![(mlang::document::INPUT_NAME.to_string(), t)]).unwrap_or_default();
    let mut out;
    if p.get("mode") == Some(&json!("query")) {
        let qid = p["query_id"].as_str().unwrap_or("");
        let found = if qid.is_empty() { None } else { masters::list(cfg, "m_queries").iter().find(|x| x["id"].as_str() == Some(qid)) };
        let Some(q) = found else {
            return Ok(json!({"ok": false, "error": {"message": "クエリを選んでください"}, "columns": [], "rows": [], "row_count": 0}));
        };
        let (code, name) = (pyish::text_or_empty(q.get("code")), pyish::text_or_empty(q.get("name")));
        let want = {
            let a = p["query_out"].as_str().unwrap_or("");
            let b = pyish::text_or_empty(q.get("output"));
            if !a.is_empty() {
                a.to_string()
            } else {
                b
            }
        };
        out = preview(
            core,
            &code,
            if name.is_empty() { "クエリ1" } else { &name },
            if want.is_empty() { None } else { Some(&want) },
            None,
            false,
            &inputs,
        );
        out["code"] = json!(code);
    } else {
        let steps: Vec<Value> = p.get("steps").and_then(Value::as_array).cloned().unwrap_or_default();
        let (code, made) = compile_steps(&steps);
        let names: Vec<&String> = made.iter().map(|(_, n)| n).collect();
        let mut want: Option<String> = None;
        if let (Some(s), false) = (to_index(step)?, steps.is_empty()) {
            let k = s.clamp(0, steps.len() as i64 - 1) as usize;
            want = made.iter().rfind(|(i, _)| *i == k).map(|(_, n)| n.clone());
        }
        out = preview(core, &code, "後処理", None, want.as_deref(), false, &inputs);
        out["code"] = json!(code);
        out["step_names"] = json!(made.iter().map(|(i, n)| json!([i, n])).collect::<Vec<_>>());
        out["problems"] = if steps.is_empty() { json!([]) } else { json!(steps_problems(&steps)?) };
        let err_step = out["error"]["step"].as_str().map(String::from);
        if let Some(es) = err_step.filter(|e| names.contains(&e)) {
            if let Some((i, _)) = made.iter().find(|(_, n)| *n == es) {
                out["error_step"] = json!(i);
            }
        }
        let stop = out["error_step"].as_u64().map(|v| v as usize);
        out["step_info"] = json!(step_info(core, &code, &made, steps.len(), &inputs, stop)?);
    }
    out["input"] = match sample {
        None => Value::Null,
        Some(s) => {
            let mut types = Vec::new();
            for (i, h) in s.headers.iter().enumerate() {
                let given = s.types.get(h).filter(|v| pyish::truthy(v));
                types.push(match given {
                    Some(v) => v.clone(),
                    None => {
                        let vals = s.rows.iter().map(|r| input_cell(r, i)).collect::<R<Vec<_>>>()?;
                        json!(column_type(None, &vals.iter().collect::<Vec<_>>()))
                    }
                });
            }
            let get = |k: &str| s.raw.get(k).cloned().unwrap_or(Value::Null);
            let value = s.raw.get("value").filter(|v| pyish::truthy(v)).cloned().unwrap_or(json!(""));
            json!({"columns": s.headers, "types": types, "rows": s.rows.len(), "total_rows": get("total_rows"),
                   "source": get("source"), "saved_at": get("saved_at"), "value": value})
        }
    };
    Ok(out)
}

/// POST /api/post/preview … 後処理の下読み。対象の見本（後処理の前の表）に、画面でいま組んでいる後処理を当てる。
pub(crate) fn post_preview(core: &Core, ask: &Ask, _: &[String]) -> Reply {
    answer(core, ask).unwrap_or_else(|_| Reply::pass())
}

fn answer(core: &Core, ask: &Ask) -> R<Reply> {
    let d = crate::writer::body_object(ask, true)?;
    let (cfg, runs) = config::read_with(core, |_, conn| crate::schedule::job_runs(conn))?;
    let job_id = pyish::text_or_empty(d.get("job_id"));
    let saved = masters::jobs(&cfg).iter().find(|j| j["id"].as_str() == Some(job_id.as_str()));
    let sample = match saved {
        Some(j) => post_sample(core, &cfg, &runs, j)?,
        None => None,
    };
    let null = Value::Null;
    let mut out = preview_post(core, &cfg, d.get("post").unwrap_or(&null), sample.as_ref(), d.get("step").unwrap_or(&null))?;
    if sample.is_none() {
        out["no_sample"] = json!(if saved.is_none() {
            "まだ保存していない対象です。保存して一度実行すると、取り出した表を見本にして下読みできます"
        } else {
            "この PC には、後処理の前の表の見本がまだありません。この対象を一度実行すると、取り出した表を見本にして下読みできます"
        });
    }
    Ok(Reply::json(200, &out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_id_keeps_only_plain_characters() {
        assert_eq!(safe_id("j-1_A"), "j-1_A");
        assert_eq!(safe_id("a/b c:日"), "a_b_c__");
        assert_eq!(safe_id(""), "job");
        assert_eq!(safe_id(&"x".repeat(100)).len(), 80);
    }

    #[test]
    fn typed_cells_like_the_python_helper() {
        let t = typed;
        assert_eq!(t("1,234", "integer"), MV::Int(1234));
        assert_eq!(t("1.5", "integer"), MV::Text("1.5".into()));
        assert_eq!(t("1,234", "numeric"), MV::Int(1234));
        assert_eq!(t("1.0", "numeric"), MV::Float(1.0));
        assert_eq!(t("1e3", "numeric"), MV::Float(1000.0));
        assert_eq!(t("1E3", "numeric"), MV::Float(1000.0));
        assert_eq!(t("2.5", "numeric"), MV::Float(2.5));
        assert_eq!(t("abc", "numeric"), MV::Text("abc".into()));
        assert_eq!(t("x", "date"), MV::Text("x".into()));
        let d = NaiveDate::from_ymd_opt(2024, 1, 5).unwrap();
        assert_eq!(t("2024/01/05", "date"), MV::Date(d));
        assert_eq!(t("2024-01-05 09:03:07.5", "datetime"), MV::DateTime(d.and_hms_micro_opt(9, 3, 7, 500_000).unwrap()));
        assert_eq!(t("2024-01-05T09:03:07.000005", "datetime"), MV::DateTime(d.and_hms_micro_opt(9, 3, 7, 5).unwrap()));
        assert_eq!(t("2024-13-45", "date"), MV::Text("2024-13-45".into()));
        assert_eq!(t("2024-01-05 24:00", "datetime"), MV::Text("2024-01-05 24:00".into()));
        assert_eq!(t("20240105", "date"), MV::Date(d));
        // ほかの書き方は、文字のまま
        for v in ["2024-01-05 09:03:07.1234567", "2024-01-05x09:03", "2024-1-5"] {
            assert_eq!(t(v, "datetime"), MV::Text(v.into()));
        }
    }
}
