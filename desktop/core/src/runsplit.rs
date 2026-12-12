//! 次に本番で実行したら、どの形で取るのか（lib/navi_web.py の run_split_state。app.py の plan_run_split・pick_split_plan・runtime_split_view）。
//!   POST /api/run-split-state … 判定だけを返す（サーバーへは問い合わせない）。保存済みの控え（列定義・分け方の割り当て）を読むだけ。
//!
//! 判定の順: 集計表なら使わない → 共通設定で使わない設定か → この対象が使わない設定か → ラインの数 → XLSX → 列定義の控え →
//! 同じ名前の列 → 保存済みの割り当て（RNE が更新されていないか・列の顔ぶれ・分け方・ラインの数・速さの基準）→ 割り当ての中身が揃っているか。
//! どこで止まっても、その理由の文を返す（画面はそのまま並べる）。

use crate::config::{self, Pass};
use crate::http::{Ask, Reply};
use crate::releasepub::body_object;
use crate::rnemaster::{
    int_or_zero, load_column_cache, load_split_plans, normalize_shape, pick_job, pick_job_failed, plan_view, shape_label, sort_by_speed,
    truthy,
};
use crate::routes::Core;
use crate::{naming, pyish, rnelayout, runs};
use rusqlite::Connection;
use serde_json::{json, Map, Value};

type R<T> = Result<T, Pass>;

/// 同時に使えるライン数の既定（app.PARALLEL_LINES_DEFAULT）。
const PARALLEL_LINES_DEFAULT: i64 = 12;
/// 分け方の名前（app.SPLIT_SHAPE_LABEL。並びも同じ）。
const SHAPE_LABELS: [(&str, &str); 4] = [("auto", "自動（実測で速かった形）"), ("column", "列分割"), ("row", "行分割"), ("grid", "行×列")];

/// normalize_split_mode（動作＝いつ使うか）。
fn normalize_mode(v: Option<&Value>) -> String {
    let t = pyish::strip(&pyish::text_or_empty(v)).to_lowercase();
    if ["auto", "force", "race", "off"].contains(&t.as_str()) {
        t
    } else {
        "auto".into()
    }
}

fn settings_of(cfg: &Map<String, Value>) -> Map<String, Value> {
    cfg.get("settings").and_then(Value::as_object).cloned().unwrap_or_default()
}

/// `float(settings.get('split_min_speedup', 1.05) or 1.05)`。
fn min_speedup(s: &Map<String, Value>) -> R<f64> {
    match s.get("split_min_speedup") {
        None => Ok(1.05),
        Some(v) if !pyish::truthy(v) => Ok(1.05),
        Some(v) => v.as_f64().or_else(|| pyish::text_or_empty(Some(v)).trim().parse().ok()).ok_or(Pass),
    }
}

/// crosstab_split_reason（集計表なら、分割を使えない理由）。
pub(crate) fn crosstab_reason(rp: &str) -> R<String> {
    match rnelayout::read_layout(rp)? {
        Some(lay) if lay.crosstab => Ok(format!(
            "集計表（表頭: {}）は見出しが段になり、表頭のカテゴリも片ごとに揃う保証が無いため、分割しません",
            lay.head.join("／")
        )),
        _ => Ok(String::new()),
    }
}

/// duplicate_columns（同じ名前が 2 回以上現れる列の名前。現れた順）。字でない列名は Python の読み方が決まらないので回す。
pub(crate) fn duplicate_names(columns: &[Value]) -> R<Vec<String>> {
    let mut seen: Vec<(String, usize)> = Vec::new();
    for c in columns {
        let Value::String(name) = c else { return Err(Pass) };
        match seen.iter_mut().find(|(n, _)| n == name) {
            Some((_, k)) => *k += 1,
            None => seen.push((name.clone(), 1)),
        }
    }
    Ok(seen.into_iter().filter(|(_, k)| *k > 1).map(|(n, _)| n).collect())
}

fn speed(p: &Map<String, Value>) -> f64 {
    p.get("observed_speedup").and_then(Value::as_f64).unwrap_or(0.0)
}

