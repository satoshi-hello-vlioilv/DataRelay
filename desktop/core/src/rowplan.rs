//! 行分割の下調べに使う計算（app.py の column_samples・axis_balance_scores・row_split_candidates・range_cuts・row_condition_calls・balance_groups・
//! row_split_breakdown）。段 N3b-5。
//!
//! 直近の出力ファイルから、列ごとの値の分布を 1 回の走査で数える。値の種類が 5000 を超える列は、Python は乱数（Random(20260808)）による標本抽出へ切り替える。
//! その乱数は `pyrandom`（Python の `random.Random` の再現）で出し、標本も Python と同じ値を残す（`Dist::Sample`）。

use crate::config::Pass;
use crate::pyrandom::Random;
use crate::rowaxis::Score;
use crate::splitmodel::round_n;
use crate::{inspectroutes, naming, paths, pyish};
use rusqlite::{Connection, OpenFlags};
use serde_json::{json, Map, Value};
use std::collections::HashMap;

type R<T> = Result<T, Pass>;

/// 値の種類をこの数まで正確に数える（これを超える列は標本になる）。
const EXACT_LIMIT: usize = 5000;
/// 標本に残す値の数（column_samples の sample_limit）。
const SAMPLE_LIMIT: usize = 4000;
/// 標本抽出の乱数の種（column_samples の `Random(20260808)`）。
const SAMPLE_SEED: u32 = 20_260_808;

/// 行数と、列名ごとの値の分布。
pub type ColumnDists = (i64, Vec<(String, Dist)>);

/// 列 1 本ぶんの分布。種類が少なければ正確な数え上げ、多ければ標本（Python の `exact` が真・偽）。
#[derive(Debug, Clone)]
pub enum Dist {
    Exact(Counts),
    /// 標本（値そのもの。種類の数え上げは持たない）。
    Sample(Vec<String>),
}

impl Dist {
    pub fn exact(&self) -> Option<&Counts> {
        match self {
            Dist::Exact(c) => Some(c),
            Dist::Sample(_) => None,
        }
    }
}

/// 走査中の列 1 本ぶんの状態（column_samples の counts / sample / seen）。
#[derive(Default)]
struct Scan {
    counts: Counts,
    sample: Option<Vec<String>>,
    seen: u64,
}

impl Scan {
    /// 1 行ぶんの値を 1 つ受け取る（column_samples の feed）。乱数は全列で 1 つを共有する（列の順・行の順に引く）。
    fn feed(&mut self, v: String, rng: &mut Random) -> R<()> {
        self.seen += 1;
        match &mut self.sample {
            None => {
                if self.counts.index.contains_key(&v) || self.counts.len() < EXACT_LIMIT {
                    self.counts.add(v);
                } else {
                    // 種類が多すぎた。ここからは標本に切り替える（それまでの値も種として入れておく）
                    let mut sm: Vec<String> = self.counts.items.iter().take(SAMPLE_LIMIT).map(|x| x.0.clone()).collect();
                    self.counts = Counts::default();
                    sm.push(v);
                    self.sample = Some(sm);
                }
            }
            Some(sm) => {
                if sm.len() < SAMPLE_LIMIT {
                    sm.push(v);
                } else {
                    let k = rng.randrange(self.seen).ok_or(Pass)?; // 2 の 32 乗行を超える出力は再現しない
                    if (k as usize) < SAMPLE_LIMIT {
                        sm[k as usize] = v;
                    }
                }
            }
        }
        Ok(())
    }
}

/// 列 1 本ぶんの値の分布（値 → 行数。最初に出た順）。
#[derive(Debug, Clone, Default)]
pub struct Counts {
    pub items: Vec<(String, i64)>,
    index: HashMap<String, usize>,
}

