//! 登録内容の持ち出し（GET /api/bundle/info・GET /api/bundle/export）。lib/navi_bundle.py・lib/navi_web.py の受け口と同じ答えを返す。
//!
//! 対象の登録・自動実行の予定・読取マスタ・結合マスタ・クエリを、素の JSON にして 1 つの ZIP にまとめる。id は持ち出さず、
//! 結び直しは名前で行う。持ち込み（POST /api/bundle/import）は、書き込みを移す段で足す。

use crate::config::{self, Pass};
use crate::http::{Ask, Reply};
use crate::masters::{
    self, dumps_indent1, export_doc, file_reply, pick, renormalize, LAYOUT_EXPORT_KIND, QUERY_EXPORT_KIND, RECIPE_EXPORT_KIND,
};
use crate::{applog, mlang, pyish, routes::Core};
use chrono::{Datelike, Timelike};
use serde_json::{json, Map, Value};

type R<T> = Result<T, Pass>;

const PARTS: [&str; 5] = ["jobs", "schedules", "layouts", "recipes", "queries"];
const SCHEDULE_TYPES: [&str; 5] = ["daily", "weekdays", "monthly", "specific_dates", "interval"];

fn label(p: &str) -> &'static str {
    match p {
        "jobs" => "対象の登録",
        "schedules" => "自動実行の予定",
        "layouts" => "読取マスタ",
        "recipes" => "結合マスタ",
        _ => "クエリ（Power Query）",
    }
}

fn file_of(p: &str) -> &'static str {
    match p {
        "jobs" => "jobs.json",
        "schedules" => "schedules.json",
        "layouts" => "text-layouts.json",
        "recipes" => "join-recipes.json",
        _ => "m-queries.json",
    }
}

fn kind_of(p: &str) -> &'static str {
    match p {
        "jobs" => "datarelay-jobs",
        "schedules" => "datarelay-schedules",
        "layouts" => LAYOUT_EXPORT_KIND,
        "recipes" => RECIPE_EXPORT_KIND,
        _ => QUERY_EXPORT_KIND,
    }
}

/// wanted_parts: 画面から来た「どれを入れるか」を、決まった並びの一覧へ。無ければ全部。
fn wanted_parts(raw: Option<&str>) -> Vec<&'static str> {
    let Some(raw) = raw else { return PARTS.to_vec() };
    let want: Vec<String> = raw.split(',').map(|x| pyish::strip(x).to_string()).collect();
    if want.is_empty() || want.iter().any(|w| w == "all") {
        return PARTS.to_vec();
    }
    PARTS.iter().copied().filter(|p| want.iter().any(|w| w == p)).collect()
}

/// _text: str(v)[:limit]（None は空。前後の空白は落とさない）。
fn text(v: Option<&Value>, limit: usize) -> String {
    match v {
        None | Some(Value::Null) => String::new(),
        Some(v) => pyish::head(&pyish::py_str(v), limit),
    }
}

fn truthy(v: Option<&Value>) -> bool {
    v.is_some_and(pyish::truthy)
}

// ---- 対象の登録 ---------------------------------------------------------------

fn names_of(cfg: &Map<String, Value>, key: &str) -> std::collections::HashMap<String, String> {
    masters::list(cfg, key).iter().filter_map(|x| Some((x.get("id")?.as_str()?.to_string(), pyish::text_or_empty(x.get("name"))))).collect()
}

