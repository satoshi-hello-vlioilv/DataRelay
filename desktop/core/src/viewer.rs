//! データビュワー（2.28.0〜）。lib/navi_web.py の data_viewer・data_viewer_jobs と、app.read_preview_data（CSV・TXT・SQLite3）と同じ答えを返す。
//!
//!   - GET /api/data-viewer/jobs     … ビュワーで選べる対象（形式・ファイルがあるか）
//!   - GET /api/data-viewer/<job_id> … 1つの出力ファイルの中身（公開先は直接開かず、手元へ写してから読む。localcopy.rs）
//!   - POST /api/data-viewer/export-pivot … 集計表を CSV・TXT で書き出す（2.32.0〜。EXCEL は Python が書く）
//!
//! CSV は CPython の _csv.c（excel の決まり: 区切り , か \t・囲み " ・"" は " ・strict でない）と同じ順で読む。
//! 文字コードは utf-8-sig → cp932 → utf-8 の順に、読み切れた物を使う（textread.rs と同じ読み方）。
//! 値ごとに分けて出す対象は、値ごとのファイルを並べる（variants.rs。2.29.0〜）。
//! Parquet（2.201.0〜）は、書き手と同じ crate の読み手で先頭から読む（parquetout::read_table）。Python は pyarrow を持たないので Rust だけが読む。
//! EXCEL・ACCESS、1 欄が 131072 字を超える CSV、SQLite のバイト列・数でない小数は Python へ回す。
use crate::config::{self, Pass};
use crate::http::{Ask, Reply};
use crate::localcopy::{self, CopyError};
use crate::textread::{self, Enc};
use crate::{joinplan, naming, paths, pyish, routes::Core, schedule, variants};
use serde_json::{json, Map, Value};

type R<T> = Result<T, Pass>;

const VIEWER_MAX_CELLS: usize = 20_000_000;
const VIEWER_MAX_ROWS: usize = 100_000;

/// viewer_row_budget（その列数のとき、画面へ何行まで渡すか）。
fn row_budget(columns: usize) -> usize {
    (VIEWER_MAX_CELLS / columns.max(1)).clamp(1, VIEWER_MAX_ROWS)
}

// ==== CSV（CPython の _csv.c と同じ順） =====================================

#[derive(PartialEq, Clone, Copy)]
enum St {
    StartRecord,
    StartField,
    InField,
    InQuoted,
    QuoteInQuoted,
    EatCrnl,
}

/// csv.reader(open(newline='')) の行（\r・\n・\r\n で分け、行の終わりの字は残す）。
fn raw_lines(s: &str) -> Vec<&str> {
    let b = s.as_bytes();
    let (mut out, mut start, mut i) = (Vec::new(), 0, 0);
    while i < b.len() {
        match b[i] {
            b'\n' => {
                out.push(&s[start..=i]);
                start = i + 1;
            }
            b'\r' => {
                let end = if b.get(i + 1) == Some(&b'\n') { i + 1 } else { i };
                out.push(&s[start..=end]);
                i = end;
                start = end + 1;
            }
            _ => {}
        }
        i += 1;
    }
    if start < b.len() {
        out.push(&s[start..]);
    }
    out
}

