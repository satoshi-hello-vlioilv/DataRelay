//! 値ごとに分ける取り方（並列）の親の側と、値ごとの結果のまとめ（app.py の _variants_in_parallel・_variants_result・_variant_item・_variant_state。段 N4-15）。
//!
//! 値ごとに別のワーカーを起こし、それぞれ表側をその値だけに絞って問い合わせる。各ワーカーは、まとめて 1 回と同じ道を値 1 つで通る
//! （条件の外し方・絞り方・手元での振り分け・公開は同じなので、取り方を変えても出るファイルは同じ）。ワーカーはこの段では Python のワーカー。
//! 同時に動かす数は、この対象に回せるライン数（_split_budget）まで。
//! 進み具合は `Line`（画面の行へ書く入口。update_parallel_line）へ渡す。まだ実行から呼ばれない。
use crate::racers::{RacerSpec, Run, Tick};
use crate::routes::Core;
use crate::{naming, pyish, variantsplit};
use serde_json::{json, Map, Value};
use std::path::Path;

/// 画面の行へ進み具合を書く入口（update_parallel_line の、この段が使う項目）。
pub struct LineUpdate<'a> {
    pub state: &'a str,
    pub percent: f64,
    pub phase: Option<&'a str>,
    pub detail: &'a str,
    pub elapsed: Option<f64>,
    pub variants: Vec<Value>,
}

pub type Line<'a> = &'a dyn Fn(&LineUpdate);

fn round1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

fn num(v: Option<&Value>) -> f64 {
    v.and_then(Value::as_f64).unwrap_or(0.0)
}

/// 進み具合に載せる値 1 つぶん（_variant_item）。state: ok（作成済み）・ng（失敗）・run（作成中）・wait（待ち）。
pub fn variant_item(value: &str, state: &str, percent: f64, rows: Option<i64>, error: &str) -> Value {
    json!({"value": value, "state": state, "percent": round1(percent.clamp(0.0, 100.0)), "rows": rows, "error": error.chars().take(120).collect::<String>()})
}

/// 途中の状態の文字（_variant_state）。『完了』『失敗』は入れない（一覧の行が、その文字で終わった・失敗したと受け取るため）。
pub fn variant_state(items: &[Value]) -> String {
    format!("ファイル {}/{} 済", items.iter().filter(|x| x["state"] == "ok").count(), items.len())
}

fn items_of(results: &[Value]) -> Vec<Value> {
    results
        .iter()
        .map(|r| {
            let ok = r.get("ok").is_some_and(pyish::truthy);
            variant_item(
                &pyish::text_or_empty(r.get("value")),
                if ok { "ok" } else { "ng" },
                100.0,
                r.get("rows").and_then(Value::as_i64),
                &pyish::text_or_empty(r.get("error")),
            )
        })
        .collect()
}

