//! 手元のファイルから作る対象 1 件の実行（lib/navi_textrun.py の process_local_job・run_local_in_worker。ワーカーの `local`）。
//!
//! 受け持つのは、**固定長・区切りのテキスト（source=text）・複数ファイルの結合（join）・クエリ（mquery）・フォルダーの一覧（folder）**。
//! 同時出力（主の形式を公開したあと、同じ中間データから残りの形式も作る）は、2.186.0 から Rust が仕上げ（`finish`）の中でする（後処理は 2.170.0 から）。ACCESS は DATARELAY_ACCDB=python の PC だけ Python のワーカー。
//! 結合は、EXCEL・ACCESS の材料と「どちらも全部残す」（Python の SQLite の版で決まる）、クエリは Rust の M が読めない式が Python のワーカー。
//! 流れ: 入口の確認（出力名・形式・読取マスタ／結合マスタ／クエリ・ファイル） → 保留の適用 → 全件を読んで中間 CSV（UTF-8 BOM 付き）へ →
//! 仕上げ（変換・公開・指紋。finish::finish）。中間 CSV の作り方だけが入力の種類で違い、仕上げは 1 本（別に書くと片方にしか直しが入らない）。
//! 材料の待ち合わせと実行の記録は親が受け持つ。記録は答えの `record` に入れて返し、親がそのまま実行の記録へ渡す（Python と同じ約束）。
//! 既定は Rust のワーカー（2.176.0〜。実機チェックで Python と同じと確かめた）。環境変数 DATARELAY_LOCAL_WORKER=python を申し出た PC だけ Python のワーカー（逃げ道）。
use crate::export::{self, ExportErr};
use crate::finish::{self, Stage};
use crate::jobrun::Board;
use crate::publish::{self, Roots};
use crate::routes::Core;
use crate::{folderlist, joinplan, joinrun, masters, naming, paths, pyish, queryrun, settings, textread};
use serde_json::{json, Map, Value};
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// Rust のワーカーで手元の対象を流すか。既定は Rust（2.176.0〜）。環境変数 DATARELAY_LOCAL_WORKER=python の PC だけ Python（逃げ道）。
pub fn enabled() -> bool {
    crate::worker::rust_chosen("DATARELAY_LOCAL_WORKER")
}

fn text(v: Option<&Value>) -> String {
    pyish::text_or_empty(v)
}

fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

/// 入力の種類。
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Text,
    Join,
    Query,
    Folder,
}

impl Kind {
    /// 手元の対象の種類（Navigator から取る対象は None）。
    fn of(job: &Map<String, Value>) -> Option<Kind> {
        match settings::job_source(&text(job.get("source"))) {
            "text" => Some(Kind::Text),
            "join" => Some(Kind::Join),
            "mquery" => Some(Kind::Query),
            "folder" => Some(Kind::Folder),
            _ => None,
        }
    }

    /// 実行の記録・ログに残す、作り方の名前（Python の normalize_job_source と同じ）。
    fn engine(self) -> &'static str {
        match self {
            Kind::Text => "text",
            Kind::Join => "join",
            Kind::Query => "mquery",
            Kind::Folder => "folder",
        }
    }
}

/// この対象を、Rust のワーカーで取れるか。取れなければ理由（親は Python のワーカーへ回す）。
pub fn route(core: &Core, cfg: &Map<String, Value>, job: &Map<String, Value>) -> Result<(), String> {
    let Some(kind) = Kind::of(job) else {
        return Err("Navigator から取る対象は、手元のワーカーでは取れません".into());
    };
    let fmt = naming::normalize_output_format(job.get("output_format"), job.get("output_file"));
    if fmt == "accdb" && !crate::accdb::rust_enabled() {
        return Err("ACCESS は Access（COM）を起動するので、Python のワーカー".into());
    }
    crate::postrun::route(job, cfg).map_err(String::from)?;
    // 同時出力: 主の形式の公開のあと、同じ中間データから残りの形式も作る（finish）。形式を決められないものと、ACCESS を含むもの（Rust が Access を起こさない PC）は Python
    match naming::job_extra_formats(job) {
        None => return Err("同時出力の形式を決められない対象は、Python のワーカー".into()),
        Some(e) if e.contains(&"accdb") && !crate::accdb::rust_enabled() => {
            return Err("ACCESS は Access（COM）を起動するので、Python のワーカー".into());
        }
        Some(_) => {}
    }
    match kind {
        Kind::Text => {
            // 読取マスタの区切りが正規表現のときは、Python の re でしか確かめられない
            if let Some(l) = find(cfg, "text_layouts", job.get("layout_id")) {
                if masters::validate_layout(&l).is_err() {
                    return Err("正規表現の区切りの読取マスタは、Python のワーカー".into());
                }
            }
            Ok(())
        }
        // 選ばれていない・消えている取り決めは、実行の中で Python と同じ文で断る（ここで Python へ回さない）
        Kind::Join => match find(cfg, "join_recipes", job.get("recipe_id")) {
            Some(r) => {
                let b = core.bases().ok_or("基準の場所を決められません")?;
                joinrun::route(&b, cfg, &r)
            }
            None => Ok(()),
        },
        Kind::Query => match find(cfg, "m_queries", job.get("query_id")) {
            Some(q) => queryrun::route(&q),
            None => Ok(()),
        },
        Kind::Folder => Ok(()),
    }
}