/// list(csv.reader(..., delimiter=d))。1 欄の長さに上限は無い（Python は 131,072 字で止まる）。
pub fn read_csv(s: &str, delim: char) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let (mut fields, mut field, mut st) = (Vec::<String>::new(), String::new(), St::StartRecord);
    for line in raw_lines(s) {
        // 1字ずつ。最後に行の終わりの印（EOL）を1つ
        for c in line.chars().map(Some).chain(std::iter::once(None)) {
            let nl = matches!(c, Some('\n') | Some('\r'));
            loop {
                match st {
                    St::StartRecord => {
                        if c.is_none() {
                            break; // 空の行 → 下で [] を1件にする
                        } else if nl {
                            st = St::EatCrnl;
                            break;
                        }
                        st = St::StartField;
                        continue; // 同じ字を StartField で読み直す
                    }
                    St::StartField => {
                        if nl || c.is_none() {
                            fields.push(std::mem::take(&mut field));
                            st = if c.is_none() { St::StartRecord } else { St::EatCrnl };
                        } else if c == Some('"') {
                            st = St::InQuoted;
                        } else if c == Some(delim) {
                            fields.push(std::mem::take(&mut field));
                        } else {
                            field.push(c.unwrap_or_default());
                            st = St::InField;
                        }
                    }
                    St::InField => {
                        if nl || c.is_none() {
                            fields.push(std::mem::take(&mut field));
                            st = if c.is_none() { St::StartRecord } else { St::EatCrnl };
                        } else if c == Some(delim) {
                            fields.push(std::mem::take(&mut field));
                            st = St::StartField;
                        } else {
                            field.push(c.unwrap_or_default());
                        }
                    }
                    St::InQuoted => match c {
                        None => {}
                        Some('"') => st = St::QuoteInQuoted,
                        Some(ch) => field.push(ch),
                    },
                    St::QuoteInQuoted => {
                        if c == Some('"') {
                            field.push('"');
                            st = St::InQuoted;
                        } else if c == Some(delim) {
                            fields.push(std::mem::take(&mut field));
                            st = St::StartField;
                        } else if nl || c.is_none() {
                            fields.push(std::mem::take(&mut field));
                            st = if c.is_none() { St::StartRecord } else { St::EatCrnl };
                        } else {
                            field.push(c.unwrap_or_default());
                            st = St::InField;
                        }
                    }
                    St::EatCrnl => {
                        if nl {
                        } else if c.is_none() {
                            st = St::StartRecord;
                        } else {
                            unreachable!("行の終わりの字の後ろに、同じ行の字は来ない（raw_lines が分ける）");
                        }
                    }
                }
                break;
            }
        }
        if st == St::StartRecord {
            rows.push(std::mem::take(&mut fields));
        }
    }
    // 終わりで囲みが閉じていない・欄が残っている → その欄で1件にする（strict でないとき）
    if !field.is_empty() || st == St::InQuoted {
        fields.push(field);
        rows.push(fields);
    }
    rows
}

/// textread の is_junk_line を、1つの欄の字に（is_junk_row で使う）。
fn junk_text(v: &str) -> bool {
    let body = v.trim_matches(|c| c == ' ' || c == '\t' || c == '\u{3000}');
    !body.is_empty() && body.chars().all(|c| (c < '\u{20}' && c != '\t') || c == '\u{7f}' || c == '\u{fffd}')
}

/// navi_text.is_junk_row（空か読めない記号だけの欄でできていて、読めない記号の欄が1つはある）。
fn junk_row(cells: &[String]) -> bool {
    cells.iter().any(|v| junk_text(v))
        && cells.iter().all(|v| v.trim_matches(|c| c == ' ' || c == '\t' || c == '\u{3000}').is_empty() || junk_text(v))
}

/// 読み取りの答え（read_preview_data）: (形式, 見出し, 行, 件数, 切る前の列数)。
pub(crate) struct Data {
    pub(crate) fmt: &'static str,
    pub(crate) headers: Vec<String>,
    pub(crate) rows: Vec<Vec<String>>,
    pub(crate) total: usize,
    /// ファイルの中の表（SQLite3）・シート（EXCEL）の名前。ほかの形式は空
    pub(crate) tables: Vec<String>,
}

impl Data {
    /// 見出しと、見出しの数にそろえた行。
    pub(crate) fn into_table(self) -> (Vec<String>, Vec<Vec<String>>) {
        let n = self.headers.len();
        (self.headers, self.rows.into_iter().map(|r| r.into_iter().take(n).collect()).collect())
    }
}

/// 出力の 1 ファイルを、形式に合わせて読む。読めなければ理由の文（画面へそのまま出す）。
/// データビュワー・結合の材料・後処理の見本は、どれもここを通す（同じファイルを 2 通りに読むと、画面で見た物と中身がずれるため）。
/// job からは、表（table）とシート（sheet）の名前だけを使う。行は先頭の limit 行まで。
pub(crate) fn read_file(path: &str, fmt: &'static str, job: &Map<String, Value>, limit: usize) -> Result<Data, String> {
    let bytes = || std::fs::read(path).map_err(|e| format!("ファイルを読めませんでした（{}）", crate::publish::busy_reason(Some(&e))));
    let name = |k: &str| pyish::text_or_empty(job.get(k));
    match fmt {
        "sqlite3" => read_sqlite(path, &name("table"), limit),
        "csv" | "txt" => read_text_table(&bytes()?, fmt, limit),
        "xlsx" => crate::mlang::sheet_table(bytes()?, &name("sheet"), limit).map(|t| Data {
            fmt,
            headers: t.headers,
            rows: t.rows,
            total: t.total,
            tables: t.sheets,
        }),
        "accdb" => crate::accdb::read_table(std::path::Path::new(path), &name("table"), limit).map(|(headers, rows, total)| Data {
            fmt,
            headers,
            rows,
            total,
            tables: vec![],
        }),
        "parquet" => read_parquet(path, limit),
        _ => Err(format!("未対応形式です: {fmt}")),
    }
}

