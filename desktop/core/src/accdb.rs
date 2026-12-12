//! ACCESS（.accdb）出力の下準備と、出力の使える・使えないの答え（GET /api/output-capabilities）。
//!
//! ACCESS へ書く作業は、いまは Python の中身が pywin32 の COM で行う（app.py の export_data の accdb の枝）。Python を外すときに出力をなくさないよう、
//! Rust へ移す準備として次の 2 つを、COM から切り離して作る。
//!   ・書き出す中身の決まり（列の型の対応・テーブルを作る DDL・取り込み定義 schema.ini の 1 行）。純粋な関数なので Linux で Python と突き合わせて試験できる。
//!   ・COM の薄い層（`com_probe`。ADODB.Connection を起こせるか）。Windows だけで動く。Linux では「使えません」と答える。
//! COM で Access を起こして書く本体は、まだ Rust に無い（実機・Windows の CI でしか確かめられないので、確かめられる所から入れる）。

use crate::config::{self, Pass};
use crate::http::{Ask, Reply};
use crate::routes::Core;
use serde_json::{json, Map, Value};
use std::path::Path;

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
        assert_eq!(all.as_object().unwrap().keys().cloned().collect::<Vec<_>>(), ["accdb", "csv", "sqlite3", "txt", "xlsx"]);
    }

    #[cfg(not(windows))]
    #[test]
    fn no_com_off_windows() {
        assert!(com_probe().is_err());
    }
}
