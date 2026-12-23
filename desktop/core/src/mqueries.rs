//! クエリ（Power Query の M の式）の一覧・保存・取り込み（2.76.0）。lib/navi_mrun.py・navi_web.py の受け口と同じ答えを返す。
//!
//! 削除・書き出しは masters.rs（2.20.0・2.23.0）。ここは、式を読んで確かめる側（保存・取り込み）と、中のクエリ名を出す側（一覧）。
//! 式を読むのは mlang::document（Python の navi_m.Document と同じ決まり）。Python と同じに決められない場合は、書かずに Python へ回す
//! （読み方の例外が Python 固有の文になる式・Excel や .odc の取り込み・ファイル名の読み方が環境で変わる場合）。

use crate::config::{self, Pass};
use crate::http::{Ask, Reply};
use crate::masters::{self, Import};
use crate::mlang::document::{DocErr, Document};
use crate::mlang::pqfile;
use crate::{pyish, routes::Core};
use serde_json::{json, Map, Value};

type R<T> = Result<T, Pass>;

/// 1つのクエリの式の上限（文字数。navi_mrun.MAX_CODE）。
const MAX_CODE: usize = 2_000_000;
const EXPORT_KIND: &str = "datarelay-m-queries";
/// 名前が空のときに、式の読み方へ渡す仮の名前（navi_mrun.document と同じ）。
const DEFAULT_NAME: &str = "クエリ1";