/// pick_split_plan（使える割り当てを 1 つ選ぶ。無ければ理由）。
fn pick_plan(
    plans: &[Map<String, Value>],
    columns: &[Value],
    max_parts: i64,
    min_speedup: Option<f64>,
    shape: &str,
) -> R<Result<Map<String, Value>, String>> {
    if plans.is_empty() {
        return Ok(Err("確認済みの割り当てがありません（影実行で結果の一致を確認すると保存されます）".into()));
    }
    let fresh: Vec<&Map<String, Value>> = plans.iter().filter(|p| !truthy(p.get("stale"))).collect();
    if fresh.is_empty() {
        return Ok(Err("RNEが更新されたため、保存済みの割り当ては使えません".into()));
    }
    let cols_of = |p: &Map<String, Value>| -> Vec<Value> { p.get("columns").and_then(Value::as_array).cloned().unwrap_or_default() };
    let mut same: Vec<&Map<String, Value>> = fresh.iter().copied().filter(|p| cols_of(p) == columns).collect();
    if same.is_empty() {
        return Ok(Err(format!("列の顔ぶれが当時と違います（保存時 {}列 / 現在 {}列）", cols_of(fresh[0]).len(), columns.len())));
    }
    if shape != "auto" {
        let want: Vec<&Map<String, Value>> =
            same.iter().copied().filter(|p| p.get("mode").and_then(Value::as_str) == Some(shape)).collect();
        if want.is_empty() {
            let mut have: Vec<String> = Vec::new();
            for p in &same {
                let row = p.get("row").and_then(Value::as_object).cloned().unwrap_or_default();
                let label = shape_label(&pyish::text_or_empty(p.get("mode")), int_or_zero(p.get("parts"))?, int_or_zero(row.get("parts"))?);
                if !have.contains(&label) {
                    have.push(label);
                }
            }
            have.sort();
            let name = SHAPE_LABELS.iter().find(|(k, _)| *k == shape).map_or(shape, |(_, l)| *l);
            return Ok(Err(format!("「{name}」の裏付けがありません（確認済みなのは {}）", have.join("、"))));
        }
        same = want;
    }
    let part = |p: &Map<String, Value>| p.get("parts").and_then(Value::as_i64).unwrap_or(0);
    let mut fits: Vec<&Map<String, Value>> = same.iter().copied().filter(|p| part(p) <= max_parts.max(1)).collect();
    if fits.is_empty() {
        let least = same.iter().map(|p| part(p)).min().unwrap_or(0);
        return Ok(Err(format!("保存済みは{least}片以上ですが、使えるラインは{max_parts}本です")));
    }
    if let Some(gate) = min_speedup {
        let fast: Vec<&Map<String, Value>> = fits.iter().copied().filter(|p| speed(p) >= gate).collect();
        if fast.is_empty() {
            let got = fits.iter().map(|p| speed(p)).fold(f64::NEG_INFINITY, f64::max);
            return Ok(Err(format!("保存済みの割り当ては速さの基準に届いていません（実測 {got:.2}倍 / 基準 {gate:.2}倍）")));
        }
        fits = fast;
    }
    // 速さが大きいもの、同じなら片数が大きいもの。それでも同じなら先に出たもの（max は最初の最大を返す）
    let mut best = fits[0];
    for p in &fits[1..] {
        if (speed(p), part(p) as f64) > (speed(best), part(best) as f64) {
            best = p;
        }
    }
    Ok(Ok(best.clone()))
}