fn read_text_table(bytes: &[u8], fmt: &'static str, limit: usize) -> Result<Data, String> {
    let delim = if fmt == "csv" { ',' } else { '\t' };
    let data = [Enc::Utf8Sig, Enc::Cp932, Enc::Utf8].into_iter().find_map(|enc| {
        let (s, bad) = textread::decode(enc, bytes);
        (!bad).then(|| read_csv(&s, delim))
    });
    let mut data = data.ok_or("文字コードを判定できません")?.into_iter().filter(|r| !junk_row(r));
    let headers = data.next().unwrap_or_default();
    let rows: Vec<_> = data.by_ref().take(limit).collect();
    let total = rows.len() + data.count();
    Ok(Data { fmt, headers, rows, total, tables: vec![] })
}

/// SQLite の値の字（Python の str(v)。空は空）。バイト列は大きさだけを出す。
fn sql_text(v: rusqlite::types::ValueRef) -> String {
    use rusqlite::types::ValueRef::*;
    match v {
        Null => String::new(),
        Integer(i) => i.to_string(),
        Real(f) => match serde_json::Number::from_f64(f) {
            Some(n) => pyish::py_str(&Value::Number(n)),
            None => if f > 0.0 { "inf" } else { "-inf" }.into(), // SQLite は NaN を NULL で持つ
        },
        Text(t) => String::from_utf8_lossy(t).into_owned(),
        Blob(b) => format!("（バイト列 {} バイト）", b.len()),
    }
}

fn read_sqlite(path: &str, want: &str, limit: usize) -> Result<Data, String> {
    let read = || -> rusqlite::Result<Option<Data>> {
        let c = rusqlite::Connection::open_with_flags(
            path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        let strings = |sql: &str, at: usize| -> rusqlite::Result<Vec<String>> {
            c.prepare(sql)?
                .query_map([], |r| Ok(String::from_utf8_lossy(r.get_ref(at)?.as_bytes().unwrap_or_default()).into_owned()))?
                .collect()
        };
        let tables = strings("SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE '_更新情報' ORDER BY name", 0)?;
        let Some(table) = tables.iter().find(|t| t.as_str() == want).or(tables.first()) else { return Ok(None) };
        let q = format!("\"{}\"", table.replace('"', "\"\""));
        let headers = strings(&format!("PRAGMA table_info({q})"), 1)?;
        let total: i64 = c.query_row(&format!("SELECT COUNT(*) FROM {q}"), [], |r| r.get(0))?;
        let mut st = c.prepare(&format!("SELECT * FROM {q} LIMIT ?"))?;
        let n = st.column_count();
        let mut rows = Vec::new();
        let mut it = st.query([limit as i64])?;
        while let Some(r) = it.next()? {
            rows.push((0..n).map(|i| r.get_ref(i).map(sql_text)).collect::<rusqlite::Result<Vec<_>>>()?);
        }
        Ok(Some(Data { fmt: "sqlite3", headers, rows, total: total.max(0) as usize, tables }))
    };
    match read() {
        Ok(Some(d)) => Ok(d),
        Ok(None) => Err("表示できるテーブルがありません".into()),
        // Python の str(sqlite3.Error) と同じ、SQLite の言葉
        Err(rusqlite::Error::SqliteFailure(_, Some(m))) => Err(m),
        Err(e) => Err(e.to_string()),
    }
}

/// Parquet を先頭から読む（行は VIEWER_MAX_ROWS と、列数ごとの上限の手前まで。大きなファイルを丸ごとは読まない）。
/// 開けない・壊れているときは、Python へ回さず画面へ理由を返す（Python は Parquet を読めない）。
fn read_parquet(path: &str, limit: usize) -> Result<Data, String> {
    let want = |columns: usize| limit.min(row_budget(columns).saturating_add(1));
    crate::parquetout::read_table(std::path::Path::new(path), &want).map(|t| Data {
        fmt: "parquet",
        headers: t.headers,
        rows: t.rows,
        total: t.total,
        tables: vec![],
    })
}

/// 形式（normalize_output_format(job.output_format, 道の名前)）。
fn format_of(job: &Map<String, Value>, path: &str) -> &'static str {
    naming::normalize_output_format(job.get("output_format"), Some(&json!(paths::py_name(path))))
}