fn text(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

/// navi_mrun.validate_query。保存してよいか、駄目な理由の一覧（空なら保存できる）と、式の中のクエリの数。
/// 式が読めなければ何行目かを付けて断る。Python 固有の例外になる式（読めたかどうかを決められない場合）は Pass。
pub(crate) fn validate(q: &Value) -> (Vec<String>, usize) {
    let (name, code, output) = (text(&q["name"]), text(&q["code"]), text(&q["output"]));
    let mut bad = Vec::new();
    if name.is_empty() {
        bad.push("名前がありません".to_string());
    }
    if pyish::strip(code).is_empty() {
        bad.push("式がありません（Power Query の詳細エディターの中身を貼り付けてください）".into());
        return (bad, 0);
    }
    let chars = code.chars().count();
    if chars > MAX_CODE {
        bad.push(format!("式が長すぎます（{}文字。上限 {}）", masters::grouped(chars), masters::grouped(MAX_CODE)));
        return (bad, 0);
    }
    let doc = match Document::from_text(code, if name.is_empty() { DEFAULT_NAME } else { name }) {
        Ok(d) => d,
        Err(DocErr::Syntax(m)) => {
            bad.push(format!("式が読めません: {m}"));
            return (bad, 0);
        }
        Err(DocErr::Unsupported) => {
            bad.push(format!("式が読めません: {}", crate::queryrun::NOT_HERE));
            return (bad, 0);
        }
    };
    let names = doc.names();
    if !output.is_empty() && !names.iter().any(|n| n == output) {
        bad.push(format!("出すクエリ「{output}」が式の中にありません（あるのは {}）", names.join("・")));
    }
    (bad, names.len())
}

fn validate_reasons(q: &Value) -> Vec<String> {
    validate(q).0
}

fn normalize(d: &Map<String, Value>) -> R<Value> {
    Ok(config::normalize_query(d))
}

/// GET /api/m-queries … クエリの一覧（使っている対象・中のクエリ名・出す既定のクエリ。式が読めなければ broken に理由）。
pub(crate) fn get_m_queries(core: &Core, _: &Ask, _: &[String]) -> Reply {
    answer_list(core).unwrap_or_else(|_| Reply::pass())
}

fn answer_list(core: &Core) -> R<Reply> {
    let cfg = config::read(core)?;
    let mut items = Vec::new();
    for x in masters::list(&cfg, "m_queries") {
        let mut x = x.as_object().cloned().ok_or(Pass)?;
        x.insert("used_by".into(), Value::Array(masters::query_usage(&cfg, text(&x["id"]))?));
        let name = text(&x["name"]);
        match Document::from_text(text(&x["code"]), if name.is_empty() { DEFAULT_NAME } else { name }) {
            Ok(doc) => {
                let main = doc.main_name().unwrap_or_default();
                x.insert("queries".into(), json!(doc.names()));
                x.insert("main".into(), json!(main));
            }
            Err(e) => {
                let m = match e {
                    DocErr::Syntax(m) => m,
                    DocErr::Unsupported => crate::queryrun::NOT_HERE.to_string(),
                };
                x.insert("queries".into(), json!([]));
                x.insert("main".into(), json!(""));
                x.insert("broken".into(), json!(m));
            }
        }
        items.push(Value::Object(x));
    }
    Ok(Reply::json(200, &json!({"ok": true, "items": items})))
}

/// POST /api/m-queries … クエリ1件を登録・更新する（id が無ければ新規）。
pub(crate) fn post_m_query(core: &Core, ask: &Ask, _: &[String]) -> Reply {
    answer_save(core, ask).unwrap_or_else(|_| Reply::pass())
}

fn answer_save(core: &Core, ask: &Ask) -> R<Reply> {
    let q = config::normalize_query(&crate::writer::body_object(ask, true)?);
    let refused = |why: String| Reply::json(400, &json!({"ok": false, "error": why}));
    let (bad, count) = validate(&q);
    if !bad.is_empty() {
        return Ok(refused(bad.join("／")));
    }
    // 使っている対象は、書く前の設定から（保存は対象を変えない。新しい id は誰も使っていない）。書いたあとに読み損ねて Python へ回さないため
    let id = text(&q["id"]);
    let used_by = masters::query_usage(&config::read(core)?, id)?;
    match save(core, &q, count)? {
        Err(why) => Ok(refused(why)),
        Ok((id, now)) => Ok(Reply::json(200, &json!({"ok": true, "query": masters::stamped(q, &id, &now), "used_by": used_by}))),
    }
}

/// save_m_query（確かめた1件を登録・更新する。id が空なら新規）。同じ名前が別の id にあれば断る（Err）。→ (id, 更新時刻)。
fn save(core: &Core, q: &Value, count: usize) -> R<Result<(String, String), String>> {
    let name = text(&q["name"]);
    let line = |id: &str| {
        let output = text(&q["output"]);
        format!(
            "M_QUERY_SAVE id={id} name={name} chars={} queries={count} output={}",
            text(&q["code"]).chars().count(),
            if output.is_empty() { "(既定)" } else { output }
        )
    };
    masters::upsert_guarded(
        core,
        "m_queries",
        text(&q["id"]),
        "id,display_order,name,description,code,output_query,updated_at",
        |tx, id| {
            let same = tx.query_row("SELECT id FROM m_queries WHERE name=? AND id<>?", [name, id], |_| Ok(()));
            match same {
                Ok(()) => Ok(Some(format!("同じ名前のクエリ「{name}」がもうあります（名前で結び直すので、重ねられません）"))),
                Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
                Err(_) => Err(Pass),
            }
        },
        |id, order, now| {
            vec![
                masters::text(id),
                order,
                masters::text(name),
                masters::text(text(&q["description"])),
                masters::text(text(&q["code"])),
                masters::text(text(&q["output"])),
                masters::text(now),
            ]
        },
        line,
    )
}

/// save_m_query（式を読んで確かめてから保存する）。駄目な理由・同じ名前は Err(その文)。→ 保存した1件（id・更新時刻つき）。
pub(crate) fn save_checked(core: &Core, q: &Value) -> R<Result<Value, String>> {
    let (bad, count) = validate(q);
    if !bad.is_empty() {
        return Ok(Err(bad.join("／")));
    }
    Ok(save(core, q, count)?.map(|(id, now)| masters::stamped(q.clone(), &id, &now)))
}

/// 取り込みの保存（同じ名前の確認は取り込みの側で済ませてある。断りが出る場面は無いので、出たら Python へ回す）。
fn save_imported(core: &Core, q: &Value) -> R<(String, String)> {
    let (_, count) = validate(q);
    save(core, q, count)?.map_err(|_| Pass)
}

pub(crate) const IMPORT: Import = Import {
    kind: EXPORT_KIND,
    list: "queries",
    table: "m_queries",
    what: "クエリ",
    none: "取り込めるクエリが1件もありませんでした",
    empty: "取り込めるクエリがありません",
    log: "M_QUERY_IMPORT",
    normalize,
    validate: validate_reasons,
    save: save_imported,
    raw_kind: true,
    unique_new: true,
};

/// navi_mimport.kind_of の見分け（拡張子ではなく中身で。名前を変えただけの物が来るため）。
#[derive(PartialEq, Debug)]
enum Kind {
    Workbook,
    Odc,
    Json,
    Text,
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

fn kind_of(blob: &[u8]) -> Kind {
    if blob.starts_with(b"PK") {
        return Kind::Workbook;
    }
    let head = String::from_utf8_lossy(&blob[..blob.len().min(4000)]).to_lowercase();
    let head = head.trim_start_matches('\u{feff}').trim_start_matches(pyish::is_space);
    if head.contains("x-ms-odc") || contains(blob, b"PowerQueryMashupData") || contains(blob, b"Microsoft.Mashup") {
        return Kind::Odc;
    }
    if head.starts_with(['{', '[']) {
        Kind::Json
    } else {
        Kind::Text
    }
}

/// ファイル名の幹（拡張子と、前に付いた場所を外す。無ければ「クエリ」）。
fn file_stem(name: &str) -> String {
    let name = name.rsplit(['/', '\\', ':']).next().unwrap_or("");
    let stem = match name.rfind('.') {
        Some(i) if i > 0 && i < name.len() - 1 => &name[..i],
        _ => name,
    };
    if matches!(stem, "" | ".") { "クエリ" } else { stem }.to_string()
}

/// POST /api/m-queries/import … JSON の持ち出しファイル（何件でも）・Excel のブックと .odc（中の式を 1 件にまとめる）・式そのもののテキスト（1 件）。
pub(crate) fn post_m_queries_import(core: &Core, ask: &Ask, _: &[String]) -> Reply {
    answer_import(core, ask).unwrap_or_else(|_| Reply::pass())
}

fn answer_import(core: &Core, ask: &Ask) -> R<Reply> {
    let (blob, fname) = masters::upload(ask)?;
    let stem = file_stem(&fname);
    let kind = kind_of(blob);
    let body = String::from_utf8_lossy(blob.strip_prefix(b"\xef\xbb\xbf").unwrap_or(blob));
    let one = |name: &str, d: Value| {
        let q = config::normalize_query(d.as_object().unwrap_or(&Map::new()));
        let why = validate_reasons(&q);
        if why.is_empty() {
            (vec![q], vec![])
        } else {
            (vec![], vec![format!("「{name}」: {}", why.join("／"))])
        }
    };
    let (items, bad) = match kind {
        Kind::Json => masters::read_import(&body, &IMPORT)?,
        Kind::Text => one(&stem, json!({"name": stem, "code": body})),
        Kind::Workbook | Kind::Odc => match if kind == Kind::Odc { pqfile::from_odc(blob) } else { pqfile::from_workbook(blob) } {
            Err(why) => (vec![], vec![format!("「{}」から式を取り出せませんでした: {why}", if fname.is_empty() { &stem } else { &fname })]),
            Ok(found) => {
                let (names, main): (Vec<&str>, &str) = (found.0.iter().map(|(n, _)| n.as_str()).collect(), &found.1);
                let name = if kind == Kind::Odc && !main.is_empty() { main } else { &stem };
                let output = if names.contains(&main) { main } else { "" };
                let from = if fname.is_empty() { &stem } else { &fname };
                core.log(&format!(
                    "M_QUERY_FROM_FILE file={from} queries={} output={}",
                    names.join("・"),
                    if output.is_empty() { "(既定)" } else { output }
                ));
                let about = format!("{from} から取り込み（クエリ {}本）", names.len());
                one(name, json!({"name": name, "code": pqfile::blocks(&found), "output": output, "description": about}))
            }
        },
    };
    masters::apply_import(core, items, bad, &IMPORT)
}