/// plan_run_split（本番の実行を分割で取るかどうか。取るなら割り当て、取らないなら理由）。
#[allow(clippy::too_many_arguments)]
pub(crate) fn plan_run_split(
    core: &Core,
    conn: &Connection,
    rp: &str,
    job: &Map<String, Value>,
    cfg: &Map<String, Value>,
    fmt: &str,
    budget: i64,
) -> R<(Option<Map<String, Value>>, String)> {
    let mode = normalize_mode(job.get("split_mode"));
    let mut shape = normalize_shape(job.get("split_shape").unwrap_or(&Value::Null));
    let why = crosstab_reason(rp)?;
    if !why.is_empty() {
        return Ok((None, why));
    }
    let s = settings_of(cfg);
    if s.get("split_run_enabled").is_some_and(|v| !pyish::truthy(v)) {
        return Ok((None, "共通設定で分割を使わない設定です".into()));
    }
    if mode == "off" {
        return Ok((None, "この対象は分割を使わない設定です".into()));
    }
    let need = if mode == "race" { 3 } else { 2 };
    if budget < need {
        return Ok((
            None,
            if mode == "race" {
                format!("競争には最低{need}本のラインが要りますが、いまは{budget}本です")
            } else {
                format!("同時に使えるラインが{budget}本しかありません")
            },
        ));
    }
    if fmt == "xlsx" && mode != "force" && mode != "race" {
        return Ok((None, "XLSXはAPIが直接書き出す方が速いため、自動では分割しません（常に分割を選ぶと分割します）".into()));
    }
    let key = runs::rne_key(rp);
    let sig = runs::rne_signature(rp);
    let Some(cached) = load_column_cache(conn, rp, &key, &sig)? else { return Ok((None, "列定義がまだありません".into())) };
    if truthy(cached.get("stale")) {
        return Ok((None, "RNEが更新されています。もう一度実行すると列定義が取り直されます".into()));
    }
    let columns: Vec<Value> = cached.get("columns").and_then(Value::as_array).cloned().unwrap_or_default();
    let dupes = duplicate_names(&columns)?;
    let mut dupe_note = String::new();
    if !dupes.is_empty() {
        let names =
            format!("{}{}", dupes.iter().take(3).cloned().collect::<Vec<_>>().join("、"), if dupes.len() > 3 { "ほか" } else { "" });
        if shape == "column" || shape == "grid" {
            return Ok((None, format!("同じ名前の列があります（{names}）。列名で担当を決める形なので、この分け方は使えません")));
        }
        dupe_note = format!("同じ名前の列があります（{names}）。列を使う形は成立しないため、行分割だけを見ます");
        shape = "row".into();
    }
    let room = if mode == "race" { budget - 1 } else { budget };
    let gate = if mode == "race" || mode == "force" { None } else { Some(min_speedup(&s)?) };
    let plans = load_split_plans(conn, &key, &sig)?;
    let chosen = match pick_plan(&plans, &columns, room, gate, &shape)? {
        Ok(p) => p,
        Err(why) => return Ok((None, if dupe_note.is_empty() { why } else { format!("{dupe_note} → {why}") })),
    };
    let kind = text(chosen.get("mode"));
    if kind != "row" {
        let plan_len = match chosen.get("plan") {
            Some(Value::Array(a)) => a.len(),
            Some(Value::Object(m)) => m.len(),
            _ => return Err(Pass),
        };
        if plan_len < 2 || !truthy(chosen.get("keys")) {
            return Ok((None, "保存済みの割り当てが不完全です".into()));
        }
    }
    if kind == "row" || kind == "grid" {
        let rowspec = chosen.get("row").and_then(Value::as_object).cloned().unwrap_or_default();
        if int_or_zero(rowspec.get("parts"))? < 2 {
            return Ok((None, "保存済みの行の割り当てが不完全です".into()));
        }
        if !truthy(rowspec.get("axis_name")) {
            return Ok((None, "保存済みの行の軸が分かりません".into()));
        }
    }
    let row_parts = int_or_zero(chosen.get("row").and_then(Value::as_object).and_then(|r| r.get("parts")))?;
    core.log(&format!(
        "SPLIT_RUN_PLAN line= job={} rne={rp} 形={} 片数={} 動作={mode} 指定={shape} budget={budget} 裏付け={}倍({}) 軸={}",
        text(job.get("name")),
        shape_label(
            &kind,
            chosen
                .get("plan")
                .and_then(Value::as_array)
                .map(Vec::len)
                .filter(|n| *n > 0)
                .map_or_else(|| int_or_zero(chosen.get("parts")), |n| Ok(n as i64))?,
            row_parts
        ),
        text(chosen.get("parts")),
        if speed(&chosen) != 0.0 { format!("{:.2}", speed(&chosen)) } else { "-".into() },
        text(chosen.get("proven_at")),
        Some(text(chosen.get("row").and_then(Value::as_object).and_then(|r| r.get("axis_name"))))
            .filter(|x| !x.is_empty())
            .unwrap_or_else(|| "-".into())
    ));
    Ok((Some(chosen), String::new()))
}

fn text(v: Option<&Value>) -> String {
    pyish::text_or_empty(v)
}

