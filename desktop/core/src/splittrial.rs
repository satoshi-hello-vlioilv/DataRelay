//! 「分け方を試す」画面のルート（lib/navi_web.py の split_trial_options_api・split_trial_batch_start。lib/navi_split.py の split_trial_options・split_batch_items）。
//!   GET  /api/split-trial/options … この対象で、いま何が測れるか（列・行・行×列）を理由つきで返す。控えを読むだけで、サーバーへは問い合わせない
//!   POST /api/split-trial-batch   … 測り始める。ここが答えるのは「始める前に断る」3つだけ（対象が無い・測るものが無い・上限を超えた）
//!
//! 測り始める本体（分割なしと分け方を続けて測り、状態を画面へ見せる）は Python の影実行（_split_trial_run）と、Python のメモリにある
//! 進み具合（split_batch_state・split_trial_state）が持つので、まだ Python が答える。進み具合と止める口
//! （GET /api/split-trial-batch/status・POST /api/split-trial-batch/stop）も同じ状態を読み書きするので Python のまま。
//! Rust に影実行（列の重みの測定・錨の選択・基準との突き合わせ・片の競争）が移るまで、Rust が持つ進み具合は作らない（書く者がいない入れ物になる）。
//!
//! 読み方が Python と決まらない形（辞書でない控え・数でない値など）は Python へ回す。

use crate::config::{self, Pass};
use crate::http::{Ask, Reply};
use crate::releasepub::body_object;
use crate::rnemaster::{blocked_row_axes, int_or_zero, load_column_cache, load_rne_timing, pick_job_failed, read_axis_survey, truthy};
use crate::routes::Core;
use crate::splitmodel::round_n;
use crate::{joinplan, naming, pyish, rowaxis, rowplan, runs, runsplit, schedule, splitdata};
use rusqlite::Connection;
use serde_json::{json, Map, Value};
use std::collections::HashMap;

type R<T> = Result<T, Pass>;
/// 軸の並べ替えの鍵（使えないものが後・見込みの速い順・番号順）。
type SortKey = (bool, f64, f64);

/// 固定費の既定の秒数（SPLIT_FIXED_SECONDS）。
const FIXED_SECONDS: f64 = 10.0;
/// 一度に測れる本数（SPLIT_BATCH_MAX）。
const BATCH_MAX: usize = 8;
/// 分け方の3通り（SPLIT_BATCH_SHAPES）。
const SHAPES: [&str; 3] = ["column", "row", "grid"];

fn is_file(p: &str) -> bool {
    std::fs::metadata(p).map(|m| m.is_file()).unwrap_or(false)
}

fn ok_false(msg: &str) -> Reply {
    Reply::json(200, &json!({"ok": false, "error": msg}))
}

fn text(v: Option<&Value>) -> String {
    pyish::text_or_empty(v)
}

fn float_str(x: f64) -> String {
    pyish::py_str(&json!(x))
}

/// `float(settings.get(key, default) or default)`。読めなければ Pass。
pub(crate) fn float_setting(s: &Map<String, Value>, key: &str, default: f64) -> R<f64> {
    match s.get(key) {
        None => Ok(default),
        Some(v) if !pyish::truthy(v) => Ok(default),
        Some(v) => v.as_f64().or_else(|| pyish::strip(&text(Some(v))).parse().ok()).ok_or(Pass),
    }
}

/// `int(v or default)`（読めなければ Pass）。
pub(crate) fn int_setting(v: Option<&Value>, default: i64) -> R<i64> {
    match v {
        Some(x) if pyish::truthy(x) => match pyish::int_opt(x) {
            Ok(Some(i)) => Ok(i),
            _ => Err(Pass),
        },
        _ => Ok(default),
    }
}

/// 四捨五入して整数の字に（Python の `:.0f`・`:.0%` は偶数丸め）。
fn fixed0(x: f64) -> String {
    format!("{}", x.round_ties_even() as i64)
}

pub(crate) fn find_job(cfg: &Map<String, Value>, id: &str) -> Option<Map<String, Value>> {
    cfg.get("jobs")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_object)
        .find(|j| j.get("id").and_then(Value::as_str) == Some(id))
        .cloned()
}

// ==== 1片にかかる秒数の見積り ====

/// 1片にかかる秒数の見積り式（split_time_model）。
pub(crate) struct Model {
    rows: i64,
    total: f64,
    fixed: f64,
    per_row: f64,
    measured_at: Value,
}

