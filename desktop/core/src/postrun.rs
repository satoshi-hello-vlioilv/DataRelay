//! 後処理（取り出した表を、変換の前に M の式で整える）の実行側。app.py の finish_one_job の前半と、
//! lib/navi_mrun.py の post_process・run_post・save_post_sample・post_note、lib/navi_post.py の summary・active と同じ結果にする。
//!
//! 流れ（finish_one_job）: 取り出した中間データを読む → 後処理を当てる（手順は式に直して評価、クエリならそのクエリを評価）→
//! 新しい中間 CSV（見出し 1 行・UTF-8 BOM 付き）へ書く → その CSV を変換に渡す（対象の写しは「詳細データ」「見出し 1 行」にそろえる）。
//! 評価できると言えない式（Rust の M が受け持たない関数など）は、推測せず「Rust のワーカーでは評価できません」と断る。
use crate::config::{self, Pass};
use crate::extract::{self, Shape};
use crate::mlang::document::{DocErr, Document, INPUT_NAME};
use crate::mlang::host;
use crate::mlang::value::{force, EvalErr, Value as MV};
use crate::mpreview;
use crate::paths::{self, Bases};
use crate::postpreview::{sample_path, table_of};
use crate::poststeps::{compile_steps, op_label, steps_problems};
use crate::queryrun::{self, NOT_HERE};
use crate::routes::Core;
use crate::{masters, pyish};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::time::Instant;

/// 後処理の下読みのために控える、後処理の前の表の行数（POST_SAMPLE_ROWS）。
const SAMPLE_ROWS: usize = 1000;

/// 後処理を当てるのに要る物（クエリで選ぶときの「クエリの一覧」を設定から引く）。
#[derive(Clone, Copy)]
pub struct Ctx<'a> {
    pub core: &'a Core,
    pub cfg: &'a Map<String, Value>,
}

/// navi_post.normalize の結果（使っていなければ {}）。決められなければ None（Python と同じ答えを言えない）。
fn normalized(job: &Map<String, Value>) -> Option<Value> {
    config::normalize_post(job.get("post").unwrap_or(&Value::Null)).ok()
}

/// navi_post.active: この対象に後処理が掛かるか（入っていて、中身がある）。取り決めを読めない形は、掛かるとして扱う（断る側へ倒す）。
pub fn active(job: &Map<String, Value>) -> bool {
    let Some(p) = normalized(job) else { return true };
    if p.get("enabled") != Some(&json!(true)) {
        return false;
    }
    if p["mode"] == json!("steps") {
        p["steps"].as_array().is_some_and(|s| !s.is_empty())
    } else {
        !p["query_id"].as_str().unwrap_or("").is_empty()
    }
}

/// Rust のワーカーで後処理を当てられるか。当てられなければ理由（親は Python のワーカーへ回す）。
/// クエリで選ぶ後処理は、そのクエリの式を Rust の M が読めるときだけ。
pub fn route(job: &Map<String, Value>, cfg: &Map<String, Value>) -> Result<(), &'static str> {
    if !active(job) {
        return Ok(());
    }
    let Some(p) = normalized(job) else { return Err("後処理の取り決めを読めない対象は、Python のワーカー") };
    if p["mode"] == json!("query") {
        let qid = p["query_id"].as_str().unwrap_or("");
        // 選んだクエリが無い・使えないときは、Python と同じ文で止まる（run_post の中で言う）。式が読めるかだけを見る
        if let Some(q) = masters::list(cfg, "m_queries").iter().find(|x| x["id"].as_str() == Some(qid)) {
            if queryrun::route(q).is_err() {
                return Err("後処理のクエリの式は Rust の M では読めないので、Python のワーカー");
            }
        }
    }
    Ok(())
}

/// navi_post.summary（一覧の行・実行結果に添える 1 行。例: 後処理 ピボット解除 → ピボット）。使っていなければ ""。
/// query_name は、Python が渡す物をそのまま受ける（クエリのとき label の「クエリ「…」」。二重に括る癖も同じにする）。
pub fn summary(post: &Value, query_name: &str) -> String {
    let Ok(p) = config::normalize_post(post) else { return String::new() };
    if p.get("enabled") != Some(&json!(true)) {
        return String::new();
    }
    if p["mode"] == json!("query") {
        let name = if query_name.is_empty() { "（選ばれていません）" } else { query_name };
        return format!("後処理 クエリ「{name}」");
    }
    let labels: Vec<&str> =
        p["steps"].as_array().map(|a| a.iter().map(|s| op_label(s["op"].as_str().unwrap_or(""))).collect()).unwrap_or_default();
    format!("後処理 {}", labels.join(" → "))
}

