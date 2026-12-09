//! 列分割の効き目を見積もる計算（lib/navi_split.py と app.py の split_* 。段 N3b-4）。
//!
//! 分割の効き目を決めるのは列数ではなくデータ量と、回線の空き。計算は純粋な数式で、時計もファイルも触らない（保存済みの実測を読む部分だけ別）。
//!   split_payload_profile … 全パートに複製される固定列と、分割できる列のデータ量の割合
//!   split_transfer_ratio  … 1 パートが運ぶ量の、分割なしに対する割合
//!   predict_split_gain    … 分割したときの所要時間の見込み（1.0=変わらない）
//!   split_volume_cap      … データ量から見た分割数の上限
//!   recommend_split_parts … 効果が最大になるパート数（得にならなければ 1）
//!   split_gain_reason     … 見込みの内訳（画面へそのまま出せる形）
//!   pick_anchor_columns   … 全パートに残す「錨」の列（担当列が全部空の行が落ちないように）
//! 丸めは Python の round（表せる値どおりに、ちょうど半分は偶数へ）と同じ。

use serde_json::{json, Map, Value};
use std::collections::HashMap;

/// round(x, n)（Python と同じ丸め）。
pub fn round_n(x: f64, n: usize) -> f64 {
    format!("{x:.n$}").parse().unwrap_or(x)
}

/// Python の `a // b`（float。fmod から組み立てる決まり）。
pub fn floor_div(a: f64, b: f64) -> f64 {
    let m = a % b;
    let mut div = (a - m) / b;
    if m != 0.0 && (b < 0.0) != (m < 0.0) {
        div -= 1.0;
    }
    if div != 0.0 {
        let f = div.floor();
        if div - f > 0.5 {
            f + 1.0
        } else {
            f
        }
    } else {
        0.0_f64.copysign(a / b)
    }
}

/// 列ごとの重み（column_weights の答えのうち、見積もりに使う部分）。
#[derive(Debug, Clone, Default)]
pub struct Weights {
    pub rows: i64,
    pub total_bytes: i64,
    /// 列名 → (bytes, fill_ratio)
    pub columns: HashMap<String, (i64, f64)>,
    /// 列名 → 行ごとの埋まり（0/1）
    pub masks: HashMap<String, Vec<u8>>,
}

impl Weights {
    pub fn from_json(v: &Value) -> Option<Weights> {
        let o = v.as_object().filter(|o| !o.is_empty())?;
        let mut w = Weights {
            rows: o.get("rows").and_then(Value::as_i64).unwrap_or(0),
            total_bytes: o.get("total_bytes").and_then(Value::as_i64).unwrap_or(0),
            ..Default::default()
        };
        if let Some(c) = o.get("columns").and_then(Value::as_object) {
            for (k, x) in c {
                w.columns.insert(
                    k.clone(),
                    (x.get("bytes").and_then(Value::as_i64).unwrap_or(0), x.get("fill_ratio").and_then(Value::as_f64).unwrap_or(0.0)),
                );
            }
        }
        if let Some(m) = o.get("masks").and_then(Value::as_object) {
            for (k, x) in m {
                w.masks
                    .insert(k.clone(), x.as_array().map(|a| a.iter().map(|b| b.as_u64().unwrap_or(0) as u8).collect()).unwrap_or_default());
            }
        }
        Some(w)
    }
}

/// 実行の内訳の実測（load_rne_timing の答え）。
#[derive(Debug, Clone, Copy, Default)]
pub struct Timing {
    pub execute: f64,
    pub save: f64,
    pub total: f64,
}

impl Timing {
    pub fn from_json(v: &Value) -> Option<Timing> {
        let o = v.as_object().filter(|o| !o.is_empty())?;
        let f = |k: &str| o.get(k).and_then(Value::as_f64).unwrap_or(0.0);
        Some(Timing { execute: f("execute"), save: f("save"), total: f("total") })
    }
}

/// 回線の様子（split_link_profile の答えのうち、見積もりに使う headroom）。
pub fn headroom_of(link: &Value) -> Option<f64> {
    link.get("headroom").and_then(Value::as_f64).filter(|h| *h != 0.0)
}

pub struct Payload {
    pub unit: &'static str,
    pub fixed: i64,
    pub splittable: i64,
    pub total: i64,
    pub fixed_share: f64,
    pub splittable_share: f64,
}

