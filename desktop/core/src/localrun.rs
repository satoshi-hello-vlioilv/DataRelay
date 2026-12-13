//! 手元のファイルから作る対象 1 件の実行（lib/navi_textrun.py の process_local_job・run_local_in_worker。ワーカーの `local`）。
//!
//! 受け持つのは、いまのところ **固定長・区切りのテキスト（source=text）** だけ。結合（join）とクエリ（mquery）は Python のワーカー（route が断る）。
//! 後処理がある・同時出力がある対象も、仕上げの一部をまだ Rust が持たないので Python のワーカー。ACCESS は DATARELAY_ACCDB=rust のときだけ。
//! 流れ: 入口の確認（出力名・形式・読取マスタ・ファイル） → 保留の適用 → 全件を読んで中間 CSV（UTF-8 BOM 付き）へ → 仕上げ（変換・公開・指紋。finish::finish）。
//! 材料の待ち合わせと実行の記録は親が受け持つ。記録は答えの `record` に入れて返し、親がそのまま実行の記録へ渡す（Python と同じ約束）。
//! 環境変数 DATARELAY_LOCAL_WORKER=rust を申し出た PC だけ動く（実機で確かめてから既定にする）。
use crate::export::{self, ExportErr};
use crate::finish::{self, Stage};
use crate::jobrun::Board;
use crate::publish::{self, Roots};
use crate::routes::Core;
use crate::{joinplan, masters, naming, paths, pyish, settings, textread};
use serde_json::{json, Map, Value};
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// Rust のワーカーで手元の対象を流すか（環境変数 DATARELAY_LOCAL_WORKER=rust）。
pub fn enabled() -> bool {
    std::env::var("DATARELAY_LOCAL_WORKER").is_ok_and(|v| v.trim().eq_ignore_ascii_case("rust"))
}

fn text(v: Option<&Value>) -> String {
    pyish::text_or_empty(v)
}

fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

/// この対象を、Rust のワーカーで取れるか。取れなければ理由（親は Python のワーカーへ回す）。
pub fn route(cfg: &Map<String, Value>, job: &Map<String, Value>) -> Result<(), String> {
    if settings::job_source(&text(job.get("source"))) != "text" {
        return Err("テキスト以外（結合・クエリ）の手元の対象は、Python のワーカー".into());
    }
    let fmt = naming::normalize_output_format(job.get("output_format"), job.get("output_file"));
    if fmt == "accdb" && !crate::accdb::rust_enabled() {
        return Err("ACCESS は Access（COM）を起動するので、Python のワーカー".into());
    }
    if job.get("post").is_some_and(|p| p.as_object().is_some_and(|m| !m.is_empty())) {
        return Err("後処理がある対象は、Python のワーカー".into());
    }
    if naming::job_extra_formats(job).is_none_or(|e| !e.is_empty()) {
        return Err("同時出力がある対象は、Python のワーカー".into());
    }
    // 読取マスタの区切りが正規表現のときは、Python の re でしか確かめられない
    if let Some(l) = layout_of(job, cfg) {
        if masters::validate_layout(&l).is_err() {
            return Err("正規表現の区切りの読取マスタは、Python のワーカー".into());
        }
    }
    Ok(())
}

/// 設定の読取マスタから、対象が選んだ 1 件（find_text_layout）。
fn layout_of(job: &Map<String, Value>, cfg: &Map<String, Value>) -> Option<Value> {
    let lid = pyish::strip(&text(job.get("layout_id"))).to_string();
    if lid.is_empty() {
        return None;
    }
    cfg.get("text_layouts")?.as_array()?.iter().find(|l| l["id"].as_str() == Some(lid.as_str())).cloned()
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
    /// 基準の時刻（出力名・作業ファイルの名前）
    pub now: chrono::NaiveDateTime,
    /// 公開の時間の決まり（試験では短くする）
    pub timing: publish::Timing,
    pub line: String,
    /// 親が材料を待った秒数（実績に残す）
    pub waited: Option<f64>,
}

