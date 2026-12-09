//! 調査系のルート（段 N3b-3）。RNE を開いて中身を読む作業（別のプロセス。inspectrun.rs）を使って、画面へ答える。
//!   POST /api/period-control-points … 対象の RNE を開いて、時間型の管理ポイントとデータ項目を読む（lib/navi_web.py の period_control_points）。
//!
//! 読み取りは子のプロセスで行う（DLL が落ちても窓は生き残る）。子が結果を書く前に落ちたら、名前なしで 1 回だけやり直す（inspectrun）。
//! 直近の出力ファイルの見出しは、推測なしで確実に取れる列名なので、列分割の割り当てはこれを使う。読めたら列の控えへ残す。
//! 出力が XLSX のときは、見出しを Rust ではまだ読めないので、子を起こす前に Python へ回す。

use crate::config::{self, Pass};
use crate::http::{Ask, Reply};
use crate::releasepub::body_object;
use crate::rnemaster::load_column_cache;
use crate::routes::Core;
use crate::{applog, inspectrun, joinplan, localcopy, naming, navi, paths, pyish, runs, schedule};
use rusqlite::{Connection, OpenFlags};
use serde_json::{json, Map, Value};
use std::io::Read;
use std::time::Duration;

type R<T> = Result<T, Pass>;

/// 読み取りの上限の秒数（run_inspect_worker の既定）。
const INSPECT_TIMEOUT_SEC: u64 = 180;
/// テキストを読むときの 1 回分の大きさ（Python の TextIOWrapper の既定）。符号化の誤りはこの 1 回分を読むときに見つかる。
const CHUNK: usize = 8192;

fn text(v: Option<&Value>) -> String {
    pyish::text_or_empty(v)
}

fn truthy(v: Option<&Value>) -> bool {
    v.is_some_and(pyish::truthy)
}

fn is_file(p: &str) -> bool {
    std::fs::metadata(p).map(|m| m.is_file()).unwrap_or(false)
}

fn ok_false(msg: &str) -> Value {
    json!({"ok": false, "error": msg})
}

// ==== 出力ファイルの見出し（read_header_names） ====

/// csv.reader の最初の 1 件（引用符・区切り・改行の決まりは Python の csv と同じ）。→ (項目, 1 件が終わったか)
fn first_record(s: &str, delim: char) -> (Vec<String>, bool) {
    #[derive(PartialEq)]
    enum St {
        /// 1 件の初め（ここでの改行は空の 1 件）
        StartRecord,
        /// 区切りの直後（ここでの改行は空の項目を 1 つ足して終わる）
        StartField,
        Field,
        Quoted,
        QuoteInQuoted,
    }
    let (mut st, mut fields, mut cur) = (St::StartRecord, Vec::<String>::new(), String::new());
    for c in s.chars() {
        let newline = c == '\n' || c == '\r';
        match st {
            St::StartRecord | St::StartField => {
                if newline {
                    if st == St::StartField {
                        fields.push(std::mem::take(&mut cur));
                    }
                    return (fields, true);
                } else if c == '"' {
                    st = St::Quoted;
                } else if c == delim {
                    fields.push(std::mem::take(&mut cur));
                    st = St::StartField;
                } else {
                    cur.push(c);
                    st = St::Field;
                }
            }
            St::Field => {
                if newline {
                    fields.push(cur);
                    return (fields, true);
                } else if c == delim {
                    fields.push(std::mem::take(&mut cur));
                    st = St::StartField;
                } else {
                    cur.push(c);
                }
            }
            St::Quoted => {
                if c == '"' {
                    st = St::QuoteInQuoted;
                } else {
                    cur.push(c);
                }
            }
            St::QuoteInQuoted => {
                if c == '"' {
                    cur.push('"');
                    st = St::Quoted;
                } else if c == delim {
                    fields.push(std::mem::take(&mut cur));
                    st = St::StartField;
                } else if newline {
                    fields.push(cur);
                    return (fields, true);
                } else {
                    cur.push(c);
                    st = St::Field;
                }
            }
        }
    }
    // 終わりまで来た（入力の終わりで、1 件の終わりとして扱う）
    if st != St::StartRecord {
        fields.push(cur);
    }
    (fields, false)
}