/// いまの出力ファイルの、先頭の limit 行（後処理を使っていない対象の、後処理の前の表）。→ (値, 場所, 中身)。
/// 出力がまだ無ければ None。読めなければ理由の文。
pub(crate) fn current_output(
    core: &Core,
    c: &Map<String, Value>,
    runs: &[(Value, Map<String, Value>)],
    job: &Map<String, Value>,
    limit: usize,
) -> Result<Option<(String, String, Data)>, String> {
    let Some(b) = core.bases() else { return Ok(None) };
    let files = if variants::active(job).unwrap_or(false) {
        let files = variants::viewer_files(core, &b, job, c, runs).map_err(|_| "値ごとの出し先を決められません")?;
        files.into_iter().map(|x| (x.value, x.path)).collect()
    } else {
        vec![(String::new(), joinplan::viewer_output_path(core, &b, job, c, runs))]
    };
    let Some((value, path)) = files.into_iter().find(|(_, p)| is_file(p)) else { return Ok(None) };
    let copy = match localcopy::read_copy(&path, &|m| core.log(m)) {
        Ok(p) => p,
        Err(CopyError::NotCopied(e)) => return Err(e.0),
        Err(CopyError::Other) => return Err(format!("手元へ写せませんでした: {path}")),
    };
    read_file(&copy, format_of(job, &path), job, limit).map(|d| Some((value, path, d)))
}

fn jobs(cfg: &Map<String, Value>) -> &[Value] {
    cfg.get("jobs").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
}

fn is_file(p: &str) -> bool {
    std::fs::metadata(p).map(|m| m.is_file()).unwrap_or(false)
}

// ==== 受け口 ================================================================

/// GET /api/data-viewer/jobs
pub(crate) fn get_jobs(core: &Core, _: &Ask, _: &[String]) -> Reply {
    answer_jobs(core).unwrap_or_else(|_| Reply::pass())
}

fn answer_jobs(core: &Core) -> R<Reply> {
    let (c, runs) = config::read_with(core, |_, conn| schedule::job_runs(conn))?;
    let b = core.bases().ok_or(Pass)?;
    let mut items = Vec::new();
    for j in jobs(&c) {
        let Value::Object(j) = j else { return Err(Pass) };
        let (path, files) = if variants::active(j)? {
            let files = variants::viewer_files(core, &b, j, &c, &runs)?;
            // 道が決まらない値（ほかの値と同じ名前になる）は、道が空。まだ無いファイルとして見せる
            let path = match files.first() {
                Some(x) => x.path.clone(),
                None => joinplan::viewer_output_path(core, &b, j, &c, &runs),
            };
            let list: Vec<Value> = files
                .iter()
                .map(|x| {
                    json!({"value": x.value, "file": paths::py_name(&x.path), "exists": is_file(&x.path), "rows": x.rows,
                                "modified": mtime_text(&x.path)})
                })
                .collect();
            (path, Some((files.iter().any(|x| is_file(&x.path)), list)))
        } else {
            (joinplan::viewer_output_path(core, &b, j, &c, &runs), None)
        };
        let fmt = naming::normalize_output_format(j.get("output_format"), Some(&json!(paths::py_name(&path))));
        let (exists, list) = files.unwrap_or_else(|| (is_file(&path), vec![]));
        items.push(json!({"id": j.get("id").cloned().unwrap_or(Value::Null), "name": j.get("name").cloned().unwrap_or(Value::Null),
                          "format": fmt, "exists": exists, "files": list}));
    }
    Ok(Reply::json(200, &json!({"items": items})))
}

