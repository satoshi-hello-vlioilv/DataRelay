//! 取り出した中間データを、変換 → 公開 → 指紋の記録 まで仕上げる（app.py の _finish_core の同時出力を除いた部分）。
//!
//! 直列の 1 本（jobrun）も、値ごとのファイル（まとめて 1 回の取り方）も、ここを通る。
//! 方式によって違うのは進み具合の見せ方だけなので、そこは `say` に預ける（Python の report と同じ）。
//! `gate` は公開へ渡す共有の鍵（値ごとに同時に作るとき、共有を触るところだけを 1 本ずつにする）。
use crate::export::{self, ExportErr};
use crate::extract;
use crate::gates::Hold;
use crate::publish::{self, Opts, Published, Roots};
use crate::pyish;
use crate::rnelayout::Layout;
use serde_json::{json, Map, Value};
use std::path::Path;
use std::time::Instant;

/// 仕上げの段（Python の report の段階名に当たる）。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stage {
    /// 変換に入る直前
    ConvertStart,
    /// 前回と同じ内容だったので、変換も公開もしない
    Unchanged,
    /// 変換の直前
    Convert,
    /// 公開の直前
    Publish,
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
}

pub fn fail_text(e: ExportErr) -> String {
    match e {
        ExportErr::Fail(m) => m,
        ExportErr::Unsure => "書き出せません".into(),
    }
}

/// 変換 → 公開。失敗は理由の文字（Python の例外の文）。
pub fn finish(f: &Finish, say: &mut dyn FnMut(Stage, f64), log: &mut Vec<String>) -> Result<Done, String> {
    say(Stage::ConvertStart, 0.0);
    let digest = if pyish::truthy(f.job.get("skip_if_unchanged").unwrap_or(&Value::Null)) {
        publish::intermediate_fingerprint(f.intermediate)
    } else {
        String::new()
    };
    if !digest.is_empty() && publish::unchanged_since_last(f.roots, f.target, &digest) {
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
        });
    }
    let reject = f.settings.get("reject_zero_rows").is_some_and(pyish::truthy);
    let _turn = f.convert_gate.map(|g| g.hold());
    say(Stage::Convert, 0.0);
    let (nr, nc);
    let mut headers: Option<Vec<String>> = None;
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
        headers = Some(ex.headers);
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
    let total = f.started.elapsed().as_secs_f64();
    Ok(Done { unchanged: false, rows: nr, cols: nc, published, pending, reason, waited, attempts, advice, total, digest, headers })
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
