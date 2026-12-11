//! 対象 1 件を、RNE から取り出して公開するまで行う（app.py の _process_api_job_once。ワーカーの本体。段 N4-6）。
//!
//! この段で受け持つのは、ふつうの 1 本の実行だけ: 分割で取らない・値ごとに分けない・後処理なし・同時出力なし・ACCESS ではない。
//! それ以外（分割・競走・値ごと・後処理・同時出力・ACCESS）は、親が先に見分けて、これまでどおり Python のワーカーへ回す（`eligible`）。
//! 流れ: 準備（出力名・形式の確認・保留の適用・RNE の確認・配置） → DLL（セッション・接続・RNE を開く・期間・実行・件数・保存） → 仕上げ
//! （前回と同じなら何もしない／中間 CSV を読む・書き出す・公開・指紋）。進み具合は NAVI_WORKER_STATUS へ書く（Python の update_parallel_line と同じ形）。
use crate::export::{self, ExportErr};
use crate::extract;
use crate::navi::Navi;
use crate::publish::{self, Opts, Published, Roots};
use crate::routes::Core;
use crate::{config, inspectrun, joinplan, naming, paths, periodrun, pyish, rnelayout};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::time::Instant;

const PHASES: [(&str, f64, f64); 5] =
    [("session", 5.0, 20.0), ("execute", 20.0, 55.0), ("transfer", 55.0, 80.0), ("convert", 80.0, 92.0), ("publish", 92.0, 100.0)];

/// 工程の進み具合（line_percent）。
fn line_percent(phase: &str, progress: f64) -> f64 {
    let (lo, hi) = PHASES.iter().find(|p| p.0 == phase).map_or((0.0, 100.0), |p| (p.1, p.2));
    ((lo + (hi - lo) * progress.clamp(0.0, 1.0)) * 10.0).round() / 10.0
}

/// 進み具合の板（update_parallel_line）。親がこのファイルを読んで画面へ渡す。
struct Board {
    path: Option<PathBuf>,
    line: String,
    job: String,
    job_id: String,
}

impl Board {
    fn update(&self, state: &str, percent: f64, detail: &str, phase: Option<&str>, elapsed: Option<f64>) {
        let Some(path) = &self.path else { return };
        let mut m = Map::new();
        m.insert("line".into(), json!(self.line));
        m.insert("job".into(), json!(self.job));
        m.insert("job_id".into(), json!(self.job_id));
        m.insert("state".into(), json!(state));
        m.insert("percent".into(), json!(percent));
        m.insert("elapsed".into(), json!(elapsed.unwrap_or(0.0)));
        m.insert("detail".into(), json!(detail));
        if let Some(p) = phase {
            m.insert("phase".into(), json!(p));
        }
        m.insert("updated_at".into(), json!(chrono::Local::now().format("%Y-%m-%dT%H:%M:%S%.3f").to_string()));
        m.insert("pid".into(), json!(std::process::id()));
        let tmp = PathBuf::from(format!("{}.tmp", path.display()));
        if std::fs::write(&tmp, Value::Object(m).to_string()).is_ok() {
            let _ = std::fs::rename(&tmp, path);
        }
    }
}

fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

fn text(v: Option<&Value>) -> String {
    pyish::text_or_empty(v)
}

