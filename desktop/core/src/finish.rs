//! 取り出した中間データを、変換 → 公開 → 指紋の記録 → 同時出力 まで仕上げる（app.py の _finish_core と publish_extra_formats）。
//!
//! 直列の 1 本（jobrun）も、値ごとのファイル（まとめて 1 回の取り方）も、ここを通る。
//! 方式によって違うのは進み具合の見せ方だけなので、そこは `say` に預ける（Python の report と同じ）。
//! `gate` は公開へ渡す共有の鍵（値ごとに同時に作るとき、共有を触るところだけを 1 本ずつにする）。
use crate::export::{self, ExportErr};
use crate::extract;
use crate::gates::Hold;
use crate::naming;
use crate::paths;
use crate::publish::{self, Opts, Published, Roots};
use crate::pyish;
use crate::rnelayout::Layout;
use serde_json::{json, Map, Value};
use std::path::Path;
use std::time::Instant;

/// 仕上げの段（Python の report の段階名に当たる）。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stage {
    /// 後処理を当てる直前（後処理がある対象だけ）
    Post,
    /// 変換に入る直前
    ConvertStart,
    /// 前回と同じ内容だったので、変換も公開もしない
    Unchanged,
    /// 変換の直前
    Convert,
    /// 公開の直前
    Publish,
    /// 同時出力の直前
    Extras,
}

/// 同時出力（主の形式を公開したあと、同じ中間データから残りの形式も作って公開する）。
pub struct Extras<'a> {
    /// 主と重ならない形式（job_extra_formats）
    pub formats: &'a [&'static str],
    /// 変換の作業場所（作業ファイルは `<名前>_<stamp><拡張子>`）
    pub work_dir: &'a Path,
    pub stamp: &'a str,
}

/// 仕上げに渡すもの。
pub struct Finish<'a> {
    pub job: &'a Map<String, Value>,
    pub settings: &'a Map<String, Value>,
    pub layout: Option<&'a Layout>,
    pub roots: &'a Roots,
    pub opts: &'a Opts,
    pub now: chrono::NaiveDateTime,
    pub backup: &'a Path,
    pub intermediate: &'a Path,
    pub db: &'a Path,
    pub target: &'a Path,
    /// API が出力の XLSX をそのまま書いた（中間 CSV を経ない）
    pub direct: bool,
    pub expected_rows: i64,
    pub expected_cols: i64,
    pub line: &'a str,
    pub name: &'a str,
    pub started: Instant,
    /// 公開へ渡す共有の鍵
    pub gate: Option<&'a dyn Hold>,
    /// 中間データの解析と変換をその鍵の中で行う（値ごとのファイルを同時に作るとき、変換だけ 1 本ずつにする）
    pub convert_gate: Option<&'a dyn Hold>,
    /// 進めた日時（指紋の記録に使う）
    pub stamp_now: String,
    /// 同時出力（無ければ None）。あるときは「前回と同じなら更新しない」で止めない（Python と同じ）
    pub extras: Option<Extras<'a>>,
    /// 後処理を当てるのに要る物（設定とコア）。対象に後処理があるのに無ければ、後処理を当てられないので止める
    pub post: Option<crate::postrun::Ctx<'a>>,
}

/// 仕上げの結果。
pub struct Done {
    pub unchanged: bool,
    pub rows: i64,
    pub cols: i64,
    pub published: bool,
    pub pending: String,
    pub reason: String,
    pub waited: Value,
    pub attempts: Value,
    pub advice: Vec<String>,
    pub total: f64,
    pub digest: String,
    /// 書き出した見出し（中間 CSV から書いたときだけ。直接 XLSX は None）
    pub headers: Option<Vec<String>>,
    /// 同時出力の結果（形式ごと。Python の extra_results）
    pub extra_results: Vec<Value>,
    /// 後処理の記録（当てなければ None。Python の fin['post']）
    pub post: Option<Map<String, Value>>,
}

