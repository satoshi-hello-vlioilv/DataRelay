//! POST /api/variants/count（出てきた値を数える）。lib/navi_web.py の variants_count と app.py の count_variant_values・save_variant_count。
//!
//! いまの条件（期間指定を含む）で、条件欄の絞り込みを外して 1 回問い合わせ、分ける項目の値ごとの行数を返す。ファイルは作らない。
//! DLL を触るので、別のプロセス（--navi-worker）で動かす（落ちても本体は残る）。数えた結果は対象ごとに控える。
//! 期間指定が有効な対象は、問い合わせの前に相対期間を当て（`periodrun::apply_dynamic_period`。2.185.0〜）、条件欄の絞り込みを外したあとで、
//! 実行の直前に読み戻して確かめ直す（`ensure_period_before_execute`）。Python の count_variant_values と同じ順序。
use crate::config::{self, Pass};
use crate::export::ExportErr;
use crate::http::{Ask, Reply};
use crate::navi::{self, Navi};
use crate::routes::Core;
use crate::variantsroutes::{count_file, job_of, MAX_FOUND};
use crate::{inspectrun, naming, paths, period, periodrun, pyish, rnelayout, runs, writer};
use serde_json::{json, Map, Value};
use std::path::Path;
use std::time::Duration;

type R<T> = Result<T, Pass>;

/// 中間 CSV の文字コードの試す順（navi_variants.count_csv の既定）。
const ENCODINGS: [&str; 3] = ["cp932", "utf-8-sig", "utf-8"];
/// csv.reader の 1 項目の上限（Python の csv.field_size_limit の既定）。
const FIELD_LIMIT_MESSAGE: &str = "field larger than field limit (131072)";

/// 文字コードごとに、全体を読む（Python の `open(..., encoding=enc)` の読み。読めなければ None）。
pub(crate) fn decode_all(buf: &[u8], enc: &str) -> Option<String> {
    match enc {
        "utf-8-sig" => std::str::from_utf8(buf.strip_prefix(&[0xEF, 0xBB, 0xBF][..]).unwrap_or(buf)).ok().map(String::from),
        "utf-8" => std::str::from_utf8(buf).ok().map(String::from),
        _ => navi::cp932_decode_strict(buf),
    }
}

/// navi_variants.count_csv（中間 CSV の item 列に、どの値が何行あるか）。→ {missing_column, header, rows, blank, encoding, values}。
pub fn count_csv(path: &Path, item: &str) -> Result<Value, String> {
    let buf = std::fs::read(path).map_err(|e| e.to_string())?;
    for enc in ENCODINGS {
        let Some(text) = decode_all(&buf, enc) else { continue };
        let records = crate::splitdata::csv_records(&text, ',').map_err(|_| FIELD_LIMIT_MESSAGE.to_string())?;
        let mut it = records.into_iter();
        let head = it.next();
        let names: Vec<String> = head.iter().flatten().map(|x| pyish::strip(x).to_string()).collect();
        let Some(i) = names.iter().position(|n| n == item) else {
            return Ok(json!({"missing_column": true, "header": names, "values": [], "rows": 0, "blank": 0, "encoding": enc}));
        };
        let (mut found, mut counts, mut last, mut rows, mut blank): (Vec<String>, Vec<i64>, String, i64, i64) =
            (Vec::new(), Vec::new(), String::new(), 0, 0);
        for row in it {
            // 空の行は数えず、どの値にも入れない（上の値を引き継ぐと、空の行がその値のファイルに入る）
            if !row.iter().any(|c| !pyish::strip(c).is_empty()) {
                continue;
            }
            rows += 1;
            let own = row.get(i).map(|c| pyish::strip(c).to_string()).unwrap_or_default();
            let inherited = own.is_empty();
            let cell = if inherited { last.clone() } else { own };
            last = cell.clone();
            if cell.is_empty() {
                blank += 1;
                continue;
            }
            // 上の値を引き継ぐ行は、その列へ値を書き戻す。行が短くて、その列が無ければ Python は IndexError（ワーカーが失敗で返す）
            if inherited && i >= row.len() {
                return Err("list assignment index out of range".into());
            }
            match found.iter().position(|f| *f == cell) {
                Some(k) => counts[k] += 1,
                None => {
                    found.push(cell);
                    counts.push(1);
                }
            }
        }
        let values: Vec<Value> = found.iter().zip(&counts).map(|(v, n)| json!({"value": v, "rows": n})).collect();
        return Ok(json!({"missing_column": false, "header": names, "values": values, "rows": rows, "blank": blank, "encoding": enc}));
    }
    Err(format!("中間CSVの文字コードを読めません: {}", path.display()))
}

/// ログ・失敗の文に出す行の名前（Python の `line='数える'`）。
const LINE: &str = "数える";

