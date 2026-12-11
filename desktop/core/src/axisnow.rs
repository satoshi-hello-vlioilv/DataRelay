//! 実行の直前に、行を分ける軸と値をサーバーから読み直す（app.py の resolve_axis_now。段 N4-10）。
//!
//! 事前に調べた一覧は目安にしかならない。仕掛のように件数が動くものは、調べた時点と実行する時点で値の顔ぶれが変わる。
//! 分割点は、いつも「いま返ってきた値」から決める。軸が名前で決まっていて、その軸の事前の情報（hint）があるときは、
//! 全部の管理ポイントを読み直さずにその軸だけを使う（読み直しに 30 秒以上かかる RNE がある）。使えなければ読み直して選び直す。
//! 読み取りは別のプロセス（--navi-worker の inspect）。軸の選び方・散らばりは rowaxis.rs・rowplan.rs。
//! まだ実行から呼ばれない（分割で取る道を Rust へ移す段で使う）。
use crate::axisplan;
use crate::rowaxis::{self, Axis, Blocked};
use crate::routes::Core;
use crate::{config, inspectrun, joinplan, pyish, rnemaster, rowplan, runs, schedule};
use serde_json::{json, Map, Value};
use std::collections::HashSet;
use std::path::Path;
use std::time::Duration;

/// 軸の決め方（choice）。None なら既定。
pub type Choice<'a> = Option<&'a Map<String, Value>>;

fn text(v: Option<&Value>) -> String {
    v.filter(|x| pyish::truthy(x)).map(pyish::py_str).unwrap_or_default()
}

