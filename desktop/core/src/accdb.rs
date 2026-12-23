//! ACCESS（.accdb）出力の下準備と、出力の使える・使えないの答え（GET /api/output-capabilities）。
//!
//! ACCESS へ書く作業は、いまは Python の中身が pywin32 の COM で行う（app.py の export_data の accdb の枝）。Python を外すときに出力をなくさないよう、
//! Rust へ移す準備として次の 2 つを、COM から切り離して作る。
//!   ・書き出す中身の決まり（列の型の対応・テーブルを作る DDL・取り込み定義 schema.ini の 1 行）。純粋な関数なので Linux で Python と突き合わせて試験できる。
//!   ・COM の薄い層（`com_probe`。ADODB.Connection を起こせるか）。Windows だけで動く。Linux では「使えません」と答える。
//!
//! 書く本体（`write`）は、既定で使う（2.197.0〜）。環境変数 `DATARELAY_ACCDB=python` と書いた PC だけ、これまでどおり Python が書く（逃げ道）。
//! 道は 2 つ。
//!   ・DAO の道（既定。Python が実機で動かしていた道と同じ呼び方）: `Access.Application` を起こし、`Visible=False`・`AutomationSecurity=3`・`OpenCurrentDatabase`・
//!     `CurrentDb().Execute`（DROP・CREATE）・`DoCmd.TransferText(0, Null, 表, bulk.csv, True)`・`OpenRecordset("SELECT COUNT(*) …")` で件数を数え、
//!     `Close`・`CloseCurrentDatabase`・`Quit(2)` で終える。
//!   ・ADO の道（退避）: ADODB（ACE の OLEDB。16.0 → 12.0）で開き、`INSERT INTO … SELECT * FROM [Text;…].[bulk#csv]` で一括で取り込む（2.197.0 で入れたが実機の実績が無い）。
//!     DAO の道が失敗したとき（Access 本体・ランタイムが無い、件数が合わない、など）だけ、自動でこちらへ後退する。後退した理由は app.log（ACCDB_DAO_FAILED・ACCDB_FALLBACK）と、両方失敗したときのエラー文に出す。
//!     `DATARELAY_ACCDB=ado` と書いた PC は、最初から ADO の道だけを使う（利用者向けの逃げ道）。
//! どちらの道でも、空のテンプレートを複製し、取り込み用の bulk.csv と schema.ini を cp932 で書き（Python と同じ中身。純粋な関数なので Linux で突き合わせる）、型・DDL・SQL は共通の部品で作る。
//! 流れと COM の呼び方の形（名前・flags・引数・VT 型）は `#[cfg(windows)]` の外に出してあり、本物の COM は `Dao`・`Ado` という薄い口の裏にだけある。試験は偽の口で、Linux でも呼ぶ順・引数・後始末を固定の期待値と比べる。
//! 取り込みで件数が合わなければ、ファイルを消して失敗として返す。Python へ戻すかは、呼ぶ側が決める。

use crate::config::{self, Pass};
use crate::http::{Ask, Reply};
use crate::routes::Core;
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

type R<T> = Result<T, Pass>;

/// navi_output.accdb_column_type（DDL で使う型。日付時刻は DATETIME、整数は LONG〈-21 億〜21 億〉）。
pub fn column_type(t: Option<&Value>) -> &'static str {
    match config::normalize_column_type(t) {
        "integer" => "LONG",
        "numeric" | "real" => "DOUBLE",
        "date" | "datetime" => "DATETIME",
        _ => "LONGTEXT",
    }
}

/// navi_output.accdb_schema_type（schema.ini〈TransferText の取込定義〉で使う型名。DDL とは綴りが違う）。
pub fn schema_type(t: Option<&Value>) -> &'static str {
    match config::normalize_column_type(t) {
        "integer" => "Long",
        "numeric" | "real" => "Double",
        "date" | "datetime" => "DateTime",
        _ => "LongChar",
    }
}

/// 名前を [ ] で括るときの書き方（] は ]] にする）。
fn bracket(name: &str) -> String {
    format!("[{}]", name.replace(']', "]]"))
}

/// テーブルを作る DDL（app.py の `CREATE TABLE [表] ([列] 型, ...)`）。types は列の名前ごとの型（無い列は文字）。
pub fn create_table_sql(table: &str, headers: &[String], types: &Map<String, Value>) -> String {
    let cols: Vec<String> = headers.iter().map(|h| format!("{} {}", bracket(h), column_type(types.get(h)))).collect();
    format!("CREATE TABLE {} ({})", bracket(table), cols.join(", "))
}

/// schema.ini の列の 1 行（`Col<番号>="見出し" 型`。番号は 1 から。見出しの " は "" にする）。
pub fn schema_line(index: usize, header: &str, t: Option<&Value>) -> String {
    format!("Col{}=\"{}\" {}", index, header.replace('"', "\"\""), schema_type(t))
}

/// Rust で ACCESS を書くか。既定は Rust（2.197.0〜）。環境変数 `DATARELAY_ACCDB=python`（大小・前後の空白は問わない）と書いた PC だけ Python。
pub fn rust_enabled() -> bool {
    !std::env::var("DATARELAY_ACCDB").is_ok_and(|v| v.trim().eq_ignore_ascii_case("python"))
}

/// 列の型の呼び名（正規化済みの text・integer・…）から、DDL の型。
fn ddl_type(kind: &str) -> &'static str {
    column_type(Some(&Value::String(kind.to_string())))
}

/// 取り込み用の表の名前（bulk.csv の置き場の中の 1 つ）。
const BULK_FILE: &str = "bulk.csv";

/// テーブルを作る DDL（列の型は、位置ごとの正規化済みの呼び名）。app.py の `CREATE TABLE [表] ([列] 型, ...)`。
pub fn create_table_sql_by_kind(table: &str, headers: &[String], kinds: &[&str]) -> String {
    let cols: Vec<String> = headers.iter().zip(kinds).map(|(h, k)| format!("{} {}", bracket(h), ddl_type(k))).collect();
    format!("CREATE TABLE {} ({})", bracket(table), cols.join(", "))
}

/// bulk.csv（cp932・csv.writer の QUOTE_MINIMAL・行の終わりは \r\n・BOM なし）。cp932 で書けない字があれば断る（Python の errors='strict'）。
pub fn bulk_csv(headers: &[String], body: &[Vec<String>]) -> Result<Vec<u8>, String> {
    let mut utf8: Vec<u8> = Vec::new();
    crate::export::csv_row(headers, ',', &mut utf8);
    for row in body {
        crate::export::csv_row(row, ',', &mut utf8);
    }
    let text = String::from_utf8(utf8).map_err(|e| e.to_string())?;
    crate::navi::cp932_encode(&text)
}

/// schema.ini（cp932）。型は、これから作る表の型と必ず同じにする（文字のままだと取り込みで型の変換に失敗する）。
pub fn schema_ini(headers: &[String], kinds: &[&str]) -> Result<Vec<u8>, String> {
    let mut lines: Vec<String> =
        ["[bulk.csv]", "Format=CSVDelimited", "ColNameHeader=True", "CharacterSet=932", "MaxScanRows=0"].map(String::from).to_vec();
    if kinds.iter().any(|k| matches!(*k, "date" | "datetime")) {
        lines.push("DateTimeFormat=yyyy-mm-dd hh:nn:ss".into());
    }
    for (i, (h, k)) in headers.iter().zip(kinds).enumerate() {
        lines.push(schema_line(i + 1, h, Some(&Value::String((*k).to_string()))));
    }
    crate::navi::cp932_encode(&(lines.join("\r\n") + "\r\n"))
}

/// 一括で取り込む SQL。bulk.csv は、置き場（dir）の schema.ini の定義で読まれる。ファイル名の . は # と書く（ACE の決まり）。
pub fn insert_select_sql(table: &str, dir: &str) -> String {
    format!(
        "INSERT INTO {} SELECT * FROM [Text;DATABASE={};HDR=Yes].[{}]",
        bracket(table),
        dir.replace(']', "]]"),
        BULK_FILE.replace('.', "#")
    )
}

/// 件数を数える SQL。
pub fn count_sql(table: &str) -> String {
    format!("SELECT COUNT(*) AS C FROM {}", bracket(table))
}

/// 取り込み用の置き場（出力ファイルのそばの `<名前>_bulk`。Python と同じ）。
pub fn bulk_dir_of(dst: &Path) -> PathBuf {
    let stem = dst.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    dst.with_file_name(format!("{stem}_bulk"))
}

/// テンプレートの確認（Python の同じ 3 つの断りと同じ文）。
pub fn check_template(template: &Path) -> Result<(), String> {
    let meta = std::fs::metadata(template);
    if !meta.as_ref().map(|m| m.is_file()).unwrap_or(false) {
        return Err(format!("ACCDB空テンプレートがありません: {}", template.display()));
    }
    let ext_ok = template.extension().is_some_and(|e| e.to_string_lossy().eq_ignore_ascii_case("accdb"));
    if !ext_ok {
        return Err(format!("ACCDBテンプレートの拡張子が不正です: {}", template.display()));
    }
    if meta.map(|m| m.len()).unwrap_or(0) == 0 {
        return Err(format!("ACCDBテンプレートが空ファイルです: {}", template.display()));
    }
    Ok(())
}

/// COM に入る前の段の経過を app.log へ（Windows だけ。そのほかでは何もしない）。
#[cfg(windows)]
fn note(line: String) {
    crate::applog::write(&crate::paths::local_root(), "INFO", &line);
}

#[cfg(not(windows))]
fn note(_: String) {}

/// ACCESS（.accdb）を書く。→ 書いた行数。失敗したときは出力ファイルを消す。
/// headers・body・kinds は中間データから（export_data と同じ物）。table は対象の「表の名前」（空なら「仕掛」）。
pub fn write(dst: &Path, template: &Path, table: &str, headers: &[String], body: &[Vec<String>], kinds: &[&str]) -> Result<usize, String> {
    check_template(template)?;
    let table = if table.is_empty() { "仕掛" } else { table };
    let bulk_dir = bulk_dir_of(dst);
    let r = (|| -> Result<usize, String> {
        let t = Instant::now();
        std::fs::copy(template, dst).map_err(|e| e.to_string())?;
        note(format!("ACCDB_STEP name=template_copy ms={} template={}", t.elapsed().as_millis(), template.display()));
        let (a, b) =
            (std::fs::metadata(template).map_err(|e| e.to_string())?.len(), std::fs::metadata(dst).map_err(|e| e.to_string())?.len());
        if a != b {
            return Err("ACCDBテンプレートのコピー検証に失敗しました".into());
        }
        let t = Instant::now();
        let _ = std::fs::remove_dir_all(&bulk_dir);
        std::fs::create_dir_all(&bulk_dir).map_err(|e| e.to_string())?;
        std::fs::write(bulk_dir.join(BULK_FILE), bulk_csv(headers, body)?).map_err(|e| e.to_string())?;
        std::fs::write(bulk_dir.join("schema.ini"), schema_ini(headers, kinds)?).map_err(|e| e.to_string())?;
        note(format!(
            "ACCDB_STEP name=bulk_prep ms={} rows={} columns={} bytes={}",
            t.elapsed().as_millis(),
            body.len(),
            headers.len(),
            std::fs::metadata(bulk_dir.join(BULK_FILE)).map(|m| m.len()).unwrap_or(0)
        ));
        let steps = Steps {
            dst: dst.to_string_lossy().into_owned(),
            drop: format!("DROP TABLE {}", bracket(table)),
            create: create_table_sql_by_kind(table, headers, kinds),
            insert: insert_select_sql(table, &bulk_dir.to_string_lossy()),
            count: count_sql(table),
            columns: headers.len(),
            table_raw: table.to_string(),
            bulk_csv: bulk_dir.join(BULK_FILE).to_string_lossy().into_owned(),
            expected: body.len(),
            progress: Progress::new(),
        };
        // 実機でしか確かめられない型の食い違いを後から読めるよう、列の型・値の種類・合わない値の数を残す（値そのものは残さない）
        note(ddl_line(kinds));
        for l in sample_lines(body) {
            note(l);
        }
        for l in misfit_lines(kinds, body) {
            note(l);
        }
        let dates = date_only_cells(kinds, body);
        if dates > 0 {
            note(format!("ACCDB_TYPE_RISK date_only_cells={dates} schema_datetime_format=yyyy-mm-dd_hh:nn:ss"));
        }
        let actual = run_com(&steps)?;
        if actual != body.len() as i64 {
            return Err(format!("ACCDB件数検査に失敗 expected={} actual={actual}", body.len()));
        }
        Ok(body.len())
    })();
    let _ = std::fs::remove_dir_all(&bulk_dir);
    match r {
        Ok(n) if std::fs::metadata(dst).map(|m| m.len() > 0).unwrap_or(false) => Ok(n),
        Ok(_) => {
            let _ = std::fs::remove_file(dst);
            Err("出力ファイルの作成に失敗しました".into())
        }
        Err(e) => {
            let _ = std::fs::remove_file(dst);
            Err(format!("ACCESS(accdb)出力に失敗しました: {e}"))
        }
    }
}

/// ADO で順に流す物（組み立ては純粋な関数でできている）。
#[cfg_attr(not(windows), allow(dead_code))]
struct Steps {
    dst: String,
    drop: String,
    create: String,
    insert: String,
    count: String,
    /// 列の数（診断に出す。SQL 全文は出さない）。
    columns: usize,
    /// 表の名前（TransferText へ渡す。] を ]] にしない元の名前。Python の table_raw）。
    table_raw: String,
    /// 取り込む bulk.csv の道（TransferText へ渡す）。
    bulk_csv: String,
    /// 入れるはずの行数（DAO の道は、合わなければ ADO へ後退する。Python と同じ）。
    expected: usize,
    /// いまどの段か（見張りが読む。止まったとき、どの段で止まったかを言うため）。
    progress: Arc<Progress>,
}

/// 接続の文字列（ACE の新しい順）。
#[cfg_attr(not(windows), allow(dead_code))]
fn providers() -> [&'static str; 2] {
    ["Microsoft.ACE.OLEDB.16.0", "Microsoft.ACE.OLEDB.12.0"]
}

#[cfg_attr(not(windows), allow(dead_code))]
fn connection_string(provider: &str, dst: &str) -> String {
    format!("Provider={provider};Data Source={dst};Persist Security Info=False;")
}

// ---- COM の呼び方の形（Windows の外でも組み立てて試験できる。実際に呼ぶのは com 層だけ） ----

/// IDispatch::Invoke の flags。DISPATCH_METHOD（1）| DISPATCH_PROPERTYGET（2）。win32com の Dispatch が既定で使うのと同じ。
#[cfg_attr(not(windows), allow(dead_code))]
const FLAGS_METHOD_OR_GET: u16 = 1 | 2;

/// IDispatch::Invoke の flags。DISPATCH_PROPERTYPUT（4）。プロパティの設定（Python の `obj.Visible = False`）。名前付き引数 DISPID_PROPERTYPUT（-3）を 1 つ付けて呼ぶ。
#[cfg_attr(not(windows), allow(dead_code))]
const FLAGS_PROPERTY_PUT: u16 = 4;

/// 引数の種類（BSTR の文字・32 ビット整数・VT_BOOL・VT_NULL）。Python の str・int・bool・None と同じ型で渡す（pywin32 は None を VT_NULL にする）。
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Debug, Clone, PartialEq)]
enum Arg {
    Text(String),
    Int(i32),
    Bool(bool),
    Null,
}

/// 1 回の IDispatch の呼び出し（名前・flags・引数を、先頭から読む順で）。
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Debug, Clone, PartialEq)]
struct Call {
    name: &'static str,
    flags: u16,
    args: Vec<Arg>,
}

#[cfg_attr(not(windows), allow(dead_code))]
fn call(name: &'static str, args: Vec<Arg>) -> Call {
    Call { name, flags: FLAGS_METHOD_OR_GET, args }
}

/// プロパティの設定（`obj.名前 = 値`）。flags は DISPATCH_PROPERTYPUT。
#[cfg_attr(not(windows), allow(dead_code))]
fn put_call(name: &'static str, value: Arg) -> Call {
    Call { name, flags: FLAGS_PROPERTY_PUT, args: vec![value] }
}

/// ADODB.Connection.Open(ConnectionString)。残りの引数（UserID・Password・Options）は渡さない。
#[cfg_attr(not(windows), allow(dead_code))]
fn open_call(connection_string: &str) -> Call {
    call("Open", vec![Arg::Text(connection_string.to_string())])
}

/// ADODB.Connection.Execute(CommandText)。シグネチャは Execute(CommandText, [out] RecordsAffected, Options)。後ろの 2 つは渡さない（Python の win32com と同じ）。
#[cfg_attr(not(windows), allow(dead_code))]
fn execute_call(sql: &str) -> Call {
    call("Execute", vec![Arg::Text(sql.to_string())])
}

/// 戻りの Recordset から件数を読む道（rs.Fields.Item(0).Value）。
#[cfg_attr(not(windows), allow(dead_code))]
fn count_read_chain() -> [Call; 3] {
    [call("Fields", vec![]), call("Item", vec![Arg::Int(0)]), call("Value", vec![])]
}

// ---- DAO の道（Python の app.py の accdb の枝と同じ呼び方。Access.Application を起こす） ----

/// 呼び出しの先（COM の物の置き場。本物の物は `Dao` の裏にだけある）。
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq)]
enum Node {
    /// Access.Application
    App,
    /// access_app.CurrentDb()（DAO.Database）
    Db,
    /// access_app.DoCmd
    DoCmd,
    /// current_db.OpenRecordset(...)（DAO.Recordset）
    Rs,
    /// dao_rs.Fields(0)（DAO.Field）
    Field,
}

