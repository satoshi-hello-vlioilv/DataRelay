//! 版と更新履歴（lib/changelog.toml）。Python の lib/navi_changelog.py と同じものを読む。
//!
//! exe を作るときに取り込む（配る版と更新履歴がいつも同じになる）。版・題名・日付は先頭の1件
//! （tests/test_changelog.py が lib/navi_version.py と同じであることを見張る）。

use crate::http::{Ask, Reply};
use crate::paths;
use crate::routes::Core;
use serde_json::{json, Map, Value};
use std::path::Path;
use std::sync::OnceLock;
use std::time::SystemTime;

const SOURCE: &str = include_str!("../../../lib/changelog.toml");

/// 更新履歴（[[release]]）と仕様書の一覧（[[doc]]）を JSON の形で。
pub fn data() -> &'static Map<String, Value> {
    static DATA: OnceLock<Map<String, Value>> = OnceLock::new();
    DATA.get_or_init(|| match SOURCE.parse::<toml::Table>() {
        Ok(t) => t.into_iter().map(|(k, v)| (k, to_json(v))).collect(),
        Err(_) => Map::new(), // 試験（changelog_parses）で止めるので、配る版で読めないことは無い
    })
}

fn to_json(v: toml::Value) -> Value {
    match v {
        toml::Value::String(s) => Value::String(s),
        toml::Value::Integer(i) => json!(i),
        toml::Value::Float(f) => json!(f),
        toml::Value::Boolean(b) => json!(b),
        toml::Value::Datetime(d) => Value::String(d.to_string()),
        toml::Value::Array(a) => Value::Array(a.into_iter().map(to_json).collect()),
        toml::Value::Table(t) => Value::Object(t.into_iter().map(|(k, v)| (k, to_json(v))).collect()),
    }
}

pub fn changelog() -> &'static [Value] {
    data().get("release").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
}

fn latest(key: &str) -> &'static str {
    changelog().first().and_then(|e| e.get(key)).and_then(Value::as_str).unwrap_or("")
}

/// いまの版（例 2.15.0）。
pub fn version() -> &'static str {
    latest("version")
}

/// lib/navi_version.py の中の版。読めなければ空。
pub fn version_in(text: &str) -> String {
    let re = fancy_regex::Regex::new(r#"(?m)^APP_VERSION\s*=\s*['"]([0-9][0-9A-Za-z.\-]*)['"]"#).ok();
    re.and_then(|r| r.captures(text).ok().flatten()).and_then(|c| c.get(1)).map(|m| m.as_str().to_string()).unwrap_or_default()
}

/// lib/navi_version.py の中の、版の題。読めなければ空。
pub fn title_in(text: &str) -> String {
    let re = fancy_regex::Regex::new(r#"(?m)^APP_VERSION\s*=.*?APP_VERSION_TITLE\s*=\s*(['"])(.*?)\1"#).ok();
    re.and_then(|r| r.captures(text).ok().flatten()).and_then(|c| c.get(2)).map(|m| m.as_str().to_string()).unwrap_or_default()
}

/// アプリのフォルダーの版（lib/navi_version.py）。
pub fn of_program(dir: &Path) -> Option<String> {
    let text = std::fs::read_to_string(dir.join("lib").join("navi_version.py")).ok()?;
    Some(version_in(&text)).filter(|v| !v.is_empty())
}

/// いま動いているアプリの版（Python の APP_VERSION）。アプリのフォルダーの lib/navi_version.py から読む。
/// 配る版では exe と lib は同じ版だが、更新の確かめ（自己診断）は lib だけを書き換えて新しい版にするので、exe に取り込んだ版とは別に読む。
/// 読めなければ、exe に取り込んだ版。
pub fn running(core: &Core) -> String {
    core.program_root().and_then(of_program).unwrap_or_else(|| version().to_string())
}

/// GET /api/version の答え（Python の version_info と同じ鍵）。
pub fn info() -> Value {
    json!({
        "version": version(),
        // 1.95.0 までのブラウザ版の名残の書き方。画面の「ビルド」に出る
        "build_version": format!("{}-web", version()),
        "title": latest("title"),
        "released_at": latest("date"),
        "changelog": changelog(),
    })
}

/// 仕様書の一覧（[[doc]]）。画面からはこの id しか受け取らないので、任意のパスは読ませない。
pub fn docs() -> &'static [Value] {
    data().get("doc").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
}

/// 仕様書のある所。同梱の物（アプリの config/docs）と、画面から登録した物（設定の置き場の Config/docs）の、在る方を使う。
/// 置き場のフォルダーだけが在って中身が無いこともあるので、ファイルごとに見る。どちらにも無ければ、登録したときに置く所。
fn doc_path(core: &Core, file: &str) -> Option<String> {
    let conf = paths::join(&core.config_dir()?, "docs");
    let prog = core.program_root()?.to_string_lossy().into_owned();
    let all = [&conf, &paths::join(&paths::join(&prog, "config"), "docs")].map(|d| paths::join(d, file));
    all.iter().find(|p| Path::new(p).is_file()).or(all.first()).cloned()
}

/// 足りない仕様書を、設定の置き場へ入れる（アプリのフォルダーに入れると、版を替えたときに無くなるため）。
pub fn put_doc(core: &Core, id: &str, body: &[u8]) -> Result<String, String> {
    let doc = docs().iter().find(|d| d["id"] == *id).ok_or("登録できる仕様書ではありません")?;
    let words = match std::str::from_utf8(body) {
        Ok(t) => Some(t.to_string()),
        Err(_) => crate::navi::cp932_decode_strict(body),
    };
    let words = words.map(|t| t.trim_start_matches('\u{feff}').to_string()).filter(|t| !t.contains('\0'));
    let words = words.ok_or("文章として読めません。Markdown（.md）のファイルを渡してください")?;
    if words.trim().is_empty() {
        return Err("中身が空です".into());
    }
    let to = paths::join(&paths::join(&core.config_dir().ok_or("設定の置き場が分かりません")?, "docs"), &text(doc, "file"));
    let to = Path::new(&to);
    let part = to.with_extension("part");
    let made = to
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|_| std::fs::write(&part, words))
        .and_then(|_| std::fs::rename(&part, to));
    made.map(|_| text(doc, "title")).map_err(|e| format!("保存できませんでした: {e}"))
}