/// 失敗の答え（local_failure）。
fn failure(job: &Map<String, Value>, e: &str) -> Map<String, Value> {
    let name = text(job.get("name"));
    let mut m = Map::new();
    m.insert("ok".into(), json!(false));
    m.insert("job".into(), json!(name));
    m.insert("error".into(), json!(e));
    m.insert("detail".into(), json!(e));
    m.insert("job_result".into(), json!({"job": name, "job_id": text(job.get("id")), "status": "failed", "detail": e}));
    m.insert("record".into(), json!({"status": "failed", "detail": e}));
    m
}

/// 1 件を通す。→ 答えの辞書（ok・job・…・record。失敗は ok=false と error）。ログは `log` へ溜める。
pub fn process(run: &Run, log: &mut Vec<String>) -> Map<String, Value> {
    let board = Board::from_env(run.job, &run.line);
    match inner(run, &board, log) {
        Ok(m) => m,
        Err(e) => {
            log.push(format!("LOCAL_JOB_FAILED job={} kind=text error={e}", text(run.job.get("name"))));
            failure(run.job, &e)
        }
    }
}

fn inner(run: &Run, board: &Board, log: &mut Vec<String>) -> Result<Map<String, Value>, String> {
    let job_started = Instant::now();
    let (core, cfg) = (run.core, run.cfg);
    let mut j = run.job.clone();
    let name = text(j.get("name"));
    let b = core.bases().ok_or("基準の場所を決められません")?;
    let settings_map = cfg.get("settings").and_then(Value::as_object).cloned().unwrap_or_default();
    let out_file = naming::resolve_output_filename(&j, None, run.now).map_err(|_| "出力ファイル名を決められません".to_string())?;
    j.insert("output_file".into(), json!(out_file));
    let fmt = export::validate_output_contract(&j).map_err(|e| match e {
        ExportErr::Fail(m) => m,
        ExportErr::Unsure => "出力形式を確認できません".into(),
    })?;
    let accdb_raw = naming::text_or(cfg.get("accdb_template"), r".\assets\empty.accdb");
    j.insert("_accdb_template".into(), json!(b.resolve_path(Some(&accdb_raw), None)));
    // 中間 CSV は UTF-8（BOM 付き）で書く。読み手の推測順は cp932 が先なので、何で書いたかを対象に持たせて渡す
    j.insert("_intermediate_encoding".into(), json!("utf-8-sig"));
    // 集計表のまま持ち込まれると見出しを 1 行読み飛ばして列が全部ずれる。入口で揃える
    j.insert("type".into(), json!("詳細データ"));
    // 使えないと分かっている取り決めで走り出さない（公開先にも控えにも触らない）
    let text_folder = naming::text_or(cfg.get("text_folder"), crate::config::TEXT_FOLDER_DEFAULT);
    let src = b.resolve_in(&text(j.get("text_path")), Some(&text_folder));
    let Some(layout) = layout_of(&j, cfg) else {
        return Err("読取マスタが選ばれていません。対象の設定で、どの読み方で切るかを選んでください".into());
    };
    let bad = masters::validate_layout(&layout).map_err(|_| "読取マスタを確かめられません".to_string())?;
    if !bad.is_empty() {
        return Err(format!("読取マスタ「{}」が使えません: {}", text(layout.get("name")), bad.join("／")));
    }
    if !std::fs::metadata(&src).map(|m| m.is_file()).unwrap_or(false) {
        return Err(b.missing_message("テキストファイル", &text(j.get("text_path")), Some(&text_folder)));
    }
    // 列の型は、読み方の側（読取マスタ）で決まり、書き出す側で使う。名前で対応づけて渡す（並び順で渡すと 1 本ずれる）
    let mut types = Map::new();
    for c in layout["columns"].as_array().map(Vec::as_slice).unwrap_or(&[]) {
        let t = match c.get("type") {
            Some(v) if pyish::truthy(v) => v.clone(),
            _ => json!("text"),
        };
        types.insert(text(c.get("name")), t);
    }
    j.insert("_column_types".into(), Value::Object(types));
    let out_dir = PathBuf::from(joinplan::output_folder(&b, &j, cfg));
    let target = out_dir.join(&out_file);
    let roots = Roots { local_root: paths::local_root(), local_backup: paths::local_root().join("backup") };
    let opts = finish::opts_of(&settings_map, run.timing.clone());
    publish::apply_pending(&target, run.backup, &roots, &opts, run.now, None, None, log)
        .map_err(|_| "保留ファイルを確認できません".to_string())?;
    let stamp = format!("{}_L{}", run.now.format("%Y%m%d_%H%M%S_%6f"), run.job_index);
    let local_export = run.work.join("export");
    std::fs::create_dir_all(&local_export).map_err(|e| e.to_string())?;
    let db = local_export.join(format!("{}_{stamp}{}", paths::py_stem(&out_file), paths::py_suffix(&out_file)));
    let intermediate = run.work.join(format!("text_{}_{stamp}.csv", run.job_index));
    let reject = settings_map.get("reject_zero_rows").is_some_and(pyish::truthy);
    log.push(format!(
        "PIPELINE job={name} engine=text source={src} layout={} common_intermediate=CSV format={fmt} target={}",
        text(layout.get("name")),
        target.display()
    ));
    board.update("読み取り", 35.0, &src, None, Some(0.0));
    let (rows, cols, stat) = write_intermediate(&src, &layout, &intermediate, reject, log)?;
    let result = finish_text(
        run,
        board,
        &j,
        FinishIn { fmt, settings_map: &settings_map, roots: &roots, opts: &opts },
        Paths { intermediate: &intermediate, db: &db, target: &target, backup: run.backup },
        (rows, cols),
        &stat,
        job_started,
        log,
    );
    for p in [&intermediate, &db] {
        let _ = std::fs::remove_file(p);
    }
    result
}