/// msoAutomationSecurityForceDisable。自動操作で起こした Access に、仕込まれた AutoExec・VBA を動かさせない（Python の AutomationSecurity=3。2.5.3）。
#[cfg_attr(not(windows), allow(dead_code))]
const AUTOMATION_SECURITY_FORCE_DISABLE: i32 = 3;
/// acQuitSaveNone。保存の確認を出さずに終わる（Python の Quit(2)）。
#[cfg_attr(not(windows), allow(dead_code))]
const AC_QUIT_SAVE_NONE: i32 = 2;
/// acImportDelim。区切り文字の文字ファイルを取り込む（Python の TransferText(0, …)）。
#[cfg_attr(not(windows), allow(dead_code))]
const AC_IMPORT_DELIM: i32 = 0;

#[cfg_attr(not(windows), allow(dead_code))]
fn dao_visible_call() -> Call {
    put_call("Visible", Arg::Bool(false))
}

#[cfg_attr(not(windows), allow(dead_code))]
fn dao_security_call() -> Call {
    put_call("AutomationSecurity", Arg::Int(AUTOMATION_SECURITY_FORCE_DISABLE))
}

#[cfg_attr(not(windows), allow(dead_code))]
fn dao_open_database_call(path: &str) -> Call {
    call("OpenCurrentDatabase", vec![Arg::Text(path.to_string())])
}

#[cfg_attr(not(windows), allow(dead_code))]
fn dao_current_db_call() -> Call {
    call("CurrentDb", vec![])
}

/// DoCmd（プロパティの取得。戻りの物から TransferText を呼ぶ）。
#[cfg_attr(not(windows), allow(dead_code))]
fn dao_docmd_call() -> Call {
    call("DoCmd", vec![])
}

/// DoCmd.TransferText(TransferType=0, SpecificationName=None, TableName, FileName, HasFieldNames=True)。Python は table_raw（] を ]] にしない名前）を渡す。
#[cfg_attr(not(windows), allow(dead_code))]
fn dao_transfer_call(table_raw: &str, csv: &str) -> Call {
    call(
        "TransferText",
        vec![Arg::Int(AC_IMPORT_DELIM), Arg::Null, Arg::Text(table_raw.to_string()), Arg::Text(csv.to_string()), Arg::Bool(true)],
    )
}

/// Database.OpenRecordset(SQL)。
#[cfg_attr(not(windows), allow(dead_code))]
fn dao_recordset_call(sql: &str) -> Call {
    call("OpenRecordset", vec![Arg::Text(sql.to_string())])
}

/// 戻りの Recordset から件数を読む道（Python の `dao_rs.Fields(0).Value`）。
#[cfg_attr(not(windows), allow(dead_code))]
fn dao_count_read_chain() -> [Call; 2] {
    [call("Fields", vec![Arg::Int(0)]), call("Value", vec![])]
}

#[cfg_attr(not(windows), allow(dead_code))]
fn dao_close_call() -> Call {
    call("Close", vec![])
}

#[cfg_attr(not(windows), allow(dead_code))]
fn dao_hwnd_call() -> Call {
    call("hWndAccessApp", vec![])
}

#[cfg_attr(not(windows), allow(dead_code))]
fn dao_close_database_call() -> Call {
    call("CloseCurrentDatabase", vec![])
}

/// Quit(acQuitSaveNone)。
#[cfg_attr(not(windows), allow(dead_code))]
fn dao_quit_call() -> Call {
    call("Quit", vec![Arg::Int(AC_QUIT_SAVE_NONE)])
}

/// DAO の道の失敗（どの段で・何が起きたか）。
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Debug, Clone, PartialEq)]
struct DaoFail {
    stage: &'static str,
    detail: String,
    /// 真なら、ADO へ後退せずに、`detail`（利用者向けの文）をそのまま失敗として返す（取り込みで型の変換エラーが出たとき。ADO で取り込み直しても、変換できない値が黙って空になるおそれがあるため）。
    terminal: bool,
}

#[cfg_attr(not(windows), allow(dead_code))]
fn dao_fail(stage: &'static str, e: &AdoError) -> DaoFail {
    DaoFail { stage, detail: e.detail(), terminal: false }
}

/// DAO の薄い口（試験では偽の物を差し込む。本物は com 層）。
#[cfg_attr(not(windows), allow(dead_code))]
trait Dao {
    /// Access.Application を新しく起こす（Python の DispatchEx）。
    fn start(&mut self) -> Result<(), AdoError>;
    /// `on` の物を 1 回呼ぶ。`into` があれば、戻りの物をそこへ置く（戻り値は None）。無ければ、戻りが数なら数を返す。
    fn invoke(&mut self, on: Node, c: &Call, into: Option<Node>) -> Result<Option<i64>, AdoError>;
    /// 置いてある物の参照を手放す（Python の `x = None`）。
    fn release(&mut self, n: Node);
    /// Quit のあとの Access.Application を、手放さずに持ち続ける（Python の defer_com_reference）。既定は手放す。
    fn defer(&mut self, n: Node) {
        self.release(n);
    }
    /// 窓の持ち主のプロセス番号（診断。分からなければ 0）。
    fn process_id(&mut self, _hwnd: i64) -> i64 {
        0
    }
}

/// DAO の道の本体（Python の app.py の accdb の枝と同じ順）。失敗しても、Access を終わらせ、参照を手放す。
/// 各段は `timed` で包む（`ACCDB_STEP` を app.log に残し、見張りに「いまの段」を知らせる）。呼び出しの順・引数は Python と同じまま。
#[cfg_attr(not(windows), allow(dead_code))]
fn run_dao(dao: &mut dyn Dao, s: &Steps, env: &Env, log: &mut dyn FnMut(String)) -> Result<i64, DaoFail> {
    timed(s, log, "start", || dao.start()).map_err(|e| dao_fail("start", &e))?;
    log(format!("ACCDB_DAO_START columns={} {}", s.columns, env.summary()));
    let r = dao_body(dao, s, log).and_then(|n| dao_finish(dao, s, log).map(|_| n));
    if r.is_err() && !s.progress.aborted() {
        // Python の except の枝（dao_rs.Close → Quit）。Quit は保存の確認で止まらないよう、引数を付ける
        let _ = timed(s, log, "abort_close", || dao.invoke(Node::Rs, &dao_close_call(), None));
        let _ = timed(s, log, "abort_quit", || dao.invoke(Node::App, &dao_quit_call(), None));
    }
    if let Ok(n) = &r {
        s.progress.succeed(*n);
    }
    let _ = timed(s, log, "release", || {
        for n in [Node::Field, Node::Rs, Node::DoCmd, Node::Db] {
            dao.release(n);
        }
        // 正常に終わったときの Access.Application は、Python と同じく手放さずに持ち続ける（Python の defer_com_reference。
        // 「COM の明示解放が正常経路で数秒止まる環境がある」ため）。失敗したときは手放す
        if r.is_ok() {
            dao.defer(Node::App);
        } else {
            dao.release(Node::App);
        }
        Ok(())
    });
    r
}

/// 設定 → 開く → 表を作る → TransferText → 件数。
#[cfg_attr(not(windows), allow(dead_code))]
fn dao_body(dao: &mut dyn Dao, s: &Steps, log: &mut dyn FnMut(String)) -> Result<i64, DaoFail> {
    // Python は Visible の失敗を許さない（失敗すると ADO へ後退する）。AutomationSecurity は失敗しても警告だけで続ける
    timed(s, log, "visible", || dao.invoke(Node::App, &dao_visible_call(), None)).map_err(|e| dao_fail("visible", &e))?;
    if let Err(e) = timed(s, log, "security", || dao.invoke(Node::App, &dao_security_call(), None)) {
        log(format!("ACCDB_DAO_AUTOMATION_SECURITY_UNSET {}", e.detail()));
    }
    timed(s, log, "open", || dao.invoke(Node::App, &dao_open_database_call(&s.dst), None)).map_err(|e| dao_fail("open", &e))?;
    timed(s, log, "current_db", || dao.invoke(Node::App, &dao_current_db_call(), Some(Node::Db)))
        .map_err(|e| dao_fail("current_db", &e))?;
    if let Err(e) = timed(s, log, "drop", || dao.invoke(Node::Db, &execute_call(&s.drop), None)) {
        // 表が無ければ失敗する。それは構わない
        log(format!("ACCDB_DAO_DROP_IGNORED {}", e.detail()));
    }
    timed(s, log, "create", || dao.invoke(Node::Db, &execute_call(&s.create), None)).map_err(|e| dao_fail("create", &e))?;
    timed(s, log, "docmd", || dao.invoke(Node::App, &dao_docmd_call(), Some(Node::DoCmd))).map_err(|e| dao_fail("docmd", &e))?;
    timed(s, log, "transfer", || dao.invoke(Node::DoCmd, &dao_transfer_call(&s.table_raw, &s.bulk_csv), None))
        .map_err(|e| dao_fail("transfer", &e))?;
    dao.release(Node::DoCmd);
    // 取り込みで変換できなかった行は、Access が「<CSV の名前>_インポートエラー」の表へ回す（TransferText 自体は成功を返す）。あれば成功にしない
    dao_import_errors(dao, s, log)?;
    let actual = timed(s, log, "count", || {
        dao.invoke(Node::Db, &dao_recordset_call(&s.count), Some(Node::Rs))?;
        let [fields, value] = dao_count_read_chain();
        dao.invoke(Node::Rs, &fields, Some(Node::Field))?;
        let actual = dao.invoke(Node::Field, &value, None)?;
        dao.invoke(Node::Rs, &dao_close_call(), None)?;
        Ok(actual)
    })
    .map_err(|e| dao_fail("count", &e))?;
    let actual = actual.ok_or_else(|| DaoFail { stage: "count", detail: "件数を数値に読めません".into(), terminal: false })?;
    dao.release(Node::Rs);
    dao.release(Node::Field);
    if actual != s.expected as i64 {
        return Err(DaoFail {
            stage: "count_mismatch",
            detail: format!("ACCDB件数検査に失敗 expected={} actual={actual}", s.expected),
            terminal: false,
        });
    }
    log(format!("ACCDB_DAO_PIPELINE rows={actual} columns={}", s.columns));
    Ok(actual)
}

/// 取り込みの型の変換エラーを入れる表の名前（TransferText が作る。`<取り込み元ファイル名の本体>_インポートエラー`。英語の Access は `_ImportErrors`）。
pub(crate) fn import_error_tables(csv: &str) -> [String; 2] {
    let file = csv.rsplit(['\\', '/']).next().unwrap_or(csv);
    let stem = file.rsplit_once('.').map(|(a, _)| a).unwrap_or(file);
    [format!("{stem}_インポートエラー"), format!("{stem}_ImportErrors")]
}

/// 利用者へ出す、取り込みで型の変換エラーがあった旨の文。
fn import_error_message(rows: i64, table: &str) -> String {
    format!(
        "ACCESS の取り込みで {rows} 行の型変換エラーがありました（列の型と値の食い違い。出力した accdb に「{table}」の表ができています）。\
         この出力は成功として扱いません。次にすること: 数値・日付の列に文字が入っていないか（読取マスタ・クエリで決めた列の型と、実際の値）を確かめて、\
         直すか列の型を「文字」にしてもう一度出力してください。直らないときは app.log の「ACCDB_」で始まる行（ACCDB_DDL・ACCDB_TYPE_MISFIT・ACCDB_IMPORT_ERRORS）を報告してください"
    )
}

/// 取り込み後に、変換エラーの表があるかを調べる。あれば、件数と先頭数行の行番号を app.log に残して、成功にせず失敗（後退しない）で返す。
/// 表が無いときの OpenRecordset の失敗は、あたりまえの答え（無い）として読む。
#[cfg_attr(not(windows), allow(dead_code))]
fn dao_import_errors(dao: &mut dyn Dao, s: &Steps, log: &mut dyn FnMut(String)) -> Result<(), DaoFail> {
    for name in import_error_tables(&s.bulk_csv) {
        let sql = count_sql(&name);
        let rows = timed(s, log, "import_check", || {
            dao.invoke(Node::Db, &dao_recordset_call(&sql), Some(Node::Rs))?;
            let [fields, value] = dao_count_read_chain();
            let got = (|| {
                dao.invoke(Node::Rs, &fields, Some(Node::Field))?;
                let n = dao.invoke(Node::Field, &value, None)?;
                dao.invoke(Node::Rs, &dao_close_call(), None)?;
                Ok(n)
            })();
            dao.release(Node::Field);
            dao.release(Node::Rs);
            got
        });
        let Ok(rows) = rows else {
            // 表が無い（または開けない）。Rs が残っていれば手放す
            dao.release(Node::Field);
            dao.release(Node::Rs);
            continue;
        };
        let rows = rows.unwrap_or(0);
        if rows <= 0 {
            continue;
        }
        log(format!("ACCDB_IMPORT_ERRORS table={name} rows={rows} expected={}", s.expected));
        // 先頭の数行の「行」（3 番目の列。数）。エラーの文・フィールドの名は文字なので読まない（個人情報・業務の名を出さない）
        let mut detail: Vec<String> = Vec::new();
        let _ = timed(s, log, "import_rows", || {
            dao.invoke(Node::Db, &dao_recordset_call(&format!("SELECT * FROM {}", bracket(&name))), Some(Node::Rs))?;
            for n in 1..=rows.min(IMPORT_ERROR_ROWS_LOGGED) {
                let mut seen: Vec<String> = Vec::new();
                for col in [1, 2] {
                    let got = (|| {
                        dao.invoke(Node::Rs, &call("Fields", vec![Arg::Int(col)]), Some(Node::Field))?;
                        dao.invoke(Node::Field, &call("Value", vec![]), None)
                    })();
                    dao.release(Node::Field);
                    seen.push(match got {
                        Ok(Some(v)) => format!("{v}"),
                        Ok(None) => "text".to_string(),
                        Err(_) => "unreadable".to_string(),
                    });
                }
                detail.push(format!("ACCDB_IMPORT_ERROR_ROW n={n} field_col={} row={}", seen[0], seen[1]));
                if dao.invoke(Node::Rs, &call("MoveNext", vec![]), None).is_err() {
                    break;
                }
            }
            let _ = dao.invoke(Node::Rs, &dao_close_call(), None);
            Ok(())
        });
        for l in detail {
            log(l);
        }
        dao.release(Node::Field);
        dao.release(Node::Rs);
        return Err(DaoFail { stage: "import_errors", detail: import_error_message(rows, &name), terminal: true });
    }
    Ok(())
}

/// 変換エラーの表の先頭から、app.log に残す行の数。
#[cfg_attr(not(windows), allow(dead_code))]
const IMPORT_ERROR_ROWS_LOGGED: i64 = 5;

// ---- 列の型と値の診断（値そのものは出さない。列の番号・型・値の種類と長さだけ） ----

/// 1 つの値の種類（個人情報を出さないため、値は書かず、種類と長さと文字の種類だけ）。
pub(crate) fn value_class(v: &str) -> String {
    if v.is_empty() {
        return "empty".into();
    }
    let digits = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
    let body = v.strip_prefix('-').unwrap_or(v);
    if digits(body) {
        return if body.len() > 1 && body.starts_with('0') {
            format!("digits0:len{}", v.chars().count())
        } else {
            format!("int:len{}", v.chars().count())
        };
    }
    if let Some((a, b)) = body.split_once('.') {
        if digits(a) && digits(b) {
            return format!("dec:len{}", v.chars().count());
        }
    }
    if is_stamp(v, false) {
        return "date".into();
    }
    if is_stamp(v, true) {
        return "datetime".into();
    }
    let mut flags = String::new();
    if v.is_ascii() {
        flags.push('a');
    }
    if v.chars().any(|c| !c.is_ascii() && (c as u32) <= 0xFFFF) {
        flags.push('w');
    }
    if v.chars().any(|c| (c as u32) > 0xFFFF) {
        flags.push('x');
    }
    if v.chars().any(|c| matches!(c, ',' | '"' | '\r' | '\n')) {
        flags.push('s');
    }
    if v.chars().any(|c| c.is_ascii_digit()) && !v.chars().any(|c| c.is_alphabetic()) {
        flags.push('n');
    }
    format!("text:len{}:{flags}", v.chars().count())
}

/// `yyyy-mm-dd`（time なし）または `yyyy-mm-dd hh:nn:ss`（time あり）の形か。
fn is_stamp(v: &str, with_time: bool) -> bool {
    let b = v.as_bytes();
    let want = if with_time { 19 } else { 10 };
    if b.len() != want {
        return false;
    }
    let pat = |i: usize, c: u8| b[i] == c;
    let dg = |r: std::ops::Range<usize>| b[r].iter().all(u8::is_ascii_digit);
    dg(0..4)
        && pat(4, b'-')
        && dg(5..7)
        && pat(7, b'-')
        && dg(8..10)
        && (!with_time || (pat(10, b' ') && dg(11..13) && pat(13, b':') && dg(14..16) && pat(16, b':') && dg(17..19)))
}

/// 値が、その列の型で Access に取り込めるか（取り込めない見込みの物だけ false。空は取り込める）。
/// Long は −2147483648〜2147483647 の整数だけ。Double は数の書き方。DateTime は schema.ini の書式（yyyy-mm-dd hh:nn:ss）に合う物。
pub(crate) fn fits(kind: &str, v: &str) -> bool {
    if v.is_empty() {
        return true;
    }
    match ddl_type(kind) {
        "LONG" => v.parse::<i64>().is_ok_and(|n| (-2_147_483_648..=2_147_483_647).contains(&n)) && !v.starts_with('+'),
        "DOUBLE" => {
            !v.is_empty()
                && v.parse::<f64>().is_ok_and(f64::is_finite)
                && v.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'-' | b'+' | b'.' | b'e' | b'E'))
        }
        "DATETIME" => is_stamp(v, true),
        _ => true,
    }
}

