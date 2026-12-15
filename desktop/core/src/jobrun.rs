//! 対象 1 件を、RNE から取り出して公開するまで行う（app.py の _process_api_job_once。ワーカーの本体。段 N4-6）。
//!
//! 受け持つのは、ふつうの 1 本の実行・後処理・同時出力・値ごとに分ける回（2.170.0 から）・分割で取る回（2.173.0 から。`jobsplit.rs`。期間指定のないものだけ）。
//! それ以外（期間指定つきの分割・ACCESS・Rust の M が読めない後処理）は、親が先に見分けて、これまでどおり Python のワーカーへ回す（`eligible`・`route`）。
//! 流れ: 準備（出力名・形式の確認・保留の適用・RNE の確認・配置） → DLL（セッション・接続・RNE を開く・期間・実行・件数・保存） → 仕上げ
//! （前回と同じなら何もしない／中間 CSV を読む・書き出す・公開・指紋）。進み具合は NAVI_WORKER_STATUS へ書く（Python の update_parallel_line と同じ形）。
use crate::export::{self, ExportErr};
use crate::finish::{self, Finish, Stage};
use crate::navi::Navi;
use crate::publish::{self, Roots};
use crate::routes::Core;
use crate::{config, inspectrun, joinplan, naming, paths, periodrun, pyish, rnelayout, variantcond, variants, variantsplit};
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
pub(crate) struct Board {
    path: Option<PathBuf>,
    pub(crate) line: String,
    job: String,
    job_id: String,
}

impl Board {
    /// 環境変数（NAVI_WORKER_STATUS・NAVI_WORKER_LINE）から作る。無ければ default_line。
    pub(crate) fn from_env(job: &Map<String, Value>, default_line: &str) -> Board {
        Board {
            path: std::env::var_os("NAVI_WORKER_STATUS").filter(|p| !p.is_empty()).map(PathBuf::from),
            line: std::env::var("NAVI_WORKER_LINE").ok().filter(|l| !l.is_empty()).unwrap_or_else(|| default_line.to_string()),
            job: text(job.get("name")),
            job_id: text(job.get("id")),
        }
    }

    pub(crate) fn update(&self, state: &str, percent: f64, detail: &str, phase: Option<&str>, elapsed: Option<f64>) {
        self.update_with(state, percent, detail, phase, elapsed, None);
    }

