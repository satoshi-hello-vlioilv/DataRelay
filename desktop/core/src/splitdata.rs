//! 列分割の見積もりに使う、保存済みの実測と出力ファイルの重み（lib/navi_split.py の load_split_trials・split_link_profile・split_incompatible・column_weights。段 N3b-4）。
//!
//! 実測は設定の写し（split_trials 表）を読むだけ。出力ファイルは、見出しと本体を 1 回の走査で数える（列ごとの「データ量」と「値の入っている割合」と、行ごとの埋まり）。
//! 読めない・形が違うときは Python と同じに None（重みなし）。Rust で同じに数えられない値（SQLite の blob など）は Pass。

use crate::config::Pass;
use crate::splitmodel::{round_n, Trial, Weights};
use crate::{naming, paths, pyish};
use rusqlite::{Connection, OpenFlags};
use serde_json::{json, Map, Value};

type R<T> = Result<T, Pass>;

/// csv の 1 項目の長さの上限（Python の csv.field_size_limit の既定）。
const FIELD_LIMIT: usize = 131_072;

fn table_rows(conn: &Connection, sql: &str, key: Option<&str>) -> Vec<Vec<rusqlite::types::Value>> {
    let Ok(mut st) = conn.prepare(sql) else { return vec![] };
    let n = st.column_count();
    let map = |r: &rusqlite::Row| -> rusqlite::Result<Vec<rusqlite::types::Value>> {
        (0..n).map(|i| r.get::<_, rusqlite::types::Value>(i)).collect()
    };
    let rows = match key {
        Some(k) => st.query_map([k], map).map(|it| it.filter_map(Result::ok).collect()),
        None => st.query_map([], map).map(|it| it.filter_map(Result::ok).collect()),
    };
    rows.unwrap_or_default()
}

fn as_f64(v: &rusqlite::types::Value) -> Option<f64> {
    match v {
        rusqlite::types::Value::Integer(i) => Some(*i as f64),
        rusqlite::types::Value::Real(f) => Some(*f),
        _ => None,
    }
}

/// 記録済みの実測。パート数ごとに、一致した試行の平均速度比を返す（load_split_trials）。競争・行分割・行×列の回は除く。
pub fn load_split_trials(conn: &Connection, key: Option<&str>) -> Vec<Trial> {
    let base = "SELECT parts,observed_speedup FROM split_trials WHERE identical=1 AND observed_speedup IS NOT NULL \
                AND detail NOT LIKE 'race:%' AND detail NOT LIKE 'row:%' AND detail NOT LIKE 'grid:%'";
    let sql = if key.is_some() { format!("{base} AND rne_key=?") } else { base.to_string() };
    let mut agg: Vec<(i64, Vec<f64>)> = Vec::new();
    for r in table_rows(conn, &sql, key) {
        let (Some(p), Some(v)) = (as_f64(&r[0]), as_f64(&r[1])) else { continue };
        let p = p as i64;
        match agg.iter_mut().find(|(k, _)| *k == p) {
            Some((_, vs)) => vs.push(v),
            None => agg.push((p, vec![v])),
        }
    }
    agg.sort_by_key(|(p, _)| *p);
    agg.into_iter().map(|(parts, v)| Trial { parts, observed: v.iter().sum::<f64>() / v.len() as f64, samples: v.len() }).collect()
}

/// このRNEは列分割に向かないと確定しているか（行集合が食い違った実績があるか）。
pub fn split_incompatible(conn: &Connection, key: &str) -> bool {
    let rows = table_rows(conn, "SELECT COUNT(*) n FROM split_trials WHERE rne_key=? AND identical=0 AND detail LIKE 'rowset%'", Some(key));
    rows.first().and_then(|r| r.first()).and_then(as_f64).is_some_and(|n| n != 0.0)
}

