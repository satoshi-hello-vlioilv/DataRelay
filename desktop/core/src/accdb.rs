//! ACCESS（.accdb）出力の下準備と、出力の使える・使えないの答え（GET /api/output-capabilities）。
//!
//! ACCESS へ書く作業は、いまは Python の中身が pywin32 の COM で行う（app.py の export_data の accdb の枝）。Python を外すときに出力をなくさないよう、
//! Rust へ移す準備として次の 2 つを、COM から切り離して作る。
//!   ・書き出す中身の決まり（列の型の対応・テーブルを作る DDL・取り込み定義 schema.ini の 1 行）。純粋な関数なので Linux で Python と突き合わせて試験できる。
//!   ・COM の薄い層（`com_probe`。ADODB.Connection を起こせるか）。Windows だけで動く。Linux では「使えません」と答える。
//!
//! 書く本体（`write`。2.153.0）は、既定で使う（2.197.0〜。Python が居ない形でも ACCESS を書けるように切り替えた。実機の ACE では未確認）。環境変数 `DATARELAY_ACCDB=python` と書いた PC だけ、これまでどおり Python が書く（逃げ道）。
//! 流れ: 空のテンプレートを複製 → 取り込み用の bulk.csv と schema.ini を cp932 で書く（Python と同じ中身。純粋な関数なので Linux で突き合わせる）
//!   → ADODB（ACE の OLEDB。16.0 → 12.0）で開き、DROP/CREATE で表を作り、`INSERT INTO … SELECT * FROM [Text;…].[bulk#csv]` で一括で取り込む → 件数を数えて確かめる。
//! Python の既定の道（Access.Application を起こして DoCmd.TransferText）は使わない。起こさずに済むので速く、Access の窓も出ない。
//! Python が失敗したときの退避の道（Recordset.AddNew の 1 行ずつ）も入れない（Jet の SQL は 1 つの文字が 255 字までで、長い文字を行ごとの INSERT では入れられない）。
//! 取り込みで件数が合わなければ、ファイルを消して失敗として返す。Python へ戻すかは、呼ぶ側が決める。

use crate::config::{self, Pass};
use crate::http::{Ask, Reply};
use crate::routes::Core;
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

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

