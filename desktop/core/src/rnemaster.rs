//! この RNE について控えてあるもの一式（lib/navi_web.py の rne_master・rne_master_clear_blocks。app.py の rne_master_view・rne_run_stats・clear_row_axis_blocks）。
//!   POST /api/rne-master                … 控え（列・軸・速さ・分け方の割り当て・使えない軸）と、実績の集計。サーバーへは問い合わせない（控えを読むだけ）
//!   POST /api/rne-master/clear-blocks   … 「使わない」と記録した軸を取り消す
//!
//! 控えは設定の写し（app_settings.sqlite3）の表 rne_columns・rne_timing・split_plans・rne_axis_blocks・rne_runs と、
//! 軸の調査の控え（<このPC>\runtime\split_baseline\<RNE名>_<鍵の SHA-1 の前 16 字>\axes.json）。書くのは Python（調べる側）だけで、ここは読む。
//! 「同じファイルか」は、控えを取った時の更新日時と大きさを、いまのファイルと比べて決める。

use crate::config::{self, Pass};
use crate::http::{Ask, Reply};
use crate::routes::Core;
use crate::{paths, pyish, runs, writer};
use rusqlite::Connection;
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

type R<T> = Result<T, Pass>;

/// 軸で行を分けるとき、条件式に並べる値の字数・件数の上限（app.ROW_FILTER_MAX_CHARS・ROW_FILTER_MAX_VALUES）。
const ROW_FILTER_MAX_CHARS: i64 = 9000;
const ROW_FILTER_MAX_VALUES: i64 = 2500;
/// 「実績」の取り出す件数の上限（rne_run_stats の limit）。
const STATS_LIMIT: i64 = 400;

fn text(v: Option<&Value>) -> String {
    pyish::text_or_empty(v)
}

pub(crate) fn truthy(v: Option<&Value>) -> bool {
    v.is_some_and(pyish::truthy)
}

/// `int(v)`（読めなければ Pass）。
fn py_int(v: &Value) -> R<i64> {
    match pyish::int_opt(v) {
        Ok(Some(i)) => Ok(i),
        _ => Err(Pass),
    }
}

/// `int(v or 0)`。
pub(crate) fn int_or_zero(v: Option<&Value>) -> R<i64> {
    match v {
        Some(x) if pyish::truthy(x) => py_int(x),
        _ => Ok(0),
    }
}

/// 辞書のはずの値。辞書でなければ Python は `.get` で落ちるので Pass。
fn obj(v: &Value) -> R<&Map<String, Value>> {
    v.as_object().ok_or(Pass)
}

/// 並びのはずの値（None・空は空の並び）。辞書・字は Python の読み方が決まらないので Pass。
fn list(v: Option<&Value>) -> R<Vec<Value>> {
    match v {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(a)) => Ok(a.clone()),
        Some(x) if !pyish::truthy(x) => Ok(Vec::new()),
        _ => Err(Pass),
    }
}

// ---- SHA-1（軸の控えの置き場の名前に使う。Python の hashlib.sha1 と同じ） -------------------------------