/// 期間を当てる・確かめ直す失敗を、ワーカーの失敗の文にする（splitpart・jobrun と同じ文）。
fn period_error(e: ExportErr) -> String {
    match e {
        ExportErr::Fail(m) => m,
        ExportErr::Unsure => "期間を当てられません".to_string(),
    }
}

/// app.count_variant_values（ワーカーの中で呼ばれる。DLL を触る）。→ count_csv の形に relax・relax_unsure・rne_keys を足したもの。
pub fn count_variant_values(
    core: &Core,
    api: &Navi,
    h: i32,
    job: &Map<String, Value>,
    cfg: &Map<String, Value>,
    log: &mut Vec<String>,
) -> Result<Value, String> {
    let v = config::normalize_variants(job.get("variants").unwrap_or(&Value::Null)).map_err(|_| "variants を読めません".to_string())?;
    let item = v["item"].as_str().unwrap_or("").to_string();
    if item.is_empty() {
        return Err("分ける項目を決めてください".into());
    }
    let rp = config::rne_path(core, job, cfg).ok_or("RNEの場所を決められません")?;
    let layout = rnelayout::read_layout(&rp).map_err(|_| "RNEの配置を読めません".to_string())?;
    if layout.as_ref().is_some_and(|l| l.crosstab) {
        return Err("集計表（表頭のある RNE）は、値ごとに分けて出せません".into());
    }
    let read_conds = rnelayout::read_conditions(&rp).map_err(|_| "RNEの条件欄を読めません".to_string())?;
    let rne_keys: Vec<String> = read_conds.iter().flatten().find(|c| c.name == item).map(|c| c.keys.clone()).unwrap_or_default();
    // 期間指定が有効なら、いまの日で相対期間を当てる（Python は datetime.now()。当てられなければ、誤った期間で数えないよう失敗にする）。条件の付け替えより先
    let mut spec = periodrun::apply_dynamic_period(api, h, job, core.now(), read_conds.as_deref(), LINE, log).map_err(period_error)?;
    // RNE がキーで絞っていれば外す（絞っていなければ、外さなくても全部の値が返る）
    let relax = if rne_keys.is_empty() {
        String::new()
    } else {
        let got = api.relax_condition(h, &item, &rne_keys[0]).map_err(|e| e.to_string())?;
        got["form"].as_str().unwrap_or("").to_string()
    };
    // 条件欄のキーを外したあとで期間が元に戻っていたら、もう一度当てて読み直す（それでも違えば注意を残して続ける）
    periodrun::ensure_period_before_execute(api, spec.as_mut(), LINE, log).map_err(period_error)?;
    api.execute(h).map_err(|e| e.to_string())?;
    let dir = paths::local_root().join("runtime");
    let _ = std::fs::create_dir_all(&dir);
    let tmp = dir.join(format!("variant_count_{:08x}.csv", std::process::id() ^ (core.now().and_utc().timestamp_subsec_nanos())));
    let saved = api.save_csv(h, &tmp, true).map_err(|e| e.to_string());
    let counted = saved.and_then(|_| count_csv(&tmp, &item));
    let _ = std::fs::remove_file(&tmp);
    let mut got = counted?;
    if got["missing_column"] == json!(true) {
        return Err(format!("出力に「{item}」の列が無いため、値ごとに分けられません。RNE の表側かデータに「{item}」を置いてください"));
    }
    let found: Vec<String> = got["values"].as_array().into_iter().flatten().filter_map(|x| x["value"].as_str().map(String::from)).collect();
    log.push(format!(
        "VARIANT_COUNT job={} item={item} values={} rows={} blank={} relax={}",
        pyish::text_or_empty(job.get("name")),
        found.len(),
        got["rows"],
        got["blank"],
        if relax.is_empty() { "-" } else { &relax }
    ));
    // 外す必要があった（RNE がキーで絞っている）のに RNE のキーの値しか返らなければ、外せていないかもしれない
    let relaxed = rne_keys.is_empty() || found.iter().any(|f| !rne_keys.contains(f));
    if let Some(m) = got.as_object_mut() {
        m.insert("rne_keys".into(), json!(rne_keys));
        m.insert("relax".into(), json!(relax));
        m.insert("relax_unsure".into(), json!(!relaxed));
    }
    Ok(got)
}

/// 辞書でなければ空の辞書。
fn as_map(v: Option<&Value>) -> Map<String, Value> {
    v.and_then(Value::as_object).cloned().unwrap_or_default()
}

