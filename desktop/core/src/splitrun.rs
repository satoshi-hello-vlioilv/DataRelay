//! 保存済みの割り当てで分割抽出し、1 本の CSV へ結合する（app.py の run_split_extraction。段 N4-13）。
//!
//! 行で分けるときは、実行の直前に軸の値を読み直して片に割り振る（axisnow）。片は独立のワーカーで同時に動かし（racers）、
//! 出そろったら 1 本へまとめる（splitmerge）。失敗したら Err を返し、呼ぶ側が分割なしでやり直す（公開するファイルを落とさないため、
//! ここで無理に結果を作らない）。
//!   - 条件式が長すぎる失敗 … その軸を「使えない」と覚え（axisblock）、割り当ても取り下げる
//!   - 行の集合が食い違った … その割り当てを取り下げる
//!
//! Python と同じ答えにならないとき（結合で読めない文字・結果が JSON の物でないなど）は Unsure（Python へ回す）。
//! まだ実行から呼ばれない（競争・値ごとの段と合わせて、親の実行を Rust へ移す段で使う）。
use crate::axisnow::{self, PrepErr};
use crate::racers::{RacerSpec, Run};
use crate::routes::Core;
use crate::splitmerge::{self, MergeErr, PartSpec};
use crate::{axisblock, config, pyish, rnemaster};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::time::Instant;

/// 分割抽出の失敗。
#[derive(Debug, PartialEq)]
pub enum SplitErr {
    /// Python が例外で出す文（そのまま実行の失敗になる）
    Fail(String),
    /// Python と同じ答えになるか分からない（Python へ回す）
    Unsure,
}

/// 動かす場所と、ワーカーの選び方。
pub struct Env<'a> {
    pub core: &'a Core,
    /// 窓の実行ファイル（Rust のワーカーを選ぶとき、これを --navi-worker で起こす）
    pub exe: &'a Path,
    pub python: &'a Path,
    pub program_root: &'a Path,
    /// true のとき、片を Rust のワーカーで動かす（DATARELAY_SPLIT_WORKER=rust のとき。期間指定の対象は Python のワーカー）
    pub rust_worker: bool,
}

/// 結果。
pub struct SplitDone {
    pub rows: usize,
    pub cols: usize,
    /// 実績に残す内訳（stats）
    pub stats: Map<String, Value>,
}

fn num(v: Option<&Value>) -> f64 {
    v.and_then(Value::as_f64).unwrap_or(0.0)
}

fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

/// 片へ渡すワーカーの指図（_spawn_racers の payload。パスワードは書かない）。
fn payload_of(env: &Env, job: &Map<String, Value>, cfg: &Map<String, Value>, user: &str, server: &str, s: &PartSpec) -> Value {
    let mut p = json!({
        "job": job, "cfg": cfg, "user": user, "server": server,
        "split_part": {
            "out_csv": s.out_csv.to_string_lossy(), "drop": s.drop, "label": s.label,
            "row": Value::Null, "row_axis": s.row_axis.clone().unwrap_or(Value::Null),
        }
    });
    let period_on = job.get("period").and_then(|x| x.get("enabled")).is_some_and(pyish::truthy);
    if env.rust_worker && !period_on {
        p["program"] = json!(env.program_root.to_string_lossy());
        p["rust_worker"] = json!(env.exe.to_string_lossy());
    }
    p
}