/// 値ごとの結果をまとめ、最後の状態（完了・一部失敗）を 1 回だけ出す（_variants_result）。
#[allow(clippy::too_many_arguments)]
pub fn variants_result(
    job: &Map<String, Value>,
    results: &[Value],
    note: &Map<String, Value>,
    rp: &str,
    fmt: &str,
    cols: i64,
    total: f64,
    line: Line,
    metrics: &Map<String, Value>,
) -> Map<String, Value> {
    let name = pyish::text_or_empty(job.get("name"));
    let mut text = variantsplit::summary(results);
    let ok = !results.is_empty() && results.iter().all(|x| x.get("ok").is_some_and(pyish::truthy));
    let s = |k: &str| pyish::text_or_empty(note.get(k));
    if !s("restrict_error").is_empty() {
        text.push_str(&format!(
            " / サーバー側では絞れず全部の値を取りました（{}）",
            s("restrict_error").chars().take(80).collect::<String>()
        ));
    }
    if note.get("relax_unsure").is_some_and(pyish::truthy) {
        text.push_str(&format!(" / {}", s("relax_unsure")));
    }
    if let Some(b) = note.get("blank").filter(|v| pyish::truthy(v)).and_then(Value::as_i64) {
        text.push_str(&format!(" / 値が空の行 {}件はどのファイルにも入れていません", group3(b)));
    }
    line(&LineUpdate {
        state: if ok { "完了" } else { "一部失敗" },
        percent: 100.0,
        phase: None,
        detail: &text.chars().take(160).collect::<String>(),
        elapsed: Some(round1(total)),
        variants: items_of(results),
    });
    let first =
        results.iter().find(|x| x.get("ok").is_some_and(pyish::truthy)).map(|x| pyish::text_or_empty(x.get("target"))).unwrap_or_default();
    let okrows: i64 =
        results.iter().filter(|x| x.get("ok").is_some_and(pyish::truthy)).map(|x| x.get("rows").and_then(Value::as_i64).unwrap_or(0)).sum();
    let published =
        results.iter().filter(|x| x.get("ok").is_some_and(pyish::truthy)).all(|x| x.get("published").is_some_and(pyish::truthy));
    let pending: Vec<String> =
        results.iter().filter(|x| x.get("pending").is_some_and(pyish::truthy)).map(|x| pyish::text_or_empty(x.get("pending"))).collect();
    let mut base = Map::new();
    base.insert("job".into(), json!(name));
    base.insert("elapsed".into(), json!(total));
    base.insert("rows".into(), json!(okrows));
    base.insert("columns".into(), json!(cols));
    base.insert("target".into(), json!(first));
    base.insert("variant_results".into(), json!(results));
    base.insert("variant_note".into(), json!(note));
    base.insert("rne_path".into(), json!(rp));
    base.insert("format".into(), json!(fmt));
    base.insert("published".into(), json!(published));
    base.insert("pending".into(), json!(pending.join("・")));
    for (k, v) in metrics {
        base.insert(k.clone(), v.clone());
    }
    if ok {
        base.insert("ok".into(), json!(true));
        base.insert("result".into(), json!(format!("{name}: {text} / {total:.1}秒")));
    } else {
        base.insert("ok".into(), json!(false));
        base.insert("error".into(), json!(text));
    }
    base
}

