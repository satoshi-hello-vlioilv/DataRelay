//! 登録内容の持ち出し（GET /api/bundle/info・GET /api/bundle/export）。lib/navi_bundle.py・lib/navi_web.py の受け口と同じ答えを返す。
//!
//! 対象の登録・自動実行の予定・読取マスタ・結合マスタ・クエリを、素の JSON にして 1 つの ZIP にまとめる。id は持ち出さず、
//! 結び直しは名前で行う。持ち込み（POST /api/bundle/import）は、同じ名前を置き換え、無いものを足す。

use crate::config::{self, Pass};
use crate::http::{Ask, Reply};
use crate::masters::{
    self, dumps_indent1, export_doc, file_reply, pick, renormalize, LAYOUT_EXPORT_KIND, QUERY_EXPORT_KIND, RECIPE_EXPORT_KIND,
};
use crate::{applog, mlang, pyish, routes::Core};
use chrono::{Datelike, Timelike};
use serde_json::{json, Map, Value};

type R<T> = Result<T, Pass>;

pub(crate) const PARTS: [&str; 5] = ["jobs", "schedules", "layouts", "recipes", "queries"];
const SCHEDULE_TYPES: [&str; 5] = ["daily", "weekdays", "monthly", "specific_dates", "interval"];

pub(crate) fn label(p: &str) -> &'static str {
    match p {
        "jobs" => "対象の登録",
        "schedules" => "自動実行の予定",
        "layouts" => "読取マスタ",
        "recipes" => "結合マスタ",
        _ => "クエリ（Power Query）",
    }
}

pub(crate) fn file_of(p: &str) -> &'static str {
    match p {
        "jobs" => "jobs.json",
        "schedules" => "schedules.json",
        "layouts" => "text-layouts.json",
        "recipes" => "join-recipes.json",
        _ => "m-queries.json",
    }
}

pub(crate) fn kind_of(p: &str) -> &'static str {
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

fn id_name(names: &std::collections::HashMap<String, String>, v: Option<&Value>) -> String {
    v.and_then(Value::as_str).and_then(|s| names.get(s)).cloned().unwrap_or_default()
}

fn jobs_export(core: &Core, jobs: &[&Value], cfg: &Map<String, Value>) -> R<Value> {
    let (ln, rn, qn) = (names_of(cfg, "text_layouts"), names_of(cfg, "join_recipes"), names_of(cfg, "m_queries"));
    let mut items = Vec::new();
    for j in jobs {
        let post_qid = match j.get("post") {
            Some(Value::Object(p)) => id_name(&qn, p.get("query_id")),
            _ => String::new(),
        };
        items.push(job_export_one(
            j,
            &id_name(&ln, j.get("layout_id")),
            &id_name(&rn, j.get("recipe_id")),
            &id_name(&qn, j.get("query_id")),
            &post_qid,
        )?);
    }
    Ok(json!({"kind": "datarelay-jobs", "version": 1, "exported_at": now_text(core), "count": items.len(), "jobs": items}))
}

fn now_text(core: &Core) -> String {
    core.now().format("%Y-%m-%dT%H:%M:%S").to_string()
}

// ---- 自動実行の予定 -----------------------------------------------------------

/// 整数として読む（JSON の数・真偽・数字の字〈全角も〉。小数は切り捨て）。読めなければ None。
fn whole(v: &Value) -> Option<i64> {
    match v {
        Value::Bool(b) => Some(i64::from(*b)),
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        Value::String(s) => pyish::int_text(s).ok().flatten(),
        _ => None,
    }
}

/// 日の番号の並び（曜日・月の日）。整数の字だけを読み、keep に合う物を小さい順に重なりなく返す。
fn day_numbers(v: Option<&Value>, keep: impl Fn(i64) -> bool) -> Vec<i64> {
    let digits = |x: &Value| pyish::ascii_number(&pyish::py_str(x)).trim_start_matches('-').bytes().all(|b| b.is_ascii_digit());
    let days: std::collections::BTreeSet<i64> = iter_items(v).iter().filter(|x| digits(x)).filter_map(whole).filter(|n| keep(*n)).collect();
    days.into_iter().collect()
}

/// 並び（文字列は 1 字ずつ。ほかの形は空）。
fn iter_items(v: Option<&Value>) -> Vec<Value> {
    match v {
        Some(Value::Array(a)) => a.clone(),
        Some(Value::String(s)) => s.chars().map(|c| json!(c.to_string())).collect(),
        _ => vec![],
    }
}

