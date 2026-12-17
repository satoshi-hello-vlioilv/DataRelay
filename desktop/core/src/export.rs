//! 中間データを、指定の形式のファイルへ書き出す（app.py の export_data・lib/navi_output.py・lib/navi_xlsx.py。段 N4-2）。
//!
//! 見出し（headers）と本体（body。1 行ずつ、見出しと同じ数の文字）を受け取り、SQLite3・CSV・TXT・XLSX のファイルにする。
//! 書き出す前に、形式と拡張子の食い違い・列の数の上限を確かめ、書いたあとに件数・整合性・列数を確かめる（Python と同じ文で断る）。
//! ACCDB は Access（COM）を起動して書く（既定は Rust が `accdb.rs` で書く。DATARELAY_ACCDB=python の PC だけ Python が受け持つ）。
//! 値の読み方で Python と同じに決められない場合（Unicode の数字など）は `Unsure` で返し、呼ぶ側が Python へ回す。
use crate::{naming, pyish};
use chrono::{Datelike, NaiveDate, NaiveDateTime, Timelike};
use rusqlite::{params_from_iter, Connection};
use serde_json::{Map, Value};
use std::io::Write;
use std::path::Path;

/// 書き出しの失敗。
#[derive(Debug)]
pub enum ExportErr {
    /// Python と同じ文で断る失敗（実行の失敗として画面に出る）
    Fail(String),
    /// Python と同じ答えになるか分からない（Python へ回す）
    Unsure,
}

impl From<String> for ExportErr {
    fn from(s: String) -> Self {
        ExportErr::Fail(s)
    }
}

type R<T> = Result<T, ExportErr>;

fn fail<T>(s: impl Into<String>) -> R<T> {
    Err(ExportErr::Fail(s.into()))
}

// ---- 形式・列の上限 ----------------------------------------------------------------------------

pub(crate) fn label(fmt: &str) -> &'static str {
    match fmt {
        "sqlite3" => "SQLite3",
        "txt" => "TXT",
        "csv" => "CSV",
        "xlsx" => "EXCEL",
        "accdb" => "ACCESS",
        "parquet" => "Parquet",
        _ => "",
    }
}

/// このプロセスに入っている SQLite が、1 つの表に持てる列の数（sqlite_column_limit）。
fn sqlite_column_limit() -> i64 {
    Connection::open_in_memory().ok().and_then(|c| c.limit(rusqlite::limits::Limit::SQLITE_LIMIT_COLUMN).ok()).map_or(2000, i64::from)
}

/// その形式が受け取れる列の数。制限が無い形式は None（output_column_limit）。
pub(crate) fn column_limit(fmt: &str) -> Option<i64> {
    match fmt {
        "accdb" => Some(255),
        "xlsx" => Some(16384),
        "sqlite3" => Some(sqlite_column_limit()),
        _ => None,
    }
}

/// 列が多すぎて入らないなら、書き出す前に、数を添えて断る（check_output_columns）。
pub fn check_output_columns(fmt: &str, count: usize, where_: &str) -> Result<(), String> {
    let Some(limit) = column_limit(fmt) else { return Ok(()) };
    if count as i64 <= limit {
        return Ok(());
    }
    let place = if where_.is_empty() { "出力する列" } else { where_ };
    Err(format!(
        "{}は{}列までです（いまは{}列）。{place}を減らすか、列数に上限の無いCSV／TXTで出してください",
        label(fmt),
        group3(limit),
        group3(count as i64)
    ))
}

/// 3 桁ごとのカンマ（Python の `{:,}`）。
fn group3(n: i64) -> String {
    let s = n.abs().to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    if n < 0 {
        format!("-{out}")
    } else {
        out
    }
}

// ---- 列の型 ------------------------------------------------------------------------------------