impl Payload {
    pub fn to_json(&self) -> Value {
        json!({"unit": self.unit, "fixed": self.fixed, "splittable": self.splittable, "total": self.total,
               "fixed_share": self.fixed_share, "splittable_share": self.splittable_share})
    }
}

/// データ量が「全パートに複製される固定列」と「分割できる列」にどう分かれているか。
pub fn split_payload_profile(columns: &[String], removable: &[String], weights: Option<&Weights>) -> Payload {
    let rem: std::collections::HashSet<&String> = removable.iter().collect();
    let cw = weights.map(|w| &w.columns).filter(|c| !c.is_empty());
    let (rb, kb, unit) = match cw {
        Some(cw) => {
            let b = |c: &String| cw.get(c).map_or(0, |x| x.0);
            (
                columns.iter().filter(|c| rem.contains(c)).map(b).sum::<i64>(),
                columns.iter().filter(|c| !rem.contains(c)).map(b).sum::<i64>(),
                "bytes",
            )
        }
        None => {
            let rb = columns.iter().filter(|c| rem.contains(c)).count() as i64;
            (rb, columns.len() as i64 - rb, "columns")
        }
    };
    let total = if rb + kb == 0 { 1 } else { rb + kb };
    Payload {
        unit,
        fixed: kb,
        splittable: rb,
        total,
        fixed_share: round_n(kb as f64 / total as f64, 4),
        splittable_share: round_n(rb as f64 / total as f64, 4),
    }
}

/// 1 パートが運ぶデータ量の、分割なしに対する割合。固定列は全パートが運ぶので、ここが下限になる。
pub fn split_transfer_ratio(columns: &[String], removable: &[String], parts: i64, weights: Option<&Weights>) -> f64 {
    let pf = split_payload_profile(columns, removable, weights);
    if parts < 2 || pf.splittable == 0 {
        return 1.0;
    }
    (pf.fixed as f64 + pf.splittable as f64 / parts as f64) / pf.total as f64
}

/// パート数に対する並列転送の効き目。回線の空き以上には伸びない。実測が無いときは控えめな見積もり。
pub fn split_speedup_estimate(parts: i64, headroom: Option<f64>) -> f64 {
    let parts = parts.max(1);
    if parts == 1 {
        return 1.0;
    }
    match headroom {
        Some(h) => (parts as f64).min(h),
        None => 1.0 + 1.5 * (1.0 - 1.0 / parts as f64),
    }
}

/// 分割したときの所要時間の見込み（1.0=変わらない、0.6 なら 4 割短縮）。縮むのは結果の転送・保存だけ。
pub fn predict_split_gain(
    columns: &[String],
    removable: &[String],
    parts: i64,
    timing: Option<&Timing>,
    weights: Option<&Weights>,
    headroom: Option<f64>,
) -> f64 {
    let rem: std::collections::HashSet<&String> = removable.iter().collect();
    if parts < 2 || !columns.iter().any(|c| rem.contains(c)) {
        return 1.0;
    }
    let ratio = split_transfer_ratio(columns, removable, parts, weights);
    if let Some(t) = timing.filter(|t| t.execute > 0.0) {
        let (ex, sv) = (t.execute, t.save);
        let total = if t.total != 0.0 { t.total } else { ex + sv };
        let other = (total - ex - sv).max(0.0);
        let base = ex + sv + other;
        if base <= 0.0 {
            return 1.0;
        }
        let sp = split_speedup_estimate(parts, headroom);
        let transfer = if sp != 0.0 { sv * ratio * parts as f64 / sp } else { sv * ratio };
        return round_n((ex + transfer + other) / base, 3);
    }
    ratio / split_speedup_estimate(parts, headroom)
}

