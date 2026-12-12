//! 影実行（分け方を試す）の本体（lib/navi_split.py の _split_trial_run）。
//!
//! 列分割・行分割・行×列を影で動かし、分割なしの結果と 1 行ずつ突き合わせて、速さと一致を記録する。既存の出力ファイルには一切触れない。
//! 速さと一致の両方を満たしたときだけ、その割り当てを実運用の判断材料として保存する。
//!
//!   1) 分割なし（基準）を測る / 保存済みの基準を使う   2) 分けて並列に実行する（片ごとに別プロセスのワーカー。racers）
//!   3) 1 本に結合する（splitmerge）                   4) 基準と突き合わせる（splitfiles::compare_csv_content）
//!
//! 進み具合は splitbatch.rs の状態へ書く。Python と同じ答えの辞書を返し、ファイルの置き場・記録の文・数の丸めも Python に合わせる。
//! Python と違うのは、途中で Rust では決められない形に出会ったとき: 影実行は途中から Python へ回せないので、その場で失敗の答えにする。

use crate::config::{self, Pass};
use crate::racers::{RacerSpec, Run, Tick};
use crate::routes::Core;
use crate::splitbatch::{self, PartState};
use crate::splitfiles::{
    axis_skew, compare_csv_content, csv_job, plan_column_split, record_split_trial, save_split_baseline, save_split_plan,
    split_expected_bytes, split_expected_share, split_how_label, split_shape_label,
};
use crate::splitmerge::{self, MergeErr, PartSpec};
use crate::splitmodel::{
    headroom_of, pick_anchor_columns, predict_split_gain, recommend_split_parts, round_n, split_payload_profile, split_transfer_ratio,
    Timing, Trial, Weights,
};
use crate::splitrun::{payload_of, Env};
use crate::{
    axisblock, axisnow, axisplan, inspectroutes, inspectrun, joinplan, pyish, rnemaster, rowaxis, rowplan, runs, runsplit, schedule,
    splitdata, splittrial,
};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::time::Instant;

type M = Map<String, Value>;

fn text(v: Option<&Value>) -> String {
    pyish::text_or_empty(v)
}

fn truthy(v: Option<&Value>) -> bool {
    v.is_some_and(pyish::truthy)
}

fn num(v: Option<&Value>) -> f64 {
    v.and_then(Value::as_f64).unwrap_or(0.0)
}

fn is_file(p: &str) -> bool {
    std::fs::metadata(p).map(|m| m.is_file()).unwrap_or(false)
}

fn mk(kv: Vec<(&str, Value)>) -> M {
    kv.into_iter().map(|(k, v)| (k.to_string(), v)).collect()
}

fn fail(msg: impl Into<String>) -> M {
    mk(vec![("ok", json!(false)), ("error", json!(msg.into()))])
}

fn f2(x: f64) -> String {
    format!("{x:.2}")
}

/// 影実行 1 本。Python の `_split_trial_run(data, c, job)` と同じ辞書を返す。
pub fn run(env: &Env, data: &M, cfg: &M, job: &M) -> M {
    match inner(env, data, cfg, job) {
        Ok(m) => m,
        Err(e) => {
            env.core.log(&format!("SPLIT_TRIAL_FAILED rne={} {e}", config::rne_path(env.core, job, cfg).unwrap_or_default()));
            fail(e)
        }
    }
}

/// 設定の写しから、いっしょに読んでおく物（影実行の途中で変わらない）。
struct Facts {
    cached: Option<M>,
    trials: Vec<Trial>,
    timing: Option<M>,
    link: Value,
    incompatible: bool,
    blocks: Vec<(String, Value)>,
    reload: Option<f64>,
    runs: Vec<(Value, M)>,
}

fn p<T>(r: Result<T, Pass>) -> Result<T, String> {
    r.map_err(|_| "設定を読めませんでした（Rust では決められない形です）".to_string())
}

fn timing_of(t: &Option<M>) -> Option<Timing> {
    t.as_ref().and_then(|m| Timing::from_json(&Value::Object(m.clone())))
}

