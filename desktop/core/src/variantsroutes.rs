//! POST /api/variants/preview（値ごとに分けて出す見込み）。lib/navi_web.py の variants_preview と同じ答えを返す。
//!
//! 画面が編集中の対象をそのまま送ってくる（保存前の物も）。RNE の条件欄の項目といまのキー、値ごとに作るファイルの道、
//! 数えた結果の控え、取り方（まとめて1回・値ごとに並列）を返す。RNE を読むだけで、Navigator にもサーバーにも触らない。
use crate::config::{self, Json, Pass};
use crate::http::{Ask, Reply};
use crate::rnelayout::{self, Cond};
use crate::routes::Core;
use crate::{joinplan, paths, period, pyish, runs, variants, writer};
use serde_json::{json, Map, Value};
use sha1::{Digest, Sha1};

type R<T> = Result<T, Pass>;

/// 画面から受け取る対象の項目（navi_web.VARIANT_JOB_KEYS）。
const JOB_KEYS: [&str; 12] = [
    "id",
    "rne",
    "rne_path",
    "name",
    "table",
    "output_format",
    "output_file",
    "naming_mode",
    "output_pattern",
    "output_folder",
    "period",
    "variants",
];
/// ファイル名・置き場に書く「その回の値」（navi_variants.TOKENS）。
const TOKENS: [&str; 2] = ["値", "value"];
/// 出てきた値すべてで作るファイルの上限（navi_variants.MAX_FOUND）。
pub const MAX_FOUND: i64 = 300;
/// 並列ライン数の既定（app.PARALLEL_LINES_DEFAULT）。
const PARALLEL_LINES_DEFAULT: i64 = 12;
const METHODS: [&str; 2] = ["combined", "parallel"];

fn method_name(m: &str) -> &'static str {
    match m {
        "parallel" => "値ごとに並列",
        _ => "まとめて1回",
    }
}

/// navi_variants.default_method（共通設定の既定の取り方。知らない値・空なら「まとめて1回」）。
fn default_method(settings: &Map<String, Value>) -> &'static str {
    match settings.get("variant_method").and_then(Value::as_str) {
        Some("parallel") => "parallel",
        _ => "combined",
    }
}

/// navi_variants.method（この対象を実際にどちらの取り方で動かすか）。
fn method(v: &Value, settings: &Map<String, Value>) -> &'static str {
    if v["scope"] == json!("all") {
        return "combined";
    }
    match v["method"].as_str() {
        Some(m) if METHODS.contains(&m) => {
            if m == "parallel" {
                "parallel"
            } else {
                "combined"
            }
        }
        _ => default_method(settings),
    }
}

/// navi_variants.name_error（出てきた値すべてのとき、実行する前に分かる名前の衝突。無ければ ''）。
pub(crate) fn name_error(v: &Value) -> String {
    let text = |k: &str| v[k].as_str().unwrap_or("").to_string();
    let (pattern, folder) = (text("pattern"), text("folder"));
    if v["scope"] != json!("all") || pattern.is_empty() || variants::has_token(&pattern) || variants::has_token(&folder) {
        return String::new();
    }
    format!("ファイル名「{pattern}」に {{値}} がありません。出てきた値が2つ以上あると同じ名前になるので、ファイル名か置き場に {{値}} を入れてください")
}

/// 数えた結果の控えの置き場（app.variant_count_file。対象ごと。手元だけに置く）。
pub(crate) fn count_file(job: &Map<String, Value>) -> R<std::path::PathBuf> {
    let pick = |k: &str| job.get(k).filter(|v| pyish::truthy(v));
    // str(id or rne_path or '')。字でない値は Python の書き方が決まらないので Pass
    let text = match pick("id").or_else(|| pick("rne_path")) {
        None => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(_) => return Err(Pass),
    };
    let digest = Sha1::digest(text.as_bytes());
    let key: String = digest.iter().map(|b| format!("{b:02x}")).collect::<String>().chars().take(16).collect();
    Ok(paths::local_root().join("runtime").join("variant_count").join(format!("{key}.json")))
}

/// 辞書でなければ空の辞書（navi_period.normalize の入り口）。
fn as_map(v: Option<&Value>) -> Map<String, Value> {
    v.and_then(Value::as_object).cloned().unwrap_or_default()
}

