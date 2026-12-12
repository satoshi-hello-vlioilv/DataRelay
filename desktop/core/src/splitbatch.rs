//! 「分け方を試す」の状態と、まとめて測る係（lib/navi_web.py の split_trial_batch_start・split_trial_batch_status・split_trial_batch_stop・
//! column_split_trial_status と、app.py の split_trial_state・split_batch_state・split_batch_items・split_batch_run_data・split_batch_summary、
//! lib/navi_split.py の split_trial_stage・split_part_progress・split_trial_tick）。
//!
//!   POST /api/split-trial-batch        … 測る本数を決め、裏の糸で 1 本ずつ測り始める（断る 3 つは splittrial.rs）
//!   GET  /api/split-trial-batch/status … まとめて測る進み具合（順位つき）
//!   POST /api/split-trial-batch/stop   … 次の 1 本へ進む前に止める（走っている 1 本は最後まで測る）
//!   GET  /api/column-split-trial/status … いま走っている 1 本の細かい進み具合
//!
//! 状態（走っているか・進み・結果）は、この Core が持つ（Python のメモリの split_batch_state・split_trial_state に当たる）。
//! 測る本体は splittrialrun.rs。裏の糸が Core を借りて動くので、Core が `bind` されていないとき・実行役が Rust でないとき（ワーカーを起こす
//! Python の場所を知らない）は、始める口を Python へ回し、その間は読む口も Python へ回す。
//! `/api/background-tasks` と `/api/residency` が「いま走っている速さ測り」を読めるよう、`running` と `running_entries` を出す。

use crate::config::{self, Pass};
use crate::http::{Ask, Reply};
use crate::releasepub::body_object;
use crate::routes::Core;
use crate::splitfiles::split_how_label;
use crate::splitmodel::round_n;
use crate::splitrun::Env;
use crate::splittrialrun;
use crate::{pyish, runs};
use serde_json::{json, Map, Value};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

type R<T> = Result<T, Pass>;
type St = Map<String, Value>;

/// 分け方の 3 通り（SPLIT_BATCH_SHAPES）。
const SHAPES: [&str; 3] = ["column", "row", "grid"];
/// 影実行の工程ごとの、全体の中での受け持ち範囲（SPLIT_TRIAL_PHASES）。
const PHASES: [(&str, f64, f64); 6] = [
    ("weights", 0.0, 5.0),
    ("normal", 5.0, 50.0),
    ("split", 50.0, 90.0),
    ("race", 5.0, 90.0),
    ("merge", 90.0, 97.0),
    ("compare", 97.0, 100.0),
];
/// 片 1 本の工程（SPLIT_PART_STEPS）。
const PART_STEPS: [&str; 7] = ["接続", "RNEを開く", "担当外の列を外す", "行の条件を設定", "問い合わせを実行", "CSVへ保存", "完了"];

#[derive(Default)]
struct Inner {
    trial: Option<St>,
    batch: Option<St>,
    /// 始めるのを Python へ回した（その状態は Python が持つ）
    python: bool,
    /// 工程の記録を出した最後の字と時刻（_split_stage_logged）
    logged: (String, f64),
}

/// 分け方を試す状態（Core が持つ）。
#[derive(Default)]
pub struct State(Mutex<Inner>);