impl Model {
    fn to_json(&self) -> Value {
        json!({"rows": self.rows, "total": self.total, "fixed": self.fixed, "per_row": self.per_row, "measured_at": self.measured_at})
    }
}

/// 基準になる実測が無ければ None。
pub(crate) fn time_model(timing: Option<&Map<String, Value>>, settings: &Map<String, Value>) -> R<Option<Model>> {
    let Some(t) = timing else { return Ok(None) };
    let rows = int_or_zero(t.get("rows"))?;
    let total = float_setting(t, "total", 0.0)?;
    if rows <= 0 || total <= 0.0 {
        return Ok(None);
    }
    let fixed = float_setting(settings, "split_fixed_seconds", FIXED_SECONDS)?;
    // 固定費が全体を食い尽くす見積りは意味を持たない（小さいRNEでは実際にそうなる）
    let fixed = fixed.min(total * 0.9).max(0.0);
    Ok(Some(Model {
        rows,
        total: round_n(total, 2),
        fixed: round_n(fixed, 2),
        per_row: (total - fixed) / rows as f64,
        measured_at: t.get("measured_at").cloned().unwrap_or(Value::Null),
    }))
}

/// 行分割で毎回かかる「軸の読み直し」の実測（中央値）。実績が無ければ None（split_axis_reload_seconds）。
pub(crate) fn axis_reload_seconds(conn: &Connection, key: &str) -> Option<f64> {
    let key = rusqlite::types::Value::Text(key.to_string());
    let mut vals: Vec<f64> = config::rows(
        conn,
        "SELECT axis_seconds FROM rne_runs WHERE rne_key=? AND axis_seconds IS NOT NULL AND axis_seconds>0 ORDER BY id DESC LIMIT 5",
        std::slice::from_ref(&key),
    )
    .ok()?
    .iter()
    .filter_map(|r| r.get("axis_seconds").and_then(Value::as_f64))
    .collect();
    if vals.is_empty() {
        for r in config::rows(conn, "SELECT row_json FROM split_plans WHERE rne_key=? AND row_json NOT IN ('','{}')", &[key]).ok()? {
            let v = r
                .get("row_json")
                .and_then(Value::as_str)
                .and_then(|s| serde_json::from_str::<Value>(s).ok())
                .and_then(|j| j.get("axis_seconds").and_then(Value::as_f64))
                .unwrap_or(0.0);
            if v > 0.0 {
                vals.push(v);
            }
        }
    }
    if vals.is_empty() {
        return None;
    }
    vals.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let m = vals.len();
    let mid = if m % 2 == 1 { vals[m / 2] } else { (vals[m / 2 - 1] + vals[m / 2]) / 2.0 };
    Some(round_n(mid, 1))
}

// ==== 軸の見込み ====

/// その軸で分けたときの見込み（axis_expected_gain）。式が作れなければ None。
struct Gain {
    share: f64,
    parts: i64,
    heavy: f64,
    normal: f64,
    axis_seconds: f64,
    speedup: f64,
    run_speedup: f64,
}

impl Gain {
    fn to_json(&self) -> Value {
        json!({"share": self.share, "parts": self.parts, "heavy_seconds": self.heavy, "normal_seconds": self.normal,
               "axis_seconds": self.axis_seconds, "speedup": self.speedup, "run_speedup": self.run_speedup})
    }
}

fn expected_gain(top_share: f64, parts: i64, model: Option<&Model>, axis_seconds: f64) -> Option<Gain> {
    let m = model?;
    let parts = parts.max(2);
    let share = top_share.max(1.0 / parts as f64);
    let heavy = m.fixed + share * m.rows as f64 * m.per_row;
    if heavy <= 0.0 {
        return None;
    }
    let sec = axis_seconds.max(0.0);
    Some(Gain {
        share: round_n(share, 4),
        parts,
        heavy: round_n(heavy, 1),
        normal: m.total,
        axis_seconds: round_n(sec, 1),
        speedup: round_n(m.total / heavy, 2),
        run_speedup: round_n(m.total / (heavy + sec), 2),
    })
}