    /// 値ごとの様子（variants）を添えて書く（値ごとに分けて出す回）。
    fn update_with(
        &self,
        state: &str,
        percent: f64,
        detail: &str,
        phase: Option<&str>,
        elapsed: Option<f64>,
        variants: Option<Vec<Value>>,
    ) {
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
        if let Some(v) = variants {
            m.insert("variants".into(), json!(v));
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
/// ACCESS で出す（DATARELAY_ACCDB=rust でないとき）・Rust の M が読めない後処理・同時出力の形式を決められない、のどれかなら取れない（値ごとに分ける回・後処理・同時出力は取れる）。
/// 分割の要否は、親が保存済みの裏付けから決める（plan_run_split）ので、ここでは見ない（呼ぶ側が、先に見る）。
pub fn eligible(job: &Map<String, Value>, cfg: &Map<String, Value>) -> Result<(), &'static str> {
    let fmt = naming::normalize_output_format(job.get("output_format"), job.get("output_file"));
    if fmt == "accdb" && !crate::accdb::rust_enabled() {
        return Err("ACCESS は Access（COM）を起動するので、Python のワーカー");
    }
    if variants::active(job).unwrap_or(false) {
        let settings = cfg.get("settings").and_then(Value::as_object).cloned().unwrap_or_default();
        if !matches!(variants::method(job, &settings), Ok("combined") | Ok("parallel")) {
            return Err("値ごとに分けて出す取り方を決められない対象は、Python のワーカー");
        }
    }
    // 後処理: 取り出した表に M の式を当ててから変換へ渡す（クエリで選ぶ後処理は、その式を Rust の M が読めるときだけ）
    crate::postrun::route(job, cfg)?;
    // 同時出力: 主の形式の公開のあと、同じ中間データから残りの形式も作る（値ごとに分けて出す回も、値ごとに作る）
    match naming::job_extra_formats(job) {
        None => return Err("同時出力の形式を決められない対象は、Python のワーカー"),
        Some(e) if !e.is_empty() => {
            if e.contains(&"accdb") && !crate::accdb::rust_enabled() {
                return Err("ACCESS は Access（COM）を起動するので、Python のワーカー");
            }
        }
        Some(_) => {}
    }
    Ok(())
}

/// 親が、この対象を Rust のワーカーへ回してよいかを、起こす前に決める。回せなければ理由（親は Python のワーカーへ回す）。
/// `eligible` に加えて、分割で取るかどうかも、ワーカーの中と同じ決め方（plan_run_split）で先に見る。分割で取る回は、期間指定がなく DATARELAY_SPLIT_WORKER=python でない PC だけ（`jobsplit::accepts`）。
pub fn route(core: &Core, cfg: &Map<String, Value>, job: &Map<String, Value>) -> Result<(), String> {
    eligible(job, cfg).map_err(String::from)?;
    let rp = config::rne_path(core, job, cfg).ok_or("RNEの場所を決められません")?;
    if variants::active(job).unwrap_or(false) && prelude(core, job, cfg, chrono::Local::now().naive_local()).is_err() {
        return Err("値ごとの出し先を決められない対象は、Python のワーカー".into());
    }
    let fmt = naming::normalize_output_format(job.get("output_format"), job.get("output_file"));
    let budget = job.get("_split_budget").filter(|v| pyish::truthy(v)).and_then(Value::as_i64).unwrap_or(1);
    let (_, (plan, _)) = config::read_with(core, |c, conn| {
        crate::runsplit::plan_run_split(core, conn, &rp, job, c, fmt, budget).map_err(|_| crate::config::Pass)
    })
    .map_err(|_| "分割の要否を決められません".to_string())?;
    if plan.is_some() {
        crate::jobsplit::accepts(job, crate::jobsplit::rust_worker_chosen())?;
    }
    Ok(())
}

/// 取り出した結果の 1 行の文（result）。`split` は、分割で取れたときの言葉（" / 行3分割" など。無ければ空）。
fn result_line(name: &str, rows: i64, cols: i64, total: f64, split: &str, pending: Option<&str>) -> String {
    let hold = pending.map_or(String::new(), |p| format!(" / 更新保留: {p}"));
    format!("{name}: {rows}件/{cols}列 / {total:.1}秒{split}{hold}")
}

/// 値ごとに分けて出す対象の前置き（process_api_parallel_job の前半）。実行時の条件の差し替え（ov）と、値ごとの「1回ぶんの対象」。
pub struct Prelude {
    pub ov: Map<String, Value>,
    pub parts: Vec<Map<String, Value>>,
}

/// 出し先・RNE のキー・表側の位置を決める。決められなければ理由（Python が「値ごとの出し先を決められません: …」と返す文）。
pub fn prelude(core: &Core, job: &Map<String, Value>, cfg: &Map<String, Value>, now: chrono::NaiveDateTime) -> Result<Prelude, String> {
    let v = config::normalize_variants(job.get("variants").unwrap_or(&Value::Null)).map_err(|_| "variants を読めません".to_string())?;
    let every = v["scope"] == json!("all");
    if every {
        let e = crate::variantsroutes::name_error(&v);
        if !e.is_empty() {
            return Err(e);
        }
    }
    let values: Vec<String> = v["values"].as_array().map(|a| a.iter().map(pyish::py_str).collect()).unwrap_or_default();
    let parts = if every {
        Vec::new()
    } else {
        let made = variants::variant_jobs(core, job, cfg, now, &values)
            .map_err(|_| "設定を読めません".to_string())?
            .map_err(|_| "同じファイル名になる値があります".to_string())?;
        crate::finishvariants::one_jobs(job, made)
    };
    let rp = config::rne_path(core, job, cfg).ok_or("RNEの場所を決められません")?;
    let conds = rnelayout::read_conditions(&rp).ok().flatten().unwrap_or_default();
    let side = rnelayout::read_layout(&rp).ok().flatten().map(|l| l.side).unwrap_or_default();
    let item = pyish::text_or_empty(v.get("item"));
    let rne_keys: Vec<String> = conds.iter().find(|c| c.name == item).map(|c| c.keys.clone()).unwrap_or_default();
    let mut ov = Map::new();
    ov.insert("item".into(), json!(item));
    ov.insert("values".into(), json!(parts.iter().map(|p| pyish::text_or_empty(p.get("_variant_value"))).collect::<Vec<_>>()));
    ov.insert("all".into(), json!(every));
    ov.insert("rne_keys".into(), json!(rne_keys));
    ov.insert("side_index".into(), side.iter().position(|x| *x == item).map_or(Value::Null, |i| json!(i)));
    Ok(Prelude { ov, parts })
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
    /// 値ごとに並列で分けるとき、値ごとの子を起こす Rust のワーカーの実行ファイル（--navi-worker を受け付ける物）。無ければ並列は取れない
    pub exe: Option<PathBuf>,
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

/// 値ごとに並列: 値ごとに別のワーカーを起こして問い合わせ、結果を 1 つにまとめる（_variants_in_parallel）。
fn in_parallel(run: &Run, board: &Board, j: &Map<String, Value>, p: &Prelude, rp: &str) -> Result<Map<String, Value>, String> {
    let exe = run.exe.as_deref().ok_or("値ごとの並列は、このワーカーでは取れません")?;
    let program = run.core.program_root().ok_or("アプリの場所が分かりません")?;
    let work = run.work.join(format!("variants_{}", run.now.format("%Y%m%d_%H%M%S_%6f")));
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    let racers = crate::racers::Run { python: Path::new(""), program_root: program, work: &work, timeout: 0, limit: None };
    let line = |u: &crate::variantsrun::LineUpdate| {
        board.update_with(u.state, u.percent, u.detail, u.phase, u.elapsed, Some(u.variants.clone()));
    };
    let backup = run.backup.to_string_lossy();
    crate::variantsrun::variants_in_parallel(
        run.core,
        &racers,
        j,
        &p.parts,
        &p.ov,
        run.job_index,
        run.total_jobs,
        run.cfg,
        "",
        "",
        &backup,
        &board.line,
        rp,
        Some(exe),
        &|| false,
        &line,
    )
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
    let rp = config::rne_path(core, &j, cfg).ok_or("RNEの場所を決められません")?;
    // 値ごとに分けて出す対象は、出し先・RNE のキー・表側の位置を先に決める（まとめて 1 回で取る）
    let mut variant_note = Map::new();
    let override_ov: Option<Map<String, Value>> = if variants::active(&j).unwrap_or(false) {
        match prelude(core, &j, cfg, run.now) {
            Ok(p) => {
                let every = p.ov.get("all").is_some_and(pyish::truthy);
                let how = variants::method(&j, &settings).unwrap_or("combined");
                log.push(format!(
                    "VARIANTS_START line={} job={name} method={how} item={} values={} rne_keys={} side_index={}",
                    board.line,
                    text(p.ov.get("item")),
                    if every { "all".to_string() } else { pyish::py_str(&p.ov["values"]) },
                    pyish::py_str(&p.ov["rne_keys"]),
                    pyish::py_str(&p.ov["side_index"])
                ));
                if how == "parallel" {
                    return in_parallel(run, board, &j, &p, &rp.to_string());
                }
                j.insert("_cond_override".into(), Value::Object(p.ov.clone()));
                j.insert("_variant_parts".into(), json!(p.parts));
                Some(p.ov)
            }
            Err(e) => {
                board.update("失敗", 100.0, &e, None, None);
                let mut m = Map::new();
                m.insert("ok".into(), json!(false));
                m.insert("job".into(), json!(name));
                m.insert("elapsed".into(), json!(started.elapsed().as_secs_f64()));
                m.insert("error".into(), json!(format!("値ごとの出し先を決められません: {e}")));
                return Ok(m);
            }
        }
    } else {
        // 値ごとに並列の子のワーカー: 親が決めた条件の差し替えと、値 1 つぶんの対象を受け取って、まとめて 1 回と同じ道を通る
        j.get("_cond_override").and_then(Value::as_object).cloned()
    };
    // 出力名・形式の確認
    let out_file = naming::resolve_output_filename(&j, Some(&rp), run.now).map_err(|_| "出力ファイル名を決められません".to_string())?;
    j.insert("output_file".into(), json!(out_file));
    let fmt = export::validate_output_contract(&j).map_err(|e| match e {
        ExportErr::Fail(m) => m,
        ExportErr::Unsure => "出力形式を確認できません".into(),
    })?;
    // ACCESS の空テンプレートの場所（親が決める物。Python の parent の `_accdb_template`）
    // 同時出力: 主と重ならない形式の並び（決められない対象は、親が先に Python へ回している）
    let extra_formats: Vec<&'static str> = naming::job_extra_formats(&j).unwrap_or_default();
    if (fmt == "accdb" || extra_formats.contains(&"accdb")) && !j.contains_key("_accdb_template") {
        let raw = naming::text_or(cfg.get("accdb_template"), r".\assets\empty.accdb");
        j.insert("_accdb_template".into(), json!(b.resolve_path(Some(&raw), None)));
    }
    let out_dir = PathBuf::from(joinplan::output_folder(&b, &j, cfg));
    let target = out_dir.join(&out_file);
    let roots = Roots { local_root: paths::local_root(), local_backup: paths::local_root().join("backup") };
    let opts = finish::opts_of(&settings, run.timing.clone());
    // 保留ファイルの確認・適用は、公開先（ネットワーク共有）への操作。抽出前の待ちとして先に行う
    publish::apply_pending(&target, run.backup, &roots, &opts, run.now, None, None, log)
        .map_err(|_| "保留ファイルを確認できません".to_string())?;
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
    // 値ごとに分けて出す回は、絞れたかを中身で確かめるため、必ず CSV を通す
    // 同時に出す形式があるなら、共通の中間データ（CSV）を必ず通す（直接受信した XLSX からは他の形式へ作り直せない）
    let allow_direct_xlsx = fmt == "xlsx" && extra_formats.is_empty() && !crosstab && override_ov.is_none() && !crate::postrun::active(&j);
    board.update("開始", line_percent("session", 0.0), fmt, Some("session"), None);
    log.push(format!(
        "PARALLEL_JOB_START line={} job={name} index={}/{} format={fmt} target={}",
        board.line,
        run.job_index,
        run.total_jobs,
        target.display()
    ));
    if !extra_formats.is_empty() {
        log.push(format!(
            "MULTI_FORMAT job={name} primary={fmt} extras={} intermediate=CSV note=抽出は1回のまま変換と公開だけを繰り返します",
            extra_formats.join(",")
        ));
    }
    if override_ov.is_some() && crosstab {
        return Err("集計表（表頭のある RNE）は、値ごとに分けて出せません".into());
    }
    // 分割で取るかは、保存済みの裏付けから決める（plan_run_split）。値ごとの回は分けない（分割の各パートへ条件の差し替えを配るより、値ごとに 1 本で取るほうが確か）
    let (chosen, split_reason) = if override_ov.is_some() {
        (None, "値ごとに分けて出す回のため分割しません".to_string())
    } else {
        let budget = j.get("_split_budget").filter(|v| pyish::truthy(v)).and_then(Value::as_i64).unwrap_or(1);
        let (_, (plan, why)) = config::read_with(core, |c, conn| {
            crate::runsplit::plan_run_split(core, conn, &rp, &j, c, fmt, budget).map_err(|_| crate::config::Pass)
        })
        .map_err(|_| "分割の要否を決められません".to_string())?;
        (plan.map(Value::Object), why)
    };
    let (mut intermediate, mut direct) = (PathBuf::new(), false);
    let (mut expected_rows, mut expected_cols) = (0_i64, 0_i64);
    let (mut execute_s, mut save_s) = (0.0, 0.0);
    let mut taken: Option<crate::jobsplit::Taken> = None;
    match &chosen {
        None => log.push(format!("SPLIT_RUN_SKIP line={} job={name} rne={rp} 理由={split_reason}", board.line)),
        Some(c) => {
            // 受け持てない対象（期間指定つき・環境変数のない PC）は、親が先に Python へ回している。ここへ来たら断る（防御）
            if crate::jobsplit::accepts(&j, crate::jobsplit::rust_worker_chosen()).is_err() {
                return Err("分割で取る対象は Rust のワーカーでは取れません".into());
            }
            let exe = run.exe.clone().or_else(|| std::env::current_exe().ok()).ok_or("窓の実行ファイルが分かりません")?;
            let split_work = run.work.join(format!("split_{}_{stamp}", run.job_index));
            let api_csv = run.work.join(format!("navi_{}_{stamp}.csv", run.job_index));
            board.update("分割して取得", line_percent("execute", 0.0), &crate::jobsplit::how(c), Some("execute"), None);
            match crate::jobsplit::take(core, &exe, &j, cfg, c, &split_work, &api_csv, &board.line, log) {
                Ok(t) => {
                    temps.push(api_csv.clone());
                    (expected_rows, expected_cols) = (t.rows, t.cols);
                    intermediate = api_csv;
                    execute_s = t.stats.get("execute_seconds").and_then(Value::as_f64).unwrap_or(0.0);
                    save_s = t.stats.get("transfer_seconds").and_then(Value::as_f64).unwrap_or(0.0);
                    taken = Some(t);
                }
                Err(e) => {
                    // 公開するファイルを落とさないことを最優先にする。分割で転んだら、そのまま 1 本で取り直す
                    log.push(format!("SPLIT_RUN_FALLBACK line={} job={name} rne={rp} error={e} 分割なしでやり直します", board.line));
                    board.update("分割なしで再実行", 20.0, &e.chars().take(80).collect::<String>(), None, None);
                    let _ = std::fs::remove_file(&api_csv);
                }
            }
        }
    }
    let split_used = taken.is_some();
    // ---- DLL ----（分割で取れた回は、ここを通らない）
    if !split_used {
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
        if let Some(ov) = &override_ov {
            board.update("値を絞る", line_percent("session", 0.95), &variantsplit::query_text(ov), Some("session"), None);
            variant_note = variantcond::variant_conditions(api_ref, h, &name, ov, &board.line, log)?;
        }
        periodrun::ensure_period_before_execute(api_ref, period_spec.as_mut(), &board.line, log).map_err(|e| match e {
            ExportErr::Fail(m) => m,
            ExportErr::Unsure => "期間を確かめられません".into(),
        })?;
        let execute_text = match &override_ov {
            Some(ov) if ov.get("all").is_some_and(pyish::truthy) => "出てきた値すべてを問い合わせ中（1回）".to_string(),
            Some(ov) => format!("{}値をまとめて問い合わせ中（1回）", ov.get("values").and_then(Value::as_array).map_or(0, Vec::len)),
            None => "サーバーへ問い合わせ中".to_string(),
        };
        board.update("問い合わせ実行", line_percent("execute", 0.0), &execute_text, Some("execute"), None);
        let t = Instant::now();
        api_ref.execute(h).map_err(|e| e.to_string())?;
        execute_s = t.elapsed().as_secs_f64();
        let (rows, cols) = api_ref.dimensions(h).map_err(|e| e.to_string())?;
        (expected_rows, expected_cols) = (i64::from(rows), i64::from(cols));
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
            api_ref.save_csv(h, &csv, crosstab || override_ov.is_some()).map_err(|e| e.to_string())?;
            save_s = t.elapsed().as_secs_f64();
            if !std::fs::metadata(&csv).map(|m| m.len() > 0).unwrap_or(false) {
                return Err(format!("API中間CSVが作成されませんでした: {}", csv.display()));
            }
            intermediate = csv;
        }
        api_ref.close_catalog();
    }
    // 値ごとに分けて出す: まとめて受け取った中間 CSV を値ごとに分け、値ごとに 変換 → 公開 する
    if override_ov.is_some() {
        let mut metrics = Map::new();
        metrics.insert("execute_seconds".into(), json!(round2(execute_s)));
        metrics.insert("save_seconds".into(), json!(round2(save_s)));
        metrics.insert("query_rows".into(), json!(expected_rows));
        let rp_s = rp.to_string();
        let env = crate::finishvariants::Env {
            core,
            job: &j,
            cfg,
            intermediate: &intermediate,
            backup: run.backup,
            local_export: &local_export,
            stamp: &stamp,
            fmt,
            expected_cols,
            job_started: started,
            line_name: &board.line,
            rp: &rp_s,
            metrics: &metrics,
            now: run.now,
            timing: run.timing.clone(),
        };
        let line = |u: &crate::variantsrun::LineUpdate| {
            board.update_with(u.state, u.percent, u.detail, u.phase, u.elapsed, Some(u.variants.clone()));
        };
        return match crate::finishvariants::finish_variants(&env, &mut variant_note, &line, log) {
            Ok(m) => Ok(m),
            Err(Some(e)) => Err(e),
            Err(None) => Err("値ごとの仕上げは Rust のワーカーでは取れません".into()),
        };
    }
    // ---- 仕上げ ----
    board.update(
        "変換・検証",
        line_percent("convert", 0.0),
        &format!("{}へ変換中 · {expected_rows}件", fmt.to_uppercase()),
        Some("convert"),
        None,
    );
    let target_s = target.to_string_lossy().to_string();
    let fin = Finish {
        job: &j,
        settings: &settings,
        layout: layout.as_ref(),
        roots: &roots,
        opts: &opts,
        now: run.now,
        backup: run.backup,
        intermediate: &intermediate,
        db: &db,
        target: &target,
        direct,
        expected_rows,
        expected_cols,
        line: &board.line,
        name: &name,
        started,
        gate: None,
        convert_gate: None,
        stamp_now: core.now().format("%Y-%m-%dT%H:%M:%S").to_string(),
        extras: if extra_formats.is_empty() {
            None
        } else {
            Some(finish::Extras { formats: &extra_formats, work_dir: &local_export, stamp: &stamp })
        },
        post: Some(crate::postrun::Ctx { core, cfg }),
    };
    let publish_text = format!("{} へ公開中", paths::py_name(&target_s));
    let done = finish::finish(
        &fin,
        &mut |stage, total| match stage {
            Stage::ConvertStart => board.update(
                "変換・検証",
                line_percent("convert", 0.0),
                &format!("{}へ変換中 · {expected_rows}件", fmt.to_uppercase()),
                Some("convert"),
                None,
            ),
            Stage::Unchanged => {
                board.update("変更なし", 100.0, "前回と同じ内容のため更新しませんでした", None, Some((total * 10.0).round() / 10.0))
            }
            Stage::Convert => {}
            Stage::Post => board.update(
                "後処理",
                line_percent("convert", 0.0),
                &{
                    let s = crate::postrun::summary(j.get("post").unwrap_or(&Value::Null), "");
                    if s.is_empty() {
                        "後処理".to_string()
                    } else {
                        s
                    }
                },
                Some("convert"),
                None,
            ),
            Stage::Publish => board.update("公開", line_percent("publish", 0.0), &publish_text, Some("publish"), None),
            Stage::Extras => board.update(
                "同時出力",
                line_percent("publish", 0.6),
                &format!("あと{}形式を同じデータから作成中", extra_formats.len()),
                Some("publish"),
                None,
            ),
        },
        log,
    )?;
    if done.unchanged {
        let total = done.total;
        let mut m = Map::new();
        for (k, v) in [
            ("ok", json!(true)),
            ("job", json!(name)),
            ("format", json!(fmt)),
            ("rows", json!(done.rows)),
            ("columns", json!(done.cols)),
            ("elapsed", json!(total)),
            ("target", json!(target_s)),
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
    let (nr, nc) = (done.rows, done.cols);
    let (published, pending, reason, waited, attempts, advice) =
        (done.published, done.pending.clone(), done.reason.clone(), done.waited.clone(), done.attempts.clone(), done.advice.clone());
    let written_headers = done.headers.clone();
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
            // XLSX を API が直接書いた形は、文字だけの 1 行目なら Rust が読む。読めない形は空のまま（列の控えは更新されない）
            None => crate::inspectroutes::read_header_names(&db.to_string_lossy(), &j).unwrap_or_default(),
        };
    }
    // 転送の内訳。分割なしは測った秒から、分割は各片の実測から取る
    let stat = |k: &str| taken.as_ref().and_then(|t| t.stats.get(k)).cloned();
    let tbytes = stat("transfer_bytes")
        .and_then(|v| v.as_i64())
        .unwrap_or_else(|| std::fs::metadata(&intermediate).map(|m| m.len() as i64).unwrap_or(0));
    let (execute_s, save_s) = (
        stat("execute_seconds").and_then(|v| v.as_f64()).unwrap_or(execute_s),
        stat("transfer_seconds").and_then(|v| v.as_f64()).unwrap_or(save_s),
    );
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
    let split_text = match (&chosen, &taken) {
        (Some(c), Some(t)) => crate::jobsplit::label(&crate::jobsplit::how(c), t.winner),
        _ => String::new(),
    };
    let result = result_line(&name, nr, nc, total, &split_text, if published { None } else { Some(&pending) })
        + &finish::extra_format_note(&done.extra_results)
        + &crate::postrun::note(done.post.as_ref());
    put("result", json!(result));
    put("published", json!(published));
    put("pending", json!(pending));
    put("hold_reason", json!(reason));
    put("hold_waited", waited);
    put("hold_attempts", attempts);
    put("hold_advice", json!(advice));
    put("column_names", json!(column_names));
    put("rne_path", json!(rp));
    put("extra_formats", json!(done.extra_results));
    for (k, v) in crate::jobsplit::fields(chosen.as_ref(), taken.as_ref()) {
        put(k, v);
    }
    put("split_reason", json!(split_reason));
    put("execute_seconds", json!(round2(execute_s)));
    put("save_seconds", json!(round2(save_s)));
    put("total_seconds", json!(round2(total)));
    put("transfer_bytes", json!(tbytes));
    put("merge_seconds", stat("merge_seconds").unwrap_or(json!(0)));
    put("transfer_kbs", if save_s > 0.0 { json!((tbytes as f64 / 1024.0 / save_s * 10.0).round() / 10.0) } else { Value::Null });
    Ok(m)
}