/// job_export_one: 1 件を持ち出す形へ。id は落とし、結び直しのための名前を足す。
fn job_export_one(job: &Value, layout: &str, recipe: &str, query: &str, post_query: &str) -> R<Value> {
    let mut out = job.as_object().cloned().ok_or(Pass)?;
    for k in ["id", "schedules"] {
        out.shift_remove(k);
    }
    match out.get("post").cloned() {
        Some(Value::Object(post)) if truthy(post.get("enabled")) || truthy(post.get("steps")) || truthy(post.get("query_id")) => {
            let mut post = post;
            post.shift_remove("query_id");
            if !post_query.is_empty() {
                post.insert("query_name".into(), json!(pyish::head(post_query, 120)));
            }
            out.insert("post".into(), Value::Object(post));
        }
        _ => {
            out.shift_remove("post");
        }
    }
    for k in ["layout_id", "recipe_id", "query_id"] {
        out.shift_remove(k);
    }
    if !truthy(out.get("query_out")) {
        out.shift_remove("query_out");
    }
    let keep_variants = match out.get("variants") {
        Some(Value::Object(v)) => truthy(v.get("enabled")) || truthy(v.get("item")) || truthy(v.get("values")),
        _ => false,
    };
    if !keep_variants {
        out.shift_remove("variants");
    }
    if !truthy(out.get("viewer")) {
        out.shift_remove("viewer");
    }
    if !truthy(out.get("group")) {
        out.shift_remove("group");
    }
    for (k, v) in [("layout_name", layout), ("recipe_name", recipe), ("mquery_name", query)] {
        if !v.is_empty() {
            out.insert(k.into(), json!(pyish::head(v, 120)));
        }
    }
    Ok(Value::Object(out))
}

fn id_name(names: &std::collections::HashMap<String, String>, v: Option<&Value>) -> R<String> {
    match v {
        None | Some(Value::Null) => Ok(String::new()),
        Some(Value::String(s)) => Ok(names.get(s).cloned().unwrap_or_default()),
        Some(x) if !pyish::truthy(x) => Ok(String::new()),
        Some(_) => Err(Pass), // 辞書の引き当てが決まらない型
    }
}

fn jobs_export(core: &Core, jobs: &[&Value], cfg: &Map<String, Value>) -> R<Value> {
    let (ln, rn, qn) = (names_of(cfg, "text_layouts"), names_of(cfg, "join_recipes"), names_of(cfg, "m_queries"));
    let mut items = Vec::new();
    for j in jobs {
        let post_qid = match j.get("post") {
            Some(Value::Object(p)) => id_name(&qn, p.get("query_id"))?,
            _ => String::new(),
        };
        items.push(job_export_one(
            j,
            &id_name(&ln, j.get("layout_id"))?,
            &id_name(&rn, j.get("recipe_id"))?,
            &id_name(&qn, j.get("query_id"))?,
            &post_qid,
        )?);
    }
    Ok(json!({"kind": "datarelay-jobs", "version": 1, "exported_at": now_text(core), "count": items.len(), "jobs": items}))
}

fn now_text(core: &Core) -> String {
    core.now().format("%Y-%m-%dT%H:%M:%S").to_string()
}

// ---- 自動実行の予定 -----------------------------------------------------------

/// Python の int(x)（JSON の値）。読めなければ None（ValueError・TypeError）。決まらない物は Pass。
fn py_int_of(v: &Value) -> R<Option<i128>> {
    Ok(match v {
        Value::Bool(b) => Some(i128::from(*b)),
        Value::Number(n) => match n.as_i64() {
            Some(i) => Some(i128::from(i)),
            None => {
                let f = n.as_f64().ok_or(Pass)?;
                if !f.is_finite() || f.abs() > 1e15 {
                    return Err(Pass);
                }
                Some(f.trunc() as i128)
            }
        },
        Value::String(s) => mlang::py_int(s).map_err(|_| Pass)?,
        _ => None,
    })
}

/// str(x).lstrip('-').isdigit()（ASCII の数字だけ。非 ASCII は決まらないので Pass）。
fn dashed_digits(v: &Value) -> R<bool> {
    let s = pyish::py_str(v);
    if !s.is_ascii() {
        return Err(Pass);
    }
    let t = s.trim_start_matches('-');
    Ok(!t.is_empty() && t.bytes().all(|b| b.is_ascii_digit()))
}

/// 配列（または文字列〈1 字ずつ〉）の要素。Python の `x or []` を回す形。
fn iter_items(v: Option<&Value>) -> R<Vec<Value>> {
    match v {
        None | Some(Value::Null) => Ok(vec![]),
        Some(Value::Array(a)) => Ok(a.clone()),
        Some(Value::String(s)) => Ok(s.chars().map(|c| json!(c.to_string())).collect()),
        Some(x) if !pyish::truthy(x) => Ok(vec![]),
        Some(_) => Err(Pass),
    }
}