/// いまの片数では基準に届かない軸が、片数を増やせば届くか。届く最小の片数の見込み（axis_better_parts）。
fn better_parts(
    axis: &Map<String, Value>,
    top_share: f64,
    model: Option<&Model>,
    axis_seconds: f64,
    gate: f64,
    now_parts: i64,
) -> R<Option<Gain>> {
    if model.is_none() {
        return Ok(None);
    }
    let vals = int_or_zero(axis.get("category_count"))?;
    for n in (now_parts.max(2) + 1)..9 {
        if !truthy(axis.get("is_time")) && vals < n {
            break;
        }
        if !rowaxis::axis_usable(axis, n)?.0 {
            break;
        }
        if let Some(g) = expected_gain(top_share, n, model, axis_seconds) {
            if g.run_speedup >= gate {
                return Ok(Some(g));
            }
        }
    }
    Ok(None)
}

/// 軸 1 本を「測る対象として選ばせてよいか」。理由と見込みを付けて返す（axis_option）。
pub(crate) fn axis_option(
    a: &Map<String, Value>,
    score: Option<&rowaxis::Score>,
    parts: i64,
    model: Option<&Model>,
    axis_seconds: f64,
    gate: f64,
    blocked: bool,
) -> R<Map<String, Value>> {
    let (good, reason) = rowaxis::axis_usable(a, parts)?;
    let mut usable = good && !blocked;
    let mut why = if blocked { "この軸はサーバーに拒否されたことがあります".to_string() } else { reason };
    let lost = score.map_or(0, |s| s.blank_rows);
    let mut gain: Option<Gain> = None;
    if usable && lost != 0 {
        usable = false;
        why = format!("値が空の行が{}行あります。この軸で分けると、その行が結果から落ちます", rowaxis::commas(lost));
    } else if let (true, Some(sc)) = (usable, score) {
        gain = expected_gain(sc.top_share, parts, model, axis_seconds);
        if let Some(g) = gain.as_ref().filter(|g| g.run_speedup < gate) {
            usable = false;
            why = format!(
                "いちばん多い値だけで全体の{}%を占めます。{parts}つに分けても一番重い片は約{}秒（分割なしは{}秒）{}{}倍にしかならず、基準の{}倍に届きません",
                fixed0(sc.top_share * 100.0),
                fixed0(g.heavy),
                fixed0(g.normal),
                if g.axis_seconds != 0.0 { format!("、軸の読み直し{}秒を足すと", fixed0(g.axis_seconds)) } else { "で".to_string() },
                float_str(g.run_speedup),
                float_str(gate)
            );
            if let Some(alt) = better_parts(a, sc.top_share, model, axis_seconds, gate, parts)? {
                why.push_str(&format!("。{}つに分ければ{}倍の見込みです", alt.parts, float_str(alt.run_speedup)));
            }
        }
    }
    let mut m = Map::new();
    m.insert("name".into(), a.get("name").cloned().unwrap_or(json!("")));
    m.insert("location".into(), a.get("location").cloned().unwrap_or(json!("")));
    m.insert("index".into(), a.get("index").cloned().unwrap_or(json!(0)));
    m.insert("type_name".into(), a.get("type_name").cloned().unwrap_or(json!("")));
    m.insert("values".into(), a.get("category_count").cloned().unwrap_or(Value::Null));
    m.insert("usable".into(), json!(usable));
    m.insert("why".into(), json!(why));
    m.insert("blocked".into(), json!(blocked));
    m.insert("top_share".into(), score.map_or(Value::Null, |s| json!(round_n(s.top_share, 4))));
    m.insert("blank_rows".into(), json!(lost));
    m.insert("gain".into(), gain.map_or(Value::Null, |g| g.to_json()));
    Ok(m)
}

// ==== 控え ====

/// 覚えておいた軸の一覧。RNEが更新されていたら使わない（load_axis_survey）。
pub(crate) fn load_axis_survey(core: &Core, rp: &str, key: &str, sig: &(String, i64)) -> R<Option<Vec<Value>>> {
    let rec = read_axis_survey(core, rp, key)?;
    if rec.is_empty() {
        return Ok(None);
    }
    let mtime_same = !sig.0.is_empty() && pyish::py_str(rec.get("rne_mtime_ns").unwrap_or(&Value::Null)) == sig.0;
    if !(mtime_same && sig.1 == int_or_zero(rec.get("rne_size"))?) {
        return Ok(None);
    }
    match rec.get("axes") {
        None | Some(Value::Null) => Ok(Some(vec![])),
        Some(Value::Array(a)) => Ok(Some(a.clone())),
        Some(v) if !pyish::truthy(v) => Ok(Some(vec![])),
        _ => Err(Pass),
    }
}