/// 列の型の一覧（`ACCDB_DDL` の行。業務の列名は出さず、列の番号と型だけ）。
pub(crate) fn ddl_line(kinds: &[&str]) -> String {
    let cols: Vec<String> = kinds.iter().enumerate().map(|(i, k)| format!("{}:{}", i + 1, ddl_type(k))).collect();
    format!("ACCDB_DDL columns={} types=[{}]", kinds.len(), cols.join(","))
}

/// 先頭の数行の値の種類の行（`ACCDB_SAMPLE`）。値は出さない。列は先頭 60 本まで。
pub(crate) fn sample_lines(body: &[Vec<String>]) -> Vec<String> {
    body.iter()
        .take(3)
        .enumerate()
        .map(|(r, row)| {
            let cells: Vec<String> = row.iter().take(60).enumerate().map(|(i, v)| format!("{}:{}", i + 1, value_class(v))).collect();
            format!("ACCDB_SAMPLE row={} cells=[{}]", r + 1, cells.join(","))
        })
        .collect()
}

/// 列の型に合わない値（取り込みで型の変換エラーになる見込みの値）の診断。列ごとに、数・最初の行・その値の種類。先頭 10 列まで。
pub(crate) fn misfit_lines(kinds: &[&str], body: &[Vec<String>]) -> Vec<String> {
    let mut out = Vec::new();
    for (i, k) in kinds.iter().enumerate() {
        let mut n = 0usize;
        let mut first: Option<(usize, String)> = None;
        for (r, row) in body.iter().enumerate() {
            if let Some(v) = row.get(i) {
                if !fits(k, v) {
                    n += 1;
                    if first.is_none() {
                        first = Some((r + 1, value_class(v)));
                    }
                }
            }
        }
        if let Some((r, class)) = first {
            if out.len() < 10 {
                out.push(format!("ACCDB_TYPE_MISFIT col={} type={} cells={n} first_row={r} first_class={class}", i + 1, ddl_type(k)));
            }
        }
    }
    out
}

/// 日付だけの値（時刻なし）が DateTime の列にあるか。schema.ini の DateTimeFormat は時刻まで含むので、日付だけの値は食い違う見込み（実機でしか確かめられない）。
pub(crate) fn date_only_cells(kinds: &[&str], body: &[Vec<String>]) -> usize {
    kinds
        .iter()
        .enumerate()
        .filter(|(_, k)| ddl_type(k) == "DATETIME")
        .map(|(i, _)| body.iter().filter(|r| r.get(i).is_some_and(|v| is_stamp(v, false))).count())
        .sum()
}

/// 正常に終わるときの後始末（DAO の参照を内側から手放し → CloseCurrentDatabase → Quit(2)）。
#[cfg_attr(not(windows), allow(dead_code))]
fn dao_finish(dao: &mut dyn Dao, s: &Steps, log: &mut dyn FnMut(String)) -> Result<(), DaoFail> {
    let hwnd = timed(s, log, "hwnd", || dao.invoke(Node::App, &dao_hwnd_call(), None)).ok().flatten().unwrap_or(0);
    let pid = if hwnd != 0 { dao.process_id(hwnd) } else { 0 };
    log(format!("ACCDB_ACCESS_PROCESS hwnd={hwnd} pid={pid}"));
    if let Err(e) = timed(s, log, "db_close", || dao.invoke(Node::Db, &dao_close_call(), None)) {
        log(format!("ACCDB_DAO_DATABASE_CLOSE_SKIPPED {}", e.detail()));
    }
    dao.release(Node::Db);
    timed(s, log, "close_database", || dao.invoke(Node::App, &dao_close_database_call(), None))
        .map_err(|e| dao_fail("close_database", &e))?;
    timed(s, log, "quit", || dao.invoke(Node::App, &dao_quit_call(), None)).map_err(|e| dao_fail("quit", &e))?;
    log(format!("ACCDB_ACCESS_QUIT_CALL pid={pid}"));
    Ok(())
}

/// DAO の失敗の文言（利用者向け。次にすることを書く。SQL 全文は出さない）。
#[cfg_attr(not(windows), allow(dead_code))]
fn dao_failure_message(f: &DaoFail, env: &Env, columns: usize) -> String {
    format!(
        "Access 本体の道（DAO）で失敗しました [{}]。{}。{}。列は {} 個。\
         次にすること: Microsoft Access（本体、またはランタイム）が入っているか確かめてください",
        f.stage,
        f.detail,
        env.summary(),
        columns
    )
}

// ---- 止まったときの守り（段ごとの経過・時間の上限・Access の後始末） ----
//
// 実機で「通常 20 秒の出力が 20 分経っても終わらない」と報告された（エラー文なし）。原因は実機でしか確かめられないので、
// 止まったときに ① どの段で止まったかを app.log に残し ② 上限で打ち切り、自分が起こした MSACCESS.EXE を終わらせ、はっきりしたエラーを返す。
// Python は 20 秒前後で終わっていた。上限は、その 6 倍（1 呼び出し 2 分）・30 倍（全体 10 分）にした。大きな出力でも、取り込み（transfer）は全体の上限まで待つ。

/// 取り込みのように、中身の量で時間が延びる段（1 呼び出しの上限を掛けず、全体の上限だけで見る）。
#[cfg_attr(not(windows), allow(dead_code))]
const HEAVY_STAGES: [&str; 2] = ["transfer", "ado_insert"];

/// 段の経過。流す側が `enter` で段を替え、見張りが読む。
#[cfg_attr(not(windows), allow(dead_code))]
struct Progress {
    started: Instant,
    state: Mutex<(&'static str, Instant)>,
    aborted: AtomicBool,
    /// 件数検査まで通り、Quit も返ったときの行数（以後の手放し・COM の片付けで止まっても、成功として返すため）。
    done: Mutex<Option<i64>>,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl Progress {
    fn new() -> Arc<Progress> {
        let now = Instant::now();
        Arc::new(Progress { started: now, state: Mutex::new(("prepare", now)), aborted: AtomicBool::new(false), done: Mutex::new(None) })
    }

    fn enter(&self, stage: &'static str) {
        if let Ok(mut g) = self.state.lock() {
            *g = (stage, Instant::now());
        }
    }

    /// (いまの段, その段に入ってからの時間, 始めからの時間)。
    fn now(&self) -> (&'static str, Duration, Duration) {
        let (stage, since) = self.state.lock().map(|g| *g).unwrap_or(("unknown", self.started));
        (stage, since.elapsed(), self.started.elapsed())
    }

    fn succeed(&self, rows: i64) {
        if let Ok(mut g) = self.done.lock() {
            *g = Some(rows);
        }
    }

    fn succeeded(&self) -> Option<i64> {
        self.done.lock().ok().and_then(|g| *g)
    }

    fn abort(&self) {
        self.aborted.store(true, Ordering::SeqCst);
    }

    /// 見張りが打ち切った後か（そうなら、ADO へ後退せず、すぐ終える）。
    fn aborted(&self) -> bool {
        self.aborted.load(Ordering::SeqCst)
    }
}

/// 時間の上限。
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Debug, Clone, Copy)]
struct Limits {
    /// 1 回の COM 呼び出し（段）の上限。HEAVY_STAGES は掛けない。
    call: Duration,
    /// 始めから終わりまで（DAO で失敗して ADO へ後退した分も含む）。
    total: Duration,
    /// 打ち切ったあと、糸が戻るのを待つ時間。戻らなければ糸を置いて返す。
    grace: Duration,
    /// 見張りが見に来る間隔。
    tick: Duration,
    /// 失敗のあと、Access が自分で終わるのを待つ時間（過ぎたら終わらせる）。
    settle: Duration,
    /// 件数検査・Quit まで成功したあとの手放し・COM の片付けを待つ上限（過ぎたら、成功として返す）。
    post: Duration,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl Limits {
    fn standard() -> Limits {
        Limits {
            call: Duration::from_secs(120),
            total: Duration::from_secs(600),
            grace: Duration::from_secs(20),
            tick: Duration::from_millis(500),
            settle: Duration::from_secs(10),
            post: Duration::from_secs(30),
        }
    }

    /// 上限を超えていれば、利用者向けの文（どの段で止まったか）。
    fn breach(&self, p: &Progress) -> Option<String> {
        let (stage, in_stage, total) = p.now();
        if total >= self.total {
            return Some(format!(
                "ACCESS の出力が {} で終わりませんでした（止まった段: {stage}）。Access を終了させました。\
                 次にすること: 同じ操作をもう一度試し、同じなら app.log の「ACCDB_」で始まる行を報告してください",
                span_text(self.total)
            ));
        }
        if in_stage >= self.call && !HEAVY_STAGES.contains(&stage) {
            return Some(format!(
                "ACCESS の出力が止まりました（段「{stage}」が {} を超えても終わりませんでした）。Access を終了させました。\
                 次にすること: 同じ操作をもう一度試し、同じなら app.log の「ACCDB_」で始まる行を報告してください",
                span_text(self.call)
            ));
        }
        None
    }
}

/// 「10 分」「90 秒」のような言い方。
#[cfg_attr(not(windows), allow(dead_code))]
fn span_text(d: Duration) -> String {
    let s = d.as_secs();
    if s >= 60 && s.is_multiple_of(60) {
        format!("{} 分", s / 60)
    } else {
        format!("{s} 秒")
    }
}

/// MSACCESS.EXE を数え、終わらせる口（試験では偽の物。本物は com 層）。
#[cfg_attr(not(windows), allow(dead_code))]
trait Procs: Send + Sync {
    /// 動いている MSACCESS.EXE の番号。数えられなければ None。
    fn access_pids(&self) -> Option<Vec<u32>>;
    /// 終わらせる。終わらせられたか。
    fn terminate(&self, pid: u32) -> bool;
}

/// いま動いている MSACCESS.EXE のうち、始める前に無かった物（自分が起こした物。利用者が元から開いていた Access には触らない）。
/// 前の様子が分からなければ、何も終わらせない。
#[cfg_attr(not(windows), allow(dead_code))]
fn started_since(before: Option<&[u32]>, now: Option<Vec<u32>>) -> Vec<u32> {
    match (before, now) {
        (Some(b), Some(n)) => n.into_iter().filter(|p| !b.contains(p)).collect(),
        _ => Vec::new(),
    }
}

/// 自分が起こした Access を終わらせる。→ 終わらせた番号。
#[cfg_attr(not(windows), allow(dead_code))]
fn terminate_started(procs: &dyn Procs, before: Option<&[u32]>, log: &dyn Fn(String)) -> Vec<u32> {
    if before.is_none() {
        log("ACCDB_ACCESS_LEFTOVER skipped=始める前の MSACCESS.EXE を数えられなかったため、終わらせません".to_string());
        return Vec::new();
    }
    let mut done = Vec::new();
    for pid in started_since(before, procs.access_pids()) {
        let ok = procs.terminate(pid);
        log(format!("ACCDB_ACCESS_LEFTOVER pid={pid} terminated={ok}"));
        if ok {
            done.push(pid);
        }
    }
    done
}

/// 失敗のあと、自分が起こした Access が自分で終わるのを待ち、残っていれば終わらせる（残ると次の出力・出力ファイルの操作を邪魔する）。
#[cfg_attr(not(windows), allow(dead_code))]
fn settle(procs: &dyn Procs, before: Option<&[u32]>, wait: Duration, log: &dyn Fn(String)) {
    let end = Instant::now() + wait;
    while Instant::now() < end {
        if started_since(before, procs.access_pids()).is_empty() {
            return;
        }
        std::thread::sleep(Duration::from_millis(100).min(wait));
    }
    terminate_started(procs, before, log);
}

/// COM の仕事を別の糸で動かし、上限（段・全体）を見張る。超えたら、自分が起こした Access を終わらせ、止まった段を言うエラーを返す。
/// Access を終わらせると、止まっていた COM の呼び出しがエラーで戻る。それでも戻らなければ、`grace` のあと糸を置いて返す（出力は失敗として扱う）。
/// 正常に終わったときは、残った Access を記録するだけで終わらせない。失敗して戻ったときは、残った Access を終わらせる。
#[cfg_attr(not(windows), allow(dead_code))]
fn supervise<F>(
    progress: &Arc<Progress>,
    limits: &Limits,
    procs: &Arc<dyn Procs>,
    before: Option<&[u32]>,
    log: &dyn Fn(String),
    work: F,
) -> Result<i64, String>
where
    F: FnOnce(mpsc::Sender<Result<i64, String>>) + Send + 'static,
{
    let (tx, rx) = mpsc::channel();
    // 仕事は、結果が出た時点で自分で送る（そのあとの COM の片付けが止まっても、結果は返せる）
    std::thread::spawn(move || work(tx));
    let mut verdict: Option<String> = None;
    let mut cut_at: Option<Instant> = None;
    loop {
        match rx.recv_timeout(limits.tick) {
            Ok(r) => {
                return match (verdict, r) {
                    (Some(m), _) => Err(m),
                    (None, Ok(n)) => {
                        // Quit のあとも自分が起こした Access が残っていれば、少し待って終わらせる
                        settle(procs.as_ref(), before, limits.settle, log);
                        Ok(n)
                    }
                    (None, Err(e)) => {
                        settle(procs.as_ref(), before, limits.settle, log);
                        Err(e)
                    }
                };
            }
            Err(RecvTimeoutError::Disconnected) => {
                settle(procs.as_ref(), before, limits.settle, log);
                return Err(verdict.unwrap_or_else(|| "COM の糸が落ちました".into()));
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
        match (&verdict, cut_at) {
            (Some(m), Some(t)) if t.elapsed() >= limits.grace => {
                log(format!("ACCDB_ABANDON stage={} grace={}", progress.now().0, span_text(limits.grace)));
                return Err(m.clone());
            }
            (None, _) => {
                if let Some(n) = progress.succeeded().filter(|_| progress.now().1 >= limits.post) {
                    // 件数検査も Quit も済んでいる。そのあとの手放し・片付けが止まっただけなので、成功として返す
                    let (stage, in_stage, _) = progress.now();
                    log(format!("ACCDB_POST_QUIT_TIMEOUT stage={stage} stage_ms={} rows={n}", in_stage.as_millis()));
                    terminate_started(procs.as_ref(), before, log);
                    return Ok(n);
                }
                if progress.succeeded().is_none() {
                    if let Some(m) = limits.breach(progress) {
                        let (stage, in_stage, total) = progress.now();
                        progress.abort();
                        log(format!("ACCDB_TIMEOUT stage={stage} stage_ms={} total_ms={}", in_stage.as_millis(), total.as_millis()));
                        terminate_started(procs.as_ref(), before, log);
                        verdict = Some(m);
                        cut_at = Some(Instant::now());
                    }
                }
            }
            _ => {}
        }
    }
}

/// 1 つの段を流し、`ACCDB_STEP name=… ms=… ok=…`（終わり）を app.log に残す。始まりも `ACCDB_STEP_BEGIN` で残す（止まったとき、最後の始まりが止まった段）。
#[cfg_attr(not(windows), allow(dead_code))]
fn timed<T>(s: &Steps, log: &mut dyn FnMut(String), name: &'static str, f: impl FnOnce() -> Result<T, AdoError>) -> Result<T, AdoError> {
    s.progress.enter(name);
    log(format!("ACCDB_STEP_BEGIN name={name}"));
    let t = Instant::now();
    let r = f();
    log(format!("ACCDB_STEP name={name} ms={} ok={}", t.elapsed().as_millis(), r.is_ok()));
    r
}

/// 道の選び方。既定は DAO（Python が実機で動かしていた道）。DAO が使えないときだけ ADO へ後退する。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Way {
    /// DAO → だめなら ADO。
    Auto,
    /// ADO だけ（`DATARELAY_ACCDB=ado`）。
    AdoOnly,
}

/// 環境変数 `DATARELAY_ACCDB` の値から道を決める（`ado` と書いた PC だけ ADO のみ。大小・前後の空白は問わない）。
pub fn way_from(v: Option<&str>) -> Way {
    match v {
        Some(x) if x.trim().eq_ignore_ascii_case("ado") => Way::AdoOnly,
        _ => Way::Auto,
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
fn way() -> Way {
    way_from(std::env::var("DATARELAY_ACCDB").ok().as_deref())
}

/// ADO の口を起こす道具（失敗したら ADODB.Connection を起こせない）。
#[cfg_attr(not(windows), allow(dead_code))]
type MakeAdo<'a> = &'a mut dyn FnMut() -> Result<Box<dyn Ado>, AdoError>;

/// 道を選んで流す。DAO が失敗したら理由を残して ADO へ後退し、両方失敗したら両方の理由を並べて返す。
#[cfg_attr(not(windows), allow(dead_code))]
fn run_ways(way: Way, s: &Steps, env: &Env, dao: &mut dyn Dao, make_ado: MakeAdo, log: &mut dyn FnMut(String)) -> Result<i64, String> {
    let mut dao_reason: Option<String> = None;
    if way == Way::Auto {
        match run_dao(dao, s, env, log) {
            Ok(n) => {
                log(format!("ACCDB_WAY way=dao rows={n}"));
                return Ok(n);
            }
            Err(f) if s.progress.aborted() => {
                // 見張りが打ち切った（Access は終わらせた）。ADO でもう一度待たせない。呼ぶ側が止まった段を言う文に差し替える
                log(format!("ACCDB_DAO_FAILED stage={} {} columns={} {}", f.stage, f.detail, s.columns, env.summary()));
                return Err(dao_failure_message(&f, env, s.columns));
            }
            Err(f) if f.terminal => {
                // 取り込みの型の変換エラー。ADO（ACE）で取り込み直すと、変換できない値が黙って空になりうるので、後退しない
                log(format!("ACCDB_DAO_FAILED stage={} columns={} {}", f.stage, s.columns, env.summary()));
                return Err(f.detail);
            }
            Err(f) => {
                log(format!("ACCDB_DAO_FAILED stage={} {} columns={} {}", f.stage, f.detail, s.columns, env.summary()));
                log("ACCDB_FALLBACK from=DAO to=ADO".to_string());
                dao_reason = Some(dao_failure_message(&f, env, s.columns));
            }
        }
    }
    let ado_result = (|| -> Result<i64, String> {
        let mut ado = make_ado().map_err(|e| {
            log(format!("ACCDB_ADO_FAILED stage=create_object {} {}", e.detail(), env.summary()));
            format!("ADODB.Connection を起こせません: {}。{}。次にすること: この文を報告してください。", e.detail(), env.summary())
        })?;
        run_steps(&mut *ado, s, env, log)
    })();
    match (ado_result, dao_reason) {
        (Ok(n), _) => {
            log(format!("ACCDB_WAY way=ado rows={n}"));
            Ok(n)
        }
        (Err(a), None) => Err(a),
        (Err(a), Some(d)) => Err(format!("{d} → 退避の ADO（ACE）の道でも失敗しました: {a}")),
    }
}

// ---- 失敗の診断（どの文が・どの HRESULT で・どんな説明で失敗したか） ----

/// 流す文の種類。
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq)]
enum Stage {
    Create,
    Insert,
    Count,
    Dump,
}

impl Stage {
    fn key(self) -> &'static str {
        match self {
            Stage::Create => "create",
            Stage::Insert => "insert",
            Stage::Count => "count",
            Stage::Dump => "dump",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Stage::Create => "表の作成（CREATE TABLE）",
            Stage::Insert => "CSV の一括取り込み（INSERT INTO … SELECT … FROM [Text;…]）",
            Stage::Count => "件数の確認（SELECT COUNT）",
            Stage::Dump => "CSV への書き出し（SELECT … INTO [Text;…]）",
        }
    }
}

/// COM が返した失敗（HRESULT と、例外の全フィールド）。
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Debug, Clone, Default, PartialEq)]
struct AdoError {
    /// 呼び出しの戻りの HRESULT。
    hresult: i32,
    /// 呼んだメソッド名。
    method: String,
    /// HRESULT の文言（OS が付ける。例外の説明が空のときの頼り）。
    hresult_text: String,
    /// EXCEPINFO.bstrDescription / bstrSource / wCode / scode。
    description: String,
    source: String,
    code: u16,
    scode: i32,
}