impl State {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

fn num(v: Option<&Value>) -> f64 {
    v.and_then(Value::as_f64).unwrap_or(0.0)
}

fn text(v: Option<&Value>) -> String {
    pyish::text_or_empty(v)
}

fn truthy(v: Option<&Value>) -> bool {
    v.is_some_and(pyish::truthy)
}

/// 始めた時刻（Python の `started or time.time()`）。
fn started_or_now(st: &St) -> f64 {
    let s = num(st.get("started"));
    if s == 0.0 {
        now()
    } else {
        s
    }
}

/// split_trial_blank。始めるときは必ずここから作り直す（前回の進み具合を残さない）。
pub fn trial_blank(over: Vec<(&str, Value)>) -> St {
    let mut st = St::new();
    for (k, v) in [
        ("running", json!(false)),
        ("stage", json!("")),
        ("job", json!("")),
        ("job_id", json!("")),
        ("rne", json!("")),
        ("started", json!(0.0)),
        ("elapsed", json!(0.0)),
        ("result", Value::Null),
        ("parts", json!(0)),
        ("percent", json!(0)),
        ("phase", json!("")),
        ("phase_index", json!(0)),
        ("phase_total", json!(4)),
        ("bytes", json!(0)),
        ("expected_bytes", json!(0)),
        ("note", json!("")),
        ("part_progress", json!([])),
        ("mode", json!("")),
        ("pieces", json!(0)),
    ] {
        st.insert(k.into(), v);
    }
    for (k, v) in over {
        st.insert(k.into(), v);
    }
    st
}

/// split_batch_blank。
fn batch_blank(over: Vec<(&str, Value)>) -> St {
    let mut st = St::new();
    for (k, v) in [
        ("running", json!(false)),
        ("kind", json!("")),
        ("job", json!("")),
        ("job_id", json!("")),
        ("rne", json!("")),
        ("started", json!(0.0)),
        ("elapsed", json!(0.0)),
        ("index", json!(0)),
        ("total", json!(0)),
        ("items", json!([])),
        ("error", json!("")),
        ("stop", json!(false)),
        ("finished_at", json!("")),
    ] {
        st.insert(k.into(), v);
    }
    for (k, v) in over {
        st.insert(k.into(), v);
    }
    st
}

// ==== 影実行 1 本の進み具合（lib/navi_split.py の split_trial_stage・split_part_progress・split_trial_tick） ====

/// 進み具合を書き込む。phase を渡すと、その工程の受け持ち範囲へ progress(0..1) を割り当てる。
/// 画面へは毎回書くが、記録は工程が変わったときと 10 秒ごとだけにする。
pub fn stage(core: &Core, stage: &str, phase: &str, progress: Option<f64>, extra: Vec<(&str, Value)>) {
    let mut fields: Vec<(&str, Value)> = extra;
    if let Some((_, lo, hi)) = PHASES.iter().find(|p| p.0 == phase) {
        let pct = match progress {
            None => *lo,
            Some(p) => lo + (hi - lo) * p.clamp(0.0, 1.0),
        };
        fields.push(("percent", json!(round_n(pct, 1))));
        fields.push(("phase", json!(phase)));
    }
    let t = now();
    let log_it = {
        let mut g = core.splits.lock();
        if let Some(st) = g.trial.as_mut() {
            st.insert("stage".into(), json!(stage));
            st.insert("elapsed".into(), json!(round_n(t - started_or_now(st), 1)));
            for (k, v) in fields {
                st.insert(k.into(), v);
            }
        }
        let head = stage.split('（').next().unwrap_or("").to_string();
        let first = head != g.logged.0 || t - g.logged.1 >= 10.0;
        if first {
            g.logged = (head, t);
        }
        first
    };
    if log_it {
        core.log(&format!("SPLIT_TRIAL_STAGE {stage}"));
    }
}

/// いまのパート 1 本ごとの様子（racers の Tick を、画面へ渡す形にしたもの）。
pub struct PartState {
    pub label: String,
    pub done: bool,
    pub status: Map<String, Value>,
}

/// パート 1 本ごとの進み具合（split_part_progress）。工程はワーカーが書いたものをそのまま使い、バイト数は書きかけの CSV の大きさ。
fn part_progress(paths: &[String], states: &[PartState], expected_bytes: i64) -> Vec<Value> {
    let n = paths.len().max(1);
    let each = if expected_bytes != 0 { expected_bytes as f64 / n as f64 } else { 0.0 };
    paths
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let b = std::fs::metadata(f).map(|m| m.len() as i64).unwrap_or(0);
            let st = states.get(i);
            let info = st.map(|s| &s.status);
            let get = |k: &str| info.and_then(|m| m.get(k));
            let done = st.is_some_and(|s| s.done);
            let step = if done {
                "完了".to_string()
            } else {
                let s = text(get("step"));
                if s.is_empty() {
                    "準備中".to_string()
                } else {
                    s
                }
            };
            let pct = if done {
                100.0
            } else if each != 0.0 && b != 0 {
                (b as f64 / each * 100.0).min(99.0)
            } else {
                0.0
            };
            let label = st.map(|s| s.label.clone()).filter(|l| !l.is_empty()).unwrap_or_else(|| {
                let p = text(get("part"));
                if p.is_empty() {
                    format!("{}", i + 1)
                } else {
                    p
                }
            });
            json!({"part": label, "step": step, "step_index": PART_STEPS.iter().position(|s| *s == step).map_or(0, |p| p + 1),
                   "step_total": PART_STEPS.len(), "bytes": b, "expected_bytes": each as i64, "percent": round_n(pct, 1), "done": done,
                   "rows": if truthy(get("rows")) { get("rows").cloned().unwrap_or(json!(0)) } else { json!(0) },
                   "elapsed": if truthy(get("elapsed")) { get("elapsed").cloned().unwrap_or(json!(0)) } else { json!(0) }})
        })
        .collect()
}