/// runtime_split_view（「次に実行したらどうなるか」を 1 か所に）。
pub(crate) fn runtime_view(
    conn: &Connection,
    rp: &str,
    job: &Map<String, Value>,
    cfg: &Map<String, Value>,
    chosen: Option<&Map<String, Value>>,
    why: &str,
    budget: i64,
) -> R<Value> {
    let key = runs::rne_key(rp);
    let sig = runs::rne_signature(rp);
    let mut plans = load_split_plans(conn, &key, &sig)?;
    sort_by_speed(&mut plans);
    let row = chosen.and_then(|c| c.get("row")).and_then(Value::as_object).cloned().unwrap_or_default();
    let how = match chosen {
        Some(c) => shape_label(&text(c.get("mode")), int_or_zero(c.get("parts"))?, int_or_zero(row.get("parts"))?),
        None => String::new(),
    };
    let saved: Vec<Value> = plans.iter().map(|p| plan_view(p, chosen)).collect::<R<_>>()?;
    let from = |k: &str, d: Value| chosen.and_then(|c| c.get(k)).cloned().unwrap_or(d);
    Ok(json!({
        "mode": normalize_mode(job.get("split_mode")), "shape": normalize_shape(job.get("split_shape").unwrap_or(&Value::Null)),
        "budget": budget, "active": chosen.is_some(), "reason": why, "shape_used": from("mode", json!("")), "how": how,
        "pieces": from("parts", json!(0)), "parts": from("parts", json!(0)),
        "axis": row.get("axis_name").cloned().unwrap_or(json!("")), "axis_seconds": row.get("axis_seconds").cloned().unwrap_or(Value::Null),
        "proven_at": from("proven_at", json!("")), "observed_speedup": from("observed_speedup", Value::Null),
        "saved": saved, "shapes": SHAPE_LABELS.iter().map(|(k, v)| json!({"id": k, "label": v})).collect::<Vec<_>>(),
        "min_speedup": min_speedup(&settings_of(cfg))?
    }))
}

/// POST /api/run-split-state
pub(crate) fn post_state(core: &Core, ask: &Ask, _: &[String]) -> Reply {
    state(core, ask).unwrap_or_else(|_| Reply::pass())
}

fn state(core: &Core, ask: &Ask) -> R<Reply> {
    let data = body_object(ask)?;
    let (_, out) = config::read_with(core, |cfg, conn| {
        let Some(mut job) = pick_job(cfg, &data)? else { return Ok(None) };
        // 画面で選び直した直後でも、その設定で判定できるようにする（保存前でも見える）
        if truthy(data.get("split_mode")) {
            job.insert("split_mode".into(), json!(normalize_mode(data.get("split_mode"))));
        }
        if truthy(data.get("split_shape")) {
            job.insert("split_shape".into(), json!(normalize_shape(data.get("split_shape").unwrap_or(&Value::Null))));
        }
        let rp = config::rne_path(core, &job, cfg).ok_or(Pass)?;
        let s = settings_of(cfg);
        let lines = match s.get("api_parallel_lines") {
            None => PARALLEL_LINES_DEFAULT,
            Some(v) if !pyish::truthy(v) => PARALLEL_LINES_DEFAULT,
            Some(v) => match pyish::int_opt(v) {
                Ok(Some(i)) => i,
                _ => return Err(Pass),
            },
        };
        let budget = lines.max(1);
        let fmt = naming::normalize_output_format(job.get("output_format"), job.get("output_file"));
        let (chosen, why) = plan_run_split(core, conn, &rp, &job, cfg, fmt, budget)?;
        let view = runtime_view(conn, &rp, &job, cfg, chosen.as_ref(), &why, budget)?;
        Ok(Some((rp, job, view, why)))
    })?;
    let Some((rp, job, view, why)) = out else { return Ok(pick_job_failed()) };
    core.log(&format!(
        "RUN_SPLIT_STATE job={} 形={} 動作={} 指定={} → {}（{}）",
        text(job.get("name")),
        Some(text(view.get("shape_used"))).filter(|x| !x.is_empty()).unwrap_or_else(|| "-".into()),
        text(view.get("mode")),
        text(view.get("shape")),
        Some(text(view.get("how"))).filter(|x| !x.is_empty()).unwrap_or_else(|| "分割しない".into()),
        if why.is_empty() { "裏付けあり".to_string() } else { why }
    ));
    Ok(Reply::json(200, &json!({"ok": true, "rne": rp, "job": job.get("name").cloned().unwrap_or(Value::Null), "runtime_split": view})))
}