struct FinishIn<'a> {
    fmt: &'static str,
    settings_map: &'a Map<String, Value>,
    roots: &'a Roots,
    opts: &'a publish::Opts,
}

struct Paths<'a> {
    intermediate: &'a Path,
    db: &'a Path,
    target: &'a Path,
    backup: &'a Path,
}

/// 固定長・区切りのテキストを、変換に渡す中間 CSV（UTF-8 BOM 付き）へ書き出す（navi_text.write_intermediate_csv）。→ (件数, 列数, 読んだ数の内訳)
fn write_intermediate(
    src: &str,
    layout: &Value,
    dst: &Path,
    reject_zero: bool,
    log: &mut Vec<String>,
) -> Result<(i64, i64, Map<String, Value>), String> {
    let full = textread::read_all(src, layout).map_err(|e| match e {
        Ok(msg) => msg,
        Err(_) => "この読取マスタは Rust のワーカーでは読めません".to_string(),
    })?;
    if reject_zero && full.body.is_empty() {
        return Err("読み取り0件のため出力を中止しました".into());
    }
    if let Some(dir) = dst.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let mut out: Vec<u8> = vec![0xEF, 0xBB, 0xBF];
    export::csv_row(&full.headers, ',', &mut out);
    for row in &full.body {
        export::csv_row(row, ',', &mut out);
    }
    std::fs::write(dst, out).map_err(|e| e.to_string())?;
    let n = |k: &str| full.stat.get(k).and_then(Value::as_i64).unwrap_or(0);
    log.push(format!(
        "TEXT_READ file={src} mode={} encoding={} unit={} width={} 行={} 短い行={} 文字の途中で切れた={} 列={} 中間CSV={}",
        text(full.stat.get("mode")),
        text(full.stat.get("encoding")),
        text(full.stat.get("unit")),
        n("width"),
        n("rows"),
        n("short_rows"),
        n("broken_cells"),
        full.headers.len(),
        dst.display()
    ));
    Ok((full.body.len() as i64, full.headers.len() as i64, full.stat))
}