/// 走っている最中の進み具合を更新する（split_trial_tick）。バイトで測れるならバイトで測る。まだ 1 バイトも出ていない間は経過時間で見当をつける（上限は 9 割）。
#[allow(clippy::too_many_arguments)]
pub fn tick(
    core: &Core,
    phase: &str,
    label: &str,
    paths: &[String],
    expected_bytes: i64,
    elapsed: f64,
    expected_seconds: Option<f64>,
    note: &str,
    states: &[PartState],
) {
    let got: i64 = paths.iter().map(|f| std::fs::metadata(f).map(|m| m.len() as i64).unwrap_or(0)).sum();
    let (prog, detail) = if expected_bytes != 0 && got != 0 {
        (
            (got as f64 / expected_bytes as f64).min(0.99),
            format!("{:.1} / 約{:.1}MB", got as f64 / 1024.0 / 1024.0, expected_bytes as f64 / 1024.0 / 1024.0),
        )
    } else if let Some(es) = expected_seconds.filter(|e| *e != 0.0) {
        ((elapsed / es).min(0.9), format!("{elapsed:.0}秒 / 見込み約{es:.0}秒"))
    } else {
        ((elapsed / 120.0).min(0.9), format!("{elapsed:.0}秒経過"))
    };
    let tail = if note.is_empty() { String::new() } else { format!("・{note}") };
    stage(
        core,
        &format!("{label}（{detail}{tail}）"),
        phase,
        Some(prog),
        vec![
            ("bytes", json!(got)),
            ("expected_bytes", json!(expected_bytes)),
            ("note", json!(note)),
            ("part_progress", json!(part_progress(paths, states, expected_bytes))),
        ],
    );
}

/// 影実行の片の数・分け方を書く（split_trial_state.update(mode=..., pieces=..., parts=...)）。
pub fn set_pieces(core: &Core, mode: &str, pieces: usize) {
    if let Some(st) = core.splits.lock().trial.as_mut() {
        st.insert("mode".into(), json!(mode));
        st.insert("pieces".into(), json!(pieces));
        st.insert("parts".into(), json!(pieces));
    }
}

// ==== いま走っているか（背景の一覧・常駐の判断が読む） ====

/// 速さ測りが走っているか（まとめて測る・1 本の影実行のどちらか）。
pub fn running(core: &Core) -> bool {
    let g = core.splits.lock();
    g.batch.as_ref().is_some_and(|b| truthy(b.get("running"))) || g.trial.as_ref().is_some_and(|t| truthy(t.get("running")))
}

