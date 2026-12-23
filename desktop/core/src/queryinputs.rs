//! クエリ（Power Query）の対象が読む材料の場所を答えるワーカー（lib/api_worker.py の `query_inputs` の道。navi_mrun.job_inputs に当たる）。
//!
//! 式に書いてある `File.Contents("…")`・`Folder.Files("…")`・`Folder.Contents("…")` の文字を集め、設定の道の決まりで絶対の道にする。
//! 窓の exe を `--navi-worker payload.json` で起こすと、ここへ来る。既定の担当（2.176.0〜）。環境変数 `DATARELAY_QUERY_WORKER=python` を申し出た PC だけ Python のワーカー（逃げ道）。
//! Rust の読み取りが担当しない書き方の式（`DocErr::Unsupported`）は、`unsupported` を立てて返し、親は Python のワーカーへ回す。
use crate::inspectrun::write_atomic;
use crate::mlang::document::{read_queries, DocErr};
use crate::routes::Core;
use crate::{config, masters, paths, pyish};
use serde_json::{json, Map, Value};
use std::path::Path;

/// 式を読めなかったとき・クエリ名の既定（mqueries と同じ）。
const DEFAULT_NAME: &str = "クエリ1";

/// 式を歩いて、場所を書いた文字を集める。→ (ファイル, フォルダー)。node は Node::to_json() の木（Python の tuple の木と同じ並び）。
fn walk(node: &Value, files: &mut Vec<String>, folders: &mut Vec<String>) {
    let Some(arr) = node.as_array() else { return };
    if arr.is_empty() {
        return;
    }
    if arr[0] == json!("call") && arr.len() >= 3 {
        let name = arr[1].as_array().filter(|f| f.first() == Some(&json!("id")) && f.len() >= 2).and_then(|f| f[1].as_str());
        let kind = match name {
            Some("File.Contents") => Some(true),
            Some("Folder.Files") | Some("Folder.Contents") => Some(false),
            _ => None,
        };
        if let Some(is_file) = kind {
            let arg = arr[2].as_array().and_then(|a| a.first()).and_then(Value::as_array);
            if let Some(path) = arg.filter(|c| c.first() == Some(&json!("const"))).and_then(|c| c.get(1)).and_then(Value::as_str) {
                let into = if is_file { &mut *files } else { &mut *folders };
                into.push(path.to_string());
            }
        }
    }
    // 先頭が札（文字）なら Python の tuple（札の次から歩く）、そうでなければ list（全部歩く）
    let from = if arr[0].is_string() { 1 } else { 0 };
    for x in &arr[from..] {
        walk(x, files, folders);
    }
}

/// 式に書いてある場所。式を読めなければ空（MError は握る）。Rust が担当しない式は Err(())。
pub(crate) fn literal_paths(code: &str) -> Result<(Vec<String>, Vec<String>), ()> {
    let (mut files, mut folders) = (Vec::new(), Vec::new());
    match read_queries(code, DEFAULT_NAME) {
        Ok(qs) => qs.iter().for_each(|q| walk(&q.node.to_json(), &mut files, &mut folders)),
        Err(DocErr::Syntax(_)) => {}
        Err(_) => return Err(()),
    }
    Ok((files, folders))
}

/// 式に書いた場所を、絶対の道にする（navi_mrun.resolve_m_path）。
pub(crate) fn place(bases: &paths::Bases, raw: &str) -> String {
    paths::py_path(&bases.resolve_path(Some(&paths::expand(raw)), None))
}

/// 対象が読む材料の場所（navi_mrun.job_inputs）。→ (ファイル, フォルダー)。クエリが無ければ空。
pub fn job_inputs(core: &Core, job: &Map<String, Value>) -> Result<(Vec<String>, Vec<String>), String> {
    let qid = pyish::strip(&pyish::text_or_empty(job.get("query_id"))).to_string();
    if qid.is_empty() {
        return Ok((vec![], vec![]));
    }
    let cfg = config::read(core).map_err(|_| "設定を読めません".to_string())?;
    let list = masters::list(&cfg, "m_queries");
    let Some(q) = list.iter().find(|x| x["id"].as_str() == Some(qid.as_str())) else { return Ok((vec![], vec![])) };
    let (files, folders) = literal_paths(&pyish::text_or_empty(q.get("code"))).map_err(|_| "UNSUPPORTED".to_string())?;
    let bases = core.bases().ok_or_else(|| "基準になる場所が分かりません".to_string())?;
    let resolve = |raw: &String| place(&bases, raw);
    Ok((files.iter().map(resolve).collect(), folders.iter().map(resolve).collect()))
}

/// ワーカーの入り口（payload の `query_inputs`）。→ 終了コード（成功 0・失敗 2）。
pub fn main(core: &Core, payload: &Value, result_path: &Path) -> i32 {
    let job = payload.get("job").and_then(Value::as_object).cloned().unwrap_or_default();
    let (out, code) = match job_inputs(core, &job) {
        Ok((files, folders)) => (json!({"ok": true, "files": files, "folders": folders}), 0),
        Err(e) if e == "UNSUPPORTED" => (json!({"ok": false, "unsupported": true, "error": "Rust では読めない式です"}), 2),
        Err(e) => (json!({"ok": false, "error": e}), 2),
    };
    let _ = write_atomic(result_path, &out);
    code
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(code: &str) -> (Vec<String>, Vec<String>) {
        literal_paths(code).unwrap()
    }

    #[test]
    fn collects_files_and_folders_in_order_of_appearance() {
        let (f, d) = found(
            r#"let a = Csv.Document(File.Contents("C:\a.csv")), b = Folder.Contents("D:\x"), c = Folder.Files("E:\y"), e = File.Contents("F:\z.csv") in a"#,
        );
        assert_eq!(f, vec![r"C:\a.csv".to_string(), r"F:\z.csv".to_string()]);
        assert_eq!(d, vec![r"D:\x".to_string(), r"E:\y".to_string()]);
    }

    #[test]
    fn ignores_non_literal_arguments_and_other_functions() {
        let (f, d) = found(r#"let p = "C:\a.csv", s = File.Contents(p), t = Excel.Workbook(File.Contents(p ), null) in s"#);
        assert!(f.is_empty() && d.is_empty());
        let (f, d) = found(r#"let s = Web.Contents("http://x") in s"#);
        assert!(f.is_empty() && d.is_empty());
    }

    #[test]
    fn unreadable_expression_has_no_inputs_but_is_not_an_error() {
        assert_eq!(found("let a = (1 in a"), (vec![], vec![]));
        assert_eq!(found(""), (vec![], vec![]));
    }

    #[test]
    fn walk_follows_lists_from_the_first_element_and_tuples_after_the_tag() {
        let tree = json!([["call", ["id", "File.Contents"], [["const", "A"]]], ["x", ["call", ["id", "Folder.Files"], [["const", "B"]]]]]);
        let (mut f, mut d) = (vec![], vec![]);
        walk(&tree, &mut f, &mut d);
        assert_eq!((f, d), (vec!["A".to_string()], vec!["B".to_string()]));
    }
}
