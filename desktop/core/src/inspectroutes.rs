//! 調査系のルート（段 N3b-3）。RNE を開いて中身を読む作業（別のプロセス。inspectrun.rs）を使って、画面へ答える。
//!   POST /api/period-control-points … 対象の RNE を開いて、時間型の管理ポイントとデータ項目を読む（lib/navi_web.py の period_control_points）。
//!
//! 読み取りは子のプロセスで行う（DLL が落ちても窓は生き残る）。子が結果を書く前に落ちたら、名前なしで 1 回だけやり直す（inspectrun）。
//! 直近の出力ファイルの見出しは、推測なしで確実に取れる列名なので、列分割の割り当てはこれを使う。読めたら列の控えへ残す。
//! 出力が XLSX のときは、見出しを Rust ではまだ読めないので、子を起こす前に Python へ回す。

use crate::config::{self, Pass};
use crate::http::{Ask, Reply};
use crate::rnemaster::{baseline_dir, blocked_row_axes, load_column_cache, load_rne_timing};
use crate::routes::Core;
use crate::{
    applog, inspectrun, joinplan, localcopy, naming, navi, paths, pyish, rowaxis, rowplan, runs, runsplit, schedule, splitdata, splitmodel,
    writer,
};
use rusqlite::{Connection, OpenFlags};
use serde_json::{json, Map, Value};
use std::io::Read;
use std::time::{Duration, Instant};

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
pub(crate) fn first_record(s: &str, delim: char) -> (Vec<String>, bool) {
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

/// どの符号化で読むかを決める（BOM 付き UTF-8・CP932・UTF-8 の順に、見出しの 1 件が読めた符号化を使う）。
/// 先頭の 8192 バイトから見て、1 件が収まらなければ倍ずつ延ばす。`whole` は、buf がファイルの終わりまであるか。
/// → (符号化, 読めた先頭の字, 見出しの 1 件)。どれでも読めなければ Ok(None)。buf では足りなければ Err(続きが要る)。
pub(crate) fn pick_encoding(buf: &[u8], delim: char, whole: bool) -> Result<Option<Header>, NeedMore> {
    for enc in ["utf-8-sig", "cp932", "utf-8"] {
        let mut take = CHUNK;
        loop {
            let head = &buf[..buf.len().min(take)];
            let at_end = whole && head.len() == buf.len();
            let Some((s, cut)) = decode_chunk(head, enc) else { break };
            let (rec, done) = first_record(&s, delim);
            if done {
                return Ok(Some((enc, s, rec))); // 1 件が読み終わった。末尾の切れは、続きを読まないので誤りにならない
            }
            if at_end {
                // 入力の終わりまで読む。字の途中で終わっていれば、その符号化では読めない
                if !cut {
                    return Ok(Some((enc, s, rec)));
                }
                break;
            }
            if head.len() == buf.len() {
                return Err(NeedMore);
            }
            take *= 2;
        }
    }
    Ok(None)
}

/// 読めた見出し（文字コードの名前・読めた先頭の字・列の名前）。
pub(crate) type Header = (&'static str, String, Vec<String>);

/// 符号化を決めるのに、もっと先まで読む必要がある。
#[derive(Debug)]
pub(crate) struct NeedMore;

/// CSV・TXT の見出しの 1 件。どの符号化でも読めなければ空。
fn text_header(path: &str, delim: char) -> std::io::Result<Vec<String>> {
    let mut f = std::fs::File::open(path)?;
    let (mut buf, mut want) = (Vec::new(), CHUNK as u64);
    loop {
        let got = f.by_ref().take(want).read_to_end(&mut buf)? as u64;
        match pick_encoding(&buf, delim, got < want) {
            Ok(found) => return Ok(found.map(|(_, _, rec)| rec).unwrap_or_default()),
            Err(NeedMore) => want = buf.len() as u64,
        }
    }
}

/// SQLite の出力の列名（対象のテーブル。無ければ先頭のテーブル）。
fn table_header(path: &str, wanted: &str) -> rusqlite::Result<Vec<String>> {
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut st = conn.prepare("SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE '_更新情報' ORDER BY name")?;
    let names: Vec<String> = st.query_map([], |r| r.get::<_, String>(0))?.filter_map(Result::ok).collect();
    let Some(table) = names.iter().find(|n| *n == wanted).or(names.first()) else { return Ok(vec![]) };
    let mut st = conn.prepare(&format!("PRAGMA table_info(\"{}\")", table.replace('"', "\"\"")))?;
    let cols = st.query_map([], |r| r.get::<_, String>(1))?.filter_map(Result::ok).collect();
    Ok(cols)
}

/// 出力ファイルの見出し行だけを読む（read_header_names）。ACCESS は読まない（空）。読めなければ理由。
pub fn read_header_names(path: &str, job: &Map<String, Value>) -> Result<Vec<String>, String> {
    let fail = |e: &dyn std::fmt::Display| format!("見出しを読めませんでした: {e}");
    match naming::normalize_output_format(job.get("output_format"), Some(&json!(paths::py_name(path)))) {
        "sqlite3" => table_header(path, &text(job.get("table"))).map_err(|e| fail(&e)),
        "csv" => text_header(path, ',').map_err(|e| fail(&e)),
        "txt" => text_header(path, '\t').map_err(|e| fail(&e)),
        "xlsx" => {
            // ブックは丸ごと読むので、大きすぎる物は読まない
            const XLSX_LIMIT: u64 = 256 << 20;
            if std::fs::metadata(path).map_err(|e| fail(&e))?.len() > XLSX_LIMIT {
                return Err("EXCEL のファイルが大きすぎる（256MB を超える）ため、見出しを読みませんでした".into());
            }
            let bytes = std::fs::read(path).map_err(|e| fail(&e))?;
            crate::mlang::header_names(std::rc::Rc::new(bytes), job.get("sheet").and_then(Value::as_str))
                .ok_or_else(|| "見出しを読めませんでした: EXCEL のブックとして読めません".into())
        }
        _ => Ok(vec![]),
    }
}

/// 同じ名前が 2 回以上現れる列（duplicate_columns。最初に出た順）。
pub(crate) fn duplicate_columns(cols: &[String]) -> Vec<Value> {
    let mut seen: Vec<(String, i64)> = Vec::new();
    for c in cols {
        match seen.iter_mut().find(|(n, _)| n == c) {
            Some((_, k)) => *k += 1,
            None => seen.push((c.clone(), 1)),
        }
    }
    seen.into_iter().filter(|(_, k)| *k > 1).map(|(n, k)| json!({"name": n, "count": k})).collect()
}

/// 公開先の出力の見出し（手元へ写してから読む）。
fn output_header(core: &Core, output: &str, job: &Map<String, Value>) -> Result<Vec<String>, String> {
    let copy = localcopy::read_copy(output, &|m: &str| core.log(m)).map_err(|e| e.reason(output))?;
    read_header_names(&copy, job)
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
    let data = crate::writer::body_object(ask, false)?;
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
    let output = job.as_ref().map(|j| joinplan::viewer_output_path(core, &bases, j, &cfg, &runs));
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
                match output_header(core, op, j) {
                    Ok(cols) => {
                        out_cols = cols;
                        out_from = op.clone();
                        if !out_cols.is_empty() {
                            runs::save_column_cache(core, &rp, &json!(out_cols), &Value::Null, "output", j)?;
                        }
                    }
                    Err(e) => out_error = e,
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

// ==== POST /api/column-plan ====

/// `int(settings.get(k, default) or default)`。数でも数の字でも読む。読めない値は Python が例外にするので Pass。
fn int_setting(s: &Map<String, Value>, k: &str, default: i64) -> R<i64> {
    match s.get(k) {
        None => Ok(default),
        Some(v) if !pyish::truthy(v) => Ok(default),
        Some(Value::String(t)) => match pyish::parse_int(t) {
            Ok(Some(n)) => Ok(n),
            _ => Err(Pass),
        },
        Some(v @ (Value::Number(_) | Value::Bool(_))) => pyish::int_or(Some(v), default).map_err(|_| Pass),
        Some(_) => Err(Pass),
    }
}

fn strings(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array).map(|a| a.iter().map(pyish::py_str).collect()).unwrap_or_default()
}

pub(crate) fn post_column_plan(core: &Core, ask: &Ask, _: &[String]) -> Reply {
    column_plan(core, ask).unwrap_or_else(|_| Reply::pass())
}

/// 列分割の下調べ。RNE の列定義を用意し、削除できる列と必ず残る列に分け、分割の効き目を見積もる（lib/navi_web.py の column_plan）。
/// 列名の入手は安いものから順に試す: 控え → 直近の出力ファイル。分類は RNE を開く子のプロセスが調べる（控えにあれば開かない）。
fn column_plan(core: &Core, ask: &Ask) -> R<Reply> {
    let data = crate::writer::body_object(ask, false)?;
    let (cfg, runs) = config::read_with(core, |_, conn| schedule::job_runs(conn))?;
    let jobs = cfg.get("jobs").and_then(Value::as_array).cloned().ok_or(Pass)?;
    let job: Option<Map<String, Value>> = match data.get("job_id").filter(|v| pyish::truthy(v)) {
        Some(id) => jobs.iter().find(|x| x.get("id") == Some(id)).and_then(Value::as_object).cloned(),
        None => None,
    };
    let Some(job) = job else { return Ok(Reply::json(200, &ok_false("保存済みの対象を選んでください"))) };
    let force = truthy(data.get("force"));
    let allow_probe = truthy(data.get("allow_probe"));
    let rp = config::rne_path(core, &job, &cfg).ok_or(Pass)?;
    let bases = core.bases().ok_or(Pass)?;
    if !is_file(&rp) {
        let value = if truthy(job.get("rne_path")) { text(job.get("rne_path")) } else { text(job.get("rne")) };
        let folder = naming::text_or(cfg.get("rne_folder"), r".\rne");
        return Ok(Reply::json(200, &ok_false(&bases.missing_message("RNE", &value, Some(&folder)))));
    }
    let started = Instant::now();
    let settings = cfg.get("settings").and_then(Value::as_object).cloned().ok_or(Pass)?;
    let (_, cached) = config::read_with(core, |_, conn| {
        let (key, sig) = (runs::rne_key(&rp), runs::rne_signature(&rp));
        load_column_cache(conn, &rp, &key, &sig)
    })?;
    let stale = cached.as_ref().is_some_and(|c| truthy(c.get("stale")));
    let state = match &cached {
        None => "miss",
        Some(_) if stale => "stale",
        Some(_) => "hit",
    };
    let output = joinplan::viewer_output_path(core, &bases, &job, &cfg, &runs);
    let (mut columns, mut source, mut notes) = (Vec::<String>::new(), String::new(), Vec::<Value>::new());
    if let (Some(c), false, false) = (&cached, stale, force) {
        columns = strings(c.get("columns"));
        source = "cache".into();
    } else {
        if cached.is_some() && stale {
            notes.push(json!("RNEが更新されていたため取り直しました"));
        }
        if is_file(&output) {
            match output_header(core, &output, &job) {
                Ok(cols) => {
                    columns = cols;
                    if !columns.is_empty() {
                        source = "output".into();
                        notes.push(json!(format!("直近の出力ファイルから読み取りました（{}）", paths::py_name(&output))));
                    }
                }
                Err(e) => notes.push(json!(format!("出力ファイルから読めませんでした: {e}"))),
            }
        }
    }
    let has_classify = cached.as_ref().is_some_and(|c| truthy(c.get("classify")));
    let need_classify = force || !(has_classify && !stale);
    let need_probe = columns.is_empty() && allow_probe;
    let (mut classify, mut layout) = (Vec::<Value>::new(), Map::<String, Value>::new());
    if need_probe || need_classify {
        // 列挙は別のプロセスで行う（DLL が落ちても窓は生き残る）
        if let Err(e) = inspectrun::navi_login(core, &cfg) {
            warn(core, "ERROR", &format!("COLUMN_PLAN_FAILED rne={rp} error={e}"));
            return Ok(Reply::json(200, &ok_false(&e)));
        }
        let mut wjob = job.clone();
        wjob.insert("_known_columns".into(), json!(columns));
        let exe = std::env::current_exe().map_err(|_| Pass)?;
        let ins = inspectrun::run_inspect_worker(core, &exe, &wjob, &cfg, &["items".to_string()], Duration::from_secs(INSPECT_TIMEOUT_SEC));
        if !truthy(ins.get("ok")) {
            let err = match ins.get("error") {
                Some(e) if pyish::truthy(e) => pyish::py_str(e),
                _ => "RNEを読み取れませんでした".to_string(),
            };
            return Ok(Reply::json(200, &json!({"ok": false, "error": err, "crashed": truthy(ins.get("crashed"))})));
        }
        layout = ins.get("layout").and_then(Value::as_object).cloned().unwrap_or_default();
        let n = |k: &str| layout.get(k).and_then(Value::as_array).map_or(0, Vec::len);
        let removable_names = strings(layout.get("removable"));
        core.log(&format!(
            "COLUMN_LAYOUT rne={rp} removable={} fixed={} condition={} data_items={} control_points={} detail={}",
            n("removable"),
            n("fixed"),
            n("condition"),
            layout.get("data_item_count").map_or("None".to_string(), pyish::py_str),
            layout.get("control_point_count").map_or("None".to_string(), pyish::py_str),
            text(ins.get("di_diag"))
        ));
        core.log(&format!("COLUMN_LAYOUT_NAMES removable={}", removable_names.iter().take(40).cloned().collect::<Vec<_>>().join(" | ")));
        // 分類は列挙結果から作れる。出力の並び順にある列が、データ欄の列かどうかを見るだけ
        if !columns.is_empty() {
            let rem: std::collections::HashSet<&String> = removable_names.iter().collect();
            classify = columns
                .iter()
                .map(|c| json!({"name": c, "removable": rem.contains(c), "locate": if rem.contains(c) { "データ" } else { "表側など" }}))
                .collect();
        }
    }
    if !columns.is_empty() && source != "cache" {
        runs::save_column_cache(core, &rp, &json!(columns), &Value::Null, if source.is_empty() { "unknown" } else { &source }, &job)?;
    }
    if !classify.is_empty() {
        runs::save_column_classification(core, &rp, &Value::Array(classify.clone()))?;
    }
    if layout.get("condition").is_some_and(|v| !v.is_null()) && !columns.is_empty() {
        runs::save_condition_items(core, &rp, layout.get("condition").unwrap_or(&Value::Null))?;
    } else if let (Some(c), false) = (&cached, stale) {
        if has_classify {
            classify = c.get("classify").and_then(Value::as_array).cloned().unwrap_or_default();
        }
    }
    // 数え上げが成功していればそれを使う（RNE だけで分かる確かな値なので、名前の突き合わせより優先する）
    let (removable, fixed, basis) = if truthy(layout.get("removable")) || truthy(layout.get("fixed")) {
        (strings(layout.get("removable")), strings(layout.get("fixed")), "layout")
    } else {
        let by =
            |want: bool| classify.iter().filter(|x| truthy(x.get("removable")) == want).map(|x| text(x.get("name"))).collect::<Vec<_>>();
        (by(true), by(false), "classify")
    };
    let elapsed = started.elapsed().as_secs_f64();
    // データ量の内訳（固定列と分割できる列）が、効き目の上限を決める。接続なしで測れる
    let (mut pw, mut anchors, mut pcov) = (None::<splitmodel::Weights>, Vec::<String>::new(), 0.0_f64);
    if is_file(&output) && !columns.is_empty() {
        match localcopy::read_copy(&output, &|m: &str| core.log(m)) {
            Ok(copy) => {
                pw = splitdata::column_weights(&copy, &job, &columns).unwrap_or_default(); // 数えられない出力は、重みなしで見積もる
                if pw.is_some() {
                    (anchors, pcov) =
                        splitmodel::pick_anchor_columns(&removable, pw.as_ref(), int_setting(&settings, "split_anchor_limit", 3)?);
                }
            }
            Err(e) => warn(core, "WARNING", &format!("COLUMN_PLAN_WEIGHTS_FAILED rne={rp} error={}", e.reason(&output))),
        }
    }
    let dupes = duplicate_columns(&columns);
    if !dupes.is_empty() {
        let first: Vec<String> = dupes.iter().take(10).map(|d| format!("'{}'", text(d.get("name")))).collect();
        warn(core, "WARNING", &format!("COLUMN_DUPLICATES rne={rp} count={} names=[{}]", dupes.len(), first.join(", ")));
    }
    let payload = splitmodel::split_payload_profile(&columns, &removable, pw.as_ref());
    let max_lines = int_setting(&settings, "api_parallel_max_lines", 4)?;
    let solo_budget = int_setting(&settings, "api_parallel_lines", 12)?.max(1);
    let fmt = naming::normalize_output_format(job.get("output_format"), job.get("output_file"));
    // 保存した控えを含めて、いまの設定の写しから読み直す
    let (_, (timing, incompatible, trials, link, chosen_why, runtime_split)) = config::read_with(core, |cfg2, conn| {
        let key = runs::rne_key(&rp);
        let timing = load_rne_timing(conn, &key)?;
        let incompatible = splitdata::split_incompatible(conn, &key);
        let trials = splitdata::load_split_trials(conn, Some(&key));
        let mut link = splitdata::split_link_profile(conn, Some(&key))?;
        if link.get("samples").and_then(Value::as_i64).unwrap_or(0) == 0 {
            link = splitdata::split_link_profile(conn, None)?; // このRNEの実測が無ければ全体の実測を使う
        }
        let (chosen, why) = runsplit::plan_run_split(core, conn, &rp, &job, cfg2, fmt, solo_budget)?;
        let view = runsplit::runtime_view(conn, &rp, &job, cfg2, chosen.as_ref(), &why, solo_budget)?;
        Ok((timing, incompatible, trials, link, why, view))
    })?;
    let _ = chosen_why;
    let timing_t = timing.as_ref().and_then(|m| splitmodel::Timing::from_json(&Value::Object(m.clone())));
    let headroom = splitmodel::headroom_of(&link);
    let Some((mut best, mut best_gain, detail_rows)) =
        splitmodel::recommend_split_parts(&columns, &removable, max_lines, &trials, timing_t.as_ref(), pw.as_ref(), &settings, headroom)
    else {
        return Err(Pass);
    };
    let reason = splitmodel::split_gain_reason(&columns, &removable, best.max(2), timing_t.as_ref(), pw.as_ref());
    let slope = headroom.map(|h| h - 1.0);
    let tp = json!({"samples": link.get("samples").cloned().unwrap_or(json!(0)), "slope": slope,
                    "points": link.get("points").cloned().unwrap_or(json!([])), "link": link});
    let breakeven = splitmodel::split_breakeven_share(slope);
    core.log(&format!(
        "SPLIT_PAYLOAD rne={rp} unit={} fixed={}({:.0}%) splittable={}({:.0}%) anchors={} coverage={pcov:.4}",
        payload.unit,
        payload.fixed,
        payload.fixed_share * 100.0,
        payload.splittable,
        payload.splittable_share * 100.0,
        if anchors.is_empty() { "(なし)".to_string() } else { pyish::py_repr(&json!(anchors)) }
    ));
    if incompatible || !dupes.is_empty() {
        best = 1;
        best_gain = 1.0;
    }
    core.log(&format!(
        "COLUMN_PLAN rne={rp} job={} source={source} basis={basis} columns={} removable={} fixed={} recommend={best} gain={} incompatible={} elapsed={elapsed:.2}s",
        text(job.get("name")),
        columns.len(),
        removable.len(),
        fixed.len(),
        pyish::py_str(&json!(best_gain)),
        if incompatible { "True" } else { "False" }
    ));
    Ok(Reply::json(
        200,
        &json!({
            "ok": true, "rne": rp, "job": job.get("name").cloned().unwrap_or(Value::Null), "source": source, "cache_state": state,
            "columns": columns, "column_count": columns.len(), "classify": classify, "removable": removable, "fixed": fixed,
            "removable_count": removable.len(), "fixed_count": fixed.len(), "basis": basis, "layout": layout, "classify_error": "",
            "captured_at": cached.as_ref().and_then(|c| c.get("captured_at")).cloned().filter(pyish::truthy).unwrap_or(json!("")),
            "notes": notes, "probe": {}, "elapsed": splitmodel::round_n(elapsed, 2),
            "recommended_parts": best, "predicted_gain": best_gain, "gain_detail": detail_rows, "gain_reason": reason,
            "timing": timing.map_or(Value::Null, Value::Object), "incompatible": incompatible, "payload": payload.to_json(),
            "anchors": anchors, "anchor_coverage": splitmodel::round_n(pcov, 4), "throughput": tp, "breakeven_fixed_share": breakeven,
            "duplicates": dupes, "link": link, "useful_parts": splitmodel::split_useful_parts(headroom), "runtime_split": runtime_split,
        }),
    ))
}

// ==== POST /api/row-split-plan ====

pub(crate) fn post_row_split_plan(core: &Core, ask: &Ask, _: &[String]) -> Reply {
    row_split_plan(core, ask).unwrap_or_else(|_| Reply::pass())
}

/// 「分け方を探す」で読んだ軸の一覧を覚えておく（save_axis_survey）。影実行が同じ問い合わせを繰り返さずに済む。あくまで目安。
fn save_axis_survey(core: &Core, rp: &str, axes: &[Value], parts: i64) -> R<()> {
    if axes.is_empty() {
        return Ok(());
    }
    let key = runs::rne_key(rp);
    let (mtime, size) = runs::rne_signature(rp);
    let rec = json!({"rne": rp, "axes": axes, "parts": parts, "rne_mtime_ns": mtime, "rne_size": size, "taken_at": writer::stamp(core)});
    let dir = baseline_dir(core, rp, &key)?;
    std::fs::write(dir.join("axes.json"), writer::py_dumps(&rec)).map_err(|_| Pass)?;
    core.log(&format!("AXIS_SURVEY_SAVE rne={rp} 軸={}本", axes.len()));
    Ok(())
}

/// 行分割の下調べ。分割できる列を探し、実行と転送の内訳を測る（lib/navi_web.py の row_split_plan）。出力ファイルには一切触れない。
/// probe が真なら、転送なしの実行で所要時間の内訳も測る（ここだけサーバーへ行く）。
fn row_split_plan(core: &Core, ask: &Ask) -> R<Reply> {
    let data = crate::writer::body_object(ask, false)?;
    let (cfg, runs_) = config::read_with(core, |_, conn| schedule::job_runs(conn))?;
    let jobs = cfg.get("jobs").and_then(Value::as_array).cloned().ok_or(Pass)?;
    let job: Option<Map<String, Value>> = match data.get("job_id").filter(|v| pyish::truthy(v)) {
        Some(id) => jobs.iter().find(|x| x.get("id") == Some(id)).and_then(Value::as_object).cloned(),
        None => None,
    };
    let Some(job) = job else { return Ok(Reply::json(200, &ok_false("保存済みの対象を選んでください"))) };
    let rp = config::rne_path(core, &job, &cfg).ok_or(Pass)?;
    let bases = core.bases().ok_or(Pass)?;
    if !is_file(&rp) {
        let value = if truthy(job.get("rne_path")) { text(job.get("rne_path")) } else { text(job.get("rne")) };
        let folder = naming::text_or(cfg.get("rne_folder"), r".\rne");
        return Ok(Reply::json(200, &ok_false(&bases.missing_message("RNE", &value, Some(&folder)))));
    }
    let settings = cfg.get("settings").and_then(Value::as_object).cloned().ok_or(Pass)?;
    let parts = match data.get("parts") {
        Some(v) if pyish::truthy(v) => match v {
            Value::String(t) => pyish::parse_int(t).ok().flatten().ok_or(Pass)?,
            Value::Number(_) | Value::Bool(_) => pyish::int_or(Some(v), 2).map_err(|_| Pass)?,
            _ => return Err(Pass),
        },
        _ => 2,
    }
    .clamp(2, 8);
    let started = Instant::now();
    // 行を絞れるのは管理ポイントだけ。まず RNE から軸を読む（直近の出力に依存しないので、どの RNE でも同じように調べられる）
    let (mut axes, mut axes_error) = (Vec::<Map<String, Value>>::new(), String::new());
    match inspectrun::navi_login(core, &cfg) {
        Err(e) => axes_error = e,
        Ok(_) => {
            let mut wjob = job.clone();
            wjob.insert("_read_names".into(), json!(true));
            let exe = std::env::current_exe().map_err(|_| Pass)?;
            let secs = int_setting(&settings, "split_trial_timeout_seconds", 1800)?;
            let ins =
                inspectrun::run_inspect_worker(core, &exe, &wjob, &cfg, &["axes".to_string()], Duration::from_secs(secs.max(0) as u64));
            if truthy(ins.get("ok")) {
                axes = ins
                    .get("axes")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(|x| x.as_object().cloned()).collect())
                    .unwrap_or_default();
            } else {
                axes_error = match ins.get("error") {
                    Some(e) if pyish::truthy(e) => pyish::py_str(e),
                    _ => "管理ポイントを読み取れませんでした".to_string(),
                };
            }
        }
    }
    let choice = rowaxis::row_axis_choice(&data, &job);
    let output = joinplan::viewer_output_path(core, &bases, &job, &cfg, &runs_);
    let names: Vec<String> = axes.iter().map(|a| a.get("name").map_or("None".to_string(), pyish::py_str)).collect();
    // 軸の散らばりは、出力ファイルを直接読む（Python の axis_balance_scores は写しを作らない）
    let scores = rowplan::axis_balance_scores(&output, &job, &names).unwrap_or_default(); // 数えられない出力は、散らばりなしで選ぶ
    let (_, (blocked_rows, cached)) = config::read_with(core, |_, conn| {
        let key = runs::rne_key(&rp);
        let sig = runs::rne_signature(&rp);
        Ok((blocked_row_axes(conn, &key)?, load_column_cache(conn, &rp, &key, &sig)?))
    })?;
    let blocked: rowaxis::Blocked = blocked_rows
        .into_iter()
        .map(|(n, v)| (n, v.get("reason").filter(|x| pyish::truthy(x)).map(pyish::py_str).unwrap_or_default()))
        .collect();
    let (axis, mut ranked, axis_why) =
        rowaxis::pick_row_axis_by_mode(&axes, parts, &choice.mode, choice.index, &choice.name, &scores, &blocked)?;
    core.log(&format!(
        "ROW_AXES rne={rp} 読めた軸={} 使える={} 決め方={} 既定={}（{axis_why}）",
        axes.len(),
        ranked.iter().filter(|x| truthy(x.get("usable")) && truthy(x.get("enough"))).count(),
        choice.mode,
        axis.as_ref().map_or("(なし)".to_string(), |a| text(a.get("name")))
    ));
    // 選んだ軸は、一覧の中の同じ 1 件（Python は同じ辞書）。一覧へ足す印も、選んだ軸に写る
    let axis_pos = axis.as_ref().and_then(|a| ranked.iter().position(|x| x.get("name") == a.get("name") && x.get("rank") == a.get("rank")));
    for x in ranked.iter_mut() {
        let name = text(x.get("name"));
        if let Some(sc) = scores.get(&name) {
            x.insert(
                "balance".into(),
                json!({"top_share": splitmodel::round_n(sc.top_share, 4), "distinct": sc.distinct, "blank_rows": sc.blank_rows}),
            );
            // 値が空の行はどのカテゴリにも入らない。この軸で分けるとその行が落ちる
            if sc.blank_rows != 0 {
                x.insert("usable".into(), json!(false));
                x.insert(
                    "reason".into(),
                    json!(format!("値が空の行が{}行あります。この軸で分けるとその行が結果から落ちます", sc.blank_rows)),
                );
            }
        }
    }
    let axis_json = axis_pos.map_or(Value::Null, |i| Value::Object(ranked[i].clone()));
    // ここで読んだ一覧を覚えておく（影実行が同じ問い合わせを繰り返さずに済む）
    let axes_values: Vec<Value> = axes.iter().cloned().map(Value::Object).collect();
    save_axis_survey(core, &rp, &axes_values, parts)?;
    let modes: Vec<Value> = rowaxis::MODE_LABELS.iter().map(|(k, v)| json!({"id": k, "label": v})).collect();
    let state_cols = cached.as_ref().and_then(|c| c.get("columns")).filter(|v| pyish::truthy(v)).cloned();
    let ranked_json: Vec<Value> = ranked.into_iter().map(Value::Object).collect();
    let Some(Value::Array(columns)) = state_cols else {
        return Ok(Reply::json(
            200,
            &json!({
                "ok": true, "rne": rp, "job": job.get("name").cloned().unwrap_or(Value::Null), "parts": parts, "axes": ranked_json, "axis": axis_json,
                "axes_error": axes_error, "axis_mode": choice.mode, "axis_why": axis_why, "axis_modes": modes, "columns": 0, "fixed": 0,
                "removable_count": 0, "candidates": [], "examined": 0, "sample_rows": 0,
                "candidate_error": "列定義が未取得です（手順2の「列を調べる」を実行すると、列の情報も出せます）",
                "breakdown": {"known": false}, "condition_items": [],
            }),
        ));
    };
    let columns: Vec<String> = columns.iter().map(pyish::py_str).collect();
    let classify = cached.as_ref().and_then(|c| c.get("classify")).and_then(Value::as_array).cloned().unwrap_or_default();
    let by = |want: bool| classify.iter().filter(|x| truthy(x.get("removable")) == want).map(|x| text(x.get("name"))).collect::<Vec<_>>();
    let (removable, fixed) = (by(true), by(false));
    // 絞り込みの条件は「条件欄」の項目に付く。出力される列（データ欄）に同じ条件を設定しても 1 行も絞れない
    let cond_items: Vec<String> = cached
        .as_ref()
        .and_then(|c| c.get("condition"))
        .and_then(Value::as_array)
        .map(|a| a.iter().map(pyish::py_str).collect())
        .unwrap_or_default();
    // 1) どの列でどう割ると均等になるか。直近の出力を読むだけで、サーバーには触れない
    let (mut cand, mut cand_error) = (None::<Value>, String::new());
    if is_file(&output) {
        match localcopy::read_copy(&output, &|m: &str| core.log(m)) {
            Ok(copy) => match rowplan::row_split_candidates(&copy, &job, &columns, &removable, parts) {
                Ok(found) => cand = found,
                Err(Pass) => cand_error = "直近の出力ファイルに数えられない値があり、候補を探せませんでした".into(),
            },
            Err(e) => cand_error = e.reason(&output),
        }
        if !cand_error.is_empty() {
            warn(core, "WARNING", &format!("ROW_SPLIT_CANDIDATES_FAILED rne={rp} error={cand_error}"));
        }
    } else {
        cand_error = "直近の出力ファイルがありません。1回実行すると候補を探せます".into();
    }
    if let Some(c) = &cand {
        let list = c["candidates"].as_array().cloned().unwrap_or_default();
        core.log(&format!(
            "ROW_SPLIT_CANDIDATES rne={rp} 調べた列={} 候補={} 最良={}",
            pyish::py_str(&c["examined"]),
            list.len(),
            list.first().map_or("(なし)".to_string(), |f| format!("{} 偏り{}", text(f.get("column")), pyish::py_str(&f["balance"])))
        ));
    }
    // 2) 所要時間の内訳。ここだけサーバーへ行く（転送はしない）。前回の実行で運んだバイト数を足す
    let (mut deferred, mut probe_error) = (Value::Null, String::new());
    if truthy(data.get("probe")) {
        match measure_server_time(core, &job, &cfg, &settings) {
            Ok(v) => deferred = v,
            Err(e) => {
                warn(core, "WARNING", &format!("ROW_SPLIT_PROBE_FAILED rne={rp} error={e}"));
                probe_error = e;
            }
        }
    }
    let (_, (timing, link)) = config::read_with(core, |_, conn| {
        let key = runs::rne_key(&rp);
        Ok((load_rne_timing(conn, &key)?, splitdata::split_link_profile(conn, Some(&key))?))
    })?;
    let lastm = runs_
        .iter()
        .find(|(k, _)| Some(k) == job.get("id"))
        .and_then(|(_, r)| r.get("metrics"))
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let mut timing = timing;
    if let Some(t) = timing.as_mut() {
        if truthy(lastm.get("transfer_bytes")) && !truthy(lastm.get("split_parts")) {
            let b = match lastm.get("transfer_bytes") {
                Some(v @ (Value::Number(_) | Value::Bool(_))) => pyish::int_or(Some(v), 0).map_err(|_| Pass)?,
                Some(Value::String(s)) => pyish::parse_int(s).ok().flatten().ok_or(Pass)?,
                _ => return Err(Pass),
            };
            t.insert("bytes".into(), json!(b));
        }
    }
    let breakdown = rowplan::row_split_breakdown(timing.as_ref(), Some(&deferred));
    if !deferred.is_null() {
        // 転送なしの実行は行数を返さないことがある（受信して初めて分かる）。行数は前回の実行の実績を使う
        core.log(&format!(
            "ROW_SPLIT_PROBE rne={rp} 転送なしの実行={}s 内訳={}",
            pyish::py_str(&deferred["execute_seconds"]),
            pyish::py_str(&breakdown)
        ));
    }
    let candidates: Vec<Value> = cand
        .as_ref()
        .and_then(|c| c["candidates"].as_array())
        .map(|a| {
            a.iter()
                .map(|x| {
                    let mut m = x.as_object().cloned().unwrap_or_default();
                    let inc = cond_items.contains(&text(x.get("column")));
                    m.insert("in_condition".into(), json!(inc));
                    Value::Object(m)
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(Reply::json(
        200,
        &json!({
            "ok": true, "rne": rp, "job": job.get("name").cloned().unwrap_or(Value::Null), "parts": parts, "columns": columns.len(), "fixed": fixed.len(),
            "removable_count": removable.len(), "axes": ranked_json, "axis": axis_json, "axes_error": axes_error, "axis_mode": choice.mode, "axis_why": axis_why,
            "axis_modes": modes, "condition_items": cond_items, "candidates": candidates,
            "examined": cand.as_ref().map_or(json!(0), |c| c["examined"].clone()), "sample_rows": cand.as_ref().map_or(json!(0), |c| c["rows"].clone()),
            "candidate_error": cand_error, "timing": timing.map_or(Value::Null, Value::Object), "deferred": deferred, "probe_error": probe_error,
            "breakdown": breakdown, "link": link, "elapsed": splitmodel::round_n(started.elapsed().as_secs_f64(), 2),
        }),
    ))
}

/// 転送なしの実行の実測（子のプロセスで測る）。
fn measure_server_time(
    core: &Core,
    job: &Map<String, Value>,
    cfg: &Map<String, Value>,
    settings: &Map<String, Value>,
) -> Result<Value, String> {
    inspectrun::navi_login(core, cfg)?;
    let mut wjob = job.clone();
    wjob.insert("_read_names".into(), json!(false));
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let secs = int_setting(settings, "split_trial_timeout_seconds", 1800).unwrap_or(1800).max(0) as u64;
    let ins = inspectrun::run_inspect_worker(core, &exe, &wjob, cfg, &["timing".to_string()], Duration::from_secs(secs));
    match ins.get("deferred").filter(|v| truthy(ins.get("ok")) && pyish::truthy(v)) {
        Some(v) => Ok(v.clone()),
        None => Err(naming::text_or(ins.get("error"), "内訳を測れませんでした")),
    }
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
