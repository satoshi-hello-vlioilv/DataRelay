//! 影実行（分け方を試す）が使う、控え・比較・記録の部品（lib/navi_split.py の compare_csv_content・record_split_trial・save_split_plan・
//! save_split_baseline・plan_column_split・axis_skew・split_how_label・split_expected_share と、app.py の split_shape_label・split_expected_bytes）。
//!
//! どれも Python の関数と同じ答え・同じ書き方にする。値を作る部品は純粋な関数で、控えと実績の書き込みだけが設定の写し（writer）を使う。
//! 読めない・書けないなどで Python と同じ答えにならないとき（Pass）は、呼ぶ側が失敗として扱う（影実行は途中から Python へ回せない）。

use crate::config::Pass;
use crate::routes::Core;
use crate::splitmodel::{round_n, split_transfer_ratio, Weights};
use crate::{pyish, rnemaster, runs, writer};
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::path::Path;

// ==== 呼び名・見込み（純粋な関数） ====

/// 何をどう分けているかの呼び名（split_how_label）。
pub fn split_how_label(mode: &str, col_parts: i64, row_parts: i64) -> String {
    match mode {
        "row" => format!("行{row_parts}分割"),
        "grid" => format!("行{row_parts}×列{col_parts}（{}片）", row_parts * col_parts),
        _ => format!("列{col_parts}分割"),
    }
}

/// 保存済みの割り当てを 1 語で表す（split_shape_label）。pieces は実際に走らせる片の数。
pub fn split_shape_label(shape: &str, pieces: i64, row_parts: i64) -> String {
    match shape {
        "row" => format!("行{}分割", if row_parts != 0 { row_parts } else { pieces }),
        "grid" => {
            let cols = if row_parts != 0 { (pieces / row_parts).max(1) } else { pieces };
            format!("行{row_parts}×列{cols}（{pieces}片）")
        }
        _ => format!("列{pieces}分割"),
    }
}

/// 1 片が運ぶ量が、分割なしの何割になるかの見込み（split_expected_share）。進み具合の分母に使う。
pub fn split_expected_share(
    mode: &str,
    columns: &[String],
    removable: &[String],
    col_parts: i64,
    row_parts: i64,
    weights: Option<&Weights>,
) -> f64 {
    let rp = row_parts.max(1);
    let cp = col_parts.max(1);
    if mode == "row" {
        return 1.0 / rp as f64;
    }
    let ratio = split_transfer_ratio(columns, removable, cp, weights);
    if mode == "grid" {
        ratio / rp as f64
    } else {
        ratio
    }
}

/// 出力列を parts 個の担当に分ける（plan_column_split）。→ (割り当て, 結合キー)。列の並び順は元のまま。
/// 分けるのは列数ではなくデータ量。重い列から順に、いちばん軽いパートへ入れる。
pub fn plan_column_split(
    columns: &[String],
    removable: &[String],
    parts: i64,
    weights: Option<&Weights>,
    anchors: &[String],
) -> (Vec<Value>, Vec<String>) {
    let parts = parts.max(1) as usize;
    let rem_set: std::collections::HashSet<&String> = removable.iter().collect();
    let rem0: Vec<String> = columns.iter().filter(|c| rem_set.contains(c)).cloned().collect();
    let keys: Vec<String> = columns.iter().filter(|c| !rem_set.contains(c)).cloned().collect();
    let anchors: Vec<String> = anchors.iter().filter(|c| rem0.contains(c)).cloned().collect();
    let rem: Vec<String> = rem0.iter().filter(|c| !anchors.contains(c)).cloned().collect();
    if parts < 2 || rem.len() < parts {
        return (vec![json!({"index": 1, "keep": rem, "drop": [], "anchors": anchors})], keys);
    }
    let cw = weights.map(|w| &w.columns).filter(|c| !c.is_empty());
    let w = |c: &String| -> i64 {
        match cw {
            Some(cw) => cw.get(c).map_or(0, |x| x.0).max(1),
            None => 1,
        }
    };
    // 重い列から順に、いちばん軽いパートへ（同じ重さなら元の並び。Python の sorted は安定）
    let mut order: Vec<&String> = rem.iter().collect();
    order.sort_by_key(|c| std::cmp::Reverse(w(c)));
    let mut groups: Vec<Vec<String>> = vec![vec![]; parts];
    let mut load = vec![0i64; parts];
    for c in order {
        let k = load.iter().enumerate().min_by_key(|(i, l)| (**l, *i)).map_or(0, |(i, _)| i);
        groups[k].push(c.clone());
        load[k] += w(c);
    }
    // 元の並び順へ戻す。空の組は捨てる
    let groups: Vec<Vec<String>> =
        groups.into_iter().filter(|g| !g.is_empty()).map(|g| columns.iter().filter(|c| g.contains(c)).cloned().collect()).collect();
    let out = groups
        .iter()
        .enumerate()
        .map(|(i, g)| {
            let drop: Vec<&String> = rem.iter().filter(|c| !g.contains(c)).collect();
            let mut m = json!({"index": i + 1, "keep": g, "drop": drop, "anchors": anchors});
            m["bytes"] = if cw.is_some() { json!(g.iter().map(&w).sum::<i64>()) } else { Value::Null };
            m
        })
        .collect();
    (out, keys)
}