/// ファイルの時刻を PC の時刻帯で（Python の datetime.fromtimestamp(...).strftime(fmt)）。
pub fn local_time(t: SystemTime, fmt: &str) -> String {
    chrono::DateTime::<chrono::Local>::from(t).format(fmt).to_string()
}

fn text(d: &Value, k: &str) -> String {
    d.get(k).and_then(Value::as_str).unwrap_or("").to_string()
}

/// GET /api/docs … 同梱の仕様書の一覧（置き場・大きさ・更新日時）。
pub(crate) fn get_docs(core: &Core, _: &Ask, _: &[String]) -> Reply {
    let out: Vec<Value> = docs()
        .iter()
        .map(|d| {
            let path = doc_path(core, &text(d, "file")).unwrap_or_default();
            let st = std::fs::metadata(&path).ok();
            json!({
                "id": text(d, "id"), "title": text(d, "title"), "summary": text(d, "summary"), "source": text(d, "source"),
                "file": text(d, "file"), "path": path, "available": st.is_some(),
                "bytes": st.as_ref().map(|m| m.len()).unwrap_or(0),
                "updated_at": st.and_then(|m| m.modified().ok()).map(|t| local_time(t, "%Y-%m-%d %H:%M")).unwrap_or_default(),
            })
        })
        .collect();
    Reply::json(200, &json!({"ok": true, "docs": out}))
}

/// GET /api/docs/<doc_id> … 仕様書の中身（改行は Python の読み方と同じく \n にそろえる）。
pub(crate) fn get_doc(core: &Core, _: &Ask, params: &[String]) -> Reply {
    let id = params.first().map(String::as_str).unwrap_or("");
    let Some(d) = docs().iter().find(|d| d.get("id").and_then(Value::as_str) == Some(id)) else {
        return Reply::error(404, "登録されていない仕様書です");
    };
    let Some(path) = doc_path(core, &text(d, "file")) else { return Reply::error(500, "アプリの場所が分かりません") };
    if !Path::new(&path).is_file() {
        return Reply::error(404, &format!("{path} が見つかりません。配布物に含まれているか確認してください。"));
    }
    let body = match std::fs::read(&path).map_err(|e| e.to_string()).and_then(|b| String::from_utf8(b).map_err(|e| e.to_string())) {
        Ok(t) => t.replace("\r\n", "\n").replace('\r', "\n"),
        Err(e) => return Reply::error(500, &e),
    };
    Reply::json(
        200,
        &json!({"ok": true, "id": text(d, "id"), "title": text(d, "title"), "summary": text(d, "summary"), "source": text(d, "source"), "path": path, "text": body}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_version_is_read_from_its_line() {
        assert_eq!(version_in("APP_VERSION='2.109.0'; APP_VERSION_TITLE='x'\n"), "2.109.0");
        assert_eq!(version_in("# c\nAPP_VERSION = \"1.0-rc1\"\n"), "1.0-rc1");
        assert_eq!(version_in("  APP_VERSION='1.0'"), "", "行の先頭から");
        assert_eq!(version_in("APP_VERSION='abc'"), "");
        assert_eq!(title_in("# c\nAPP_VERSION='1.0'; APP_VERSION_TITLE='題「a」'; APP_RELEASED_AT='x'\n"), "題「a」");
        assert_eq!(title_in("APP_VERSION='1.0'\n"), "");
    }

    #[test]
    fn changelog_parses() {
        SOURCE.parse::<toml::Table>().expect("lib/changelog.toml を読めない");
        assert!(changelog().len() > 100);
        assert!(!version().is_empty() && !latest("title").is_empty());
        let e = &changelog()[0];
        assert!(e["notes"].as_array().is_some_and(|n| n.iter().all(Value::is_string)));
        assert_eq!(data()["doc"][0]["id"], "navigator-api");
    }
}