impl AdoError {
    /// 診断の 1 行（HRESULT は 16 進。空の欄は「なし」と書く）。
    fn detail(&self) -> String {
        let blank = |s: &str| if s.is_empty() { "なし".to_string() } else { format!("「{s}」") };
        format!(
            "呼び出し {}・HRESULT 0x{:08X}（{}）・説明 {}・ソース {}・コード {}・SCODE 0x{:08X}",
            self.method,
            self.hresult as u32,
            self.hresult_text,
            blank(&self.description),
            blank(&self.source),
            self.code,
            self.scode as u32
        )
    }
}

/// 実行した PC の様子（診断に出す）。
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Debug, Clone, Default, PartialEq)]
struct Env {
    /// この窓（プロセス）のビット数。ACE のビット数がこれと違うと「登録されていません」になる。
    process_bits: u32,
    /// ACE の ProgID ごとの、登録の有無。
    registered: Vec<(String, bool)>,
}

impl Env {
    fn summary(&self) -> String {
        let reg: Vec<String> = self.registered.iter().map(|(p, ok)| format!("{p}={}", if *ok { "あり" } else { "なし" })).collect();
        format!("窓は{}bit・ACE の登録 {}", self.process_bits, reg.join(" "))
    }
}

/// 失敗の文言（利用者向け。次にすることを書く。SQL 全文は出さない）。
#[cfg_attr(not(windows), allow(dead_code))]
fn failure_message(stage: Stage, provider: &str, e: &AdoError, env: &Env, columns: usize) -> String {
    format!(
        "{} で失敗しました [{}]。{}。使った接続: {}。{}。列は {} 個。\
         次にすること: この文をそのまま（ログ「ACCDB_ADO_FAILED」の行も）報告してください。\
         すぐ出力したいときは、設定の「版」で 2.196.0 以前を選んでください。",
        stage.label(),
        stage.key(),
        e.detail(),
        if provider.is_empty() { "なし" } else { provider },
        env.summary(),
        columns
    )
}

/// 接続が開けなかったときの文言（どの ACE がなぜ開けなかったかを並べる）。
#[cfg_attr(not(windows), allow(dead_code))]
fn open_failure_message(tried: &[(String, AdoError)], env: &Env, columns: usize) -> String {
    let list: Vec<String> = tried.iter().map(|(p, e)| format!("{p}: {}", e.detail())).collect();
    format!(
        "ADO 接続に失敗: {}。{}。列は {} 個。\
         次にすること: Microsoft Access Database Engine（ACE）が入っているか、ビット数が窓（{}bit）と同じか確かめてください。\
         すぐ出力したいときは、設定の「版」で 2.196.0 以前を選んでください。",
        list.join(" | "),
        env.summary(),
        columns,
        env.process_bits
    )
}

/// ADO の薄い口（試験では偽の物を差し込む。本物は com 層）。
#[cfg_attr(not(windows), allow(dead_code))]
trait Ado {
    fn open(&mut self, connection_string: &str) -> Result<(), AdoError>;
    fn execute(&mut self, sql: &str) -> Result<(), AdoError>;
    /// SELECT COUNT(*) を流して、1 行目 1 列目の整数を返す。
    fn count(&mut self, sql: &str) -> Result<i64, AdoError>;
    fn close(&mut self);
}

/// 流れ本体: 接続（ACE の新しい順）→ DROP（失敗は構わない）→ CREATE → INSERT → COUNT → 閉じる。
/// `log` には、診断の行（失敗した文の種類・HRESULT・例外の全フィールド・provider・環境）を渡す。
#[cfg_attr(not(windows), allow(dead_code))]
fn run_steps(ado: &mut dyn Ado, s: &Steps, env: &Env, log: &mut dyn FnMut(String)) -> Result<i64, String> {
    let mut tried: Vec<(String, AdoError)> = Vec::new();
    let mut provider = String::new();
    for p in providers() {
        match timed(s, log, "ado_open", || ado.open(&connection_string(p, &s.dst))) {
            Ok(()) => {
                provider = p.to_string();
                break;
            }
            Err(e) => tried.push((p.to_string(), e)),
        }
    }
    if provider.is_empty() {
        for (p, e) in &tried {
            log(format!("ACCDB_ADO_FAILED stage=open provider={p} {} columns={} {}", e.detail(), s.columns, env.summary()));
        }
        return Err(open_failure_message(&tried, env, s.columns));
    }
    log(format!("ACCDB_ADO_OPEN provider={provider} columns={} {}", s.columns, env.summary()));
    if let Err(e) = timed(s, log, "ado_drop", || ado.execute(&s.drop)) {
        // 表が無ければ失敗する。それは構わない（診断のために、記録だけ残す）
        log(format!("ACCDB_ADO_DROP_IGNORED provider={provider} {}", e.detail()));
    }
    let r = (|| -> Result<i64, String> {
        let fail = |stage: Stage, e: AdoError, log: &mut dyn FnMut(String)| {
            log(format!(
                "ACCDB_ADO_FAILED stage={} provider={provider} {} columns={} {}",
                stage.key(),
                e.detail(),
                s.columns,
                env.summary()
            ));
            failure_message(stage, &provider, &e, env, s.columns)
        };
        timed(s, log, "ado_create", || ado.execute(&s.create)).map_err(|e| fail(Stage::Create, e, log))?;
        timed(s, log, "ado_insert", || ado.execute(&s.insert)).map_err(|e| fail(Stage::Insert, e, log))?;
        timed(s, log, "ado_count", || ado.count(&s.count)).map_err(|e| fail(Stage::Count, e, log))
    })();
    let _ = timed(s, log, "ado_close", || {
        ado.close();
        Ok(())
    });
    r
}

#[cfg(not(windows))]
fn run_com(_: &Steps) -> Result<i64, String> {
    Err("Windows 以外では Access の COM を使えません".into())
}

/// 道（DAO → ADO）を選んで、表を作り、取り込み、件数を数えて返す。専用の糸で COM を初期化し、終わりに片付ける。
#[cfg(windows)]
fn run_com(s: &Steps) -> Result<i64, String> {
    let steps = Steps {
        dst: s.dst.clone(),
        drop: s.drop.clone(),
        create: s.create.clone(),
        insert: s.insert.clone(),
        count: s.count.clone(),
        columns: s.columns,
        table_raw: s.table_raw.clone(),
        bulk_csv: s.bulk_csv.clone(),
        expected: s.expected,
        progress: Arc::clone(&s.progress),
    };
    // 糸は見張りの下で動かす（止まったら Access を終わらせ、はっきりしたエラーを返す）。起こす前の MSACCESS.EXE を覚えておき、自分が起こした分だけを後始末する
    let procs: Arc<dyn Procs> = Arc::new(com::RealProcs);
    let before = procs.access_pids();
    supervise(&s.progress, &Limits::standard(), &procs, before.as_deref(), &com::supervisor_log, move |tx| com::run(&steps, &tx))
}