/// データ量から見た、分割数の上限。→ (上限、注記)。パートを増やすたびに固定費がかかるので、小さなデータを細かく割らない。
pub fn split_volume_cap(
    weights: Option<&Weights>,
    timing: Option<&Timing>,
    min_part_mb: f64,
    min_gain_seconds: f64,
) -> (Option<i64>, String) {
    let total = weights.map_or(0, |w| w.total_bytes);
    if total == 0 {
        return (None, "データ量が不明".into());
    }
    let mb = total as f64 / 1024.0 / 1024.0;
    let cap = (floor_div(mb, min_part_mb.max(0.1)) as i64).max(1);
    let note = format!("総データ量 {mb:.1}MB / 1パートあたり最低 {}MB とすると上限 {cap}分割", crate::pyish::py_str(&json!(min_part_mb)));
    if let Some(t) = timing.filter(|t| t.save > 0.0) {
        if t.save < min_gain_seconds * 2.0 {
            return (Some(1), format!("{note} / 転送が {:.0}秒しかなく、分割しても実時間の得が小さい", t.save));
        }
    }
    (Some(cap), note)
}

/// 回線の空きから見た、意味のある分割数の上限。余地が無ければ None。
pub fn split_useful_parts(headroom: Option<f64>) -> Option<i64> {
    headroom.map(|h| (h.round_ties_even() as i64).max(1))
}

/// 分割が転送で得になる「固定列の割合」の上限（split_breakeven_share）。
pub fn split_breakeven_share(slope: Option<f64>) -> Option<f64> {
    slope.filter(|s| *s != 0.0 && *s > 0.0).map(|s| round_n(s.clamp(0.0, 1.0), 3))
}

/// 記録済みの実測（パート数ごとの、一致した試行の平均速度比）。
#[derive(Debug, Clone, Copy)]
pub struct Trial {
    pub parts: i64,
    pub observed: f64,
    pub samples: usize,
}

/// `float(st.get(k, default) or default)`。読めない値は None（Python では ValueError）。
pub fn float_or(v: Option<&Value>, default: f64) -> Option<f64> {
    match v {
        None => Some(default),
        Some(x) if !crate::pyish::truthy(x) => Some(default),
        Some(Value::Number(n)) => n.as_f64(),
        Some(Value::Bool(b)) => Some(if *b { 1.0 } else { 0.0 }),
        Some(Value::String(s)) => s.trim().parse::<f64>().ok(),
        Some(_) => None,
    }
}

/// 効果が最大になるパート数を選ぶ（recommend_split_parts）。得にならなければ 1。→ (パート数, 見込み, 内訳)。
#[allow(clippy::too_many_arguments)]
pub fn recommend_split_parts(
    columns: &[String],
    removable: &[String],
    max_parts: i64,
    trials: &[Trial],
    timing: Option<&Timing>,
    weights: Option<&Weights>,
    settings: &Map<String, Value>,
    headroom: Option<f64>,
) -> Option<(i64, f64, Vec<Value>)> {
    let rem_set: std::collections::HashSet<&String> = removable.iter().collect();
    let rem = columns.iter().filter(|c| rem_set.contains(c)).count() as i64;
    let mut measured: Vec<(i64, f64)> = Vec::new();
    for t in trials.iter().filter(|t| t.observed != 0.0) {
        match measured.iter_mut().find(|(p, _)| *p == t.parts) {
            Some(m) => m.1 = t.observed,
            None => measured.push((t.parts, t.observed)),
        }
    }
    let proven: Vec<i64> = measured.iter().filter(|(_, s)| *s > 1.0).map(|(p, _)| *p).collect();
    let slow: Vec<i64> = measured.iter().filter(|(_, s)| *s <= 1.0).map(|(p, _)| *p).collect();
    let mut ceiling = max_parts.min((proven.iter().max().copied().unwrap_or(1) + 1).max(2));
    if let Some(m) = slow.iter().min() {
        ceiling = ceiling.min(m - 1);
    }
    let min_part_mb = float_or(settings.get("split_min_part_mb"), 2.0)?;
    let min_gain = float_or(settings.get("split_min_gain_seconds"), 5.0)?;
    if let (Some(vcap), _) = split_volume_cap(weights, timing, min_part_mb, min_gain) {
        if vcap != 0 {
            ceiling = ceiling.min(vcap.max(1));
        }
    }
    if let Some(l) = split_useful_parts(headroom) {
        ceiling = ceiling.min(l.max(1));
    }
    let (mut best, mut best_gain) = (1_i64, 1.0_f64);
    let mut details = Vec::new();
    for n in 1..=max_parts.max(1) {
        if n > 1 && rem < n * 2 {
            break;
        }
        let g = predict_split_gain(columns, removable, n, timing, weights, headroom);
        let m = measured.iter().find(|(p, _)| *p == n).map(|(_, s)| round_n(*s, 2));
        details.push(json!({"parts": n, "predicted": round_n(g, 3), "transfer_ratio": round_n(split_transfer_ratio(columns, removable, n, weights), 3),
                            "measured": m, "allowed": n <= ceiling}));
        let gain_seconds = (1.0 - g) * timing.map_or(0.0, |t| t.total);
        let worth = g < best_gain - 0.10 && (timing.is_none() || gain_seconds >= min_gain);
        if n <= ceiling && worth {
            best = n;
            best_gain = g;
        }
    }
    Some((best, round_n(best_gain, 3), details))
}