/// 回線の様子を実測から求める（split_link_profile）。1 本で出せる速度が回線の上限に近いと、本数を増やしても合計は伸びない。
/// 読めない値が混ざっていれば Pass（Python は例外にする）。
pub fn split_link_profile(conn: &Connection, key: Option<&str>) -> R<Value> {
    let base = "SELECT parts,metrics,tried_at FROM split_trials WHERE metrics<>''";
    let sql = if key.is_some() { format!("{base} AND rne_key=? ORDER BY id") } else { format!("{base} ORDER BY id") };
    let empty = json!({"samples": 0, "capacity_kbs": null, "base_kbs": null, "headroom": null, "points": []});
    let (mut pts, mut cap, mut base_kbs, mut at) = (Vec::<Value>::new(), 0.0_f64, None::<f64>, String::new());
    for r in table_rows(conn, &sql, key) {
        let rusqlite::types::Value::Text(metrics) = &r[1] else { continue };
        let m = match serde_json::from_str::<Value>(metrics) {
            Ok(Value::Object(m)) => m,
            Ok(_) => return Err(Pass), // 辞書でない実測は、Python は例外にする
            Err(_) => continue,
        };
        // 競争中の値は使えない（単一速度が奪い合いで沈む一方、上限は過去の最大が残るため、伸びしろが跳ね上がる）
        if m.get("race").is_some_and(pyish::truthy) {
            continue;
        }
        let num = |v: Option<&Value>| -> R<Option<f64>> {
            match v {
                None | Some(Value::Null) => Ok(None),
                Some(Value::Number(n)) => Ok(n.as_f64()),
                Some(Value::Bool(b)) => Ok(Some(f64::from(u8::from(*b)))),
                _ => Err(Pass),
            }
        };
        let (nb, ns) = (num(m.get("normal_bytes"))?, num(m.get("normal_save"))?);
        let parts: Vec<Value> = match m.get("parts") {
            Some(Value::Array(a)) => a.clone(),
            None | Some(Value::Null) => vec![],
            Some(_) => return Err(Pass),
        };
        let (Some(nb), Some(ns)) = (nb.filter(|x| *x != 0.0), ns.filter(|x| *x != 0.0)) else { continue };
        if parts.is_empty() {
            continue;
        }
        let b = nb / 1024.0 / ns;
        let mut slowest = f64::NEG_INFINITY;
        let mut bytes = 0.0;
        for p in &parts {
            let Value::Object(p) = p else { return Err(Pass) };
            slowest = slowest.max(num(p.get("save"))?.unwrap_or(0.0));
            bytes += num(p.get("bytes"))?.unwrap_or(0.0);
        }
        if slowest <= 0.0 {
            continue;
        }
        let agg = bytes / 1024.0 / slowest;
        cap = cap.max(agg).max(b);
        base_kbs = Some(b);
        at = match &r[2] {
            rusqlite::types::Value::Text(t) => t.clone(),
            _ => String::new(),
        };
        let p = as_f64(&r[0]).ok_or(Pass)? as i64;
        pts.push(json!({"parts": p, "base_kbs": round_int(b), "aggregate_kbs": round_int(agg), "sigma": round_n(agg / b, 2)}));
    }
    let Some(base_kbs) = base_kbs else { return Ok(empty) };
    Ok(json!({
        "samples": pts.len(), "capacity_kbs": round_int(cap), "base_kbs": round_int(base_kbs), "measured_at": at,
        "headroom": if base_kbs != 0.0 { json!(round_n(cap / base_kbs, 2)) } else { Value::Null }, "points": pts,
    }))
}

/// Python の round(x)（偶数へ）。
fn round_int(x: f64) -> i64 {
    x.round_ties_even() as i64
}

// ==== 出力ファイルの重み（column_weights） ====

/// csv.reader の全件（引用符・区切り・行の終わりの決まりは Python の csv と同じ）。項目が長すぎるとき（Python は例外）は Err。
/// 行の終わりは \n・\r・\r\n（引用符の外）。空の行は空の 1 件になる。
pub(crate) fn csv_records(s: &str, delim: char) -> Result<Vec<Vec<String>>, ()> {
    #[derive(PartialEq, Clone, Copy)]
    enum St {
        StartRecord,
        StartField,
        Field,
        Quoted,
        QuoteInQuoted,
    }
    let (mut st, mut recs, mut fields, mut cur, mut len) =
        (St::StartRecord, Vec::<Vec<String>>::new(), Vec::<String>::new(), String::new(), 0usize);
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        let nl = c == '\n' || c == '\r';
        // 引用符の中の改行は中身。外の改行は 1 件の終わり（\r\n は 1 つ）
        let ends = nl && st != St::Quoted;
        if ends {
            if st != St::StartRecord {
                fields.push(std::mem::take(&mut cur));
            }
            recs.push(std::mem::take(&mut fields));
            len = 0;
            st = St::StartRecord;
            if c == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            continue;
        }
        match st {
            St::StartRecord | St::StartField => {
                if c == '"' {
                    st = St::Quoted;
                } else if c == delim {
                    fields.push(std::mem::take(&mut cur));
                    len = 0;
                    st = St::StartField;
                } else {
                    cur.push(c);
                    len += 1;
                    st = St::Field;
                }
            }
            St::Field => {
                if c == delim {
                    fields.push(std::mem::take(&mut cur));
                    len = 0;
                    st = St::StartField;
                } else {
                    cur.push(c);
                    len += 1;
                }
            }
            St::Quoted => {
                if c == '"' {
                    st = St::QuoteInQuoted;
                } else {
                    cur.push(c);
                    len += 1;
                }
            }
            St::QuoteInQuoted => {
                if c == '"' {
                    cur.push('"');
                    len += 1;
                    st = St::Quoted;
                } else if c == delim {
                    fields.push(std::mem::take(&mut cur));
                    len = 0;
                    st = St::StartField;
                } else {
                    cur.push(c);
                    len += 1;
                    st = St::Field;
                }
            }
        }
        if len > FIELD_LIMIT {
            return Err(());
        }
    }
    // 入力の終わり（最後の行に行の終わりが無いとき）
    if st != St::StartRecord {
        fields.push(cur);
        recs.push(fields);
    }
    Ok(recs)
}