/// 時刻の書き方（H:MM・HH:MM）か。
fn valid_time(tm: &str) -> bool {
    let tm = tm.strip_suffix('\n').unwrap_or(tm);
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    let Some((h, m)) = tm.split_once(':') else { return false };
    matches!(h.len(), 1 | 2)
        && m.len() == 2
        && digits(h)
        && digits(m)
        && h.parse::<u32>().is_ok_and(|h| h < 24)
        && m.parse::<u32>().is_ok_and(|m| m < 60)
}

/// normalize_rule: 予定 1 件を整える（id は置いていく）。
fn normalize_rule(rule: &Value) -> Value {
    let r = rule.as_object().cloned().unwrap_or_default();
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
    let tm = if valid_time(&tm) { tm } else { "06:00".to_string() };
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
            out.insert("interval_minutes".into(), json!(whole(&raw).map_or(60, |n| n.max(1))));
        }
        "weekdays" => {
            out.insert("weekdays".into(), json!(day_numbers(r.get("weekdays"), |n| (0..=6).contains(&n))));
        }
        "monthly" => {
            // 月末は -1 で持つ
            let days = day_numbers(r.get("month_days"), |n| (1..=31).contains(&n) || n == -1);
            out.insert("month_days".into(), if days.is_empty() { json!([1]) } else { json!(days) });
        }
        "specific_dates" => {
            let mut dates = Vec::new();
            for x in iter_items(r.get("dates")) {
                let s = pyish::py_str(&x);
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
    Value::Object(out)
}

fn schedules_export(core: &Core, jobs: &[&Value]) -> R<Value> {
    let mut items = Vec::new();
    let mut total = 0;
    for j in jobs {
        let rules: Vec<Value> = iter_items(j.get("schedules")).iter().map(normalize_rule).collect();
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
        schedules += iter_items(j.get("schedules")).len();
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

/// 持ち出しの 1 部分ぶんの中身（_bundle_payloads の 1 部分）。持ち出しと、既定の設定（手元の中身との比べ・名前の一覧）が使う。
/// want は「選んだ対象だけに絞る」とき。読取マスタ・結合マスタ・クエリは、その対象が使う物だけにする。
pub(crate) fn part_payload(core: &Core, cfg: &Map<String, Value>, part: &str, jobs: &[&Value], want: bool) -> R<Value> {
    Ok(match part {
        "jobs" => jobs_export(core, jobs, cfg)?,
        "schedules" => schedules_export(core, jobs)?,
        "layouts" => {
            let mut lays = masters::list(cfg, "text_layouts").to_vec();
            if want {
                // 選んだ対象が使う読取マスタ（対象の直接の指定と、結合マスタの取り込み元）だけに絞る
                let recipes: Vec<&Value> = masters::list(cfg, "join_recipes").iter().collect();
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
            let mut recs = masters::list(cfg, "join_recipes").to_vec();
            if want {
                let ids: Vec<Option<&str>> = jobs.iter().map(|j| j.get("recipe_id").and_then(Value::as_str)).collect();
                recs.retain(|x| ids.contains(&x.get("id").and_then(Value::as_str)));
            }
            let items = renormalize(&pick(&recs, &[]), config::normalize_recipe)?;
            export_doc(core, RECIPE_EXPORT_KIND, "recipes", &items, &["id"])
        }
        _ => {
            let mut qs = masters::list(cfg, "m_queries").to_vec();
            if want {
                let ids: Vec<Option<&str>> = jobs.iter().map(|j| j.get("query_id").and_then(Value::as_str)).collect();
                qs.retain(|x| ids.contains(&x.get("id").and_then(Value::as_str)));
            }
            let items: Vec<Value> = qs.iter().filter_map(|x| x.as_object().map(config::normalize_query)).collect();
            export_doc(core, QUERY_EXPORT_KIND, "queries", &items, &["id", "updated_at"])
        }
    })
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
        payloads.push((p, part_payload(core, &cfg, p, &jobs, want)?));
    }
    let mut counts = Map::new();
    for (p, v) in &payloads {
        counts.insert((*p).to_string(), json!(count_of(p, v)));
    }
    let app_version = crate::version::running(core);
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

// ==== 持ち込み（POST /api/bundle/import）=======================================================

/// 持ち出しの ZIP の中の 1 つのファイルの上限（展開したあと。Python の ZIP_PART_MAX）。
const ZIP_PART_MAX: usize = 256 * 1024 * 1024;
/// 1 つの部分から読む件数の上限。
const MAX_ITEMS: usize = 2000;

/// 部分の読み取り結果（部分ごとの JSON・覚書・読めなかった理由）。
struct Read {
    bodies: Vec<(&'static str, Value)>,
    manifest: Map<String, Value>,
    bad: Vec<String>,
}

/// ZIP の中の JSON の部品を読む。読めなければ理由の文。
fn read_part(zip: &mlang::ZipView, f: &str) -> Result<Value, String> {
    let raw = match zip.size(f) {
        Some(n) if n > ZIP_PART_MAX => Err(format!("大きすぎます（展開すると {} MB。{} MB まで）", n >> 20, ZIP_PART_MAX >> 20)),
        _ => zip.read(f, ZIP_PART_MAX).ok().flatten().ok_or_else(|| "壊れているか、対応していない形です".to_string()),
    };
    raw.and_then(|raw| masters::parse_json(&masters::utf8_sig(&raw))).map_err(|why| format!("{f} を読めません: {why}"))
}

/// 一式の ZIP を読む。DataRelay の部品が 1 つも無い ZIP（EXCEL など）と、ZIP でない物は None。読めない部品は理由を添えて飛ばす。
fn read_zip(blob: &[u8]) -> Option<Read> {
    if !blob.starts_with(b"PK") {
        return None;
    }
    let refuse = |msg: String| Some(Read { bodies: vec![], manifest: Map::new(), bad: vec![msg] });
    let Ok(zip) = mlang::ZipView::open(blob) else { return refuse("ZIPとして読めません".into()) };
    let names = zip.names();
    if !(names.contains(&"manifest.json") || PARTS.iter().any(|p| names.contains(&file_of(p)))) {
        return None; // EXCEL など
    }
    let (mut bodies, mut bad, mut manifest) = (Vec::new(), Vec::new(), Map::new());
    if names.contains(&"manifest.json") {
        // 辞書でなければ、空として扱う（kind の確かめも掛からない）
        match read_part(&zip, "manifest.json") {
            Ok(Value::Object(m)) => manifest = m,
            Ok(_) => {}
            Err(why) => bad.push(why),
        }
    }
    if let Some(k) = manifest.get("kind").filter(|k| pyish::truthy(k)) {
        if pyish::py_str(k) != "datarelay-bundle" {
            return refuse(format!("DataRelay の持ち出しファイルではありません（kind={}）", pyish::py_str(k)));
        }
    }
    for p in PARTS_IN_FILE_ORDER {
        let f = file_of(p);
        if !names.contains(&f) {
            continue;
        }
        let body = match read_part(&zip, f) {
            Ok(v) => v,
            Err(why) => {
                bad.push(why);
                continue;
            }
        };
        let ok = body.as_object().is_some_and(|m| pyish::text_or_empty(m.get("kind")) == kind_of(p));
        if !ok {
            bad.push(format!("{f} の中身が {} ではありません", label(p)));
            continue;
        }
        bodies.push((p, body));
    }
    if bodies.is_empty() && bad.is_empty() {
        bad.push("取り込めるものが1件も入っていません".into());
    }
    Some(Read { bodies, manifest, bad })
}

/// read_zip が部品を見る順（PART_FILE の並び）。
const PARTS_IN_FILE_ORDER: [&str; 5] = ["jobs", "schedules", "layouts", "recipes", "queries"];

/// validate_job（駄目な理由の一覧。空なら通す）。
fn validate_job(job: &Map<String, Value>) -> Vec<String> {
    let t = |k: &str| pyish::text_or_empty(job.get(k));
    let mut bad = Vec::new();
    if pyish::strip(&t("name")).is_empty() {
        bad.push("名前がありません".to_string());
    }
    let src = if truthy(job.get("source")) { t("source") } else { "rne".to_string() };
    if !crate::settings::JOB_SOURCES.contains(&src.as_str()) {
        bad.push(format!("入力の種類が分かりません（{src}）"));
    }
    if src == "rne" {
        let rne = if truthy(job.get("rne")) { t("rne") } else { t("rne_path") };
        if pyish::strip(&rne).is_empty() {
            bad.push("RNEの指定がありません".to_string());
        }
    }
    if src == "text" && pyish::strip(&t("text_path")).is_empty() {
        bad.push("読み込むテキストの指定がありません".to_string());
    }
    if src == "folder" && crate::folderlist::normalize(job.get("folder")).is_empty() {
        bad.push("一覧にするフォルダーの指定がありません".to_string());
    }
    if pyish::strip(&t("output_file")).is_empty() {
        bad.push("出力ファイル名がありません".to_string());
    }
    bad
}

/// 部分の中の「jobs」の並び（先頭から MAX_ITEMS 件）。
fn first_items(payload: &Value) -> Vec<Value> {
    let mut v = iter_items(payload.get("jobs"));
    v.truncate(MAX_ITEMS);
    v
}

/// jobs_import（読めた対象と、読めなかった理由）。
pub(crate) fn jobs_import(payload: &Value) -> R<Read2<Map<String, Value>>> {
    let (mut out, mut bad) = (Vec::new(), Vec::new());
    for (i, x) in first_items(payload).iter().enumerate() {
        let i = i + 1;
        let Value::Object(x) = x else {
            bad.push(format!("{i}件目: 読める形ではありません"));
            continue;
        };
        let mut j = x.clone();
        for k in ["id", "schedules"] {
            j.shift_remove(k);
        }
        let problems = validate_job(&j);
        if !problems.is_empty() {
            let name = text(j.get("name"), 60);
            bad.push(format!("{i}件目「{}」: {}", if name.is_empty() { "名前なし" } else { &name }, problems.join("／")));
            continue;
        }
        out.push(j);
    }
    if out.is_empty() && bad.is_empty() {
        bad.push("取り込める対象が1件もありませんでした".into());
    }
    Ok((out, bad))
}

/// 予定: (対象の名前, 予定の並び)。
pub(crate) type SchedulePart = (String, Vec<Value>);

/// validate_rule（整えたあとの予定）。
fn validate_rule(rule: &Value) -> Vec<String> {
    let mut bad = Vec::new();
    let kind = pyish::text_or_empty(rule.get("type"));
    if !SCHEDULE_TYPES.contains(&kind.as_str()) {
        bad.push(format!("実行パターンが分かりません（{kind}）"));
    }
    if kind == "weekdays" && !truthy(rule.get("weekdays")) {
        bad.push("曜日が選ばれていません".to_string());
    }
    if kind == "specific_dates" && !truthy(rule.get("dates")) {
        bad.push("日付が選ばれていません".to_string());
    }
    bad
}

/// schedules_import（読めた予定と、読めなかった理由）。
pub(crate) fn schedules_import(payload: &Value) -> R<Read2<SchedulePart>> {
    let (mut out, mut bad) = (Vec::new(), Vec::new());
    for (i, x) in first_items(payload).iter().enumerate() {
        let i = i + 1;
        let Value::Object(x) = x else {
            bad.push(format!("{i}件目: 読める形ではありません"));
            continue;
        };
        let name = pyish::strip(&text(x.get("job_name"), 120)).to_string();
        if name.is_empty() {
            bad.push(format!("{i}件目: どの対象の予定か分かりません（名前がありません）"));
            continue;
        }
        let mut rules = Vec::new();
        let mut raw = iter_items(x.get("schedules"));
        raw.truncate(200);
        for (n, r) in raw.iter().enumerate() {
            let rule = normalize_rule(r);
            let problems = validate_rule(&rule);
            if !problems.is_empty() {
                bad.push(format!("「{name}」の{}件目: {}", n + 1, problems.join("／")));
                continue;
            }
            rules.push(rule);
        }
        if rules.is_empty() {
            continue;
        }
        out.push((name, rules));
    }
    if out.is_empty() && bad.is_empty() {
        bad.push("取り込める予定が1件もありませんでした".into());
    }
    Ok((out, bad))
}

/// 名前 → id（同じ名前が重なれば、後のもの。辞書の内包表記と同じ）。
fn id_of_name(cfg: &Map<String, Value>, key: &str) -> std::collections::HashMap<String, String> {
    masters::list(cfg, key).iter().map(|x| (pyish::text_or_empty(x.get("name")), pyish::text_or_empty(x.get("id")))).collect()
}

/// 名前ごとの席（登録順の添字）。
fn seats_by_name(jobs: &[Value]) -> std::collections::HashMap<String, Vec<usize>> {
    let mut spare: std::collections::HashMap<String, Vec<usize>> = Default::default();
    for (i, y) in jobs.iter().enumerate() {
        spare.entry(pyish::text_or_empty(y.get("name"))).or_default().push(i);
    }
    spare
}

/// 名前で突き合わせて、対象を足す・置き換える（_merge_jobs）。→（足した名前, 置き換えた名前, 覚書）
pub(crate) fn merge_jobs(c: &mut Map<String, Value>, items: Vec<Map<String, Value>>) -> R<(Vec<String>, Vec<String>, Vec<String>)> {
    let (lay, rec, qry) = (id_of_name(c, "text_layouts"), id_of_name(c, "join_recipes"), id_of_name(c, "m_queries"));
    let Some(Value::Array(jobs)) = c.get_mut("jobs") else { return Err(Pass) };
    let mut spare = seats_by_name(jobs);
    let mut dup: Vec<&String> = spare.iter().filter(|(_, v)| v.len() > 1).map(|(k, _)| k).collect();
    dup.sort();
    let (mut added, mut replaced, mut notes) = (Vec::new(), Vec::new(), Vec::new());
    if !dup.is_empty() {
        let shown: Vec<&str> = dup.iter().take(5).map(|s| s.as_str()).collect();
        notes.push(format!("同じ名前の対象が複数あります（{}）。名前で結び直すので、登録順に上から当てました", shown.join("・")));
    }
    for mut j in items {
        let name = pyish::text_or_empty(j.get("name"));
        let pop = |j: &mut Map<String, Value>, k: &str| pyish::text_or_empty(j.shift_remove(k).as_ref());
        let (ln, rn) = (pop(&mut j, "layout_name"), pop(&mut j, "recipe_name"));
        if !ln.is_empty() {
            j.insert("layout_id".into(), json!(lay.get(&ln).cloned().unwrap_or_default()));
            if !lay.contains_key(&ln) {
                notes.push(format!("「{name}」が使う読取マスタ「{ln}」がこのPCにありません"));
            }
        }
        if !rn.is_empty() {
            j.insert("recipe_id".into(), json!(rec.get(&rn).cloned().unwrap_or_default()));
            if !rec.contains_key(&rn) {
                notes.push(format!("「{name}」が使う結合マスタ「{rn}」がこのPCにありません"));
            }
        }
        let qn = pop(&mut j, "mquery_name");
        if !qn.is_empty() {
            j.insert("query_id".into(), json!(qry.get(&qn).cloned().unwrap_or_default()));
            if !qry.contains_key(&qn) {
                notes.push(format!("「{name}」が使うクエリ「{qn}」がこのPCにありません"));
            }
        }
        if let Some(Value::Object(post)) = j.get("post").cloned().filter(|p| truthy(p.get("query_name"))) {
            let mut post = post;
            let pn = pyish::text_or_empty(post.shift_remove("query_name").as_ref());
            post.insert("query_id".into(), json!(qry.get(&pn).cloned().unwrap_or_default()));
            j.insert("post".into(), Value::Object(post));
            if !qry.contains_key(&pn) {
                notes.push(format!("「{name}」の後処理が使うクエリ「{pn}」がこのPCにありません"));
            }
        }
        let seat = spare.get_mut(&name).filter(|s| !s.is_empty()).map(|s| s.remove(0));
        match seat {
            Some(at) => {
                let old = jobs[at].clone();
                // 予定は別に持ち込むもの。対象だけを入れ替えるときに消さない
                j.insert("id".into(), old.get("id").cloned().unwrap_or(Value::Null));
                let sched = old.get("schedules").filter(|v| pyish::truthy(v)).cloned().unwrap_or(json!([]));
                j.insert("schedules".into(), sched);
                jobs[at] = Value::Object(j);
                replaced.push(name);
            }
            None => {
                j.insert("id".into(), json!(uuid::Uuid::new_v4().simple().to_string()));
                if !j.contains_key("schedules") {
                    j.insert("schedules".into(), json!([]));
                }
                jobs.push(Value::Object(j));
                added.push(name);
            }
        }
    }
    Ok((added, replaced, notes))
}

/// 対象の名前で結び直して、予定を入れ替える（_merge_schedules）。→（入れ替えた名前, 読めなかった理由）
pub(crate) fn merge_schedules(c: &mut Map<String, Value>, items: Vec<SchedulePart>) -> R<(Vec<String>, Vec<String>)> {
    let Some(Value::Array(jobs)) = c.get_mut("jobs") else { return Err(Pass) };
    let mut spare = seats_by_name(jobs);
    let (mut applied, mut missing) = (Vec::new(), Vec::new());
    for (name, rules) in items {
        let Some(at) = spare.get_mut(&name).filter(|s| !s.is_empty()).map(|s| s.remove(0)) else {
            missing.push(name);
            continue;
        };
        let rules: Vec<Value> = rules
            .into_iter()
            .map(|r| {
                let mut r = r.as_object().cloned().unwrap_or_default();
                r.insert("id".into(), json!(uuid::Uuid::new_v4().simple().to_string()));
                Value::Object(r)
            })
            .collect();
        let Some(Value::Object(j)) = jobs.get_mut(at) else { return Err(Pass) };
        j.insert("schedules".into(), json!(rules));
        applied.push(name);
    }
    let skipped = missing.iter().map(|n| format!("「{n}」という対象がこのPCにありません（先に対象を持ち込んでください）")).collect();
    Ok((applied, skipped))
}

/// summary_text（持ち込んだ結果を、画面へ出す 1 行に）。
fn summary_text(result: &Map<String, Value>) -> String {
    let mut out = Vec::new();
    for p in PARTS {
        let Some(r) = result.get(p) else { continue };
        let n = |k: &str| r.get(k).and_then(Value::as_array).map_or(0, Vec::len);
        let (a, b) = (n("added"), n("replaced"));
        if a == 0 && b == 0 {
            continue;
        }
        out.push(format!("{} 追加{a}・置き換え{b}", label(p)));
    }
    if out.is_empty() {
        "取り込んだものはありません".to_string()
    } else {
        out.join(" / ")
    }
}

/// POST /api/bundle/import … 一式の ZIP でも、部分の JSON でも受ける。同じ名前は置き換え、無いものは足す（ほかの登録は消さない）。
pub(crate) fn post_import(core: &Core, ask: &Ask, _: &[String]) -> Reply {
    answer_import(core, ask).unwrap_or_else(|_| Reply::pass())
}

fn error(code: u16, msg: &str) -> R<Reply> {
    Ok(Reply::json(code, &json!({"ok": false, "error": msg})))
}

/// 読めた物と、読めなかった理由。
pub(crate) type Read2<T> = (Vec<T>, Vec<String>);
/// 読めた部分（その部分が入っていれば）。
type Got<T> = Option<Read2<T>>;

/// 読めた部分（書き込みの前に、読めるかどうかをすべて決める。途中で Pass して二重に書かないため）。
struct Plan {
    layouts: Got<Value>,
    recipes: Got<Value>,
    queries: Got<Value>,
    jobs: Got<Map<String, Value>>,
    schedules: Got<SchedulePart>,
}

/// 取り込む前の下見。書かずに、写しの上で同じ突き合わせをして、何が変わるかを返す: 足す物・置き換える物の名前、
/// 出力先が変わる対象、入って動き出す予定の数。
fn preview(cfg: &Map<String, Value>, plan: Plan) -> R<Map<String, Value>> {
    let mut parts = Map::new();
    for (key, list, got) in
        [("layouts", "text_layouts", &plan.layouts), ("recipes", "join_recipes", &plan.recipes), ("queries", "m_queries", &plan.queries)]
    {
        if let Some((items, skipped)) = got {
            let here = id_of_name(cfg, list);
            let names = items.iter().map(|x| pyish::text_or_empty(x.get("name")));
            let (replaced, added): (Vec<_>, Vec<_>) = names.partition(|n| here.contains_key(n));
            parts.insert(key.into(), json!({"added": added, "replaced": replaced, "skipped": skipped}));
        }
    }
    let mut after = cfg.clone();
    if let Some((items, skipped)) = plan.jobs {
        // 覚書（マスタが無い）は、同じ束の中の物をまだ足していないので、ここでは出さない
        let (added, replaced, _) = merge_jobs(&mut after, items)?;
        parts.insert("jobs".into(), json!({"added": added, "replaced": replaced, "skipped": skipped}));
    }
    let mut rules = 0usize;
    if let Some((items, skipped)) = plan.schedules {
        let on = |j: &Value| {
            j.get("schedules")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter(|r| r.get("enabled").is_none_or(pyish::truthy))
                .count()
        };
        let names: std::collections::HashSet<String> = items.iter().map(|(n, _)| n.clone()).collect();
        let (applied, missing) = merge_schedules(&mut after, items)?;
        rules =
            masters::list(&after, "jobs").iter().filter(|j| names.contains(&pyish::text_or_empty(j.get("name")))).map(on).sum::<usize>();
        let skipped = [missing, skipped].concat();
        parts.insert("schedules".into(), json!({"added": [], "replaced": applied, "skipped": skipped}));
    }
    let folder = |j: &Value| pyish::strip(&pyish::text_or_empty(j.get("output_folder"))).to_string();
    let before: std::collections::HashMap<String, String> =
        masters::list(cfg, "jobs").iter().map(|j| (pyish::text_or_empty(j.get("id")), folder(j))).collect();
    let mut outputs = Vec::new();
    for j in masters::list(&after, "jobs") {
        let (to, from) = (folder(j), before.get(&pyish::text_or_empty(j.get("id"))));
        if from.map_or(!to.is_empty(), |f| *f != to) {
            outputs.push(json!({"name": j.get("name"), "from": from, "to": to}));
        }
    }
    let mut out = Map::new();
    for (k, v) in [
        ("ok", json!(true)),
        ("preview", json!(true)),
        ("result", Value::Object(parts)),
        ("outputs", json!(outputs)),
        ("rules", json!(rules)),
    ] {
        out.insert(k.into(), v);
    }
    Ok(out)
}

fn read_plan(bodies: &[(&str, Value)]) -> R<Plan> {
    let body = |p: &str| bodies.iter().find(|(q, _)| *q == p).map(|(_, v)| v);
    let master = |p: &str, how: &masters::Import| body(p).map(|v| masters::read_import_value(v.clone(), how)).transpose();
    Ok(Plan {
        layouts: master("layouts", &masters::LAYOUT_IMPORT)?,
        recipes: master("recipes", &masters::RECIPE_IMPORT)?,
        queries: master("queries", &crate::mqueries::IMPORT)?,
        jobs: body("jobs").map(jobs_import).transpose()?,
        schedules: body("schedules").map(schedules_import).transpose()?,
    })
}

/// 読めた部分を、登録へ足す・置き換える。→（部分ごとの結果, 覚書）
fn take_in(core: &Core, plan: Plan) -> R<(Map<String, Value>, Vec<String>)> {
    let mut notes = Vec::new();
    let mut result = Map::new();
    // 順番が要る。対象は読取マスタ・結合マスタ・クエリを名前で引き、予定は対象を名前で引く
    for (key, how, got) in [
        ("layouts", &masters::LAYOUT_IMPORT, plan.layouts),
        ("recipes", &masters::RECIPE_IMPORT, plan.recipes),
        ("queries", &crate::mqueries::IMPORT, plan.queries),
    ] {
        if let Some((items, skipped)) = got {
            let (added, replaced) = masters::merge_items(core, items, how)?;
            result.insert(key.into(), json!({"added": added, "replaced": replaced, "skipped": skipped}));
        }
    }
    if plan.jobs.is_some() || plan.schedules.is_some() {
        let (jobs, schedules) = (plan.jobs, plan.schedules);
        let (job_part, schedule_part) = crate::writer::transact(core, |tx, lines| {
            let mut c = config::load(core, tx)?;
            let job_part = match jobs {
                Some((items, skipped)) => {
                    let (added, replaced, n) = merge_jobs(&mut c, items)?;
                    notes.extend(n);
                    Some(json!({"added": added, "replaced": replaced, "skipped": skipped}))
                }
                None => None,
            };
            let schedule_part = match schedules {
                Some((items, skipped)) => {
                    let (applied, missing) = merge_schedules(&mut c, items)?;
                    let skipped = [missing, skipped].concat();
                    Some(json!({"added": [], "replaced": applied, "skipped": skipped}))
                }
                None => None,
            };
            crate::writer::save_in(core, tx, &c, false, lines)?;
            Ok((job_part, schedule_part))
        })?;
        crate::writer::flush_soon(core, "config-save");
        if let Some(v) = job_part {
            result.insert("jobs".into(), v);
        }
        if let Some(v) = schedule_part {
            result.insert("schedules".into(), v);
        }
    }
    Ok((result, notes))
}

/// ほかの設定（読んだ物）の登録内容を、まるごと足す・置き換える（handover.rs）。持ち出して取り込むのと同じ道を通す。
/// 予定の無い対象は、予定も無い状態にそろえる（持ち出しの ZIP は、予定の無い対象に触らない）。
pub(crate) fn take_all(core: &Core, cfg: &Map<String, Value>, jobs: &[&Value]) -> R<(Map<String, Value>, Vec<String>)> {
    let mut bodies = Vec::new();
    for p in PARTS.into_iter().filter(|p| *p != "schedules") {
        let v = part_payload(core, cfg, p, jobs, false)?;
        if count_of(p, &v) > 0 {
            bodies.push((p, v));
        }
    }
    let mut plan = read_plan(&bodies)?;
    let (mut rules, mut bad) = (Vec::new(), Vec::new());
    for j in jobs {
        let one = schedules_export(core, &[j])?;
        let (mut got, why) = if count_of("schedules", &one) > 0 { schedules_import(&one)? } else { Default::default() };
        rules.push((text(j.get("name"), 120), got.pop().map_or_else(Vec::new, |(_, r)| r)));
        bad.extend(why);
    }
    plan.schedules = Some((rules, bad));
    let (result, mut notes) = take_in(core, plan)?;
    // 読めずに飛ばした物も、覚書で伝える
    notes.extend(result.values().filter_map(|v| v["skipped"].as_array()).flatten().filter_map(Value::as_str).map(String::from));
    Ok((result, notes))
}

fn answer_import(core: &Core, ask: &Ask) -> R<Reply> {
    let (blob, _) = masters::upload(ask);
    if blob.is_empty() {
        return error(400, "ファイルが届いていません");
    }
    let want = wanted_parts(applog::query_arg(ask.query, "parts").as_deref());
    let read = match read_zip(blob) {
        Some(r) => r,
        None => {
            // 部分の JSON が単体で来た。印を見て、どの部分かを決める
            let one = match masters::parse_json(&masters::utf8_sig(blob)) {
                Ok(v) => v,
                Err(why) => return error(400, &format!("ZIPでもJSONでもありません（{why}）")),
            };
            let kind = one.as_object().map(|m| pyish::text_or_empty(m.get("kind"))).unwrap_or_default();
            let Some(part) = PARTS.iter().find(|p| !kind.is_empty() && kind_of(p) == kind) else {
                return error(400, "DataRelay の持ち出しファイルではありません");
            };
            Read { bodies: vec![(part, one)], manifest: Map::new(), bad: vec![] }
        }
    };
    let Read { bodies, manifest, bad } = read;
    let bodies: Vec<(&str, Value)> = bodies.into_iter().filter(|(p, _)| want.contains(p)).collect();
    if bodies.is_empty() {
        return error(400, &if bad.is_empty() { "取り込めるものが入っていません".to_string() } else { bad.join("／") });
    }
    let plan = read_plan(&bodies)?;
    let pick = |k: &str| manifest.get(k).cloned().unwrap_or(json!(""));
    if applog::query_arg(ask.query, "preview").as_deref() == Some("1") {
        let mut out = preview(&config::read(core)?, plan)?;
        out.insert("exported_at".into(), pick("exported_at"));
        out.insert("app_version".into(), pick("app_version"));
        return Ok(Reply::json(200, &Value::Object(out)));
    }
    let (result, more) = take_in(core, plan)?;
    let notes = [bad, more].concat();
    let parts: Vec<&str> = bodies.iter().map(|(p, _)| *p).collect();
    let count = |v: &Value, k: &str| v.get(k).and_then(Value::as_array).map_or(0, Vec::len);
    let brief: Map<String, Value> =
        result.iter().map(|(p, v)| (p.clone(), json!({"added": count(v, "added"), "replaced": count(v, "replaced")}))).collect();
    core.log(&format!(
        "BUNDLE_IMPORT parts={} 結果={} 覚書={}",
        pyish::py_repr(&json!(parts)),
        pyish::py_repr(&Value::Object(brief)),
        notes.len()
    ));
    let summary = summary_text(&result);
    Ok(Reply::json(
        200,
        &json!({"ok": true, "parts": parts, "result": result, "notes": notes, "summary": summary,
                "exported_at": pick("exported_at"), "app_version": pick("app_version")}),
    ))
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
            assert_eq!(normalize_rule(&pair[0]), pair[1], "{}", pair[0]);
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