/// 割り当てた片の重さの片寄り（axis_skew）。並列で待たされるのは一番重い片なので、そこを見る。
pub fn axis_skew(plan: &[Value], weights: Option<&Map<String, Value>>) -> Option<Value> {
    if plan.len() < 2 {
        return None;
    }
    let ra = |x: &Value| x.get("row_axis").and_then(Value::as_object).cloned().unwrap_or_default();
    let num = |m: &Map<String, Value>, k: &str| m.get(k).and_then(Value::as_f64).unwrap_or(0.0);
    let ws: Vec<f64> = plan.iter().map(|x| num(&ra(x), "weight")).collect();
    let rows: Vec<f64> = plan.iter().map(|x| num(&ra(x), "expect_rows").trunc()).collect();
    let base = if rows.iter().sum::<f64>() > 0.0 { rows } else { ws };
    let total: f64 = base.iter().sum();
    if total <= 0.0 {
        return None;
    }
    let n = base.len() as f64;
    let even = total / n;
    let mx = base.iter().cloned().fold(f64::MIN, f64::max);
    // 占有率は、行数の見込みと同じ物差しで出す
    let one: Vec<f64> = base
        .iter()
        .zip(plan)
        .filter(|(_, x)| ra(x).get("values").and_then(Value::as_array).map_or(0, Vec::len) == 1)
        .map(|(b, _)| *b)
        .collect();
    let mut top: Option<f64> = if one.is_empty() { None } else { Some(one.iter().cloned().fold(f64::MIN, f64::max) / total) };
    if top.is_none() {
        if let Some(w) = weights.filter(|w| !w.is_empty()) {
            let vals: Vec<f64> = w.values().filter_map(Value::as_f64).collect();
            let sum: f64 = vals.iter().sum();
            let mxw = vals.iter().cloned().fold(f64::MIN, f64::max);
            if !vals.is_empty() && vals.len() == w.len() {
                top = Some(mxw / if sum != 0.0 { sum } else { 1.0 });
            }
        }
    }
    let top = top.filter(|t| *t != 0.0);
    Some(json!({
        "parts": base.len(),
        "max_rows": mx.round_ties_even() as i64,
        "even_rows": even.round_ties_even() as i64,
        "ratio": if even != 0.0 { json!(round_n(mx / even, 2)) } else { json!(0) },
        "total_rows": total.round_ties_even() as i64,
        "top_share": top.map_or(Value::Null, |t| json!(round_n(t, 4))),
        "ceiling": if mx != 0.0 { json!(round_n(total / mx, 2)) } else { json!(0) },
    }))
}

// ==== CSV の比較 ====

fn read_csv(p: &Path) -> Result<(Vec<String>, Vec<Vec<String>>), String> {
    let buf = std::fs::read(p).map_err(|e| e.to_string())?;
    let text = crate::navi::cp932_decode_strict(&buf).ok_or("cp932 で読めません")?;
    let mut recs = crate::splitdata::csv_records(&text, ',').map_err(|_| "CSV の項目が長すぎます".to_string())?;
    if recs.is_empty() {
        return Ok((vec![], vec![]));
    }
    let head = recs.remove(0);
    Ok((head, recs))
}