pub fn fail_text(e: ExportErr) -> String {
    match e {
        ExportErr::Fail(m) => m,
        ExportErr::Unsure => "書き出せません".into(),
    }
}

/// 仕上げの入口（finish_one_job）。後処理があれば、取り出した表に当ててから `finish_core`（変換 → 公開）へ渡す。
/// どの入力（RNE・テキスト・結合・クエリ）も、値ごとに分けた 1 ファイルも、ここを通る。だから後処理はここ 1 か所で当てる。
/// 後処理の中間 CSV は、仕上げたら消す。失敗は理由の文字（Python の例外の文）。
pub fn finish(f: &Finish, say: &mut dyn FnMut(Stage, f64), log: &mut Vec<String>) -> Result<Done, String> {
    if !crate::postrun::active(f.job) {
        return finish_core(f, say, log);
    }
    // 直接 XLSX（API が出力のファイルをそのまま書く近道）では表を手元で読まないので、後処理を当てられない。呼ぶ側で止めてある
    if f.direct {
        return Err("後処理のある対象を、直接XLSXで書き出そうとしました（中間CSVを経る道で作ってください）".into());
    }
    let ctx = f.post.ok_or("後処理を当てる準備ができていません")?;
    say(Stage::Post, 0.0);
    let shape = extract::header_shape(f.job.get("type"), f.layout);
    let reject = f.settings.get("reject_zero_rows").is_some_and(pyish::truthy);
    let applied = crate::postrun::post_process(ctx, f.job, &shape, f.intermediate, f.expected_rows, f.expected_cols, reject, f.line, log)?;
    let f2 = Finish {
        job: &applied.job,
        settings: f.settings,
        layout: None,
        roots: f.roots,
        opts: f.opts,
        now: f.now,
        backup: f.backup,
        intermediate: &applied.csv,
        db: f.db,
        target: f.target,
        direct: false,
        expected_rows: applied.rows,
        expected_cols: applied.cols,
        line: f.line,
        name: f.name,
        started: f.started,
        gate: f.gate,
        convert_gate: f.convert_gate,
        stamp_now: f.stamp_now.clone(),
        extras: f.extras.as_ref().map(|x| Extras { formats: x.formats, work_dir: x.work_dir, stamp: x.stamp }),
        post: None,
    };
    let done = finish_core(&f2, say, log);
    let _ = std::fs::remove_file(&applied.csv);
    done.map(|mut d| {
        d.post = Some(applied.stat);
        d
    })
}