/// 保存済みの基準（load_split_baseline の meta.json。normal.csv と両方あるときだけ）。
pub(crate) fn load_baseline(core: &Core, rp: &str, key: &str) -> R<Option<Map<String, Value>>> {
    let dir = crate::rnemaster::baseline_dir(core, rp, key)?;
    let (m, f) = (dir.join("meta.json"), dir.join("normal.csv"));
    if !(m.is_file() && f.is_file()) {
        return Ok(None);
    }
    let Some(v) = std::fs::read(&m).ok().and_then(|b| String::from_utf8(b).ok()).and_then(|s| serde_json::from_str::<Value>(&s).ok())
    else {
        return Ok(None); // 壊れている（Python は読めないものとして None）
    };
    match v {
        Value::Object(o) => Ok(Some(o)),
        _ => Err(Pass),
    }
}

/// 基準を測ってからの分（isoformat の「年-月-日T時:分:秒」。読めなければ None）。
fn age_minutes(core: &Core, taken_at: Option<&Value>) -> R<Option<f64>> {
    let t = pyish::py_str(taken_at.unwrap_or(&Value::Null));
    if t == "None" || t.is_empty() {
        return Ok(None);
    }
    let Ok(at) = chrono::NaiveDateTime::parse_from_str(&t, "%Y-%m-%dT%H:%M:%S") else { return Err(Pass) };
    let secs = (core.now() - at).num_milliseconds() as f64 / 1000.0;
    Ok(Some(round_n(secs / 60.0, 1)))
}

// ==== GET /api/split-trial/options ====

/// GET /api/split-trial/options
pub(crate) fn get_options(core: &Core, ask: &Ask, _: &[String]) -> Reply {
    options(core, ask).unwrap_or_else(|_| Reply::pass())
}

/// DB から読む控え（まとめて読んで、読み終えてから重い読みへ進む）。
struct Facts {
    job: Map<String, Value>,
    rp: String,
    key: String,
    sig: (String, i64),
    runs: Vec<(Value, Map<String, Value>)>,
    cached: Option<Map<String, Value>>,
    blocks: Vec<(String, Value)>,
    timing: Option<Map<String, Value>>,
    reload: Option<f64>,
    incompatible: bool,
}