/// 軸の読み直しの結果（Python の out と同じ形）。`log` には Python が log.info・warning に出す文を足す。
#[allow(clippy::too_many_arguments)]
pub fn resolve_axis_now(
    core: &Core,
    exe: &Path,
    job: &Map<String, Value>,
    cfg: &Map<String, Value>,
    rne_path: &str,
    parts: i64,
    prefer: &str,
    hint: Option<&Map<String, Value>>,
    line: &str,
    choice: Choice,
    log: &mut Vec<String>,
) -> Result<Map<String, Value>, ()> {
    let mut out = Map::new();
    out.insert("axis".into(), Value::Null);
    out.insert("ranked".into(), json!([]));
    out.insert("error".into(), json!(""));
    out.insert("parts".into(), json!(0));
    out.insert("drift".into(), Value::Null);
    out.insert("why".into(), json!(""));
    let mut ch: Map<String, Value> = choice.cloned().unwrap_or_default();
    if !prefer.is_empty() {
        ch = Map::new();
        ch.insert("mode".into(), json!("name"));
        ch.insert("name".into(), json!(prefer));
    }
    let mode = rowaxis::normalize_mode(ch.get("mode"));
    let settings = cfg.get("settings").and_then(Value::as_object).cloned().unwrap_or_default();
    let timeout = match settings.get("split_trial_timeout_seconds") {
        None => 1800,
        Some(v) if !pyish::truthy(v) => 1800,
        Some(v) => pyish::int_or(Some(v), 1800).map_err(|_| ())?,
    };
    let timeout = Duration::from_secs(timeout.max(0) as u64);
    // 使う軸が名前で決まっているなら、全部の管理ポイントを読み直す必要はない
    let want = if mode == "name" { pyish::strip(&text(ch.get("name"))).to_string() } else { String::new() };
    let hint = hint.filter(|h| !h.is_empty());
    let pinned: Option<Map<String, Value>> =
        hint.filter(|h| !want.is_empty() && pyish::strip(&text(h.get("name"))) == want).cloned();
    let read_axes = |log: &mut Vec<String>| -> Map<String, Value> {
        let mut j = job.clone();
        j.insert("_read_names".into(), json!(true));
        let r = inspectrun::run_inspect_worker(core, exe, &j, cfg, &["axes".to_string()], timeout);
        let _ = log;
        r
    };
    let mut ins: Map<String, Value>;
    if let Err(e) = inspectrun::navi_login(core, cfg) {
        out.insert("error".into(), json!(e));
        return Ok(out);
    }
    match &pinned {
        None => ins = read_axes(log),
        Some(p) => {
            ins = Map::new();
            ins.insert("ok".into(), json!(true));
            ins.insert("axes".into(), json!([Value::Object(p.clone())]));
            log.push(format!(
                "AXIS_NOW_PINNED rne={rne_path} 軸={}（{}{}番目）名前で決まっているので、ほかの管理ポイントは読み直しません",
                pyish::py_str(p.get("name").unwrap_or(&Value::Null)),
                text(p.get("location")),
                pyish::int_or(p.get("index"), 0).unwrap_or(0) + 1
            ));
        }
    }
    let read_error = |ins: &Map<String, Value>| -> String {
        match ins.get("error") {
            Some(e) if pyish::truthy(e) => pyish::py_str(e),
            _ => "管理ポイントを読み取れませんでした".to_string(),
        }
    };
    if !pyish::truthy(ins.get("ok").unwrap_or(&Value::Null)) {
        out.insert("error".into(), json!(read_error(&ins)));
        return Ok(out);
    }
    let axes_of = |ins: &Map<String, Value>| -> Vec<Map<String, Value>> {
        ins.get("axes").and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x.as_object().cloned()).collect()).unwrap_or_default()
    };
    let mut got = axes_of(&ins);
    // 直近の出力、実行の記録、過去にサーバーが拒否した軸（読み込みは 1 つの写しから）
    let (_, (output, blocked)) = config::read_with(core, |_, conn| {
        let runs_ = schedule::job_runs(conn)?;
        let bases = core.bases().ok_or(config::Pass)?;
        let output = joinplan::viewer_output_path(core, &bases, job, cfg, &runs_);
        let key = runs::rne_key(rne_path);
        let blocked: Blocked = rnemaster::blocked_row_axes(conn, &key)?
            .into_iter()
            .map(|(n, v)| (n, v.get("reason").filter(|x| pyish::truthy(x)).map(pyish::py_str).unwrap_or_default()))
            .collect();
        Ok((output, blocked))
    })
    .map_err(|_| ())?;
    let names_of = |a: &[Map<String, Value>]| -> Vec<String> { a.iter().map(|x| x.get("name").map_or("None".to_string(), pyish::py_str)).collect() };
    let mut scores = rowplan::axis_balance_scores(&output, job, &names_of(&got)).map_err(|_| ())?;
    let want_parts = parts.max(2);
    let index = pyish::int_or(ch.get("index").filter(|v| pyish::truthy(v)), 1).map_err(|_| ())?;
    let name_arg = text(ch.get("name"));
    let (mut axis, mut ranked, mut why) =
        rowaxis::pick_row_axis_by_mode(&got, want_parts, &mode, index, &name_arg, &scores, &blocked).map_err(|_| ())?;
    if let (Some(p), None) = (&pinned, &axis) {
        // 名指しした軸が、いまは使えない。速さのために間違った軸で分けるより、読み直して選び直す
        log.push(format!(
            "AXIS_NOW_PINNED_FALLBACK rne={rne_path} 軸={} が使えないため、全部の管理ポイントを読み直します（{why}）",
            pyish::py_str(p.get("name").unwrap_or(&Value::Null))
        ));
        ins = read_axes(log);
        if !pyish::truthy(ins.get("ok").unwrap_or(&Value::Null)) {
            out.insert("error".into(), json!(read_error(&ins)));
            return Ok(out);
        }
        got = axes_of(&ins);
        scores = rowplan::axis_balance_scores(&output, job, &names_of(&got)).map_err(|_| ())?;
        let r = rowaxis::pick_row_axis_by_mode(&got, want_parts, &mode, index, &name_arg, &scores, &blocked).map_err(|_| ())?;
        (axis, ranked, why) = r;
    }
    if !blocked.is_empty() {
        let mut names: Vec<&String> = blocked.keys().collect();
        names.sort();
        log.push(format!("ROW_AXIS_BLOCKS rne={rne_path} 使わない軸={}", names.iter().map(|s| s.as_str()).collect::<Vec<_>>().join("、")));
    }
    out.insert("ranked".into(), Value::Array(ranked.iter().cloned().map(Value::Object).collect()));
    out.insert("why".into(), json!(why));
    let aname = axis.as_ref().map(|a| text(a.get("name")));
    let lost = aname.as_ref().and_then(|n| scores.get(n)).map_or(0, |s| s.blank_rows);
    if lost != 0 {
        log.push(format!(
            "AXIS_BLANK_RISK rne={rne_path} 軸={} 値が空の行が{lost}行あります。この軸で分けるとその行が結果から落ちます",
            aname.clone().unwrap_or_default()
        ));
        out.insert("blank_rows".into(), json!(lost));
    }
    let Some(mut axis_v) = axis else {
        let shown: Vec<String> = ranked
            .iter()
            .take(6)
            .map(|x| format!("{}/{}（{}）", text(x.get("location")), text(x.get("name")), text(x.get("reason"))))
            .collect();
        let tail = if ranked.is_empty() { "（管理ポイントを1つも読み取れませんでした）".to_string() } else { format!("（読み取れた軸: {}）", shown.join("、")) };
        out.insert(
            "error".into(),
            json!(format!(
                "いま行を分けられる管理ポイントがありません。表側・表頭・条件のどれかに「2種類以上の値を持つ管理ポイント」または「期間が設定された時間型」が要ります。{tail}"
            )),
        );
        return Ok(out);
    };
    // 使う軸が決まってから、その 1 本の値を読み切る。ここで全部そろわなければ分けない
    if !pyish::truthy(axis_v.get("is_time").unwrap_or(&Value::Null)) {
        let mut j = job.clone();
        j.insert("_read_names".into(), json!(true));
        let mut spec = Map::new();
        for (to, from) in [("column", "name"), ("locate", "locate"), ("location", "location"), ("index", "index")] {
            spec.insert(to.into(), axis_v.get(from).cloned().ok_or(())?);
        }
        j.insert("_axis".into(), Value::Object(spec));
        let vs = inspectrun::run_inspect_worker(core, exe, &j, cfg, &["axis_values".to_string()], timeout);
        let vs_ok = pyish::truthy(vs.get("ok").unwrap_or(&Value::Null));
        let av: Map<String, Value> =
            if vs_ok { vs.get("axis_values").filter(|v| pyish::truthy(v)).and_then(Value::as_object).cloned().unwrap_or_default() } else { Map::new() };
        if !vs_ok {
            let e = match vs.get("error") {
                Some(e) if pyish::truthy(e) => pyish::py_str(e),
                _ => "軸の値を読めませんでした".to_string(),
            };
            out.insert("error".into(), json!(e));
            return Ok(out);
        }
        let values = av.get("values").filter(|v| pyish::truthy(v)).cloned().unwrap_or(json!([]));
        axis_v.insert("categories".into(), values.clone());
        axis_v.insert("category_count".into(), av.get("count").cloned().unwrap_or(Value::Null));
        axis_v.insert("category_error".into(), json!(text(av.get("error"))));
        axis_v.insert("load_form".into(), json!(text(av.get("load_form"))));
        if !pyish::truthy(av.get("complete").unwrap_or(&Value::Null)) {
            let n = values.as_array().map_or(0, Vec::len);
            out.insert(
                "error".into(),
                json!(format!(
                    "「{}」の値を全部は読めませんでした（{}種のうち{n}種）。一部だけで分けると、読めなかった値の行が結果から落ちるため中止します",
                    text(axis_v.get("name")),
                    pyish::py_str(av.get("count").unwrap_or(&Value::Null))
                )),
            );
            out.insert("axis".into(), Value::Object(axis_v));
            return Ok(out);
        }
        log.push(format!(
            "AXIS_NOW_VALUES 軸={} 値={}種 読み込み={}",
            text(axis_v.get("name")),
            values.as_array().map_or(0, Vec::len),
            text(axis_v.get("load_form"))
        ));
    }
    let usable = axisplan::axis_usable_parts(&axis_v, parts).map_err(|_| ())?;
    out.insert("parts".into(), json!(usable));
    let aname = text(axis_v.get("name"));
    let tag = if line.is_empty() { String::new() } else { format!(" line={line}") };
    if let Some(h) = hint {
        let is_time = |m: &Map<String, Value>| pyish::truthy(m.get("is_time").unwrap_or(&Value::Null));
        let count = |m: &Map<String, Value>| -> Result<i64, ()> {
            if is_time(m) {
                Ok(0)
            } else {
                pyish::int_or(m.get("category_count").filter(|v| pyish::truthy(v)), 0).map_err(|_| ())
            }
        };
        let (before, after) = (count(h)?, count(&axis_v)?);
        let set_of = |m: &Map<String, Value>| -> Vec<String> {
            let mut seen = HashSet::new();
            m.get("categories")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter(|x| seen.insert(x.to_string())).map(pyish::py_str).collect())
                .unwrap_or_default()
        };
        let (hs, ns) = (set_of(h), set_of(&axis_v));
        let full = !is_time(h) && before != 0 && hs.len() as i64 >= before;
        let hset: HashSet<&String> = hs.iter().collect();
        let nset: HashSet<&String> = ns.iter().collect();
        let mut gone: Vec<String> = if full { hs.iter().filter(|x| !nset.contains(x)).cloned().collect() } else { vec![] };
        let mut added: Vec<String> = if full { ns.iter().filter(|x| !hset.contains(x)).cloned().collect() } else { vec![] };
        gone.sort();
        added.sort();
        let sample = |v: &[String]| -> Vec<String> { v.iter().take(8).cloned().collect() };
        out.insert(
            "drift".into(),
            json!({"before": before, "after": after, "added": added.len(), "gone": gone.len(), "diff": after - before,
                   "compared": if full { "values" } else { "count" }, "added_sample": sample(&added), "gone_sample": sample(&gone),
                   "same_axis": h.get("name") == axis_v.get("name")}),
        );
        let how = if full {
            format!("増={} 減={}", added.len(), gone.len())
        } else if after == before {
            "差なし".to_string()
        } else {
            format!("差={:+}（事前は見本のみ）", after - before)
        };
        let short = if usable == parts { String::new() } else { format!("（頼まれた{parts}分割には足りないので{usable}分割にします）") };
        log.push(format!("AXIS_NOW{tag} rne={rne_path} 軸={aname} 事前={before}種 → いま={after}種（{how}）分割数={usable}{short}"));
    } else {
        log.push(format!(
            "AXIS_NOW{tag} rne={rne_path} 軸={aname}（{} {}番目 / {}）いまの値={}種 分割数={usable}",
            text(axis_v.get("location")),
            pyish::int_or(axis_v.get("index"), 0).unwrap_or(0) + 1,
            text(axis_v.get("type_name")),
            pyish::py_str(axis_v.get("category_count").unwrap_or(&Value::Null))
        ));
    }
    out.insert("axis".into(), Value::Object(axis_v));
    log.push(format!("AXIS_NOW_CHOICE rne={rne_path} 決め方={} → {}", rowaxis::normalize_mode(choice.and_then(|c| c.get("mode"))), text(out.get("why"))));
    let _ = Axis::new;
    Ok(out)
}