/// 設定のマスタ（key の配列）から、id で選んだ 1 件（find_text_layout・find_join_recipe・find_m_query）。
fn find(cfg: &Map<String, Value>, key: &str, id: Option<&Value>) -> Option<Value> {
    let id = pyish::strip(&text(id)).to_string();
    if id.is_empty() {
        return None;
    }
    cfg.get(key)?.as_array()?.iter().find(|l| l["id"].as_str() == Some(id.as_str())).cloned()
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
            let kind = Kind::of(run.job).map_or("text", Kind::engine);
            log.push(format!("LOCAL_JOB_FAILED job={} kind={kind} error={e}", text(run.job.get("name"))));
            failure(run.job, &e)
        }
    }
}

/// 入口の確認で決まる、入力の種類ごとの取り決め。
enum Source {
    Text { src: String, layout: Value },
    Join { recipe: Value },
    Query { query: Value },
    Folder { root: String, spec: Map<String, Value> },
}

/// 入口の確認（種類ごと）。使えないと分かっている取り決めは、Python と同じ文で断る（公開先にも控えにも触らない）。
fn check_source(kind: Kind, j: &mut Map<String, Value>, cfg: &Map<String, Value>, b: &paths::Bases) -> Result<Source, String> {
    match kind {
        Kind::Folder => {
            let spec = folderlist::normalize(j.get("folder"));
            let path = text(spec.get("path"));
            if path.is_empty() {
                return Err("一覧にするフォルダーが決まっていません。対象の設定で、フォルダーを選んでください".into());
            }
            let root = b.resolve_path(Some(&path), None);
            if !Path::new(&root).is_dir() {
                return Err(b.missing_message("フォルダー", &path, None));
            }
            j.insert("_column_types".into(), folderlist::column_types());
            Ok(Source::Folder { root, spec })
        }
        Kind::Query => {
            let Some(query) = find(cfg, "m_queries", j.get("query_id")) else {
                return Err("クエリが選ばれていません（または削除されています）。対象の設定で、どのクエリで作るかを選んでください".into());
            };
            let (bad, _) = crate::mqueries::validate(&query).map_err(|_| "この式は Rust のワーカーでは評価できません".to_string())?;
            if !bad.is_empty() {
                return Err(format!("クエリ「{}」が使えません: {}", text(query.get("name")), bad.join("／")));
            }
            Ok(Source::Query { query })
        }
        Kind::Join => {
            let Some(recipe) = find(cfg, "join_recipes", j.get("recipe_id")) else {
                return Err("結合マスタが選ばれていません。対象の設定で、どの繋ぎ方で作るかを選んでください".into());
            };
            let bad = masters::validate_recipe(&recipe).map_err(|_| "この結合は Rust のワーカーでは読めません".to_string())?;
            if !bad.is_empty() {
                return Err(format!("結合マスタ「{}」が使えません: {}", text(recipe.get("name")), bad.join("／")));
            }
            Ok(Source::Join { recipe })
        }
        Kind::Text => {
            let text_folder = naming::text_or(cfg.get("text_folder"), crate::config::TEXT_FOLDER_DEFAULT);
            let src = b.resolve_in(&text(j.get("text_path")), Some(&text_folder));
            let Some(layout) = find(cfg, "text_layouts", j.get("layout_id")) else {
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
            Ok(Source::Text { src, layout })
        }
    }
}

fn inner(run: &Run, board: &Board, log: &mut Vec<String>) -> Result<Map<String, Value>, String> {
    let job_started = Instant::now();
    let (core, cfg) = (run.core, run.cfg);
    let mut j = run.job.clone();
    let name = text(j.get("name"));
    let kind = Kind::of(&j).ok_or("Navigator から取る対象は、手元のワーカーでは取れません")?;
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
    let source = check_source(kind, &mut j, cfg, &b)?;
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
    let intermediate = run.work.join(format!("{}_{}_{stamp}.csv", kind.engine(), run.job_index));
    let reject = settings_map.get("reject_zero_rows").is_some_and(pyish::truthy);
    let extra_formats: Vec<&'static str> = naming::job_extra_formats(&j).ok_or("同時出力の形式を決められません")?;
    // 中間 CSV を作る（入力の種類で違うのはここだけ）
    let (rows, cols, stat) = match &source {
        Source::Text { src, layout } => {
            log.push(format!(
                "PIPELINE job={name} engine=text source={src} layout={} common_intermediate=CSV format={fmt} target={}",
                text(layout.get("name")),
                target.display()
            ));
            board.update("読み取り", 35.0, src, None, Some(0.0));
            write_intermediate(src, layout, &intermediate, reject, log)?
        }
        Source::Join { recipe } => {
            let files: Vec<String> = recipe["sources"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|x| format!("{}:{}", text(x.get("alias")), paths::py_name(&text(x.get("path")))))
                .collect();
            log.push(format!(
                "PIPELINE job={name} engine=join recipe={} ファイル=[{}] common_intermediate=CSV format={fmt} target={}",
                text(recipe.get("name")),
                files.iter().map(|f| pyish::repr_str(f)).collect::<Vec<_>>().join(", "),
                target.display()
            ));
            board.update("読み取り", 35.0, &files.join("・"), None, Some(0.0));
            let (rows, cols, st) = joinrun::write_intermediate(&b, cfg, recipe, reject, &intermediate, log)?;
            (rows, cols, st.as_object().cloned().unwrap_or_default())
        }
        Source::Query { query } => {
            let shown = {
                let o = text(j.get("query_out"));
                let o = pyish::strip(&o).to_string();
                if !o.is_empty() {
                    o
                } else if !text(query.get("output")).is_empty() {
                    text(query.get("output"))
                } else {
                    "(既定)".to_string()
                }
            };
            log.push(format!(
                "PIPELINE job={name} engine=mquery query={} output={shown} common_intermediate=CSV format={fmt} target={}",
                text(query.get("name")),
                target.display()
            ));
            board.update("読み取り", 35.0, &text(query.get("name")), None, Some(0.0));
            let (rows, cols, st) = queryrun::write_intermediate(&b, query, &j, reject, &intermediate, log)?;
            // 列の型は、式の中で決めた型と、決めていない列は中身から（write_table_csv の types）
            if let Some(t) = st.get("types") {
                j.insert("_column_types".into(), t.clone());
            }
            (rows, cols, st)
        }
        Source::Folder { root, spec } => {
            log.push(format!(
                "PIPELINE job={name} engine=folder folder={root} 取り決め={} common_intermediate=CSV format={fmt} target={}",
                Value::Object(spec.clone()),
                target.display()
            ));
            board.update("読み取り", 35.0, root, None, Some(0.0));
            let mut tell = |n: usize| {
                let secs = (job_started.elapsed().as_secs_f64() * 10.0).round() / 10.0;
                board.update("読み取り", 35.0, &format!("{n}件を見つけました"), None, Some(secs));
            };
            folderlist::write_intermediate(root, spec, &intermediate, reject, &mut tell, log)?
        }
    };
    let result = finish_local(
        run,
        board,
        &j,
        kind,
        FinishIn { fmt, settings_map: &settings_map, roots: &roots, opts: &opts, extras: &extra_formats, stamp: &stamp },
        Paths { intermediate: &intermediate, db: &db, target: &target, backup: run.backup, export: &local_export },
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
    /// 同時に出す形式（主と重ならない物。無ければ空）
    extras: &'a [&'static str],
    /// 作業ファイルの名前に入れる刻み
    stamp: &'a str,
}

struct Paths<'a> {
    intermediate: &'a Path,
    db: &'a Path,
    target: &'a Path,
    backup: &'a Path,
    /// 変換の作業場所（同時出力の作業ファイルもここ）
    export: &'a Path,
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

/// 仕上げ（finish_one_job）と、答え・実行の記録（local_outcome）。入力の種類ごとの内訳（stat）は、詳細と実績に足す。
#[allow(clippy::too_many_arguments)]
fn finish_local(
    run: &Run,
    board: &Board,
    j: &Map<String, Value>,
    kind: Kind,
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
        extras: if fin_in.extras.is_empty() {
            None
        } else {
            Some(finish::Extras { formats: fin_in.extras, work_dir: p.export, stamp: fin_in.stamp })
        },
        post: Some(crate::postrun::Ctx { core: run.core, cfg: run.cfg }),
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
            Stage::Post => board.update("後処理", 60.0, "", None, Some(elapsed())),
            Stage::Extras => {
                board.update("同時出力", 95.0, &format!("あと{}形式を同じデータから作成中", fin_in.extras.len()), None, Some(elapsed()))
            }
        },
        log,
    )?;
    let total = done.total;
    let detail = if done.unchanged {
        format!("前回と同じ内容のため更新しませんでした / {total:.1}秒")
    } else {
        let hold = if done.published { String::new() } else { format!(" / 更新保留: {}", done.pending) };
        let mut d = format!("{}件/{}列 / {total:.1}秒{hold}", done.rows, done.cols);
        d.push_str(&finish::extra_format_note(&done.extra_results));
        d.push_str(&crate::postrun::note(done.post.as_ref()));
        if kind == Kind::Folder {
            d.push_str(&format!(" / {}", text(stat.get("summary"))));
        }
        // クエリ: 誤りのセルは空で出す。どの列のどんな誤りかを 2 つまで添える
        let errors = stat.get("error_cells").and_then(Value::as_i64).unwrap_or(0);
        if kind == Kind::Query && errors != 0 {
            let samples: Vec<String> = stat
                .get("error_samples")
                .and_then(Value::as_object)
                .map(|m| m.iter().take(2).map(|(k, v)| format!("{k}: {}", pyish::py_str(v))).collect())
                .unwrap_or_default();
            d.push_str(&format!(" / 誤りのセル {errors}か所を空で出しました（{}）", samples.join("、")));
        }
        d
    };
    // 1 件ずつ流す処理の実績（serial_run_metrics）。Python が測る工程の秒数（変換・公開）は、ここの区切りで近似する
    let mut metrics = Map::new();
    metrics.insert("elapsed".into(), json!(round2(total)));
    metrics.insert("rows".into(), json!(done.rows));
    metrics.insert("cols".into(), json!(done.cols));
    metrics.insert("format".into(), json!(fmt));
    metrics.insert("engine".into(), json!(kind.engine()));
    if let (Some(c), Some(pb)) = (convert_at.get(), publish_at.get()) {
        metrics.insert("convert_seconds".into(), json!(round2(pb.duration_since(c).as_secs_f64())));
    }
    if let Some(pb) = publish_at.get() {
        metrics.insert("publish_seconds".into(), json!(round2(pb.elapsed().as_secs_f64())));
    }
    metrics.insert("lines".into(), json!(1));
    metrics.insert("published".into(), json!(done.published));
    metrics.insert("pending".into(), json!(done.pending));
    if let Some(p) = done.post.as_ref() {
        for (k, from) in [("post", "summary"), ("post_rows_in", "rows_in"), ("post_error_cells", "error_cells")] {
            metrics.insert(k.into(), p.get(from).cloned().unwrap_or(Value::Null));
        }
    }
    // 内訳は入力の種類で違う。無いものを 0 として残すと、後から読むとき嘘になる
    let n = |k: &str| stat.get(k).cloned().unwrap_or(json!(0));
    match kind {
        Kind::Text => {
            metrics.insert("text_rows".into(), n("rows"));
            metrics.insert("text_short_rows".into(), n("short_rows"));
            metrics.insert("text_broken_cells".into(), n("broken_cells"));
        }
        Kind::Query => {
            metrics.insert("m_query".into(), n("query"));
            metrics.insert("m_output".into(), n("output"));
            metrics.insert("m_error_cells".into(), n("error_cells"));
            metrics.insert("m_elapsed".into(), n("elapsed"));
        }
        Kind::Folder => {
            for k in ["folders", "files", "unread", "hidden"] {
                metrics.insert(format!("folder_{k}"), n(k));
            }
        }
        Kind::Join => {
            metrics.insert("join_sources".into(), json!(stat.get("sources").and_then(Value::as_array).map_or(0, Vec::len)));
            let matched: Vec<Value> = stat
                .get("joins")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .map(|x| x.get("both").cloned().unwrap_or(Value::Null))
                .collect();
            metrics.insert("join_matched".into(), json!(matched));
        }
    }
    if let Some(w) = run.waited.filter(|w| *w != 0.0) {
        metrics.insert("wait_seconds".into(), json!(w));
    }
    let out_file = text(j.get("output_file"));
    log.push(format!(
        "JOB_RESULT job={name} engine={} format={fmt} rows={} columns={} elapsed={total:.2}s target={target_s}",
        kind.engine(),
        done.rows,
        done.cols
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