/// GET /api/data-viewer/<job_id>
pub(crate) fn get_viewer(core: &Core, ask: &Ask, params: &[String]) -> Reply {
    answer_viewer(core, ask, &params[0]).unwrap_or_else(|_| Reply::pass())
}

/// _mtime_text（'%m-%d %H:%M'。読めなければ空）。
fn mtime_text(p: &str) -> String {
    std::fs::metadata(p)
        .and_then(|m| m.modified())
        .map(|t| chrono::DateTime::<chrono::Local>::from(t).format("%m-%d %H:%M").to_string())
        .unwrap_or_default()
}

fn not_found(msg: String) -> R<Reply> {
    Ok(Reply::json(404, &json!({"ok": false, "error": msg})))
}

fn answer_viewer(core: &Core, ask: &Ask, job_id: &str) -> R<Reply> {
    let (c, runs) = config::read_with(core, |_, conn| schedule::job_runs(conn))?;
    let Some(Value::Object(job)) = jobs(&c).iter().find(|x| x.get("id").and_then(Value::as_str) == Some(job_id)) else {
        return not_found("対象が見つかりません".into());
    };
    let b = core.bases().ok_or(Pass)?;
    let want = ask.arg("value").map_err(|_| Pass)?;
    let (value, path) = if variants::active(job)? {
        let files = variants::viewer_files(core, &b, job, &c, &runs)?;
        let one = match &want {
            Some(w) => match files.iter().find(|x| &x.value == w) {
                Some(x) => Some(x),
                None => return not_found(format!("「{w}」は、この対象の値にありません")),
            },
            None => None,
        };
        if files.is_empty() {
            return not_found("まだ値ごとのファイルを作っていません。実行すると、出てきた値ごとのファイルを開けます".into());
        }
        let one = one.or_else(|| files.iter().find(|x| is_file(&x.path))).unwrap_or(&files[0]);
        if one.path.is_empty() {
            return not_found(format!("「{}」は、ほかの値と同じファイル名になるため、出力ファイルが決まりません", one.value));
        }
        (one.value.clone(), one.path.clone())
    } else {
        if let Some(w) = want.as_deref().filter(|w| !w.is_empty()) {
            return not_found(format!("「{w}」は、この対象の値にありません"));
        }
        (String::new(), joinplan::viewer_output_path(core, &b, job, &c, &runs))
    };
    if !is_file(&path) {
        return not_found(format!("出力ファイルが見つかりません: {path}"));
    }
    let fmt = format_of(job, &path);
    let name = job.get("name").cloned().unwrap_or(Value::Null);
    let log = |m: &str| core.log(m);
    let copy = match localcopy::read_copy(&path, &log) {
        Ok(p) => p,
        Err(CopyError::NotCopied(e)) => {
            core.log(&format!("DATA_VIEWER_NOT_COPIED job={} path={path} reason={}", pyish::py_str(&name), e.0));
            return Ok(Reply::json(200, &json!({"ok": false, "error": e.0, "kind": "copying"})));
        }
        Err(CopyError::Other) => {
            core.log(&format!("DATA_VIEWER_FAILED job={} path={path} reason=手元へ写せませんでした", pyish::py_str(&name)));
            return Ok(Reply::json(200, &json!({"ok": false, "error": format!("手元へ写せませんでした: {path}")})));
        }
    };
    let d = match read_file(&copy, fmt, job, VIEWER_MAX_ROWS) {
        Ok(d) => d,
        Err(m) => {
            core.log(&format!("DATA_VIEWER_FAILED job={} path={path} reason={m}", pyish::py_str(&name)));
            return Ok(Reply::json(200, &json!({"ok": false, "error": m})));
        }
    };
    let n = d.headers.len();
    let mut rows: Vec<Vec<String>> = d.rows.into_iter().map(|r| r.into_iter().take(n).collect()).collect();
    let keep = row_budget(n);
    let limited = rows.len() > keep;
    rows.truncate(keep);
    let modified = std::fs::metadata(&path)
        .and_then(|m| m.modified())
        .map(|t| chrono::DateTime::<chrono::Local>::from(t).format("%Y-%m-%dT%H:%M:%S").to_string())
        .map_err(|_| Pass)?;
    Ok(Reply::json(
        200,
        &json!({"ok": true, "name": name, "value": value, "format": d.fmt, "path": path, "modified": modified,
                "headers": d.headers, "rows": rows, "total_rows": d.total, "preview_limit": rows.len(),
                "truncated": d.total > rows.len(), "total_columns": n, "row_budget": keep, "row_budget_limited": limited}),
    ))
}