fn valid_time(tm: &str) -> R<bool> {
    if !tm.is_ascii() {
        return Err(Pass); // \d が非 ASCII の数字に当たる
    }
    let t = tm.strip_suffix('\n').unwrap_or(tm); // `$` は末尾の改行の手前にも当たる
    let re = fancy_regex::Regex::new(r"^([01]?[0-9]|2[0-3]):([0-5][0-9])$").map_err(|_| Pass)?;
    Ok(re.is_match(t).unwrap_or(false))
}

/// normalize_rule: 予定 1 件を整える（id は置いていく）。
fn normalize_rule(rule: &Value) -> R<Value> {
    let r = match rule {
        Value::Object(m) => m.clone(),
        Value::Null => Map::new(),
        x if !pyish::truthy(x) => Map::new(),
        _ => return Err(Pass),
    };
    let or = |k: &str, d: &str| {
        let v = r.get(k);
        if truthy(v) {
            pyish::py_str(v.unwrap_or(&Value::Null))
        } else {
            d.to_string()
        }
    };
    let kind = or("type", "daily");
    let kind = if SCHEDULE_TYPES.contains(&kind.as_str()) { kind } else { "daily".to_string() };
    let tm = or("time", "06:00");
    let tm = if valid_time(&tm)? { tm } else { "06:00".to_string() };
    let enabled = r.get("enabled").is_none_or(pyish::truthy);
    let name = pyish::head(&or("name", "実行ルール"), 80);
    let mut out = Map::new();
    out.insert("enabled".into(), json!(enabled));
    out.insert("name".into(), json!(name));
    out.insert("type".into(), json!(kind));
    out.insert("time".into(), json!(tm));
    match kind.as_str() {
        "interval" => {
            let raw = if truthy(r.get("interval_minutes")) { r["interval_minutes"].clone() } else { json!(60) };
            out.insert("interval_minutes".into(), json!(py_int_of(&raw)?.map_or(60, |n| n.max(1)) as i64));
        }
        "weekdays" => {
            let mut days = std::collections::BTreeSet::new();
            for x in iter_items(r.get("weekdays"))? {
                if dashed_digits(&x)? {
                    if let Some(n) = py_int_of(&x)?.filter(|n| (0..=6).contains(n)) {
                        days.insert(n as i64);
                    }
                }
            }
            out.insert("weekdays".into(), json!(days));
        }
        "monthly" => {
            let mut days = std::collections::BTreeSet::new();
            for x in iter_items(r.get("month_days"))? {
                if dashed_digits(&x)? {
                    if let Some(n) = py_int_of(&x)?.filter(|n| (1..=31).contains(n) || *n == -1) {
                        days.insert(n as i64);
                    }
                }
            }
            out.insert("month_days".into(), if days.is_empty() { json!([1]) } else { json!(days) });
        }
        "specific_dates" => {
            let mut dates = Vec::new();
            for x in iter_items(r.get("dates"))? {
                let s = pyish::py_str(&x);
                if !s.is_ascii() {
                    return Err(Pass);
                }
                let b = s.as_bytes();
                let ok = b.len() >= 10
                    && b[..4].iter().all(u8::is_ascii_digit)
                    && b[4] == b'-'
                    && b[5..7].iter().all(u8::is_ascii_digit)
                    && b[7] == b'-'
                    && b[8..10].iter().all(u8::is_ascii_digit);
                if ok {
                    dates.push(json!(pyish::head(&s, 10)));
                }
            }
            dates.truncate(200);
            out.insert("dates".into(), json!(dates));
        }
        _ => {}
    }
    Ok(Value::Object(out))
}

fn schedules_export(core: &Core, jobs: &[&Value]) -> R<Value> {
    let mut items = Vec::new();
    let mut total = 0;
    for j in jobs {
        let rules: Vec<Value> = iter_items(j.get("schedules"))?.iter().map(normalize_rule).collect::<R<_>>()?;
        if rules.is_empty() {
            continue;
        }
        total += rules.len();
        items.push(json!({"job_name": text(j.get("name"), 120), "schedules": rules}));
    }
    Ok(json!({"kind": "datarelay-schedules", "version": 1, "exported_at": now_text(core), "count": total, "jobs": items}))
}