#[allow(clippy::too_many_lines)]
fn inner(env: &Env, data: &M, cfg: &M, job: &M) -> Result<M, String> {
    let core = env.core;
    let Some(rp) = config::rne_path(core, job, cfg) else {
        return Ok(fail("RNEパスの解決に失敗しました: RNE の場所を決められません"));
    };
    if !is_file(&rp) {
        let bases = core.bases().ok_or("基準になる場所が分かりません")?;
        let value = if truthy(job.get("rne_path")) { text(job.get("rne_path")) } else { text(job.get("rne")) };
        let folder = crate::naming::text_or(cfg.get("rne_folder"), r".\rne");
        return Ok(fail(bases.missing_message("RNE", &value, Some(&folder))));
    }
    let job_name = text(job.get("name"));
    // 分け方（列/行/行×列）は、どの条件を課すかを決める。いちばん先に確定させる
    let mode = {
        let m = {
            let v = data.get("mode").filter(|v| pyish::truthy(v)).map(pyish::py_str).unwrap_or_else(|| "column".into());
            v.to_lowercase()
        };
        if ["column", "row", "grid"].contains(&m.as_str()) {
            m
        } else {
            "column".to_string()
        }
    };
    let race = truthy(data.get("race"));
    let measure = {
        let v = data.get("measure").filter(|v| pyish::truthy(v)).map(pyish::py_str).unwrap_or_else(|| "both".into()).to_lowercase();
        if race || !["both", "split", "normal"].contains(&v.as_str()) {
            "both".to_string()
        } else {
            v
        }
    };
    // 列の条件を課すのは「実際に列を外すとき」だけ。基準（分割なしを 1 回測るだけ）と行分割は列を 1 本も外さない
    let uses_columns = mode != "row" && measure != "normal";
    let stop = |reason: &str, kw: Vec<(&str, Value)>| -> M {
        core.log(&format!("SPLIT_TRIAL_ABORT rne={rp} job={job_name} mode={mode} 理由={reason}"));
        let mut m = fail(reason);
        for (k, v) in kw {
            m.insert(k.into(), v);
        }
        m
    };
    let why = p(runsplit::crosstab_reason(&rp))?;
    if !why.is_empty() {
        return Ok(stop(&why, vec![]));
    }
    let key = runs::rne_key(&rp);
    let sig = runs::rne_signature(&rp);
    let bases = core.bases().ok_or("基準になる場所が分かりません")?;
    let (_, f) = p(config::read_with(core, |_, conn| {
        Ok(Facts {
            cached: rnemaster::load_column_cache(conn, &rp, &key, &sig)?,
            trials: splitdata::load_split_trials(conn, Some(&key)),
            timing: rnemaster::load_rne_timing(conn, &key)?,
            link: splitdata::split_link_profile(conn, Some(&key))?,
            incompatible: splitdata::split_incompatible(conn, &key),
            blocks: rnemaster::blocked_row_axes(conn, &key)?,
            reload: splittrial::axis_reload_seconds(conn, &key),
            runs: schedule::job_runs(conn)?,
        })
    }))?;
    let settings: M = cfg.get("settings").and_then(Value::as_object).cloned().unwrap_or_default();
    let cached = match &f.cached {
        Some(c) if !truthy(c.get("stale")) && c.get("columns").and_then(Value::as_array).is_some_and(|a| !a.is_empty()) => c,
        _ => return Ok(stop("先に「列の分割可否を調べる」を実行してください（列定義が未取得か、RNEが更新されています）", vec![])),
    };
    let columns_v: Vec<Value> = cached.get("columns").and_then(Value::as_array).cloned().unwrap_or_default();
    let mut columns: Vec<String> = columns_v.iter().map(pyish::py_str).collect();
    let removable: Vec<String> = cached
        .get("classify")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter(|x| truthy(x.get("removable"))).map(|x| text(x.get("name"))).collect())
        .unwrap_or_default();
    // 同名の列が困るのは、列名で担当を決めて列名で突き合わせる列分割のときだけ。行分割は縦に積むだけなので同名でも取り違えない
    let dupes = inspectroutes::duplicate_columns(&columns);
    if !dupes.is_empty() && uses_columns && !truthy(data.get("force")) {
        let names: Vec<String> = dupes.iter().take(10).map(|d| text(d.get("name"))).collect();
        core.log(&format!("SPLIT_TRIAL_DUPLICATES rne={rp} names={}", pyish::py_str(&json!(names))));
        let head: Vec<String> = dupes.iter().take(5).map(|d| format!("{}×{}", text(d.get("name")), pyish::py_str(&d["count"]))).collect();
        return Ok(stop(
            &format!(
                "同じ名前の列が複数あるため、列分割は行えません（{}{}）。列分割は列名で担当を決め、結合でも列名を突き合わせるため、同名の列があると外す対象を取り違えたり、結合で片方が消えたりします。RNE側で列名を分けてから再度お試しください。",
                head.join("、"),
                if dupes.len() > 5 { "ほか" } else { "" }
            ),
            vec![("duplicates", json!(dupes))],
        ));
    }
    if removable.is_empty() && uses_columns {
        return Ok(stop(&format!("分割して取得できる列がありません（{}本すべてが結合キーか必須です）", columns.len()), vec![]));
    }
    let trials = f.trials.clone();
    let mut parts = pyish::int_or(data.get("parts").filter(|v| pyish::truthy(v)), 0).map_err(|_| "分割数を読めません")?;
    // 直近の出力から列ごとのデータ量と埋まり具合を測る。分割数の判断にも使うので先に済ませる
    let output = joinplan::viewer_output_path(core, &bases, job, cfg, &f.runs);
    let mut weights: Option<Weights> = None;
    let mut anchors: Vec<String> = vec![];
    let mut coverage = 0.0;
    if is_file(&output) {
        splitbatch::stage(core, "列の重みを測定中（直近の出力を1回読みます）", "weights", Some(0.0), vec![]);
        let wt = Instant::now();
        match splitdata::column_weights(&output, job, &columns) {
            Ok(Some(w)) => {
                let limit = pyish::int_or(settings.get("split_anchor_limit").filter(|v| pyish::truthy(v)), 3).unwrap_or(3);
                let (a, c) = pick_anchor_columns(&removable, Some(&w), limit);
                core.log(&format!(
                    "COLUMN_WEIGHTS rne={rp} rows={} total_bytes={} anchors={} coverage={coverage:.4} elapsed={:.2}s",
                    w.rows,
                    w.total_bytes,
                    if a.is_empty() { "(なし)".to_string() } else { pyish::py_str(&json!(a)) },
                    wt.elapsed().as_secs_f64(),
                    coverage = c
                ));
                anchors = a;
                coverage = c;
                weights = Some(w);
            }
            Ok(None) => {}
            Err(_) => core.log(&format!("COLUMN_WEIGHTS_FAILED rne={rp} error=Rust では数えられない形です")),
        }
    } else {
        core.log(&format!("COLUMN_WEIGHTS_SKIP rne={rp} 直近の出力ファイルがありません"));
    }
    // 錨が立たない＝担当列がすべて空になる行を防げない。行が落ちると分かっているので実行しない（行分割は列を外さないので無関係）
    if uses_columns && weights.is_some() && anchors.is_empty() && !truthy(data.get("force")) {
        core.log(&format!("SPLIT_NO_ANCHOR rne={rp} coverage={coverage:.4}"));
        return Ok(stop(
            &format!(
                "行をつなぎ留める列（錨）が見つかりませんでした。最も埋まっている列でも全行の{:.1}%しか覆えず、残りの行は担当列がすべて空になるため落ちます。錨を増やしても覆えないため、このRNEの現在の列構成では分割できません。",
                coverage * 100.0
            ),
            vec![("rowset_mismatch", json!(true)), ("anchor_coverage", json!(coverage)), ("no_anchor", json!(true))],
        ));
    }
    let timing = timing_of(&f.timing);
    let headroom = headroom_of(&f.link);
    if parts < 2 {
        let max_parts = pyish::int_or(settings.get("api_parallel_max_lines").filter(|v| pyish::truthy(v)), 4)
            .map_err(|_| "api_parallel_max_lines を読めません")?;
        let got = recommend_split_parts(&columns, &removable, max_parts, &trials, timing.as_ref(), weights.as_ref(), &settings, headroom)
            .ok_or("分割数の推奨を計算できません")?;
        parts = got.0;
        if parts < 2 {
            parts = 2; // 明示的な試行なので、推奨が 1 でも 2 で測る
        }
    }
    let (plan, mut keys) = plan_column_split(&columns, &removable, parts, weights.as_ref(), &anchors);
    if plan.len() < 2 && uses_columns {
        return Ok(stop("この列構成では分割できません", vec![]));
    }
    // 「列を外すと返る行が変わる」のも列分割固有の話
    if uses_columns && f.incompatible && anchors.is_empty() && !truthy(data.get("force")) {
        return Ok(stop(
            "このRNEは、列を外すと返ってくる行そのものが変わることが確認済みです。行をつなぎ留める錨の列も立てられないため、列分割は使えません。直近の出力ファイルがあれば錨を探せます。1回実行してから再度お試しください。",
            vec![("rowset_mismatch", json!(true)), ("known", json!(true))],
        ));
    }
    if keys.is_empty() {
        if uses_columns {
            return Ok(stop("全パートに残る列（結合キー）がないため、結合できません", vec![]));
        }
        // 行分割はどの片も全列を持つ。突き合わせは全列で行えばよく、結合キーは要らない
        keys = columns.clone();
        core.log(&format!(
            "SPLIT_TRIAL_ROW_KEYS rne={rp} 結合キーは使いません（行分割はどの片も全列を持ちます）。突き合わせは全{}列で行います",
            columns.len()
        ));
    }
    // 行分割・行×列の組み合わせ。行の条件を足す
    let mut row_axis: Option<M> = None;
    let mut row_drift = Value::Null;
    let mut row_skew: Option<Value> = None;
    let mut axis_hint: M = M::new();
    let mut axis_seconds = 0.0_f64;
    let axis_choice = rowaxis::row_axis_choice(data, job);
    let row_parts_want =
        pyish::int_or(data.get("row_parts").filter(|v| pyish::truthy(v)), 2).map_err(|_| "row_parts を読めません")?.clamp(2, 8);
    let mut row_parts = row_parts_want;
    let min_gate = splittrial::float_setting(&settings, "split_min_speedup", 1.05).map_err(|_| "split_min_speedup を読めません")?;
    let choice_map: M = mk(vec![("mode", json!(axis_choice.mode)), ("index", json!(axis_choice.index)), ("name", json!(axis_choice.name))]);
    if (mode == "row" || mode == "grid") && measure != "normal" {
        // 行を絞れるのは管理ポイントだけ。「分け方を探す」で読んだ一覧があればそれを目安に使う
        let sv = p(splittrial::load_axis_survey(core, &rp, &key, &sig))?;
        let row_axis_all: Vec<M> = match &sv {
            Some(a) => a.iter().filter_map(|x| x.as_object().cloned()).collect(),
            None => vec![],
        };
        match &sv {
            Some(a) => core
                .log(&format!("SPLIT_TRIAL_AXES_CACHED rne={rp} 軸={}本（下調べを目安に使います。実測は実行直前に読み直します）", a.len())),
            None => core.log(&format!("SPLIT_TRIAL_AXES_SKIP rne={rp} 下調べがないので、実行直前の読み直しだけで進めます")),
        }
        // 軸の決め方は入口で確定させてある（指定が無ければ対象の設定、それも無ければ表側の 1 番目）
        let mut names: Vec<String> = row_axis_all.iter().map(|a| text(a.get("name"))).filter(|n| !pyish::strip(n).is_empty()).collect();
        names.sort();
        names.dedup();
        let scores = p(rowplan::axis_balance_scores(&output, job, &names))?;
        let blocked: rowaxis::Blocked = f
            .blocks
            .iter()
            .map(|(n, v)| (n.clone(), v.get("reason").filter(|x| pyish::truthy(x)).map(pyish::py_str).unwrap_or_default()))
            .collect();
        let (axis, ranked, axis_why) = p(rowaxis::pick_row_axis_by_mode(
            &row_axis_all,
            row_parts,
            &axis_choice.mode,
            axis_choice.index,
            &axis_choice.name,
            &scores,
            &blocked,
        ))?;
        row_axis = axis;
        core.log(&format!("SPLIT_TRIAL_AXIS_MODE rne={rp} 決め方={} → {axis_why}", axis_choice.mode));
        for x in &ranked {
            let (cnt, chars) = p(rowaxis::row_filter_cost(x, row_parts))?;
            core.log(&format!(
                "SPLIT_TRIAL_AXIS 候補 {}#{} {} 型={} 値={} 条件式={cnt}種/約{chars}字 使える={}（{}）",
                text(x.get("location")),
                num(x.get("index")) as i64 + 1,
                text(x.get("name")),
                text(x.get("type_name")),
                pyish::py_str(x.get("category_count").unwrap_or(&Value::Null)),
                truthy(x.get("usable")) && truthy(x.get("enough")),
                text(x.get("reason"))
            ));
        }
        axis_hint = row_axis.clone().unwrap_or_default();
        if let Some(ra) = &row_axis {
            core.log(&format!(
                "SPLIT_TRIAL_AXIS_PICK rne={rp} 軸={}（{} {}番目 / {}）値={} 期間={}",
                text(ra.get("name")),
                text(ra.get("location")),
                num(ra.get("index")) as i64 + 1,
                text(ra.get("type_name")),
                pyish::py_str(ra.get("category_count").unwrap_or(&Value::Null)),
                pyish::py_str(ra.get("period").unwrap_or(&Value::Null))
            ));
            // 走らせる前に、結末が分かっているものを止める。判定は測る画面（options）と同じ axis_option を通す
            let model = p(splittrial::time_model(f.timing.as_ref(), &settings))?;
            let aname = text(ra.get("name"));
            let opt =
                p(splittrial::axis_option(ra, scores.get(&aname), row_parts, model.as_ref(), f.reload.unwrap_or(0.0), min_gate, false))?;
            let fc = opt.get("gain").filter(|g| pyish::truthy(g)).cloned();
            if let Some(g) = &fc {
                core.log(&format!(
                    "SPLIT_TRIAL_AXIS_FORECAST rne={rp} 軸={aname} いちばん多い値={:.0}% {row_parts}分割 → 一番重い片 約{:.0}s 見かけ{:.2}倍 / 軸の読み直し{:.0}sを含めた実力{:.2}倍（分割なし {:.0}s）",
                    num(opt.get("top_share")) * 100.0,
                    num(g.get("heavy_seconds")),
                    num(g.get("speedup")),
                    num(g.get("axis_seconds")),
                    num(g.get("run_speedup")),
                    num(g.get("normal_seconds"))
                ));
            }
            if !truthy(opt.get("usable")) && !truthy(data.get("force")) {
                return Ok(stop(
                    &format!("「{aname}」は{}。別の軸か、別の片数でお試しください。", text(opt.get("why"))),
                    vec![
                        ("forecast", fc.unwrap_or(Value::Null)),
                        ("axis", json!(aname)),
                        ("blank_rows", opt.get("blank_rows").cloned().filter(pyish::truthy).unwrap_or(json!(0))),
                    ],
                ));
            }
        }
    }
    let work = paths_runtime().join(format!("split_trial_{}", core.now().format("%Y%m%d_%H%M%S")));
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    let (user, _pw, server) = inspectrun::navi_login(core, cfg)?;
    core.log(&format!(
        "SPLIT_TRIAL_START rne={rp} job={job_name} mode={} 列{}分割 行{}分割 columns={} removable={} keys={} transfer_ratio={:.2}",
        if measure == "normal" { "normal（分割なしの基準）".to_string() } else { mode.clone() },
        if mode != "row" { plan.len() } else { 1 },
        if mode != "column" { row_parts } else { 1 },
        columns.len(),
        removable.len(),
        keys.len(),
        split_transfer_ratio(&columns, &removable, if mode != "row" { plan.len() as i64 } else { 1 }, None)
    ));
    let out = body(
        env,
        data,
        cfg,
        job,
        &mut Ctx {
            rp: rp.clone(),
            key: key.clone(),
            output: output.clone(),
            mode: mode.clone(),
            measure: measure.clone(),
            race,
            columns: &mut columns,
            removable: &removable,
            keys: &mut keys,
            plan: &plan,
            anchors: &anchors,
            weights: weights.as_ref(),
            trials: &trials,
            timing: &f.timing,
            row_axis: &mut row_axis,
            row_drift: &mut row_drift,
            row_skew: &mut row_skew,
            axis_hint: &axis_hint,
            axis_seconds: &mut axis_seconds,
            axis_choice: &choice_map,
            row_parts: &mut row_parts,
            row_parts_want,
            user: &user,
            server: &server,
            work: &work,
            min_gate,
        },
    );
    // 影実行の中間ファイルは残さない。公開もしていないので、ここで完結させる
    let _ = std::fs::remove_dir_all(&work);
    out
}