#[allow(clippy::too_many_arguments)]
pub fn run_split_extraction(
    env: &Env,
    job: &Map<String, Value>,
    cfg: &Map<String, Value>,
    user: &str,
    server: &str,
    work: &Path,
    chosen: &Value,
    dest_csv: &Path,
    line: &str,
    log: &mut Vec<String>,
) -> Result<SplitDone, SplitErr> {
    let rp = config::rne_path(env.core, job, cfg).ok_or(SplitErr::Unsure)?;
    let kind = rnemaster::normalize_shape(chosen.get("mode").unwrap_or(&Value::Null));
    let (mut axis_elapsed, mut row_axis, mut ap) = (0.0, None, vec![]);
    if kind == "row" || kind == "grid" {
        match axisnow::prepare_row_parts(env.core, env.exe, job, cfg, &rp, chosen, line, log) {
            Ok(p) => {
                axis_elapsed = p.elapsed;
                row_axis = Some(p.axis);
                ap = p.ap;
            }
            Err(PrepErr::Fail(m)) => return Err(SplitErr::Fail(m)),
            Err(PrepErr::Unsure) => return Err(SplitErr::Unsure),
        }
    }
    let (specs, total, shape_text) = splitmerge::split_part_specs(&kind, chosen, &ap, work);
    let timeout = cfg
        .get("settings")
        .and_then(|s| s.get("split_trial_timeout_seconds"))
        .filter(|v| pyish::truthy(v))
        .and_then(|v| pyish::int_or(Some(v), 1800).ok())
        .unwrap_or(1800);
    let racers: Vec<RacerSpec> = specs
        .iter()
        .map(|s| RacerSpec {
            index: s.index,
            label: s.label.clone(),
            group: String::new(),
            payload: payload_of(env, job, cfg, user, server, s),
        })
        .collect();
    let run = Run { python: env.python, program_root: env.program_root, work, timeout, limit: None };
    let extract_started = Instant::now();
    let results = run.run(&racers, &|_| false, &|| false, None).map_err(|_| SplitErr::Unsure)?;
    let bad: Vec<&Map<String, Value>> = results.iter().filter(|r| !r.get("ok").is_some_and(pyish::truthy)).collect();
    if !bad.is_empty() {
        let toolong = bad.iter().find(|r| r.get("filter_too_long").is_some_and(pyish::truthy));
        if let (Some(t), Some(axis)) = (toolong, &row_axis) {
            let name = pyish::text_or_empty(axis.get("name"));
            let values = axis.get("category_count").filter(|v| pyish::truthy(v)).and_then(Value::as_i64).unwrap_or(0);
            let msg = pyish::text_or_empty(t.get("error"));
            axisblock::block_row_axis(
                env.core,
                &rp,
                &name,
                "本番の実行で検索条件式が長すぎるとサーバーに拒否されました",
                &msg,
                specs.len() as i64,
                values,
            )
            .map_err(|_| SplitErr::Unsure)?;
            axisblock::drop_split_plans(env.core, &rp, &format!("行の軸「{name}」が拒否されました（条件式が長すぎます）"))
                .map_err(|_| SplitErr::Unsure)?;
        }
        let why: Vec<String> = bad
            .iter()
            .map(|r| {
                format!(
                    "{}: {}",
                    pyish::py_str(r.get("part").unwrap_or(&Value::Null)),
                    pyish::py_str(r.get("error").unwrap_or(&Value::Null))
                )
            })
            .collect();
        return Err(SplitErr::Fail(format!("分割抽出に失敗: {}", why.join("; "))));
    }
    let run_elapsed = extract_started.elapsed().as_secs_f64();
    let files: Vec<PathBuf> = results.iter().map(|r| PathBuf::from(pyish::text_or_empty(r.get("file")))).collect();
    let merge_started = Instant::now();
    let (rows, cols) = match splitmerge::merge_split_results(&kind, &specs, &files, chosen, work, dest_csv, log) {
        Ok(rc) => rc,
        Err(MergeErr::Fail(m)) => return Err(SplitErr::Fail(m)),
        Err(MergeErr::Mismatch { message, .. }) => {
            axisblock::drop_split_plans(env.core, &rp, &format!("実行時に行集合が食い違いました: {message}"))
                .map_err(|_| SplitErr::Unsure)?;
            return Err(SplitErr::Fail(message));
        }
        Err(MergeErr::Unsure) => return Err(SplitErr::Unsure),
    };
    let merge_elapsed = merge_started.elapsed().as_secs_f64();
    let sum = |k: &str| results.iter().map(|r| num(r.get(k))).sum::<f64>();
    let max = |k: &str| results.iter().map(|r| num(r.get(k))).fold(0.0, f64::max);
    let mut stats = Map::new();
    stats.insert("transfer_bytes".into(), json!(sum("size") as i64));
    stats.insert("transfer_seconds".into(), json!(round2(max("save_elapsed"))));
    stats.insert("execute_seconds".into(), json!(round2(max("execute_elapsed"))));
    stats.insert("merge_seconds".into(), json!(round2(merge_elapsed)));
    stats.insert("parts".into(), json!(total));
    stats.insert("split_shape".into(), json!(kind));
    stats.insert("axis_seconds".into(), if axis_elapsed > 0.0 { json!(round2(axis_elapsed)) } else { Value::Null });
    stats.insert("row_axis".into(), json!(row_axis.as_ref().map(|a| pyish::text_or_empty(a.get("name"))).unwrap_or_default()));
    let slowest = results.iter().fold(None::<&Map<String, Value>>, |best, r| match best {
        Some(b) if num(b.get("elapsed")) >= num(r.get("elapsed")) => Some(b),
        _ => Some(r),
    });
    env.core.log(&format!(
        "SPLIT_RUN_DONE line={line} job={} rne={rp} 形={shape_text} 片数={total} rows={rows} cols={cols} 軸読み={axis_elapsed:.2}s 抽出={run_elapsed:.2}s 結合={merge_elapsed:.2}s 最遅={}(実行{:.2}s+保存{:.2}s) 合計転送={:.1}MB",
        pyish::text_or_empty(job.get("name")),
        slowest.map(|s| pyish::text_or_empty(s.get("part"))).unwrap_or_default(),
        slowest.map_or(0.0, |s| num(s.get("execute_elapsed"))),
        slowest.map_or(0.0, |s| num(s.get("save_elapsed"))),
        sum("size") / 1024.0 / 1024.0
    ));
    Ok(SplitDone { rows, cols, stats })
}