/// 終わる前の後始末（app.prepare_exit の、分け方を試す分）。まとめて測っていれば次の 1 本へ進む前に止まる印を立て、
/// 測り終えるまで（最大 wait_seconds 秒）待つ。待ち切っても走っていたか、を返す。
pub fn stop_for_exit(core: &Core, wait_seconds: f64) -> bool {
    if !running(core) {
        return false;
    }
    if let Some(b) = core.splits.lock().batch.as_mut().filter(|b| truthy(b.get("running"))) {
        b.insert("stop".into(), json!(true));
    }
    core.log("APP_EXIT_PREPARE_SPLIT 速さ測りを止める印を立てました");
    let until = Instant::now() + std::time::Duration::from_secs_f64(wait_seconds.max(0.0));
    while running(core) && Instant::now() < until {
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    running(core)
}

/// いま裏で走っている速さ測り（`/api/background-tasks` の `type: "batch"` と `"trial"` の要素。まとめて測っているあいだは、まとめた 1 件だけ）。
pub fn running_entries(core: &Core) -> Vec<Value> {
    let g = core.splits.lock();
    let mut out = vec![];
    let batch_running = g.batch.as_ref().is_some_and(|b| truthy(b.get("running")));
    if let Some(bt) = g.batch.as_ref().filter(|b| truthy(b.get("running"))) {
        let items = bt.get("items").and_then(Value::as_array).cloned().unwrap_or_default();
        let cur = items.iter().find(|x| text(x.get("state")) == "実行中").cloned().unwrap_or(json!({}));
        let label = {
            let l = text(cur.get("label"));
            if l.is_empty() {
                "準備中".to_string()
            } else {
                l
            }
        };
        let index = pyish::py_str(bt.get("index").unwrap_or(&Value::Null));
        let total = pyish::py_str(bt.get("total").unwrap_or(&Value::Null));
        let idx = num(bt.get("index")).max(1.0) as i64;
        let tot = (num(bt.get("total")) as i64).max(1);
        out.push(json!({"type": "batch", "kind": "batch", "title": "速さを測る", "stage": format!("{index}/{total} {label}"),
                        "job": text(bt.get("job")), "job_id": text(bt.get("job_id")), "rne": text(bt.get("rne")),
                        "percent": round_n(((idx - 1).max(0)) as f64 / tot as f64 * 100.0, 1),
                        "elapsed": round_n(now() - started_or_now(bt), 1)}));
    }
    if let Some(st) = g.trial.as_ref().filter(|t| truthy(t.get("running")) && !batch_running) {
        out.push(json!({"type": "trial", "kind": "trial", "title": "速さを測る（影実行）", "stage": text(st.get("stage")),
                        "job": text(st.get("job")), "job_id": text(st.get("job_id")), "rne": text(st.get("rne")),
                        "percent": num(st.get("percent")), "elapsed": round_n(now() - started_or_now(st), 1)}));
    }
    out
}

// ==== 測る本数（split_batch_items・split_batch_run_data・split_batch_summary） ====

fn clamp_int(v: Option<&Value>, default: i64, lo: i64, hi: i64) -> R<i64> {
    Ok(pyish::int_or(v.filter(|x| pyish::truthy(x)), default).map_err(|_| Pass)?.clamp(lo, hi))
}

/// 軸の名前の一覧（前後の空白を外した空でないもの）。
fn axis_names(data: &Map<String, Value>) -> R<Vec<String>> {
    match data.get("axes") {
        None | Some(Value::Null) => Ok(vec![]),
        Some(Value::Array(a)) => Ok(a.iter().map(|x| pyish::strip(&pyish::py_str(x)).to_string()).filter(|s| !s.is_empty()).collect()),
        Some(v) if !pyish::truthy(v) => Ok(vec![]),
        _ => Err(Pass),
    }
}

/// 何を何回測るかを、始める前に確定させる（split_batch_items）。
fn batch_items(core: &Core, kind: &str, data: &Map<String, Value>, rp: &str) -> R<Vec<Value>> {
    let parts = clamp_int(data.get("parts"), 0, 0, 8)?;
    let row_parts = clamp_int(data.get("row_parts"), 2, 2, 8)?;
    let mut items: Vec<Value> = vec![];
    let have_baseline = truthy(data.get("reuse_baseline"))
        && crate::splittrial::load_baseline(core, rp, &runs::rne_key(rp))?.is_some_and(|m| !m.is_empty());
    if !have_baseline {
        items.push(json!({"key": "normal", "label": "分割なし（基準）", "shape": "normal", "axis": "", "why": "ほかの分け方は、この時間と比べます"}));
    }
    let names = axis_names(data)?;
    if kind == "axes" {
        for name in &names {
            items.push(json!({"key": format!("row:{name}"), "label": format!("行{row_parts}分割（{name}）"), "shape": "row", "axis": name,
                              "why": "この軸で行を絞ったときの速さ"}));
        }
    } else {
        let want: Vec<&str> = match data.get("shapes") {
            None | Some(Value::Null) => SHAPES.to_vec(),
            Some(Value::Array(a)) => a.iter().filter_map(|x| SHAPES.into_iter().find(|s| x.as_str() == Some(s))).collect(),
            _ => return Err(Pass),
        };
        for shape in want {
            if shape == "row" && !names.is_empty() {
                for name in &names {
                    items.push(
                        json!({"key": format!("row:{name}"), "label": format!("行{row_parts}分割（{name}）"), "shape": "row", "axis": name,
                                      "why": "この軸で行を絞ったときの速さ"}),
                    );
                }
                continue;
            }
            let why = match shape {
                "column" => "列を分けて横につなぐ",
                "row" => "行を絞って縦に積む",
                _ => "行と列の両方で分ける",
            };
            items.push(json!({"key": shape, "label": split_how_label(shape, if parts != 0 { parts } else { 2 }, row_parts), "shape": shape, "axis": "", "why": why}));
        }
    }
    for x in &mut items {
        if let Some(m) = x.as_object_mut() {
            for (k, v) in [
                ("state", json!("待機")),
                ("elapsed", Value::Null),
                ("speedup", Value::Null),
                ("run_speedup", Value::Null),
                ("axis_seconds", Value::Null),
                ("identical", Value::Null),
                ("rows", Value::Null),
                ("error", json!("")),
                ("detail", json!("")),
                ("axis_used", json!("")),
            ] {
                m.insert(k.into(), v);
            }
        }
    }
    Ok(items)
}

/// 1 件ぶんの影実行に渡す指定（split_batch_run_data）。基準は 1 回だけ測り、以降はそれと比べる。
fn batch_run_data(item: &Value, data: &Map<String, Value>) -> R<Map<String, Value>> {
    let mut d = Map::new();
    d.insert("job_id".into(), data.get("job_id").cloned().unwrap_or(Value::Null));
    d.insert("parts".into(), json!(pyish::int_or(data.get("parts").filter(|v| pyish::truthy(v)), 0).map_err(|_| Pass)?));
    d.insert("row_parts".into(), json!(clamp_int(data.get("row_parts"), 2, 2, 8)?));
    d.insert("race".into(), json!(false));
    let shape = text(item.get("shape"));
    // 基準は「分割しないで 1 回測る」だけ。分け方は指定しない
    if shape == "normal" {
        d.insert("mode".into(), json!("normal"));
        d.insert("measure".into(), json!("normal"));
        return Ok(d);
    }
    d.insert("mode".into(), json!(shape));
    d.insert("measure".into(), json!("split"));
    let axis = text(item.get("axis"));
    if !axis.is_empty() {
        d.insert("row_axis_mode".into(), json!("name"));
        d.insert("row_axis_name".into(), json!(axis));
        d.insert("row_axis_index".into(), json!(1));
    } else {
        for k in ["row_axis_mode", "row_axis_name", "row_axis_index"] {
            d.insert(k.into(), data.get(k).cloned().unwrap_or(Value::Null));
        }
    }
    Ok(d)
}

/// 速い順に並べる（split_batch_summary）。結果が一致しなかったものは順位を付けない。並べる基準は「本番で毎回かかる時間」（軸の読み直しを足す）。
fn summary(items: &[Value]) -> Value {
    let done: Vec<&Value> = items.iter().filter(|x| text(x.get("state")) == "完了" && truthy(x.get("elapsed"))).collect();
    let base = done.iter().find(|x| text(x.get("shape")) == "normal").and_then(|x| x.get("elapsed").cloned());
    let real = |x: &Value| round_n(num(x.get("elapsed")) + num(x.get("axis_seconds")), 1);
    let mut rank: Vec<&Value> = done.iter().copied().filter(|x| text(x.get("shape")) != "normal" && truthy(x.get("identical"))).collect();
    rank.sort_by(|a, b| real(a).partial_cmp(&real(b)).unwrap_or(std::cmp::Ordering::Equal));
    let base_f = base.as_ref().and_then(Value::as_f64).filter(|b| *b != 0.0);
    let out: Vec<Value> = rank
        .iter()
        .enumerate()
        .map(|(i, x)| {
            let r = real(x);
            let ax = {
                let a = text(x.get("axis"));
                if a.is_empty() {
                    text(x.get("axis_used"))
                } else {
                    a
                }
            };
            let mut label = text(x.get("label"));
            let shape = text(x.get("shape"));
            if !ax.is_empty() && !label.contains(&ax) && (shape == "row" || shape == "grid") {
                label = format!("{label}（{ax}）");
            }
            json!({"rank": i + 1, "key": x.get("key").cloned().unwrap_or(Value::Null), "label": label, "shape": shape, "axis": ax,
                   "elapsed": x.get("elapsed").cloned().unwrap_or(Value::Null), "speedup": x.get("speedup").cloned().unwrap_or(Value::Null),
                   "real_elapsed": r, "axis_seconds": x.get("axis_seconds").cloned().unwrap_or(Value::Null),
                   "run_speedup": match base_f { Some(b) if r != 0.0 => json!(round_n(b / r, 2)), _ => Value::Null },
                   "saved": match base_f { Some(b) => json!(round_n(b - r, 1)), None => Value::Null }})
        })
        .collect();
    let rejected: Vec<Value> = items
        .iter()
        .filter(|x| {
            let s = text(x.get("state"));
            (s == "失敗" || s == "完了") && !(s == "完了" && (truthy(x.get("identical")) || text(x.get("shape")) == "normal"))
        })
        .map(|x| {
            let why = {
                let e = text(x.get("error"));
                if !e.is_empty() {
                    e
                } else if x.get("identical") == Some(&json!(false)) {
                    "結果が一致しませんでした".to_string()
                } else {
                    "測れませんでした".to_string()
                }
            };
            json!({"label": x.get("label").cloned().unwrap_or(Value::Null), "why": why})
        })
        .collect();
    json!({"baseline": base.unwrap_or(Value::Null), "ranked": out, "best": out.first().cloned().unwrap_or(Value::Null), "rejected": rejected})
}

// ==== 受け口 ====

fn busy(core: &Core) -> Option<Reply> {
    let g = core.splits.lock();
    if let Some(b) = g.batch.as_ref().filter(|b| truthy(b.get("running"))) {
        return Some(Reply::json(
            200,
            &json!({"ok": false, "error": format!("速さの測定が進行中です（{}）。終わるまでお待ちください", text(b.get("job"))), "busy": true}),
        ));
    }
    if let Some(t) = g.trial.as_ref().filter(|t| truthy(t.get("running"))) {
        return Some(Reply::json(
            200,
            &json!({"ok": false, "error": format!("影実行が進行中です（{}）。終わるまでお待ちください", text(t.get("job"))), "busy": true}),
        ));
    }
    None
}

/// 影実行を Rust で動かすための場所（実行役が Rust のときだけ分かる）。
fn env_of(core: &Core) -> Option<(PathBuf, PathBuf, PathBuf, bool)> {
    let r = core.runner()?;
    let exe = std::env::current_exe().ok().filter(|p| p.is_file())?;
    Some((exe, r.env.python.clone(), r.env.program_root.clone(), std::env::var("DATARELAY_SPLIT_WORKER").as_deref() == Ok("rust")))
}

fn to_python(core: &Core) -> Reply {
    core.splits.lock().python = true;
    Reply::pass()
}

/// POST /api/split-trial-batch の、断らずに始める部分（splittrial::batch が前置きを済ませたあとに呼ぶ）。
pub(crate) fn start(core: &Core, ask: &Ask) -> R<Reply> {
    let Some(me) = core.me() else { return Ok(to_python(core)) };
    let Some((exe, python, program_root, rust_worker)) = env_of(core) else { return Ok(to_python(core)) };
    let data = body_object(ask)?;
    let id = match data.get("job_id") {
        Some(Value::String(s)) => s.clone(),
        _ => return Err(Pass),
    };
    let kind = if pyish::py_str(data.get("kind").filter(|v| pyish::truthy(v)).unwrap_or(&json!("methods"))) == "axes" {
        "axes"
    } else {
        "methods"
    };
    let (cfg, job) = config::read_with(core, |cfg, _| Ok(crate::splittrial::find_job(cfg, &id)))?;
    let job = job.ok_or(Pass)?;
    let rp = config::rne_path(core, &job, &cfg).ok_or(Pass)?;
    let items = batch_items(core, kind, &data, &rp)?;
    let measured = items.iter().filter(|x| text(x.get("shape")) != "normal").count();
    if measured == 0 {
        return Ok(Reply::json(200, &json!({"ok": false, "error": "測る対象がありません。分け方か軸を1つ以上選んでください"})));
    }
    let name = text(job.get("name"));
    {
        if let Some(r) = busy(core) {
            return Ok(r);
        }
        let mut g = core.splits.lock();
        g.python = false;
        g.batch = Some(batch_blank(vec![
            ("running", json!(true)),
            ("kind", json!(kind)),
            ("job", json!(name)),
            ("job_id", json!(text(job.get("id")))),
            ("rne", json!(text(job.get("rne")))),
            ("started", json!(now())),
            ("total", json!(items.len())),
            ("items", json!(items.clone())),
        ]));
    }
    let list: Vec<String> = items.iter().map(|x| text(x.get("label"))).collect();
    let reply_items: Vec<Value> =
        items.iter().map(|x| json!({"key": x.get("key").cloned().unwrap_or(Value::Null), "label": x.get("label").cloned().unwrap_or(Value::Null), "why": x.get("why").cloned().unwrap_or(Value::Null)})).collect();
    let total = items.len();
    let (jc, dc) = (job.clone(), data.clone());
    std::thread::spawn(move || {
        let env = Env { core: &me, exe: &exe, python: &python, program_root: &program_root, rust_worker };
        worker(&me, &env, &jc, &cfg, &dc, items);
    });
    core.log(&format!("SPLIT_BATCH_START job={name} kind={kind} 件数={total} 内訳={}", list.join(" / ")));
    Ok(Reply::json(200, &json!({"ok": true, "started": true, "job": name, "total": total, "items": reply_items})))
}

/// 1 本ずつ測る裏の糸（split_trial_batch_start の worker）。
fn worker(core: &Core, env: &Env, job: &Map<String, Value>, cfg: &Map<String, Value>, data: &Map<String, Value>, mut items: Vec<Value>) {
    let t0 = Instant::now();
    let job_name = text(job.get("name"));
    for i in 0..items.len() {
        {
            let mut g = core.splits.lock();
            let stop = g.batch.as_ref().is_some_and(|b| truthy(b.get("stop")));
            if stop {
                for rest in items.iter_mut().skip(i) {
                    rest["state"] = json!("中止");
                }
                if let Some(b) = g.batch.as_mut() {
                    b.insert("items".into(), json!(items));
                }
                break;
            }
            items[i]["state"] = json!("実行中");
            if let Some(b) = g.batch.as_mut() {
                b.insert("index".into(), json!(i + 1));
                b.insert("items".into(), json!(items));
            }
            g.trial = Some(trial_blank(vec![
                ("running", json!(true)),
                ("stage", json!("準備中")),
                ("job", json!(job_name)),
                ("job_id", json!(text(job.get("id")))),
                ("rne", json!(text(job.get("rne")))),
                ("started", json!(now())),
            ]));
            g.logged = (String::new(), 0.0);
        }
        let label = text(items[i].get("label"));
        core.log(&format!("SPLIT_BATCH_ITEM {}/{} job={job_name} {label}", i + 1, items.len()));
        let res = match batch_run_data(&items[i], data) {
            Ok(d) => {
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| splittrialrun::run(env, &d, cfg, job))).unwrap_or_else(|_| {
                    json!({"ok": false, "error": "内部のエラーで測れませんでした"}).as_object().cloned().unwrap_or_default()
                })
            }
            Err(_) => json!({"ok": false, "error": "指定を読めませんでした"}).as_object().cloned().unwrap_or_default(),
        };
        {
            let mut g = core.splits.lock();
            if let Some(t) = g.trial.as_mut() {
                t.insert("running".into(), json!(false));
                t.insert("stage".into(), json!("完了"));
                t.insert("result".into(), Value::Object(res.clone()));
                let el = round_n(now() - started_or_now(t), 1);
                t.insert("elapsed".into(), json!(el));
            }
            let shape = text(items[i].get("shape"));
            let item = &mut items[i];
            if truthy(res.get("ok")) {
                // 経過時間と倍率は、必ず対応する組で持たせる（speedup は分割なし ÷ この経過時間、run_speedup は軸の読み直しも足した実力）
                let g1 = |k: &str| res.get(k).cloned().unwrap_or(Value::Null);
                item["state"] = json!("完了");
                item["elapsed"] = if shape == "normal" { g1("normal_elapsed") } else { g1("split_elapsed") };
                item["speedup"] = g1("speedup");
                item["run_speedup"] = g1("run_speedup");
                item["axis_seconds"] = g1("axis_seconds");
                item["identical"] = if shape == "normal" { json!(true) } else { json!(truthy(res.get("identical"))) };
                item["rows"] = g1("rows");
                item["detail"] = if truthy(res.get("how")) { g1("how") } else { json!("") };
                item["axis_used"] = if truthy(res.get("row_column")) { g1("row_column") } else { json!("") };
                item["stale_baseline"] = json!(truthy(res.get("stale_baseline")));
                item["error"] = if shape == "normal" || truthy(res.get("identical")) {
                    json!("")
                } else if truthy(res.get("stale_baseline")) {
                    json!("基準が古いため比べられません（基準を測り直してください）")
                } else {
                    json!("結果が一致しませんでした")
                };
            } else {
                let e = text(res.get("error"));
                item["state"] = json!("失敗");
                item["error"] = json!(if e.is_empty() { "失敗しました".to_string() } else { e });
            }
            let snapshot = items.clone();
            if let Some(b) = g.batch.as_mut() {
                b.insert("items".into(), json!(snapshot));
            }
        }
        let it = &items[i];
        let took = if truthy(it.get("elapsed")) { format!("{}s", pyish::py_str(&it["elapsed"])) } else { text(it.get("error")) };
        core.log(&format!("SPLIT_BATCH_ITEM_END {}/{} {} → {} {took}", i + 1, items.len(), text(it.get("label")), text(it.get("state"))));
    }
    let el = t0.elapsed().as_secs_f64();
    {
        let mut g = core.splits.lock();
        if let Some(b) = g.batch.as_mut() {
            b.insert("running".into(), json!(false));
            b.insert("elapsed".into(), json!(round_n(el, 1)));
            b.insert("index".into(), json!(items.len()));
            b.insert("finished_at".into(), json!(crate::writer::stamp(core)));
            b.insert("items".into(), json!(items));
        }
    }
    let s = summary(&items);
    let best =
        s.get("best").and_then(|b| b.get("label")).map(pyish::py_str).filter(|l| !l.is_empty()).unwrap_or_else(|| "（なし）".to_string());
    core.log(&format!("SPLIT_BATCH_END job={job_name} 件数={} 所要={el:.1}s 最速={best}", items.len()));
}