// ---- ZIP と 読み物 -------------------------------------------------------------

fn count_of(part: &str, payload: &Value) -> usize {
    match part {
        "schedules" => payload["jobs"].as_array().map_or(0, |a| a.iter().map(|x| x["schedules"].as_array().map_or(0, Vec::len)).sum()),
        "jobs" => payload["jobs"].as_array().map_or(0, Vec::len),
        "layouts" => payload["layouts"].as_array().map_or(0, Vec::len),
        "recipes" => payload["recipes"].as_array().map_or(0, Vec::len),
        _ => payload["queries"].as_array().map_or(0, Vec::len),
    }
}

fn readme_text(core: &Core, parts: &[&str], counts: &Map<String, Value>, app_version: &str) -> String {
    let mut lines: Vec<String> =
        vec!["DataRelay 登録内容の持ち出し".into(), String::new(), format!("書き出した日時: {}", core.now().format("%Y-%m-%d %H:%M:%S"))];
    if !app_version.is_empty() {
        lines.push(format!("書き出したアプリの版: {app_version}"));
    }
    lines.push(String::new());
    lines.push("入っているもの:".into());
    for p in PARTS {
        if parts.contains(&p) {
            // {PART_FILE:<20}（文字数で左寄せ）
            let f = file_of(p);
            lines.push(format!(
                "  {f}{} {}  {}件",
                " ".repeat(20usize.saturating_sub(f.chars().count())),
                label(p),
                counts.get(p).and_then(Value::as_u64).unwrap_or(0)
            ));
        }
    }
    for l in [
        "",
        "戻し方:",
        "  アプリの「共通設定」→「登録内容の持ち出し・持ち込み」で、このZIPをそのまま渡してください。",
        "  同じ名前のものは置き換え、無いものは追加します（登録済みのほかのものは消しません）。",
        "",
        "中身について:",
        "  ・素のJSONです。ZIPを開けば、そのまま読めます。",
        "  ・text-layouts.json と join-recipes.json は、これまでの単体の持ち込みへ",
        "    そのまま渡すこともできます。",
        "  ・対象が使う読取マスタ・結合マスタ・クエリは、名前で結び直します。",
        "  ・自動実行の予定は、対象の名前で結び直します。",
        "  ・共通設定（各種フォルダーの場所・接続先・控えの置き場所）は入っていません。",
        "    PCごとに違うものなので、持ち込むと他人のフォルダーを指したまま動き出します。",
        "  ・実行の実績（いつ何件出したか）も入っていません。",
        "",
    ] {
        lines.push(l.to_string());
    }
    lines.join("\n")
}

/// DOS 形式の（時刻, 日付）。Python の zipfile は、書いた時刻（年は 1980 以降）を入れる。
fn dos_time(core: &Core) -> (u16, u16) {
    let n = core.now();
    let date = ((n.year().clamp(1980, 2107) - 1980) as u16) << 9 | (n.month() as u16) << 5 | n.day() as u16;
    let time = (n.hour() as u16) << 11 | (n.minute() as u16) << 5 | (n.second() / 2) as u16;
    (time, date)
}

// ---- 受け口 -------------------------------------------------------------------

/// GET /api/bundle/info … いま持ち出せるものと、その件数。
pub(crate) fn get_info(core: &Core, _: &Ask, _: &[String]) -> Reply {
    answer_info(core).unwrap_or_else(|_| Reply::pass())
}

fn answer_info(core: &Core) -> R<Reply> {
    let cfg = config::read(core)?;
    let jobs = masters::jobs(&cfg);
    let mut schedules = 0;
    for j in jobs {
        schedules += iter_items(j.get("schedules"))?.len();
    }
    let counts = json!({"jobs": jobs.len(), "schedules": schedules, "layouts": masters::list(&cfg, "text_layouts").len(),
                        "recipes": masters::list(&cfg, "join_recipes").len(), "queries": masters::list(&cfg, "m_queries").len()});
    let parts: Vec<Value> = PARTS.iter().map(|p| json!({"part": p, "label": label(p), "file": file_of(p), "count": counts[p]})).collect();
    Ok(Reply::json(200, &json!({"ok": true, "parts": parts, "counts": counts})))
}