/// 2 つの CSV を内容で比べる（compare_csv_content）。行の並び順だけの違いと、中身の違いを区別する。
pub fn compare_csv_content(
    a: &Path,
    b: &Path,
    key_columns: &[String],
    samples: usize,
    axis_column: &str,
) -> Result<Map<String, Value>, String> {
    let (ha, ra) = read_csv(a)?;
    let (hb, rb) = read_csv(b)?;
    let mut out = Map::new();
    out.insert("header_match".into(), json!(ha == hb));
    out.insert("rows_a".into(), json!(ra.len()));
    out.insert("rows_b".into(), json!(rb.len()));
    out.insert("columns_a".into(), json!(ha.len()));
    out.insert("columns_b".into(), json!(hb.len()));
    if ha != hb {
        let diff: Vec<Value> = ha
            .iter()
            .zip(&hb)
            .enumerate()
            .filter(|(_, (x, y))| x != y)
            .take(samples)
            .map(|(i, (x, y))| json!({"index": i, "a": x, "b": y}))
            .collect();
        out.insert("header_diff".into(), json!(diff));
        out.insert("identical".into(), json!(false));
        out.insert("reason".into(), json!("列の並びまたは名前が違います"));
        return Ok(out);
    }
    let mut keys: Vec<&String> = key_columns.iter().filter(|c| ha.contains(c)).collect();
    if keys.len() != key_columns.len() {
        // 想定した固定列が出力に無い場合は、先頭の列で突き合わせる
        keys = ha.iter().take(1).collect();
    }
    let ki: Vec<usize> = keys.iter().filter_map(|c| ha.iter().position(|h| h == *c)).collect();
    let cell = |r: &Vec<String>, i: usize| -> Result<String, String> {
        r.get(i).cloned().ok_or_else(|| "行の欄が足りません".to_string())
    };
    let key_of = |r: &Vec<String>| -> Result<Vec<String>, String> { ki.iter().map(|i| cell(r, *i)).collect() };
    out.insert(
        "byte_identical".into(),
        json!(std::fs::read(a).map_err(|e| e.to_string())? == std::fs::read(b).map_err(|e| e.to_string())?),
    );
    let ka: Vec<Vec<String>> = ra.iter().map(key_of).collect::<Result<_, _>>()?;
    let kb: Vec<Vec<String>> = rb.iter().map(key_of).collect::<Result<_, _>>()?;
    out.insert("order_match".into(), json!(ka == kb));
    // 辞書（入れた順を覚え、同じ鍵はあとの行が前の行を上書きする）
    let index = |keys: &Vec<Vec<String>>| -> (Vec<Vec<String>>, HashMap<Vec<String>, usize>) {
        let mut order: Vec<Vec<String>> = vec![];
        let mut last: HashMap<Vec<String>, usize> = HashMap::new();
        for (i, k) in keys.iter().enumerate() {
            if !last.contains_key(k) {
                order.push(k.clone());
            }
            last.insert(k.clone(), i);
        }
        (order, last)
    };
    let (oa, ma) = index(&ka);
    let (_, mb) = index(&kb);
    let only_a: Vec<&Vec<String>> = oa.iter().filter(|k| !mb.contains_key(*k)).collect();
    let only_b = mb.keys().filter(|k| !ma.contains_key(*k)).count();
    out.insert("only_in_a".into(), json!(only_a.len()));
    out.insert("only_in_b".into(), json!(only_b));
    // 欠けた行が「どの軸の値」に偏っているか
    if !only_a.is_empty() && !axis_column.is_empty() {
        if let Some(ai) = ha.iter().position(|h| h == axis_column) {
            let mut tally: Vec<(String, usize)> = vec![];
            for k in &only_a {
                let row = &ra[ma[*k]];
                let v = row.get(ai).cloned().unwrap_or_default();
                match tally.iter_mut().find(|(x, _)| *x == v) {
                    Some(t) => t.1 += 1,
                    None => tally.push((v, 1)),
                }
            }
            let mut top = tally.clone();
            top.sort_by_key(|t| std::cmp::Reverse(t.1)); // 安定
            let blank: usize = tally.iter().filter(|(v, _)| v.trim().is_empty()).map(|(_, n)| *n).sum();
            out.insert(
                "missing_axis".into(),
                json!({"column": axis_column, "distinct": tally.len(),
                       "top": top.iter().take(8).map(|(v, n)| json!({"value": v, "rows": n})).collect::<Vec<_>>(),
                       "blank_rows": blank, "all_blank": blank != 0 && blank == only_a.len(),
                       "concentrated": top.first().is_some_and(|t| t.1 as f64 >= only_a.len() as f64 * 0.8)}),
            );
        }
    }
    let (mut diff_rows, mut diff_cells, mut changed) = (vec![], 0usize, 0usize);
    for k in &oa {
        if only_a.contains(&k) {
            continue;
        }
        let (x, y) = (&ra[ma[k]], &rb[mb[k]]);
        if x == y {
            continue;
        }
        changed += 1;
        let cols: Vec<usize> = (0..x.len().min(y.len())).filter(|i| x[*i] != y[*i]).collect();
        diff_cells += cols.len();
        if diff_rows.len() < samples {
            diff_rows.push(json!({"key": k, "columns": cols.iter().take(samples).map(|i| json!({"name": ha[*i], "a": x[*i], "b": y[*i]})).collect::<Vec<_>>()}));
        }
    }
    out.insert("diff_rows".into(), json!(changed));
    out.insert("diff_cells".into(), json!(diff_cells));
    out.insert("samples".into(), json!(diff_rows));
    // 行数そのものも見る（同じ行が何度も入っていても辞書では潰れるため）
    let count_match = ra.len() == rb.len();
    out.insert("count_match".into(), json!(count_match));
    out.insert("duplicated_rows".into(), json!(rb.len().saturating_sub(ra.len())));
    let same = only_a.is_empty() && only_b == 0 && diff_cells == 0 && count_match;
    out.insert("content_identical".into(), json!(same));
    let identical = out["byte_identical"].as_bool().unwrap_or(false);
    out.insert("identical".into(), json!(identical));
    let reason = if identical {
        "完全に一致".to_string()
    } else if same {
        "行の並び順だけが違います（内容は一致）".to_string()
    } else if !count_match && !ra.is_empty() {
        format!(
            "行数が違います（分割なし {}行 に対し 結合 {}行。同じ行が {:.2}倍 に増えています）",
            ra.len(),
            rb.len(),
            rb.len() as f64 / ra.len() as f64
        )
    } else if diff_cells != 0 {
        format!("{changed}行の中身が違います（{diff_cells}セル）")
    } else {
        format!("行の過不足があります（分割なしのみ {}行 / 結合のみ {}行）", only_a.len(), only_b)
    };
    out.insert("reason".into(), json!(reason));
    Ok(out)
}

