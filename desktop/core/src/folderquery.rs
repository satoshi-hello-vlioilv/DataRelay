//! 「フォルダーから作る」の式の組み立て（2.79.0）。lib/navi_mrun.build_folder_query・lib/navi_web.py の受け口と同じ答えを返す。
//!
//! 書いた式はそのまま画面に出して直せる（ここで作るのは式だけ。実行は貼り付けた式と同じ道を通る）。
//! フォルダーの中身を調べる `/api/m-query/folder`（2.87.0）と、見本のファイルの候補を出す `/api/m-query/samples`（2.87.0）も、ここにある。

use crate::config::Pass;
use crate::http::{Ask, Reply};
use crate::mlang::{
    self,
    document::Document,
    host,
    value::{force, EvalErr, MErr, Value as MV},
};
use crate::poststeps::m_text;
use crate::{casefold::casefold, paths, pyish, routes::Core};
use serde_json::{json, Value};
use std::rc::Rc;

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
    let d = crate::writer::body_object(ask, true)?;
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

// ---- フォルダーの中の Excel（POST /api/m-query/folder）-------------------------------------

/// rglob('*') で見つかるファイルを集める（リンクのフォルダーには入らない。読めないフォルダーは読み飛ばす）。
/// 各要素は（場所の文字, 根からの相対の文字）。名前が UTF-8 でなければ None。
fn walk_files(dir: &str, rel: &str, out: &mut Vec<(String, String)>) -> Option<()> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Some(()) };
    for entry in rd {
        let entry = entry.ok()?;
        let name = entry.file_name().into_string().ok()?;
        let path = mlang::path_join(dir, &name);
        let rel_path = if rel.is_empty() { name.clone() } else { mlang::path_join(rel, &name) };
        let ft = entry.file_type().ok()?;
        if ft.is_dir() {
            walk_files(&path, &rel_path, out)?;
        } else if std::path::Path::new(&path).is_file() {
            out.push((path, rel_path));
        }
    }
    Some(())
}

/// navi_mrun.inspect_folder。Python と同じと言い切れない場合は None。
fn inspect_folder(core: &Core, folder: &str) -> Option<Value> {
    let bases = core.bases()?;
    let root = bases.resolve_path(Some(&paths::expand(folder)), None);
    let no = |why: String| Some(json!({"ok": false, "folder": root, "files": [], "sheets": [], "total": 0, "error": why}));
    if let Err(why) = crate::fence::check(&root) {
        return no(why);
    }
    if !std::path::Path::new(&root).is_dir() {
        return no(format!("フォルダーが見つかりません: {root}"));
    }
    let mut all = Vec::new();
    walk_files(&root, "", &mut all)?;
    let mut files: Vec<(String, String, String)> = all
        .into_iter()
        .filter(|(p, _)| {
            let name = p.rsplit(['/', '\\']).next().unwrap_or("");
            [".xlsx", ".xlsm"].contains(&mlang::path_suffix(name).to_lowercase().as_str()) && !name.starts_with("~$")
        })
        .map(|(p, r)| (casefold(&p), p, r))
        .collect();
    files.sort(); // 大文字小文字だけが違う名前は、名前の順
    let (mut sheets, mut unreadable): (Vec<String>, Vec<String>) = Default::default();
    for (_, p, _) in files.iter().take(5) {
        let read = std::fs::read(p).map_err(|e| crate::publish::busy_reason(Some(&e)));
        match read.and_then(|data| mlang::sheet_table(data, "", 0)) {
            Ok(t) => {
                for t in t.sheets {
                    if !sheets.contains(&t) {
                        sheets.push(t);
                    }
                }
            }
            Err(why) => unreadable.push(format!("{}: {why}", paths::py_name(p))),
        }
    }
    let mut out = json!({"ok": true, "folder": root, "files": files.iter().take(200).map(|f| f.2.clone()).collect::<Vec<_>>(), "sheets": sheets, "total": files.len()});
    if !unreadable.is_empty() {
        out["unreadable"] = json!(unreadable);
    }
    Some(out)
}

/// POST /api/m-query/folder … フォルダーの中の Excel と、シートの候補（「フォルダーから作る」で選ぶため）。
pub(crate) fn post_folder(core: &Core, ask: &Ask, _: &[String]) -> Reply {
    answer_folder(core, ask).unwrap_or_else(|_| Reply::pass())
}