impl Counts {
    fn add(&mut self, v: String) {
        match self.index.get(&v) {
            Some(i) => self.items[*i].1 += 1,
            None => {
                self.index.insert(v.clone(), self.items.len());
                self.items.push((v, 1));
            }
        }
    }
    pub fn get(&self, v: &str) -> i64 {
        self.index.get(v).map_or(0, |i| self.items[*i].1)
    }
    pub fn len(&self) -> usize {
        self.items.len()
    }
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

/// 直近の出力から、列ごとの値の分布を集める（column_samples）。→ (行数, 列名 → 分布)。種類が多い列は標本（Python と同じ乱数・同じ残し方）。
/// 読めない・列が 1 つも無い・対応しない形式は Ok(None)。
pub fn column_dists(path: &str, job: &Map<String, Value>, names: &[String]) -> R<Option<ColumnDists>> {
    let fmt = naming::normalize_output_format(job.get("output_format"), Some(&json!(paths::py_name(path))));
    let n = names.len();
    let mut scans: Vec<Scan> = (0..n).map(|_| Scan::default()).collect();
    let mut rng = Random::new(SAMPLE_SEED);
    let mut rows = 0i64;
    match fmt {
        "sqlite3" => {
            let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(|_| Pass)?;
            let tables: Vec<String> = {
                let mut st = conn
                    .prepare("SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE '_更新情報' ORDER BY name")
                    .map_err(|_| Pass)?;
                let v = st.query_map([], |r| r.get::<_, String>(0)).map_err(|_| Pass)?.filter_map(Result::ok).collect();
                v
            };
            let want = pyish::text_or_empty(job.get("table"));
            let table = if tables.contains(&want) { want } else { tables.first().cloned().unwrap_or_default() };
            if table.is_empty() {
                return Ok(None);
            }
            let q = |s: &str| format!("\"{}\"", s.replace('"', "\"\""));
            let cols: Vec<String> = {
                let mut st = conn.prepare(&format!("PRAGMA table_info({})", q(&table))).map_err(|_| Pass)?;
                let v = st.query_map([], |r| r.get::<_, String>(1)).map_err(|_| Pass)?.filter_map(Result::ok).collect();
                v
            };
            let idx: Vec<Option<usize>> = names.iter().map(|c| cols.iter().position(|x| x == c)).collect();
            if idx.iter().all(Option::is_none) {
                return Ok(None);
            }
            let mut st = conn.prepare(&format!("SELECT * FROM {}", q(&table))).map_err(|_| Pass)?;
            let mut it = st.query([]).map_err(|_| Pass)?;
            while let Some(r) = it.next().map_err(|_| Pass)? {
                rows += 1;
                for (k, i) in idx.iter().enumerate() {
                    let v = match i {
                        None => String::new(),
                        Some(i) => match r.get::<_, rusqlite::types::Value>(*i).map_err(|_| Pass)? {
                            rusqlite::types::Value::Null => String::new(),
                            rusqlite::types::Value::Integer(v) => v.to_string(),
                            rusqlite::types::Value::Real(v) => pyish::py_str(&json!(v)),
                            rusqlite::types::Value::Text(t) => t,
                            rusqlite::types::Value::Blob(_) => return Err(Pass),
                        },
                    };
                    scans[k].feed(v, &mut rng)?;
                }
            }
        }
        "csv" | "txt" => {
            let delim = if fmt == "csv" { ',' } else { '\t' };
            let buf = std::fs::read(path).map_err(|_| Pass)?;
            let Some((enc, _, _)) = inspectroutes::pick_encoding(&buf, delim, true).unwrap_or_default() else { return Ok(None) };
            let text = decode_all(&buf, enc).ok_or(Pass)?;
            let Ok(recs) = crate::splitdata::csv_records(&text, delim) else { return Err(Pass) };
            let mut it = recs.into_iter();
            let head = it.next().unwrap_or_default();
            let idx: Vec<Option<usize>> = names.iter().map(|c| head.iter().position(|x| x == c)).collect();
            if idx.iter().all(Option::is_none) {
                return Ok(None);
            }
            for r in it {
                rows += 1;
                for (k, i) in idx.iter().enumerate() {
                    let v = i.and_then(|i| r.get(i)).cloned().unwrap_or_default();
                    scans[k].feed(v, &mut rng)?;
                }
            }
        }
        _ => return Ok(None),
    }
    // 標本になった列はそのまま、正確に数えた列は 1 つも値が無ければ外す（column_samples の out）
    let out = names
        .iter()
        .cloned()
        .zip(scans)
        .filter_map(|(name, sc)| match sc.sample {
            Some(sm) => Some((name, Dist::Sample(sm))),
            None if !sc.counts.is_empty() => Some((name, Dist::Exact(sc.counts))),
            None => None,
        })
        .collect();
    Ok(Some((rows, out)))
}

fn decode_all(buf: &[u8], enc: &str) -> Option<String> {
    match enc {
        "utf-8-sig" => std::str::from_utf8(buf.strip_prefix(&[0xEF, 0xBB, 0xBF][..]).unwrap_or(buf)).ok().map(String::from),
        "utf-8" => std::str::from_utf8(buf).ok().map(String::from),
        _ => crate::navi::cp932_decode_strict(buf),
    }
}

/// 直近の出力から、軸ごとに「いちばん多い値が全体の何割を占めるか」を測る（axis_balance_scores）。測れない軸は含まない。
pub fn axis_balance_scores(path: &str, job: &Map<String, Value>, names: &[String]) -> R<HashMap<String, Score>> {
    let names: Vec<String> = names.iter().filter(|x| !pyish::strip(x).is_empty()).cloned().collect();
    if names.is_empty() || !std::fs::metadata(path).map(|m| m.is_file()).unwrap_or(false) {
        return Ok(HashMap::new());
    }
    let Some((_, cols)) = column_dists(path, job, &names)? else { return Ok(HashMap::new()) };
    let mut out = HashMap::new();
    for nm in &names {
        // 同名の列があるときは、あとの列が前の列を上書きする（辞書と同じ）。Python は名前ごとに最後の分布を引く
        let Some((_, d)) = cols.iter().rfind(|(k, _)| k == nm) else { continue };
        // 標本になった列は、Python も分布（counts）を持たないので測らない
        let Some(c) = d.exact() else { continue };
        let total: i64 = c.items.iter().map(|x| x.1).sum();
        if total <= 0 {
            continue;
        }
        let blank: i64 = c.items.iter().filter(|(v, _)| pyish::strip(v).is_empty()).map(|x| x.1).sum();
        // 出力に無い列は「全行が空」として返ってくる。測れなかったものとして外す
        if blank >= total {
            continue;
        }
        let max = c.items.iter().map(|x| x.1).max().unwrap_or(0);
        out.insert(nm.clone(), Score { top_share: max as f64 / total as f64, distinct: c.len() as i64, rows: total, blank_rows: blank });
    }
    Ok(out)
}

/// `^-?\d{1,18}(\.\d+)?$`（前後の空白を除いたあと）。Python の \d は Unicode の数字にも当たる。数字に見える非 ASCII の字が混ざれば Err（Python へ）。
fn looks_numeric(v: &str) -> R<bool> {
    let t = pyish::strip(v);
    if t.chars().any(|c| !c.is_ascii() && c.is_numeric()) {
        return Err(Pass);
    }
    let body = t.strip_prefix('-').unwrap_or(t);
    let (int, frac) = match body.split_once('.') {
        Some((a, b)) => (a, Some(b)),
        None => (body, None),
    };
    let int_ok = !int.is_empty() && int.len() <= 18 && int.bytes().all(|b| b.is_ascii_digit());
    let frac_ok = frac.is_none_or(|f| !f.is_empty() && f.bytes().all(|b| b.is_ascii_digit()));
    Ok(int_ok && frac_ok)
}

/// 値を大小で並べ、行数が揃うところで parts 個へ区切る（range_cuts）。標本の列は、標本の値を数え直して区切り、行数は全体へ引き伸ばす。
pub fn range_cuts(info: &Dist, rows: i64, parts: i64) -> R<Option<Value>> {
    let sample_src: Vec<(String, i64)>;
    let src: &Vec<(String, i64)> = match info {
        Dist::Exact(c) => &c.items,
        Dist::Sample(vals) => {
            sample_src = vals.iter().map(|v| (v.clone(), 1)).collect();
            &sample_src
        }
    };
    let mut numeric = !src.is_empty();
    for (v, _) in src.iter().filter(|(v, _)| !v.is_empty()) {
        if !looks_numeric(v)? {
            numeric = false;
        }
    }
    let mut items: Vec<(String, i64)> = src.clone();
    if numeric {
        let key = |v: &str| -> R<(bool, f64)> {
            let f: f64 = if v.is_empty() { 0.0 } else { pyish::strip(v).parse().map_err(|_| Pass)? };
            Ok((v.is_empty(), f))
        };
        let mut keyed: Vec<((bool, f64), (String, i64))> = Vec::new();
        for it in items {
            keyed.push((key(&it.0)?, it));
        }
        keyed.sort_by(|a, b| a.0 .0.cmp(&b.0 .0).then(a.0 .1.partial_cmp(&b.0 .1).unwrap_or(std::cmp::Ordering::Equal)));
        items = keyed.into_iter().map(|x| x.1).collect();
    } else {
        items.sort_by(|a, b| a.0.cmp(&b.0));
    }
    if matches!(info, Dist::Sample(_)) {
        // 標本は 1 件ずつ並べたあと、隣り合う同じ値を 1 つにまとめて数える
        let mut merged: Vec<(String, i64)> = Vec::new();
        for (v, c) in items {
            match merged.last_mut() {
                Some(last) if last.0 == v => last.1 += c,
                _ => merged.push((v, c)),
            }
        }
        items = merged;
    }
    let total: i64 = items.iter().map(|x| x.1).sum();
    if (items.len() as i64) < parts || total <= 0 {
        return Ok(None);
    }
    let want = total as f64 / parts as f64;
    let (mut cuts, mut acc, mut got) = (Vec::<String>::new(), 0i64, Vec::<i64>::new());
    for (v, c) in &items {
        acc += c;
        if (cuts.len() as i64) < parts - 1 && acc as f64 >= want * (cuts.len() + 1) as f64 {
            cuts.push(v.clone());
            got.push(acc);
        }
    }
    if (cuts.len() as i64) < parts - 1 {
        return Ok(None);
    }
    got.push(total);
    let mut sizes = vec![got[0]];
    sizes.extend((1..got.len()).map(|i| got[i] - got[i - 1]));
    let scale = if total != 0 { rows as f64 / total as f64 } else { 1.0 }; // 標本のときは全体の行数へ引き伸ばす
    let sizes: Vec<i64> = sizes.iter().map(|x| (*x as f64 * scale).round_ties_even() as i64).collect();
    let (lo, hi) = (items[0].0.clone(), items[items.len() - 1].0.clone());
    let sum: i64 = sizes.iter().sum();
    if sum == 0 {
        return Err(Pass); // Python は 0 での割り算で例外にする
    }
    let mut bounds = Vec::new();
    for k in 0..parts as usize {
        let left = if k == 0 { lo.clone() } else { cuts[k - 1].clone() };
        let right = if (k as i64) < parts - 1 { cuts[k].clone() } else { hi.clone() };
        bounds.push(json!({"from": left, "to": right, "from_open": k > 0, "rows": sizes[k], "share": round_n(sizes[k] as f64 / sum.max(1) as f64, 4)}));
    }
    let max = *sizes.iter().max().unwrap_or(&0);
    Ok(Some(json!({
        "cuts": cuts, "groups": bounds, "balance": round_n(max as f64 / (sum as f64 / parts as f64), 3),
        "exact": info.exact().is_some(), "distinct": info.exact().map(Counts::len), "order": if numeric { "numeric" } else { "text" },
    })))
}

/// 区切りの値から、NaviChangeConditionDI へ渡す実際の引数を組み立てる（row_condition_calls）。
pub fn row_condition_calls(cand: &Value) -> Value {
    if cand.get("method").and_then(Value::as_str) != Some("range") {
        return Value::Null;
    }
    const RANGE: i64 = 0x2;
    const NULL: i64 = 0x4;
    const BETWEEN: i64 = 0x2;
    const INCLUDE: i64 = 0x0;
    const NOTINCLUDE: i64 = 0x1;
    let g = cand["groups"].as_array().cloned().unwrap_or_default();
    let n = g.len();
    let has_empty = cand.get("has_empty").is_some_and(pyish::truthy);
    let text = |v: &Value| pyish::py_str(v);
    let lo = text(&g[0]["from"]);
    let hi = text(&g[n - 1]["to"]);
    let mut calls = Vec::new();
    for (i, part) in g.iter().enumerate() {
        let (first, last) = (i == 0, i == n - 1);
        let cond = RANGE | if has_empty && i == 0 { NULL } else { 0 };
        let left = if first { lo.clone() } else { text(&part["from"]) };
        let right = if last { hi.clone() } else { text(&part["to"]) };
        calls.push(json!({
            "part": i + 1, "column": cand["column"], "condition": cond, "range": BETWEEN,
            "lcheck": if first { INCLUDE } else { NOTINCLUDE }, "lvalue": left, "rcheck": INCLUDE, "rvalue": right, "rows": part["rows"],
            "text": format!("{}{left} かつ ≦ {right}{}", if first { "≧ " } else { "＞ " }, if cond & NULL != 0 { " または 空値" } else { "" }),
        }));
    }
    let expected: i64 = calls.iter().map(|c| c["rows"].as_i64().unwrap_or(0)).sum();
    json!({"column": cand["column"], "calls": calls, "low": lo, "high": hi, "covers_empty": has_empty, "expected_rows": expected})
}

/// 値を parts 個の組へ、行数がなるべく揃うように配る。重い値から順に軽い組へ入れる（balance_groups）。
pub fn balance_groups(counts: &Counts, parts: usize) -> (Vec<Vec<String>>, Vec<i64>) {
    let mut groups: Vec<Vec<String>> = vec![vec![]; parts];
    let mut load = vec![0i64; parts];
    let mut items = counts.items.clone();
    items.sort_by_key(|x| -x.1); // 安定。同じ行数は最初に出た順
    for (v, c) in items {
        let k = load.iter().enumerate().min_by_key(|(_, l)| **l).map_or(0, |(i, _)| i); // 最初の最小
        groups[k].push(v);
        load[k] += c;
    }
    (groups, load)
}

/// 行を parts 個へ分ける候補を、直近の出力から探して良い順に返す（row_split_candidates）。サーバーには触れない。
pub fn row_split_candidates(
    path: &str,
    job: &Map<String, Value>,
    columns: &[String],
    removable: &[String],
    parts: i64,
) -> R<Option<Value>> {
    let (max_values, top) = (200usize, 8usize);
    let Some((rows, cols)) = column_dists(path, job, columns)? else { return Ok(None) };
    if rows == 0 {
        return Ok(None);
    }
    let rem: std::collections::HashSet<&String> = removable.iter().collect();
    // 同名の列があるときは、あとの列が前の列を上書きする（Python は辞書）。順序は最初に出た位置
    let mut uniq: Vec<(String, Dist)> = Vec::new();
    for (k, c) in cols {
        match uniq.iter_mut().find(|(n, _)| *n == k) {
            Some(slot) => slot.1 = c,
            None => uniq.push((k, c)),
        }
    }
    let mut out: Vec<Value> = Vec::new();
    for (name, info) in &uniq {
        if rem.contains(name) {
            let Some(r) = range_cuts(info, rows, parts)? else { continue };
            let empty = info.exact().map_or(0, |c| c.get(""));
            let mut x = json!({"column": name, "method": "range", "balance": r["balance"], "exact": r["exact"], "distinct": r["distinct"],
                               "cuts": r["cuts"], "groups": r["groups"], "rows": rows, "order": r["order"], "empty_rows": empty});
            x["has_empty"] = json!(empty != 0);
            x["api"] = row_condition_calls(&x);
            out.push(x);
        } else {
            // 種類が多すぎる管理ポイントは列挙できない
            let Some(info) = info.exact() else { continue };
            if (info.len() as i64) < parts || info.len() > max_values {
                continue;
            }
            let (groups, load) = balance_groups(info, parts as usize);
            if load.iter().copied().min().unwrap_or(0) <= 0 {
                continue;
            }
            let max = *load.iter().max().unwrap_or(&0);
            out.push(json!({
                "column": name, "method": "category", "balance": round_n(max as f64 / (rows as f64 / parts as f64), 3), "exact": true,
                "distinct": info.len(), "rows": rows, "empty_rows": info.get(""),
                "groups": groups.iter().zip(&load).map(|(g, l)| json!({"values": g, "rows": l, "share": round_n(*l as f64 / rows as f64, 4)})).collect::<Vec<_>>(),
            }));
        }
    }
    for x in &mut out {
        let empty = x.get("empty_rows").and_then(Value::as_i64).unwrap_or(0);
        x["has_empty"] = json!(empty != 0);
    }
    // 均等な順。同じなら、範囲条件で書ける方（データ項目）を優先する
    let key = |x: &Value| {
        (
            x["balance"].as_f64().unwrap_or(0.0),
            i64::from(x["method"] != json!("range")),
            i64::from(x.get("order") == Some(&json!("numeric"))),
        )
    };
    out.sort_by(|a, b| {
        let (ka, kb) = (key(a), key(b));
        ka.0.partial_cmp(&kb.0).unwrap_or(std::cmp::Ordering::Equal).then(ka.1.cmp(&kb.1)).then(ka.2.cmp(&kb.2))
    });
    out.truncate(top);
    Ok(Some(json!({"rows": rows, "parts": parts, "candidates": out, "examined": uniq.len()})))
}

/// 所要時間を「サーバー側で結果を作る時間」と「転送の時間」へ分ける（row_split_breakdown）。`deferred` は転送なしの実行の実測。
/// 通常の実行は結果を作って送るところまでを含むので、差が受信。保存は手元での整形。
pub fn row_split_breakdown(timing: Option<&Map<String, Value>>, deferred: Option<&Value>) -> Value {
    let f = |k: &str| timing.and_then(|t| t.get(k)).filter(|v| pyish::truthy(v)).and_then(Value::as_f64).unwrap_or(0.0);
    let (ex, sv) = (f("execute"), f("save"));
    let total = ex + sv;
    if total == 0.0 {
        return json!({"known": false});
    }
    let Some(d) = deferred.filter(|d| pyish::truthy(d)) else {
        return json!({"known": false, "execute": round_n(ex, 2), "save": round_n(sv, 2)});
    };
    let srv = d.get("execute_seconds").and_then(Value::as_f64).unwrap_or(0.0).min(ex).max(0.0);
    let dl = (ex - srv).max(0.0);
    let given = |v: Option<&Value>| v.filter(|v| pyish::truthy(v)).cloned();
    let rows = given(timing.and_then(|t| t.get("rows"))).or_else(|| given(d.get("rows"))).unwrap_or(json!(0));
    let mut out = json!({
        "known": true, "execute": round_n(ex, 2), "save": round_n(sv, 2), "total": round_n(total, 2),
        "server_seconds": round_n(srv, 2), "download_seconds": round_n(dl, 2), "format_seconds": round_n(sv, 2),
        "server_share": round_n(srv / total, 3), "download_share": round_n(dl / total, 3), "format_share": round_n(sv / total, 3),
        "rows": rows, "transfer_seconds": round_n(dl + sv, 2), "transfer_share": round_n((dl + sv) / total, 3),
    });
    let bytes = f("bytes");
    if bytes != 0.0 {
        let speed = |secs: f64| if secs > 0.0 { json!(round_n(bytes / 1024.0 / secs, 1)) } else { Value::Null };
        out["bytes"] = json!(bytes as i64);
        out["download_kbs"] = speed(dl);
        out["format_kbs"] = speed(sv);
    }
    out
}