/// ACCESS（.accdb）を書く。→ 書いた行数。失敗したときは出力ファイルを消す。
/// headers・body・kinds は中間データから（export_data と同じ物）。table は対象の「表の名前」（空なら「仕掛」）。
pub fn write(dst: &Path, template: &Path, table: &str, headers: &[String], body: &[Vec<String>], kinds: &[&str]) -> Result<usize, String> {
    check_template(template)?;
    let table = if table.is_empty() { "仕掛" } else { table };
    let bulk_dir = bulk_dir_of(dst);
    let r = (|| -> Result<usize, String> {
        std::fs::copy(template, dst).map_err(|e| e.to_string())?;
        let (a, b) =
            (std::fs::metadata(template).map_err(|e| e.to_string())?.len(), std::fs::metadata(dst).map_err(|e| e.to_string())?.len());
        if a != b {
            return Err("ACCDBテンプレートのコピー検証に失敗しました".into());
        }
        let _ = std::fs::remove_dir_all(&bulk_dir);
        std::fs::create_dir_all(&bulk_dir).map_err(|e| e.to_string())?;
        std::fs::write(bulk_dir.join(BULK_FILE), bulk_csv(headers, body)?).map_err(|e| e.to_string())?;
        std::fs::write(bulk_dir.join("schema.ini"), schema_ini(headers, kinds)?).map_err(|e| e.to_string())?;
        let steps = Steps {
            dst: dst.to_string_lossy().into_owned(),
            drop: format!("DROP TABLE {}", bracket(table)),
            create: create_table_sql_by_kind(table, headers, kinds),
            insert: insert_select_sql(table, &bulk_dir.to_string_lossy()),
            count: count_sql(table),
            columns: headers.len(),
        };
        let actual = run_ado(&steps)?;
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

/// 引数の種類（BSTR の文字か、32 ビット整数）。
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Debug, Clone, PartialEq)]
enum Arg {
    Text(String),
    Int(i32),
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
        match ado.open(&connection_string(p, &s.dst)) {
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
    if let Err(e) = ado.execute(&s.drop) {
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
        ado.execute(&s.create).map_err(|e| fail(Stage::Create, e, log))?;
        ado.execute(&s.insert).map_err(|e| fail(Stage::Insert, e, log))?;
        ado.count(&s.count).map_err(|e| fail(Stage::Count, e, log))
    })();
    ado.close();
    r
}

#[cfg(not(windows))]
fn run_ado(_: &Steps) -> Result<i64, String> {
    Err("Windows 以外では Access の COM を使えません".into())
}

/// ADODB を開いて、表を作り、取り込み、件数を数えて返す。専用の糸で COM を初期化し、終わりに片付ける。
#[cfg(windows)]
fn run_ado(s: &Steps) -> Result<i64, String> {
    let steps = Steps {
        dst: s.dst.clone(),
        drop: s.drop.clone(),
        create: s.create.clone(),
        insert: s.insert.clone(),
        count: s.count.clone(),
        columns: s.columns,
    };
    std::thread::spawn(move || com::run(&steps)).join().unwrap_or_else(|_| Err("COM の糸が落ちました".into()))
}

#[cfg(windows)]
mod com {
    //! ADODB を遅延束縛（IDispatch）で呼ぶ薄い層。Python の win32com.client.Dispatch と同じ呼び方。
    //! 呼び方の形（名前・flags・引数）は、Windows の外でも試験できる `Call` で組み、ここは流すだけ。
    use super::{connection_string, count_read_chain, execute_call, open_call, providers, Ado, AdoError, Arg, Call, Env, Stage, Steps};
    use windows::core::{BSTR, GUID, PCWSTR};
    use windows::Win32::System::Com::{
        CLSIDFromProgID, CoCreateInstance, CoInitializeEx, CoUninitialize, IDispatch, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
        DISPATCH_FLAGS, DISPPARAMS, EXCEPINFO,
    };
    use windows::Win32::System::Variant::VARIANT;

    /// 既定の言語（LOCALE_USER_DEFAULT）。
    const LOCALE_USER: u32 = 0x0400;

    struct Obj(IDispatch);

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    impl Obj {
        fn create(prog_id: &str) -> Result<Obj, AdoError> {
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
                CoCreateInstance::<_, IDispatch>(&clsid, None, CLSCTX_INPROC_SERVER).map(Obj).map_err(err)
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
                })
                .collect();
            let params = DISPPARAMS {
                rgvarg: if rev.is_empty() { std::ptr::null_mut() } else { rev.as_mut_ptr() },
                rgdispidNamedArgs: std::ptr::null_mut(),
                cArgs: rev.len() as u32,
                cNamedArgs: 0,
            };
            let mut result = VARIANT::default();
            let mut excep = EXCEPINFO::default();
            // SAFETY: params の指す配列は rev（この関数の間は生きる）。結果と例外の置き場は自分の物
            let r = unsafe {
                self.0.Invoke(id, &GUID::zeroed(), LOCALE_USER, DISPATCH_FLAGS(c.flags), &params, Some(&mut result), Some(&mut excep), None)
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

    /// この PC の様子（窓のビット数・ACE の登録）。
    fn environment() -> Env {
        let registered = providers()
            .iter()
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

    fn run_in_com(s: &Steps) -> Result<i64, String> {
        let env = environment();
        let conn = Obj::create("ADODB.Connection").map_err(|e| {
            log_line(format!("ACCDB_ADO_FAILED stage=create_object {} {}", e.detail(), env.summary()));
            format!("ADODB.Connection を起こせません: {}。{}。次にすること: この文を報告してください。", e.detail(), env.summary())
        })?;
        let mut ado = ComAdo { conn };
        super::run_steps(&mut ado, s, &env, &mut |l| {
            if l.starts_with("ACCDB_ADO_FAILED") || l.starts_with("ACCDB_ADO_DROP_IGNORED") {
                log_line(l)
            } else {
                crate::applog::write(&crate::paths::local_root(), "INFO", &l)
            }
        })
    }

    pub fn run(s: &Steps) -> Result<i64, String> {
        // SAFETY: この糸で COM を初期化し、COM の物（run_in_com の中で作って手放す）をすべて手放してから片付ける
        unsafe {
            let inited = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
            let r = run_in_com(s);
            if inited {
                CoUninitialize();
            }
            r
        }
    }

    /// 1 本の SQL（SELECT … INTO で CSV へ書き出す）を流す。
    fn dump_in_com(dst: &str, sql: &str) -> Result<(), String> {
        let env = environment();
        let conn = Obj::create("ADODB.Connection").map_err(|e| format!("ADODB.Connection を起こせません: {}", e.detail()))?;
        let mut ado = ComAdo { conn };
        let mut last: Vec<(String, AdoError)> = Vec::new();
        let mut opened = false;
        for p in providers() {
            match ado.open(&connection_string(p, dst)) {
                Ok(()) => {
                    opened = true;
                    break;
                }
                Err(e) => last.push((p.to_string(), e)),
            }
        }
        if !opened {
            return Err(super::open_failure_message(&last, &env, 0));
        }
        let r = ado.execute(sql).map_err(|e| {
            log_line(format!("ACCDB_ADO_FAILED stage={} {} {}", Stage::Dump.key(), e.detail(), env.summary()));
            super::failure_message(Stage::Dump, "", &e, &env, 0)
        });
        ado.close();
        r
    }

    pub fn dump(dst: &str, sql: &str) -> Result<(), String> {
        // SAFETY: run と同じ（この糸で COM を初期化し、COM の物をすべて手放してから片付ける）
        unsafe {
            let inited = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
            let r = dump_in_com(dst, sql);
            if inited {
                CoUninitialize();
            }
            r
        }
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
        let (hs, _, kinds) = sample();
        Steps {
            dst: "C:\\out\\a.accdb".into(),
            drop: "DROP TABLE [仕掛]".into(),
            create: create_table_sql_by_kind("仕掛", &hs, &kinds),
            insert: insert_select_sql("仕掛", "C:\\out\\a_bulk"),
            count: count_sql("仕掛"),
            columns: hs.len(),
        }
    }

    fn env() -> Env {
        Env { process_bits: 64, registered: vec![("Microsoft.ACE.OLEDB.16.0".into(), false), ("Microsoft.ACE.OLEDB.12.0".into(), true)] }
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
        assert_eq!(log.len(), 2);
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
}