/// 最初の 1 回分を、その符号化で読めるか。→ (読めた字, 末尾が字の途中で切れているか)。途中が壊れていれば None。
/// Python は字を確定させずに読み進める（末尾の字の途中は次の読み込みへ持ち越す）ので、末尾の切れは、続きを読むときにだけ誤りになる。
fn decode_chunk(buf: &[u8], enc: &str) -> Option<(String, bool)> {
    match enc {
        "utf-8-sig" | "utf-8" => {
            let body = if enc == "utf-8-sig" { buf.strip_prefix(&[0xEF, 0xBB, 0xBF][..]).unwrap_or(buf) } else { buf };
            match std::str::from_utf8(body) {
                Ok(s) => Some((s.to_string(), false)),
                Err(e) if e.error_len().is_none() => Some((String::from_utf8_lossy(&body[..e.valid_up_to()]).to_string(), true)),
                Err(_) => None,
            }
        }
        _ => match navi::cp932_decode_strict(buf) {
            Some(s) => Some((s, false)),
            None if !buf.is_empty() => navi::cp932_decode_strict(&buf[..buf.len() - 1]).map(|s| (s, true)),
            None => None,
        },
    }
}

/// 出力ファイルの見出し行だけを読む（read_header_names）。XLSX は Rust ではまだ読めないので Pass。ACCESS は読まない（空）。
pub fn read_header_names(path: &str, job: &Map<String, Value>) -> R<Vec<String>> {
    let fmt = naming::normalize_output_format(job.get("output_format"), Some(&json!(paths::py_name(path))));
    match fmt {
        "sqlite3" => {
            let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(|_| Pass)?;
            let mut st = conn
                .prepare("SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE '_更新情報' ORDER BY name")
                .map_err(|_| Pass)?;
            let names: Vec<String> = st.query_map([], |r| r.get::<_, String>(0)).map_err(|_| Pass)?.filter_map(Result::ok).collect();
            let want = text(job.get("table"));
            let table = if names.contains(&want) { want } else { names.first().cloned().unwrap_or_default() };
            if table.is_empty() {
                return Ok(vec![]);
            }
            let q = format!("PRAGMA table_info(\"{}\")", table.replace('"', "\"\""));
            let mut st = conn.prepare(&q).map_err(|_| Pass)?;
            let cols = st.query_map([], |r| r.get::<_, String>(1)).map_err(|_| Pass)?.filter_map(Result::ok).collect();
            Ok(cols)
        }
        "csv" | "txt" => {
            let delim = if fmt == "csv" { ',' } else { '\t' };
            let mut f = std::fs::File::open(path).map_err(|_| Pass)?;
            let mut buf = vec![0u8; CHUNK];
            let mut n = 0;
            while n < CHUNK {
                match f.read(&mut buf[n..]) {
                    Ok(0) => break,
                    Ok(k) => n += k,
                    Err(_) => return Err(Pass),
                }
            }
            buf.truncate(n);
            let at_eof = n < CHUNK;
            for enc in ["utf-8-sig", "cp932", "utf-8"] {
                let Some((s, cut)) = decode_chunk(&buf, enc) else { continue };
                let (rec, done) = first_record(&s, delim);
                if done {
                    return Ok(rec); // 1 件が読み終わった。末尾の切れは、続きを読まないので誤りにならない
                }
                // 1 件が 1 回分に収まらない（続きを読まないと決まらない）ときは、Python へ
                if !at_eof {
                    return Err(Pass);
                }
                // 入力の終わりまで読む。字の途中で終わっていれば、その符号化では読めない
                if !cut {
                    return Ok(rec);
                }
            }
            Ok(vec![])
        }
        "xlsx" => Err(Pass),
        _ => Ok(vec![]),
    }
}

/// 同じ名前が 2 回以上現れる列（duplicate_columns。最初に出た順）。
fn duplicate_columns(cols: &[String]) -> Vec<Value> {
    let mut seen: Vec<(String, i64)> = Vec::new();
    for c in cols {
        match seen.iter_mut().find(|(n, _)| n == c) {
            Some((_, k)) => *k += 1,
            None => seen.push((c.clone(), 1)),
        }
    }
    seen.into_iter().filter(|(_, k)| *k > 1).map(|(n, k)| json!({"name": n, "count": k})).collect()
}

fn warn(core: &Core, level: &str, line: &str) {
    let _ = core;
    applog::write(&paths::local_root(), level, line);
}

// ==== POST /api/period-control-points ====

pub(crate) fn post_period_control_points(core: &Core, ask: &Ask, _: &[String]) -> Reply {
    period_control_points(core, ask).unwrap_or_else(|_| Reply::pass())
}

