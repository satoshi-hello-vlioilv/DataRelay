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

#[cfg(not(windows))]
fn run_ado(_: &Steps) -> Result<i64, String> {
    Err("Windows 以外では Access の COM を使えません".into())
}

/// ADODB を開いて、表を作り、取り込み、件数を数えて返す。専用の糸で COM を初期化し、終わりに片付ける。
#[cfg(windows)]
fn run_ado(s: &Steps) -> Result<i64, String> {
    let steps =
        Steps { dst: s.dst.clone(), drop: s.drop.clone(), create: s.create.clone(), insert: s.insert.clone(), count: s.count.clone() };
    std::thread::spawn(move || com::run(&steps)).join().unwrap_or_else(|_| Err("COM の糸が落ちました".into()))
}

#[cfg(windows)]
mod com {
    //! ADODB を遅延束縛（IDispatch）で呼ぶ薄い層。Python の win32com.client.Dispatch と同じ呼び方。
    use super::{connection_string, providers, Steps};
    use windows::core::{BSTR, GUID, PCWSTR};
    use windows::Win32::System::Com::{
        CLSIDFromProgID, CoCreateInstance, CoInitializeEx, CoUninitialize, IDispatch, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
        DISPATCH_FLAGS, DISPATCH_METHOD, DISPATCH_PROPERTYGET, DISPPARAMS, EXCEPINFO,
    };
    use windows::Win32::System::Variant::VARIANT;

    /// 既定の言語（LOCALE_USER_DEFAULT）。
    const LOCALE_USER: u32 = 0x0400;

    struct Obj(IDispatch);

    impl Obj {
        fn create(prog_id: &str) -> Result<Obj, String> {
            let wide: Vec<u16> = prog_id.encode_utf16().chain(std::iter::once(0)).collect();
            // SAFETY: wide は NUL で終わる。結果は IDispatch として受ける
            unsafe {
                let clsid = CLSIDFromProgID(PCWSTR(wide.as_ptr())).map_err(|e| format!("{prog_id}: {e}"))?;
                CoCreateInstance::<_, IDispatch>(&clsid, None, CLSCTX_INPROC_SERVER).map(Obj).map_err(|e| format!("{prog_id}: {e}"))
            }
        }

        fn invoke(&self, name: &str, flags: DISPATCH_FLAGS, args: &[VARIANT]) -> Result<VARIANT, String> {
            let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
            let mut id = 0i32;
            // SAFETY: 名前の配列は 1 つ、結果の dispid も 1 つ
            unsafe {
                self.0
                    .GetIDsOfNames(&GUID::zeroed(), &PCWSTR(wide.as_ptr()), 1, LOCALE_USER, &mut id)
                    .map_err(|e| format!("{name}: {e}"))?;
            }
            // 引数は後ろから並べる（IDispatch の決まり）
            let mut rev: Vec<VARIANT> = args.iter().rev().cloned().collect();
            let params = DISPPARAMS {
                rgvarg: if rev.is_empty() { std::ptr::null_mut() } else { rev.as_mut_ptr() },
                rgdispidNamedArgs: std::ptr::null_mut(),
                cArgs: rev.len() as u32,
                cNamedArgs: 0,
            };
            let mut result = VARIANT::default();
            let mut excep = EXCEPINFO::default();
            // SAFETY: params の指す配列は rev（この関数の間は生きる）。結果と例外の置き場は自分の物
            let r = unsafe { self.0.Invoke(id, &GUID::zeroed(), LOCALE_USER, flags, &params, Some(&mut result), Some(&mut excep), None) };
            match r {
                Ok(()) => Ok(result),
                Err(e) => {
                    let detail = excep.bstrDescription.to_string();
                    Err(if detail.is_empty() { format!("{name}: {e}") } else { format!("{name}: {detail}") })
                }
            }
        }

        fn call(&self, name: &str, args: &[VARIANT]) -> Result<VARIANT, String> {
            self.invoke(name, DISPATCH_FLAGS(DISPATCH_METHOD.0 | DISPATCH_PROPERTYGET.0), args)
        }

        fn child(&self, name: &str, args: &[VARIANT]) -> Result<Obj, String> {
            let v = self.call(name, args)?;
            IDispatch::try_from(&v).map(Obj).map_err(|e| format!("{name}: {e}"))
        }
    }

    fn text(s: &str) -> VARIANT {
        VARIANT::from(BSTR::from(s))
    }

    /// ACE の新しい順に接続を開く。
    fn open(conn: &Obj, dst: &str) -> Result<(), String> {
        let mut errors: Vec<String> = Vec::new();
        for p in providers() {
            match conn.call("Open", &[text(&connection_string(p, dst))]) {
                Ok(_) => return Ok(()),
                Err(e) => errors.push(format!("{p}: {e}")),
            }
        }
        Err(format!("ADO 接続に失敗: {}", errors.join(" | ")))
    }

    fn run_in_com(s: &Steps) -> Result<i64, String> {
        let conn = Obj::create("ADODB.Connection")?;
        open(&conn, &s.dst)?;
        // 表が無ければ失敗する。それは構わない
        let _ = conn.call("Execute", &[text(&s.drop)]);
        let r = (|| -> Result<i64, String> {
            conn.call("Execute", &[text(&s.create)])?;
            conn.call("Execute", &[text(&s.insert)])?;
            let rs = conn.child("Execute", &[text(&s.count)])?;
            let value = rs.child("Fields", &[])?.child("Item", &[VARIANT::from(0i32)])?.call("Value", &[])?;
            let n = i32::try_from(&value).map_err(|e| format!("件数を読めません: {e}"))?;
            let _ = rs.call("Close", &[]);
            Ok(i64::from(n))
        })();
        let _ = conn.call("Close", &[]);
        r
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
        let conn = Obj::create("ADODB.Connection")?;
        open(&conn, dst)?;
        let r = conn.call("Execute", &[text(sql)]).map(|_| ());
        let _ = conn.call("Close", &[]);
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

    #[cfg(not(windows))]
    #[test]
    fn no_com_off_windows() {
        assert!(com_probe().is_err());
    }
}