/// 変換 → 公開（_finish_core）。失敗は理由の文字（Python の例外の文）。
fn finish_core(f: &Finish, say: &mut dyn FnMut(Stage, f64), log: &mut Vec<String>) -> Result<Done, String> {
    say(Stage::ConvertStart, 0.0);
    let digest = if pyish::truthy(f.job.get("skip_if_unchanged").unwrap_or(&Value::Null)) {
        publish::intermediate_fingerprint(f.intermediate)
    } else {
        String::new()
    };
    let has_extras = f.extras.as_ref().is_some_and(|x| !x.formats.is_empty());
    if !digest.is_empty() && !has_extras && publish::unchanged_since_last(f.roots, f.target, &digest) {
        let total = f.started.elapsed().as_secs_f64();
        log.push(format!("PUBLISH_SKIPPED_UNCHANGED line={} job={} target={} elapsed={total:.2}s", f.line, f.name, f.target.display()));
        say(Stage::Unchanged, total);
        return Ok(Done {
            unchanged: true,
            rows: f.expected_rows,
            cols: f.expected_cols,
            published: true,
            pending: String::new(),
            reason: String::new(),
            waited: Value::Null,
            attempts: Value::Null,
            advice: Vec::new(),
            total,
            digest,
            headers: None,
            extra_results: Vec::new(),
            post: None,
        });
    }
    let reject = f.settings.get("reject_zero_rows").is_some_and(pyish::truthy);
    let _turn = f.convert_gate.map(|g| g.hold());
    say(Stage::Convert, 0.0);
    let (nr, nc);
    let mut headers: Option<Vec<String>> = None;
    // 同時出力があるとき、解析した中間データは全形式で使い回す（読み直さない）
    let mut shared: Option<extract::Extract> = None;
    if f.direct {
        nr = f.expected_rows;
        nc = f.expected_cols;
    } else {
        let shape = extract::header_shape(f.job.get("type"), f.layout);
        let enc = pyish::text_or_empty(f.job.get("_intermediate_encoding"));
        let ex =
            extract::read_extract(f.intermediate, &shape, &enc, reject, Some(f.expected_rows), Some(f.expected_cols)).map_err(fail_text)?;
        let (r, c) = export::export_data(f.db, f.job, &ex.headers, &ex.body, f.now).map_err(fail_text)?;
        nr = r as i64;
        nc = c as i64;
        headers = Some(ex.headers.clone());
        if has_extras {
            shared = Some(ex);
        }
    }
    drop(_turn);
    say(Stage::Publish, 0.0);
    let pubd = publish::publish(f.db, f.target, f.backup, f.roots, f.opts, false, f.now, f.gate, log).map_err(|e| match e {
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
        publish::remember_published(f.roots, f.target, &digest, nr, nc, &f.stamp_now);
    }
    // 同時出力: 主の形式を公開したあと、同じ中間データから残りの形式も作って公開する（取り直しはしない）
    let mut extra_results: Vec<Value> = Vec::new();
    if let (Some(x), Some(ex)) = (f.extras.as_ref(), shared.as_ref()) {
        say(Stage::Extras, 0.0);
        extra_results = publish_extras(f, x, ex, log);
    }
    let total = f.started.elapsed().as_secs_f64();
    Ok(Done {
        unchanged: false,
        rows: nr,
        cols: nc,
        published,
        pending,
        reason,
        waited,
        attempts,
        advice,
        total,
        digest,
        headers,
        extra_results,
        post: None,
    })
}

/// 同時出力（publish_extra_formats）。1 つ転んでも残りは続ける（主の出力まで落とすと本末転倒になるため）。
fn publish_extras(f: &Finish, x: &Extras, ex: &extract::Extract, log: &mut Vec<String>) -> Vec<Value> {
    let out_dir = f.target.parent().unwrap_or(Path::new("."));
    let mut made = Vec::new();
    for fmt in x.formats {
        let started = Instant::now();
        let name = naming::canonical_output_file(f.job.get("output_file"), fmt);
        let target = out_dir.join(&name);
        let work = x.work_dir.join(format!("{}_{}{}", paths::py_stem(&name), x.stamp, paths::py_suffix(&name)));
        let mut row = Map::new();
        for (k, v) in [
            ("format", json!(fmt)),
            ("file", json!(name)),
            ("target", json!(target.to_string_lossy())),
            ("ok", json!(false)),
            ("published", json!(false)),
            ("error", json!("")),
        ] {
            row.insert(k.into(), v);
        }
        let one = (|| -> Result<(Published, usize, usize), String> {
            let mut sub = f.job.clone();
            sub.insert("output_format".into(), json!(fmt));
            sub.insert("output_file".into(), json!(name));
            publish::apply_pending(&target, f.backup, f.roots, f.opts, f.now, f.gate, None, log).map_err(publish_text)?;
            let (r, c) = export::export_data(&work, &sub, &ex.headers, &ex.body, f.now).map_err(fail_text)?;
            let pubd = publish::publish(&work, &target, f.backup, f.roots, f.opts, false, f.now, f.gate, log).map_err(publish_text)?;
            Ok((pubd, r, c))
        })();
        match one {
            Ok((pubd, r, c)) => {
                let (published, pending) = match pubd {
                    Published::Done { .. } => (true, String::new()),
                    Published::Pending { pending, .. } => (false, pending),
                };
                let elapsed = started.elapsed().as_secs_f64();
                for (k, v) in [
                    ("ok", json!(true)),
                    ("published", json!(published)),
                    ("pending", json!(pending)),
                    ("rows", json!(r)),
                    ("columns", json!(c)),
                    ("elapsed", json!((elapsed * 100.0).round() / 100.0)),
                ] {
                    row.insert(k.into(), v);
                }
                log.push(format!(
                    "EXTRA_FORMAT_PUBLISHED line={} job={} format={fmt} rows={r} columns={c} elapsed={elapsed:.2}s target={} published={}",
                    f.line,
                    f.name,
                    target.display(),
                    py_bool(published)
                ));
            }
            Err(e) => {
                log.push(format!(
                    "EXTRA_FORMAT_FAILED line={} job={} format={fmt} error={e}（主の出力は公開済みのため実行は続けます）",
                    f.line, f.name
                ));
                row.insert("error".into(), json!(e));
            }
        }
        let _ = std::fs::remove_file(&work);
        made.push(Value::Object(row));
    }
    made
}

fn py_bool(b: bool) -> &'static str {
    if b {
        "True"
    } else {
        "False"
    }
}