fn answer_folder(core: &Core, ask: &Ask) -> R<Reply> {
    let d = crate::writer::body_object(ask, true)?;
    let folder = pyish::strip(&pyish::text_or_empty(d.get("folder"))).to_string();
    if folder.is_empty() {
        return Ok(Reply::json(400, &json!({"ok": false, "error": "フォルダーを選んでください"})));
    }
    Ok(inspect_folder(core, &folder).map_or_else(Reply::pass, |v| Reply::json(200, &v)))
}

// ---- 見本のファイルの候補（POST /api/m-query/samples）-------------------------------------

fn unquote(name: &str) -> String {
    let n = pyish::strip(name);
    match n.strip_prefix("#\"").and_then(|r| r.strip_suffix('"')) {
        Some(inner) => inner.replace("\"\"", "\""),
        None => n.to_string(),
    }
}

/// Python の str(v)（文字・null・数・真偽だけ。ほかは決まらないので None）。
fn py_str_of(v: &MV) -> Option<String> {
    Some(match v {
        MV::Text(s) => s.clone(),
        MV::Null => "None".into(),
        MV::Int(i) => i.to_string(),
        MV::Bool(b) => if *b { "True" } else { "False" }.into(),
        _ => return None,
    })
}

/// navi_mrun.as_table: クエリの結果を表（列名・行）にする。関数は誤り。
fn as_table(v: MV, name: &str) -> Result<(Vec<String>, Vec<Vec<MV>>), EvalErr> {
    Ok(match force(&v)? {
        MV::Table(t) => (t.columns.clone(), t.rows.clone()),
        MV::List(items) => (vec!["Column1".into()], items.into_iter().map(|x| vec![x]).collect()),
        MV::Record(r) => (
            vec!["Name".into(), "Value".into()],
            r.names.iter().cloned().zip(r.vals.iter().cloned()).map(|(n, v)| vec![MV::Text(n), v]).collect(),
        ),
        MV::Function(_) => {
            return Err(EvalErr::M(MErr::new(format!(
                "クエリ「{name}」の結果は関数です。ファイルへ出すのは表を返すクエリを選んでください。"
            ))))
        }
        other => (vec!["Column1".into()], vec![vec![other]]),
    })
}

/// 評価の外側の文脈（場所の読み替え・下読みの行数の上限 1000）を渡して、クエリを評価する（navi_mrun.host(True)）。
fn evaluate_for_preview(core: &Core, doc: &Document, name: &str, step: Option<&str>) -> Result<MV, EvalErr> {
    let bases = core.bases().ok_or(EvalErr::Unsupported)?;
    host::set_resolver(Some(Rc::new(move |p: &str| bases.resolve_path(Some(&paths::expand(p)), None))));
    host::begin(Some(1000));
    let r = doc.evaluate(Some(name), step, Vec::new());
    host::end();
    host::set_resolver(None);
    r
}