/// normalize_column_type（text・integer・numeric・real・date・datetime。知らない物は text）。
pub fn column_type(v: Option<&Value>) -> &'static str {
    let t = match v {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(o) => pyish::py_str(o),
    };
    let t = pyish::strip(&t).to_lowercase();
    match t.as_str() {
        "str" | "string" | "char" | "text" => "text",
        "int" | "integer" => "integer",
        "number" | "float" | "decimal" | "double" | "num" | "numeric" => "numeric",
        "real" => "real",
        "date" => "date",
        "time" | "timestamp" | "datetime" => "datetime",
        _ => "text",
    }
}

/// job_column_types（列名 → 型。決めていない列は text）。型の指定が読めない形のときは Unsure。
pub fn column_types(job: &Map<String, Value>, headers: &[String]) -> R<Vec<&'static str>> {
    let raw = match job.get("_column_types").filter(|v| pyish::truthy(v)) {
        None => Map::new(),
        Some(Value::Object(m)) => m.clone(),
        Some(Value::String(s)) => match crate::config::py_json(s) {
            crate::config::Json::Ok(Value::Object(m)) => m,
            crate::config::Json::Unsure => return Err(ExportErr::Unsure),
            _ => Map::new(),
        },
        Some(_) => Map::new(),
    };
    Ok(headers.iter().map(|h| column_type(raw.get(h))).collect())
}

fn sqlite_type(t: &str) -> &'static str {
    match t {
        "integer" => "INTEGER",
        "numeric" | "real" => "REAL",
        _ => "TEXT",
    }
}

fn quote_ident(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\"\""))
}

// ---- CSV・TXT ----------------------------------------------------------------------------------

/// csv.writer（QUOTE_MINIMAL・行の終わりは \r\n）の 1 行。区切り・引用符・改行を含む物だけ引用符で囲む。
/// 項目が 1 つだけで空のときは、行が空に見えないよう "" と書く。
pub(crate) fn csv_row(fields: &[String], delim: char, out: &mut Vec<u8>) {
    if fields.len() == 1 && fields[0].is_empty() {
        out.extend_from_slice(b"\"\"\r\n");
        return;
    }
    for (i, f) in fields.iter().enumerate() {
        if i > 0 {
            let mut b = [0u8; 4];
            out.extend_from_slice(delim.encode_utf8(&mut b).as_bytes());
        }
        if f.chars().any(|c| c == delim || c == '"' || c == '\r' || c == '\n') {
            out.push(b'"');
            out.extend_from_slice(f.replace('"', "\"\"").as_bytes());
            out.push(b'"');
        } else {
            out.extend_from_slice(f.as_bytes());
        }
    }
    out.extend_from_slice(b"\r\n");
}

fn write_delimited(dst: &Path, delim: char, headers: &[String], body: &[Vec<String>]) -> R<()> {
    // utf-8-sig: 先頭に BOM
    let mut out: Vec<u8> = vec![0xEF, 0xBB, 0xBF];
    csv_row(headers, delim, &mut out);
    for row in body {
        csv_row(row, delim, &mut out);
    }
    std::fs::write(dst, out).map_err(|e| ExportErr::Fail(e.to_string()))
}

// ---- XLSX --------------------------------------------------------------------------------------

/// 列の名前（A・B・…・Z・AA）。
fn col_name(mut index: usize) -> String {
    let mut name = String::new();
    while index > 0 {
        let rem = (index - 1) % 26;
        index = (index - 1) / 26;
        name.insert(0, (b'A' + rem as u8) as char);
    }
    if name.is_empty() {
        "A".into()
    } else {
        name
    }
}