/// 状態を読む口の前置き。始めるのを Python へ回していて、いま Rust のほうが走っていなければ、Python の状態を読む。
fn python_owns(core: &Core) -> bool {
    let g = core.splits.lock();
    g.python && !g.batch.as_ref().is_some_and(|b| truthy(b.get("running"))) && !g.trial.as_ref().is_some_and(|t| truthy(t.get("running")))
}

/// GET /api/column-split-trial/status
pub(crate) fn get_trial_status(core: &Core, _: &Ask, _: &[String]) -> Reply {
    if python_owns(core) {
        return Reply::pass();
    }
    let mut st = core.splits.lock().trial.clone().unwrap_or_else(|| trial_blank(vec![]));
    if truthy(st.get("running")) {
        st.insert("elapsed".into(), json!(round_n(now() - started_or_now(&st), 1)));
    }
    let mut body = Map::new();
    body.insert("ok".into(), json!(true));
    body.extend(st);
    Reply::json(200, &Value::Object(body))
}

/// GET /api/split-trial-batch/status
pub(crate) fn get_batch_status(core: &Core, _: &Ask, _: &[String]) -> Reply {
    if python_owns(core) {
        return Reply::pass();
    }
    let mut st = core.splits.lock().batch.clone().unwrap_or_else(|| batch_blank(vec![]));
    if truthy(st.get("running")) {
        st.insert("elapsed".into(), json!(round_n(now() - started_or_now(&st), 1)));
    }
    let items: Vec<Value> = st.get("items").and_then(Value::as_array).cloned().unwrap_or_default();
    st.insert("summary".into(), summary(&items));
    let mut body = Map::new();
    body.insert("ok".into(), json!(true));
    body.extend(st);
    Reply::json(200, &Value::Object(body))
}