fn sample_choices(core: &Core, code: &str, name: &str, query: Option<&str>) -> Result<Value, EvalErr> {
    let mut out = json!({"ok": false, "files": []});
    let doc = match Document::from_text(code, if name.is_empty() { "クエリ1" } else { name }) {
        Ok(d) => d,
        Err(mlang::document::DocErr::Syntax(m)) => {
            out["error"] = json!(m);
            return Ok(out);
        }
        Err(_) => return Err(EvalErr::Unsupported),
    };
    let all = doc.names();
    let mut names: Vec<String> = match query {
        Some(q) if all.iter().any(|n| n == q) => vec![q.to_string()],
        _ => {
            let mut v = all.clone();
            // 「サンプル ファイル」「Sample File」で始まる名前を先に（並びは安定）
            v.sort_by_key(|n| if n.starts_with("サンプル ファイル") || n.starts_with("Sample File") { 0 } else { 1 });
            v
        }
    };
    let chars: Vec<char> = code.chars().collect();
    let re =
        fancy_regex::Regex::new(r"(?s)^(?P<base>.+?)\{\s*(?P<i>\d+)\s*\}\s*\[\s*Content\s*\]\s*$").map_err(|_| EvalErr::Unsupported)?;
    for qn in names.drain(..) {
        let Some(spans) = doc.step_spans(&qn) else { continue };
        let Some((step, a, b)) = spans.last().cloned() else { continue };
        let text: String = chars.get(a..b.min(chars.len())).ok_or(EvalErr::Unsupported)?.iter().collect();
        if text.chars().any(|c| crate::pychar::isspace(c) != c.is_whitespace()) {
            return Err(EvalErr::Unsupported); // 空白の判定が Python の re と違う字
        }
        let stripped = pyish::strip(&text);
        let Ok(Some(m)) = re.captures(stripped) else { continue };
        let base = unquote(m.name("base").map_or("", |x| x.as_str()));
        let steps = doc.steps(&qn).unwrap_or_default();
        if !steps.contains(&base) || base == step {
            continue;
        }
        let i_match = m.name("i").ok_or(EvalErr::Unsupported)?;
        if !i_match.as_str().is_ascii() {
            return Err(EvalErr::Unsupported);
        }
        let index: i128 = i_match.as_str().parse().map_err(|_| EvalErr::Unsupported)?;
        let lead = text.chars().count() - text.trim_start_matches(crate::pychar::isspace).chars().count();
        let to_chars = |byte: usize| stripped[..byte].chars().count();
        out["query"] = json!(qn);
        out["step"] = json!(step);
        out["base"] = json!(base);
        out["index"] = json!(index.to_string().parse::<serde_json::Number>().map_err(|_| EvalErr::Unsupported)?);
        out["span"] = json!([a + lead + to_chars(i_match.start()), a + lead + to_chars(i_match.end())]);
        let table = match evaluate_for_preview(core, &doc, &qn, Some(&base)).and_then(|v| as_table(v, &qn)) {
            Ok(t) => t,
            Err(EvalErr::M(e)) => {
                out["error"] = json!(e.text());
                return Ok(out);
            }
            Err(e) => return Err(e),
        };
        let (cols, rows) = table;
        let pos = |n: &str| cols.iter().position(|c| c == n);
        let (ci, ni, fi) = (pos("Content"), pos("Name"), pos("Folder Path"));
        let mut files = Vec::new();
        for (i, r) in rows.iter().take(500).enumerate() {
            let content = match ci {
                Some(c) => Some(force(&r[c])?),
                None => None,
            };
            let path = match &content {
                Some(MV::Binary(b)) => b.path.clone().filter(|p| !p.is_empty()),
                _ => None,
            };
            let (label, folder) = match &path {
                Some(p) => {
                    let pp = std::path::Path::new(p);
                    (
                        pp.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                        pp.parent().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                    )
                }
                None => {
                    let label = match ni {
                        Some(n) => py_str_of(&force(&r[n])?).ok_or(EvalErr::Unsupported)?,
                        None => format!("{}番目", i + 1),
                    };
                    let folder = match fi {
                        Some(f) => py_str_of(&force(&r[f])?).ok_or(EvalErr::Unsupported)?,
                        None => String::new(),
                    };
                    (label, folder)
                }
            };
            files.push(json!({"i": i, "name": label, "folder": folder}));
        }
        out["files"] = json!(files);
        out["total"] = json!(rows.len());
        out["ok"] = json!(true);
        return Ok(out);
    }
    out["error"] = json!("見本のファイルを選ぶステップ（…{0}[Content]）がありません");
    Ok(out)
}

/// POST /api/m-query/samples … 見本のファイルの候補（サンプル ファイルのクエリの元の表のファイル）と、式の中の書き換える番号の場所。
pub(crate) fn post_samples(core: &Core, ask: &Ask, _: &[String]) -> Reply {
    answer_samples(core, ask).unwrap_or_else(|_| Reply::pass())
}

fn answer_samples(core: &Core, ask: &Ask) -> R<Reply> {
    let d = crate::writer::body_object(ask, true)?;
    let code = pyish::text_or_empty(d.get("code"));
    let name = pyish::text_or_empty(d.get("name"));
    let query = match d.get("query") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) if s.is_empty() => None,
        Some(Value::String(s)) => Some(s.clone()),
        Some(v) if !pyish::truthy(v) => None,
        Some(_) => return Err(Pass),
    };
    match sample_choices(core, &code, &name, query.as_deref()) {
        Ok(v) => Ok(Reply::json(200, &v)),
        Err(_) => Err(Pass),
    }
}