/// app.save_variant_count（数えた結果を控える形にして書く）。→ 控え。
fn save_variant_count(core: &Core, job: &Map<String, Value>, cfg: &Map<String, Value>, item: &str, counted: &Value) -> R<Value> {
    let (mtime, size) = config::rne_path(core, job, cfg).map(|p| runs::rne_signature(&p)).unwrap_or((String::new(), 0));
    let int = |k: &str| -> R<i64> {
        match counted.get(k).filter(|v| pyish::truthy(v)) {
            None => Ok(0),
            Some(v) => pyish::int_or(Some(v), 0).map_err(|_| Pass),
        }
    };
    let period = if job.get("period").is_some_and(Value::is_object) { job["period"].clone() } else { json!({}) };
    let rec = json!({
        "item": item, "values": counted.get("values").filter(|v| pyish::truthy(v)).cloned().unwrap_or_else(|| json!([])),
        "rows": int("rows")?, "blank": int("blank")?, "taken_at": writer::stamp(core), "rne_mtime_ns": mtime, "rne_size": size,
        "period": period, "relax_unsure": counted.get("relax_unsure").is_some_and(pyish::truthy),
    });
    let file = count_file(job)?;
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    std::fs::write(&file, writer::py_dumps(&rec)).map_err(|_| Pass)?;
    Ok(rec)
}

pub(crate) fn post_variants_count(core: &Core, ask: &Ask, _: &[String]) -> Reply {
    answer_count(core, ask).unwrap_or_else(|_| Reply::pass())
}

fn ok_false(msg: &str) -> Reply {
    Reply::json(200, &json!({"ok": false, "error": msg}))
}

fn answer_count(core: &Core, ask: &Ask) -> R<Reply> {
    let data = crate::writer::body_object(ask, false)?;
    let cfg = config::read(core)?;
    let job = job_of(&data);
    let v = config::normalize_variants(job.get("variants").unwrap_or(&Value::Null))?;
    let item = v["item"].as_str().unwrap_or("").to_string();
    if item.is_empty() {
        return Ok(ok_false("分ける項目を決めてください"));
    }
    let rp = config::rne_path(core, &job, &cfg).ok_or(Pass)?;
    if !std::fs::metadata(&rp).map(|m| m.is_file()).unwrap_or(false) {
        let bases = core.bases().ok_or(Pass)?;
        let value = if pyish::truthy(job.get("rne_path").unwrap_or(&Value::Null)) { job.get("rne_path") } else { job.get("rne") };
        let folder = naming::text_or(cfg.get("rne_folder"), r".\rne");
        return Ok(ok_false(&bases.missing_message("RNE", &pyish::text_or_empty(value), Some(&folder))));
    }
    // 期間の決まりを読めない物は Python（読み方が決まらない）。有効な期間は、ワーカーの中で当てる
    period::normalize(&as_map(job.get("period"))).map_err(|_| Pass)?;
    rnelayout::read_layout(&rp)?;
    rnelayout::read_conditions(&rp)?;
    if let Err(e) = inspectrun::navi_login(core, &cfg) {
        core.log(&format!("VARIANT_COUNT_FAILED job={} error={e}", pyish::text_or_empty(job.get("name"))));
        return Ok(ok_false(&e));
    }
    let settings = cfg.get("settings").and_then(Value::as_object).cloned().unwrap_or_default();
    let minutes = match settings.get("api_worker_timeout_minutes") {
        None => 120,
        Some(x) if !pyish::truthy(x) => 120,
        Some(Value::String(t)) => pyish::parse_int(t).map_err(|_| Pass)?.ok_or(Pass)?,
        Some(x @ (Value::Number(_) | Value::Bool(_))) => pyish::int_or(Some(x), 120).map_err(|_| Pass)?,
        Some(_) => return Err(Pass),
    };
    let mut wjob = job.clone();
    wjob.insert("_read_names".into(), json!(true));
    let exe = std::env::current_exe().map_err(|_| Pass)?;
    let ins = inspectrun::run_inspect_worker(
        core,
        &exe,
        &wjob,
        &cfg,
        &["variant_count".to_string()],
        Duration::from_secs((minutes.max(0) as u64).saturating_mul(60)),
    );
    if !pyish::truthy(ins.get("ok").unwrap_or(&Value::Null)) {
        let err = match ins.get("error") {
            Some(e) if pyish::truthy(e) => pyish::py_str(e),
            _ => "数えられませんでした".to_string(),
        };
        return Ok(ok_false(&err));
    }
    let counted = ins.get("variant_count").ok_or(Pass)?;
    let mut rec = save_variant_count(core, &job, &cfg, &item, counted)?;
    if let Some(m) = rec.as_object_mut() {
        m.insert("state".into(), json!("fresh"));
    }
    Ok(Reply::json(
        200,
        &json!({"ok": true, "counted": rec, "elapsed": ins.get("elapsed").cloned().unwrap_or(Value::Null), "max_found": MAX_FOUND}),
    ))
}