/// 仕上げ（finish_one_job）と、答え・実行の記録（local_outcome）。
#[allow(clippy::too_many_arguments)]
fn finish_text(
    run: &Run,
    board: &Board,
    j: &Map<String, Value>,
    fin_in: FinishIn,
    p: Paths,
    (rows, cols): (i64, i64),
    stat: &Map<String, Value>,
    job_started: Instant,
    log: &mut Vec<String>,
) -> Result<Map<String, Value>, String> {
    let name = text(j.get("name"));
    let fmt = fin_in.fmt;
    let target_s = p.target.to_string_lossy().to_string();
    let fin = finish::Finish {
        job: j,
        settings: fin_in.settings_map,
        layout: None,
        roots: fin_in.roots,
        opts: fin_in.opts,
        now: run.now,
        backup: p.backup,
        intermediate: p.intermediate,
        db: p.db,
        target: p.target,
        direct: false,
        expected_rows: rows,
        expected_cols: cols,
        line: &board.line,
        name: &name,
        started: job_started,
        gate: None,
        convert_gate: None,
        stamp_now: run.core.now().format("%Y-%m-%dT%H:%M:%S").to_string(),
        extras: None,
    };
    let (convert_at, publish_at): (Cell<Option<Instant>>, Cell<Option<Instant>>) = (Cell::new(None), Cell::new(None));
    let elapsed = || (job_started.elapsed().as_secs_f64() * 10.0).round() / 10.0;
    let done = finish::finish(
        &fin,
        &mut |stage, _total| match stage {
            Stage::ConvertStart | Stage::Convert => {
                if convert_at.get().is_none() {
                    convert_at.set(Some(Instant::now()));
                }
                board.update("変換", 70.0, "", None, Some(elapsed()));
            }
            Stage::Unchanged => board.update("変更なし", 95.0, "", None, Some(elapsed())),
            Stage::Publish => {
                publish_at.set(Some(Instant::now()));
                board.update("公開", 90.0, "", None, Some(elapsed()));
            }
            Stage::Extras => {}
        },
        log,
    )?;
    let total = done.total;
    let detail = if done.unchanged {
        format!("前回と同じ内容のため更新しませんでした / {total:.1}秒")
    } else {
        let hold = if done.published { String::new() } else { format!(" / 更新保留: {}", done.pending) };
        format!("{}件/{}列 / {total:.1}秒{hold}", done.rows, done.cols)
    };
    // 1 件ずつ流す処理の実績（serial_run_metrics）。Python が測る工程の秒数（変換・公開）は、ここの区切りで近似する
    let mut metrics = Map::new();
    metrics.insert("elapsed".into(), json!(round2(total)));
    metrics.insert("rows".into(), json!(done.rows));
    metrics.insert("cols".into(), json!(done.cols));
    metrics.insert("format".into(), json!(fmt));
    metrics.insert("engine".into(), json!("text"));
    if let (Some(c), Some(pb)) = (convert_at.get(), publish_at.get()) {
        metrics.insert("convert_seconds".into(), json!(round2(pb.duration_since(c).as_secs_f64())));
    }
    if let Some(pb) = publish_at.get() {
        metrics.insert("publish_seconds".into(), json!(round2(pb.elapsed().as_secs_f64())));
    }
    metrics.insert("lines".into(), json!(1));
    metrics.insert("published".into(), json!(done.published));
    metrics.insert("pending".into(), json!(done.pending));
    let n = |k: &str| stat.get(k).cloned().unwrap_or(json!(0));
    metrics.insert("text_rows".into(), n("rows"));
    metrics.insert("text_short_rows".into(), n("short_rows"));
    metrics.insert("text_broken_cells".into(), n("broken_cells"));
    if let Some(w) = run.waited.filter(|w| *w != 0.0) {
        metrics.insert("wait_seconds".into(), json!(w));
    }
    let out_file = text(j.get("output_file"));
    log.push(format!(
        "JOB_RESULT job={name} engine=text format={fmt} rows={} columns={} elapsed={total:.2}s target={target_s}",
        done.rows, done.cols
    ));
    let record =
        json!({"status": "ok", "detail": detail, "rows": done.rows, "cols": done.cols, "output_file": out_file, "metrics": metrics});
    let mut m = Map::new();
    m.insert("ok".into(), json!(true));
    m.insert("job".into(), json!(name));
    m.insert("result".into(), json!(format!("{name}: {detail}")));
    m.insert("detail".into(), json!(detail));
    m.insert("elapsed".into(), json!(total));
    m.insert(
        "job_result".into(),
        json!({"job": name, "job_id": text(j.get("id")), "status": "ok", "detail": detail, "rows": done.rows, "cols": done.cols,
               "elapsed": (total * 10.0).round() / 10.0, "target": target_s, "published": done.published, "pending": done.pending,
               "unchanged": done.unchanged}),
    );
    m.insert("record".into(), record);
    Ok(m)
}