fn paths_runtime() -> PathBuf {
    crate::paths::local_root().join("runtime")
}

/// 影実行の途中の持ち物。
struct Ctx<'a> {
    rp: String,
    key: String,
    output: String,
    mode: String,
    measure: String,
    race: bool,
    columns: &'a mut Vec<String>,
    removable: &'a [String],
    keys: &'a mut Vec<String>,
    plan: &'a [Value],
    anchors: &'a [String],
    weights: Option<&'a Weights>,
    trials: &'a [Trial],
    timing: &'a Option<M>,
    row_axis: &'a mut Option<M>,
    row_drift: &'a mut Value,
    row_skew: &'a mut Option<Value>,
    axis_hint: &'a M,
    axis_seconds: &'a mut f64,
    axis_choice: &'a M,
    row_parts: &'a mut i64,
    row_parts_want: i64,
    user: &'a str,
    server: &'a str,
    work: &'a Path,
    min_gate: f64,
}

/// 片を起こして、終わった順に集める（_spawn_racers）。
#[allow(clippy::too_many_arguments)]
fn spawn(
    env: &Env,
    job: &M,
    cfg: &M,
    ctx: &Ctx,
    specs: &[(PartSpec, &str)],
    timeout: i64,
    label: &str,
    expect_bytes: i64,
    expect_seconds: Option<f64>,
    phase: &str,
) -> Result<Vec<M>, String> {
    let racers: Vec<RacerSpec> = specs
        .iter()
        .map(|(s, g)| RacerSpec {
            index: s.index,
            label: s.label.clone(),
            group: (*g).to_string(),
            payload: payload_of(env, job, cfg, ctx.user, ctx.server, s),
        })
        .collect();
    let paths: Vec<String> = specs.iter().map(|(s, _)| s.out_csv.to_string_lossy().to_string()).collect();
    let total = specs.len();
    let core = env.core;
    let on_tick = |elapsed: f64, ticks: &[Tick]| {
        let states: Vec<PartState> =
            ticks.iter().map(|t| PartState { label: t.label.to_string(), done: t.done, status: t.status.clone() }).collect();
        let done = states.iter().filter(|s| s.done).count();
        let (note, label2) = match phase {
            "race" => (format!("{done}/{total}本 完了"), format!("競争中（{total}プロセス同時）")),
            "split" => (format!("{done}/{total}片 完了"), label.to_string()),
            _ => (String::new(), label.to_string()),
        };
        let (eb, es) = if phase == "race" { (expect_bytes, expect_seconds.map(|s| s * 1.6)) } else { (expect_bytes, expect_seconds) };
        splitbatch::tick(core, phase, &label2, &paths, eb, elapsed, es, &note, &states);
    };
    let run = Run { python: env.python, program_root: env.program_root, work: ctx.work, timeout, limit: None };
    run.run(&racers, &|_| false, &|| false, Some(&on_tick))
}

fn spec(index: i64, label: &str, drop: Vec<String>, out_csv: PathBuf) -> PartSpec {
    PartSpec { index, label: label.to_string(), drop, row_axis: None, row_group: None, col_group: None, out_csv }
}