/// 実行結果の 1 行に添える言葉（例: / 後処理 ピボット解除 1,200件→85件）。stat が無ければ ""。
pub fn note(stat: Option<&Map<String, Value>>) -> String {
    let Some(s) = stat else { return String::new() };
    let n = |k: &str| s.get(k).and_then(Value::as_i64).unwrap_or(0);
    let mut out = format!(" / {} {}件→{}件", pyish::text_or_empty(s.get("summary")), group3(n("rows_in")), group3(n("rows")));
    if n("error_cells") != 0 {
        out.push_str(&format!("（誤りのセル {}か所を空で出しました）", n("error_cells")));
    }
    out
}

/// `{:,}`（3 桁区切り）。
fn group3(n: i64) -> String {
    let s = n.abs().to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    if n < 0 {
        format!("-{out}")
    } else {
        out
    }
}

/// 後処理の取り決め → (式, 出すクエリの名前, 見出しの言葉)。使えなければ Python と同じ文の Err。
fn document(cfg: &Map<String, Value>, p: &Value) -> Result<(Document, String, String), String> {
    if p["mode"] == json!("query") {
        let qid = p["query_id"].as_str().unwrap_or("");
        let found = if qid.is_empty() { None } else { masters::list(cfg, "m_queries").iter().find(|x| x["id"].as_str() == Some(qid)) };
        let Some(q) = found else {
            return Err("後処理のクエリが選ばれていません（または削除されています）。対象の「後処理」で選び直してください".into());
        };
        let (bad, _) = crate::mqueries::validate(q).map_err(|_: Pass| NOT_HERE.to_string())?;
        let qname = pyish::text_or_empty(q.get("name"));
        if !bad.is_empty() {
            return Err(format!("後処理のクエリ「{qname}」が使えません: {}", bad.join("／")));
        }
        let doc = Document::from_text(&pyish::text_or_empty(q.get("code")), &qname).map_err(doc_text)?;
        let mut job = Map::new();
        job.insert("query_out".into(), p.get("query_out").cloned().unwrap_or(json!("")));
        let name = queryrun::output_name(&doc, q, &job)?;
        return Ok((doc, name, format!("クエリ「{qname}」")));
    }
    let steps: Vec<Value> = p["steps"].as_array().cloned().unwrap_or_default();
    let bad = steps_problems(&steps).map_err(|_: Pass| NOT_HERE.to_string())?;
    if !bad.is_empty() {
        return Err(bad.join("／"));
    }
    let (code, _made) = compile_steps(&steps);
    let doc = Document::from_text(&code, "後処理").map_err(doc_text)?;
    Ok((doc, "後処理".into(), format!("手順 {}", steps.len())))
}

/// 評価の失敗の文。Python は例外をそのまま文にする（`str(MError)` = 「クエリ「…」 の ステップ「…」: 説明」）ので、場所つきで出す。
fn located(e: EvalErr) -> String {
    match e {
        EvalErr::M(m) => {
            let w = m.where_text();
            if w.is_empty() {
                m.message()
            } else {
                format!("{w}: {}", m.message())
            }
        }
        EvalErr::Unsupported => NOT_HERE.to_string(),
    }
}

fn doc_text(e: DocErr) -> String {
    match e {
        DocErr::Syntax(m) => m,
        DocErr::Unsupported => NOT_HERE.to_string(),
    }
}

/// run_post を当てた結果（中間 CSV へ書いたあとの数と内訳）。
pub struct Ran {
    pub rows: i64,
    pub cols: i64,
    pub stat: Map<String, Value>,
}

/// 後処理を当てる前の表（見出し・本体・列の型）。
pub struct Table<'a> {
    pub headers: &'a [String],
    pub body: &'a [Vec<String>],
    pub types: &'a Map<String, Value>,
}