fn period_control_points(core: &Core, ask: &Ask) -> R<Reply> {
    let data = body_object(ask)?;
    let (cfg, runs) = config::read_with(core, |_, conn| schedule::job_runs(conn))?;
    let jobs = cfg.get("jobs").and_then(Value::as_array).cloned().ok_or(Pass)?;
    let job: Option<Map<String, Value>> = match data.get("job_id").filter(|v| pyish::truthy(v)) {
        Some(id) => jobs.iter().find(|x| x.get("id") == Some(id)).and_then(Value::as_object).cloned(),
        None => None,
    };
    let rne_value = {
        let raw = if truthy(data.get("rne_path")) {
            text(data.get("rne_path"))
        } else if truthy(job.as_ref().and_then(|j| j.get("rne_path"))) {
            text(job.as_ref().and_then(|j| j.get("rne_path")))
        } else {
            String::new()
        };
        pyish::strip(&raw).to_string()
    };
    if rne_value.is_empty() {
        return Ok(Reply::json(200, &ok_false("RNEファイルを指定してください")));
    }
    let mut tmp = Map::new();
    tmp.insert("rne_path".into(), json!(rne_value));
    tmp.insert("rne".into(), json!(paths::py_name(&rne_value)));
    let rp = config::rne_path(core, &tmp, &cfg).ok_or(Pass)?;
    let bases = core.bases().ok_or(Pass)?;
    if !is_file(&rp) {
        let folder = naming::text_or(cfg.get("rne_folder"), r".\rne");
        return Ok(Reply::json(200, &ok_false(&bases.missing_message("RNE", &rne_value, Some(&folder)))));
    }
    // 直近の出力が XLSX なら、見出しは Python が読む（子を起こす前に決める。起こしたあとで回すと、同じ読み取りを 2 回することになる）
    let output = job.as_ref().map(|j| joinplan::viewer_output_path(core, &bases, j, &cfg, &runs));
    if let (Some(op), Some(j)) = (&output, &job) {
        if is_file(op) && naming::normalize_output_format(j.get("output_format"), Some(&json!(paths::py_name(op)))) == "xlsx" {
            return Err(Pass);
        }
    }
    if let Err(e) = inspectrun::navi_login(core, &cfg) {
        warn(core, "ERROR", &format!("PERIOD_CP_DETECT_FAILED rne={rp} error={e}"));
        return Ok(Reply::json(200, &ok_false(&e)));
    }
    let (_, known) = config::read_with(core, |_, conn| {
        let (key, sig) = (runs::rne_key(&rp), runs::rne_signature(&rp));
        Ok(load_column_cache(conn, &rp, &key, &sig)?.and_then(|m| m.get("columns").cloned()).unwrap_or(json!([])))
    })?;
    let mut wjob = tmp.clone();
    wjob.insert("id".into(), json!(text(job.as_ref().and_then(|j| j.get("id")))));
    wjob.insert("name".into(), json!(text(job.as_ref().and_then(|j| j.get("name")))));
    wjob.insert("_known_columns".into(), known);
    let exe = std::env::current_exe().map_err(|_| Pass)?;
    let want = ["points".to_string(), "items".to_string()];
    let ins = inspectrun::run_inspect_worker(core, &exe, &wjob, &cfg, &want, Duration::from_secs(INSPECT_TIMEOUT_SEC));
    if !truthy(ins.get("ok")) {
        let err = match ins.get("error") {
            Some(e) if pyish::truthy(e) => pyish::py_str(e),
            _ => "RNEを読み取れませんでした".to_string(),
        };
        return Ok(Reply::json(200, &json!({"ok": false, "error": err, "crashed": truthy(ins.get("crashed"))})));
    }
    let list = |k: &str| ins.get(k).and_then(Value::as_array).cloned().unwrap_or_default();
    let (points, time_points, items) = (list("points"), list("time_points"), list("data_items"));
    let layout = ins.get("layout").filter(|v| pyish::truthy(v)).cloned().unwrap_or_else(|| json!({}));
    let cp_named = points.iter().filter(|p| !text(p.get("name")).starts_with("管理ポイント#")).count();
    let di_named = items.iter().filter(|x| truthy(x.get("named"))).count();
    let none_or = |v: Option<&Value>| v.map_or("None".to_string(), pyish::py_str);
    core.log(&format!("PERIOD_CP_DETECT rne={rp} total={} time={} named={cp_named}", points.len(), time_points.len()));
    core.log(&format!(
        "CATALOG_DATA_ITEMS rne={rp} count={} named={di_named} fields={}({}) detail={}",
        items.len(),
        none_or(ins.get("field_count")),
        none_or(ins.get("field_why")),
        text(ins.get("di_diag"))
    ));
    let names: Vec<String> = items.iter().take(40).map(|x| format!("{}:{}", text(x.get("location")), text(x.get("name")))).collect();
    core.log(&format!("CATALOG_DATA_ITEM_NAMES {}", names.join(" | ")));
    // 直近の出力ファイルの見出し（推測なしで確実に取れる列名）
    let (mut out_cols, mut out_from, mut out_error) = (Vec::<String>::new(), String::new(), String::new());
    match (&job, &output) {
        (Some(j), Some(op)) => {
            if is_file(op) {
                match localcopy::read_copy(op, &|m: &str| core.log(m)) {
                    Ok(copy) => {
                        out_cols = read_header_names(&copy, j)?;
                        out_from = op.clone();
                        if !out_cols.is_empty() {
                            runs::save_column_cache(core, &rp, &json!(out_cols), &Value::Null, "output", j)?;
                        }
                    }
                    Err(localcopy::CopyError::NotCopied(n)) => out_error = n.0,
                    Err(localcopy::CopyError::Other) => return Err(Pass),
                }
            } else {
                out_error = "まだ出力ファイルがありません（1回実行すると列名が読めます）".into();
            }
        }
        _ => out_error = "保存済みの対象を編集すると、直近の出力から列名を読み取れます".into(),
    }
    let dupes = duplicate_columns(&out_cols);
    if !dupes.is_empty() {
        let first: Vec<String> = dupes.iter().take(10).map(|d| format!("'{}'", text(d.get("name")))).collect();
        warn(core, "WARNING", &format!("COLUMN_DUPLICATES rne={rp} count={} names=[{}]", dupes.len(), first.join(", ")));
    }
    core.log(&format!("CATALOG_OUTPUT_COLUMNS file={out_from} count={} duplicates={} error={out_error}", out_cols.len(), dupes.len()));
    Ok(Reply::json(
        200,
        &json!({
            "ok": true, "points": points, "time_points": time_points, "count": points.len(), "time_count": time_points.len(),
            "data_items": items, "data_item_count": items.len(), "data_item_named": di_named, "data_item_error": "",
            "data_item_detail": text(ins.get("di_diag")), "field_count": ins.get("field_count").cloned().unwrap_or(Value::Null),
            "control_point_named": cp_named, "output_columns": out_cols, "output_column_source": out_from, "output_column_error": out_error,
            "layout": layout, "column_split_ready": truthy(ins.get("column_split_ready")), "duplicates": dupes,
        }),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(s: &str) -> Vec<String> {
        first_record(s, ',').0
    }

    #[test]
    fn first_record_follows_python_csv() {
        assert_eq!(rec("a,b,c\n1,2,3\n"), vec!["a", "b", "c"]);
        assert_eq!(rec("\"a,b\",c\r\n"), vec!["a,b", "c"]);
        assert_eq!(rec("\"a\"\"b\",c\n"), vec!["a\"b", "c"]);
        assert_eq!(rec("a,,c\n"), vec!["a", "", "c"]);
        assert_eq!(rec("a,b,\n"), vec!["a", "b", ""]);
        assert_eq!(rec("a,b,"), vec!["a", "b", ""]);
        assert_eq!(rec("a,b"), vec!["a", "b"]);
        assert_eq!(rec(",\n"), vec!["", ""]);
        assert_eq!(rec("\n1,2\n"), Vec::<String>::new());
        assert_eq!(rec(""), Vec::<String>::new());
        assert_eq!(rec("\"a\nb\",c\n"), vec!["a\nb", "c"]);
        assert_eq!(rec("x\"y,z\n"), vec!["x\"y", "z"]);
        assert_eq!(rec("\"ab\"c,d\n"), vec!["abc", "d"]);
    }

    #[test]
    fn duplicates_are_counted_in_first_seen_order() {
        let cols: Vec<String> = ["b", "a", "b", "c", "a", "b"].iter().map(|s| s.to_string()).collect();
        assert_eq!(duplicate_columns(&cols), vec![json!({"name": "b", "count": 3}), json!({"name": "a", "count": 2})]);
    }
}