// ==== 実績・割り当て・基準の保存 ====

fn t(s: &str) -> rusqlite::types::Value {
    rusqlite::types::Value::Text(s.to_string())
}

fn opt_f(x: Option<f64>) -> rusqlite::types::Value {
    x.map_or(rusqlite::types::Value::Null, rusqlite::types::Value::Real)
}

fn opt_i(x: Option<i64>) -> rusqlite::types::Value {
    x.map_or(rusqlite::types::Value::Null, rusqlite::types::Value::Integer)
}

fn text(v: Option<&Value>) -> String {
    pyish::text_or_empty(v)
}

/// 分割と未分割の実測を残す（record_split_trial）。→ 速度比。書けなかったときは None。
#[allow(clippy::too_many_arguments)]
pub fn record_split_trial(
    core: &Core,
    rne_path: &str,
    job: &Map<String, Value>,
    parts: i64,
    rows: Option<i64>,
    cols: Option<i64>,
    normal_elapsed: Option<f64>,
    split_elapsed: Option<f64>,
    identical: bool,
    detail: &str,
    metrics: &Value,
) -> Option<f64> {
    let speedup = match (normal_elapsed, split_elapsed) {
        (Some(n), Some(s)) if s != 0.0 && n != 0.0 => Some(n / s),
        _ => None,
    };
    let row = vec![
        t(&runs::rne_key(rne_path)),
        t(rne_path),
        t(&text(job.get("id"))),
        t(&text(job.get("name"))),
        rusqlite::types::Value::Integer(parts),
        opt_i(rows),
        opt_i(cols),
        opt_f(normal_elapsed),
        opt_f(split_elapsed),
        opt_f(speedup),
        rusqlite::types::Value::Integer(i64::from(identical)),
        t(detail),
        t(&writer::py_dumps(metrics)),
        t(&writer::stamp(core)),
    ];
    let wrote = writer::transact(core, |tx, _| {
        tx.execute(
            "INSERT INTO split_trials(rne_key,rne_path,job_id,job_name,parts,rows,cols,normal_elapsed,split_elapsed,observed_speedup,identical,detail,metrics,tried_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
            rusqlite::params_from_iter(row),
        )
        .map_err(|_| Pass)?;
        Ok(())
    });
    if wrote.is_err() {
        core.log(&format!("SPLIT_TRIAL_RECORD_FAILED rne={rne_path}"));
        return None;
    }
    writer::mark_dirty(core);
    core.log(&format!(
        "SPLIT_TRIAL rne={rne_path} parts={parts} rows={} cols={} normal={:.2}s split={:.2}s speedup={} identical={}",
        rows.map_or("None".to_string(), |x| x.to_string()),
        cols.map_or("None".to_string(), |x| x.to_string()),
        normal_elapsed.unwrap_or(0.0),
        split_elapsed.unwrap_or(0.0),
        speedup.map_or("-".to_string(), |s| format!("{s:.2}")),
        if identical { "True" } else { "False" }
    ));
    speedup
}