#[allow(clippy::too_many_lines)]
fn body(env: &Env, data: &M, cfg: &M, job: &M, ctx: &mut Ctx) -> Result<M, String> {
    let core = env.core;
    let (rp, mode, measure, race) = (ctx.rp.clone(), ctx.mode.clone(), ctx.measure.clone(), ctx.race);
    let job_name = text(job.get("name"));
    let settings: M = cfg.get("settings").and_then(Value::as_object).cloned().unwrap_or_default();
    // 1) 分割なし。比較の基準であり、所要時間の基準でもある
    let base_csv = ctx.work.join("normal.csv");
    let t = Instant::now();
    let trial_timeout = pyish::int_or(settings.get("split_trial_timeout_seconds").filter(|v| pyish::truthy(v)), 1800)
        .map_err(|_| "split_trial_timeout_seconds を読めません")?;
    let (_, baseline) = p(config::read_with(core, |_, _| splittrial::load_baseline(core, &rp, &ctx.key)))?;
    let col_parts = if mode != "row" { ctx.plan.len() as i64 } else { 1 };
    let normal_spec = |csv: &Path| (spec(0, "分割なし", vec![], csv.to_path_buf()), "normal");
    let expect_bytes = split_expected_bytes(core, &rp, Some(Path::new(&ctx.output)));
    let expect_seconds = ctx.timing.as_ref().and_then(|m| m.get("total")).and_then(Value::as_f64).filter(|s| *s != 0.0);
    let mut results: Option<Vec<M>> = None;
    let mut base: M;
    if measure == "normal" {
        // 基準だけを測る。比較も結合もしない。この値をあとで「分割だけ」の比較に使う
        splitbatch::stage(core, "分割なしを実行中（基準を測ります）", "normal", Some(0.0), vec![("parts", json!(1))]);
        let r = spawn(
            env,
            job,
            cfg,
            ctx,
            &[normal_spec(&base_csv)],
            trial_timeout,
            "分割なしを実行中",
            expect_bytes,
            expect_seconds,
            "normal",
        )?;
        base = r.into_iter().next().unwrap_or_default();
        let ne = t.elapsed().as_secs_f64();
        if !truthy(base.get("ok")) {
            return Ok(mk(vec![
                ("ok", json!(false)),
                ("measure", json!("normal")),
                ("error", json!(format!("分割なしの実行に失敗しました: {}", pyish::py_str(base.get("error").unwrap_or(&Value::Null))))),
            ]));
        }
        let actual = inspectroutes::read_header_names(&base_csv.to_string_lossy(), &csv_job()).unwrap_or_default();
        if !actual.is_empty() {
            *ctx.columns = actual;
            let _ = crate::runs::save_column_cache(core, &rp, &json!(ctx.columns), base.get("rows").unwrap_or(&Value::Null), "trial", job);
        }
        let meta = save_split_baseline(core, &rp, job, &base_csv, &base, ctx.columns, ne);
        let size = pyish::int_or(base.get("size").filter(|v| pyish::truthy(v)), 0).unwrap_or(0);
        core.log(&format!(
            "SPLIT_TRIAL_RESULT rne={rp} 分割なしのみ rows={} cols={} size={size} 実行={:.2}s 保存={:.2}s 合計={ne:.2}s",
            pyish::py_str(base.get("rows").unwrap_or(&Value::Null)),
            pyish::py_str(base.get("cols").unwrap_or(&Value::Null)),
            num(base.get("execute_elapsed")),
            num(base.get("save_elapsed"))
        ));
        return Ok(mk(vec![
            ("ok", json!(true)),
            ("measure", json!("normal")),
            ("rne", json!(rp)),
            ("job", json!(job_name)),
            ("how", json!("分割なし（基準）")),
            ("rows", base.get("rows").cloned().unwrap_or(Value::Null)),
            ("cols", base.get("cols").cloned().unwrap_or(Value::Null)),
            ("normal_size", json!(size)),
            ("normal_elapsed", json!(round_n(ne, 2))),
            ("normal_execute", base.get("execute_elapsed").cloned().unwrap_or(Value::Null)),
            ("normal_save", base.get("save_elapsed").cloned().unwrap_or(Value::Null)),
            ("baseline", meta.map_or(Value::Null, Value::Object)),
            ("results", json!([base])),
            ("trials", trials_json(core, &ctx.key)),
        ]));
    }
    let mut ap: Vec<Value> = vec![];
    if mode == "row" || mode == "grid" {
        // ここが肝。事前に調べた一覧ではなく、いまサーバーが返す値で分割点を決める
        splitbatch::stage(core, "行の軸をいま読み直しています（分割点はこの結果で決めます）", "weights", Some(0.8), vec![]);
        // 本番でも毎回ここを通る。かかった秒数は「分割にすると余分に払う時間」なので、速さの裏付けから差し引く
        let started = Instant::now();
        let mut log: Vec<String> = vec![];
        let now = axisnow::resolve_axis_now(
            core,
            env.exe,
            job,
            cfg,
            &rp,
            *ctx.row_parts,
            "",
            Some(ctx.axis_hint),
            "",
            Some(ctx.axis_choice),
            &mut log,
        )
        .map_err(|_| "軸の読み直しを Rust では決められません".to_string())?;
        for l in log {
            core.log(&l);
        }
        *ctx.axis_seconds = round_n(started.elapsed().as_secs_f64(), 2);
        core.log(&format!(
            "SPLIT_TRIAL_AXIS_COST rne={rp} 軸の読み直し={:.2}s（本番でも毎回かかるため、速さの裏付けから差し引きます）",
            *ctx.axis_seconds
        ));
        let Some(axis) = now.get("axis").and_then(Value::as_object).cloned() else {
            return Ok(mk(vec![
                ("ok", json!(false)),
                ("axes", now.get("ranked").cloned().unwrap_or(json!([]))),
                (
                    "error",
                    json!(format!(
                        "実行の直前に軸を読み直したところ、分けられませんでした: {}",
                        pyish::py_str(now.get("error").unwrap_or(&Value::Null))
                    )),
                ),
            ]));
        };
        *ctx.row_axis = Some(axis.clone());
        *ctx.row_drift = now.get("drift").cloned().unwrap_or(Value::Null);
        let used = pyish::int_or(now.get("parts").filter(|v| pyish::truthy(v)), 0).unwrap_or(0).max(1);
        let aname = text(axis.get("name"));
        if used < 2 {
            return Ok(mk(vec![
                ("ok", json!(false)),
                ("axes", now.get("ranked").cloned().unwrap_or(json!([]))),
                (
                    "error",
                    json!(format!(
                        "いま「{aname}」で分けられるのは{used}つだけです。実行の時点で値が足りません（この瞬間のデータで判断しています）"
                    )),
                ),
            ]));
        }
        if used != *ctx.row_parts {
            core.log(&format!("SPLIT_TRIAL_PARTS_ADJUST rne={rp} 頼まれた{}分割 → いまの値では{used}分割", *ctx.row_parts));
        }
        *ctx.row_parts = used;
        let total_rows = ctx
            .timing
            .as_ref()
            .and_then(|m| m.get("rows"))
            .map_or(0, |v| pyish::int_or(Some(v).filter(|x| pyish::truthy(x)), 0).unwrap_or(0));
        let wmap = axisnow::axis_value_weights(core, job, cfg, &aname).map_err(|_| "軸の値ごとの行数を数えられません".to_string())?;
        let planned = axisplan::plan_axis_split(&axis, *ctx.row_parts, wmap.as_ref(), total_rows)
            .map_err(|_| "軸の分割点を Rust では決められません".to_string())?;
        let Some(apv) = planned.filter(|a| !a.is_empty()) else {
            let why = if truthy(axis.get("is_time")) {
                "期間が短すぎます".to_string()
            } else {
                format!("値が{}種しかありません", axis.get("categories").and_then(Value::as_array).map_or(0, Vec::len))
            };
            return Ok(fail(format!("「{aname}」を{}つに分けられませんでした（{why}）", *ctx.row_parts)));
        };
        ap = apv;
        for x in &ap {
            let ra = x.get("row_axis").cloned().unwrap_or(Value::Null);
            core.log(&format!(
                "SPLIT_TRIAL_ROWPART {}/{} {} 見込み{}行",
                pyish::py_str(&x["index"]),
                *ctx.row_parts,
                if ra["kind"] == json!("period") {
                    format!("期間 {}〜{}", pyish::py_str(&ra["from"]), pyish::py_str(&ra["to"]))
                } else {
                    format!("値{}種", ra["values"].as_array().map_or(0, Vec::len))
                },
                pyish::py_str(&ra["expect_rows"])
            ));
        }
        // 片寄りの見立て。1 つの値に行が集中している軸は、何組に分けても一番重い片が全体を決める
        *ctx.row_skew = axis_skew(&ap, wmap.as_ref());
        if let Some(sk) = ctx.row_skew.as_ref().filter(|s| num(s.get("ratio")) >= 1.25) {
            core.log(&format!(
                "SPLIT_TRIAL_ROW_SKEW rne={rp} 軸={aname} 一番重い片={}行（均等なら{}行 / {:.2}倍）{}",
                pyish::py_str(&sk["max_rows"]),
                pyish::py_str(&sk["even_rows"]),
                num(sk.get("ratio")),
                if truthy(sk.get("top_share")) {
                    format!("最大の値が単独で{:.0}%を占めます", num(sk.get("top_share")) * 100.0)
                } else {
                    String::new()
                }
            ));
        }
    }
    let chosen = json!({"plan": ctx.plan});
    let (part_specs, pieces, _shape_text) = splitmerge::split_part_specs(&mode, &chosen, &ap, ctx.work);
    let row_parts = *ctx.row_parts;
    splitbatch::set_pieces(core, &mode, part_specs.len());
    let part_paths: Vec<String> = part_specs.iter().map(|x| x.out_csv.to_string_lossy().to_string()).collect();
    let weights = ctx.weights;
    let mut split_run = 0.0_f64;
    let ne: f64;
    if race {
        // 同じ回線を奪い合わせて、実際に何秒で決着するかを測る。どちらも最後まで走らせる
        core.log(&format!("SPLIT_TRIAL_RACE rne={rp} racers={}（分割なし1本 ＋ {pieces}片）", pieces + 1));
        let racers = pieces + 1;
        splitbatch::stage(
            core,
            &format!("競争中: 分割なし1本 対 {pieces}片（同時に{racers}プロセス）"),
            "race",
            Some(0.0),
            vec![("parts", json!(pieces))],
        );
        let both = if expect_bytes != 0 {
            (expect_bytes as f64
                * (1.0 + split_expected_share(&mode, ctx.columns, ctx.removable, col_parts, row_parts, weights) * pieces as f64))
                as i64
        } else {
            0
        };
        let mut all: Vec<(PartSpec, &str)> = vec![normal_spec(&base_csv)];
        all.extend(part_specs.iter().cloned().map(|s| (s, "split")));
        let mut paths = vec![base_csv.to_string_lossy().to_string()];
        paths.extend(part_paths.clone());
        let allr = {
            let mut c2 = Ctx { ..clone_ctx(ctx) };
            spawn_race(env, job, cfg, &mut c2, &all, trial_timeout, both, expect_seconds)?
        };
        base = allr.iter().find(|r| text(r.get("group")) == "normal").cloned().unwrap_or_default();
        results = Some(allr.iter().filter(|r| text(r.get("group")) == "split").cloned().collect());
        ne = base.get("finished_at").and_then(Value::as_f64).filter(|x| *x != 0.0).unwrap_or_else(|| t.elapsed().as_secs_f64());
        split_run = results.as_ref().map_or(0.0, |rs| rs.iter().map(|r| num(r.get("finished_at"))).fold(0.0, f64::max));
        let mut order: Vec<&M> = allr.iter().collect();
        order.sort_by(|a, b| num(a.get("finished_at")).partial_cmp(&num(b.get("finished_at"))).unwrap_or(std::cmp::Ordering::Equal));
        core.log(&format!(
            "SPLIT_TRIAL_RACE_ORDER rne={rp} {}",
            order
                .iter()
                .map(|r| format!("{}={}s", text(r.get("part")), pyish::py_str(r.get("finished_at").unwrap_or(&Value::Null))))
                .collect::<Vec<_>>()
                .join(" / ")
        ));
    } else if measure == "split" {
        // 分割だけを測る。基準は前に測って取ってあるものを使う（無ければ比較しないで測るだけ）
        let b = baseline.clone();
        let g = |k: &str| b.as_ref().and_then(|m| m.get(k)).cloned().unwrap_or(Value::Null);
        base = mk(vec![
            ("ok", json!(true)),
            ("part", json!("分割なし（保存済み）")),
            ("rows", g("rows")),
            ("cols", g("cols")),
            ("size", if truthy(b.as_ref().and_then(|m| m.get("size"))) { g("size") } else { json!(0) }),
            ("execute_elapsed", g("execute")),
            ("save_elapsed", g("save")),
            ("stored", json!(true)),
        ]);
        ne = b.as_ref().map_or(0.0, |m| num(m.get("elapsed")));
        if let Some(bm) = &b {
            let file = text(bm.get("file"));
            let file = if file.is_empty() {
                crate::rnemaster::baseline_dir(core, &rp, &ctx.key)
                    .map(|d| d.join("normal.csv").to_string_lossy().to_string())
                    .unwrap_or_default()
            } else {
                file
            };
            // base_csv を保存済みの基準へ差し替える
            return_with_baseline(&mut base, &file);
            if let Some(cols) = bm.get("columns").and_then(Value::as_array).filter(|a| !a.is_empty()) {
                *ctx.columns = cols.iter().map(pyish::py_str).collect();
                *ctx.keys = ctx.columns.iter().filter(|c| !ctx.removable.contains(c)).cloned().collect();
            }
            core.log(&format!(
                "SPLIT_TRIAL_BASELINE rne={rp} 保存済みの基準を使います rows={} size={} elapsed={ne:.2}s 取得={}（{}日前）",
                pyish::py_str(bm.get("rows").unwrap_or(&Value::Null)),
                pyish::py_str(bm.get("size").unwrap_or(&Value::Null)),
                pyish::py_str(bm.get("taken_at").unwrap_or(&Value::Null)),
                age_days(core, bm.get("taken_at"))
            ));
        } else {
            core.log(&format!("SPLIT_TRIAL_BASELINE rne={rp} 保存済みの基準がありません。比較せず分割だけを測ります"));
        }
    } else {
        splitbatch::stage(
            core,
            &format!("分割なしを実行中（{}と比較します）", split_how_label(&mode, col_parts, row_parts)),
            "normal",
            Some(0.0),
            vec![("parts", json!(pieces))],
        );
        let r = spawn(
            env,
            job,
            cfg,
            ctx,
            &[normal_spec(&base_csv)],
            trial_timeout,
            "分割なしを実行中",
            expect_bytes,
            expect_seconds,
            "normal",
        )?;
        base = r.into_iter().next().unwrap_or_default();
        ne = t.elapsed().as_secs_f64();
    }
    let normal_elapsed = ne;
    let base_csv: PathBuf = if truthy(base.get("stored")) { PathBuf::from(text(base.get("_file"))) } else { base_csv };
    if !truthy(base.get("ok")) {
        return Ok(fail(format!("分割なしの実行に失敗しました: {}", pyish::py_str(base.get("error").unwrap_or(&Value::Null)))));
    }
    // 列の並び順は、たった今実行した「分割なし」の見出し行を正とする
    let actual: Vec<String> = if truthy(base.get("stored")) {
        vec![]
    } else {
        inspectroutes::read_header_names(&base_csv.to_string_lossy(), &csv_job()).unwrap_or_else(|e| {
            let _ = e;
            core.log(&format!("SPLIT_TRIAL_HEADER_FAILED rne={rp} error=見出しを読めません"));
            vec![]
        })
    };
    if !actual.is_empty() && actual != *ctx.columns {
        core.log(&format!(
            "SPLIT_TRIAL_COLUMNS_REFRESH rne={rp} cached={} actual={} 分割なしの見出しを正として採用",
            ctx.columns.len(),
            actual.len()
        ));
        let added: Vec<&String> = actual.iter().filter(|x| !ctx.columns.contains(x)).collect();
        if !added.is_empty() {
            core.log(&format!("SPLIT_TRIAL_COLUMNS_ADDED {}", added.iter().take(20).map(|s| s.as_str()).collect::<Vec<_>>().join(" | ")));
        }
        *ctx.columns = actual;
        let redup = inspectroutes::duplicate_columns(ctx.columns);
        if !redup.is_empty() && !truthy(data.get("force")) {
            core.log(&format!(
                "SPLIT_TRIAL_DUPLICATES_ACTUAL rne={rp} names={}",
                pyish::py_str(&json!(redup.iter().take(10).map(|d| text(d.get("name"))).collect::<Vec<_>>()))
            ));
            let head: Vec<String> =
                redup.iter().take(5).map(|d| format!("{}×{}", text(d.get("name")), pyish::py_str(&d["count"]))).collect();
            return Ok(mk(vec![
                ("ok", json!(false)),
                ("duplicates", json!(redup)),
                ("error", json!(format!("実行した結果に同じ名前の列が含まれていたため、結合を行いませんでした（{}）。RNE側で列名を分けてから再度お試しください。出力ファイルは更新していません。", head.join("、")))),
            ]));
        }
        let _ = crate::runs::save_column_cache(core, &rp, &json!(ctx.columns), base.get("rows").unwrap_or(&Value::Null), "trial", job);
        // 追加された列は分類が無いので固定列として扱う（全パートに残る＝結合に影響しない）
        *ctx.keys = ctx.columns.iter().filter(|c| !ctx.removable.contains(c)).cloned().collect();
    }
    // 2) 分割あり。パートは同時に走らせる（競争のときは 1) で一緒に走り終えている）
    if mode != "row" {
        core.log(&format!(
            "SPLIT_PLAN rne={rp} 列{col_parts}分割 anchors={} keep={} bytes={}",
            if ctx.anchors.is_empty() { "(なし)".to_string() } else { pyish::py_str(&json!(ctx.anchors)) },
            pyish::py_str(&json!(ctx.plan.iter().map(|x| x.get("keep").and_then(Value::as_array).map_or(0, Vec::len)).collect::<Vec<_>>())),
            pyish::py_str(&json!(ctx.plan.iter().map(|x| x.get("bytes").cloned().unwrap_or(Value::Null)).collect::<Vec<_>>()))
        ));
    }
    let results: Vec<M> = match results {
        Some(r) => r,
        None => {
            // ここからは「分割なし」の実測がある。期待するバイト数も所要時間も、そこから作れる
            let size = pyish::int_or(base.get("size").filter(|v| pyish::truthy(v)), 0).unwrap_or(0);
            let split_bytes = (size as f64
                * split_expected_share(&mode, ctx.columns, ctx.removable, col_parts, row_parts, weights)
                * pieces as f64) as i64;
            let split_seconds = if mode == "column" {
                let link = {
                    let (_, l) = p(config::read_with(core, |_, conn| splitdata::split_link_profile(conn, Some(&ctx.key))))?;
                    l
                };
                normal_elapsed
                    * predict_split_gain(ctx.columns, ctx.removable, col_parts, timing_of(ctx.timing).as_ref(), weights, headroom_of(&link))
            } else {
                normal_elapsed
            };
            let how = split_how_label(&mode, col_parts, row_parts);
            // 基準が無い（「分割だけ測る」で、保存された基準も無い）ときに 0 秒と出すと嘘になる
            let vs = if normal_elapsed > 0.0 {
                format!("・分割なしは {normal_elapsed:.0}秒")
            } else {
                "・くらべる基準はまだありません".to_string()
            };
            splitbatch::stage(core, &format!("{how}を並列実行中（{pieces}プロセス同時{vs}）"), "split", Some(0.0), vec![]);
            let t2 = Instant::now();
            let specs: Vec<(PartSpec, &str)> = part_specs.iter().cloned().map(|s| (s, "split")).collect();
            let r = spawn(
                env,
                job,
                cfg,
                ctx,
                &specs,
                trial_timeout,
                &format!("{how}を並列実行中"),
                split_bytes,
                if split_seconds != 0.0 { Some(split_seconds) } else { None },
                "split",
            )?;
            split_run = t2.elapsed().as_secs_f64();
            r
        }
    };
    let bad: Vec<&M> = results.iter().filter(|r| !truthy(r.get("ok"))).collect();
    let row_name = ctx.row_axis.as_ref().map(|a| text(a.get("name"))).unwrap_or_default();
    if bad.iter().any(|r| truthy(r.get("row_condition_ineffective"))) {
        core.log(&format!(
            "SPLIT_TRIAL_ROWCOND_INEFFECTIVE rne={rp} 列={row_name} 返った行数={} （見込み {}）",
            pyish::py_str(&json!(bad.iter().map(|r| r.get("rows").cloned().unwrap_or(Value::Null)).collect::<Vec<_>>())),
            pyish::py_str(&json!(bad.iter().map(|r| r.get("expected_rows").cloned().unwrap_or(Value::Null)).collect::<Vec<_>>()))
        ));
        record_split_trial(
            core,
            &rp,
            job,
            pieces as i64,
            None,
            None,
            Some(normal_elapsed),
            None,
            false,
            &format!("{mode}: 行の軸で絞れず全件が返りました 軸={row_name}"),
            &json!({}),
        );
        return Ok(mk(vec![
            ("ok", json!(false)),
            ("row_condition_ineffective", json!(true)),
            ("parts", json!(pieces)),
            ("results", json!(results)),
            ("row_column", json!(row_name)),
            ("normal_rows", base.get("rows").cloned().unwrap_or(Value::Null)),
            ("part_rows", json!(results.iter().map(|r| json!({"part": r.get("part").cloned().unwrap_or(Value::Null), "rows": r.get("rows").cloned().unwrap_or(Value::Null),
                "expected": r.get("expected_rows").cloned().unwrap_or(Value::Null), "locate": r.get("row_locate").cloned().unwrap_or(json!("")), "form": r.get("row_form").cloned().unwrap_or(json!(""))})).collect::<Vec<_>>())),
            ("error", json!(format!("行の条件が効きませんでした。条件の設定そのものは成功しています（rc=OK）が、どのパートもほぼ全件を返しました。結合すると同じ行が{pieces}倍に増えるため、ここで中止しています。出力ファイルは更新していません。"))),
        ]));
    }
    if !bad.is_empty() {
        // 「条件式が長すぎる」は、この軸の値が多すぎることが原因。何度やっても同じなので、その軸を覚えて次から選ばないようにする
        let toolong: Vec<&&M> = bad.iter().filter(|r| truthy(r.get("filter_too_long"))).collect();
        if let (false, Some(ra)) = (toolong.is_empty(), ctx.row_axis.as_ref()) {
            let vals = toolong
                .iter()
                .map(|r| pyish::int_or(r.get("row_axis_values").filter(|v| pyish::truthy(v)), 0).unwrap_or(0))
                .max()
                .filter(|v| *v != 0)
                .unwrap_or_else(|| pyish::int_or(ra.get("category_count").filter(|v| pyish::truthy(v)), 0).unwrap_or(0));
            let _ = axisblock::block_row_axis(
                core,
                &rp,
                &text(ra.get("name")),
                &format!("{row_parts}分割で1片が外す値が多すぎ、検索条件式が長すぎるとサーバーに拒否されました"),
                &text(toolong[0].get("error")),
                row_parts,
                vals,
            );
            let (cnt, chars) = p(rowaxis::row_filter_cost(ra, row_parts))?;
            record_split_trial(
                core,
                &rp,
                job,
                pieces as i64,
                None,
                None,
                Some(normal_elapsed),
                None,
                false,
                &format!("{mode}: 条件式が長すぎる 軸={} 値={vals}種", text(ra.get("name"))),
                &json!({}),
            );
            return Ok(mk(vec![
                ("ok", json!(false)),
                ("parts", json!(pieces)),
                ("results", json!(results)),
                ("filter_too_long", json!(true)),
                ("row_column", json!(text(ra.get("name")))),
                ("row_values", json!(vals)),
                ("error", json!(format!("「{}」は値が{}種あり、{row_parts}分割すると1片で約{}種（{}字）を条件式へ並べることになります。データベースが受け付ける長さを超えたため、問い合わせが拒否されました（KVR52020 検索条件式が長すぎます）。この軸は以後選ばないよう記録しました。値の種類が少ない軸（数十〜数百種）を選ぶと通ります。出力ファイルは更新していません。",
                    text(ra.get("name")), commas(vals), commas(cnt), commas(chars)))),
            ]));
        }
        return Ok(mk(vec![
            ("ok", json!(false)),
            (
                "error",
                json!(format!(
                    "分割実行に失敗しました: {}",
                    bad.iter()
                        .map(|r| format!(
                            "{}: {}",
                            pyish::py_str(r.get("part").unwrap_or(&Value::Null)),
                            pyish::py_str(r.get("error").unwrap_or(&Value::Null))
                        ))
                        .collect::<Vec<_>>()
                        .join("; ")
                )),
            ),
            ("parts", json!(pieces)),
            ("results", json!(results)),
        ]));
    }
    // 3) 結合して、分割なしの結果と突き合わせる
    let how = match mode.as_str() {
        "column" => format!("{pieces}パートを横につなぎます"),
        "row" => format!("{pieces}パートを縦に積みます"),
        _ => format!("{pieces}片を横につないでから縦に積みます"),
    };
    splitbatch::stage(core, &format!("結合中（{how}）"), "merge", Some(0.0), vec![]);
    let merged = ctx.work.join("merged.csv");
    let t3 = Instant::now();
    let files: Vec<PathBuf> = results.iter().map(|r| PathBuf::from(text(r.get("file")))).collect();
    let chosen = json!({"plan": ctx.plan, "keys": ctx.keys, "columns": ctx.columns});
    let mut mlog: Vec<String> = vec![];
    let merged_rc = splitmerge::merge_split_results(&mode, &part_specs, &files, &chosen, ctx.work, &merged, &mut mlog);
    for l in mlog {
        core.log(&l);
    }
    let (mrows, mcols) = match merged_rc {
        Ok(rc) => rc,
        Err(MergeErr::Mismatch { message, first_rows, other_rows, part }) => {
            // 列を外すと返る行が変わる問い合わせ。速さ以前に分割が成立しないので、以後は勧めない
            core.log(&format!(
                "SPLIT_TRIAL_ROWSET_MISMATCH rne={rp} {} rows={} error={message}",
                split_how_label(&mode, col_parts, row_parts),
                pyish::py_str(&json!(results.iter().map(|r| r.get("rows").cloned().unwrap_or(Value::Null)).collect::<Vec<_>>()))
            ));
            record_split_trial(
                core,
                &rp,
                job,
                pieces as i64,
                None,
                None,
                Some(normal_elapsed),
                None,
                false,
                &format!("{mode}: rowset first={first_rows} other={other_rows} part={part}"),
                &json!({}),
            );
            return Ok(mk(vec![
                ("ok", json!(false)),
                ("error", json!(message)),
                ("parts", json!(pieces)),
                ("results", json!(results)),
                ("rowset_mismatch", json!(true)),
                ("part_rows", json!(results.iter().map(|r| json!({"part": r.get("part").cloned().unwrap_or(Value::Null), "rows": r.get("rows").cloned().unwrap_or(Value::Null), "cols": r.get("cols").cloned().unwrap_or(Value::Null)})).collect::<Vec<_>>())),
                ("normal_rows", base.get("rows").cloned().unwrap_or(Value::Null)),
            ]));
        }
        Err(MergeErr::Fail(m)) => {
            core.log(&format!("SPLIT_TRIAL_MERGE_FAILED rne={rp} error={m}"));
            return Ok(mk(vec![
                ("ok", json!(false)),
                ("error", json!(format!("結合に失敗しました: {m}"))),
                ("parts", json!(pieces)),
                ("results", json!(results)),
            ]));
        }
        Err(MergeErr::Unsure) => {
            core.log(&format!("SPLIT_TRIAL_MERGE_FAILED rne={rp} error=Rust では結合できない形です"));
            return Ok(mk(vec![
                ("ok", json!(false)),
                ("error", json!("結合に失敗しました: Rust では結合できない形です")),
                ("parts", json!(pieces)),
                ("results", json!(results)),
            ]));
        }
    };
    let merge_elapsed = t3.elapsed().as_secs_f64();
    let split_elapsed = split_run + merge_elapsed;
    // 比べる相手が無い場合（基準を 1 度も測っていない「分割だけ」）は、測るところまでで終える
    let compared = base_csv.is_file();
    let cmp: M = if compared {
        splitbatch::stage(
            core,
            &format!(
                "結果を比較中（分割なしと1行ずつ突き合わせます）{}",
                if truthy(base.get("stored")) { "［保存済みの基準］" } else { "" }
            ),
            "compare",
            Some(0.0),
            vec![],
        );
        compare_csv_content(&base_csv, &merged, ctx.keys, 5, &row_name)?
    } else {
        mk(vec![
            ("reason", json!("比べる相手がありません（「分割なしだけ」を1度実行すると、次から比較できます）")),
            ("rows_a", Value::Null),
            ("rows_b", json!(mrows)),
            ("content_identical", json!(false)),
            ("count_match", Value::Null),
        ])
    };
    let identical = truthy(cmp.get("content_identical"));
    core.log(&format!(
        "SPLIT_TRIAL_COMPARE rne={rp} byte_identical={} content_identical={} order_match={} diff_rows={} diff_cells={} only_normal={} only_merged={} reason={}",
        py_opt(cmp.get("byte_identical")),
        py_opt(cmp.get("content_identical")),
        py_opt(cmp.get("order_match")),
        py_opt(cmp.get("diff_rows")),
        py_opt(cmp.get("diff_cells")),
        py_opt(cmp.get("only_in_a")),
        py_opt(cmp.get("only_in_b")),
        py_opt(cmp.get("reason"))
    ));
    // 保存済みの基準を使い回すと、時間がたつほど本番のデータが動く。過不足が両方向とも同数でセルの差が 0 なら、それは分け方ではなく「基準が古い」だけ
    let baseline_age = baseline.as_ref().and_then(|b| b.get("taken_at")).and_then(|v| age_seconds(core, v));
    let int0 = |k: &str| pyish::int_or(cmp.get(k).filter(|v| pyish::truthy(v)), 0).unwrap_or(0);
    // 注意: Python は cmp の only_normal・only_merged を読むが、cmp にその鍵は無い（only_in_a・only_in_b）ので、いつも 0 になり偽になる。同じに振る舞う
    let missing = cmp.get("missing_axis").cloned();
    let stale_baseline = baseline.is_some()
        && !identical
        && int0("only_normal") == int0("only_merged")
        && int0("only_normal") > 0
        && int0("diff_cells") == 0
        && !truthy(missing.as_ref().and_then(|m| m.get("concentrated")))
        && !truthy(missing.as_ref().and_then(|m| m.get("all_blank")));
    if let Some(mx) = &missing {
        let why = if truthy(mx.get("all_blank")) {
            "（すべて値が空の行です＝どのカテゴリにも当てはまらない行が落ちています。NaviReloadCategory の nonmatch に NAVI_NONMATCH を渡す必要があります）"
        } else if truthy(mx.get("concentrated")) {
            "（1つの値に集中しています＝絞り方の取りこぼしです）"
        } else {
            "（値がばらけています＝実行中にデータが動いた可能性が高いです）"
        };
        core.log(&format!(
            "SPLIT_TRIAL_MISSING rne={rp} 欠けた{}行の「{}」= {}種{why} / 内訳: {}",
            py_opt(cmp.get("only_in_a")),
            text(mx.get("column")),
            pyish::py_str(&mx["distinct"]),
            mx["top"]
                .as_array()
                .map(|a| a
                    .iter()
                    .map(|x| format!("{}×{}行", pyish::py_str(&json!(pyrepr(&x["value"]))), pyish::py_str(&x["rows"])))
                    .collect::<Vec<_>>()
                    .join(" / "))
                .unwrap_or_default()
        ));
    }
    let a_len = if compared { std::fs::metadata(&base_csv).map(|m| m.len() as i64).unwrap_or(0) } else { 0 };
    let b_len = std::fs::metadata(&merged).map(|m| m.len() as i64).unwrap_or(0);
    let detail = if identical {
        String::new()
    } else {
        format!("diff_rows={} diff_cells={}", py_opt(cmp.get("diff_rows")), py_opt(cmp.get("diff_cells")))
    };
    let payload = split_payload_profile(ctx.columns, ctx.removable, weights);
    let mut metrics = json!({
        "normal_bytes": base.get("size").cloned().unwrap_or(Value::Null),
        "normal_save": base.get("save_elapsed").cloned().unwrap_or(Value::Null),
        "normal_execute": base.get("execute_elapsed").cloned().unwrap_or(Value::Null),
        "parts": results.iter().map(|r| json!({"bytes": r.get("size").cloned().unwrap_or(Value::Null), "save": r.get("save_elapsed").cloned().unwrap_or(Value::Null),
            "execute": r.get("execute_elapsed").cloned().unwrap_or(Value::Null), "cols": r.get("cols").cloned().unwrap_or(Value::Null)})).collect::<Vec<_>>(),
        "fixed_share": payload.fixed_share,
    });
    // 競争させた回は、両者が同じ回線を奪い合った値なので、単独で測った値と混ぜてはいけない。印を付けて残す
    metrics["race"] = json!(race);
    metrics["mode"] = json!(mode);
    if mode != "column" {
        metrics["row_column"] = json!(row_name);
        metrics["row_parts"] = json!(row_parts);
    }
    let tag = format!(
        "{}{}{}",
        if race { "race: " } else { "" },
        if mode == "column" { String::new() } else { format!("{mode}: ") },
        if truthy(base.get("stored")) { "baseline: " } else { "" }
    );
    let speedup = if normal_elapsed != 0.0 {
        record_split_trial(
            core,
            &rp,
            job,
            pieces as i64,
            Some(mrows as i64),
            Some(mcols as i64),
            Some(normal_elapsed),
            Some(split_elapsed),
            identical,
            &format!("{tag}{detail}"),
            &metrics,
        )
    } else {
        core.log(&format!(
            "SPLIT_TRIAL rne={rp} {} 片数={pieces} split={split_elapsed:.2}s（基準が無いため速度比は出しません）",
            split_how_label(&mode, col_parts, row_parts)
        ));
        None
    };
    // 実際に走らせた「分割なし」は基準として取っておく。次からは「分割だけ」で測れる
    if measure == "both" && !truthy(base.get("stored")) {
        save_split_baseline(core, &rp, job, &base_csv, &base, ctx.columns, normal_elapsed);
    }
    // 結果が一致した割り当ては、速さに関わらず保存する
    let min_sp = splittrial::float_setting(&settings, "split_min_speedup", 1.05).unwrap_or(1.05);
    let mut plan_saved = false;
    // 本番で払う時間は「分割の実行＋結合」に加えて、行を使う形では「軸の読み直し」も要る
    let axis_seconds = *ctx.axis_seconds;
    let run_elapsed_est = split_elapsed + if mode == "row" || mode == "grid" { axis_seconds } else { 0.0 };
    let run_speedup = if normal_elapsed != 0.0 && run_elapsed_est > 0.0 { Some(normal_elapsed / run_elapsed_est) } else { None };
    if identical && normal_elapsed != 0.0 {
        // 競争中の速度比は回線の奪い合いで沈むので、裏付けとしては記録しない
        let proof = if race { None } else { run_speedup };
        let rowspec = if mode == "row" || mode == "grid" {
            let ra = ctx.row_axis.clone().unwrap_or_default();
            json!({"parts": row_parts, "axis_name": text(ra.get("name")), "axis_location": text(ra.get("location")),
                   "axis_index": ra.get("index").cloned().filter(pyish::truthy).unwrap_or(json!(0)), "axis_type": text(ra.get("type_name")),
                   "is_time": truthy(ra.get("is_time")), "choice_mode": ctx.axis_choice["mode"], "choice_index": ctx.axis_choice["index"],
                   "choice_name": ctx.axis_choice["name"], "axis_seconds": axis_seconds, "raw_speedup": speedup.map_or(Value::Null, |s| json!(round_n(s, 3))),
                   "skew": ctx.row_skew.as_ref().and_then(|s| s.get("ratio")).cloned().unwrap_or(Value::Null)})
        } else {
            Value::Null
        };
        plan_saved = save_split_plan(
            core,
            &rp,
            ctx.columns,
            if mode != "column" { pieces as i64 } else { col_parts },
            ctx.plan,
            ctx.keys,
            ctx.anchors,
            proof,
            Some(mrows as i64),
            Some(mcols as i64),
            if race { "race" } else { "trial" },
            &mode,
            &rowspec,
        );
        if plan_saved && (mode == "row" || mode == "grid") {
            core.log(&format!(
                "SPLIT_PLAN_SAVE_ROW rne={rp} {} 軸={row_name} 見かけ={}倍 / 軸の読み直し{axis_seconds:.1}sを含めた実力={}倍",
                split_how_label(&mode, col_parts, row_parts),
                speedup.map_or("-".to_string(), f2),
                run_speedup.map_or("-".to_string(), f2)
            ));
        }
    } else if identical {
        core.log(&format!("SPLIT_PLAN_NOT_SAVED rne={rp} mode={mode} 基準（分割なし）を測っていないため、速さの裏付けが作れません"));
    } else {
        core.log(&format!(
            "SPLIT_PLAN_NOT_SAVED rne={rp} {} identical=False speedup={} 結果が一致しないため保存しません（理由: {}）",
            split_how_label(&mode, col_parts, row_parts),
            speedup.map_or("-".to_string(), f2),
            py_opt(cmp.get("reason"))
        ));
        if stale_baseline {
            core.log(&format!(
                "SPLIT_TRIAL_STALE_BASELINE rne={rp} 基準を取ってから{:.0}分たっています。",
                baseline_age.unwrap_or(0.0) / 60.0
            ));
        }
    }
    core.log(&format!(
        "SPLIT_TRIAL_RESULT rne={rp} {} 片数={pieces} identical={} normal={normal_elapsed:.2}s split={split_elapsed:.2}s(実行{split_run:.2}s+結合{merge_elapsed:.2}s) speedup={} 行数=分割なし{}/結合{}",
        split_how_label(&mode, col_parts, row_parts),
        if identical { "True" } else { "False" },
        speedup.map_or("-".to_string(), f2),
        py_opt(cmp.get("rows_a")),
        py_opt(cmp.get("rows_b"))
    ));
    let ra_json = ctx.row_axis.as_ref().map(|a| {
        let mut a = a.clone();
        let cats: Vec<Value> =
            a.get("categories").and_then(Value::as_array).map(|c| c.iter().take(12).cloned().collect()).unwrap_or_default();
        a.insert("categories".into(), json!(cats));
        Value::Object(a)
    });
    let race_winner = if race { json!(if split_elapsed < normal_elapsed { "split" } else { "normal" }) } else { json!("") };
    let race_order: Value = if race {
        let mut all: Vec<&M> = std::iter::once(&base).chain(results.iter()).collect();
        all.sort_by(|a, b| num(a.get("finished_at")).partial_cmp(&num(b.get("finished_at"))).unwrap_or(std::cmp::Ordering::Equal));
        json!(all.iter().map(|r| json!({"part": r.get("part").cloned().unwrap_or(Value::Null), "at": r.get("finished_at").cloned().unwrap_or(Value::Null)})).collect::<Vec<_>>())
    } else {
        json!([])
    };
    let share = split_expected_share(&mode, ctx.columns, ctx.removable, col_parts, row_parts, None) * pieces as f64;
    Ok(mk(vec![
        ("ok", json!(true)),
        ("measure", json!(measure)),
        ("compared", json!(compared)),
        ("baseline_used", json!(truthy(base.get("stored")))),
        ("baseline", if truthy(base.get("stored")) { baseline.clone().map_or(Value::Null, Value::Object) } else { Value::Null }),
        ("rne", json!(rp)),
        ("job", json!(job_name)),
        ("parts", json!(pieces)),
        ("identical", json!(identical)),
        ("mode", json!(mode)),
        ("axis_seconds", if axis_seconds != 0.0 { json!(axis_seconds) } else { Value::Null }),
        ("run_speedup", run_speedup.filter(|s| *s != 0.0).map_or(Value::Null, |s| json!(round_n(s, 2)))),
        ("stale_baseline", json!(stale_baseline)),
        ("baseline_age_seconds", baseline_age.filter(|a| *a != 0.0).map_or(Value::Null, |a| json!(round_n(a, 1)))),
        ("shape_label", json!(split_shape_label(&mode, col_parts, row_parts))),
        ("row_parts", json!(if mode != "column" { row_parts } else { 0 })),
        ("column_parts", json!(col_parts)),
        ("how", json!(split_how_label(&mode, col_parts, row_parts))),
        ("row_column", json!(row_name)),
        ("row_axis", ra_json.unwrap_or(Value::Null)),
        ("row_location", json!(ctx.row_axis.as_ref().map(|a| text(a.get("location"))).unwrap_or_default())),
        ("row_type", json!(ctx.row_axis.as_ref().map(|a| text(a.get("type_name"))).unwrap_or_default())),
        ("row_parts_want", json!(ctx.row_parts_want)),
        ("row_drift", ctx.row_drift.clone()),
        ("row_skew", ctx.row_skew.clone().unwrap_or(Value::Null)),
        ("row_part_rows", json!(results.iter().filter(|r| !r.get("rows").is_none_or(Value::is_null)).map(|r| json!({"part": r.get("part").cloned().unwrap_or(Value::Null),
            "rows": r.get("rows").cloned().unwrap_or(Value::Null), "expected": r.get("expected_rows").cloned().unwrap_or(Value::Null)})).collect::<Vec<_>>())),
        ("rows", json!(mrows)),
        ("cols", json!(mcols)),
        ("key_count", json!(ctx.keys.len())),
        ("normal_elapsed", if normal_elapsed != 0.0 { json!(round_n(normal_elapsed, 2)) } else { Value::Null }),
        ("split_elapsed", json!(round_n(split_elapsed, 2))),
        ("split_run_elapsed", json!(round_n(split_run, 2))),
        ("merge_elapsed", json!(round_n(merge_elapsed, 2))),
        ("speedup", speedup.filter(|s| *s != 0.0).map_or(Value::Null, |s| json!(round_n(s, 2)))),
        ("transfer_ratio", json!(round_n(share, 2))),
        ("normal_size", json!(a_len)),
        ("merged_size", json!(b_len)),
        ("results", json!(results)),
        ("compare", Value::Object(cmp.clone())),
        ("parts_plan", json!(ctx.plan.iter().map(|p| json!({"index": p.get("index").cloned().unwrap_or(Value::Null), "keep": p.get("keep").and_then(Value::as_array).map_or(0, Vec::len),
            "drop": p.get("drop").and_then(Value::as_array).map_or(0, Vec::len)})).collect::<Vec<_>>())),
        ("plan_saved", json!(plan_saved)),
        ("min_speedup", json!(min_sp)),
        ("split_mode", json!(crate::rnemaster::normalize_shape(job.get("split_mode").unwrap_or(&Value::Null)))),
        ("race", json!(race)),
        ("race_winner", race_winner),
        ("race_order", race_order),
        ("trials", trials_json(core, &ctx.key)),
    ]))
}