/// run_post: 取り出した表に後処理を当て、変換に渡す中間 CSV へ書く。
pub fn run_post(cfg: &Map<String, Value>, b: &Bases, post: &Value, t: &Table, dst: &Path, reject_zero: bool) -> Result<Ran, String> {
    let (headers, body, types) = (t.headers, t.body, t.types);
    let started = Instant::now();
    let p = config::normalize_post(post).map_err(|_: Pass| NOT_HERE.to_string())?;
    let src = table_of(headers, body, types).map_err(|_: Pass| NOT_HERE.to_string())?;
    let (doc, name, label) = document(cfg, &p)?;
    queryrun::enter(b.clone());
    let evaluated = doc.evaluate(Some(&name), None, vec![(INPUT_NAME.to_string(), src)]);
    let _ = host::end();
    host::set_resolver(None);
    let v = evaluated.and_then(|v| force(&v)).map_err(located)?;
    if matches!(v, MV::Function(_)) {
        return Err(format!("クエリ「{name}」の結果は関数です。ファイルへ出すのは表を返すクエリを選んでください。"));
    }
    let (columns, rows, ctypes) = mpreview::as_table(v).map_err(located)?;
    if reject_zero && rows.is_empty() {
        return Err(format!("後処理（{label}）の結果が0件のため出力を中止しました"));
    }
    let w = queryrun::write_table_csv(&columns, rows, &ctypes, dst)?;
    let mut stat = Map::new();
    stat.insert("label".into(), json!(label));
    stat.insert("summary".into(), json!(summary(post, &label)));
    stat.insert("rows_in".into(), json!(body.len()));
    stat.insert("columns_in".into(), json!(headers.len()));
    stat.insert("rows".into(), json!(w.rows));
    stat.insert("columns".into(), json!(columns.len()));
    stat.insert("error_cells".into(), json!(w.errors));
    stat.insert("error_samples".into(), Value::Object(w.samples));
    stat.insert("nested_columns".into(), json!(w.nested));
    stat.insert("types".into(), Value::Object(w.types));
    stat.insert("elapsed".into(), json!((started.elapsed().as_secs_f64() * 1000.0).round_ties_even() / 1000.0));
    Ok(Ran { rows: w.rows as i64, cols: columns.len() as i64, stat })
}

/// save_post_sample: 後処理の前の表の先頭を、この PC に控える（後処理の下読みと列の候補に使う）。失敗しても実行は止めない（ログだけ）。
fn save_sample(job: &Map<String, Value>, headers: &[String], body: &[Vec<String>], types: &Map<String, Value>, log: &mut Vec<String>) {
    let path = sample_path(&pyish::text_or_empty(job.get("id")));
    let data = json!({
        "headers": headers,
        "rows": body.iter().take(SAMPLE_ROWS).collect::<Vec<_>>(),
        "total_rows": body.len(),
        "types": types,
        "value": pyish::text_or_empty(job.get("_variant_value")),
        "saved_at": chrono::Local::now().format("%Y-%m-%dT%H:%M:%S").to_string(),
    });
    let r = (|| -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, data.to_string())?;
        std::fs::rename(&tmp, &path)
    })();
    if let Err(e) = r {
        log.push(format!("POST_SAMPLE_SAVE_FAILED job={} error={e}", pyish::text_or_empty(job.get("name"))));
    }
}

/// post_process が返す物。
pub struct Applied {
    /// 後処理を当てた対象の写し（見出しが 1 行の中間 CSV を読む形にそろえてある）
    pub job: Map<String, Value>,
    pub csv: PathBuf,
    pub rows: i64,
    pub cols: i64,
    pub stat: Map<String, Value>,
}