fn publish_text(e: publish::PublishErr) -> String {
    match e {
        publish::PublishErr::Permission(m) | publish::PublishErr::Io(m) => m,
        publish::PublishErr::Unsure => "公開できません".into(),
    }
}

/// 形式の名前（画面と結果の 1 行に出す言い方。navi_output.OUTPUT_FORMAT_LABEL）。
fn format_label(fmt: &str) -> &str {
    match fmt {
        "sqlite3" => "SQLite3",
        "txt" => "TXT",
        "csv" => "CSV",
        "xlsx" => "EXCEL",
        "accdb" => "ACCESS",
        other => other,
    }
}

/// 結果の 1 行に足す、同時出力のまとめ（extra_format_note）。
pub fn extra_format_note(extras: &[Value]) -> String {
    if extras.is_empty() {
        return String::new();
    }
    let truthy = |x: &Value, k: &str| x.get(k).is_some_and(pyish::truthy);
    let label = |x: &Value| format_label(&pyish::text_or_empty(x.get("format"))).to_string();
    let done: Vec<&Value> = extras.iter().filter(|x| truthy(x, "ok")).collect();
    let bad: Vec<&Value> = extras.iter().filter(|x| !truthy(x, "ok")).collect();
    let mut text = String::new();
    if !done.is_empty() {
        let names: Vec<String> = done.iter().map(|x| label(x)).collect();
        text = format!(" / 同時出力 {}/{}形式（{}）", done.len(), extras.len(), names.join("・"));
    }
    if !bad.is_empty() {
        let names: Vec<String> = bad.iter().map(|x| label(x)).collect();
        text.push_str(&format!(" / 失敗 {}", names.join("・")));
    }
    // 公開先が使用中で差し替えられなかったものは、作るところまでは成功している（ok=true）
    let held: Vec<String> = done.iter().filter(|x| x.get("published") == Some(&Value::Bool(false))).map(|x| label(x)).collect();
    if !held.is_empty() {
        text.push_str(&format!(" / 更新保留 {}", held.join("・")));
    }
    text
}

/// 設定（settings）から公開の設定を作る（バックアップの世代・日数・方式）。
pub fn opts_of(settings: &Map<String, Value>, timing: publish::Timing) -> Opts {
    let int = |k: &str, d: i64| settings.get(k).and_then(Value::as_i64).unwrap_or(d);
    let mut opts = Opts::new(int("backup_generations", 3));
    opts.backup_enabled = settings.get("backup_enabled").is_none_or(pyish::truthy);
    opts.retention_days = int("backup_retention_days", 30);
    opts.backup_mode = pyish::text_or_empty(settings.get("backup_mode"));
    if opts.backup_mode.is_empty() {
        opts.backup_mode = "generations".into();
    }
    opts.timing = timing;
    opts
}