/// f'{n:,}'（3 桁区切り）。
fn group3(n: i64) -> String {
    let s = n.abs().to_string();
    let mut out = String::new();
    for (k, c) in s.chars().enumerate() {
        if k > 0 && (s.len() - k).is_multiple_of(3) {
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

/// 時間制限（秒）。設定の「ワーカーの応答待ち（分）」。0 以下なら 7 日（実質、無期限）。
fn timeout_of(cfg: &Map<String, Value>) -> i64 {
    let minutes = cfg.get("settings").and_then(|s| s.get("api_worker_timeout_minutes")).map_or(120.0, |v| {
        if pyish::truthy(v) {
            v.as_f64().unwrap_or(120.0)
        } else {
            0.0
        }
    });
    if minutes > 0.0 {
        (minutes * 60.0) as i64
    } else {
        7 * 24 * 3600
    }
}

/// 値ごとに別のワーカーを起こして問い合わせる親（_variants_in_parallel）。Python と同じ答えにならないとき（結果が JSON の物でない・起こせない）は Err。
#[allow(clippy::too_many_arguments)]
pub fn variants_in_parallel(
    core: &Core,
    run: &Run,
    job: &Map<String, Value>,
    parts: &[Map<String, Value>],
    ov: &Map<String, Value>,
    job_index: i64,
    total_jobs: i64,
    cfg: &Map<String, Value>,
    user: &str,
    server: &str,
    backup: &str,
    line_name: &str,
    rp: &str,
    rust_exe: Option<&Path>,
    cancelled: &dyn Fn() -> bool,
    line: Line,
) -> Result<Map<String, Value>, String> {
    let started = std::time::Instant::now();
    let n = parts.len();
    let name = pyish::text_or_empty(job.get("name"));
    let limit =
        job.get("_split_budget").filter(|v| pyish::truthy(v)).and_then(Value::as_i64).unwrap_or(1).clamp(1, n.max(1) as i64) as usize;
    let fmt = naming::normalize_output_format(job.get("output_format"), job.get("output_file"));
    let value_of = |one: &Map<String, Value>| pyish::text_or_empty(one.get("_variant_value"));
    let specs: Vec<RacerSpec> = parts
        .iter()
        .enumerate()
        .map(|(k, one)| {
            let value = value_of(one);
            let mut ovk = ov.clone();
            ovk.insert("values".into(), json!([value]));
            let mut jobk = one.clone();
            jobk.insert("_cond_override".into(), Value::Object(ovk));
            jobk.insert("_variant_parts".into(), json!([one]));
            let work = run.work.join(format!("part{k}")).join("work");
            let mut payload = json!({"job": jobk, "job_index": job_index, "total_jobs": total_jobs, "cfg": cfg, "user": user, "server": server,
                                     "dde_work": work.to_string_lossy(), "backup": backup});
            // Rust のワーカーが親のときは、値ごとの子も Rust のワーカー（同じ実行ファイル）で起こす
            if let Some(exe) = rust_exe {
                payload["program"] = json!(run.program_root.to_string_lossy());
                payload["rust_worker"] = json!(exe.to_string_lossy());
            }
            RacerSpec { index: k as i64, label: format!("{line_name} · {value}"), group: String::new(), payload }
        })
        .collect();
    let waits: Vec<Value> = parts.iter().map(|o| variant_item(&value_of(o), "wait", 0.0, None, "")).collect();
    line(&LineUpdate {
        state: &variant_state(&waits),
        percent: 0.0,
        phase: Some("session"),
        detail: &format!("{n}値を {limit}本ずつ並列で問い合わせます"),
        elapsed: None,
        variants: waits,
    });
    core.log(&format!(
        "VARIANTS_PARALLEL line={line_name} job={name} values={} limit={limit} timeout={}s",
        pyish::py_str(ov.get("values").unwrap_or(&Value::Null)),
        timeout_of(cfg)
    ));
    let value_by_label: Vec<(String, String)> = specs.iter().zip(parts).map(|(s, o)| (s.label.clone(), value_of(o))).collect();
    let tick = |el: f64, st: &[Tick]| {
        let mut items = vec![];
        let mut running = vec![];
        for x in st {
            let v = value_by_label.iter().find(|(l, _)| l == x.label).map(|(_, v)| v.clone()).unwrap_or_default();
            if x.done {
                let r = x.result;
                let got = r.and_then(|m| m.get("variant_results")).and_then(Value::as_array).and_then(|a| a.first()).cloned();
                let ok = r.is_some_and(|m| m.get("ok").is_some_and(pyish::truthy))
                    && got.as_ref().is_some_and(|g| g.get("ok").is_some_and(pyish::truthy));
                let rows = got.as_ref().and_then(|g| g.get("rows")).and_then(Value::as_i64);
                let err = if ok { String::new() } else { pyish::text_or_empty(r.and_then(|m| m.get("error"))) };
                items.push(variant_item(&v, if ok { "ok" } else { "ng" }, 100.0, rows, &err));
            } else if x.started {
                let pct = x.status.get("percent").filter(|p| pyish::truthy(p)).and_then(Value::as_f64).unwrap_or(0.0);
                items.push(variant_item(&v, "run", pct, None, ""));
                let st_text = x
                    .status
                    .get("state")
                    .filter(|s| pyish::truthy(s))
                    .map(|s| pyish::text_or_empty(Some(s)))
                    .unwrap_or_else(|| "開始".into());
                running.push(format!("{v} {st_text}"));
            } else {
                items.push(variant_item(&v, "wait", 0.0, None, ""));
            }
        }
        let pct = items
            .iter()
            .map(|x| match x["state"].as_str() {
                Some("run") => num(x.get("percent")),
                Some("ok") | Some("ng") => 100.0,
                _ => 0.0,
            })
            .sum::<f64>()
            / items.len().max(1) as f64;
        let detail = if running.is_empty() {
            "次の値を準備中".to_string()
        } else {
            format!("{}本同時 · {}", running.len(), running.join("・"))
        };
        line(&LineUpdate {
            state: &variant_state(&items),
            percent: round1(pct),
            phase: Some("execute"),
            detail: &detail.chars().take(160).collect::<String>(),
            elapsed: Some(round1(el)),
            variants: items,
        });
    };
    let run2 = Run { limit: Some(limit), timeout: timeout_of(cfg), ..*run };
    let done = run2.run(&specs, &|_| false, cancelled, Some(&tick));
    let _ = std::fs::remove_dir_all(run.work);
    let done = done?;
    let mut results: Vec<Value> = vec![];
    let mut note = Map::new();
    for k in ["relax", "restrict", "restrict_error"] {
        note.insert(k.into(), json!(""));
    }
    let mut cols = 0i64;
    for (spec, (r, one)) in specs.iter().zip(done.iter().zip(parts)) {
        let _ = spec;
        let value = value_of(one);
        let got = r.get("variant_results").and_then(Value::as_array).and_then(|a| a.first()).filter(|g| pyish::truthy(g)).cloned();
        results.push(got.unwrap_or_else(|| {
            let e = r.get("error").filter(|v| pyish::truthy(v)).map(|v| pyish::text_or_empty(Some(v))).unwrap_or_else(|| "結果を受け取れませんでした".into());
            json!({"value": value, "ok": false, "rows": 0, "target": "", "published": false, "pending": "", "unchanged": false, "checked": false, "error": e})
        }));
        for k2 in ["relax", "restrict", "restrict_error"] {
            let v = r.get("variant_note").and_then(|n| n.get(k2)).filter(|v| pyish::truthy(v)).cloned();
            if let Some(v) = v {
                if !note.get(k2).is_some_and(pyish::truthy) {
                    note.insert(k2.into(), v);
                }
            }
        }
        if cols == 0 {
            cols = r.get("columns").filter(|v| pyish::truthy(v)).and_then(Value::as_i64).unwrap_or(0);
        }
        let last = results.last().cloned().unwrap_or(Value::Null);
        core.log(&format!(
            "VARIANT_RESULT line={line_name} job={name} value={value} ok={} rows={} error={}",
            pyish::py_str(last.get("ok").unwrap_or(&Value::Null)),
            pyish::py_str(last.get("rows").unwrap_or(&Value::Null)),
            pyish::py_str(last.get("error").unwrap_or(&Value::Null))
        ));
    }
    let max = |k: &str| done.iter().map(|r| num(r.get(k))).fold(0.0, f64::max);
    let mut metrics = Map::new();
    metrics.insert("execute_seconds".into(), json!(round2(max("execute_seconds"))));
    metrics.insert("save_seconds".into(), json!(round2(max("save_seconds"))));
    metrics.insert("query_rows".into(), json!(done.iter().map(|r| r.get("query_rows").and_then(Value::as_i64).unwrap_or(0)).sum::<i64>()));
    metrics.insert("variant_method".into(), json!("parallel"));
    metrics.insert("variant_lines".into(), json!(limit));
    Ok(variants_result(job, &results, &note, rp, fmt, cols, started.elapsed().as_secs_f64(), line, &metrics))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_limit_comes_from_the_setting_in_minutes() {
        let t = |v: Value| timeout_of(v.as_object().unwrap_or(&Map::new()));
        assert_eq!(t(json!({})), 7200, "既定は 120 分");
        assert_eq!(t(json!({"settings": {"api_worker_timeout_minutes": 30}})), 1800);
        assert_eq!(t(json!({"settings": {"api_worker_timeout_minutes": 0.5}})), 30);
        assert_eq!(t(json!({"settings": {"api_worker_timeout_minutes": 0}})), 7 * 24 * 3600, "0 は無期限（7 日）");
        assert_eq!(t(json!({"settings": {"api_worker_timeout_minutes": -5}})), 7 * 24 * 3600);
    }
}