/// 影実行で裏付けの取れた割り当てを保存する（save_split_plan）。値の一覧そのものは保存しない（実行の直前に読み直す）。
#[allow(clippy::too_many_arguments)]
pub fn save_split_plan(
    core: &Core,
    rne_path: &str,
    columns: &[String],
    parts: i64,
    plan: &[Value],
    keys: &[String],
    anchors: &[String],
    speedup: Option<f64>,
    rows: Option<i64>,
    cols: Option<i64>,
    source: &str,
    mode: &str,
    row: &Value,
) -> bool {
    let key = runs::rne_key(rne_path);
    let (mtime, size) = runs::rne_signature(rne_path);
    let body: Vec<Value> = plan
        .iter()
        .map(|p| json!({"index": p.get("index").cloned().unwrap_or(Value::Null), "keep": p.get("keep").cloned().unwrap_or(json!([])), "drop": p.get("drop").cloned().unwrap_or(json!([]))}))
        .collect();
    let mode = rnemaster::normalize_shape(&json!(mode));
    let row_json = if pyish::truthy(row) { writer::py_dumps(row) } else { writer::py_dumps(&json!({})) };
    let vals = vec![
        t(&key),
        t(&mode),
        rusqlite::types::Value::Integer(parts),
        t(rne_path),
        t(&mtime),
        rusqlite::types::Value::Integer(size),
        t(&writer::py_dumps(&json!(columns))),
        t(&writer::py_dumps(&json!(body))),
        t(&writer::py_dumps(&json!(keys))),
        t(&writer::py_dumps(&json!(anchors))),
        t(&row_json),
        opt_f(speedup.filter(|s| *s != 0.0)),
        opt_i(rows),
        opt_i(cols),
        t(source),
        t(&writer::stamp(core)),
    ];
    let wrote = writer::transact(core, |tx, _| {
        tx.execute(
            "INSERT OR REPLACE INTO split_plans(rne_key,mode,parts,rne_path,rne_mtime_ns,rne_size,columns_json,plan_json,keys_json,anchors_json,row_json,observed_speedup,rows,cols,source,proven_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
            rusqlite::params_from_iter(vals),
        )
        .map_err(|_| Pass)?;
        Ok(())
    });
    if wrote.is_err() {
        core.log(&format!("SPLIT_PLAN_SAVE_FAILED rne={rne_path} mode={mode} parts={parts}"));
        return false;
    }
    writer::mark_dirty(core);
    let anchors_text = if anchors.is_empty() { "(なし)".to_string() } else { pyish::py_str(&json!(anchors)) };
    core.log(&format!(
        "SPLIT_PLAN_SAVE rne={rne_path} mode={mode} parts={parts} columns={} keys={} anchors={anchors_text} 軸={} speedup={}",
        columns.len(),
        keys.len(),
        {
            let a = text(row.get("axis_name"));
            if a.is_empty() {
                "-".to_string()
            } else {
                a
            }
        },
        speedup.filter(|s| *s != 0.0).map_or("-".to_string(), |s| format!("{s:.2}"))
    ));
    true
}