/// この対象を、Rust のワーカーで取れるか。取れなければ理由（親は Python のワーカーへ回す）。
/// 分割で取る・値ごとに分ける・後処理がある・同時出力がある・ACCESS で出す、のどれかなら取れない。
/// 分割の要否は、親が保存済みの裏付けから決める（plan_run_split）ので、ここでは見ない（呼ぶ側が、先に見る）。
pub fn eligible(job: &Map<String, Value>) -> Result<(), &'static str> {
    let fmt = naming::normalize_output_format(job.get("output_format"), job.get("output_file"));
    if fmt == "accdb" {
        return Err("ACCESS は Access（COM）を起動するので、Python のワーカー");
    }
    if let Ok(v) = config::normalize_variants(job.get("variants").unwrap_or(&Value::Null)) {
        let has = v["values"].as_array().is_some_and(|a| !a.is_empty());
        if v["enabled"] == json!(true) && pyish::truthy(&v["item"]) && (has || v["scope"] == json!("all")) {
            return Err("値ごとに分けて出す対象は、Python のワーカー");
        }
    }
    if job.get("post").is_some_and(|p| p.as_object().is_some_and(|m| !m.is_empty())) {
        return Err("後処理がある対象は、Python のワーカー");
    }
    if naming::job_extra_formats(job).is_none_or(|e| !e.is_empty()) {
        return Err("同時出力がある対象は、Python のワーカー");
    }
    Ok(())
}

/// 親が、この対象を Rust のワーカーへ回してよいかを、起こす前に決める。回せなければ理由（親は Python のワーカーへ回す）。
/// `eligible` に加えて、分割で取るかどうかも、ワーカーの中と同じ決め方（plan_run_split）で先に見る。
pub fn route(core: &Core, cfg: &Map<String, Value>, job: &Map<String, Value>) -> Result<(), String> {
    eligible(job).map_err(String::from)?;
    let rp = config::rne_path(core, job, cfg).ok_or("RNEの場所を決められません")?;
    let fmt = naming::normalize_output_format(job.get("output_format"), job.get("output_file"));
    let budget = job.get("_split_budget").filter(|v| pyish::truthy(v)).and_then(Value::as_i64).unwrap_or(1);
    let (_, (plan, _)) = config::read_with(core, |c, conn| {
        crate::runsplit::plan_run_split(core, conn, &rp, job, c, fmt, budget).map_err(|_| crate::config::Pass)
    })
    .map_err(|_| "分割の要否を決められません".to_string())?;
    if plan.is_some() {
        return Err("分割で取る対象は、Python のワーカー".into());
    }
    Ok(())
}

/// 取り出した結果の 1 行の文（result）。
fn result_line(name: &str, rows: i64, cols: i64, total: f64, pending: Option<&str>) -> String {
    let hold = pending.map_or(String::new(), |p| format!(" / 更新保留: {p}"));
    format!("{name}: {rows}件/{cols}列 / {total:.1}秒{hold}")
}

/// 実行の設定（ワーカーへ渡る payload の内側）。
pub struct Run<'a> {
    pub core: &'a Core,
    pub job: &'a Map<String, Value>,
    pub cfg: &'a Map<String, Value>,
    pub job_index: i64,
    pub total_jobs: i64,
    pub work: &'a Path,
    pub backup: &'a Path,
    /// 基準の時刻（出力名・作業ファイルの名前・期間）
    pub now: chrono::NaiveDateTime,
    /// 公開の時間の決まり（試験では短くする）
    pub timing: publish::Timing,
    pub line: String,
}

/// 1 本の実行。→ 結果の辞書（ok・job・…。失敗は ok=false と error）。ログは `log` へ溜める。
pub fn process(run: &Run, log: &mut Vec<String>) -> Map<String, Value> {
    let started = Instant::now();
    let job = run.job;
    let name = text(job.get("name"));
    let board = Board {
        path: std::env::var_os("NAVI_WORKER_STATUS").filter(|p| !p.is_empty()).map(PathBuf::from),
        line: std::env::var("NAVI_WORKER_LINE").ok().filter(|l| !l.is_empty()).unwrap_or_else(|| run.line.clone()),
        job: name.clone(),
        job_id: text(job.get("id")),
    };
    let mut api: Option<Navi> = None;
    let mut temps: Vec<PathBuf> = Vec::new();
    let out = inner(run, &board, &mut api, &mut temps, log);
    let total = started.elapsed().as_secs_f64();
    let result = match out {
        Ok(mut m) => {
            if !m.contains_key("elapsed") {
                m.insert("elapsed".into(), json!(total));
            }
            m
        }
        Err(e) => {
            board.update("失敗", 100.0, &e, None, Some((total * 10.0).round() / 10.0));
            log.push(format!("PARALLEL_JOB_ERROR line={} job={name} elapsed={total:.2}s error={e}", board.line));
            let mut m = Map::new();
            m.insert("ok".into(), json!(false));
            m.insert("job".into(), json!(name));
            m.insert("elapsed".into(), json!(total));
            m.insert("error".into(), json!(e));
            m
        }
    };
    if let Some(a) = api.as_mut() {
        a.close_catalog();
        a.close_session();
    }
    for p in temps {
        let _ = std::fs::remove_file(p);
    }
    result
}