#[cfg(windows)]
mod com {
    //! ADODB・Access.Application を遅延束縛（IDispatch）で呼ぶ薄い層。Python の win32com.client.Dispatch／DispatchEx と同じ呼び方。
    //! 呼び方の形（名前・flags・引数）は、Windows の外でも試験できる `Call` で組み、ここは流すだけ。
    use super::{
        connection_string, count_read_chain, execute_call, open_call, providers, Ado, AdoError, Arg, Call, Dao, Env, Node, Procs, Stage,
        Steps, FLAGS_PROPERTY_PUT,
    };
    use windows::core::{BSTR, GUID, PCWSTR};
    use windows::Win32::Foundation::{CloseHandle, HWND};
    use windows::Win32::System::Com::{
        CLSIDFromProgID, CoCreateInstance, CoInitializeEx, CoUninitialize, IDispatch, CLSCTX_INPROC_SERVER, CLSCTX_LOCAL_SERVER,
        COINIT_APARTMENTTHREADED, DISPATCH_FLAGS, DISPPARAMS, EXCEPINFO,
    };
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
    };
    use windows::Win32::System::Ole::{
        SafeArrayAccessData, SafeArrayGetDim, SafeArrayGetLBound, SafeArrayGetUBound, SafeArrayUnaccessData,
    };
    use windows::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};
    use windows::Win32::System::Variant::{
        VariantChangeTypeEx, VARIANT, VARIANT_ALPHABOOL, VT_ARRAY, VT_BSTR, VT_DATE, VT_EMPTY, VT_NULL, VT_VARIANT,
    };
    use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;

    /// DISPID_PROPERTYPUT。プロパティの設定は、この名前付き引数 1 つに値を載せて呼ぶ。
    const DISPID_PROPERTYPUT: i32 = -3;

    /// 既定の言語（LOCALE_USER_DEFAULT）。
    const LOCALE_USER: u32 = 0x0400;

    /// どの PC でも同じ書き方の言語（LOCALE_INVARIANT。小数点は「.」）。
    const LOCALE_FIXED: u32 = 0x007F;

    struct Obj(IDispatch);

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    impl Obj {
        /// `ctx` は、DLL の中の物（ADODB）なら CLSCTX_INPROC_SERVER、別のプロセスで動く物（Access.Application）なら CLSCTX_LOCAL_SERVER。
        fn create(prog_id: &str, ctx: windows::Win32::System::Com::CLSCTX) -> Result<Obj, AdoError> {
            let w = wide(prog_id);
            let err = |e: windows::core::Error| AdoError {
                hresult: e.code().0,
                method: format!("CoCreateInstance({prog_id})"),
                hresult_text: e.message(),
                ..AdoError::default()
            };
            // SAFETY: w は NUL で終わる。結果は IDispatch として受ける
            unsafe {
                let clsid = CLSIDFromProgID(PCWSTR(w.as_ptr())).map_err(err)?;
                CoCreateInstance::<_, IDispatch>(&clsid, None, ctx).map(Obj).map_err(err)
            }
        }

        /// 1 回呼ぶ。失敗したら、HRESULT と例外の全フィールドを取り出す。
        fn invoke(&self, c: &Call) -> Result<VARIANT, AdoError> {
            let w = wide(c.name);
            let mut id = 0i32;
            // SAFETY: 名前の配列は 1 つ、結果の dispid も 1 つ
            unsafe {
                self.0.GetIDsOfNames(&GUID::zeroed(), &PCWSTR(w.as_ptr()), 1, LOCALE_USER, &mut id).map_err(|e| AdoError {
                    hresult: e.code().0,
                    method: format!("GetIDsOfNames({})", c.name),
                    hresult_text: e.message(),
                    ..AdoError::default()
                })?;
            }
            // 引数は後ろから並べる（IDispatch の決まり）
            let mut rev: Vec<VARIANT> = c
                .args
                .iter()
                .rev()
                .map(|a| match a {
                    Arg::Text(t) => VARIANT::from(BSTR::from(t.as_str())),
                    Arg::Int(n) => VARIANT::from(*n),
                    Arg::Bool(b) => VARIANT::from(*b),
                    Arg::Null => {
                        let mut v = VARIANT::default();
                        // SAFETY: 空の VARIANT の型の欄だけを VT_NULL にする（持ち物は無い）
                        unsafe { (*v.Anonymous.Anonymous).vt = VT_NULL };
                        v
                    }
                })
                .collect();
            let put = c.flags == FLAGS_PROPERTY_PUT;
            let mut named = [DISPID_PROPERTYPUT];
            let params = DISPPARAMS {
                rgvarg: if rev.is_empty() { std::ptr::null_mut() } else { rev.as_mut_ptr() },
                rgdispidNamedArgs: if put { named.as_mut_ptr() } else { std::ptr::null_mut() },
                cArgs: rev.len() as u32,
                cNamedArgs: u32::from(put),
            };
            let mut result = VARIANT::default();
            let mut excep = EXCEPINFO::default();
            // SAFETY: params の指す配列は rev（この関数の間は生きる）。結果と例外の置き場は自分の物
            let r = unsafe {
                self.0.Invoke(
                    id,
                    &GUID::zeroed(),
                    LOCALE_USER,
                    DISPATCH_FLAGS(c.flags),
                    &params,
                    if put { None } else { Some(&mut result) },
                    Some(&mut excep),
                    None,
                )
            };
            match r {
                Ok(()) => Ok(result),
                Err(e) => {
                    // 例外の BSTR はこちらが持ち主（取り出して手放す）
                    let description = std::mem::ManuallyDrop::into_inner(excep.bstrDescription).to_string();
                    let source = std::mem::ManuallyDrop::into_inner(excep.bstrSource).to_string();
                    let _ = std::mem::ManuallyDrop::into_inner(excep.bstrHelpFile);
                    Err(AdoError {
                        hresult: e.code().0,
                        method: c.name.to_string(),
                        hresult_text: e.message(),
                        description,
                        source,
                        code: excep.wCode,
                        scode: excep.scode,
                    })
                }
            }
        }

        fn child(&self, c: &Call) -> Result<Obj, AdoError> {
            let v = self.invoke(c)?;
            IDispatch::try_from(&v).map(Obj).map_err(|e| AdoError {
                hresult: e.code().0,
                method: format!("{}（戻りが IDispatch ではない）", c.name),
                hresult_text: e.message(),
                ..AdoError::default()
            })
        }
    }

    struct ComAdo {
        conn: Obj,
    }

    impl Ado for ComAdo {
        fn open(&mut self, cs: &str) -> Result<(), AdoError> {
            self.conn.invoke(&open_call(cs)).map(|_| ())
        }

        fn execute(&mut self, sql: &str) -> Result<(), AdoError> {
            self.conn.invoke(&execute_call(sql)).map(|_| ())
        }

        fn count(&mut self, sql: &str) -> Result<i64, AdoError> {
            let rs = self.conn.child(&execute_call(sql))?;
            let [fields, item, value] = count_read_chain();
            let v = rs.child(&fields)?.child(&item)?.invoke(&value)?;
            let n = i32::try_from(&v).map(i64::from).or_else(|_| f64::try_from(&v).map(|f| f as i64)).map_err(|e| AdoError {
                hresult: e.code().0,
                method: "Value（件数を数値に読めない）".into(),
                hresult_text: e.message(),
                ..AdoError::default()
            })?;
            let _ = rs.invoke(&super::call("Close", vec![]));
            Ok(n)
        }

        fn close(&mut self) {
            let _ = self.conn.invoke(&super::call("Close", vec![]));
        }
    }

    /// 数の戻りを i64 に読む（Python の int(...)。VT_I4 でも VT_R8 でも）。数でなければ None。
    fn number(v: &VARIANT) -> Option<i64> {
        i32::try_from(v).map(i64::from).or_else(|_| f64::try_from(v).map(|f| f as i64)).ok()
    }

    /// Access.Application とその子の物（Python の access_app・current_db・DoCmd・dao_rs・Fields(0)）。
    #[derive(Default)]
    struct ComDao {
        slots: [Option<Obj>; 5],
    }

    impl Dao for ComDao {
        fn start(&mut self) -> Result<(), AdoError> {
            // Python の DispatchEx（新しい Access を起こす）
            self.slots[Node::App as usize] = Some(Obj::create("Access.Application", CLSCTX_LOCAL_SERVER)?);
            Ok(())
        }

        fn invoke(&mut self, on: Node, c: &Call, into: Option<Node>) -> Result<Option<i64>, AdoError> {
            let obj = self.slots[on as usize]
                .as_ref()
                .ok_or_else(|| AdoError { method: format!("{}（呼ぶ先の物がありません）", c.name), ..AdoError::default() })?;
            match into {
                Some(n) => {
                    let child = obj.child(c)?;
                    self.slots[n as usize] = Some(child);
                    Ok(None)
                }
                None => Ok(number(&obj.invoke(c)?)),
            }
        }

        fn release(&mut self, n: Node) {
            self.slots[n as usize] = None;
        }

        fn defer(&mut self, n: Node) {
            // 参照を手放さずに持ち続ける（Release を呼ばない。Python の defer_com_reference と同じ。この糸は出力が終わるとプロセスごと片付く）
            if let Some(o) = self.slots[n as usize].take() {
                std::mem::forget(o);
            }
        }

        fn process_id(&mut self, hwnd: i64) -> i64 {
            let mut pid = 0u32;
            // SAFETY: pid は自分の置き場。窓の番号が古くても、答えが 0 になるだけ
            unsafe { GetWindowThreadProcessId(HWND(hwnd as isize as *mut _), Some(&mut pid)) };
            i64::from(pid)
        }
    }

    /// この PC の様子（窓のビット数・ACE と Access の登録）。
    fn environment() -> Env {
        let registered = providers()
            .iter()
            .copied()
            .chain(std::iter::once("Access.Application"))
            .map(|p| {
                let w = wide(p);
                // SAFETY: w は NUL で終わる
                (p.to_string(), unsafe { CLSIDFromProgID(PCWSTR(w.as_ptr())) }.is_ok())
            })
            .collect();
        Env { process_bits: usize::BITS, registered }
    }

    fn log_line(line: String) {
        crate::applog::write(&crate::paths::local_root(), "WARNING", &line);
    }

    /// 診断の行の行き先。失敗・打ち切り・後始末の行は WARNING、そのほかは INFO。
    pub fn supervisor_log(l: String) {
        const WARN: [&str; 10] = [
            "ACCDB_IMPORT_ERRORS",
            "ACCDB_TYPE_MISFIT",
            "ACCDB_ADO_FAILED",
            "ACCDB_ADO_DROP_IGNORED",
            "ACCDB_DAO_FAILED",
            "ACCDB_DAO_AUTOMATION_SECURITY_UNSET",
            "ACCDB_FALLBACK",
            "ACCDB_TIMEOUT",
            "ACCDB_ABANDON",
            "ACCDB_ACCESS_LEFTOVER",
        ];
        if WARN.iter().any(|w| l.starts_with(w)) {
            log_line(l)
        } else {
            crate::applog::write(&crate::paths::local_root(), "INFO", &l)
        }
    }

    /// 本物の MSACCESS.EXE の数え方・終わらせ方。
    pub struct RealProcs;

    impl Procs for RealProcs {
        fn access_pids(&self) -> Option<Vec<u32>> {
            // SAFETY: スナップショットの取り扱いは、作って・読んで・閉じるだけ。entry は自分の置き場で、dwSize を入れてから渡す
            unsafe {
                let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
                let mut entry = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
                let mut pids = Vec::new();
                let mut more = Process32FirstW(snap, &mut entry).is_ok();
                while more {
                    let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
                    if String::from_utf16_lossy(&entry.szExeFile[..len]).eq_ignore_ascii_case("MSACCESS.EXE") {
                        pids.push(entry.th32ProcessID);
                    }
                    more = Process32NextW(snap, &mut entry).is_ok();
                }
                let _ = CloseHandle(snap);
                Some(pids)
            }
        }

        fn terminate(&self, pid: u32) -> bool {
            // SAFETY: 開いた持ち手は、この中で閉じる
            unsafe {
                match OpenProcess(PROCESS_TERMINATE, false, pid) {
                    Ok(h) => {
                        let ok = TerminateProcess(h, 1).is_ok();
                        let _ = CloseHandle(h);
                        ok
                    }
                    Err(_) => false,
                }
            }
        }
    }

    fn run_in_com(s: &Steps) -> Result<i64, String> {
        let env = environment();
        let mut dao = ComDao::default();
        let mut make_ado = || -> Result<Box<dyn Ado>, AdoError> {
            let conn = Obj::create("ADODB.Connection", CLSCTX_INPROC_SERVER)?;
            Ok(Box::new(ComAdo { conn }))
        };
        super::run_ways(super::way(), s, &env, &mut dao, &mut make_ado, &mut supervisor_log)
    }

    pub fn run(s: &Steps, report: &std::sync::mpsc::Sender<Result<i64, String>>) {
        // SAFETY: この糸で COM を初期化し、COM の物（run_in_com の中で作って手放す）をすべて手放してから片付ける
        unsafe {
            let inited = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
            let r = run_in_com(s);
            // 結果は、COM の片付け（止まることがある）の前に渡す
            let _ = report.send(r);
            if inited {
                s.progress.enter("couninit");
                let t = std::time::Instant::now();
                supervisor_log("ACCDB_STEP_BEGIN name=couninit".to_string());
                CoUninitialize();
                supervisor_log(format!("ACCDB_STEP name=couninit ms={} ok=true", t.elapsed().as_millis()));
            }
        }
    }

    /// ACE の接続を開く（新しい順に試す）。
    fn open_ace(dst: &str, env: &Env) -> Result<ComAdo, String> {
        let conn = Obj::create("ADODB.Connection", CLSCTX_INPROC_SERVER)
            .map_err(|e| format!("ADODB.Connection を起こせません: {}", e.detail()))?;
        let mut ado = ComAdo { conn };
        let mut last: Vec<(String, AdoError)> = Vec::new();
        for p in providers() {
            match ado.open(&connection_string(p, dst)) {
                Ok(()) => return Ok(ado),
                Err(e) => last.push((p.to_string(), e)),
            }
        }
        Err(super::open_failure_message(&last, env, 0))
    }

    /// GetRows の 1 つの値を、この PC の表示の設定（日付の並び・小数点の字）によらない字にする。
    /// 字にできない値（添付・画像など）があっても、その値だけを断り書きにして、ほかの値は出す。
    fn value_text(v: &VARIANT) -> String {
        // SAFETY: 型の欄を読み、日付のときだけ日付の欄を読む
        let vt = unsafe { v.Anonymous.Anonymous.vt };
        if vt == VT_NULL || vt == VT_EMPTY {
            return String::new();
        }
        if vt == VT_DATE {
            return super::date_text(unsafe { v.Anonymous.Anonymous.Anonymous.date });
        }
        let mut out = VARIANT::default();
        // SAFETY: out は自分の置き場。v は読むだけ
        unsafe { VariantChangeTypeEx(&mut out, v, LOCALE_FIXED, VARIANT_ALPHABOOL, VT_BSTR) }
            .and_then(|()| BSTR::try_from(&out))
            .map_or_else(|_| "（表示できない値）".into(), |t| t.to_string())
    }

    /// GetRows の戻り（[列, 行] の 2 次元の配列。列の側が先に進む）を、行の並びにする。
    fn rows_of(v: &VARIANT) -> Result<Vec<Vec<String>>, AdoError> {
        let bad = || AdoError { method: "GetRows（表に読めない）".into(), ..AdoError::default() };
        let os = |e: windows::core::Error| AdoError {
            hresult: e.code().0,
            method: "GetRows（配列を読めない）".into(),
            hresult_text: e.message(),
            ..AdoError::default()
        };
        // SAFETY: 型が「VARIANT の配列」のときだけ配列の欄を読む。配列は v が持ち主で、この関数の間は生きる。
        // 読む数は配列の両方の次元の大きさの積で、読み終えたら必ず UnaccessData を呼ぶ
        unsafe {
            let inner = &v.Anonymous.Anonymous;
            let array = inner.Anonymous.parray;
            if inner.vt.0 != VT_ARRAY.0 | VT_VARIANT.0 || array.is_null() || SafeArrayGetDim(array) != 2 {
                return Err(bad());
            }
            let size = |d: u32| -> Result<usize, AdoError> {
                let n = SafeArrayGetUBound(array, d).map_err(os)? - SafeArrayGetLBound(array, d).map_err(os)? + 1;
                usize::try_from(n).map_err(|_| bad())
            };
            let (cols, rows) = (size(1)?, size(2)?);
            if cols == 0 || rows == 0 {
                return Ok(Vec::new());
            }
            let mut data = std::ptr::null_mut();
            SafeArrayAccessData(array, &mut data).map_err(os)?;
            let cells = std::slice::from_raw_parts(data as *const VARIANT, cols * rows);
            let got = cells.chunks(cols).map(|row| row.iter().map(value_text).collect()).collect();
            let _ = SafeArrayUnaccessData(array);
            Ok(got)
        }
    }

    /// Recordset の見出しと、残りの行の全部を読む。
    fn recordset(rs: &Obj) -> Result<(Vec<String>, Vec<Vec<String>>), AdoError> {
        let bad = |what: &str| AdoError { method: what.to_string(), ..AdoError::default() };
        let fields = rs.child(&super::call("Fields", vec![]))?;
        let count = number(&fields.invoke(&super::call("Count", vec![]))?).ok_or_else(|| bad("Fields.Count（数に読めない）"))?;
        let mut headers = Vec::new();
        for i in 0..count as i32 {
            headers.push(fields.child(&super::call("Item", vec![Arg::Int(i)]))?.invoke(&super::call("Name", vec![]))?.to_string());
        }
        // 行が無いと、GetRows は失敗する
        let end = rs.invoke(&super::call("EOF", vec![]))?;
        if bool::try_from(&end).unwrap_or(false) {
            return Ok((headers, Vec::new()));
        }
        Ok((headers, rows_of(&rs.invoke(&super::call("GetRows", vec![]))?)?))
    }

    fn read_in_com(dst: &str, table: &str, limit: usize) -> Result<super::Read, String> {
        let env = environment();
        let mut ado = open_ace(dst, &env)?;
        let r = (|| {
            let rs = ado.conn.child(&execute_call(&super::select_top_sql(table, limit)))?;
            let (headers, rows) = recordset(&rs)?;
            let _ = rs.invoke(&super::call("Close", vec![]));
            drop(rs);
            // 先頭だけ読んだときだけ、全体の件数を数える
            let total = if rows.len() < limit { rows.len() } else { ado.count(&super::count_sql(table))?.max(0) as usize };
            Ok((headers, rows, total))
        })();
        ado.close();
        r.map_err(|e: AdoError| {
            log_line(format!("ACCDB_ADO_FAILED stage=read {} {}", e.detail(), env.summary()));
            format!("ACCESS の表「{table}」を読めませんでした: {}", e.detail())
        })
    }

    /// COM を初期化した糸で f を流す。f の中で作った COM の物は、f の中で手放すこと。
    fn with_com<T>(f: impl FnOnce() -> T) -> T {
        // SAFETY: この糸で初期化した分だけを、f が終わってから片付ける
        unsafe {
            let inited = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
            let r = f();
            if inited {
                CoUninitialize();
            }
            r
        }
    }

    pub fn read(dst: &str, table: &str, limit: usize) -> Result<super::Read, String> {
        with_com(|| read_in_com(dst, table, limit))
    }

    /// 1 本の SQL（SELECT … INTO で CSV へ書き出す）を流す。
    fn dump_in_com(dst: &str, sql: &str) -> Result<(), String> {
        let env = environment();
        let mut ado = open_ace(dst, &env)?;
        let r = ado.execute(sql).map_err(|e| {
            log_line(format!("ACCDB_ADO_FAILED stage={} {} {}", Stage::Dump.key(), e.detail(), env.summary()));
            super::failure_message(Stage::Dump, "", &e, &env, 0)
        });
        ado.close();
        r
    }

    /// 作りたての Recordset（ACE は要らない）で、読み方（見出し・型・GetRows）を確かめる。
    #[cfg(test)]
    pub(super) fn recordset_round_trip(rows: &[[&str; 3]]) -> Result<(Vec<String>, Vec<Vec<String>>), String> {
        use super::{call, put_call};
        with_com(|| {
            (|| {
                let rs = Obj::create("ADODB.Recordset", CLSCTX_INPROC_SERVER)?;
                rs.invoke(&put_call("CursorLocation", Arg::Int(3)))?; // adUseClient（接続なしで持つ）
                let fields = rs.child(&call("Fields", vec![]))?;
                // adVarWChar=202・adDate=7・adDouble=5。最後の 32 は adFldIsNullable
                for (n, t, size) in [("品番", 202, 50), ("日付", 7, 0), ("数", 5, 0)] {
                    fields.invoke(&call("Append", vec![Arg::Text(n.into()), Arg::Int(t), Arg::Int(size), Arg::Int(32)]))?;
                }
                rs.invoke(&call("Open", vec![]))?;
                for r in rows {
                    rs.invoke(&call("AddNew", vec![]))?;
                    for (i, v) in r.iter().enumerate().filter(|(_, v)| !v.is_empty()) {
                        fields.child(&call("Item", vec![Arg::Int(i as i32)]))?.invoke(&put_call("Value", Arg::Text(v.to_string())))?;
                    }
                    rs.invoke(&call("Update", vec![]))?;
                }
                if !rows.is_empty() {
                    rs.invoke(&call("MoveFirst", vec![]))?;
                }
                recordset(&rs)
            })()
            .map_err(|e: AdoError| e.detail())
        })
    }

    pub fn dump(dst: &str, sql: &str) -> Result<(), String> {
        with_com(|| dump_in_com(dst, sql))
    }
}

/// ADODB.Connection（ACCESS の出力が使う COM の部品）を起こせるか。起こせなければ理由。
/// 糸ごとに COM の初期化が要るので、専用の糸で初期化して起こし、終わったら片付ける（Python の CoInitialize／CoUninitialize と同じ）。
#[cfg(windows)]
pub fn com_probe() -> Result<(), String> {
    use windows::core::{w, IUnknown};
    use windows::Win32::System::Com::{
        CLSIDFromProgID, CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
    };
    std::thread::spawn(|| {
        // SAFETY: この糸は COM を初期化し、終わりに片付ける。結果の部品はこの関数の中で手放す
        unsafe {
            let inited = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
            let r = CLSIDFromProgID(w!("ADODB.Connection"))
                .and_then(|clsid| CoCreateInstance::<_, IUnknown>(&clsid, None, CLSCTX_INPROC_SERVER).map(drop))
                .map_err(|e| e.to_string());
            if inited {
                CoUninitialize();
            }
            r
        }
    })
    .join()
    .unwrap_or_else(|_| Err("COM を確かめる糸が落ちました".into()))
}

/// 読み出した表（見出し・行・件数）。
pub type Read = (Vec<String>, Vec<Vec<String>>, usize);

/// OLE の日付（1899-12-30 からの日数。小数は時刻）を、2026-01-02 09:05:07 の形にする。
/// 0 時ちょうどは日付だけ、日付の無い値（0 日目）は時刻だけ（Windows の見せ方と同じ）。
#[cfg_attr(not(windows), allow(dead_code))]
fn date_text(v: f64) -> String {
    let day = v.trunc();
    let seconds = ((v - day).abs() * 86400.0).round() as i64; // 負の日付でも、小数は 0 時からの進み
    let base = chrono::NaiveDate::from_ymd_opt(1899, 12, 30).and_then(|d| d.and_hms_opt(0, 0, 0));
    let at = base
        .filter(|_| day.abs() < 4_000_000.0)
        .and_then(|b| b.checked_add_signed(chrono::Duration::days(day as i64) + chrono::Duration::seconds(seconds)));
    match at {
        Some(t) if day == 0.0 => t.format("%H:%M:%S").to_string(),
        Some(t) if seconds % 86400 == 0 => t.format("%Y-%m-%d").to_string(),
        Some(t) => t.format("%Y-%m-%d %H:%M:%S").to_string(),
        None => v.to_string(),
    }
}

/// 表の先頭の行を選ぶ SQL。
#[cfg_attr(not(windows), allow(dead_code))]
fn select_top_sql(table: &str, limit: usize) -> String {
    format!("SELECT TOP {limit} * FROM {}", bracket(table))
}

/// ACCESS（.accdb）の表を、先頭の limit 行まで読む（データビュワー・結合の材料・後処理の見本）。ACE（ADO）を使い、Access は起こさない。
#[cfg(windows)]
pub fn read_table(src: &Path, table: &str, limit: usize) -> Result<Read, String> {
    let (dst, table) = (src.to_string_lossy().into_owned(), table.to_string());
    std::thread::spawn(move || com::read(&dst, &table, limit)).join().unwrap_or_else(|_| Err("COM の糸が落ちました".into()))
}

#[cfg(not(windows))]
pub fn read_table(_: &Path, _: &str, _: usize) -> Result<Read, String> {
    Err("ACCESS は Windows でのみ表示できます".into())
}

/// ACCESS（.accdb）の表を、ACE（ADO）の `SELECT * INTO` で CSV に書き出す（実機チェックが中身を比べるため。jikki.rs）。
/// → 書き出した CSV の道。読み出せなければ理由（比べられないだけで、違いではない）。
#[cfg(windows)]
pub fn dump_csv(src: &Path, table: &str, out_dir: &Path) -> Result<PathBuf, String> {
    std::fs::create_dir_all(out_dir).map_err(|e| e.to_string())?;
    let stem = src.file_stem().map(|s| s.to_string_lossy().replace('.', "_")).unwrap_or_else(|| "out".into());
    let file = format!("{stem}_dump.csv");
    let _ = std::fs::remove_file(out_dir.join(&file)); // 前に書き出した物があると ACE は断る
    let sql = format!("SELECT * INTO [Text;HDR=Yes;DATABASE={}].[{file}] FROM {}", out_dir.display(), bracket(table));
    let (dst, sql) = (src.to_string_lossy().into_owned(), sql);
    std::thread::spawn(move || com::dump(&dst, &sql)).join().unwrap_or_else(|_| Err("COM の糸が落ちました".into()))?;
    let out = out_dir.join(&file);
    if out.is_file() {
        Ok(out)
    } else {
        Err("CSV が書き出されませんでした".into())
    }
}