/// post_process: 取り出した表（中間データ）に後処理を当て、新しい中間データに差し替える。
/// 対象の写しは「詳細データ」「見出し 1 行」「UTF-8 BOM 付き」にそろえる（RNE の集計表の段は、読んだときに畳んである。もう一度畳むと見出しを読み飛ばす）。
#[allow(clippy::too_many_arguments)]
pub fn post_process(
    ctx: Ctx,
    job: &Map<String, Value>,
    shape: &Shape,
    intermediate: &Path,
    expected_rows: i64,
    expected_cols: i64,
    reject_zero: bool,
    line: &str,
    log: &mut Vec<String>,
) -> Result<Applied, String> {
    let name = pyish::text_or_empty(job.get("name"));
    let b = ctx.core.bases().ok_or("基準の場所を決められません")?;
    let started = Instant::now();
    let enc = pyish::text_or_empty(job.get("_intermediate_encoding"));
    let ex = extract::read_extract(intermediate, shape, &enc, reject_zero, Some(expected_rows), Some(expected_cols))
        .map_err(crate::finish::fail_text)?;
    let types = match job.get("_column_types") {
        Some(Value::Object(m)) => m.clone(),
        _ => Map::new(),
    };
    save_sample(job, &ex.headers, &ex.body, &types, log);
    let stem = paths::py_stem(&intermediate.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default());
    let dst = intermediate.with_file_name(format!("{stem}_post.csv"));
    let ran = run_post(
        ctx.cfg,
        &b,
        job.get("post").unwrap_or(&Value::Null),
        &Table { headers: &ex.headers, body: &ex.body, types: &types },
        &dst,
        reject_zero,
    )?;
    let mut j2 = job.clone();
    j2.insert("type".into(), json!("詳細データ"));
    j2.insert("_rne_layout".into(), Value::Null);
    j2.insert("_intermediate_encoding".into(), json!("utf-8-sig"));
    j2.insert("_column_types".into(), ran.stat.get("types").cloned().unwrap_or(json!({})));
    let s = &ran.stat;
    let n = |k: &str| s.get(k).and_then(Value::as_i64).unwrap_or(0);
    let elapsed = started.elapsed().as_secs_f64();
    log.push(format!(
        "POST_PROCESS line={line} job={name} value={} how={} rows={}→{} columns={}→{} error_cells={} elapsed={elapsed:.2}s 中間CSV={}",
        pyish::text_or_empty(job.get("_variant_value")),
        pyish::text_or_empty(s.get("summary")),
        n("rows_in"),
        ran.rows,
        n("columns_in"),
        ran.cols,
        n("error_cells"),
        dst.display()
    ));
    if n("error_cells") != 0 {
        let sample: Vec<String> = s
            .get("error_samples")
            .and_then(Value::as_object)
            .map(|m| m.iter().take(3).map(|(k, v)| format!("{k}: {}", pyish::py_str(v))).collect())
            .unwrap_or_default();
        log.push(format!(
            "POST_PROCESS_ERROR_CELLS job={name} 箇所={} 誤りのセルを空にしました 例={}",
            n("error_cells"),
            sample.join("、")
        ));
    }
    Ok(Applied { job: j2, csv: dst, rows: ran.rows, cols: ran.cols, stat: ran.stat })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn group3_like_python() {
        assert_eq!(group3(0), "0");
        assert_eq!(group3(999), "999");
        assert_eq!(group3(1200), "1,200");
        assert_eq!(group3(1234567), "1,234,567");
        assert_eq!(group3(-1234), "-1,234");
    }

    #[test]
    fn note_like_python() {
        assert_eq!(note(None), "");
        let s = json!({"summary": "後処理 ピボット解除", "rows_in": 1200, "rows": 85, "error_cells": 0});
        assert_eq!(note(s.as_object()), " / 後処理 ピボット解除 1,200件→85件");
        let e = json!({"summary": "後処理 手順", "rows_in": 3, "rows": 3, "error_cells": 2});
        assert_eq!(note(e.as_object()), " / 後処理 手順 3件→3件（誤りのセル 2か所を空で出しました）");
    }

    #[test]
    fn summary_like_python() {
        let steps = json!({"enabled": true, "mode": "steps", "steps": [{"op": "unpivot", "mode": "selected", "columns": ["a"], "attr": "属性", "value": "値"}, {"op": "sort", "keys": [["a", "asc"]]}]});
        assert_eq!(summary(&steps, ""), "後処理 ピボット解除 → 並べ替え");
        assert_eq!(summary(&json!({}), ""), "");
        let q = json!({"enabled": true, "mode": "query", "query_id": "x"});
        assert_eq!(summary(&q, ""), "後処理 クエリ「（選ばれていません）」");
        assert_eq!(summary(&q, "クエリ「売上」"), "後処理 クエリ「クエリ「売上」」");
    }

    #[test]
    fn active_like_python() {
        let job = |post: Value| json!({"post": post}).as_object().cloned().unwrap();
        assert!(!active(&job(json!({}))));
        assert!(!active(&job(json!(null))));
        assert!(!active(&job(json!({"enabled": false, "mode": "steps", "steps": [{"op": "m", "expr": "x"}]}))));
        assert!(!active(&job(json!({"enabled": true, "mode": "steps", "steps": []}))));
        assert!(active(&job(json!({"enabled": true, "mode": "steps", "steps": [{"op": "m", "expr": "x"}]}))));
        assert!(active(&job(json!({"enabled": true, "mode": "query", "query_id": "q"}))));
        assert!(!active(&job(json!({"enabled": true, "mode": "query", "query_id": ""}))));
    }
}