/// POST /api/split-trial-batch/stop
pub(crate) fn post_stop(core: &Core, _: &Ask, _: &[String]) -> Reply {
    if python_owns(core) {
        return Reply::pass();
    }
    let job = {
        let mut g = core.splits.lock();
        match g.batch.as_mut().filter(|b| truthy(b.get("running"))) {
            None => return Reply::json(200, &json!({"ok": false, "error": "速さの測定は動いていません"})),
            Some(b) => {
                b.insert("stop".into(), json!(true));
                pyish::py_str(b.get("job").unwrap_or(&Value::Null))
            }
        }
    };
    core.log(&format!("SPLIT_BATCH_STOP_REQUEST job={job}"));
    Reply::json(200, &json!({"ok": true, "stopping": true}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(shape: &str, state: &str, elapsed: Option<f64>, axis_seconds: Option<f64>, identical: Option<bool>) -> Value {
        json!({"key": shape, "label": shape, "shape": shape, "axis": "", "state": state, "elapsed": elapsed, "axis_seconds": axis_seconds,
               "identical": identical, "speedup": null, "error": ""})
    }

    /// 順位は「見かけの秒数＋軸の読み直し」で決まる。見かけが速くても、読み直しが長ければ負ける
    #[test]
    fn ranking_uses_the_real_seconds_including_the_axis_reload() {
        let items = vec![
            item("normal", "完了", Some(100.0), None, Some(true)),
            item("column", "完了", Some(50.0), None, Some(true)),
            item("row", "完了", Some(30.0), Some(40.0), Some(true)),
            item("grid", "完了", Some(20.0), None, Some(false)),
        ];
        let s = summary(&items);
        let ranked = s["ranked"].as_array().unwrap();
        assert_eq!(ranked.len(), 2, "一致しなかった grid には順位を付けない");
        assert_eq!(ranked[0]["shape"], json!("column"));
        assert_eq!(ranked[0]["run_speedup"], json!(2.0));
        assert_eq!(ranked[1]["real_elapsed"], json!(70.0));
        assert_eq!(s["baseline"], json!(100.0));
        assert_eq!(s["rejected"][0]["why"], json!("結果が一致しませんでした"));
    }

    #[test]
    fn a_blank_state_has_no_running_entries() {
        let c = Core::new();
        assert!(!running(&c));
        assert!(running_entries(&c).is_empty());
    }
}