#[cfg(not(windows))]
pub fn dump_csv(_: &Path, _: &str, _: &Path) -> Result<PathBuf, String> {
    Err("Windows 以外では Access の COM を使えません".into())
}

/// Windows 以外には Access も COM も無い。
#[cfg(not(windows))]
pub fn com_probe() -> Result<(), String> {
    Err("Windows 以外では Access の COM を使えません".into())
}

/// `accdb` の答え。COM が起こせて、空のテンプレートが置いてあれば使える（テンプレートを複製して書く方式）。
pub fn capability(com: Result<(), String>, template: &str, template_is_file: bool) -> Value {
    match com {
        Err(e) => json!({"ok": false, "detail": format!("ACCESS の COM 利用不可: {e}")}),
        Ok(()) if template_is_file => json!({"ok": true, "detail": format!("テンプレート方式: {template}")}),
        Ok(()) => json!({"ok": false, "detail": format!("ACCDBテンプレート未配置: {template}")}),
    }
}

/// 出力の形式ごとの使える・使えない（`GET /api/output-capabilities` の本文）。SQLite・CSV・TXT・XLSX は exe が内蔵で書くので常に使える。
pub fn capabilities(accdb: Value) -> Value {
    // 並びは Flask の jsonify と同じ（キーの名前順）
    json!({
        "accdb": accdb,
        "csv": {"ok": true, "detail": "内蔵"},
        "parquet": {"ok": true, "detail": "内蔵（Parquet を直接書く）"},
        "sqlite3": {"ok": true, "detail": "内蔵（SQLite）"},
        "txt": {"ok": true, "detail": "内蔵"},
        "xlsx": {"ok": true, "detail": "内蔵（ZIP/XML を直接書く）"},
    })
}

/// GET /api/output-capabilities
pub(crate) fn get_capabilities(core: &Core, _: &Ask, _: &[String]) -> Reply {
    answer(core).unwrap_or_else(|_| Reply::pass())
}