fn options(core: &Core, ask: &Ask) -> R<Reply> {
    let id = ask.arg("job_id").map_err(|_| Pass)?.unwrap_or_default();
    let row_parts_arg = ask.arg("row_parts").map_err(|_| Pass)?;
    let (cfg, facts) = config::read_with(core, |cfg, conn| {
        let Some(job) = (!id.is_empty()).then(|| find_job(cfg, &id)).flatten() else { return Ok(None) };
        let rp = config::rne_path(core, &job, cfg).ok_or(Pass)?;
        let key = runs::rne_key(&rp);
        let sig = runs::rne_signature(&rp);
        Ok(Some(Facts {
            runs: schedule::job_runs(conn)?,
            cached: load_column_cache(conn, &rp, &key, &sig)?,
            blocks: blocked_row_axes(conn, &key)?,
            timing: load_rne_timing(conn, &key)?,
            reload: axis_reload_seconds(conn, &key),
            incompatible: splitdata::split_incompatible(conn, &key),
            job,
            rp,
            key,
            sig,
        }))
    })?;
    let Some(f) = facts else { return Ok(pick_job_failed()) };
    let bases = core.bases().ok_or(Pass)?;
    let blank = |why: &str| json!({"ok": false, "why": why});
    let mut out = Map::new();
    out.insert("rne".into(), json!(f.rp));
    out.insert("job".into(), f.job.get("name").cloned().unwrap_or(json!("")));
    out.insert("ready".into(), json!(false));
    out.insert("column".into(), blank(""));
    out.insert("row".into(), json!({"ok": false, "why": "", "axes": []}));
    out.insert("grid".into(), blank(""));
    out.insert("baseline".into(), Value::Null);
    out.insert("columns".into(), json!(0));
    out.insert("removable".into(), json!(0));
    // 走らせる前に断るとき: 3つとも同じ理由で塞ぐ
    let refuse = |mut out: Map<String, Value>, why: String| -> Reply {
        out.insert("error".into(), json!(why));
        for k in ["column", "row", "grid"] {
            out.get_mut(k).and_then(Value::as_object_mut).map(|o| o.insert("why".into(), json!(why)));
        }
        let mut body = Map::new();
        body.insert("ok".into(), json!(true));
        body.extend(out);
        Reply::json(200, &Value::Object(body))
    };
    if !is_file(&f.rp) {
        let value = if truthy(f.job.get("rne_path")) { text(f.job.get("rne_path")) } else { text(f.job.get("rne")) };
        let folder = naming::text_or(cfg.get("rne_folder"), r".\rne");
        return Ok(refuse(out, bases.missing_message("RNE", &value, Some(&folder))));
    }
    let why = runsplit::crosstab_reason(&f.rp)?;
    if !why.is_empty() {
        return Ok(refuse(out, why));
    }
    let settings = cfg.get("settings").and_then(Value::as_object).cloned().unwrap_or_default();
    // 行を絞る条件式は片数が増えるほど長くなる。画面で選んだ片数をそのまま渡してもらう
    let parts = match row_parts_arg.as_deref() {
        None | Some("") => 2,
        Some(t) => pyish::parse_int(t).ok().flatten().ok_or(Pass)?,
    }
    .clamp(2, 8);
    let output = joinplan::viewer_output_path(core, &bases, &f.job, &cfg, &f.runs);

    let columns: Vec<Value> = match &f.cached {
        Some(c) if !truthy(c.get("stale")) => c.get("columns").and_then(Value::as_array).cloned().unwrap_or_default(),
        _ => vec![],
    };
    if columns.is_empty() {
        let stale = f.cached.as_ref().is_some_and(|c| truthy(c.get("stale")));
        out["column"] = blank(if stale {
            "RNEが更新されています。もう一度「RNEを調査」を実行してください"
        } else {
            "先に「RNEを調査」で列を読み込んでください"
        });
        out.insert("need_columns".into(), json!(true));
    } else {
        let classify = f.cached.as_ref().and_then(|c| c.get("classify")).and_then(Value::as_array).cloned().unwrap_or_default();
        let mut removable = 0;
        for x in &classify {
            if truthy(x.as_object().ok_or(Pass)?.get("removable")) {
                removable += 1;
            }
        }
        out.insert("columns".into(), json!(columns.len()));
        out.insert("removable".into(), json!(removable));
        let dupes = runsplit::duplicate_names(&columns)?;
        if !dupes.is_empty() {
            let names = dupes.iter().take(3).cloned().collect::<Vec<_>>().join("、") + if dupes.len() > 3 { "ほか" } else { "" };
            out.insert("duplicates".into(), json!(dupes.iter().take(10).collect::<Vec<_>>()));
            out["column"] = blank(&format!(
                "同じ名前の列があります（{names}）。列分割は列名で担当を決めて、結合でも列名を突き合わせるため、この形は成立しません"
            ));
        } else if removable == 0 {
            out["column"] = blank(&format!("外せる列が1本もありません（{}本すべてが結合キーか必須です）", columns.len()));
        } else if f.incompatible && !is_file(&output) {
            out["column"] = blank(
                "このRNEは、列を外すと返ってくる行そのものが変わることが確認済みです。行をつなぎ留める錨の列は直近の出力から探しますが、その出力がまだありません。1回実行してからお試しください",
            );
        } else {
            out["column"] = json!({"ok": true, "why": format!("{}本のうち{}本を分けて運べます", columns.len(), removable)});
        }
    }

    // 行分割は軸しだい。下調べがあれば、使える軸をそのまま出す
    let survey = load_axis_survey(core, &f.rp, &f.key, &f.sig)?;
    let model = time_model(f.timing.as_ref(), &settings)?;
    let axsec = f.reload.unwrap_or(0.0);
    let gate = float_setting(&settings, "split_min_speedup", 1.05)?;
    let mut axes: Vec<Map<String, Value>> = Vec::new();
    if let Some(sv) = &survey {
        let sv_axes: Vec<&Map<String, Value>> = sv.iter().map(|a| a.as_object().ok_or(Pass)).collect::<R<_>>()?;
        // 字でない名前は、Python の辞書の引き方が決まらない
        if sv_axes.iter().any(|a| a.get("name").is_some_and(|v| !v.is_string())) {
            return Err(Pass);
        }
        let mut names: Vec<String> = sv_axes
            .iter()
            .map(|a| a.get("name").map_or("None".to_string(), pyish::py_str))
            .filter(|n| !pyish::strip(n).is_empty())
            .collect();
        names.sort();
        names.dedup();
        let scores: HashMap<String, rowaxis::Score> = rowplan::axis_balance_scores(&output, &f.job, &names)?;
        // 過去にサーバーが拒否した軸（条件式が長すぎた等）は、選べる側へ出さない
        let blocked: Vec<&str> = f.blocks.iter().map(|(n, _)| n.as_str()).collect();
        for a in &sv_axes {
            let name = a.get("name").and_then(Value::as_str).unwrap_or("");
            axes.push(axis_option(a, scores.get(name), parts, model.as_ref(), axsec, gate, blocked.contains(&name))?);
        }
        // 使える軸は「見込みの速い順」に並べる（番号順なら偏った軸を掴む）
        let mut keyed: Vec<(SortKey, Map<String, Value>)> = Vec::new();
        for x in axes.drain(..) {
            let speed = x.get("gain").and_then(Value::as_object).and_then(|g| g.get("run_speedup")).and_then(Value::as_f64).unwrap_or(0.0);
            let index = x.get("index").and_then(Value::as_f64).ok_or(Pass)?;
            keyed.push(((!truthy(x.get("usable")), -speed, index), x));
        }
        keyed.sort_by(|a, b| (a.0 .0, a.0 .1, a.0 .2).partial_cmp(&(b.0 .0, b.0 .1, b.0 .2)).unwrap_or(std::cmp::Ordering::Equal));
        axes = keyed.into_iter().map(|(_, x)| x).collect();
    }
    out.insert("model".into(), model.as_ref().map_or(Value::Null, Model::to_json));
    out.insert("axis_seconds".into(), if axsec != 0.0 { json!(axsec) } else { Value::Null });
    out.insert("min_speedup".into(), json!(gate));
    let axes_json: Vec<Value> = axes.iter().cloned().map(Value::Object).collect();
    let good: Vec<&Map<String, Value>> = axes.iter().filter(|x| truthy(x.get("usable"))).collect();
    let run_speedup =
        |x: &Map<String, Value>| x.get("gain").and_then(Value::as_object).and_then(|g| g.get("run_speedup")).and_then(Value::as_f64);
    if let Some(best) = good.first() {
        let tip = match run_speedup(best).filter(|s| *s != 0.0) {
            Some(s) => format!("。いちばん速い見込みは「{}」で{}倍", text(best.get("name")), float_str(s)),
            None => String::new(),
        };
        out["row"] = json!({"ok": true, "why": format!("{}本の管理ポイントで行を絞れます{tip}", good.len()), "axes": axes_json});
    } else if survey.is_some() {
        // 「1本も無い」と「あるが速くならない／行が落ちる」は別の話（直し方が違う）
        let slow: Vec<&Map<String, Value>> = axes.iter().filter(|x| run_speedup(x).is_some_and(|s| s != 0.0)).collect();
        let blank_rows: Vec<&Map<String, Value>> = axes.iter().filter(|x| int_or_zero(x.get("blank_rows")).unwrap_or(0) != 0).collect();
        let why = if !slow.is_empty() {
            let mut b = slow[0];
            for x in &slow[1..] {
                if run_speedup(x) > run_speedup(b) {
                    b = x;
                }
            }
            format!(
                "{}本の管理ポイントはどれも行が一か所に集まっていて、{parts}つに分けても速くなりません（いちばんましな「{}」で{}倍／基準は{}倍）。片数を増やすか、別の管理ポイントを持つRNEでお試しください",
                axes.len(),
                text(b.get("name")),
                float_str(run_speedup(b).unwrap_or(0.0)),
                float_str(gate)
            )
        } else if !blank_rows.is_empty() {
            format!("行を絞れる管理ポイントがありません（{}本は値が空の行があり、分けるとその行が結果から落ちます）", blank_rows.len())
        } else {
            "行を絞れる管理ポイントがありません（値が2種以上あるものが要ります）".to_string()
        };
        out["row"] = json!({"ok": false, "why": why, "axes": axes_json});
    } else {
        out["row"] =
            json!({"ok": false, "why": "先に「RNEを調査」で管理ポイントを読み込んでください", "axes": axes_json, "need_survey": true});
    }
    // 測る画面を出せるかどうかは「列か行のどちらかが決まっているか」。片方だけでも測れる
    let (col_ok, row_ok) = (truthy(out["column"].get("ok")), truthy(out["row"].get("ok")));
    out.insert("ready".into(), json!(col_ok || row_ok));
    out["grid"] = if col_ok && row_ok {
        json!({"ok": true, "why": "行と列の両方で分けます"})
    } else {
        let ng: Vec<String> =
            [("column", col_ok), ("row", row_ok)].iter().filter(|(_, ok)| !ok).map(|(k, _)| text(out[*k].get("why"))).collect();
        json!({"ok": false, "why": if ng.join("／").is_empty() { "成り立ちません".to_string() } else { ng.join("／") }})
    };
    if let Some(b) = load_baseline(core, &f.rp, &f.key)? {
        let age = age_minutes(core, b.get("taken_at"))?;
        out.insert(
            "baseline".into(),
            json!({"taken_at": b.get("taken_at").cloned().unwrap_or(Value::Null), "age_minutes": age,
                   "rows": b.get("rows").cloned().unwrap_or(Value::Null), "elapsed": b.get("elapsed").cloned().unwrap_or(Value::Null),
                   // 本番のデータは動く。古い基準と比べると、分け方は正しいのに「一致しません」になる
                   "stale": age.is_some_and(|a| a > 10.0)}),
        );
    }
    let mut body = Map::new();
    body.insert("ok".into(), json!(true));
    body.extend(out);
    Ok(Reply::json(200, &Value::Object(body)))
}