/// その符号化で全体を読めるか（読めなければ None）。
fn decode_all(buf: &[u8], enc: &str) -> Option<String> {
    match enc {
        "utf-8-sig" => std::str::from_utf8(buf.strip_prefix(&[0xEF, 0xBB, 0xBF][..]).unwrap_or(buf)).ok().map(String::from),
        "utf-8" => std::str::from_utf8(buf).ok().map(String::from),
        _ => crate::navi::cp932_decode_strict(buf),
    }
}

/// 出力ファイルの列ごとの「データ量」と「値の入っている割合」を 1 回の走査で数える（column_weights）。
/// Python が None を返す場面（読めない・列が 1 つも無い・行が無い・対応しない形式）は Ok(None)。Rust で同じに数えられない値は Err(Pass)。
pub fn column_weights(path: &str, job: &Map<String, Value>, columns: &[String]) -> R<Option<Weights>> {
    let fmt = naming::normalize_output_format(job.get("output_format"), Some(&json!(paths::py_name(path))));
    let n = columns.len();
    let (mut size, mut filled, mut rows) = (vec![0i64; n], vec![0i64; n], 0i64);
    let mut mask: Vec<Vec<u8>> = vec![Vec::new(); n];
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
            let idx: Vec<Option<usize>> = columns.iter().map(|c| cols.iter().position(|x| x == c)).collect();
            if idx.iter().all(Option::is_none) {
                return Ok(None);
            }
            let mut st = conn.prepare(&format!("SELECT * FROM {}", q(&table))).map_err(|_| Pass)?;
            let mut it = st.query([]).map_err(|_| Pass)?;
            while let Some(r) = it.next().map_err(|_| Pass)? {
                rows += 1;
                for (k, i) in idx.iter().enumerate() {
                    let text: Option<String> = match i {
                        None => None,
                        Some(i) => match r.get::<_, rusqlite::types::Value>(*i).map_err(|_| Pass)? {
                            rusqlite::types::Value::Null => None,
                            rusqlite::types::Value::Integer(v) => Some(v.to_string()),
                            rusqlite::types::Value::Real(v) => Some(pyish::py_str(&json!(v))),
                            rusqlite::types::Value::Text(t) => Some(t),
                            rusqlite::types::Value::Blob(_) => return Err(Pass),
                        },
                    };
                    match text.filter(|t| !t.is_empty()) {
                        None => mask[k].push(0),
                        Some(t) => {
                            mask[k].push(1);
                            filled[k] += 1;
                            size[k] += t.chars().count() as i64;
                        }
                    }
                }
            }
        }
        "csv" | "txt" => {
            let delim = if fmt == "csv" { ',' } else { '\t' };
            let buf = std::fs::read(path).map_err(|_| Pass)?;
            // 符号化は、見出しの 1 件が先頭の 1 回分で読めるかで決める（見出し読みと同じ決め方）。全体は決めた符号化で読み、読めなければ Python へ
            let Some((enc, _, _)) = crate::inspectroutes::pick_encoding(&buf, delim, true).unwrap_or_default() else { return Ok(None) };
            let Some(text) = decode_all(&buf, enc) else { return Err(Pass) };
            let Ok(recs) = csv_records(&text, delim) else { return Err(Pass) };
            let mut it = recs.into_iter();
            let hdr = it.next().unwrap_or_default();
            let idx: Vec<Option<usize>> = columns.iter().map(|c| hdr.iter().position(|x| x == c)).collect();
            if idx.iter().all(Option::is_none) {
                return Ok(None);
            }
            for r in it {
                rows += 1;
                for (k, i) in idx.iter().enumerate() {
                    let v = match i {
                        Some(i) => r.get(*i).map_or("", String::as_str),
                        None => "",
                    };
                    if v.is_empty() {
                        mask[k].push(0);
                    } else {
                        mask[k].push(1);
                        filled[k] += 1;
                        size[k] += v.chars().count() as i64;
                    }
                }
            }
        }
        _ => return Ok(None),
    }
    if rows == 0 {
        return Ok(None);
    }
    let total = size.iter().sum::<i64>();
    let total = if total == 0 { 1 } else { total };
    let mut w = Weights { rows, total_bytes: total, ..Default::default() };
    for (k, c) in columns.iter().enumerate() {
        // 同名の列があるときは、あとの列が前の列を上書きする（辞書と同じ）
        w.columns.insert(c.clone(), (size[k], filled[k] as f64 / rows as f64));
        w.masks.insert(c.clone(), std::mem::take(&mut mask[k]));
    }
    Ok(Some(w))
}