/// GET /api/bundle/export … 選んだものを ZIP で持ち出す。
pub(crate) fn get_export(core: &Core, ask: &Ask, _: &[String]) -> Reply {
    answer_export(core, ask).unwrap_or_else(|_| Reply::pass())
}

fn answer_export(core: &Core, ask: &Ask) -> R<Reply> {
    let parts = wanted_parts(applog::query_arg(ask.query, "parts").as_deref());
    if parts.is_empty() {
        return Ok(Reply::json(400, &json!({"ok": false, "error": "持ち出すものを1つ以上選んでください"})));
    }
    let job_ids: Vec<String> = applog::query_arg(ask.query, "job_ids")
        .unwrap_or_default()
        .split(',')
        .map(|x| pyish::strip(x).to_string())
        .filter(|x| !x.is_empty())
        .collect();
    let cfg = config::read(core)?;
    let all_jobs = masters::jobs(&cfg);
    let id_of = |j: &Value| j.get("id").and_then(Value::as_str).unwrap_or("").to_string();
    if !job_ids.is_empty() && !all_jobs.iter().any(|j| job_ids.contains(&id_of(j))) {
        return Ok(Reply::json(404, &json!({"ok": false, "error": "選ばれた対象が見つかりません"})));
    }
    let jobs: Vec<&Value> = all_jobs.iter().filter(|j| job_ids.is_empty() || job_ids.contains(&id_of(j))).collect();
    let mut payloads: Vec<(&str, Value)> = Vec::new();
    let want = !job_ids.is_empty();
    for p in PARTS {
        if !parts.contains(&p) {
            continue;
        }
        let v = match p {
            "jobs" => jobs_export(core, &jobs, &cfg)?,
            "schedules" => schedules_export(core, &jobs)?,
            "layouts" => {
                let mut lays = masters::list(&cfg, "text_layouts").to_vec();
                if want {
                    // 選んだ対象が使う読取マスタ（対象の直接の指定と、結合マスタの取り込み元）だけに絞る
                    let recipes: Vec<&Value> = masters::list(&cfg, "join_recipes").iter().collect();
                    let job_recipes: Vec<Option<&str>> = jobs.iter().map(|j| j.get("recipe_id").and_then(Value::as_str)).collect();
                    let mut used: Vec<Option<String>> =
                        jobs.iter().map(|j| j.get("layout_id").and_then(Value::as_str).map(String::from)).collect();
                    for r in recipes.iter().filter(|r| job_recipes.contains(&r["id"].as_str())) {
                        for s in r.get("sources").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]) {
                            used.push(s.get("layout_id").and_then(Value::as_str).map(String::from));
                        }
                    }
                    lays.retain(|x| used.contains(&x.get("id").and_then(Value::as_str).map(String::from)));
                }
                let items = renormalize(&pick(&lays, &[]), config::normalize_layout)?;
                export_doc(core, LAYOUT_EXPORT_KIND, "layouts", &items, &["id"])
            }
            "recipes" => {
                let mut recs = masters::list(&cfg, "join_recipes").to_vec();
                if want {
                    let ids: Vec<Option<&str>> = jobs.iter().map(|j| j.get("recipe_id").and_then(Value::as_str)).collect();
                    recs.retain(|x| ids.contains(&x.get("id").and_then(Value::as_str)));
                }
                let items = renormalize(&pick(&recs, &[]), config::normalize_recipe)?;
                export_doc(core, RECIPE_EXPORT_KIND, "recipes", &items, &["id"])
            }
            _ => {
                let mut qs = masters::list(&cfg, "m_queries").to_vec();
                if want {
                    let ids: Vec<Option<&str>> = jobs.iter().map(|j| j.get("query_id").and_then(Value::as_str)).collect();
                    qs.retain(|x| ids.contains(&x.get("id").and_then(Value::as_str)));
                }
                let items: Vec<Value> = qs.iter().filter_map(|x| x.as_object().map(config::normalize_query)).collect();
                export_doc(core, QUERY_EXPORT_KIND, "queries", &items, &["id", "updated_at"])
            }
        };
        payloads.push((p, v));
    }
    let mut counts = Map::new();
    for (p, v) in &payloads {
        counts.insert((*p).to_string(), json!(count_of(p, v)));
    }
    let app_version = crate::version::version().to_string();
    let present: Vec<&str> = payloads.iter().map(|(p, _)| *p).collect();
    let manifest = json!({"kind": "datarelay-bundle", "version": 1, "exported_at": now_text(core), "app_version": app_version,
        "parts": present.iter().map(|p| json!({"part": p, "label": label(p), "file": file_of(p), "kind": kind_of(p), "count": counts[*p]})).collect::<Vec<_>>(),
        "counts": counts});
    let mut files: Vec<(&str, Vec<u8>)> =
        vec![("manifest.json", dumps_indent1(&manifest)), ("README.txt", readme_text(core, &present, &counts, &app_version).into_bytes())];
    for (p, v) in &payloads {
        files.push((file_of(p), dumps_indent1(v)));
    }
    let blob = mlang::zip_bytes(&files, dos_time(core));
    // 1 つだけなら、その名前で。対象を選んだなら、その対象の名前で
    let mut name_label = if parts.len() == 1 { label(parts[0]).to_string() } else { "登録内容".to_string() };
    if !job_ids.is_empty() {
        let picked: Vec<String> = jobs.iter().map(|j| pyish::text_or_empty(j.get("name"))).collect();
        name_label = if picked.len() == 1 { picked[0].clone() } else { format!("選んだ{}件", picked.len()) };
    }
    let name = format!("DataRelay_{}_{}.zip", masters::safe_file_label(&name_label, 60), core.now().format("%Y%m%d_%H%M%S"));
    core.log(&format!(
        "BUNDLE_EXPORT parts={} job_ids={} counts={} size={} file={name}",
        masters::py_list(&parts.iter().map(|p| p.to_string()).collect::<Vec<_>>()),
        if job_ids.is_empty() { "all".to_string() } else { job_ids.len().to_string() },
        pyish::py_str(&Value::Object(counts.clone())),
        blob.len()
    ));
    let mut reply = file_reply(blob, "application/zip", format!("attachment; filename*=UTF-8''{}", masters::url_quote(&name)));
    reply.headers.push(("Cache-Control".into(), "no-store".into()));
    Ok(reply)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Python の navi_bundle.normalize_rule で作った答え（入力と答えの組）。
    const CASES: &str = r#"[[{"type": "daily", "time": "6:05", "name": "毎日"}, {"enabled": true, "name": "毎日", "type": "daily", "time": "6:05"}], [{"type": "weekdays", "weekdays": [1, "3", "x", 9, -1, "6", 1.5, null, "-2"], "time": "23:59"}, {"enabled": true, "name": "実行ルール", "type": "weekdays", "time": "23:59", "weekdays": [1, 3, 6]}], [{"type": "weekdays", "weekdays": "135"}, {"enabled": true, "name": "実行ルール", "type": "weekdays", "time": "06:00", "weekdays": [1, 3, 5]}], [{"type": "weekdays", "weekdays": []}, {"enabled": true, "name": "実行ルール", "type": "weekdays", "time": "06:00", "weekdays": []}], [{"type": "monthly", "month_days": [1, 15, "31", 32, 0, -1, "-1", -2, "x"], "time": "00:00"}, {"enabled": true, "name": "実行ルール", "type": "monthly", "time": "00:00", "month_days": [-1, 1, 15, 31]}], [{"type": "monthly"}, {"enabled": true, "name": "実行ルール", "type": "monthly", "time": "06:00", "month_days": [1]}], [{"type": "specific_dates", "dates": ["2026-12-24", "2026/12/25", "2026-1-1", "x", "2026-12-31T10:00", null, 5], "time": "24:00"}, {"enabled": true, "name": "実行ルール", "type": "specific_dates", "time": "06:00", "dates": ["2026-12-24", "2026-12-31"]}], [{"type": "specific_dates", "dates": "2026-12-24"}, {"enabled": true, "name": "実行ルール", "type": "specific_dates", "time": "06:00", "dates": []}], [{"type": "interval", "interval_minutes": "30", "time": "12:30"}, {"enabled": true, "name": "実行ルール", "type": "interval", "time": "12:30", "interval_minutes": 30}], [{"type": "interval", "interval_minutes": 0}, {"enabled": true, "name": "実行ルール", "type": "interval", "time": "06:00", "interval_minutes": 60}], [{"type": "interval", "interval_minutes": "x"}, {"enabled": true, "name": "実行ルール", "type": "interval", "time": "06:00", "interval_minutes": 60}], [{"type": "interval", "interval_minutes": -5}, {"enabled": true, "name": "実行ルール", "type": "interval", "time": "06:00", "interval_minutes": 1}], [{"type": "interval", "interval_minutes": [1]}, {"enabled": true, "name": "実行ルール", "type": "interval", "time": "06:00", "interval_minutes": 60}], [{"type": "interval"}, {"enabled": true, "name": "実行ルール", "type": "interval", "time": "06:00", "interval_minutes": 60}], [{"type": "bad", "time": "9:7"}, {"enabled": true, "name": "実行ルール", "type": "daily", "time": "06:00"}], [{"type": null, "time": null, "name": null, "enabled": null}, {"enabled": false, "name": "実行ルール", "type": "daily", "time": "06:00"}], [{"enabled": false, "name": "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx"}, {"enabled": false, "name": "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx", "type": "daily", "time": "06:00"}], [{"enabled": 0, "type": "daily", "time": "12:60"}, {"enabled": false, "name": "実行ルール", "type": "daily", "time": "06:00"}], [{}, {"enabled": true, "name": "実行ルール", "type": "daily", "time": "06:00"}], [null, {"enabled": true, "name": "実行ルール", "type": "daily", "time": "06:00"}], [{"type": "daily", "time": "06:00\n"}, {"enabled": true, "name": "実行ルール", "type": "daily", "time": "06:00\n"}], [{"type": "daily", "time": " 6:00"}, {"enabled": true, "name": "実行ルール", "type": "daily", "time": "06:00"}], [{"type": "interval", "interval_minutes": true}, {"enabled": true, "name": "実行ルール", "type": "interval", "time": "06:00", "interval_minutes": 1}], [{"type": "interval", "interval_minutes": 2.9}, {"enabled": true, "name": "実行ルール", "type": "interval", "time": "06:00", "interval_minutes": 2}], [{"type": "interval", "interval_minutes": "1_0"}, {"enabled": true, "name": "実行ルール", "type": "interval", "time": "06:00", "interval_minutes": 10}], [{"type": "weekdays", "weekdays": [true, false, 3.0, "0"]}, {"enabled": true, "name": "実行ルール", "type": "weekdays", "time": "06:00", "weekdays": [0]}]]"#;

    #[test]
    fn normalize_rule_matches_python() {
        let cases: Vec<Vec<Value>> = serde_json::from_str(CASES).unwrap();
        assert!(cases.len() > 20);
        for pair in cases {
            assert_eq!(normalize_rule(&pair[0]).ok(), Some(pair[1].clone()), "{}", pair[0]);
        }
    }

    #[test]
    fn wanted_parts_like_python() {
        assert_eq!(wanted_parts(None), PARTS.to_vec());
        assert_eq!(wanted_parts(Some("")), Vec::<&str>::new());
        assert_eq!(wanted_parts(Some("all")), PARTS.to_vec());
        assert_eq!(wanted_parts(Some("queries,jobs")), vec!["jobs", "queries"]);
        assert_eq!(wanted_parts(Some(" jobs , bad ")), vec!["jobs"]);
        assert_eq!(wanted_parts(Some("bad")), Vec::<&str>::new());
        assert_eq!(wanted_parts(Some("JOBS")), Vec::<&str>::new());
    }

    #[test]
    fn readme_lines_are_padded_by_characters() {
        let f = "text-layouts.json";
        assert_eq!(format!("  {f}{} x", " ".repeat(20usize.saturating_sub(f.chars().count()))), "  text-layouts.json    x");
    }
}
