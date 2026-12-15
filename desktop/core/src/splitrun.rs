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
    /// true のとき、片を Rust のワーカーで動かす（既定。DATARELAY_SPLIT_WORKER=python のときは Python のワーカー。期間指定の対象は、いつも Python のワーカー）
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
pub(crate) fn payload_of(env: &Env, job: &Map<String, Value>, cfg: &Map<String, Value>, user: &str, server: &str, s: &PartSpec) -> Value {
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

/// 片を 1 本へ結合する。行の集合が食い違ったら、その割り当てを取り下げてから失敗として返す。
#[allow(clippy::too_many_arguments)]
fn merge_or_drop(
    env: &Env,
    kind: &str,
    specs: &[PartSpec],
    files: &[PathBuf],
    chosen: &Value,
    work: &Path,
    dest_csv: &Path,
    rp: &str,
    log: &mut Vec<String>,
) -> Result<(usize, usize), SplitErr> {
    match splitmerge::merge_split_results(kind, specs, files, chosen, work, dest_csv, log) {
        Ok(rc) => Ok(rc),
        Err(MergeErr::Fail(m)) => Err(SplitErr::Fail(m)),
        Err(MergeErr::Mismatch { message, .. }) => {
            axisblock::drop_split_plans(env.core, rp, &format!("実行時に行集合が食い違いました: {message}"))
                .map_err(|_| SplitErr::Unsure)?;
            Err(SplitErr::Fail(message))
        }
        Err(MergeErr::Unsure) => Err(SplitErr::Unsure),
    }
}

/// 設定の「分割の時間制限（秒）」（split_trial_timeout_seconds。無い・0 は 1800）。
fn timeout_of(cfg: &Map<String, Value>) -> i64 {
    cfg.get("settings")
        .and_then(|s| s.get("split_trial_timeout_seconds"))
        .filter(|v| pyish::truthy(v))
        .and_then(|v| pyish::int_or(Some(v), 1800).ok())
        .unwrap_or(1800)
}

/// 行で分けるなら、軸を読み直して片に割り振る（_prepare_row_parts）。戻りは (軸, 片ごとの割り当て, 読み直した秒)。
type Prep = (Option<Map<String, Value>>, Vec<Value>, f64);
#[allow(clippy::too_many_arguments)]
fn prepare(
    env: &Env,
    job: &Map<String, Value>,
    cfg: &Map<String, Value>,
    rp: &str,
    kind: &str,
    chosen: &Value,
    line: &str,
    log: &mut Vec<String>,
) -> Result<Prep, SplitErr> {
    if kind != "row" && kind != "grid" {
        return Ok((None, vec![], 0.0));
    }
    match axisnow::prepare_row_parts(env.core, env.exe, job, cfg, rp, chosen, line, log) {
        Ok(p) => Ok((Some(p.axis), p.ap, p.elapsed)),
        Err(PrepErr::Fail(m)) => Err(SplitErr::Fail(m)),
        Err(PrepErr::Unsure) => Err(SplitErr::Unsure),
    }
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
    let (row_axis, ap, axis_elapsed) = prepare(env, job, cfg, &rp, &kind, chosen, line, log)?;
    let (specs, total, shape_text) = splitmerge::split_part_specs(&kind, chosen, &ap, work);
    let timeout = timeout_of(cfg);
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
    let (rows, cols) = merge_or_drop(env, &kind, &specs, &files, chosen, work, dest_csv, &rp, log)?;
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

/// 競争の結果。
pub struct RaceDone {
    /// 分割なしが先着ならその行数・列数（結果の値そのまま）。分割側なら結合した行数・列数
    pub rows: Value,
    pub cols: Value,
    /// "normal"（分割なし）か "split"
    pub winner: &'static str,
    pub elapsed: f64,
    pub results: Vec<Map<String, Value>>,
    pub stats: Map<String, Value>,
}

/// 決着がついたか（分割なしが先に取れた・分割側の片が全部取れた）。
fn race_settled(done: &[&Map<String, Value>], total: usize) -> bool {
    let ok = |r: &Map<String, Value>| r.get("ok").is_some_and(pyish::truthy);
    let group = |r: &Map<String, Value>| pyish::text_or_empty(r.get("group"));
    done.iter().any(|r| group(r) == "normal" && ok(r)) || done.iter().filter(|r| group(r) == "split" && ok(r)).count() >= total
}

/// 分割なし 1 本と、分割 N パートを同時に走らせ、先に使える形になった方を採る（run_race_extraction）。
/// 分割側は結合まで終えて初めて「使える形」になる。分割なしが先に終わるか、パートが出そろった時点で決着とし、負けた側は止める。
#[allow(clippy::too_many_arguments)]
pub fn run_race_extraction(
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
) -> Result<RaceDone, SplitErr> {
    let rp = config::rne_path(env.core, job, cfg).ok_or(SplitErr::Unsure)?;
    let kind = rnemaster::normalize_shape(chosen.get("mode").unwrap_or(&Value::Null));
    let (row_axis, ap, axis_elapsed) = prepare(env, job, cfg, &rp, &kind, chosen, line, log)?;
    let (part_specs, total, shape_text) = splitmerge::split_part_specs(&kind, chosen, &ap, work);
    let normal_csv = work.join("normal.csv");
    let normal = PartSpec {
        index: 0,
        label: "分割なし".into(),
        drop: vec![],
        row_axis: None,
        row_group: None,
        col_group: None,
        out_csv: normal_csv,
    };
    let mut racers = vec![RacerSpec {
        index: 0,
        label: normal.label.clone(),
        group: "normal".into(),
        payload: payload_of(env, job, cfg, user, server, &normal),
    }];
    for s in &part_specs {
        racers.push(RacerSpec {
            index: s.index,
            label: s.label.clone(),
            group: "split".into(),
            payload: payload_of(env, job, cfg, user, server, s),
        });
    }
    let run = Run { python: env.python, program_root: env.program_root, work, timeout: timeout_of(cfg), limit: None };
    let started = Instant::now();
    env.core.log(&format!(
        "RACE_START line={line} job={} rne={rp} racers={}（分割なし1本 ＋ {shape_text}）",
        pyish::text_or_empty(job.get("name")),
        total + 1
    ));
    // どちらかの側が出そろった時点で決着。負けた側はそこで降ろす
    let ok = |r: &Map<String, Value>| r.get("ok").is_some_and(pyish::truthy);
    let group = |r: &Map<String, Value>| pyish::text_or_empty(r.get("group"));
    let settled = |done: &[&Map<String, Value>]| race_settled(done, total);
    let results = run.run(&racers, &settled, &|| false, None).map_err(|_| SplitErr::Unsure)?;
    let run_elapsed = started.elapsed().as_secs_f64();
    let empty = Map::new();
    let normal_r = results.iter().find(|r| group(r) == "normal").unwrap_or(&empty);
    // 結合は投入順に依存する。返ってきた順ではなく、投入順に並べ直す
    let pos = |label: &str| part_specs.iter().position(|s| s.label == label).unwrap_or(0);
    let mut pres: Vec<&Map<String, Value>> = results.iter().filter(|r| group(r) == "split").collect();
    pres.sort_by_key(|r| pos(&pyish::text_or_empty(r.get("part"))));
    let order = {
        let mut v: Vec<&Map<String, Value>> = results.iter().collect();
        v.sort_by(|a, b| num(a.get("finished_at")).partial_cmp(&num(b.get("finished_at"))).unwrap_or(std::cmp::Ordering::Equal));
        v.iter()
            .map(|r| {
                format!(
                    "{}={}s{}",
                    pyish::text_or_empty(r.get("part")),
                    pyish::py_str(r.get("finished_at").unwrap_or(&Value::Null)),
                    if ok(r) {
                        ""
                    } else if r.get("aborted").is_some_and(pyish::truthy) {
                        "(中断)"
                    } else {
                        "(失敗)"
                    }
                )
            })
            .collect::<Vec<_>>()
            .join(" / ")
    };
    env.core.log(&format!("RACE_ORDER line={line} job={} {order}", pyish::text_or_empty(job.get("name"))));
    let mut stats = Map::new();
    if ok(normal_r) {
        env.core.log(&format!(
            "RACE_WINNER line={line} job={} winner=normal 所要={run_elapsed:.2}s rows={} パートは中断",
            pyish::text_or_empty(job.get("name")),
            pyish::py_str(normal_r.get("rows").unwrap_or(&Value::Null))
        ));
        std::fs::copy(pyish::text_or_empty(normal_r.get("file")), dest_csv).map_err(|_| SplitErr::Unsure)?;
        stats.insert("transfer_bytes".into(), json!(num(normal_r.get("size")) as i64));
        stats.insert("transfer_seconds".into(), json!(round2(num(normal_r.get("save_elapsed")))));
        stats.insert("execute_seconds".into(), json!(round2(num(normal_r.get("execute_elapsed")))));
        stats.insert("merge_seconds".into(), json!(0));
        stats.insert("parts".into(), json!(total));
        stats.insert("winner".into(), json!("normal"));
        stats.insert("split_shape".into(), json!(kind));
        stats.insert("axis_seconds".into(), if axis_elapsed > 0.0 { json!(round2(axis_elapsed)) } else { Value::Null });
        return Ok(RaceDone {
            rows: normal_r.get("rows").cloned().unwrap_or(Value::Null),
            cols: normal_r.get("cols").cloned().unwrap_or(Value::Null),
            winner: "normal",
            elapsed: round2(run_elapsed),
            results,
            stats,
        });
    }
    let bad: Vec<&&Map<String, Value>> = pres.iter().filter(|r| !ok(r)).collect();
    if !bad.is_empty() {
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
        return Err(SplitErr::Fail(format!(
            "競争の両方が失敗しました: {}; 分割なし: {}",
            why.join("; "),
            pyish::py_str(normal_r.get("error").unwrap_or(&Value::Null))
        )));
    }
    let files: Vec<PathBuf> = pres.iter().map(|r| PathBuf::from(pyish::text_or_empty(r.get("file")))).collect();
    let (rows, cols) = merge_or_drop(env, &kind, &part_specs, &files, chosen, work, dest_csv, &rp, log)?;
    let total_elapsed = started.elapsed().as_secs_f64();
    let sum = |k: &str| pres.iter().map(|r| num(r.get(k))).sum::<f64>();
    let max = |k: &str| pres.iter().map(|r| num(r.get(k))).fold(0.0, f64::max);
    stats.insert("transfer_bytes".into(), json!(sum("size") as i64));
    stats.insert("transfer_seconds".into(), json!(round2(max("save_elapsed"))));
    stats.insert("execute_seconds".into(), json!(round2(max("execute_elapsed"))));
    stats.insert("merge_seconds".into(), json!(round2(total_elapsed - run_elapsed)));
    stats.insert("parts".into(), json!(total));
    stats.insert("winner".into(), json!("split"));
    stats.insert("split_shape".into(), json!(kind));
    stats.insert("axis_seconds".into(), if axis_elapsed > 0.0 { json!(round2(axis_elapsed)) } else { Value::Null });
    stats.insert("row_axis".into(), json!(row_axis.as_ref().map(|a| pyish::text_or_empty(a.get("name"))).unwrap_or_default()));
    env.core.log(&format!(
        "RACE_WINNER line={line} job={} winner=split 所要={total_elapsed:.2}s（抽出={run_elapsed:.2}s＋結合={:.2}s） rows={rows} cols={cols} 分割なしは中断",
        pyish::text_or_empty(job.get("name")),
        total_elapsed - run_elapsed
    ));
    Ok(RaceDone { rows: json!(rows), cols: json!(cols), winner: "split", elapsed: round2(run_elapsed), results, stats })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(group: &str, ok: bool) -> Map<String, Value> {
        json!({"group": group, "ok": ok}).as_object().cloned().unwrap_or_default()
    }

    #[test]
    fn the_race_is_settled_by_the_normal_run_or_by_all_parts() {
        let t = |v: &[Map<String, Value>], n| race_settled(&v.iter().collect::<Vec<_>>(), n);
        assert!(!t(&[], 2));
        assert!(t(&[r("normal", true)], 2), "分割なしが先に取れた");
        assert!(!t(&[r("normal", false)], 2), "分割なしの失敗は決着ではない");
        assert!(!t(&[r("split", true)], 2));
        assert!(t(&[r("split", true), r("split", true)], 2), "片が全部取れた");
        assert!(!t(&[r("split", true), r("split", false)], 2), "片の失敗は数えない");
        assert!(!t(&[r("split", true), r("normal", false)], 2));
    }
}