/// navi_variants.count_state（'none'・'stale'・'fresh'）。
fn count_state(rec: &Map<String, Value>, item: &str, signature: &(String, i64), job_period: Option<&Value>) -> R<&'static str> {
    // str(rec.get('item') or '') != str(item or '') or not item
    let rec_item = match rec.get("item").filter(|v| pyish::truthy(v)) {
        None => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(_) => return Err(Pass),
    };
    if rec_item != item || item.is_empty() {
        return Ok("none");
    }
    let mtime = match rec.get("rne_mtime_ns").filter(|v| pyish::truthy(v)) {
        None => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(_) => return Err(Pass),
    };
    let size = match rec.get("rne_size").filter(|v| pyish::truthy(v)) {
        None => 0,
        Some(Value::String(t)) => pyish::parse_int(t).map_err(|_| Pass)?.ok_or(Pass)?,
        Some(v @ (Value::Number(_) | Value::Bool(_))) => pyish::int_or(Some(v), 0).map_err(|_| Pass)?,
        Some(_) => return Err(Pass),
    };
    let same_rne = mtime == signature.0 && size == signature.1;
    let a = period::normalize(&as_map(rec.get("period"))).map_err(|_| Pass)?;
    let b = period::normalize(&as_map(job_period)).map_err(|_| Pass)?;
    Ok(if same_rne && a == b { "fresh" } else { "stale" })
}

/// 19 桁以上の数字の並びが、字の外（数）に在るか。数は 64 ビットに収まらないと Python と同じ値にならない。
/// 字の中（更新時刻のナノ秒を字にした物など）は、ただの文字なので構わない。
fn long_number_outside_strings(text: &str) -> bool {
    let (mut in_str, mut escaped, mut run) = (false, false, 0usize);
    for c in text.chars() {
        if in_str {
            match (escaped, c) {
                (true, _) => escaped = false,
                (false, '\\') => escaped = true,
                (false, '"') => in_str = false,
                _ => {}
            }
            continue;
        }
        if c == '"' {
            in_str = true;
            run = 0;
        } else if c.is_ascii_digit() {
            run += 1;
            if run >= 19 {
                return true;
            }
        } else {
            run = 0;
        }
    }
    false
}

/// 控えの JSON（json.loads）。読めなければ None（Python は except で受ける）。Python と同じ値になるか分からない物は Pass。
fn read_record(text: &str) -> R<Option<Value>> {
    match serde_json::from_str::<Value>(text) {
        Ok(_) if long_number_outside_strings(text) => Err(Pass),
        Ok(v) => Ok(Some(v)),
        Err(_) => match config::py_json(text) {
            Json::Bad => Ok(None),
            _ => Err(Pass),
        },
    }
}

/// app.load_variant_count（控えた数と、いまの設定でも使えるか。控えが無い・使えないなら None）。
fn load_variant_count(core: &Core, job: &Map<String, Value>, cfg: &Map<String, Value>, item: &str) -> R<Option<Value>> {
    let file = count_file(job)?;
    let rec = match std::fs::metadata(&file).map(|m| m.is_file()) {
        Ok(true) => match std::fs::read(&file).ok().and_then(|b| String::from_utf8(b).ok()) {
            Some(text) => read_record(&text)?,
            None => None,
        },
        _ => None,
    };
    let Some(rec) = rec.filter(pyish::truthy) else { return Ok(None) };
    let Value::Object(map) = &rec else { return Ok(None) };
    let signature = config::rne_path(core, job, cfg).map(|p| runs::rne_signature(&p)).unwrap_or((String::new(), 0));
    let state = count_state(map, item, &signature, job.get("period"))?;
    if state == "none" {
        return Ok(None);
    }
    let mut out = map.clone();
    out.insert("state".into(), json!(state));
    Ok(Some(Value::Object(out)))
}

/// `request.get_json(silent=True) or {}`。辞書でない真の値（Python は .get で落ちる）は Pass。
pub(crate) fn body_object(ask: &Ask) -> R<Map<String, Value>> {
    match writer::body_json(ask, false)? {
        Some(Value::Object(m)) => Ok(m),
        Some(v) if pyish::truthy(&v) => Err(Pass),
        _ => Ok(Map::new()),
    }
}

/// 画面から来た編集中の対象（保存前の物も）を、値ごとの決まりに渡す形にする（navi_web._variant_job）。
pub(crate) fn job_of(data: &Map<String, Value>) -> Map<String, Value> {
    let mut job: Map<String, Value> = JOB_KEYS.iter().map(|k| (k.to_string(), data.get(*k).cloned().unwrap_or(Value::Null))).collect();
    job.insert("source".into(), json!("rne"));
    job
}

pub(crate) fn post_variants_preview(core: &Core, ask: &Ask, _: &[String]) -> Reply {
    answer_preview(core, ask).unwrap_or_else(|_| Reply::pass())
}

