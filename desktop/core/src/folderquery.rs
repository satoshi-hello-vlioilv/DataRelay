//! 「フォルダーから作る」の式の組み立て（2.79.0）。lib/navi_mrun.build_folder_query・lib/navi_web.py の受け口と同じ答えを返す。
//!
//! 書いた式はそのまま画面に出して直せる（ここで作るのは式だけ。実行は貼り付けた式と同じ道を通る）。フォルダーの中身を調べる
//! `/api/m-query/folder` と、見本のファイルの候補を出す `/api/m-query/samples` は、表を読む・評価する段で移す。

use crate::config::Pass;
use crate::http::{Ask, Reply};
use crate::poststeps::m_text;
use crate::{masters, pyish, routes::Core};
use serde_json::{json, Value};

type R<T> = Result<T, Pass>;

const EXTENSIONS: [&str; 2] = [".xlsx", ".xlsm"];

/// 末尾に区切りが無ければ足す（navi_mrun._folder_path）。
fn folder_path(folder: &str) -> String {
    if folder.ends_with(['\\', '/']) {
        folder.to_string()
    } else {
        format!("{folder}\\")
    }
}

/// 「フォルダーの Excel の、このシートをつなぐ」式を書く。Power Query の「フォルダーから結合」と同じ道筋。
/// sheet が空なら各ブックの先頭のシート。pattern はファイル名に含む文字（空なら絞らない）。
fn build(folder: &str, sheet: &str, pattern: &str, header: bool, file_column: bool, subfolders: bool) -> String {
    let exts = format!("{{{}}}", EXTENSIONS.iter().map(|e| m_text(&e.to_lowercase())).collect::<Vec<_>>().join(", "));
    let mut lines = vec!["let".to_string(), format!("    ソース = Folder.Files({}),", m_text(folder))];
    let mut prev = "ソース".to_string();
    if !subfolders {
        lines.push(format!("    #\"直下のファイル\" = Table.SelectRows({prev}, each [Folder Path] = {}),", m_text(&folder_path(folder))));
        prev = "#\"直下のファイル\"".into();
    }
    let mut cond = vec![
        format!("List.Contains({exts}, Text.Lower([Extension]))"),
        "[Attributes]?[Hidden]? <> true".into(),
        "not Text.StartsWith([Name], \"~$\")".into(),
    ];
    if !pattern.is_empty() {
        cond.push(format!("Text.Contains([Name], {})", m_text(pattern)));
    }
    lines.push(format!("    #\"抽出したファイル\" = Table.SelectRows({prev}, each {}),", cond.join(" and ")));
    let head = if header { "true" } else { "null" };
    let pick = if sheet.is_empty() {
        format!("Table.SelectRows(Excel.Workbook([Content], {head}, true), each [Kind] = \"Sheet\"){{0}}[Data]")
    } else {
        format!("Excel.Workbook([Content], {head}, true){{[Item={},Kind={}]}}[Data]", m_text(sheet), m_text("Sheet"))
    };
    lines.push(format!("    #\"シートのデータ\" = Table.AddColumn(#\"抽出したファイル\", \"データ\", each {pick}),"));
    let last = if file_column {
        lines.push(
            "    #\"ファイル名の列\" = Table.SelectColumns(Table.RenameColumns(#\"シートのデータ\", {\"Name\", \"Source.Name\"}), {\"Source.Name\", \"データ\"}),".into(),
        );
        lines.push(
            "    #\"列の名前\" = List.Distinct(List.Combine(List.Transform(#\"ファイル名の列\"[データ], Table.ColumnNames))),".into(),
        );
        lines.push("    #\"展開したデータ\" = Table.ExpandTableColumn(#\"ファイル名の列\", \"データ\", #\"列の名前\")".into());
        "#\"展開したデータ\""
    } else {
        lines.push("    #\"結合したデータ\" = Table.Combine(#\"シートのデータ\"[データ])".into());
        "#\"結合したデータ\""
    };
    lines.push("in".into());
    lines.push(format!("    {last}"));
    lines.join("\n") + "\n"
}

/// POST /api/m-query/build … フォルダー・シート・絞り込みから、Power Query の「フォルダーから結合」と同じ道筋の式を書く。
pub(crate) fn post_build(_: &Core, ask: &Ask, _: &[String]) -> Reply {
    answer_build(ask).unwrap_or_else(|_| Reply::pass())
}

fn answer_build(ask: &Ask) -> R<Reply> {
    let d = masters::body_dict(ask)?;
    let text = |k: &str| pyish::strip(&pyish::text_or_empty(d.get(k))).to_string();
    let folder = text("folder");
    if folder.is_empty() {
        return Ok(Reply::json(400, &json!({"ok": false, "error": "フォルダーを選んでください"})));
    }
    // 旗は、JSON の false のときだけ「しない」（0・null・空の文字は「する」）
    let on = |k: &str| d.get(k) != Some(&Value::Bool(false));
    let code = build(&folder, &text("sheet"), &text("pattern"), on("header"), on("file_column"), on("subfolders"));
    Ok(Reply::json(200, &json!({"ok": true, "code": code})))
}