/// `_xlsx_xml_text`（制御文字を落とし、& < > を直す）。
fn xml_text(s: &str) -> String {
    s.chars()
        .filter(|&c| c == '\t' || c == '\n' || c == '\r' || (c as u32) >= 32)
        .collect::<String>()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Python の float(s) が読める字か（前後の空白は呼ぶ側で落とす）。Unicode の数字は Unsure。
pub(crate) fn py_float_ok(s: &str) -> R<bool> {
    if s.chars().any(|c| !c.is_ascii() && (c.is_numeric() || c.is_whitespace())) {
        return Err(ExportErr::Unsure);
    }
    let t = s.strip_prefix(['+', '-']).unwrap_or(s);
    let low = t.to_ascii_lowercase();
    if low == "inf" || low == "infinity" || low == "nan" {
        return Ok(true);
    }
    // 数字の間の _ を 1 つだけ許す（1_000）。先頭・末尾・小数点や指数の隣の _ は不可
    let digits = |p: &str| -> bool {
        !p.is_empty() && !p.starts_with('_') && !p.ends_with('_') && !p.contains("__") && p.bytes().all(|b| b.is_ascii_digit() || b == b'_')
    };
    let (mant, exp) = match low.split_once('e') {
        Some((m, e)) => (m.to_string(), Some(e.to_string())),
        None => (low.clone(), None),
    };
    let mant_ok = match mant.split_once('.') {
        Some((a, b)) => (a.is_empty() || digits(a)) && (b.is_empty() || digits(b)) && !(a.is_empty() && b.is_empty()),
        None => digits(&mant),
    };
    let exp_ok = match exp {
        None => true,
        Some(e) => digits(e.strip_prefix(['+', '-']).unwrap_or(&e)),
    };
    Ok(mant_ok && exp_ok)
}

const EPOCH: (i32, u32, u32) = (1899, 12, 30);

/// strptime('%Y-%m-%d %H:%M:%S' か '%Y-%m-%d') が読める形か。→ 日時。読めなければ None。Unicode の数字は Unsure。
pub(crate) fn parse_stamp(s: &str, with_time: bool) -> R<Option<NaiveDateTime>> {
    if s.chars().any(|c| !c.is_ascii() && c.is_numeric()) {
        return Err(ExportErr::Unsure);
    }
    let num = |t: &str, min_len: usize, max_len: usize| -> Option<u32> {
        (t.len() >= min_len && t.len() <= max_len && t.bytes().all(|b| b.is_ascii_digit())).then(|| t.parse().ok()).flatten()
    };
    let date_part = |d: &str| -> Option<NaiveDate> {
        let mut it = d.split('-');
        let (y, m, dd) = (it.next()?, it.next()?, it.next()?);
        if it.next().is_some() {
            return None;
        }
        NaiveDate::from_ymd_opt(num(y, 4, 4)? as i32, num(m, 1, 2)?, num(dd, 1, 2)?)
    };
    if with_time {
        let Some((d, t)) = s.split_once(' ') else { return Ok(None) };
        let mut it = t.split(':');
        let (h, mi, se) = (it.next(), it.next(), it.next());
        if it.next().is_some() {
            return Ok(None);
        }
        let (Some(h), Some(mi), Some(se)) = (h, mi, se) else { return Ok(None) };
        let (Some(date), Some(h), Some(mi), Some(se)) = (date_part(d), num(h, 1, 2), num(mi, 1, 2), num(se, 1, 2)) else { return Ok(None) };
        return Ok(date.and_hms_opt(h, mi, se));
    }
    Ok(date_part(s).and_then(|d| d.and_hms_opt(0, 0, 0)))
}

/// `_xlsx_serial`（ISO 文字列を Excel の日付の数へ。読めなければ None）。
fn xlsx_serial(value: &str, with_time: bool) -> R<Option<String>> {
    let s = pyish::strip(value);
    if s.is_empty() {
        return Ok(None);
    }
    let d = match parse_stamp(s, with_time)? {
        Some(d) => d,
        None => {
            // 日付だけなら、先頭の 10 文字で読み直す
            let head: String = s.chars().take(10).collect();
            match parse_stamp(&head, false)? {
                Some(d) => d,
                None => return Ok(None),
            }
        }
    };
    let epoch = NaiveDate::from_ymd_opt(EPOCH.0, EPOCH.1, EPOCH.2).unwrap_or_default();
    let n = (d.date() - epoch).num_days();
    if !with_time {
        return Ok(Some(n.to_string()));
    }
    let frac = (f64::from(d.hour()) * 3600.0 + f64::from(d.minute()) * 60.0 + f64::from(d.second())) / 86400.0;
    let text = format!("{:.10}", n as f64 + frac);
    let trimmed = text.trim_end_matches('0').trim_end_matches('.');
    Ok(Some(if trimmed.is_empty() { n.to_string() } else { trimmed.to_string() }))
}

/// `_xlsx_cell`（文字は inlineStr、数値と日付は本物の数値セル。空欄はセルごと書かない）。
fn xlsx_cell(reference: &str, value: &str, kind: &str) -> R<String> {
    let inline = |v: &str| format!("<c r=\"{reference}\" t=\"inlineStr\"><is><t>{}</t></is></c>", xml_text(v));
    if kind == "text" {
        return Ok(inline(value));
    }
    let s = pyish::strip(value);
    if s.is_empty() {
        return Ok(String::new());
    }
    if matches!(kind, "integer" | "numeric" | "real") {
        return Ok(if py_float_ok(s)? { format!("<c r=\"{reference}\"><v>{s}</v></c>") } else { inline(value) });
    }
    match xlsx_serial(s, kind == "datetime")? {
        None => Ok(inline(value)),
        Some(serial) => Ok(format!("<c r=\"{reference}\" s=\"{}\"><v>{serial}</v></c>", if kind == "datetime" { 2 } else { 1 })),
    }
}

const CONTENT_TYPES: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/><Override PartName="/docProps/core.xml" ContentType="application/vnd.openxmlformats-package.core-properties+xml"/><Override PartName="/docProps/app.xml" ContentType="application/vnd.openxmlformats-officedocument.extended-properties+xml"/></Types>"#;
const RELS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/><Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/extended-properties" Target="docProps/app.xml"/></Relationships>"#;
const WORKBOOK_RELS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>"#;
const APP_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/extended-properties" xmlns:vt="http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes"><Application>DataRelay</Application></Properties>"#;
const CORE_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:dcterms="http://purl.org/dc/terms/" xmlns:dcmitype="http://purl.org/dc/dcmitype/" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><dc:creator>DataRelay</dc:creator><cp:lastModifiedBy>DataRelay</cp:lastModifiedBy></cp:coreProperties>"#;

fn styles_xml(has_stamp: bool) -> String {
    let mut s = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">"#,
    );
    if has_stamp {
        s.push_str(r#"<numFmts count="2"><numFmt numFmtId="176" formatCode="yyyy/mm/dd"/><numFmt numFmtId="177" formatCode="yyyy/mm/dd hh:mm:ss"/></numFmts>"#);
    }
    s.push_str(r#"<fonts count="1"><font><sz val="11"/><name val="Yu Gothic"/></font></fonts><fills count="1"><fill><patternFill patternType="none"/></fill></fills><borders count="1"><border/></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs>"#);
    if has_stamp {
        s.push_str(r#"<cellXfs count="3"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="176" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/><xf numFmtId="177" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/></cellXfs>"#);
    } else {
        s.push_str(r#"<cellXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/></cellXfs>"#);
    }
    s.push_str("</styleSheet>");
    s
}

fn row_xml(row_index: usize, row: &[String], kinds: &[&str], head: bool) -> R<String> {
    let mut cells = String::new();
    for (c, v) in row.iter().enumerate() {
        let reference = format!("{}{}", col_name(c + 1), row_index);
        // 見出しは必ず文字。中身は列の型に従う
        let kind = if head { "text" } else { kinds.get(c).copied().unwrap_or("text") };
        cells.push_str(&xlsx_cell(&reference, v, kind)?);
    }
    Ok(format!("<row r=\"{row_index}\">{cells}</row>"))
}

/// XLSX を ZIP/XML として直接組み立てる（write_xlsx_direct）。→ 書いた本体の行数。
pub fn write_xlsx_direct(dst: &Path, sheet_name: &str, headers: &[String], body: &[Vec<String>], kinds: &[&str]) -> R<usize> {
    let sheet: String = if sheet_name.is_empty() { "Page1".into() } else { sheet_name.chars().take(31).collect() };
    let has_stamp = kinds.iter().any(|k| matches!(*k, "date" | "datetime"));
    let file = std::fs::File::create(dst).map_err(|e| ExportErr::Fail(e.to_string()))?;
    let mut z = zip::ZipWriter::new(file);
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).compression_level(Some(6));
    let io = |e: std::io::Error| ExportErr::Fail(e.to_string());
    let zerr = |e: zip::result::ZipError| ExportErr::Fail(e.to_string());
    let mut put = |name: &str, data: &[u8]| -> R<()> {
        z.start_file(name, opts).map_err(zerr)?;
        z.write_all(data).map_err(io)
    };
    put("[Content_Types].xml", CONTENT_TYPES.as_bytes())?;
    put("_rels/.rels", RELS.as_bytes())?;
    put("xl/_rels/workbook.xml.rels", WORKBOOK_RELS.as_bytes())?;
    let safe = sheet.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
    put(
        "xl/workbook.xml",
        format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="{safe}" sheetId="1" r:id="rId1"/></sheets></workbook>"#).as_bytes(),
    )?;
    put("xl/styles.xml", styles_xml(has_stamp).as_bytes())?;
    put("docProps/app.xml", APP_XML.as_bytes())?;
    put("docProps/core.xml", CORE_XML.as_bytes())?;
    let mut sheet_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><dimension ref="A1:{}{}"/><sheetData>"#,
        col_name(headers.len()),
        body.len() + 1
    );
    sheet_xml.push_str(&row_xml(1, headers, kinds, true)?);
    for (r, row) in body.iter().enumerate() {
        sheet_xml.push_str(&row_xml(r + 2, row, kinds, false)?);
    }
    sheet_xml.push_str("</sheetData></worksheet>");
    put("xl/worksheets/sheet1.xml", sheet_xml.as_bytes())?;
    z.finish().map_err(zerr)?;
    Ok(body.len())
}

/// 見出し行（1 行目）の列数（_header_columns）。
fn header_columns(sheet: &str) -> usize {
    let Some(end) = sheet.find("</row>") else { return 0 };
    let head = &sheet[..end + 6];
    let Some(start) = head.find("<row r=\"1\"") else { return 0 };
    let inner = &head[start..];
    inner.matches("<c ").count() + inner.matches("<c>").count()
}

/// XLSX の ZIP 構造と見出しの列数を確かめる（verify_xlsx_direct）。
pub fn verify_xlsx_direct(dst: &Path, expected_columns: usize) -> R<()> {
    let file = std::fs::File::open(dst).map_err(|e| ExportErr::Fail(e.to_string()))?;
    let mut z = zip::ZipArchive::new(file).map_err(|e| ExportErr::Fail(e.to_string()))?;
    let names: Vec<String> = z.file_names().map(String::from).collect();
    let missing: Vec<&str> = ["[Content_Types].xml", "xl/workbook.xml", "xl/worksheets/sheet1.xml"]
        .into_iter()
        .filter(|n| !names.iter().any(|x| x == n))
        .collect();
    if !missing.is_empty() {
        let list = missing.iter().map(|m| format!("'{m}'")).collect::<Vec<_>>().join(", ");
        return fail(format!("XLSX ZIP構造検査失敗 bad=None missing=[{list}]"));
    }
    let mut sheet = String::new();
    {
        use std::io::Read;
        let mut f = z.by_name("xl/worksheets/sheet1.xml").map_err(|e| ExportErr::Fail(e.to_string()))?;
        f.read_to_string(&mut sheet).map_err(|e| ExportErr::Fail(e.to_string()))?;
    }
    let actual = header_columns(&sheet);
    if actual != expected_columns {
        return fail(format!("XLSX列数検査失敗 expected={expected_columns} actual={actual}"));
    }
    Ok(())
}

// ---- SQLite3 -----------------------------------------------------------------------------------

fn write_sqlite(
    dst: &Path,
    job: &Map<String, Value>,
    headers: &[String],
    body: &[Vec<String>],
    kinds: &[&str],
    now: NaiveDateTime,
) -> R<()> {
    let sql = |e: rusqlite::Error| {
        ExportErr::Fail(match &e {
            rusqlite::Error::SqliteFailure(_, Some(m)) => m.clone(),
            other => other.to_string(),
        })
    };
    let index_columns: Vec<String> = match job.get("index_columns").filter(|v| pyish::truthy(v)) {
        None => Vec::new(),
        Some(Value::Array(a)) => a.iter().map(pyish::py_str).collect(),
        // 字の並びは 1 字ずつ、辞書は鍵を回す（Python の for x in ...）
        Some(Value::String(t)) => t.chars().map(String::from).collect(),
        Some(Value::Object(m)) => m.keys().cloned().collect(),
        Some(_) => return Err(ExportErr::Unsure),
    };
    // Python と同じ順序で進める。表を作る文は即時に確定し、行の挿入からあとは確定の前に失敗すると巻き戻る
    // （失敗したときに残るファイルの形まで同じにする）
    let c = Connection::open(dst).map_err(sql)?;
    c.execute_batch("PRAGMA synchronous=FULL").map_err(sql)?;
    let table = match job.get("table") {
        Some(v) => pyish::py_str(v),
        None => return fail("'table'"),
    };
    let cols: Vec<String> = headers.iter().zip(kinds).map(|(h, k)| format!("{} {}", quote_ident(h), sqlite_type(k))).collect();
    c.execute_batch(&format!("CREATE TABLE {} ({})", quote_ident(&table), cols.join(", "))).map_err(sql)?;
    // 型を決めた列の空欄は、空文字ではなく未入力（NULL）で入れる
    let typed: Vec<bool> = kinds.iter().map(|k| *k != "text").collect();
    let mut in_tx = false;
    if !body.is_empty() {
        c.execute_batch("BEGIN").map_err(sql)?;
        in_tx = true;
        let marks = vec!["?"; headers.len()].join(",");
        let mut st = c.prepare(&format!("INSERT INTO {} VALUES ({marks})", quote_ident(&table))).map_err(sql)?;
        for row in body {
            st.execute(params_from_iter(row.iter().enumerate().map(|(i, v)| {
                if typed.get(i) == Some(&true) && v.is_empty() {
                    None
                } else {
                    Some(v.as_str())
                }
            })))
            .map_err(sql)?;
        }
    }
    // 読み手は絞り込んで読む。索引は対象ごとに指定してもらう（4 つまで）
    let want: Vec<&String> = index_columns.iter().filter(|x| headers.contains(x)).collect();
    for (n, col) in want.iter().take(4).enumerate() {
        c.execute_batch(&format!(
            "CREATE INDEX {} ON {} ({})",
            quote_ident(&format!("idx_{}", n + 1)),
            quote_ident(&table),
            quote_ident(col)
        ))
        .map_err(sql)?;
    }
    c.execute_batch("CREATE TABLE _更新情報 (項目 TEXT PRIMARY KEY, 値 TEXT)").map_err(sql)?;
    let rne = match job.get("rne") {
        Some(Value::String(s)) => s.clone(),
        Some(_) => return Err(ExportErr::Unsure),
        None => return fail("'rne'"),
    };
    let mut info: Vec<(&str, String)> =
        vec![("作成日時", now.format("%Y-%m-%dT%H:%M:%S").to_string()), ("RNE", rne), ("件数", body.len().to_string())];
    if !want.is_empty() {
        info.push(("索引", want.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(" / ")));
    }
    if !in_tx {
        c.execute_batch("BEGIN").map_err(sql)?;
    }
    for (k, v) in &info {
        c.execute("INSERT INTO _更新情報 VALUES (?,?)", [*k, v.as_str()]).map_err(sql)?;
    }
    c.execute_batch("COMMIT").map_err(sql)?;
    let ck: String = c.query_row("PRAGMA integrity_check", [], |r| r.get(0)).map_err(sql)?;
    let ct: i64 = c.query_row(&format!("SELECT COUNT(*) FROM {}", quote_ident(&table)), [], |r| r.get(0)).map_err(sql)?;
    if ck != "ok" || ct != body.len() as i64 {
        return fail("SQLite整合性検査に失敗");
    }
    Ok(())
}

// ---- 入り口 ------------------------------------------------------------------------------------

/// 出力形式の確認（validate_output_contract）。設定の形式・ファイル名・実効の形式が食い違えば断る。→ 実効の形式
pub fn validate_output_contract(job: &Map<String, Value>) -> R<&'static str> {
    let configured = pyish::strip(&pyish::text_or_empty(job.get("output_format"))).to_lowercase();
    let filename = pyish::text_or_empty(job.get("output_file"));
    let effective = naming::normalize_output_format(Some(&Value::String(configured.clone())), Some(&Value::String(filename.clone())));
    let expected = naming::output_extension(effective);
    let actual = crate::paths::py_suffix(&filename).to_lowercase();
    if configured == effective && actual == expected {
        return Ok(effective);
    }
    fail(format!("出力形式不一致: 設定={configured}, 実効={effective}, ファイル={filename}, 期待拡張子={expected}"))
}

/// 中間データを、指定の形式へ書き出す（export_data の data を渡す経路）。→ (行数, 列数)
pub fn export_data(
    dst: &Path,
    job: &Map<String, Value>,
    headers: &[String],
    body: &[Vec<String>],
    now: NaiveDateTime,
) -> R<(usize, usize)> {
    let fmt = validate_output_contract(job)?;
    check_output_columns(fmt, headers.len(), "読み取る列")?;
    let kinds = column_types(job, headers)?;
    let _ = std::fs::remove_file(dst);
    match fmt {
        "sqlite3" => write_sqlite(dst, job, headers, body, &kinds, now)?,
        "csv" => write_delimited(dst, ',', headers, body)?,
        "txt" => write_delimited(dst, '\t', headers, body)?,
        "xlsx" => {
            let sheet = pyish::text_or_empty(job.get("sheet"));
            let sheet = if pyish::truthy(job.get("sheet").unwrap_or(&Value::Null)) { sheet } else { "Page1".to_string() };
            let r = (|| -> R<()> {
                let rows = write_xlsx_direct(dst, &sheet, headers, body, &kinds)?;
                if rows != body.len() {
                    return fail(format!("XLSX書込み件数不一致 expected={} actual={rows}", body.len()));
                }
                verify_xlsx_direct(dst, headers.len())
            })();
            if let Err(e) = r {
                let _ = std::fs::remove_file(dst);
                return match e {
                    ExportErr::Fail(m) => fail(format!("EXCEL(xlsx)出力失敗: {m}")),
                    other => Err(other),
                };
            }
        }
        // Parquet は Rust だけが書く（Python は pyarrow を持たない）。書いたあと開き直して件数と列数を確かめ、壊れた物は残さない
        "parquet" => {
            let rne = match job.get("rne") {
                Some(Value::String(s)) => s.clone(),
                _ => String::new(),
            };
            let r = crate::parquetout::write_parquet(dst, &rne, &now.format("%Y-%m-%dT%H:%M:%S").to_string(), headers, body, &kinds)
                .and_then(|_| crate::parquetout::verify_parquet(dst, body.len(), headers.len()));
            if let Err(e) = r {
                let _ = std::fs::remove_file(dst);
                return Err(e);
            }
        }
        // ACCESS は COM（ADODB）で書く。既定は Rust が書く（DATARELAY_ACCDB=python の PC だけ Python へ回す）
        "accdb" if crate::accdb::rust_enabled() => {
            let template = match job.get("_accdb_template") {
                Some(Value::String(t)) if !t.is_empty() => t.clone(),
                _ => return Err(ExportErr::Unsure),
            };
            let table = pyish::text_or_empty(job.get("table"));
            crate::accdb::write(dst, Path::new(&template), &table, headers, body, &kinds).map_err(ExportErr::Fail)?;
        }
        _ => return Err(ExportErr::Unsure),
    }
    if !std::fs::metadata(dst).map(|m| m.len() > 0).unwrap_or(false) {
        return fail("出力ファイルの作成に失敗しました");
    }
    let _ = now.year();
    Ok((body.len(), headers.len()))
}