fn answer_preview(core: &Core, ask: &Ask) -> R<Reply> {
    let data = body_object(ask)?;
    let cfg = config::read(core)?;
    let b = core.bases().ok_or(Pass)?;
    let job = job_of(&data);
    // RNE の条件欄の項目と、表側（読めなければ null）
    let mut conditions: Option<Vec<Cond>> = None;
    let mut side: Vec<String> = Vec::new();
    if let Some(rp) = config::rne_path(core, &job, &cfg) {
        if !rp.is_empty() && std::fs::metadata(&rp).map(|m| m.is_file()).unwrap_or(false) {
            conditions = rnelayout::read_conditions(&rp)?;
            side = rnelayout::read_layout(&rp)?.map(|l| l.side).unwrap_or_default();
        }
    }
    let v = config::normalize_variants(job.get("variants").unwrap_or(&Value::Null))?;
    let item = v["item"].as_str().unwrap_or("").to_string();
    let empty = Map::new();
    let settings = cfg.get("settings").and_then(Value::as_object).unwrap_or(&empty);
    let counted = if item.is_empty() { None } else { load_variant_count(core, &job, &cfg, &item)? };
    // 数えた値と行数（値が無い・行数が無い控えは Python が KeyError になる）
    let mut counted_rows: Vec<(String, Value)> = Vec::new();
    if let Some(c) = &counted {
        match c.get("values") {
            None | Some(Value::Null) => {}
            Some(Value::Array(xs)) => {
                for x in xs {
                    let o = x.as_object().ok_or(Pass)?;
                    let value = o.get("value").and_then(Value::as_str).ok_or(Pass)?;
                    counted_rows.push((value.to_string(), o.get("rows").cloned().ok_or(Pass)?));
                }
            }
            Some(_) => return Err(Pass),
        }
    }
    let rows_of = |value: &str| counted_rows.iter().rev().find(|(k, _)| k == value).map(|(_, r)| r.clone()).unwrap_or(Value::Null);
    let all = v["scope"] == json!("all");
    let listed: Vec<String> = v["values"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect();
    let values: Vec<String> = if all { counted_rows.iter().map(|(k, _)| k.clone()).collect() } else { listed.clone() };
    let error = name_error(&v);
    let enabled_job = |job: &Map<String, Value>| {
        let mut j = job.clone();
        let mut vv = v.clone();
        vv["enabled"] = json!(true);
        j.insert("variants".into(), vv);
        j
    };
    let path_of = |folder: &str, file: &str| {
        let one = Map::from_iter([("output_folder".to_string(), json!(folder))]);
        let dir = joinplan::output_folder(&b, &one, &cfg);
        (paths::join(&dir, file), dir)
    };
    let mut files: Vec<Value> = Vec::new();
    if !values.is_empty() && error.is_empty() {
        // Python は失敗を文字にして返す。その文は Rust では作れないので Python へ
        let Ok(ones) = variants::variant_jobs(core, &enabled_job(&job), &cfg, core.now(), &values)? else { return Err(Pass) };
        for one in ones {
            let (path, folder) = path_of(&one.folder, &one.file);
            files.push(json!({"value": one.value, "file": one.file, "folder": folder, "path": path, "rows": rows_of(&one.value)}));
        }
    }
    // 出てきた値すべてで、まだ数えていなければ、RNE のいまの値を例にした見本の名前
    let mut sample: Vec<Value> = Vec::new();
    if all && values.is_empty() && error.is_empty() && !item.is_empty() {
        let keys: Vec<String> =
            conditions.iter().flatten().find(|c| c.name == item).map(|c| c.keys.iter().take(1).cloned().collect()).unwrap_or_default();
        if let Ok(ones) = variants::variant_jobs(core, &enabled_job(&job), &cfg, core.now(), &keys)? {
            for one in ones {
                let (path, folder) = path_of(&one.folder, &one.file);
                sample.push(json!({"value": one.value, "file": one.file, "folder": folder, "path": path}));
            }
        }
    }
    // 取り方と、並列のときに同時に動かす数の見込み
    let how = method(&v, settings);
    let configured = match settings.get("api_parallel_lines") {
        None => PARALLEL_LINES_DEFAULT,
        Some(x) if !pyish::truthy(x) => 1,
        Some(Value::String(t)) => pyish::parse_int(t).map_err(|_| Pass)?.ok_or(Pass)?,
        Some(x @ (Value::Number(_) | Value::Bool(_))) => pyish::int_or(Some(x), 1).map_err(|_| Pass)?,
        Some(_) => return Err(Pass),
    };
    let lines = configured.min(if listed.is_empty() { 1 } else { listed.len() as i64 }).max(1);
    let cond_json = conditions.as_ref().map(|cs| {
        cs.iter()
            .map(
                |c| json!({"name": c.name, "keys": c.keys, "code": c.code, "id": c.id, "value": c.value, "range": c.range, "date": c.date}),
            )
            .collect::<Vec<_>>()
    });
    Ok(Reply::json(
        200,
        &json!({
            "ok": error.is_empty(), "error": error, "conditions": cond_json, "files": files, "tokens": TOKENS,
            "method": how, "method_name": method_name(how), "default_method": default_method(settings),
            "parallel_lines": lines, "side_has_item": !item.is_empty() && side.contains(&item),
            "counted": counted, "sample": sample, "max_found": MAX_FOUND,
        }),
    ))
}