fn py_opt(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) => "None".to_string(),
        Some(Value::Bool(b)) => (if *b { "True" } else { "False" }).to_string(),
        Some(x) => pyish::py_str(x),
    }
}

/// Python の repr('文字列')（記録の文に使う。単純な字だけを想定した書き方）。
fn pyrepr(v: &Value) -> String {
    match v {
        Value::String(s) => format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'")),
        x => pyish::py_str(x),
    }
}

fn commas(n: i64) -> String {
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

/// 記録済みの実測（結果へ載せる）。
fn trials_json(core: &Core, key: &str) -> Value {
    let got = config::read_with(core, |_, conn| Ok(splitdata::load_split_trials(conn, Some(key)))).map(|(_, t)| t).unwrap_or_default();
    json!(got.iter().map(|t| json!({"parts": t.parts, "observed_speedup": t.observed, "samples": t.samples})).collect::<Vec<_>>())
}

fn age_seconds(core: &Core, taken_at: &Value) -> Option<f64> {
    let t = pyish::py_str(taken_at);
    let at = chrono::NaiveDateTime::parse_from_str(&t, "%Y-%m-%dT%H:%M:%S").ok()?;
    Some((core.now() - at).num_milliseconds().max(0) as f64 / 1000.0)
}

fn age_days(core: &Core, taken_at: Option<&Value>) -> String {
    taken_at.and_then(|v| age_seconds(core, v)).map_or("None".to_string(), |s| pyish::py_str(&json!(round_n(s / 86400.0, 1))))
}

/// 保存済みの基準の置き場を、base の結果へ書き添える（その後の突き合わせがこの置き場を読む）。
fn return_with_baseline(base: &mut M, file: &str) {
    base.insert("_file".into(), json!(file));
}

fn clone_ctx<'a>(c: &'a mut Ctx) -> Ctx<'a> {
    Ctx {
        rp: c.rp.clone(),
        key: c.key.clone(),
        output: c.output.clone(),
        mode: c.mode.clone(),
        measure: c.measure.clone(),
        race: c.race,
        columns: &mut *c.columns,
        removable: c.removable,
        keys: &mut *c.keys,
        plan: c.plan,
        anchors: c.anchors,
        weights: c.weights,
        trials: c.trials,
        timing: c.timing,
        row_axis: &mut *c.row_axis,
        row_drift: &mut *c.row_drift,
        row_skew: &mut *c.row_skew,
        axis_hint: c.axis_hint,
        axis_seconds: &mut *c.axis_seconds,
        axis_choice: c.axis_choice,
        row_parts: &mut *c.row_parts,
        row_parts_want: c.row_parts_want,
        user: c.user,
        server: c.server,
        work: c.work,
        min_gate: c.min_gate,
    }
}

/// 競争。分割なし 1 本と全パートを同時に走らせる。
#[allow(clippy::too_many_arguments)]
fn spawn_race(
    env: &Env,
    job: &M,
    cfg: &M,
    ctx: &mut Ctx,
    all: &[(PartSpec, &str)],
    timeout: i64,
    both: i64,
    expect_seconds: Option<f64>,
) -> Result<Vec<M>, String> {
    let total = all.len();
    spawn(env, job, cfg, ctx, all, timeout, &format!("競争中（{total}プロセス同時）"), both, expect_seconds, "race")
}