fn inner(
    run: &Run,
    board: &Board,
    api: &mut Option<Navi>,
    temps: &mut Vec<PathBuf>,
    log: &mut Vec<String>,
) -> Result<Map<String, Value>, String> {
    let started = Instant::now();
    let (core, cfg) = (run.core, run.cfg);
    let mut j = run.job.clone();
    let name = text(j.get("name"));
    let b = core.bases().ok_or("基準の場所を決められません")?;
    let settings = cfg.get("settings").and_then(Value::as_object).cloned().unwrap_or_default();
    let setting = |k: &str| settings.get(k).cloned().unwrap_or(Value::Null);
    let int_setting = |k: &str, d: i64| -> i64 { setting(k).as_i64().unwrap_or(d) };
    let rp = config::rne_path(core, &j, cfg).ok_or("RNEの場所を決められません")?;
    // 出力名・形式の確認
    let out_file = naming::resolve_output_filename(&j, Some(&rp), run.now).map_err(|_| "出力ファイル名を決められません".to_string())?;
    j.insert("output_file".into(), json!(out_file));
    let fmt = export::validate_output_contract(&j).map_err(|e| match e {
        ExportErr::Fail(m) => m,
        ExportErr::Unsure => "出力形式を確認できません".into(),
    })?;
    let out_dir = PathBuf::from(joinplan::output_folder(&b, &j, cfg));
    let target = out_dir.join(&out_file);
    let roots = Roots { local_root: paths::local_root(), local_backup: paths::local_root().join("backup") };
    let mut opts = Opts::new(int_setting("backup_generations", 3));
    opts.backup_enabled = settings.get("backup_enabled").is_none_or(pyish::truthy);
    opts.retention_days = int_setting("backup_retention_days", 30);
    opts.backup_mode = text(settings.get("backup_mode"));
    if opts.backup_mode.is_empty() {
        opts.backup_mode = "generations".into();
    }
    opts.timing = run.timing.clone();
    // 保留ファイルの確認・適用は、公開先（ネットワーク共有）への操作。抽出前の待ちとして先に行う
    publish::apply_pending(&target, run.backup, &roots, &opts, run.now, log).map_err(|_| "保留ファイルを確認できません".to_string())?;
    if !std::fs::metadata(&rp).map(|m| m.is_file()).unwrap_or(false) {
        let value = if pyish::truthy(j.get("rne_path").unwrap_or(&Value::Null)) { text(j.get("rne_path")) } else { text(j.get("rne")) };
        let folder = naming::text_or(cfg.get("rne_folder"), r".\rne");
        return Err(b.missing_message("RNE", &value, Some(&folder)));
    }
    // RNE の配置（集計表なら、見出しの読み方と保存のしかたが変わる）
    let layout = rnelayout::read_layout(&rp).ok().flatten();
    let crosstab = layout.as_ref().is_some_and(|l| l.crosstab);
    let stamp = format!("{}_L{}", run.now.format("%Y%m%d_%H%M%S_%6f"), run.job_index);
    let local_export = run.work.join("export");
    std::fs::create_dir_all(&local_export).map_err(|e| e.to_string())?;
    let out_stem = paths::py_stem(&out_file);
    let out_suffix = paths::py_suffix(&out_file);
    let db = local_export.join(format!("{out_stem}_{stamp}{out_suffix}"));
    temps.push(db.clone());
    let allow_direct_xlsx = fmt == "xlsx" && !crosstab;
    board.update("開始", line_percent("session", 0.0), fmt, Some("session"), None);
    log.push(format!(
        "PARALLEL_JOB_START line={} job={name} index={}/{} format={fmt} target={}",
        board.line,
        run.job_index,
        run.total_jobs,
        target.display()
    ));
    // 分割で取るかは、保存済みの裏付けから決める（plan_run_split）。取るなら、この段では受け持たない（親が先に見分けて Python へ回す）
    let budget = j.get("_split_budget").filter(|v| pyish::truthy(v)).and_then(Value::as_i64).unwrap_or(1);
    let (_, (plan, split_reason)) = config::read_with(core, |c, conn| {
        crate::runsplit::plan_run_split(core, conn, &rp, &j, c, fmt, budget).map_err(|_| crate::config::Pass)
    })
    .map_err(|_| "分割の要否を決められません".to_string())?;
    if plan.is_some() {
        return Err("分割で取る対象は Rust のワーカーでは取れません".into());
    }
    log.push(format!("SPLIT_RUN_SKIP line={} job={name} rne={rp} 理由={split_reason}", board.line));
    // ---- DLL ----
    board.update("API接続", line_percent("session", 0.4), "セッション接続", Some("session"), None);
    let (navi, h) = inspectrun::open_api_catalog(core, cfg, &rp)?;
    let api_ref = api.insert(navi);
    let conds = rnelayout::read_conditions(&rp).ok().flatten();
    let mut period_spec = None;
    if j.get("period").and_then(Value::as_object).and_then(|p| p.get("enabled")).is_some_and(pyish::truthy) {
        board.update("期間指定", line_percent("session", 0.9), "相対期間を適用", Some("session"), None);
        period_spec =
            periodrun::apply_dynamic_period(api_ref, h, &j, run.now, conds.as_deref(), &board.line, log).map_err(|e| match e {
                ExportErr::Fail(m) => m,
                ExportErr::Unsure => "期間を当てられません".into(),
            })?;
    }
    periodrun::ensure_period_before_execute(api_ref, period_spec.as_mut(), &board.line, log).map_err(|e| match e {
        ExportErr::Fail(m) => m,
        ExportErr::Unsure => "期間を確かめられません".into(),
    })?;
    board.update("問い合わせ実行", line_percent("execute", 0.0), "サーバーへ問い合わせ中", Some("execute"), None);
    let t = Instant::now();
    api_ref.execute(h).map_err(|e| e.to_string())?;
    let execute_s = t.elapsed().as_secs_f64();
    let (expected_rows, expected_cols) = api_ref.dimensions(h).map_err(|e| e.to_string())?;
    let (expected_rows, expected_cols) = (i64::from(expected_rows), i64::from(expected_cols));
    let (mut intermediate, mut direct) = (PathBuf::new(), false);
    let mut save_s = 0.0;
    if allow_direct_xlsx {
        board.update("受信・保存", line_percent("transfer", 0.0), "XLSXを直接受信", Some("transfer"), None);
        let _ = std::fs::remove_file(&db);
        let t = Instant::now();
        let direct_ok = api_ref.save_xlsx(h, &db).map_err(|e| e.to_string()).and_then(|_| {
            if !std::fs::metadata(&db).map(|m| m.len() > 0).unwrap_or(false) {
                return Err(format!("API直接XLSXが作成されませんでした: {}", db.display()));
            }
            export::verify_xlsx_direct(&db, expected_cols as usize).map_err(|e| match e {
                ExportErr::Fail(m) => m,
                ExportErr::Unsure => "XLSX を確かめられません".into(),
            })
        });
        match direct_ok {
            Ok(()) => {
                save_s = t.elapsed().as_secs_f64();
                direct = true;
                intermediate = db.clone();
            }
            Err(e) => {
                log.push(format!("API直接XLSX保存に失敗したためCSV経由へフォールバック line={} job={name} error={e}", board.line));
                let _ = std::fs::remove_file(&db);
            }
        }
    }
    if !direct {
        board.update("受信・保存", line_percent("transfer", 0.0), "受信待ち", Some("transfer"), None);
        let csv = run.work.join(format!("navi_{}_{stamp}.csv", run.job_index));
        temps.push(csv.clone());
        let t = Instant::now();
        api_ref.save_csv(h, &csv, crosstab).map_err(|e| e.to_string())?;
        save_s = t.elapsed().as_secs_f64();
        if !std::fs::metadata(&csv).map(|m| m.len() > 0).unwrap_or(false) {
            return Err(format!("API中間CSVが作成されませんでした: {}", csv.display()));
        }
        intermediate = csv;
    }
    api_ref.close_catalog();
    // ---- 仕上げ ----
    board.update(
        "変換・検証",
        line_percent("convert", 0.0),
        &format!("{}へ変換中 · {expected_rows}件", fmt.to_uppercase()),
        Some("convert"),
        None,
    );
    let digest = if pyish::truthy(j.get("skip_if_unchanged").unwrap_or(&Value::Null)) {
        publish::intermediate_fingerprint(&intermediate)
    } else {
        String::new()
    };
    if !digest.is_empty() && publish::unchanged_since_last(&roots, &target, &digest) {
        let total = started.elapsed().as_secs_f64();
        log.push(format!("PUBLISH_SKIPPED_UNCHANGED line={} job={name} target={} elapsed={total:.2}s", board.line, target.display()));
        board.update("変更なし", 100.0, "前回と同じ内容のため更新しませんでした", None, Some((total * 10.0).round() / 10.0));
        let mut m = Map::new();
        for (k, v) in [
            ("ok", json!(true)),
            ("job", json!(name)),
            ("format", json!(fmt)),
            ("rows", json!(expected_rows)),
            ("columns", json!(expected_cols)),
            ("elapsed", json!(total)),
            ("target", json!(target.to_string_lossy())),
            ("unchanged", json!(true)),
            ("result", json!(format!("{name}: 前回と同じ内容のため更新しませんでした / {total:.1}秒"))),
            ("column_names", json!([])),
            ("rne_path", json!(rp)),
            ("extra_formats", json!([])),
            ("split_parts", json!(0)),
            ("split_shape", json!("")),
            ("split_how", json!("")),
            ("row_axis", json!("")),
            ("axis_seconds", Value::Null),
            ("split_reason", json!("")),
            ("race_winner", json!("")),
            ("execute_seconds", json!(0)),
            ("save_seconds", json!(0)),
            ("total_seconds", json!(round2(total))),
            ("transfer_bytes", json!(0)),
            ("merge_seconds", json!(0)),
            ("transfer_kbs", Value::Null),
        ] {
            m.insert(k.into(), v);
        }
        return Ok(m);
    }
    let reject = settings.get("reject_zero_rows").is_some_and(pyish::truthy);
    let (nr, nc);
    // 作業ファイルの見出し（列名）。書き出した見出しが、そのまま読み戻した見出しになる
    let mut written_headers: Option<Vec<String>> = None;
    if direct {
        nr = expected_rows;
        nc = expected_cols;
    } else {
        let shape = extract::header_shape(j.get("type"), layout.as_ref());
        let enc = text(j.get("_intermediate_encoding"));
        let ex = extract::read_extract(&intermediate, &shape, &enc, reject, Some(expected_rows), Some(expected_cols)).map_err(fail_text)?;
        let (r, c) = export::export_data(&db, &j, &ex.headers, &ex.body, run.now).map_err(fail_text)?;
        nr = r as i64;
        nc = c as i64;
        written_headers = Some(ex.headers);
    }
    board.update(
        "公開",
        line_percent("publish", 0.0),
        &format!("{} へ公開中", paths::py_name(&target.to_string_lossy())),
        Some("publish"),
        None,
    );
    let pubd = publish::publish(&db, &target, run.backup, &roots, &opts, false, run.now, None, log).map_err(|e| match e {
        publish::PublishErr::Permission(m) | publish::PublishErr::Io(m) => m,
        publish::PublishErr::Unsure => "公開できません".into(),
    })?;
    let (published, pending, reason, waited, attempts, advice) = match pubd {
        Published::Done { .. } => (true, String::new(), String::new(), Value::Null, Value::Null, Vec::new()),
        Published::Pending { pending, reason, waited, attempts, advice, .. } => {
            (false, pending, reason, json!(waited), json!(attempts), advice)
        }
    };
    // 差し替えられなかった回の指紋を覚えると、次の実行が「前回と同じ」と判断して公開しない。公開できた回だけ覚える
    if !digest.is_empty() && published {
        publish::remember_published(&roots, &target, &digest, nr, nc, &core.now().format("%Y-%m-%dT%H:%M:%S").to_string());
    }
    let total = started.elapsed().as_secs_f64();
    board.update("完了", 100.0, &format!("{nr}件/{nc}列"), None, Some((total * 10.0).round() / 10.0));
    // 列名は、ここでしか分からない（作業ファイルの見出しだけ読んで持ち帰る。書き込みは親が行う）
    let mut column_names: Vec<String> = Vec::new();
    let cached = config::read_with(core, |_, conn| {
        let (key, sig) = (crate::runs::rne_key(&rp), crate::runs::rne_signature(&rp));
        Ok(crate::rnemaster::load_column_cache(conn, &rp, &key, &sig)?
            .is_some_and(|m| !pyish::truthy(m.get("stale").unwrap_or(&Value::Null))))
    })
    .map(|(_, hit)| hit)
    .unwrap_or(false);
    if !cached {
        column_names = match written_headers {
            Some(h) => h,
            // XLSX を API が直接書いた形は、Rust ではまだ見出しを読めない（空のまま。列の控えは更新されない）
            None => crate::inspectroutes::read_header_names(&db.to_string_lossy(), &j).unwrap_or_default(),
        };
    }
    let tbytes = std::fs::metadata(&intermediate).map(|m| m.len() as i64).unwrap_or(0);
    let mut m = Map::new();
    let mut put = |k: &str, v: Value| {
        m.insert(k.into(), v);
    };
    put("ok", json!(true));
    put("job", json!(name));
    put("format", json!(fmt));
    put("rows", json!(nr));
    put("columns", json!(nc));
    put("elapsed", json!(total));
    put("target", json!(target.to_string_lossy()));
    put("result", json!(result_line(&name, nr, nc, total, if published { None } else { Some(&pending) })));
    put("published", json!(published));
    put("pending", json!(pending));
    put("hold_reason", json!(reason));
    put("hold_waited", waited);
    put("hold_attempts", attempts);
    put("hold_advice", json!(advice));
    put("column_names", json!(column_names));
    put("rne_path", json!(rp));
    put("extra_formats", json!([]));
    put("split_parts", json!(0));
    put("split_shape", json!(""));
    put("split_how", json!(""));
    put("row_axis", json!(""));
    put("axis_seconds", Value::Null);
    put("split_reason", json!(split_reason));
    put("race_winner", json!(""));
    put("execute_seconds", json!(round2(execute_s)));
    put("save_seconds", json!(round2(save_s)));
    put("total_seconds", json!(round2(total)));
    put("transfer_bytes", json!(tbytes));
    put("merge_seconds", json!(0));
    put("transfer_kbs", if save_s > 0.0 { json!((tbytes as f64 / 1024.0 / save_s * 10.0).round() / 10.0) } else { Value::Null });
    Ok(m)
}

fn fail_text(e: ExportErr) -> String {
    match e {
        ExportErr::Fail(m) => m,
        ExportErr::Unsure => "書き出せません".into(),
    }
}