/// 分けない結果を基準として取っておく（save_split_baseline）。→ meta。写せなければ None。
pub fn save_split_baseline(
    core: &Core,
    rne_path: &str,
    job: &Map<String, Value>,
    csv_path: &Path,
    base: &Map<String, Value>,
    columns: &[String],
    elapsed: f64,
) -> Option<Map<String, Value>> {
    let key = runs::rne_key(rne_path);
    let d = rnemaster::baseline_dir(core, rne_path, &key).ok()?;
    if std::fs::copy(csv_path, d.join("normal.csv")).is_err() {
        core.log(&format!("SPLIT_BASELINE_COPY_FAILED rne={rne_path}"));
        return None;
    }
    let mut meta = Map::new();
    meta.insert("rne".into(), json!(rne_path));
    meta.insert("job".into(), json!(text(job.get("name"))));
    meta.insert("rows".into(), base.get("rows").cloned().unwrap_or(Value::Null));
    meta.insert("cols".into(), base.get("cols").cloned().unwrap_or(Value::Null));
    meta.insert("size".into(), base.get("size").cloned().unwrap_or(Value::Null));
    meta.insert("elapsed".into(), json!(round_n(elapsed, 2)));
    meta.insert("execute".into(), base.get("execute_elapsed").cloned().unwrap_or(Value::Null));
    meta.insert("save".into(), base.get("save_elapsed").cloned().unwrap_or(Value::Null));
    meta.insert("columns".into(), json!(columns));
    meta.insert("taken_at".into(), json!(writer::stamp(core)));
    std::fs::write(d.join("meta.json"), writer::py_dumps(&Value::Object(meta.clone()))).ok()?;
    core.log(&format!(
        "SPLIT_BASELINE_SAVE rne={rne_path} rows={} cols={} size={} elapsed={:.2}s path={}",
        pyish::py_str(&meta["rows"]),
        pyish::py_str(&meta["cols"]),
        pyish::py_str(&meta["size"]),
        elapsed,
        d.join("normal.csv").to_string_lossy()
    ));
    Some(meta)
}

/// 今回どれくらいのバイト数が返ってきそうか（split_expected_bytes）。進み具合の分母にだけ使う。
pub fn split_expected_bytes(core: &Core, rne_path: &str, output_path: Option<&Path>) -> i64 {
    let key = runs::rne_key(rne_path);
    let from_trials = crate::config::read_with(core, |_, conn| {
        let rows = crate::config::rows(
            conn,
            "SELECT metrics FROM split_trials WHERE rne_key=? AND metrics<>'' ORDER BY id DESC LIMIT 5",
            &[rusqlite::types::Value::Text(key.clone())],
        )?;
        for r in rows {
            let m = r.get("metrics").and_then(Value::as_str).and_then(|s| serde_json::from_str::<Value>(s).ok());
            if let Some(nb) = m.as_ref().and_then(|m| m.get("normal_bytes")).and_then(Value::as_i64).filter(|n| *n != 0) {
                return Ok(Some(nb));
            }
        }
        Ok(None)
    })
    .ok()
    .and_then(|(_, v)| v);
    if let Some(n) = from_trials {
        return n;
    }
    match output_path.filter(|p| p.is_file()) {
        Some(p) => std::fs::metadata(p).map(|m| m.len() as i64).unwrap_or(0),
        None => 0,
    }
}

/// 出力の形式から決まる、CSV の見出し読みの設定（read_header_names へ渡す job）。
pub fn csv_job() -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("output_format".into(), json!("csv"));
    m
}