/// 見込みの内訳（split_gain_reason）。
pub fn split_gain_reason(
    columns: &[String],
    removable: &[String],
    parts: i64,
    timing: Option<&Timing>,
    weights: Option<&Weights>,
) -> Value {
    let pf = split_payload_profile(columns, removable, weights);
    let ratio = split_transfer_ratio(columns, removable, parts.max(1), weights);
    let Some(t) = timing.filter(|t| t.execute > 0.0) else {
        return json!({"measured": false, "ratio": round_n(ratio, 3), "payload": pf.to_json()});
    };
    let (ex, sv) = (t.execute, t.save);
    let total = if t.total != 0.0 { t.total } else { ex + sv };
    let other = (total - ex - sv).max(0.0);
    let base = ex + sv + other;
    json!({
        "measured": true, "ratio": round_n(ratio, 3), "execute": round_n(ex, 1), "save": round_n(sv, 1), "other": round_n(other, 1),
        "total": round_n(base, 1), "execute_share": if base != 0.0 { json!(round_n(ex / base, 3)) } else { json!(0) },
        "floor": if base != 0.0 { json!(round_n((ex + other + sv * pf.fixed_share) / base, 3)) } else { json!(1.0) },
        "payload": pf.to_json(),
    })
}

/// 全パートに残す「錨」の列を選ぶ（pick_anchor_columns）。→ (錨, 覆えた行の割合)。
/// 1 本で全行を覆えればそれが最善。覆えなければ、覆う行が多い列から貪欲に足し、limit 本までで全行を覆えなければ錨は立てない。
pub fn pick_anchor_columns(removable: &[String], weights: Option<&Weights>, limit: i64) -> (Vec<String>, f64) {
    let Some(w) = weights else { return (vec![], 0.0) };
    let rows = w.rows;
    let cand: Vec<&String> = removable.iter().filter(|c| w.columns.contains_key(*c)).collect();
    if rows == 0 || cand.is_empty() {
        return (vec![], 0.0);
    }
    // max は最初の最大を返す（同じ割合なら先に出た列）
    let mut best = cand[0];
    for c in &cand[1..] {
        if w.columns[*c].1 > w.columns[best].1 {
            best = c;
        }
    }
    let fill = w.columns[best].1;
    if fill >= 0.999 {
        return (vec![best.clone()], 1.0);
    }
    if w.masks.is_empty() {
        return (vec![], fill);
    }
    let mut uncovered = vec![1u8; rows as usize];
    let mut chosen: Vec<String> = Vec::new();
    for _ in 0..limit.max(1) {
        let (mut pick, mut gain) = (None::<&String>, 0usize);
        for c in &cand {
            let Some(m) = w.masks.get(*c).filter(|m| !m.is_empty()) else { continue };
            if chosen.contains(c) {
                continue;
            }
            let g = (0..rows as usize).filter(|i| uncovered[*i] != 0 && m.get(*i).is_some_and(|b| *b != 0)).count();
            if g > gain {
                pick = Some(c);
                gain = g;
            }
        }
        let Some(p) = pick else { break };
        if gain == 0 {
            break;
        }
        chosen.push(p.clone());
        let m = &w.masks[p];
        for (u, b) in uncovered.iter_mut().zip(m.iter()) {
            if *b != 0 {
                *u = 0;
            }
        }
        if uncovered.iter().all(|u| *u == 0) {
            return (chosen, 1.0);
        }
    }
    let covered = 1.0 - uncovered.iter().map(|u| *u as usize).sum::<usize>() as f64 / rows as f64;
    if covered < 0.999 {
        (vec![], covered)
    } else {
        (chosen, 1.0)
    }
}