fn sha1_hex(data: &[u8]) -> String {
    let (mut h0, mut h1, mut h2, mut h3, mut h4) = (0x6745_2301u32, 0xEFCD_AB89u32, 0x98BA_DCFEu32, 0x1032_5476u32, 0xC3D2_E1F0u32);
    let mut msg = data.to_vec();
    let bits = (data.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bits.to_be_bytes());
    for chunk in msg.chunks(64) {
        let mut w = [0u32; 80];
        for (i, b) in chunk.chunks(4).enumerate() {
            w[i] = u32::from_be_bytes([b[0], b[1], b[2], b[3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) = (h0, h1, h2, h3, h4);
        for (i, wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | (!b & d), 0x5A82_7999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9_EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC),
                _ => (b ^ c ^ d, 0xCA62_C1D6),
            };
            let t = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(*wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = t;
        }
        h0 = h0.wrapping_add(a);
        h1 = h1.wrapping_add(b);
        h2 = h2.wrapping_add(c);
        h3 = h3.wrapping_add(d);
        h4 = h4.wrapping_add(e);
    }
    format!("{h0:08x}{h1:08x}{h2:08x}{h3:08x}{h4:08x}")
}

// ---- 控えを読む ---------------------------------------------------------------------------------------

fn parse(s: &str) -> Option<Value> {
    serde_json::from_str(s).ok()
}

fn json_col(row: &Map<String, Value>, k: &str, default: Value) -> Value {
    row.get(k).and_then(Value::as_str).filter(|s| !s.is_empty()).and_then(parse).unwrap_or(default)
}

/// load_column_cache（RNE の列定義の控え。RNE が更新されていれば stale を付ける）。
pub(crate) fn load_column_cache(conn: &Connection, rp: &str, key: &str, sig: &(String, i64)) -> R<Option<Map<String, Value>>> {
    let rows = config::rows(conn, "SELECT * FROM rne_columns WHERE rne_key=?", &[rusqlite::types::Value::Text(key.to_string())])?;
    let Some(r) = rows.into_iter().next() else { return Ok(None) };
    let _ = rp;
    let stale = !sig.0.is_empty()
        && (r.get("rne_mtime_ns").and_then(Value::as_str) != Some(sig.0.as_str())
            || r.get("rne_size").and_then(Value::as_i64) != Some(sig.1));
    let mut out = Map::new();
    for k in ["rne_path", "column_count", "row_count", "source", "job_id", "job_name", "captured_at"] {
        out.insert(k.into(), r.get(k).cloned().unwrap_or(Value::Null));
    }
    out.insert("columns".into(), json_col(&r, "columns_json", json!([])));
    out.insert("stale".into(), json!(stale));
    out.insert("classify".into(), json_col(&r, "classify_json", json!([])));
    out.insert("condition".into(), json_col(&r, "condition_json", json!([])));
    Ok(Some(out))
}

/// load_rne_timing（この RNE の速さの控え）。
pub(crate) fn load_rne_timing(conn: &Connection, key: &str) -> R<Option<Map<String, Value>>> {
    let rows = config::rows(conn, "SELECT * FROM rne_timing WHERE rne_key=?", &[rusqlite::types::Value::Text(key.to_string())])?;
    let Some(r) = rows.into_iter().next() else { return Ok(None) };
    let or0 = |k: &str| r.get(k).filter(|v| pyish::truthy(v)).cloned().unwrap_or(json!(0));
    let mut out = Map::new();
    out.insert("execute".into(), or0("execute_seconds"));
    out.insert("save".into(), or0("save_seconds"));
    out.insert("total".into(), or0("total_seconds"));
    out.insert("rows".into(), r.get("rows").cloned().unwrap_or(Value::Null));
    out.insert("cols".into(), r.get("cols").cloned().unwrap_or(Value::Null));
    out.insert("measured_at".into(), r.get("measured_at").cloned().unwrap_or(Value::Null));
    Ok(Some(out))
}

/// normalize_split_shape（分け方の字）。
pub(crate) fn normalize_shape(v: &Value) -> String {
    let t = pyish::strip(&pyish::text_or_empty(Some(v))).to_lowercase();
    if ["auto", "column", "row", "grid"].contains(&t.as_str()) {
        t
    } else {
        "auto".into()
    }
}

/// load_split_plans（保存済みの分け方の割り当て。RNE が更新されていれば stale）。
pub(crate) fn load_split_plans(conn: &Connection, key: &str, sig: &(String, i64)) -> R<Vec<Map<String, Value>>> {
    let rows = config::rows(
        conn,
        "SELECT * FROM split_plans WHERE rne_key=? ORDER BY mode,parts",
        &[rusqlite::types::Value::Text(key.to_string())],
    )?;
    let mut out = Vec::new();
    for r in rows {
        let strict = |k: &str| r.get(k).and_then(Value::as_str).and_then(parse);
        // 割り当て・列・鍵のどれかが読めない行は飛ばす（Python も飛ばす）
        let (Some(body), Some(cols), Some(keys)) = (strict("plan_json"), strict("columns_json"), strict("keys_json")) else { continue };
        let rowspec = json_col(&r, "row_json", json!({}));
        let anchors_src = r.get("anchors_json").and_then(Value::as_str).filter(|s| !s.is_empty()).unwrap_or("[]");
        let anchors = parse(anchors_src).ok_or(Pass)?;
        let stale = !sig.0.is_empty()
            && (r.get("rne_mtime_ns").and_then(Value::as_str) != Some(sig.0.as_str())
                || r.get("rne_size").and_then(Value::as_i64) != Some(sig.1));
        let mut m = Map::new();
        m.insert("parts".into(), json!(r.get("parts").and_then(Value::as_i64).ok_or(Pass)?));
        m.insert("columns".into(), cols);
        m.insert("plan".into(), body);
        m.insert("keys".into(), keys);
        m.insert("mode".into(), json!(normalize_shape(r.get("mode").unwrap_or(&Value::Null))));
        m.insert("row".into(), rowspec);
        m.insert("anchors".into(), anchors);
        for k in ["observed_speedup", "rows", "cols", "source", "proven_at"] {
            m.insert(k.into(), r.get(k).cloned().unwrap_or(Value::Null));
        }
        m.insert("stale".into(), json!(stale));
        out.push(m);
    }
    Ok(out)
}

/// blocked_row_axes（このRNEで使えないと分かっている軸）。→ [(名前, {reason, values, parts, at})]（DB の並びのまま）。
pub(crate) fn blocked_row_axes(conn: &Connection, key: &str) -> R<Vec<(String, Value)>> {
    let rows = config::rows(
        conn,
        "SELECT axis_name,reason,values_count,parts,blocked_at FROM rne_axis_blocks WHERE rne_key=?",
        &[rusqlite::types::Value::Text(key.to_string())],
    )?;
    let mut out: Vec<(String, Value)> = Vec::new();
    for r in rows {
        let name = text(r.get("axis_name"));
        let v = json!({"reason": r.get("reason").cloned().unwrap_or(Value::Null), "values": r.get("values_count").cloned().unwrap_or(Value::Null),
                       "parts": r.get("parts").cloned().unwrap_or(Value::Null), "at": r.get("blocked_at").cloned().unwrap_or(Value::Null)});
        // Python は辞書にするので、同じ名前は後のものが残る
        match out.iter().position(|(n, _)| *n == name) {
            Some(i) => out[i].1 = v,
            None => out.push((name, v)),
        }
    }
    Ok(out)
}

/// 保存済みの割り当てを、実測の速さの大きい順に（同じなら DB の並びのまま。速さの無いものは 0 として最後）。
pub(crate) fn sort_by_speed(plans: &mut [Map<String, Value>]) {
    plans.sort_by(|a, b| {
        let key = |p: &Map<String, Value>| -p.get("observed_speedup").and_then(Value::as_f64).unwrap_or(0.0);
        key(a).partial_cmp(&key(b)).unwrap_or(std::cmp::Ordering::Equal)
    });
}

/// 軸の調査の控えの置き場（split_baseline_dir）。無ければ作る（Python も作る）。
pub(crate) fn baseline_dir(core: &Core, rp: &str, key: &str) -> R<PathBuf> {
    let b = core.bases().ok_or(Pass)?;
    let name = format!("{}_{}", paths::py_stem(rp), &sha1_hex(key.as_bytes())[..16]);
    let d = Path::new(&b.local_root).join("runtime").join("split_baseline").join(name);
    std::fs::create_dir_all(&d).map_err(|_| Pass)?;
    Ok(d)
}

/// read_axis_survey_raw（軸の調査の控えをそのまま読む）。
pub(crate) fn read_axis_survey(core: &Core, rp: &str, key: &str) -> R<Map<String, Value>> {
    let f = baseline_dir(core, rp, key)?.join("axes.json");
    if !f.is_file() {
        return Ok(Map::new());
    }
    let Some(raw) = std::fs::read(&f).ok().and_then(|b| String::from_utf8(b).ok()).and_then(|s| parse(&s)) else { return Ok(Map::new()) };
    match raw {
        Value::Object(m) => Ok(m),
        _ => Err(Pass), // 辞書でない控えは、Python が落ちる
    }
}

// ---- 軸が使えるか --------------------------------------------------------------------------------------

/// row_filter_cost（N 分割したとき、1 片が条件式へ並べる値の数と字数の見積もり）。
fn row_filter_cost(axis: &Map<String, Value>, parts: i64) -> R<(i64, i64)> {
    let vals: Vec<String> = list(axis.get("categories"))?.iter().map(pyish::py_str).collect();
    let count = match axis.get("category_count") {
        Some(v) if pyish::truthy(v) => py_int(v)?,
        _ => vals.len() as i64,
    };
    let parts = parts.max(2);
    if count < 2 {
        return Ok((0, 0));
    }
    let avg = if vals.is_empty() { 8.0 } else { vals.iter().map(|v| v.chars().count()).sum::<usize>() as f64 / vals.len() as f64 };
    let excluded = (count as f64 * (parts - 1) as f64 / parts as f64) as i64;
    Ok((excluded, (excluded as f64 * (avg + 1.0)) as i64))
}

/// axis_usable（その軸で行を分けられるか。使えるかどうかだけ）。
fn axis_usable(a: &Map<String, Value>, parts: i64) -> R<bool> {
    if truthy(a.get("is_time")) {
        let pr = match a.get("period") {
            Some(v) if pyish::truthy(v) => obj(v)?.clone(),
            _ => Map::new(),
        };
        return Ok(truthy(pr.get("from")) && truthy(pr.get("to")));
    }
    if truthy(a.get("over8000")) {
        return Ok(false);
    }
    let n = match a.get("category_count") {
        None | Some(Value::Null) => return Ok(false),
        Some(v) => py_int(v)?,
    };
    if n < 2 {
        return Ok(false);
    }
    let (cnt, chars) = row_filter_cost(a, parts)?;
    Ok(!(chars > ROW_FILTER_MAX_CHARS || cnt > ROW_FILTER_MAX_VALUES))
}

// ---- 一式を組む ---------------------------------------------------------------------------------------

/// split_shape_label（保存済みの割り当てを 1 語で）。
pub(crate) fn shape_label(shape: &str, pieces: i64, row_parts: i64) -> String {
    match shape {
        "row" => format!("行{}分割", if row_parts != 0 { row_parts } else { pieces }),
        "grid" => {
            let cols = if row_parts != 0 { (pieces.div_euclid(row_parts)).max(1) } else { pieces };
            format!("行{row_parts}×列{cols}（{pieces}片）")
        }
        _ => format!("列{pieces}分割"),
    }
}

/// split_plan_view（保存済みの割り当て 1 件を、画面へ出せる形に）。
pub(crate) fn plan_view(p: &Map<String, Value>, chosen: Option<&Map<String, Value>>) -> R<Value> {
    let row = obj(p.get("row").ok_or(Pass)?)?;
    let pieces = p.get("parts").and_then(Value::as_i64).ok_or(Pass)?;
    let row_parts_raw = row.get("parts").cloned().unwrap_or(json!(0));
    let row_parts = int_or_zero(Some(&row_parts_raw))?;
    let mode = text(p.get("mode"));
    Ok(json!({
        "shape": mode, "how": shape_label(&mode, pieces, row_parts), "pieces": pieces, "speedup": p.get("observed_speedup").cloned().unwrap_or(Value::Null),
        "raw_speedup": row.get("raw_speedup").cloned().unwrap_or(Value::Null), "axis": row.get("axis_name").cloned().unwrap_or(json!("")),
        "axis_seconds": row.get("axis_seconds").cloned().unwrap_or(Value::Null), "row_parts": row_parts_raw, "skew": row.get("skew").cloned().unwrap_or(Value::Null),
        "proven_at": p.get("proven_at").cloned().unwrap_or(Value::Null), "stale": p.get("stale").cloned().unwrap_or(json!(false)),
        "columns": p.get("columns").and_then(Value::as_array).map_or(0, Vec::len), "source": p.get("source").cloned().unwrap_or(json!("")),
        "rows": p.get("rows").cloned().unwrap_or(Value::Null), "cols": p.get("cols").cloned().unwrap_or(Value::Null),
        "chosen": chosen.is_some_and(|c| c.get("mode") == p.get("mode") && c.get("parts") == p.get("parts"))
    }))
}

/// ファイルの更新日時（この PC の時刻帯で、秒まで）。
fn modified_text(p: &str) -> String {
    std::fs::metadata(p)
        .and_then(|m| m.modified())
        .map(|t| chrono::DateTime::<chrono::Local>::from(t).format("%Y-%m-%dT%H:%M:%S").to_string())
        .unwrap_or_default()
}

/// rne_master_view（この RNE について控えてあるもの一式）。
pub(crate) fn master_view(core: &Core, conn: &Connection, job: &Map<String, Value>, cfg: &Map<String, Value>) -> R<Value> {
    let rp = config::rne_path(core, job, cfg).ok_or(Pass)?;
    let sig = runs::rne_signature(&rp);
    let key = runs::rne_key(&rp);
    let exists = std::fs::metadata(&rp).map(|m| m.is_file()).unwrap_or(false);
    let cached = load_column_cache(conn, &rp, &key, &sig)?.unwrap_or_default();
    let survey = read_axis_survey(core, &rp, &key)?;
    let timing = load_rne_timing(conn, &key)?.unwrap_or_default();
    let mut plans = load_split_plans(conn, &key, &sig)?;
    let blocks = blocked_row_axes(conn, &key)?;
    let axes = list(survey.get("axes"))?;
    let columns = list(cached.get("columns"))?;
    let classify = list(cached.get("classify"))?;
    let condition = list(cached.get("condition"))?;

    let col_fresh = !cached.is_empty() && !truthy(cached.get("stale"));
    let survey_mtime = match survey.get("rne_mtime_ns") {
        Some(v) if pyish::truthy(v) => pyish::py_str(v),
        _ => String::new(),
    };
    let axis_fresh = !axes.is_empty() && survey_mtime == sig.0 && int_or_zero(survey.get("rne_size"))? == sig.1;
    let have = !columns.is_empty() && !axes.is_empty();
    let (state, why) = if !exists {
        ("missing", "RNEファイルが見つかりません")
    } else if !have {
        ("none", "まだ調査していません")
    } else if col_fresh && axis_fresh {
        ("fresh", "調査したときと同じファイルです。調べ直す必要はありません")
    } else {
        ("stale", "RNEが更新されています。調べ直してください")
    };

    let mut removable = 0;
    for x in &classify {
        if truthy(obj(x)?.get("removable")) {
            removable += 1;
        }
    }
    let mut usable_axes: Vec<&Map<String, Value>> = Vec::new();
    for a in &axes {
        let a = obj(a)?;
        if axis_usable(a, 2)? {
            usable_axes.push(a);
        }
    }
    let axis_list: Vec<Value> = usable_axes
        .iter()
        .take(200)
        .map(|a| {
            json!({"name": a.get("name").cloned().unwrap_or(json!("")), "location": a.get("location").cloned().unwrap_or(json!("")),
                   "index": a.get("index").cloned().unwrap_or(json!(0)), "type_name": a.get("type_name").cloned().unwrap_or(json!("")),
                   "is_time": truthy(a.get("is_time")), "category_count": a.get("category_count").cloned().unwrap_or(Value::Null),
                   "usable": true, "enough": a.get("enough").is_none_or(pyish::truthy)})
        })
        .collect();
    let blocked: Vec<Value> = blocks
        .iter()
        .map(|(k, v)| json!({"name": k, "reason": v.get("reason").cloned().unwrap_or(json!("")), "values": v.get("values"), "at": v.get("at").cloned().unwrap_or(json!(""))}))
        .collect();
    // 割り当ては、実測の速さの大きい順（同じなら DB の並び）
    sort_by_speed(&mut plans);
    let plan_views: Vec<Value> = plans.iter().map(|p| plan_view(p, None)).collect::<R<_>>()?;
    let file_modified = if exists { modified_text(&rp) } else { String::new() };
    let col_list: Vec<Value> = columns.iter().take(400).map(|x| json!(pyish::py_str(x))).collect();
    Ok(json!({
        "rne": rp, "exists": exists, "state": state, "why": why,
        "file": {"mtime_ns": sig.0, "size": sig.1, "modified": file_modified},
        "columns": {"have": !columns.is_empty(), "count": columns.len(), "removable": removable, "fixed": classify.len() - removable,
                    "condition": condition.len(), "captured_at": cached.get("captured_at").cloned().unwrap_or(json!("")), "fresh": col_fresh,
                    "source": cached.get("source").cloned().unwrap_or(json!("")), "list": col_list},
        "axes": {"have": !axes.is_empty(), "count": axes.len(), "usable": usable_axes.len(), "list": axis_list,
                 "captured_at": survey.get("taken_at").cloned().unwrap_or(json!("")), "fresh": axis_fresh, "blocked": blocked},
        "timing": {"have": !timing.is_empty(), "total": timing.get("total").cloned().unwrap_or(Value::Null), "execute": timing.get("execute").cloned().unwrap_or(Value::Null),
                   "save": timing.get("save").cloned().unwrap_or(Value::Null), "rows": timing.get("rows").cloned().unwrap_or(Value::Null),
                   "cols": timing.get("cols").cloned().unwrap_or(Value::Null), "measured_at": timing.get("measured_at").cloned().unwrap_or(json!(""))},
        "plans": plan_views
    }))
}

/// rne_run_stats（RNE 単位の実績を、条件別にまとめる）。
fn run_stats(conn: &Connection, rne_path: &str) -> R<Value> {
    let rows = config::rows(
        conn,
        "SELECT * FROM rne_runs WHERE rne_key=? ORDER BY id DESC LIMIT ?",
        &[rusqlite::types::Value::Text(runs::rne_key(rne_path)), rusqlite::types::Value::Integer(STATS_LIMIT)],
    )?;
    let elapsed = |r: &Map<String, Value>| r.get("elapsed").and_then(Value::as_f64).unwrap_or(0.0);
    let ok: Vec<&Map<String, Value>> =
        rows.iter().filter(|r| r.get("status").and_then(Value::as_str) == Some("ok") && elapsed(r) > 0.0).collect();
    let group = |key: &str, label: &str| -> R<Value> {
        let mut g: Vec<(String, Vec<f64>)> = Vec::new();
        for r in &ok {
            let mut k = match r.get(key) {
                Some(v) if pyish::truthy(v) => pyish::py_str(v),
                _ => String::new(),
            };
            if key == "hour" {
                k = format!("{:02}時台", int_or_zero(r.get("hour"))?);
            }
            if k.is_empty() {
                k = "（記録なし）".into();
            }
            match g.iter_mut().find(|(n, _)| *n == k) {
                Some((_, v)) => v.push(elapsed(r)),
                None => g.push((k, vec![elapsed(r)])),
            }
        }
        let r1 = crate::applog::round1;
        let mut out: Vec<(f64, Value)> = g
            .into_iter()
            .map(|(k, v)| {
                let avg = r1(v.iter().sum::<f64>() / v.len() as f64);
                let min = v.iter().cloned().fold(f64::INFINITY, f64::min);
                let max = v.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
                (avg, json!({"key": k, "runs": v.len(), "avg": avg, "min": r1(min), "max": r1(max)}))
            })
            .collect();
        out.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        Ok(json!({"label": label, "items": out.into_iter().map(|x| x.1).collect::<Vec<_>>()}))
    };
    let keep = [
        "finished_at",
        "status",
        "trigger",
        "how",
        "shape",
        "parts",
        "row_axis",
        "rows",
        "cols",
        "elapsed",
        "execute_seconds",
        "save_seconds",
        "merge_seconds",
        "axis_seconds",
        "transfer_bytes",
        "transfer_kbs",
        "host",
        "cpu",
        "format",
        "engine",
    ];
    let runs_view: Vec<Value> = rows
        .iter()
        .take(60)
        .map(|r| Value::Object(keep.iter().map(|k| ((*k).to_string(), r.get(*k).cloned().unwrap_or(Value::Null))).collect()))
        .collect();
    Ok(json!({"total": rows.len(), "ok": ok.len(), "runs": runs_view,
              "groups": {"how": group("how", "分け方")?, "hour": group("hour", "時間帯")?, "host": group("host", "PC")?,
                         "trigger": group("trigger", "きっかけ")?, "format": group("format", "出力形式")?}}))
}

// ---- 受け口 -------------------------------------------------------------------------------------------

/// 保存済みの対象を選ぶ（`job_id` が真で、その id の対象があるとき）。
pub(crate) fn pick_job(cfg: &Map<String, Value>, data: &Map<String, Value>) -> R<Option<Map<String, Value>>> {
    let Some(id) = data.get("job_id").filter(|v| pyish::truthy(v)) else { return Ok(None) };
    // id が字でない（数など）ときは、Python の == の読み方に合わせにくいので決めない
    let Value::String(id) = id else { return Err(Pass) };
    Ok(cfg
        .get("jobs")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_object)
        .find(|j| j.get("id").and_then(Value::as_str) == Some(id.as_str()))
        .cloned())
}

pub(crate) fn pick_job_failed() -> Reply {
    Reply::json(200, &json!({"ok": false, "error": "保存済みの対象を選んでください"}))
}

/// POST /api/rne-master
pub(crate) fn post_master(core: &Core, ask: &Ask, _: &[String]) -> Reply {
    master(core, ask).unwrap_or_else(|_| Reply::pass())
}

fn master(core: &Core, ask: &Ask) -> R<Reply> {
    let data = crate::writer::body_object(ask, false)?;
    let (cfg, (view, stats)) = config::read_with(core, |cfg, conn| {
        let Some(job) = pick_job(cfg, &data)? else { return Ok((None, None)) };
        let view = master_view(core, conn, &job, cfg)?;
        let stats = if truthy(data.get("stats")) { Some(run_stats(conn, &text(view.get("rne")))?) } else { None };
        Ok((Some((job, view)), stats))
    })?;
    let _ = cfg;
    let Some((job, view)) = view else { return Ok(pick_job_failed()) };
    let count = |a: &str| view[a]["count"].clone();
    core.log(&format!(
        "RNE_MASTER job={} state={} 列={} 軸={} 割り当て={}{}",
        text(job.get("name")),
        text(view.get("state")),
        pyish::py_str(&count("columns")),
        pyish::py_str(&count("axes")),
        view["plans"].as_array().map_or(0, Vec::len),
        stats.as_ref().map(|s| format!(" 実績={}件", pyish::py_str(&s["total"]))).unwrap_or_default()
    ));
    Ok(Reply::json(200, &json!({"ok": true, "job": job.get("name").cloned().unwrap_or(Value::Null), "master": view, "stats": stats})))
}

/// POST /api/rne-master/clear-blocks
pub(crate) fn post_clear_blocks(core: &Core, ask: &Ask, _: &[String]) -> Reply {
    clear_blocks(core, ask).unwrap_or_else(|_| Reply::pass())
}

fn clear_blocks(core: &Core, ask: &Ask) -> R<Reply> {
    let data = crate::writer::body_object(ask, false)?;
    let (cfg, job) = config::read_with(core, |cfg, _| pick_job(cfg, &data))?;
    let Some(job) = job else { return Ok(pick_job_failed()) };
    let rp = config::rne_path(core, &job, &cfg).ok_or(Pass)?;
    let key = runs::rne_key(&rp);
    let n = writer::transact(core, |tx, _| {
        let n = tx.execute("DELETE FROM rne_axis_blocks WHERE rne_key=?", rusqlite::params![key]).map_err(|_| Pass)?;
        Ok(n)
    })?;
    writer::mark_dirty(core);
    core.log(&format!("ROW_AXIS_BLOCK_CLEAR rne={rp} removed={n}"));
    // 取り消したあとの控えを、読み直して返す
    let (_, view) = config::read_with(core, |cfg, conn| master_view(core, conn, &job, cfg))?;
    Ok(Reply::json(200, &json!({"ok": true, "removed": n, "master": view})))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha1_matches_known_vectors() {
        assert_eq!(sha1_hex(b""), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
        assert_eq!(sha1_hex(b"abc"), "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(sha1_hex(b"The quick brown fox jumps over the lazy dog"), "2fd4e1c67a2d28fced849ee1bb76e7391b93eb12");
        // 64 字をまたぐ長さ
        assert_eq!(sha1_hex(&[b'a'; 1000]), "291e9a6c66994949b57ba5e650361e98fc36b1ba");
    }

    #[test]
    fn shape_labels_match_the_screen_words() {
        assert_eq!(shape_label("column", 3, 0), "列3分割");
        assert_eq!(shape_label("row", 4, 2), "行2分割");
        assert_eq!(shape_label("row", 4, 0), "行4分割");
        assert_eq!(shape_label("grid", 6, 2), "行2×列3（6片）");
        assert_eq!(shape_label("grid", 1, 2), "行2×列1（1片）");
        assert_eq!(shape_label("auto", 2, 0), "列2分割");
        // 行の片数があるときは、その数を言う（片数ではなく）。格子は 片数 ÷ 行の片数 を列にし、割り切れなければ切り捨て、0 にはしない
        assert_eq!(shape_label("row", 9, 3), "行3分割");
        assert_eq!(shape_label("grid", 7, 2), "行2×列3（7片）");
        assert_eq!(shape_label("grid", 1, 4), "行4×列1（1片）", "割ると 0 になるときは 1");
    }
}