fn answer(core: &Core) -> R<Reply> {
    let c = config::read(core)?;
    let b = core.bases().ok_or(Pass)?;
    // 設定の値が文字でないときの Python の動きは決まらない（resolve_path が落ちる）ので回す
    let raw = match c.get("accdb_template") {
        None => r".\assets\empty.accdb".to_string(),
        Some(Value::String(s)) => s.clone(),
        Some(_) => return Err(Pass),
    };
    let com = com_probe();
    let (template, is_file) = if com.is_ok() {
        let t = b.resolve_path(Some(&raw), None);
        let f = std::fs::metadata(Path::new(&t)).map(|m| m.is_file()).unwrap_or(false);
        (t, f)
    } else {
        (String::new(), false)
    };
    Ok(Reply::json(200, &capabilities(capability(com, &template, is_file))))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// tests/parity/accdb_types.json … 型の呼び名ごとの、DDL の型と schema.ini の型。Python の側（tests/test_rust_accdb.py）が同じ表を自分の関数と比べる。
    const GOLDEN: &str = include_str!("../../../tests/parity/accdb_types.json");

    #[test]
    fn types_follow_the_golden_table() {
        let g: Value = serde_json::from_str(GOLDEN).unwrap();
        for row in g["types"].as_array().unwrap() {
            let input = &row[0];
            let v = if input.is_null() { None } else { Some(input) };
            assert_eq!(column_type(v), row[1].as_str().unwrap(), "DDL の型 {input}");
            assert_eq!(schema_type(v), row[2].as_str().unwrap(), "schema.ini の型 {input}");
        }
    }

    #[test]
    fn ddl_and_schema_lines() {
        let types: Map<String, Value> = serde_json::from_value(json!({"件数": "integer", "日時": "datetime", "x]y": "numeric"})).unwrap();
        let hs: Vec<String> = ["件数", "日時", "x]y", "名前"].iter().map(|s| s.to_string()).collect();
        assert_eq!(
            create_table_sql("表]1", &hs, &types),
            "CREATE TABLE [表]]1] ([件数] LONG, [日時] DATETIME, [x]]y] DOUBLE, [名前] LONGTEXT)"
        );
        assert_eq!(schema_line(2, "a\"b", Some(&json!("date"))), "Col2=\"a\"\"b\" DateTime");
    }

    #[test]
    fn capability_follows_com_and_template() {
        assert_eq!(capability(Ok(()), "C:\\t.accdb", true), json!({"ok": true, "detail": "テンプレート方式: C:\\t.accdb"}));
        assert_eq!(capability(Ok(()), "C:\\t.accdb", false)["ok"], json!(false));
        assert!(capability(Ok(()), "C:\\t.accdb", false)["detail"].as_str().unwrap().starts_with("ACCDBテンプレート未配置"));
        assert_eq!(capability(Err("x".into()), "", true)["ok"], json!(false));
        let all = capabilities(json!({"ok": false}));
        assert_eq!(all.as_object().unwrap().keys().cloned().collect::<Vec<_>>(), ["accdb", "csv", "parquet", "sqlite3", "txt", "xlsx"]);
    }

    fn sample() -> (Vec<String>, Vec<Vec<String>>, Vec<&'static str>) {
        let hs: Vec<String> = ["件数", "日時", "名前", "数値"].iter().map(|s| s.to_string()).collect();
        let body: Vec<Vec<String>> = vec![
            vec!["1".into(), "2026-12-10 09:05:07".into(), "東京, \"A\"".into(), "1.5".into()],
            vec!["".into(), "".into(), "x\ny".into(), "".into()],
            vec!["-3".into(), "2026-01-02 00:00:00".into(), "髙".into(), "2".into()],
        ];
        (hs, body, vec!["integer", "datetime", "text", "numeric"])
    }

    #[test]
    fn bulk_files_follow_python() {
        let (hs, body, kinds) = sample();
        let csv = String::from_utf8(crate::navi::cp932_decode(&bulk_csv(&hs, &body).unwrap()).into_bytes()).unwrap();
        assert!(csv.starts_with("件数,日時,名前,数値\r\n1,2026-12-10 09:05:07,\"東京, \"\"A\"\"\",1.5\r\n,,\"x\ny\",\r\n"));
        let ini = crate::navi::cp932_decode(&schema_ini(&hs, &kinds).unwrap());
        assert_eq!(
            ini,
            "[bulk.csv]\r\nFormat=CSVDelimited\r\nColNameHeader=True\r\nCharacterSet=932\r\nMaxScanRows=0\r\nDateTimeFormat=yyyy-mm-dd hh:nn:ss\r\n\
             Col1=\"件数\" Long\r\nCol2=\"日時\" DateTime\r\nCol3=\"名前\" LongChar\r\nCol4=\"数値\" Double\r\n"
        );
        // 日付の列が無ければ DateTimeFormat の行は出ない
        let ini = crate::navi::cp932_decode(&schema_ini(&hs[..1], &["text"]).unwrap());
        assert!(!ini.contains("DateTimeFormat"));
        // cp932 で書けない字は断る
        assert!(bulk_csv(&["a".into()], &[vec!["😀".into()]]).is_err());
    }

    #[test]
    fn sql_pieces() {
        let (hs, _, kinds) = sample();
        assert_eq!(
            create_table_sql_by_kind("仕掛", &hs, &kinds),
            "CREATE TABLE [仕掛] ([件数] LONG, [日時] DATETIME, [名前] LONGTEXT, [数値] DOUBLE)"
        );
        assert_eq!(
            insert_select_sql("表]1", "C:\\tmp\\a_bulk"),
            "INSERT INTO [表]]1] SELECT * FROM [Text;DATABASE=C:\\tmp\\a_bulk;HDR=Yes].[bulk#csv]"
        );
        assert_eq!(count_sql("t"), "SELECT COUNT(*) AS C FROM [t]");
        assert_eq!(bulk_dir_of(Path::new("C:\\out\\a.accdb")), PathBuf::from("C:\\out\\a_bulk"));
    }

    #[test]
    fn template_is_checked_with_the_same_words() {
        let dir = std::env::temp_dir().join(format!("accdb-tpl-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let missing = dir.join("no.accdb");
        assert!(check_template(&missing).unwrap_err().starts_with("ACCDB空テンプレートがありません: "));
        let wrong = dir.join("t.txt");
        std::fs::write(&wrong, b"x").unwrap();
        assert!(check_template(&wrong).unwrap_err().starts_with("ACCDBテンプレートの拡張子が不正です: "));
        let empty = dir.join("e.accdb");
        std::fs::write(&empty, b"").unwrap();
        assert!(check_template(&empty).unwrap_err().starts_with("ACCDBテンプレートが空ファイルです: "));
        let ok = dir.join("ok.accdb");
        std::fs::write(&ok, b"x").unwrap();
        assert!(check_template(&ok).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(not(windows))]
    #[test]
    fn writing_fails_off_windows_and_leaves_nothing() {
        let (hs, body, kinds) = sample();
        let dir = std::env::temp_dir().join(format!("accdb-w-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let tpl = dir.join("t.accdb");
        std::fs::write(&tpl, b"x").unwrap();
        let dst = dir.join("o.accdb");
        let e = write(&dst, &tpl, "", &hs, &body, &kinds).unwrap_err();
        assert!(e.starts_with("ACCESS(accdb)出力に失敗しました: "), "{e}");
        assert!(!dst.exists());
        assert!(!bulk_dir_of(&dst).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Windows の実物（ACE の OLEDB）で、表を作って一括で取り込めるか。ACE が入っていない環境では、入っていないことを書いて抜ける
    /// （Windows の CI ランナーに ACE があるかは、この行の出力で分かる）。ACE があって失敗したら、本当の失敗。
    #[cfg(windows)]
    #[test]
    fn ace_roundtrip() {
        let tpl = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/empty.accdb");
        if let Err(e) = com_probe() {
            eprintln!("ACE_ROUNDTRIP skipped: {e}");
            return;
        }
        let (hs, body, kinds) = sample();
        let dir = std::env::temp_dir().join(format!("accdb-ace-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let dst = dir.join("out.accdb");
        match write(&dst, &tpl, "テスト表", &hs, &body, &kinds) {
            Ok(n) => {
                eprintln!("ACE_ROUNDTRIP ok rows={n} size={}", std::fs::metadata(&dst).map(|m| m.len()).unwrap_or(0));
                assert_eq!(n, body.len());
            }
            Err(e) if e.contains("ADO 接続に失敗") => eprintln!("ACE_ROUNDTRIP skipped: ACE の OLEDB が無い: {e}"),
            Err(e) => panic!("ACE_ROUNDTRIP failed: {e}"),
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ---- COM の呼び方と流れ（偽の ADO で、Linux でも確かめる） ----

    /// 呼ばれた順の記録と、指定した文での失敗を返す偽の ADO。
    struct Fake {
        calls: Vec<String>,
        /// この文字で始まる接続／文は失敗させる（接続は provider 名、文は SQL の先頭）。
        fail_on: Vec<(&'static str, AdoError)>,
        count: i64,
    }

    impl Fake {
        fn new(count: i64) -> Fake {
            Fake { calls: vec![], fail_on: vec![], count }
        }

        fn check(&self, what: &str) -> Result<(), AdoError> {
            match self.fail_on.iter().find(|(p, _)| what.contains(p)) {
                Some((_, e)) => Err(e.clone()),
                None => Ok(()),
            }
        }
    }

    impl Ado for Fake {
        fn open(&mut self, cs: &str) -> Result<(), AdoError> {
            self.calls.push(format!("open {cs}"));
            self.check(cs)
        }

        fn execute(&mut self, sql: &str) -> Result<(), AdoError> {
            self.calls.push(format!("execute {sql}"));
            self.check(sql)
        }

        fn count(&mut self, sql: &str) -> Result<i64, AdoError> {
            self.calls.push(format!("count {sql}"));
            self.check(sql).map(|_| self.count)
        }

        fn close(&mut self) {
            self.calls.push("close".into());
        }
    }

    fn steps() -> Steps {
        steps_with(Progress::new())
    }

    fn steps_with(progress: Arc<Progress>) -> Steps {
        let (hs, _, kinds) = sample();
        Steps {
            dst: "C:\\out\\a.accdb".into(),
            drop: "DROP TABLE [仕掛]".into(),
            create: create_table_sql_by_kind("仕掛", &hs, &kinds),
            insert: insert_select_sql("仕掛", "C:\\out\\a_bulk"),
            count: count_sql("仕掛"),
            columns: hs.len(),
            table_raw: "仕掛".into(),
            bulk_csv: "C:\\out\\a_bulk\\bulk.csv".into(),
            expected: 3,
            progress,
        }
    }

    fn env() -> Env {
        Env {
            process_bits: 64,
            registered: vec![
                ("Microsoft.ACE.OLEDB.16.0".into(), false),
                ("Microsoft.ACE.OLEDB.12.0".into(), true),
                ("Access.Application".into(), false),
            ],
        }
    }

    fn ado_err(method: &str, hresult: u32, description: &str) -> AdoError {
        AdoError {
            hresult: hresult as i32,
            method: method.into(),
            hresult_text: "例外が発生しました。".into(),
            description: description.into(),
            source: "Microsoft Access Database Engine".into(),
            code: 3251,
            scode: 0x80040E14u32 as i32,
        }
    }

    #[test]
    fn call_shapes_match_what_win32com_sent() {
        // Python の win32com.client.Dispatch は、メソッドも プロパティ取得も許す flags（1|2）で呼ぶ。引数は Open が 1 つ、Execute が 1 つ
        let o = open_call("Provider=P;Data Source=D;Persist Security Info=False;");
        assert_eq!((o.name, o.flags, o.args.len()), ("Open", 3, 1));
        assert_eq!(o.args[0], Arg::Text("Provider=P;Data Source=D;Persist Security Info=False;".into()));
        let e = execute_call("DROP TABLE [t]");
        assert_eq!((e.name, e.flags, e.args), ("Execute", 3, vec![Arg::Text("DROP TABLE [t]".into())]));
        let chain = count_read_chain();
        let names: Vec<_> = chain.iter().map(|c| (c.name, c.args.clone())).collect();
        assert_eq!(names, vec![("Fields", vec![]), ("Item", vec![Arg::Int(0)]), ("Value", vec![])]);
        assert_eq!(
            connection_string("Microsoft.ACE.OLEDB.16.0", "C:\\a b\\x.accdb"),
            "Provider=Microsoft.ACE.OLEDB.16.0;Data Source=C:\\a b\\x.accdb;Persist Security Info=False;"
        );
        assert_eq!(providers(), ["Microsoft.ACE.OLEDB.16.0", "Microsoft.ACE.OLEDB.12.0"]);
    }

    #[test]
    fn steps_run_in_python_order_and_close() {
        let s = steps();
        let mut f = Fake::new(3);
        let mut log = vec![];
        assert_eq!(run_steps(&mut f, &s, &env(), &mut |l| log.push(l)), Ok(3));
        assert_eq!(
            f.calls,
            vec![
                format!("open {}", connection_string("Microsoft.ACE.OLEDB.16.0", &s.dst)),
                format!("execute {}", s.drop),
                format!("execute {}", s.create),
                format!("execute {}", s.insert),
                format!("count {}", s.count),
                "close".to_string()
            ]
        );
        assert!(log.iter().all(|l| !l.contains("bulk#csv") && !l.contains("[件数]")), "SQL 全文は記録しない: {log:?}");
    }

    #[test]
    fn falls_back_to_the_older_provider_and_a_missing_table_on_drop_is_fine() {
        let s = steps();
        let mut f = Fake::new(3);
        f.fail_on.push(("ACE.OLEDB.16.0", ado_err("Open", 0x80004005, "プロバイダが登録されていません")));
        f.fail_on.push(("DROP TABLE", ado_err("Execute", 0x80004005, "表が無い")));
        let mut log = vec![];
        assert_eq!(run_steps(&mut f, &s, &env(), &mut |l| log.push(l)), Ok(3));
        assert!(f.calls[1].contains("ACE.OLEDB.12.0"));
        assert!(log.iter().any(|l| l.starts_with("ACCDB_ADO_DROP_IGNORED")));
    }

    #[test]
    fn each_failing_statement_is_named_with_hresult_and_all_fields() {
        let s = steps();
        for (needle, key) in [("CREATE TABLE", "create"), ("INSERT INTO", "insert"), ("COUNT(*)", "count")] {
            let mut f = Fake::new(3);
            f.fail_on.push((needle, ado_err("Execute", 0x80040E14, "この操作は、このタイプのオブジェクトには実行できません。")));
            let mut log = vec![];
            let e = run_steps(&mut f, &s, &env(), &mut |l| log.push(l)).unwrap_err();
            assert!(e.contains(&format!("[{key}]")), "{e}");
            for want in [
                "0x80040E14",
                "このタイプのオブジェクトには実行できません",
                "Microsoft Access Database Engine",
                "コード 3251",
                "SCODE 0x80040E14",
                "Microsoft.ACE.OLEDB.16.0",
                "64bit",
                "16.0=なし",
                "12.0=あり",
                "4 個",
                "2.196.0",
            ] {
                assert!(e.contains(want), "{key}: {want} が無い: {e}");
            }
            assert!(!e.contains("[件数]") && !e.contains("bulk#csv") && !e.contains("SELECT *"), "SQL 全文は出さない: {e}");
            let l = log.iter().find(|l| l.starts_with("ACCDB_ADO_FAILED")).expect("app.log の行");
            assert!(l.contains(&format!("stage={key}")) && l.contains("0x80040E14") && l.contains("columns=4"), "{l}");
            assert_eq!(f.calls.last().map(String::as_str), Some("close"), "失敗しても閉じる");
        }
    }

    #[test]
    fn empty_description_is_shown_as_blank_not_hidden() {
        let e = ado_err("Execute", 0x80020009, "");
        assert!(e.detail().contains("説明 なし") && e.detail().contains("0x80020009"), "{}", e.detail());
    }

    #[test]
    fn open_failure_lists_every_provider() {
        let s = steps();
        let mut f = Fake::new(0);
        f.fail_on.push(("ACE.OLEDB", ado_err("Open", 0x80004005, "プロバイダが見つかりません")));
        let mut log = vec![];
        let e = run_steps(&mut f, &s, &env(), &mut |l| log.push(l)).unwrap_err();
        assert!(e.starts_with("ADO 接続に失敗") && e.contains("16.0") && e.contains("12.0") && e.contains("64bit"), "{e}");
        assert_eq!(f.calls.len(), 2, "接続だけ。表は触らない");
        assert_eq!(log.iter().filter(|l| l.starts_with("ACCDB_ADO_FAILED")).count(), 2, "{log:?}");
    }

    #[test]
    fn sql_escapes_brackets_and_keeps_japanese_names() {
        let hs: Vec<String> = ["列]1", "日本語 列", "a'b"].iter().map(|s| s.to_string()).collect();
        assert_eq!(
            create_table_sql_by_kind("表]]x", &hs, &["text", "integer", "datetime"]),
            "CREATE TABLE [表]]]]x] ([列]]1] LONGTEXT, [日本語 列] LONG, [a'b] DATETIME)"
        );
        assert_eq!(
            insert_select_sql("t", "C:\\出力 先\\a_bulk"),
            "INSERT INTO [t] SELECT * FROM [Text;DATABASE=C:\\出力 先\\a_bulk;HDR=Yes].[bulk#csv]"
        );
    }

    #[cfg(not(windows))]
    #[test]
    fn no_com_off_windows() {
        assert!(com_probe().is_err());
    }

    // ---- DAO の道（偽の DAO で、Linux でも呼ぶ順・引数・後始末・後退を確かめる） ----

    use std::cell::RefCell;
    use std::rc::Rc;

    fn show(on: Node, c: &Call) -> String {
        let args: Vec<String> = c
            .args
            .iter()
            .map(|a| match a {
                Arg::Text(t) => format!("Text({t:?})"),
                Arg::Int(n) => format!("Int({n})"),
                Arg::Bool(b) => format!("Bool({b})"),
                Arg::Null => "Null".to_string(),
            })
            .collect();
        format!("{on:?}.{}[{}]({})", c.name, c.flags, args.join(", "))
    }

    /// 呼ばれた順の記録を残す偽の DAO。置いていない物への呼び出しは、本物と同じく失敗する（記録しない）。
    #[derive(Default)]
    struct FakeDao {
        calls: Vec<String>,
        present: [bool; 5],
        /// この呼び出し名のとき失敗させる。
        fail_on: Vec<(&'static str, AdoError)>,
        start_error: Option<AdoError>,
        count: i64,
        /// 変換エラーの表の行数（None なら、その表は無い）。
        error_rows: Option<i64>,
        /// いま開いている Recordset が変換エラーの表か。
        on_errors: bool,
    }

    impl Dao for FakeDao {
        fn start(&mut self) -> Result<(), AdoError> {
            if let Some(e) = &self.start_error {
                return Err(e.clone());
            }
            self.calls.push("start".into());
            self.present[Node::App as usize] = true;
            Ok(())
        }

        fn invoke(&mut self, on: Node, c: &Call, into: Option<Node>) -> Result<Option<i64>, AdoError> {
            if !self.present[on as usize] {
                return Err(ado_err(c.name, 0x80070057, "物が無い"));
            }
            self.calls.push(show(on, c));
            if let Some((_, e)) = self.fail_on.iter().find(|(n, _)| *n == c.name) {
                return Err(e.clone());
            }
            if c.name == "OpenRecordset" {
                let about_errors =
                    matches!(c.args.first(), Some(Arg::Text(t)) if t.contains("_インポートエラー") || t.contains("_ImportErrors"));
                let english = matches!(c.args.first(), Some(Arg::Text(t)) if t.contains("_ImportErrors"));
                self.on_errors = about_errors;
                if about_errors && (self.error_rows.is_none() || english) {
                    return Err(ado_err("OpenRecordset", 0x80040E37, "表がありません"));
                }
            }
            if let Some(n) = into {
                self.present[n as usize] = true;
                return Ok(None);
            }
            Ok(match c.name {
                "Value" if self.on_errors => self.error_rows,
                "Value" => Some(self.count),
                "hWndAccessApp" => Some(1234),
                _ => None,
            })
        }

        fn release(&mut self, n: Node) {
            if self.present[n as usize] {
                self.present[n as usize] = false;
                self.calls.push(format!("release {n:?}"));
            }
        }
    }

    /// 偽の ADO を、後から記録を見られるように共有する。
    struct SharedAdo(Rc<RefCell<Fake>>);

    impl Ado for SharedAdo {
        fn open(&mut self, cs: &str) -> Result<(), AdoError> {
            self.0.borrow_mut().open(cs)
        }

        fn execute(&mut self, sql: &str) -> Result<(), AdoError> {
            self.0.borrow_mut().execute(sql)
        }

        fn count(&mut self, sql: &str) -> Result<i64, AdoError> {
            self.0.borrow_mut().count(sql)
        }

        fn close(&mut self) {
            self.0.borrow_mut().close()
        }
    }

    /// (結果, DAO の記録, ADO の記録, ログ)。
    type Ran = (Result<i64, String>, Vec<String>, Rc<RefCell<Fake>>, Vec<String>);

    /// DAO の道を流し、結果と記録を返す。
    fn run_with(way: Way, dao: &mut FakeDao, ado: Fake) -> Ran {
        let s = steps();
        let shared = Rc::new(RefCell::new(ado));
        let made = Rc::clone(&shared);
        let mut make = move || -> Result<Box<dyn Ado>, AdoError> { Ok(Box::new(SharedAdo(Rc::clone(&made)))) };
        let mut log = vec![];
        let r = run_ways(way, &s, &env(), dao, &mut make, &mut |l| log.push(l));
        (r, dao.calls.clone(), shared, log)
    }

    /// Python（app.py の accdb の枝）の呼び出しを 1 行ずつ書き写した期待値。
    ///   DispatchEx('Access.Application') / access_app.Visible=False / access_app.AutomationSecurity=3 / access_app.OpenCurrentDatabase(dst)
    ///   current_db=access_app.CurrentDb() / current_db.Execute(DROP) / current_db.Execute(CREATE)
    ///   access_app.DoCmd.TransferText(0,None,table_raw,bulk_csv,True) / current_db.OpenRecordset(COUNT) / dao_rs.Fields(0).Value / dao_rs.Close()
    ///   access_app.hWndAccessApp / current_db.Close() / access_app.CloseCurrentDatabase() / access_app.Quit(2)
    fn python_dao_calls() -> Vec<String> {
        let s = steps();
        let g: Value = serde_json::from_str(include_str!("../../../tests/parity/accdb_dao_calls.json")).unwrap();
        g["calls"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c.as_str().unwrap().replace("<DROP>", &s.drop).replace("<CREATE>", &s.create))
            .collect()
    }

    #[test]
    fn dao_calls_match_the_python_path_exactly() {
        let mut dao = FakeDao { count: 3, ..FakeDao::default() };
        let (r, calls, ado, log) = run_with(Way::Auto, &mut dao, Fake::new(3));
        assert_eq!(r, Ok(3));
        assert_eq!(calls, python_dao_calls());
        assert!(ado.borrow().calls.is_empty(), "DAO が通れば ADO は触らない");
        assert!(log.iter().any(|l| l == "ACCDB_WAY way=dao rows=3"), "{log:?}");
        assert!(log.iter().any(|l| l == "ACCDB_ACCESS_PROCESS hwnd=1234 pid=0"), "{log:?}");
        assert!(log.iter().all(|l| !l.contains("[件数]") && !l.contains("bulk#csv")), "SQL 全文は記録しない: {log:?}");
    }

    #[test]
    fn import_error_table_makes_the_output_fail_without_falling_back() {
        let mut dao = FakeDao { count: 3, error_rows: Some(4), ..FakeDao::default() };
        let (r, calls, ado, log) = run_with(Way::Auto, &mut dao, Fake::new(3));
        let e = r.expect_err("変換エラーの表があれば成功にしない");
        assert!(e.contains("4 行の型変換エラー") && e.contains("bulk_インポートエラー") && e.contains("次にすること"), "{e}");
        assert!(ado.borrow().calls.is_empty(), "ADO へ後退しない（黙って空になりうる）");
        assert!(calls.iter().any(|c| c == "App.Quit[3](Int(2))"), "Access を終わらせる: {calls:?}");
        assert!(!calls.iter().any(|c| c.contains("CloseCurrentDatabase")), "{calls:?}");
        assert_eq!(calls.last().map(String::as_str), Some("release App"));
        assert!(log.iter().any(|l| l == "ACCDB_IMPORT_ERRORS table=bulk_インポートエラー rows=4 expected=3"), "{log:?}");
        assert_eq!(log.iter().filter(|l| l.starts_with("ACCDB_IMPORT_ERROR_ROW")).count(), 4, "{log:?}");
        assert!(log.iter().all(|l| !l.contains("ACCDB_FALLBACK")), "{log:?}");
        assert!(!calls.iter().any(|c| c.contains("SELECT COUNT(*) AS C FROM [仕掛]")), "件数検査まで進まない: {calls:?}");
    }

    #[test]
    fn an_empty_import_error_table_is_not_an_error() {
        let mut dao = FakeDao { count: 3, error_rows: Some(0), ..FakeDao::default() };
        let (r, _, _, _) = run_with(Way::Auto, &mut dao, Fake::new(3));
        assert_eq!(r, Ok(3));
    }

    #[test]
    fn import_error_table_names() {
        assert_eq!(import_error_tables("C:\\out\\a_bulk\\bulk.csv"), ["bulk_インポートエラー", "bulk_ImportErrors"]);
        assert_eq!(import_error_tables("/x/y/bulk.csv"), ["bulk_インポートエラー", "bulk_ImportErrors"]);
    }

    #[test]
    fn value_classes_never_show_the_value() {
        for (v, want) in [
            ("", "empty"),
            ("12", "int:len2"),
            ("-3", "int:len2"),
            ("007", "digits0:len3"),
            ("1.5", "dec:len3"),
            ("2026-12-10", "date"),
            ("2026-12-10 09:05:07", "datetime"),
            ("abc", "text:len3:a"),
            ("東京", "text:len2:w"),
            ("😀", "text:len1:x"),
            ("a,b", "text:len3:as"),
            ("1,234", "text:len5:asn"),
        ] {
            assert_eq!(value_class(v), want, "{v}");
        }
        assert!(!value_class("secret-name").contains("secret"));
    }

    #[test]
    fn fits_follows_the_access_types() {
        assert!(fits("integer", "2147483647") && fits("integer", "-2147483648") && fits("integer", ""));
        assert!(!fits("integer", "2147483648") && !fits("integer", "1.0") && !fits("integer", "1,234") && !fits("integer", "abc"));
        assert!(fits("numeric", "1.5") && fits("real", "-3") && fits("numeric", "1e5"));
        assert!(!fits("numeric", "1,5") && !fits("numeric", "inf") && !fits("numeric", "abc") && !fits("numeric", "NaN"));
        assert!(fits("datetime", "2026-12-10 09:05:07") && !fits("datetime", "2026-12-10") && !fits("date", "2026/12/10"));
        assert!(fits("text", "anything,\"x\""));
    }

    #[test]
    fn diagnostic_lines_have_no_business_names_or_values() {
        let kinds = ["text", "integer", "date"];
        assert_eq!(ddl_line(&kinds), "ACCDB_DDL columns=3 types=[1:LONGTEXT,2:LONG,3:DATETIME]");
        let body = vec![
            vec!["顧客A".to_string(), "12".into(), "2026-12-10".into()],
            vec!["x".into(), "abc".into(), "2026-12-10 01:02:03".into()],
            vec!["y".into(), "99999999999".into(), "".into()],
        ];
        let sample = sample_lines(&body);
        assert_eq!(sample[0], "ACCDB_SAMPLE row=1 cells=[1:text:len3:w,2:int:len2,3:date]");
        let mis = misfit_lines(&kinds, &body);
        assert_eq!(
            mis,
            [
                "ACCDB_TYPE_MISFIT col=2 type=LONG cells=2 first_row=2 first_class=text:len3:a",
                "ACCDB_TYPE_MISFIT col=3 type=DATETIME cells=1 first_row=1 first_class=date"
            ]
        );
        assert_eq!(date_only_cells(&kinds, &body), 1);
        for l in sample.iter().chain(mis.iter()) {
            assert!(!l.contains("顧客") && !l.contains("99999999999"), "{l}");
        }
    }

    #[test]
    fn dao_call_shapes() {
        let v = dao_visible_call();
        assert_eq!((v.name, v.flags, v.args), ("Visible", 4, vec![Arg::Bool(false)]));
        let a = dao_security_call();
        assert_eq!((a.name, a.flags, a.args), ("AutomationSecurity", 4, vec![Arg::Int(3)]));
        let t = dao_transfer_call("表]x", "C:\\a\\bulk.csv");
        assert_eq!(t.flags, 3);
        assert_eq!(t.args, vec![Arg::Int(0), Arg::Null, Arg::Text("表]x".into()), Arg::Text("C:\\a\\bulk.csv".into()), Arg::Bool(true)]);
        assert_eq!(dao_quit_call().args, vec![Arg::Int(2)]);
        assert_eq!(dao_count_read_chain()[0].args, vec![Arg::Int(0)]);
    }

    #[test]
    fn dao_failure_quits_access_and_releases_everything() {
        // 失敗させる呼び出し → その後に Access を終わらせ、参照を手放すこと。CloseCurrentDatabase は通らない
        for name in ["Visible", "OpenCurrentDatabase", "CurrentDb", "DoCmd", "TransferText", "OpenRecordset", "Fields", "Value"] {
            let mut dao = FakeDao { count: 3, ..FakeDao::default() };
            dao.fail_on.push((name, ado_err(name, 0x80040E14, "この操作は、このタイプのオブジェクトには実行できません。")));
            let (r, calls, ado, log) = run_with(Way::Auto, &mut dao, Fake::new(3));
            assert_eq!(r, Ok(3), "{name}: ADO へ後退して通る");
            assert!(calls.iter().any(|c| c == "App.Quit[3](Int(2))"), "{name}: Access を終わらせる: {calls:?}");
            assert!(!calls.iter().any(|c| c.contains("CloseCurrentDatabase")), "{name}: {calls:?}");
            assert_eq!(calls.last().map(String::as_str), Some("release App"), "{name}: 最後に Access の参照を手放す: {calls:?}");
            assert!(dao.present.iter().all(|p| !p), "{name}: 手放していない物がある");
            let quit_at = calls.iter().position(|c| c == "App.Quit[3](Int(2))").unwrap();
            assert!(calls[..quit_at].iter().all(|c| !c.starts_with("release App")), "{name}: 終わらせる前に手放した");
            assert!(log.iter().any(|l| l.starts_with("ACCDB_DAO_FAILED") && l.contains("0x80040E14")), "{name}: {log:?}");
            assert!(log.iter().any(|l| l.starts_with("ACCDB_FALLBACK")), "{name}: {log:?}");
            assert!(!ado.borrow().calls.is_empty(), "{name}: ADO を試す");
        }
        // 表の作成の失敗（Execute が 2 回あるので、CREATE の文だけ失敗させる）
        let mut dao = FakeDao { count: 3, ..FakeDao::default() };
        dao.fail_on.push(("Execute", ado_err("Execute", 0x80040E14, "x")));
        let (r, calls, _, _) = run_with(Way::Auto, &mut dao, Fake::new(3));
        assert_eq!(r, Ok(3));
        assert_eq!(calls.last().map(String::as_str), Some("release App"));
        assert!(calls.iter().any(|c| c == "App.Quit[3](Int(2))"));
    }

    #[test]
    fn an_open_recordset_is_closed_before_quitting_on_failure() {
        let mut dao = FakeDao { count: 3, ..FakeDao::default() };
        dao.fail_on.push(("Value", ado_err("Value", 0x80020009, "x")));
        let (_, calls, _, _) = run_with(Way::Auto, &mut dao, Fake::new(3));
        let close = calls.iter().position(|c| c == "Rs.Close[3]()").expect("Recordset を閉じる");
        let quit = calls.iter().position(|c| c == "App.Quit[3](Int(2))").unwrap();
        assert!(close < quit, "{calls:?}");
    }

    #[test]
    fn a_missing_access_goes_straight_to_ado_and_is_logged() {
        let mut dao = FakeDao {
            count: 3,
            start_error: Some(ado_err("CoCreateInstance(Access.Application)", 0x80040154, "クラスが登録されていません")),
            ..FakeDao::default()
        };
        let (r, calls, ado, log) = run_with(Way::Auto, &mut dao, Fake::new(3));
        assert_eq!(r, Ok(3));
        assert!(calls.is_empty(), "起こせないなら何も呼ばない: {calls:?}");
        assert!(ado.borrow().calls.iter().any(|c| c.starts_with("open ")), "ADO を使う");
        let l = log.iter().find(|l| l.starts_with("ACCDB_DAO_FAILED")).expect("理由を app.log へ");
        assert!(l.contains("stage=start") && l.contains("0x80040154") && l.contains("Access.Application") && l.contains("64bit"), "{l}");
        assert!(log.iter().any(|l| l == "ACCDB_FALLBACK from=DAO to=ADO"));
        assert!(log.iter().any(|l| l == "ACCDB_WAY way=ado rows=3"), "{log:?}");
    }

    #[test]
    fn a_wrong_count_falls_back_like_python() {
        let mut dao = FakeDao { count: 2, ..FakeDao::default() };
        let (r, calls, ado, log) = run_with(Way::Auto, &mut dao, Fake::new(3));
        assert_eq!(r, Ok(3));
        assert!(calls.iter().any(|c| c == "App.Quit[3](Int(2))") && calls.last().map(String::as_str) == Some("release App"));
        assert!(!ado.borrow().calls.is_empty());
        assert!(log.iter().any(|l| l.contains("stage=count_mismatch") && l.contains("expected=3 actual=2")), "{log:?}");
    }

    #[test]
    fn automation_security_and_drop_failures_do_not_stop_the_dao_path() {
        let mut dao = FakeDao { count: 3, ..FakeDao::default() };
        dao.fail_on.push(("AutomationSecurity", ado_err("AutomationSecurity", 0x80020006, "x")));
        let (r, calls, ado, log) = run_with(Way::Auto, &mut dao, Fake::new(3));
        assert_eq!(r, Ok(3));
        assert!(ado.borrow().calls.is_empty());
        assert!(calls.iter().any(|c| c.starts_with("DoCmd.TransferText")));
        assert!(log.iter().any(|l| l.starts_with("ACCDB_DAO_AUTOMATION_SECURITY_UNSET")));
        // DROP（表が無い）の失敗。Execute は DROP も CREATE も同じ名前なので、1 回目だけ失敗させるには別の偽が要る → 文で見分ける
        struct DropFails(FakeDao);
        impl Dao for DropFails {
            fn start(&mut self) -> Result<(), AdoError> {
                self.0.start()
            }
            fn invoke(&mut self, on: Node, c: &Call, into: Option<Node>) -> Result<Option<i64>, AdoError> {
                let r = self.0.invoke(on, c, into);
                if matches!(c.args.first(), Some(Arg::Text(t)) if t.starts_with("DROP TABLE")) {
                    return Err(ado_err("Execute", 0x80004005, "表が無い"));
                }
                r
            }
            fn release(&mut self, n: Node) {
                self.0.release(n)
            }
        }
        let mut d = DropFails(FakeDao { count: 3, ..FakeDao::default() });
        let s = steps();
        let mut log = vec![];
        let mut never = || -> Result<Box<dyn Ado>, AdoError> { panic!("ADO は要らない") };
        assert_eq!(run_ways(Way::Auto, &s, &env(), &mut d, &mut never, &mut |l| log.push(l)), Ok(3));
        assert!(log.iter().any(|l| l.starts_with("ACCDB_DAO_DROP_IGNORED")));
    }

    #[test]
    fn both_paths_failing_reports_both_reasons_with_the_next_step() {
        let mut dao = FakeDao {
            start_error: Some(ado_err("CoCreateInstance(Access.Application)", 0x80040154, "クラスが登録されていません")),
            ..FakeDao::default()
        };
        let mut ado = Fake::new(0);
        ado.fail_on.push(("ACE.OLEDB", ado_err("Open", 0x80004005, "プロバイダが見つかりません")));
        let (r, _, _, log) = run_with(Way::Auto, &mut dao, ado);
        let e = r.unwrap_err();
        for want in [
            "Access 本体の道（DAO）で失敗しました [start]",
            "0x80040154",
            "クラスが登録されていません",
            "次にすること: Microsoft Access（本体、またはランタイム）",
            "退避の ADO（ACE）の道でも失敗しました",
            "ADO 接続に失敗",
            "16.0",
            "12.0",
            "Access.Application=",
            "次にすること: Microsoft Access Database Engine（ACE）",
            "2.196.0",
        ] {
            assert!(e.contains(want), "{want} が無い: {e}");
        }
        assert!(log.iter().any(|l| l.starts_with("ACCDB_DAO_FAILED")) && log.iter().any(|l| l.starts_with("ACCDB_ADO_FAILED")), "{log:?}");
    }

    #[test]
    fn ado_only_never_touches_dao() {
        let mut dao = FakeDao { count: 3, ..FakeDao::default() };
        let (r, calls, ado, log) = run_with(Way::AdoOnly, &mut dao, Fake::new(3));
        assert_eq!(r, Ok(3));
        assert!(calls.is_empty());
        assert!(ado.borrow().calls.len() >= 5);
        assert!(!log.iter().any(|l| l.contains("DAO")), "{log:?}");
        // ADO だけの失敗は、DAO の理由を付けない
        let mut ado = Fake::new(3);
        ado.fail_on.push(("CREATE TABLE", ado_err("Execute", 0x80040E14, "x")));
        let (r, _, _, _) = run_with(Way::AdoOnly, &mut FakeDao::default(), ado);
        assert!(!r.unwrap_err().contains("DAO"));
    }

    #[test]
    fn way_follows_the_environment_variable() {
        assert_eq!(way_from(None), Way::Auto);
        assert_eq!(way_from(Some("")), Way::Auto);
        assert_eq!(way_from(Some("rust")), Way::Auto);
        assert_eq!(way_from(Some(" ADO ")), Way::AdoOnly);
    }

    // ---- 止まったときの守り（偽の Dao・偽の MSACCESS.EXE で、Linux でも確かめる） ----

    /// 指定した呼び出しで止まる偽の DAO（`unblock` に合図が来る〈= Access が終わらされる〉か、送り手が消えるまで戻らない）。
    struct HangDao {
        hang_on: &'static str,
        unblock: mpsc::Receiver<()>,
        present: [bool; 5],
    }

    impl Dao for HangDao {
        fn start(&mut self) -> Result<(), AdoError> {
            self.present[Node::App as usize] = true;
            Ok(())
        }

        fn invoke(&mut self, _: Node, c: &Call, into: Option<Node>) -> Result<Option<i64>, AdoError> {
            if c.name == self.hang_on {
                let _ = self.unblock.recv();
                return Err(ado_err(c.name, 0x800706BA, "RPC サーバーを利用できません"));
            }
            if c.name == "OpenRecordset"
                && matches!(c.args.first(), Some(Arg::Text(t)) if t.contains("インポートエラー") || t.contains("ImportErrors"))
            {
                return Err(ado_err("OpenRecordset", 0x80040E37, "表がありません"));
            }
            if let Some(n) = into {
                self.present[n as usize] = true;
                return Ok(None);
            }
            Ok(match c.name {
                "Value" => Some(3),
                "hWndAccessApp" => Some(1234),
                _ => None,
            })
        }

        fn release(&mut self, n: Node) {
            if self.hang_on == "release" && n == Node::App {
                let _ = self.unblock.recv();
            }
            self.present[n as usize] = false;
        }
    }

    /// 偽の MSACCESS.EXE の一覧。`terminate` が来たら（`unblock` があれば）止まっている呼び出しを戻す。
    struct FakeProcs {
        listed: Option<Vec<u32>>,
        killed: Mutex<Vec<u32>>,
        unblock: Mutex<Option<mpsc::Sender<()>>>,
    }

    impl Procs for FakeProcs {
        fn access_pids(&self) -> Option<Vec<u32>> {
            self.listed.clone()
        }

        fn terminate(&self, pid: u32) -> bool {
            self.killed.lock().unwrap().push(pid);
            if let Some(tx) = self.unblock.lock().unwrap().as_ref() {
                let _ = tx.send(());
            }
            true
        }
    }

    fn quick() -> Limits {
        Limits {
            call: Duration::from_millis(40),
            total: Duration::from_millis(400),
            grace: Duration::from_millis(80),
            tick: Duration::from_millis(5),
            settle: Duration::from_millis(30),
            post: Duration::from_millis(40),
        }
    }

    /// 止まる DAO を見張りの下で流す。→ (結果, 終わらせた番号, ログ, 送り手〈放すまで止まったままにする〉)。
    fn hang_run(
        hang_on: &'static str,
        limits: Limits,
        listed: Option<Vec<u32>>,
        before: Option<Vec<u32>>,
        kill_unblocks: bool,
    ) -> (Result<i64, String>, Vec<u32>, Vec<String>, mpsc::Sender<()>) {
        let (tx, rx) = mpsc::channel();
        let procs = Arc::new(FakeProcs {
            listed,
            killed: Mutex::new(vec![]),
            unblock: Mutex::new(if kill_unblocks { Some(tx.clone()) } else { None }),
        });
        let progress = Progress::new();
        let s = steps_with(Arc::clone(&progress));
        let log = Mutex::new(Vec::<String>::new());
        let as_procs: Arc<dyn Procs> = procs.clone();
        let r = supervise(&progress, &limits, &as_procs, before.as_deref(), &|l| log.lock().unwrap().push(l), move |tx_result| {
            let mut dao = HangDao { hang_on, unblock: rx, present: [false; 5] };
            let mut make = || -> Result<Box<dyn Ado>, AdoError> { Err(ado_err("create", 1, "ADO に落ちた")) };
            let r = run_ways(Way::Auto, &s, &env(), &mut dao, &mut make, &mut |_| {});
            let _ = tx_result.send(r);
        });
        let killed = procs.killed.lock().unwrap().clone();
        let log = log.lock().unwrap().clone();
        (r, killed, log, tx)
    }

    #[test]
    fn limits_are_a_multiple_of_the_usual_twenty_seconds() {
        let l = Limits::standard();
        assert_eq!((l.call.as_secs(), l.total.as_secs()), (120, 600));
        assert_eq!(span_text(l.total), "10 分");
        assert_eq!(span_text(Duration::from_secs(90)), "90 秒");
    }

    #[test]
    fn a_stuck_call_is_cut_and_names_the_stage_without_falling_back_to_ado() {
        let (r, killed, log, _tx) = hang_run("OpenCurrentDatabase", quick(), Some(vec![100, 200]), Some(vec![100]), true);
        let e = r.unwrap_err();
        assert!(e.contains("段「open」") && e.contains("Access を終了させました"), "{e}");
        assert!(!e.contains("ADO に落ちた"), "打ち切ったあとは ADO で待たせない: {e}");
        assert_eq!(killed, vec![200], "自分が起こした分（前に無かった物）だけ終わらせる");
        assert!(log.iter().any(|l| l.starts_with("ACCDB_TIMEOUT stage=open ")), "{log:?}");
    }

    #[test]
    fn the_transfer_stage_is_bounded_only_by_the_total_limit() {
        let t = Instant::now();
        let (r, killed, log, _tx) = hang_run("TransferText", quick(), Some(vec![7]), Some(vec![]), true);
        assert!(t.elapsed() >= Duration::from_millis(400), "1 呼び出しの上限では切らない: {:?}", t.elapsed());
        let e = r.unwrap_err();
        assert!(e.contains("終わりませんでした（止まった段: transfer）"), "{e}");
        assert_eq!(killed, vec![7]);
        assert!(log.iter().any(|l| l.starts_with("ACCDB_TIMEOUT stage=transfer ")), "{log:?}");
    }

    #[test]
    fn the_thread_is_left_behind_when_it_does_not_return_after_the_kill() {
        let (r, killed, log, tx) = hang_run("Quit", quick(), Some(vec![9]), Some(vec![]), false);
        assert!(r.unwrap_err().contains("段「quit」"));
        assert_eq!(killed, vec![9]);
        assert!(log.iter().any(|l| l.starts_with("ACCDB_ABANDON stage=quit")), "{log:?}");
        drop(tx);
    }

    #[test]
    fn nothing_is_killed_when_the_earlier_list_is_unknown() {
        let (r, killed, log, _tx) = hang_run("OpenCurrentDatabase", quick(), Some(vec![1, 2]), None, true);
        assert!(r.unwrap_err().contains("段「open」"));
        assert!(killed.is_empty(), "前の様子が分からなければ、利用者の Access かもしれない");
        assert!(log.iter().any(|l| l.starts_with("ACCDB_ACCESS_LEFTOVER skipped=")), "{log:?}");
    }

    fn supervise_plain(listed: Vec<u32>, before: Vec<u32>, result: Result<i64, String>) -> (Result<i64, String>, Vec<u32>, Vec<String>) {
        let procs = Arc::new(FakeProcs { listed: Some(listed), killed: Mutex::new(vec![]), unblock: Mutex::new(None) });
        let as_procs: Arc<dyn Procs> = procs.clone();
        let log = Mutex::new(Vec::<String>::new());
        let r = supervise(&Progress::new(), &quick(), &as_procs, Some(&before), &|l| log.lock().unwrap().push(l), move |tx| {
            let _ = tx.send(result);
        });
        let killed = procs.killed.lock().unwrap().clone();
        let log = log.lock().unwrap().clone();
        (r, killed, log)
    }

    #[test]
    fn a_failure_that_leaves_our_access_behind_ends_it_but_not_the_users() {
        let (r, killed, log) = supervise_plain(vec![50, 300], vec![50], Err("失敗".into()));
        assert_eq!(r, Err("失敗".to_string()));
        assert_eq!(killed, vec![300]);
        assert!(log.iter().any(|l| l == "ACCDB_ACCESS_LEFTOVER pid=300 terminated=true"), "{log:?}");
    }

    #[test]
    fn a_success_also_ends_our_access_that_stayed_behind() {
        let (r, killed, log) = supervise_plain(vec![50, 300], vec![50], Ok(3));
        assert_eq!(r, Ok(3));
        assert_eq!(killed, vec![300]);
        assert!(log.iter().any(|l| l == "ACCDB_ACCESS_LEFTOVER pid=300 terminated=true"), "{log:?}");
    }

    #[test]
    fn a_hang_after_quit_still_returns_the_success() {
        // 件数検査・Quit まで済み、そのあとの手放しが止まる（実機で 2.207.0 が 20 分止まった場所）。成功として返し、失敗にも ADO への後退にもしない
        let t = Instant::now();
        let (r, killed, log, _tx) = hang_run("release", quick(), Some(vec![7]), Some(vec![]), false);
        assert_eq!(r, Ok(3), "{log:?}");
        assert!(t.elapsed() < Duration::from_millis(390), "全体の上限まで待たない: {:?}", t.elapsed());
        assert_eq!(killed, vec![7]);
        assert!(log.iter().any(|l| l.starts_with("ACCDB_POST_QUIT_TIMEOUT stage=release")), "{log:?}");
    }

    #[test]
    fn a_result_sent_before_a_stuck_cleanup_is_returned_at_once() {
        let procs: Arc<dyn Procs> = Arc::new(FakeProcs { listed: Some(vec![]), killed: Mutex::new(vec![]), unblock: Mutex::new(None) });
        let (hold_tx, hold_rx) = mpsc::channel::<()>();
        let t = Instant::now();
        let r = supervise(&Progress::new(), &quick(), &procs, Some(&[]), &|_| {}, move |tx| {
            let _ = tx.send(Ok(5));
            let _ = hold_rx.recv(); // CoUninitialize が戻らない
        });
        assert_eq!(r, Ok(5));
        assert!(t.elapsed() < Duration::from_millis(300));
        drop(hold_tx);
    }

    #[test]
    fn every_stage_is_logged_with_its_time() {
        let mut dao = FakeDao { count: 3, ..FakeDao::default() };
        let (r, _, _, log) = run_with(Way::Auto, &mut dao, Fake::new(3));
        assert_eq!(r, Ok(3));
        for name in ["start", "visible", "open", "drop", "create", "transfer", "count", "quit", "release"] {
            let begin = log
                .iter()
                .position(|l| *l == format!("ACCDB_STEP_BEGIN name={name}"))
                .unwrap_or_else(|| panic!("{name} の始まり: {log:?}"));
            let end = log
                .iter()
                .position(|l| l.starts_with(&format!("ACCDB_STEP name={name} ms=")) && l.ends_with("ok=true"))
                .unwrap_or_else(|| panic!("{name} の終わり: {log:?}"));
            assert!(begin < end, "{name}");
        }
    }

    #[test]
    fn ole_dates_become_plain_text() {
        for (v, want) in [
            (46024.0, "2026-01-02"),
            (46024.0 + 32707.0 / 86400.0, "2026-01-02 09:05:07"),
            (46_024.999_999, "2026-01-03"),
            (0.0, "00:00:00"),
            (0.5, "12:00:00"),
            (-1.25, "1899-12-29 06:00:00"),
            (2_958_465.0, "9999-12-31"),
        ] {
            assert_eq!(date_text(v), want, "{v}");
        }
        assert_eq!(select_top_sql("在庫]表", 5), "SELECT TOP 5 * FROM [在庫]]表]");
    }

    #[cfg(windows)]
    #[test]
    fn recordset_is_read_through_com() {
        let rows = [["A001", "2026/01/02 09:05:07", "1.5"], ["日本語", "2026/01/03", "-3"], ["空", "", ""]];
        let (headers, got) = com::recordset_round_trip(&rows).unwrap();
        assert_eq!(headers, ["品番", "日付", "数"]);
        assert_eq!(got, [["A001", "2026-01-02 09:05:07", "1.5"], ["日本語", "2026-01-03", "-3"], ["空", "", ""]]);
        assert_eq!(com::recordset_round_trip(&[]).unwrap().1, Vec::<Vec<String>>::new());
    }
}