// ==== POST /api/split-trial-batch（始める前に断るものだけ） ====

/// 測る本数（split_batch_items の、分割なし以外）。軸の名前は前後の空白を外した空でないもの。
fn measured_count(kind: &str, data: &Map<String, Value>) -> R<usize> {
    let axes: Vec<String> = match data.get("axes") {
        None | Some(Value::Null) => vec![],
        Some(Value::Array(a)) => a.iter().map(|x| pyish::strip(&pyish::py_str(x)).to_string()).filter(|s| !s.is_empty()).collect(),
        Some(v) if !pyish::truthy(v) => vec![],
        _ => return Err(Pass), // 字・辞書は Python が 1 字ずつ・鍵で読む
    };
    if kind == "axes" {
        return Ok(axes.len());
    }
    // 指定が無ければ3通りとも。空の一覧を渡されたときは「1つも選んでいない」として扱う
    let want: Vec<&str> = match data.get("shapes") {
        None | Some(Value::Null) => SHAPES.to_vec(),
        Some(Value::Array(a)) => a.iter().filter_map(|x| SHAPES.into_iter().find(|s| x.as_str() == Some(s))).collect(),
        _ => return Err(Pass),
    };
    // 行分割で軸を選んであれば、その軸ぶんだけ1本ずつ測る
    Ok(want.iter().map(|s| if *s == "row" && !axes.is_empty() { axes.len() } else { 1 }).sum())
}