// ==== 集計表の書き出し（CSV・TXT・EXCEL） ====================

/// csv.writer（excel の決まり・QUOTE_MINIMAL・行の終わりは \r\n）の1行。区切り・" ・\r・\n を含む欄は囲み、" は "" にする。
/// 欄が1つで空の行は "" と書く（Python と同じ）。
pub fn csv_row(row: &[String], delim: char) -> String {
    let mut out = String::new();
    for (i, v) in row.iter().enumerate() {
        if i > 0 {
            out.push(delim);
        }
        let quote = v.chars().any(|c| c == delim || c == '"' || c == '\r' || c == '\n') || (row.len() == 1 && v.is_empty());
        if quote {
            out.push('"');
            out.push_str(&v.replace('"', "\"\""));
            out.push('"');
        } else {
            out.push_str(v);
        }
    }
    out.push_str("\r\n");
    out
}

/// urllib.parse.quote（英数字と _.-~/ のほかを %XX に）。
fn url_quote(s: &str) -> String {
    s.bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"_.-~/".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect()
}

/// POST /api/data-viewer/export-pivot（集計表の表示内容を CSV・TXT で書き出す）
pub(crate) fn post_export_pivot(core: &Core, ask: &Ask, _: &[String]) -> Reply {
    answer_export_pivot(core, ask).unwrap_or_else(|_| Reply::pass())
}

fn answer_export_pivot(core: &Core, ask: &Ask) -> R<Reply> {
    let bad = |m: String| Ok(Reply::json(400, &json!({"ok": false, "error": m})));
    let data = match crate::writer::body_json(ask, false)? {
        Some(Value::Object(m)) => m,
        Some(v) if pyish::truthy(&v) => return Ok(Reply::body_not_dict()), // data.get が落ちる（Python は 500。段 6 で決めた失敗の答え）（Python は 500。段 6 で決めた失敗の答え）
        _ => Map::new(),
    };
    let want = data.get("format").filter(|v| pyish::truthy(v)).cloned().unwrap_or(json!("csv"));
    let fmt = naming::normalize_output_format(Some(&want), None);
    if !matches!(fmt, "csv" | "txt" | "xlsx") {
        return bad(format!("集計結果の出力に未対応の形式です: {fmt}"));
    }
    let matrix = match data.get("matrix") {
        Some(Value::Array(a)) if !a.is_empty() => a,
        _ => return bad("出力する集計結果がありません".into()),
    };
    if matrix.len() > 1_048_576 {
        let n = matrix.len().to_string();
        let mut grouped = String::new();
        for (i, c) in n.chars().enumerate() {
            if i > 0 && (n.len() - i) % 3 == 0 {
                grouped.push(',');
            }
            grouped.push(c);
        }
        return bad(format!("行数が多すぎます（{grouped}行）。絞り込んでから出力してください"));
    }
    let cell = |v: &Value| if v.is_null() { String::new() } else { pyish::py_str(v) };
    let mut rows: Vec<Vec<String>> = matrix
        .iter()
        .map(|r| match r {
            Value::Array(a) => a.iter().map(cell).collect(),
            other => vec![cell(other)],
        })
        .collect();
    let width = rows.iter().map(Vec::len).max().unwrap_or(0);
    if width == 0 {
        return bad("出力する集計結果がありません".into());
    }
    for r in &mut rows {
        r.resize(width, String::new());
    }
    let name = naming::text_or(data.get("name"), "集計結果");
    let replaced: String =
        name.chars().map(|c| if matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') { '_' } else { c }).collect();
    let stem = pyish::strip(&replaced);
    let stem = if stem.is_empty() { "集計結果" } else { stem };
    let filename = format!("{stem}_{}{}", core.now().format("%Y%m%d_%H%M%S"), naming::output_extension(fmt));
    let payload = if fmt == "xlsx" {
        match pivot_xlsx(&rows) {
            Ok(b) => b,
            Err(m) => {
                core.log(&format!("PIVOT_EXPORT_FAILED format={fmt} rows={} reason={m}", rows.len()));
                return Ok(Reply::json(500, &json!({"ok": false, "error": m})));
            }
        }
    } else {
        let delim = if fmt == "csv" { ',' } else { '\t' };
        let mut text = String::from("\u{feff}");
        for r in &rows {
            text.push_str(&csv_row(r, delim));
        }
        text.into_bytes()
    };
    core.log(&format!("PIVOT_EXPORT format={fmt} rows={} columns={width} size={} file={filename}", rows.len() - 1, payload.len()));
    let ctype = match fmt {
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "csv" => "text/csv; charset=utf-8",
        _ => "text/plain; charset=utf-8",
    };
    Ok(Reply {
        status: 200,
        headers: vec![
            ("Content-Type".into(), ctype.into()),
            ("Content-Disposition".into(), format!("attachment; filename*=UTF-8''{}", url_quote(&filename))),
            ("Cache-Control".into(), "no-store".into()),
        ],
        body: payload,
    })
}

/// 集計表を EXCEL の本体（バイト列）にする（write_xlsx_direct(tmp,'集計結果',headers,body)。型は渡さないので全部文字）。
/// 書けなければ、理由の文。
fn pivot_xlsx(rows: &[Vec<String>]) -> Result<Vec<u8>, String> {
    let (headers, body) = rows.split_first().ok_or("出力する集計結果がありません")?;
    let kinds = vec!["text"; headers.len()];
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let tmp = std::env::temp_dir().join(format!("pivot_export_{}_{stamp}.xlsx", std::process::id()));
    let made = crate::export::write_xlsx_direct(&tmp, "集計結果", headers, body, &kinds)
        .map_err(crate::finish::fail_text)
        .and_then(|_| std::fs::read(&tmp).map_err(|e| format!("書き出した EXCEL を読み戻せませんでした（{e}）")));
    let _ = std::fs::remove_file(&tmp);
    made
}

#[cfg(test)]
mod tests {
    use super::*;

    fn csv(s: &str) -> Vec<Vec<String>> {
        read_csv(s, ',')
    }

    #[test]
    fn csv_like_python() {
        assert_eq!(csv("a,b\r\nc,d\n"), vec![vec!["a", "b"], vec!["c", "d"]]);
        assert_eq!(csv("a,\"b,\"\"c\"\"\"x,d\n\n"), vec![vec!["a", "b,\"c\"x", "d"], vec![]]);
        assert_eq!(csv("\"multi\r\nline\",z"), vec![vec!["multi\r\nline", "z"]]);
        assert_eq!(csv("a,\"open"), vec![vec!["a", "open"]]);
        assert_eq!(csv("x\ry"), vec![vec!["x"], vec!["y"]]);
        assert_eq!(csv(",\n"), vec![vec!["", ""]]);
    }

    #[test]
    fn parquet_is_readable_and_limited_by_the_viewer_budget() {
        let job = Map::new();
        assert_eq!((format_of(&job, "x/a.parquet"), format_of(&job, "a.xlsx")), ("parquet", "xlsx"));
        let p = std::env::temp_dir().join(format!("dr-viewer-pq-{}.parquet", std::process::id()));
        let body: Vec<Vec<String>> = (0..50).map(|i| vec![i.to_string(), format!("名{i}")]).collect();
        crate::parquetout::write_parquet(&p, "A", "t", &["n".into(), "名".into()], &body, &["integer", "text"]).unwrap();
        let read = || read_file(p.to_str().unwrap(), "parquet", &job, 10);
        let Ok(d) = read() else { panic!("読めるはず") };
        assert_eq!((d.fmt, d.headers, d.rows.len(), d.total), ("parquet", vec!["n".to_string(), "名".to_string()], 10, 50));
        assert_eq!(d.rows[9], vec!["9", "名9"]);
        // 壊れた物は、理由を返す
        std::fs::write(&p, b"not parquet").unwrap();
        assert!(read().is_err_and(|m| m.contains("開けません")));
        let _ = std::fs::remove_file(&p);
    }
}