/// POST /api/split-trial-batch
pub(crate) fn post_batch(core: &Core, ask: &Ask, _: &[String]) -> Reply {
    batch(core, ask).unwrap_or_else(|_| Reply::pass())
}

fn batch(core: &Core, ask: &Ask) -> R<Reply> {
    let data = body_object(ask)?;
    let id = match data.get("job_id") {
        Some(Value::String(s)) => s.clone(),
        Some(v) if pyish::truthy(v) => return Err(Pass),
        _ => String::new(),
    };
    let (_, found) = config::read_with(core, |cfg, _| Ok(find_job(cfg, &id)))?;
    if id.is_empty() || found.is_none() {
        return Ok(pick_job_failed());
    }
    let kind = if pyish::py_str(data.get("kind").filter(|v| pyish::truthy(v)).unwrap_or(&json!("methods"))) == "axes" {
        "axes"
    } else {
        "methods"
    };
    // 数でない指定は、Python が理由を言って断る（その文は Python に言わせる）
    int_setting(data.get("parts"), 0)?;
    int_setting(data.get("row_parts"), 2)?;
    let n = measured_count(kind, &data)?;
    if n == 0 {
        return Ok(ok_false("測る対象がありません。分け方か軸を1つ以上選んでください"));
    }
    // 上限を超えたら黙って切り落とさない（画面が「9本測ります」と言ったのに8本しか走らないと、出てこなかった条件を探すことになる）
    if n > BATCH_MAX {
        return Ok(ok_false(&format!("一度に測れるのは{BATCH_MAX}本までです（{n}本を指定されました）。軸か分け方を減らしてください")));
    }
    crate::splitbatch::start(core, ask)
}
