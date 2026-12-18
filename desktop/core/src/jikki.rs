//! 実機チェック（`DataRelay.exe --jikki-check`）。Python を使わず、Rust のワーカーだけで、同梱の確認用の対象を流して「合格」か「問題あり」を日本語で出す。
//!
//! 確認すること（どれか 1 つでも通らなければ「問題あり」）:
//!   1. テキスト変換 → CSV ・ Parquet ・ SQLite3（DLL を使わない対象を、本物のワーカーで流す。出力のファイルを開き直して、行の数まで確かめる）
//!   2. Navigator の DLL を読む（診断のワーカー。DLL を読み込む所は本物の対象と同じ道なので、「64bit 版を読めない」のような失敗がここで出る）
//!   3. 記録（app.log）に失敗の行（PARALLEL_JOB_ERROR・SETTINGS_SCHEMA_FAILED・database is locked・[ERROR]）が、この確認の間に出ていないか
//!
//! 加えて、直近 24 時間の記録に失敗の行が残っていれば、「注意」として出す（確認そのものは通っているので、問題ありにはしない。見落とさないための知らせ）。
//!
//! 以前の実機チェック（2.162.0〜2.202.0）は、登録した対象を Python と Rust で流して出力を比べる物だった。ジョブが失敗しても「問題無し」と出し、
//! 64bit 版 SymNaviA.dll を読めない失敗を見落とした。Python を同梱しなくなった（段 8a）ので、比べる相手も無い。この版は「失敗を失敗として出す」ことだけをする。
//!
//! 本番の物を壊さない作り: 確認用の対象は、手元の置き場（`<このPCの置き場>\jikki_check\<日時>\…`）の中だけに出す。登録した対象・本番の出力・設定は書き換えない。
//! ワーカーが手元へ残す「前回と同じなら更新しない」ための指紋は、確認の置き場の名前で付くので、終わりに片づける。
use crate::routes::Core;
use crate::worker::{End, Spawn, Worker};
use crate::{applog, config, paths, pyish};
use chrono::{NaiveDateTime, Timelike};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// 確認用のテキスト（cp932）。見出し 1 行・データ 3 行・2 列。
const FIXTURE: &str = "番号,数量\r\nA,1\r\nB,2\r\nC,3\r\n";
const FIXTURE_ROWS: usize = 3;
const FIXTURE_COLS: usize = 2;

/// 記録の中で「失敗」と見なす言葉。`[ERROR]` の行も失敗に数える。
pub const FAILURE_MARKERS: &[&str] = &["PARALLEL_JOB_ERROR", "SETTINGS_SCHEMA_FAILED", "database is locked", "[ERROR]"];

/// 確認の途中のワーカー 1 本を待つ上限。
const WORKER_LIMIT: Duration = Duration::from_secs(180);

/// 1 件の確認の結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// 合格（確かめた中身）
    Pass(String),
    /// 問題あり（なぜ・次にすること・くわしい内容。くわしい内容は長くなるので、結果のページでは畳んで出す）
    Fail { why: String, next: String, more: String },
    /// 注意（確認は通ったが、見落としたくない知らせ）
    Notice(String),
}

#[derive(Debug, Clone)]
pub struct Item {
    pub name: String,
    pub verdict: Verdict,
}

#[derive(Debug, Clone)]
pub struct Report {
    pub when: String,
    pub version: String,
    /// 記録（app.log）の場所。「次にすること」で渡すファイルとして出す
    pub log_path: String,
    /// この結果（last.txt）の場所
    pub result_path: String,
    pub items: Vec<Item>,
}

impl Report {
    /// (合格, 問題あり, 注意)
    pub fn counts(&self) -> (usize, usize, usize) {
        let n = |f: fn(&Verdict) -> bool| self.items.iter().filter(|i| f(&i.verdict)).count();
        (n(|v| matches!(v, Verdict::Pass(_))), n(|v| matches!(v, Verdict::Fail { .. })), n(|v| matches!(v, Verdict::Notice(_))))
    }

    /// 全体の判定。問題ありが 1 件でもあれば問題あり。確認が 1 件も無いものは合格にしない。
    pub fn failed(&self) -> bool {
        let (pass, fail, _) = self.counts();
        fail > 0 || pass == 0
    }

    /// 結果の頭に出す 1 行。
    pub fn headline(&self) -> String {
        let (pass, fail, notice) = self.counts();
        if fail > 0 {
            format!("問題あり: {fail} 件の確認が通りませんでした")
        } else if pass == 0 {
            "問題あり: 確認が 1 件もできませんでした".into()
        } else if notice > 0 {
            format!("合格（注意が {notice} 件あります）")
        } else {
            "合格です".into()
        }
    }

    /// 「次にすること」を 1 行で。
    pub fn next_step(&self) -> String {
        let (pass, fail, notice) = self.counts();
        if fail > 0 || pass == 0 {
            format!(
                "下の「問題あり」の「次に」を読んでください。直らないときは、この結果（{}）と、記録（{}）の末尾を渡してください",
                self.result_path, self.log_path
            )
        } else if notice > 0 {
            format!(
                "確認は通りました。「注意」は、これまでの失敗の記録です。心当たりが無ければ、記録（{}）の、その時刻の前後を渡してください",
                self.log_path
            )
        } else {
            "することはありません。このまま使えます".into()
        }
    }

    fn count_line(&self) -> String {
        let (pass, fail, notice) = self.counts();
        format!("全部で {} 件: 合格 {pass} 件 ／ 問題あり {fail} 件 ／ 注意 {notice} 件", self.items.len())
    }

    /// 見出しの順（問題あり → 注意 → 合格）に、(見出し, 色, 付く説明, 項目) を返す。
    fn groups(&self) -> Vec<(&'static str, &'static str, &'static str, Vec<&Item>)> {
        let pick = |r: u8| self.items.iter().filter(|i| rank(&i.verdict) == r).collect::<Vec<_>>();
        vec![
            ("問題あり", "bad", "（通らなかった確認です）", pick(0)),
            ("注意", "warn", "（確認は通りましたが、見落としたくない知らせです）", pick(1)),
            ("合格", "ok", "（確かめて、問題が無かった物です）", pick(2)),
        ]
    }

    /// 日本語のテキスト。
    pub fn text(&self) -> String {
        let mut s = String::new();
        s.push_str(&format!("実機チェックの結果（{} / DataRelay {}）\r\n", self.when, self.version));
        s.push_str(&format!("\r\n■ {}\r\n  {}\r\n", self.headline(), self.count_line()));
        s.push_str(&format!("\r\n▶ 次にすること: {}\r\n", self.next_step()));
        for (title, _, note, list) in self.groups() {
            if list.is_empty() {
                continue;
            }
            s.push_str(&format!("\r\n【{title}】{} 件 {note}\r\n", list.len()));
            for i in list {
                s.push_str(&format!("・{}\r\n", i.name));
                for line in detail_lines(&i.verdict) {
                    s.push_str(&format!("    {line}\r\n"));
                }
                let more = more_lines(&i.verdict);
                if !more.is_empty() {
                    s.push_str("    くわしく:\r\n");
                    for line in more {
                        s.push_str(&format!("      {line}\r\n"));
                    }
                }
            }
        }
        s
    }

    /// HTML（既定のブラウザーで開く 1 枚）。色だけに頼らず、文字の見出しも付ける。
    pub fn html(&self) -> String {
        let (pass, fail, notice) = self.counts();
        let tone = if fail > 0 || pass == 0 {
            "bad"
        } else if notice > 0 {
            "warn"
        } else {
            "ok"
        };
        let mut b = String::new();
        for (title, class, _, list) in self.groups() {
            if list.is_empty() {
                continue;
            }
            b.push_str(&format!("<section><h2><span class=\"chip {class}\">{title}</span> {} 件</h2><ul>", list.len()));
            for i in list {
                b.push_str(&format!("<li><strong>{}</strong>", esc(&i.name)));
                b.push_str("<ul class=\"detail\">");
                for line in detail_lines(&i.verdict) {
                    b.push_str(&format!("<li>{}</li>", esc(&line)));
                }
                let more = more_lines(&i.verdict);
                if !more.is_empty() {
                    let lines: Vec<String> = more.iter().map(|l| esc(l)).collect();
                    b.push_str(&format!(
                        "<li><details><summary>くわしく（{} 行）</summary>{}</details></li>",
                        more.len(),
                        lines.join("<br>")
                    ));
                }
                b.push_str("</ul></li>");
            }
            b.push_str("</ul></section>");
        }
        format!(
            "<!doctype html><html lang=\"ja\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
<title>実機チェックの結果</title><style>{CSS}</style></head><body><main>\
<p class=\"when\">{} ／ DataRelay {}</p>\
<div class=\"banner {tone}\"><h1>{}</h1><p>{}</p></div>\
<p class=\"next\"><strong>次にすること</strong> {}</p>{b}</main></body></html>",
            esc(&self.when),
            esc(&self.version),
            esc(&self.headline()),
            esc(&self.count_line()),
            esc(&self.next_step())
        )
    }
}

const CSS: &str = ":root{--bg:#f6f7f9;--fg:#1d2330;--card:#fff;--line:#d9dde5;--ok:#1b7f4b;--okbg:#e4f4ea;--bad:#b3261e;--badbg:#fbe7e5;--warn:#8a5a00;--warnbg:#fff3d6;--mute:#5b6473}\
@media (prefers-color-scheme:dark){:root{--bg:#14171d;--fg:#e8ebf1;--card:#1d222b;--line:#333a47;--ok:#6fd39b;--okbg:#17332a;--bad:#ff9a92;--badbg:#3b1d1b;--warn:#f2c35b;--warnbg:#38300f;--mute:#9aa4b5}}\
body{margin:0;background:var(--bg);color:var(--fg);font:15px/1.7 'Yu Gothic UI','Meiryo UI',sans-serif}main{max-width:900px;margin:0 auto;padding:24px 16px 48px}\
.when{color:var(--mute);margin:0 0 8px}.banner{border-radius:12px;padding:16px 20px;border:1px solid var(--line)}.banner h1{margin:0 0 4px;font-size:22px}.banner p{margin:0}\
.banner.ok{background:var(--okbg);color:var(--ok)}.banner.bad{background:var(--badbg);color:var(--bad)}.banner.warn{background:var(--warnbg);color:var(--warn)}\
.next{background:var(--card);border:1px solid var(--line);border-radius:12px;padding:12px 16px;margin:16px 0;overflow-wrap:anywhere}section{margin:20px 0}h2{font-size:17px;margin:0 0 6px}\
.chip{display:inline-block;padding:1px 10px;border-radius:999px;font-size:14px;border:1px solid currentColor}.chip.ok{color:var(--ok);background:var(--okbg)}.chip.bad{color:var(--bad);background:var(--badbg)}.chip.warn{color:var(--warn);background:var(--warnbg)}\
ul{margin:4px 0;padding-left:22px}.detail{color:var(--mute);font-size:14px;overflow-wrap:anywhere}summary{cursor:pointer}";

fn rank(v: &Verdict) -> u8 {
    match v {
        Verdict::Fail { .. } => 0,
        Verdict::Notice(_) => 1,
        Verdict::Pass(_) => 2,
    }
}

fn detail_lines(v: &Verdict) -> Vec<String> {
    match v {
        Verdict::Pass(what) | Verdict::Notice(what) => what.lines().map(str::to_string).collect(),
        Verdict::Fail { why, next, .. } => {
            let mut out: Vec<String> = Vec::new();
            for (i, l) in why.lines().enumerate() {
                out.push(if i == 0 { format!("なぜ: {l}") } else { l.to_string() });
            }
            for (i, l) in next.lines().enumerate() {
                out.push(if i == 0 { format!("次に: {l}") } else { l.to_string() });
            }
            out
        }
    }
}

/// 長いので畳んで出す、くわしい内容（問題ありだけ）。
fn more_lines(v: &Verdict) -> Vec<String> {
    match v {
        Verdict::Fail { more, .. } => more.lines().map(str::to_string).collect(),
        _ => Vec::new(),
    }
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

// ---- ワーカーの結果の見方（試験できるよう、流す所と分けてある）------------------------------------------

/// ワーカーの終わり方から、成功か。成功なら結果の辞書、失敗なら理由（失敗の文は、ワーカーが書いた物をそのまま使う）。
/// 成功と認めるのは「結果に ok が真と書いてある」かつ「終了コードが 0」の両方。結果を書かずに終わったワーカーは失敗。
pub fn judge_worker(end: &End) -> Result<Map<String, Value>, String> {
    let ok = end.result.get("ok").is_some_and(pyish::truthy);
    if ok && end.code == Some(0) {
        return Ok(end.result.clone());
    }
    let error = pyish::text_or_empty(end.result.get("error"));
    let code = end.code.map_or("不明".to_string(), |c| c.to_string());
    if end.timed_out {
        return Err(error);
    }
    if ok {
        return Err(format!("ワーカーは成功と書きましたが、終了コードが {code} でした"));
    }
    if error.is_empty() {
        return Err(format!("ワーカーが失敗しました（終了コード {code}。理由は書かれていません）"));
    }
    if error.starts_with("Worker終了コード") {
        return Err(format!("ワーカーが結果を書かずに終わりました（終了コード {code}）"));
    }
    Err(error)
}

/// 記録の行の先頭の時刻（`2026-12-18 12:00:00,123 [INFO] …`）。読めなければ None（続きの行など）。
fn line_time(line: &str) -> Option<NaiveDateTime> {
    NaiveDateTime::parse_from_str(line.get(..19)?, "%Y-%m-%d %H:%M:%S").ok()
}

/// 記録の行が、失敗の行か。この確認が自分で書く行（`JIKKI_CHECK`）は数えない。
pub fn is_failure_line(line: &str) -> bool {
    !line.contains("JIKKI_CHECK") && FAILURE_MARKERS.iter().any(|m| line.contains(m))
}

/// 記録から、`from` 以上・`until` より前（None なら上限なし）の失敗の行を取り出す。
pub fn scan_log(lines: &[String], from: NaiveDateTime, until: Option<NaiveDateTime>) -> Vec<String> {
    lines
        .iter()
        .filter(|l| is_failure_line(l))
        .filter(|l| line_time(l).is_some_and(|t| t >= from && until.is_none_or(|u| t < u)))
        .cloned()
        .collect()
}

/// 失敗の行を、画面に出す形（最大 5 行・1 行 300 字まで。残りは件数で）。
fn show_lines(lines: &[String]) -> String {
    let mut out: Vec<String> = lines
        .iter()
        .take(5)
        .map(|l| {
            let t: String = l.chars().take(300).collect();
            if l.chars().count() > 300 {
                format!("{t}…")
            } else {
                t
            }
        })
        .collect();
    if lines.len() > 5 {
        out.push(format!("（ほか {} 行）", lines.len() - 5));
    }
    out.join("\n")
}

/// CSV の出力の行数・列数（見出しを除く行数）。先頭の BOM と、末尾の空行は数えない。
pub fn csv_shape(bytes: &[u8]) -> (usize, usize) {
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    let text = String::from_utf8_lossy(bytes);
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let cols = lines.first().map_or(0, |h| h.split(',').count());
    (lines.len().saturating_sub(1), cols)
}

// ---- 流す ------------------------------------------------------------------------------------

/// チェックの決め事。
pub struct Opts {
    /// アプリの場所（ワーカーの今いるフォルダー）
    pub program_root: PathBuf,
    /// ワーカーを動かす実行ファイル（窓の exe。`--navi-worker` を持つ）
    pub exe: PathBuf,
    /// 結果と一時の置き場の親（既定は `<このPCの置き場>\jikki_check`）
    pub root: PathBuf,
}

/// ワーカー 1 本を流して終わりを待つ。起こせなかったときも、失敗の理由として返す。
fn run_worker(opts: &Opts, payload: &mut Value, dir: &Path) -> Result<Map<String, Value>, String> {
    payload["rust_worker"] = json!(opts.exe.to_string_lossy());
    payload["program"] = json!(opts.program_root.to_string_lossy());
    // `python` はワーカーに Rust を選んだとき使われない（空でよい）
    let spawn = Spawn { python: Path::new(""), program_root: &opts.program_root, dir, payload, line: "ライン 1" };
    let mut w = Worker::spawn(&spawn).map_err(|e| format!("ワーカーを起こせませんでした: {e}"))?;
    loop {
        if let Some(end) = w.poll(Some(WORKER_LIMIT)) {
            return judge_worker(&end);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// 確認用のテキストの読み方（読取マスタ）。
fn fixture_layout() -> Value {
    json!({"id": "jikki-layout", "name": "実機チェック用", "mode": "delimited", "delimiter": "comma", "header_row": true, "encoding": "cp932",
           "columns": [{"name": "番号", "field": 1}, {"name": "数量", "field": 2}]})
}

fn sjis(text: &str) -> Vec<u8> {
    encoding_rs::SHIFT_JIS.encode(text).0.into_owned()
}

/// 形式ごとの出力の拡張子。
fn extension(fmt: &str) -> &'static str {
    match fmt {
        "csv" => "csv",
        "parquet" => "parquet",
        _ => "sqlite3",
    }
}

/// テキスト変換 → 1 形式。→ 合格の中身、または問題あり。
fn check_text(opts: &Opts, cfg: &Map<String, Value>, fmt: &str, dir: &Path, log_hint: &str) -> Verdict {
    let fail =
        |why: String| Verdict::Fail { why, next: format!("この結果と、{log_hint}を渡してください"), more: String::new() };
    let (input, out, work, backup) = (dir.join("in"), dir.join("out"), dir.join("work"), dir.join("backup"));
    for d in [&input, &out, &work, &backup] {
        if let Err(e) = std::fs::create_dir_all(d) {
            return fail(format!("確認用の置き場を作れませんでした（{}）: {e}", d.display()));
        }
    }
    let text_path = input.join("check.txt");
    if let Err(e) = std::fs::write(&text_path, sjis(FIXTURE)) {
        return fail(format!("確認用のテキストを書けませんでした: {e}"));
    }
    let out_file = format!("jikki.{}", extension(fmt));
    let job = json!({"id": "jikki", "name": format!("実機チェック {fmt}"), "source": "text", "text_path": text_path.to_string_lossy(),
                     "layout_id": "jikki-layout", "output_format": fmt, "output_file": out_file, "output_folder": out.to_string_lossy(),
                     "naming_mode": "fixed", "enabled": true, "rne": "", "table": "仕掛"});
    let mut cfg = cfg.clone();
    cfg.insert("text_layouts".into(), json!([fixture_layout()]));
    cfg.insert("default_output_folder".into(), json!(out.to_string_lossy()));
    let mut payload = json!({"local": {"trigger": "manual", "slot": 1, "held": {"waited": 0.0}}, "job": job, "cfg": cfg,
                             "job_index": 1, "total_jobs": 1, "work": work.to_string_lossy(), "backup": backup.to_string_lossy()});
    if let Err(why) = run_worker(opts, &mut payload, &dir.join("worker")) {
        return fail(why);
    }
    // ワーカーが成功と言っても、出力を開き直して確かめる（成功と言って何も作らない失敗を見落とさない）
    let file = out.join(&out_file);
    if !file.is_file() {
        return fail(format!("ワーカーは成功と言いましたが、出力のファイルがありません（{}）", file.display()));
    }
    let (rows, cols) = match read_output(fmt, &file) {
        Ok(v) => v,
        Err(e) => return fail(format!("出力のファイルを読み直せませんでした: {e}")),
    };
    if rows != FIXTURE_ROWS {
        return fail(format!("出力の行が合いません。{FIXTURE_ROWS} 行あるはずが {rows} 行でした（{}）", file.display()));
    }
    if let Some(c) = cols.filter(|c| *c != FIXTURE_COLS) {
        return fail(format!("出力の列が合いません。{FIXTURE_COLS} 列あるはずが {c} 列でした（{}）", file.display()));
    }
    Verdict::Pass(format!("出力を開き直して、{rows} 行{}を確かめました", cols.map_or(String::new(), |c| format!("・{c} 列"))))
}

/// 出力のファイルを開き直して、(データの行数, 列数。分かれば) を返す。
fn read_output(fmt: &str, file: &Path) -> Result<(usize, Option<usize>), String> {
    match fmt {
        "csv" => {
            let bytes = std::fs::read(file).map_err(|e| e.to_string())?;
            let (rows, cols) = csv_shape(&bytes);
            Ok((rows, Some(cols)))
        }
        "parquet" => {
            let t = crate::parquetout::read_table(file, &|_| 0)?;
            Ok((t.total, Some(t.headers.len())))
        }
        _ => {
            let c = rusqlite::Connection::open_with_flags(file, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(|e| e.to_string())?;
            let rows: i64 = c.query_row("SELECT COUNT(*) FROM \"仕掛\"", [], |r| r.get(0)).map_err(|e| e.to_string())?;
            Ok((usize::try_from(rows).unwrap_or(0), None))
        }
    }
}

/// Navigator の DLL を読む（診断のワーカー）。
fn check_dll(opts: &Opts, cfg: &Map<String, Value>, dir: &Path, log_hint: &str) -> Verdict {
    let mut payload = json!({"diag": true, "cfg": cfg});
    match run_worker(opts, &mut payload, &dir.join("worker")) {
        Err(why) => {
            // 失敗の文は「必要: …/ 探した範囲: …」と探した場所の長い並びになる。理由の 1 行だけを前に出し、探した場所は畳む
            let (head, rest) = why.split_once("/ 探した範囲").map_or((why.as_str(), ""), |(a, b)| (a.trim_end(), b));
            Verdict::Fail {
                why: head.to_string(),
                next: format!(
                    "Navigator の DLL（SymNaviA.dll）の置き場と、窓と同じ 64bit か（Navigator の設定の置き場）を確かめてください。直らないときは、この結果と、{log_hint}を渡してください"
                ),
                more: if rest.is_empty() { String::new() } else { format!("探した範囲{}", rest.replace(" | ", "\n")) },
            }
        }
        Ok(r) => {
            let dll = pyish::text_or_empty(r.get("dll"));
            let (dll_bits, win_bits) = (r.get("dll_bits").and_then(Value::as_u64), r.get("python_bits").and_then(Value::as_u64));
            if let (Some(d), Some(w)) = (dll_bits, win_bits) {
                if d != w {
                    return Verdict::Fail {
                        why: format!("DLL は {d} bit、窓は {w} bit で合いません（{dll}）"),
                        next: format!(
                            "窓と同じ {w} bit 版の SymNaviA.dll を置いてください。直らないときは、この結果と、{log_hint}を渡してください"
                        ),
                        more: String::new(),
                    };
                }
            }
            let bound = r.get("exports_bound").and_then(Value::as_array).map_or(0, Vec::len);
            Verdict::Pass(format!("{dll} を読み込み、関数 {bound} 個を結べました"))
        }
    }
}

/// 記録の失敗の行（この確認の間）と、直近 24 時間。
fn check_log(log_path: &Path, started: NaiveDateTime) -> (Verdict, Option<Verdict>) {
    let (lines, _, _) = applog::tail_lines(log_path, applog::READ_BYTES);
    let during = scan_log(&lines, started, None);
    let recent = scan_log(&lines, started - chrono::Duration::hours(24), Some(started));
    let first = if during.is_empty() {
        Verdict::Pass("この確認の間に、記録へ失敗の行は出ていません".into())
    } else {
        Verdict::Fail {
            why: format!("この確認の間に、記録（{}）へ失敗の行が出ました:\n{}", log_path.display(), show_lines(&during)),
            next: format!("この行（と記録のその前後）を渡してください。記録の場所: {}", log_path.display()),
            more: String::new(),
        }
    };
    let second = (!recent.is_empty())
        .then(|| Verdict::Notice(format!("{} 件（最新が下）:\n{}", recent.len(), show_lines(&recent[recent.len().saturating_sub(5)..]))));
    (first, second)
}

/// 手元に残った指紋のうち、このチェックの置き場に出したファイルのもの（本番の指紋ではない）を消す。
fn remove_fingerprints(root: &Path) {
    let dir = paths::local_root().join("cache").join("fingerprints");
    let Ok(rd) = std::fs::read_dir(&dir) else { return };
    let mine = root.to_string_lossy().to_lowercase();
    for e in rd.flatten() {
        let p = e.path();
        let Ok(text) = std::fs::read_to_string(&p) else { continue };
        let Ok(v) = serde_json::from_str::<Value>(&text) else { continue };
        if v.get("target").and_then(Value::as_str).is_some_and(|t| t.to_lowercase().starts_with(&mine)) {
            let _ = std::fs::remove_file(&p);
        }
    }
}

/// 古い結果の置き場を、新しい 3 つだけ残して片づける（このチェックが作った日時の名前のフォルダーだけ）。
fn tidy(root: &Path) {
    let Ok(rd) = std::fs::read_dir(root) else { return };
    let mut dirs: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir() && p.file_name().is_some_and(|n| n.to_string_lossy().chars().take(8).all(|c| c.is_ascii_digit())))
        .collect();
    dirs.sort();
    while dirs.len() > 3 {
        let _ = std::fs::remove_dir_all(dirs.remove(0));
    }
}

/// 通った確認の置き場は消し、通らなかった物は中身を見られるよう残す。
fn keep_if_failed(dir: &Path, v: &Verdict) {
    if matches!(v, Verdict::Pass(_)) {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// 実機チェックを流して、結果を返す。`say` は進み具合の 1 行（画面に出る場合・試験では捨てる）。
pub fn run(core: &Core, opts: &Opts, say: &dyn Fn(&str)) -> Result<(Report, PathBuf), String> {
    let now = chrono::Local::now();
    // 記録の時刻は 1 秒の刻み。確認の始まりを秒に切り捨て、「この確認の間」を取りこぼさない
    let started = now.naive_local().with_nanosecond(0).unwrap_or_else(|| now.naive_local());
    let stamp = now.format("%Y%m%d_%H%M%S").to_string();
    let root = opts.root.join(&stamp);
    std::fs::create_dir_all(&root).map_err(|e| format!("結果の置き場を作れません: {e}"))?;
    let log_path = applog::log_dir(&paths::local_root()).join("app.log");
    let log_hint = format!("記録（{}）の末尾", log_path.display());
    let mut items: Vec<Item> = Vec::new();
    let mut add = |name: &str, verdict: Verdict| {
        core.log(&format!(
            "JIKKI_CHECK item={name} verdict={}",
            match &verdict {
                Verdict::Pass(_) => "pass",
                Verdict::Fail { .. } => "fail",
                Verdict::Notice(_) => "notice",
            }
        ));
        items.push(Item { name: name.to_string(), verdict });
    };
    // 設定を読めないこと自体も、見落とさず出す（DLL の置き場は設定にあるので、読めなければ既定の置き場で確かめる）
    let cfg = match config::read(core) {
        Ok(c) => c,
        Err(_) => {
            add(
                "設定を読む",
                Verdict::Fail {
                    why: "設定（app_settings.sqlite3）を読めませんでした".into(),
                    next: format!("この結果と、{log_hint}を渡してください"),
                    more: String::new(),
                },
            );
            Map::new()
        }
    };
    for (i, (fmt, label)) in [("csv", "CSV"), ("parquet", "Parquet"), ("sqlite3", "SQLite3")].into_iter().enumerate() {
        say(&format!("({}/5) テキスト変換 → {label} を確かめています…", i + 1));
        let dir = root.join(format!("text_{fmt}"));
        let v = check_text(opts, &cfg, fmt, &dir, &log_hint);
        keep_if_failed(&dir, &v);
        add(&format!("テキスト変換 → {label}"), v);
    }
    say("(4/5) Navigator の DLL を読んでいます…");
    let dll_dir = root.join("dll");
    let v = check_dll(opts, &cfg, &dll_dir, &log_hint);
    keep_if_failed(&dll_dir, &v);
    add("Navigator の DLL を読む", v);
    say("(5/5) 記録の失敗の行を確かめています…");
    let (during, recent) = check_log(&log_path, started);
    add("記録に失敗の行が無い", during);
    if let Some(r) = recent {
        add("直近 24 時間の記録に、失敗の行が残っている", r);
    }
    let report = Report {
        when: now.format("%Y-%m-%d %H:%M").to_string(),
        version: crate::version::version().to_string(),
        log_path: log_path.display().to_string(),
        result_path: opts.root.join("last.txt").display().to_string(),
        items,
    };
    std::fs::write(root.join("report.txt"), report.text()).map_err(|e| e.to_string())?;
    std::fs::write(root.join("report.html"), report.html()).map_err(|e| e.to_string())?;
    // いつも同じ名前でも読めるように（実機チェックの .cmd が表示する）
    let _ = std::fs::write(opts.root.join("last.txt"), report.text());
    let _ = std::fs::write(opts.root.join("last.html"), report.html());
    remove_fingerprints(&root);
    tidy(&opts.root);
    Ok((report, root))
}

/// 窓・窓なしの口から呼ぶ入り口。→ 終了コード（合格・注意だけなら 0、問題ありなら 1、チェックを流せなければ 2）。
/// `args` は `--jikki-check` の後ろ（`--root フォルダー`）。結果は日本語で標準出力へも書く。
pub fn main(core: &Core, program_root: &Path, exe: &Path, args: &[String], open_report: bool) -> i32 {
    let arg = |k: &str| args.iter().position(|a| a == k).and_then(|i| args.get(i + 1)).cloned();
    let opts = Opts {
        program_root: program_root.to_path_buf(),
        exe: exe.to_path_buf(),
        root: arg("--root").map(PathBuf::from).unwrap_or_else(|| paths::local_root().join("jikki_check")),
    };
    let say = |m: &str| println!("{m}");
    match run(core, &opts, &say) {
        Ok((report, root)) => {
            println!("{}", report.text());
            println!("結果のファイル: {}", root.join("report.html").display());
            if open_report {
                open_in_browser(&root.join("report.html"));
            }
            i32::from(report.failed())
        }
        Err(e) => {
            eprintln!("実機チェックを流せませんでした: {e}");
            2
        }
    }
}

/// 結果の HTML を、既定のブラウザーで開く（Windows だけ）。
#[cfg(windows)]
fn open_in_browser(path: &Path) {
    use std::os::windows::process::CommandExt;
    let _ = std::process::Command::new("cmd")
        .args(["/C", "start", ""])
        .arg(path)
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .spawn();
}

#[cfg(not(windows))]
fn open_in_browser(_: &Path) {}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(name: &str, v: Verdict) -> Item {
        Item { name: name.into(), verdict: v }
    }

    fn report(items: Vec<Item>) -> Report {
        Report {
            when: "2026-12-18 10:00".into(),
            version: "2.0.0".into(),
            log_path: "C:\\x\\app.log".into(),
            result_path: "C:\\x\\last.txt".into(),
            items,
        }
    }

    fn fail(why: &str) -> Verdict {
        Verdict::Fail { why: why.into(), next: "渡してください".into(), more: "探した 1\n探した 2".into() }
    }

    fn end(result: Value, code: Option<i32>) -> End {
        End { result: result.as_object().cloned().unwrap_or_default(), code, timed_out: false }
    }

    fn at(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S").unwrap()
    }

    #[test]
    fn all_pass_says_nothing_to_do() {
        let r = report(vec![item("A", Verdict::Pass("3 行".into()))]);
        assert!(!r.failed());
        assert_eq!(r.headline(), "合格です");
        assert!(r.next_step().starts_with("することはありません"));
        assert!(r.text().contains("合格 1 件 ／ 問題あり 0 件 ／ 注意 0 件"));
    }

    #[test]
    fn one_failure_is_a_problem_and_says_why_and_next() {
        let r = report(vec![item("A", Verdict::Pass("3 行".into())), item("B", fail("DLL を読めません"))]);
        assert!(r.failed());
        assert_eq!(r.headline(), "問題あり: 1 件の確認が通りませんでした");
        let t = r.text();
        assert!(t.contains("なぜ: DLL を読めません") && t.contains("次に: 渡してください"), "{t}");
        assert!(t.contains("くわしく:") && t.contains("探した 2"), "{t}");
        assert!(r.html().contains("<details><summary>くわしく（2 行）</summary>探した 1<br>探した 2</details>"));
        assert!(t.find("【問題あり】").unwrap() < t.find("【合格】").unwrap(), "問題ありを先に出す");
        assert!(r.next_step().contains("C:\\x\\last.txt") && r.next_step().contains("C:\\x\\app.log"), "送るファイルの場所を出す");
        assert!(r.html().contains("banner bad"));
    }

    #[test]
    fn a_notice_alone_is_a_pass_with_a_caution() {
        let r = report(vec![item("A", Verdict::Pass("3 行".into())), item("B", Verdict::Notice("1 件".into()))]);
        assert!(!r.failed());
        assert_eq!(r.headline(), "合格（注意が 1 件あります）");
        assert!(r.html().contains("banner warn"));
    }

    #[test]
    fn no_checks_at_all_is_never_a_pass() {
        let r = report(vec![]);
        assert!(r.failed());
        assert!(r.headline().starts_with("問題あり"));
    }

    #[test]
    fn html_escapes_names() {
        let r = report(vec![item("<b>&", fail("a<b"))]);
        let h = r.html();
        assert!(h.contains("&lt;b&gt;&amp;") && h.contains("a&lt;b") && !h.contains("<b>&<"), "{h}");
    }

    #[test]
    fn worker_is_ok_only_when_the_result_says_so_and_the_code_is_zero() {
        assert!(judge_worker(&end(json!({"ok": true}), Some(0))).is_ok());
        // ok と書いても終了コードが 0 でなければ失敗
        assert!(judge_worker(&end(json!({"ok": true}), Some(2))).unwrap_err().contains("終了コードが 2"));
        // 失敗の文はそのまま出す
        assert_eq!(judge_worker(&end(json!({"ok": false, "error": "DLL を読めません"}), Some(2))).unwrap_err(), "DLL を読めません");
        // 結果を書かずに終わった（Worker が作る代わりの答え）
        let silent = end(json!({"ok": false, "error": "Worker終了コード 0"}), Some(0));
        assert!(judge_worker(&silent).unwrap_err().contains("結果を書かずに終わりました"));
        // ok が無い
        assert!(judge_worker(&end(json!({}), Some(0))).unwrap_err().contains("理由は書かれていません"));
        // 打ち切り
        let cut = End {
            result: json!({"ok": false, "error": "応答が返らないため3分で打ち切りました"}).as_object().cloned().unwrap(),
            code: None,
            timed_out: true,
        };
        assert!(judge_worker(&cut).unwrap_err().contains("打ち切りました"));
    }

    #[test]
    fn log_failures_are_found_by_marker_and_time() {
        let lines: Vec<String> = [
            "2026-12-18 09:00:00,000 [INFO] [pid 1] JOB_RESULT ok",
            "2026-12-18 09:00:01,000 [WARNING] [pid 1] PARALLEL_JOB_ERROR line=1 job=x error=e",
            "2026-12-18 09:00:02,000 [WARNING] [pid 1] SETTINGS_SCHEMA_FAILED boom",
            "2026-12-18 09:00:03,000 [WARNING] [pid 1] sqlite3.OperationalError: database is locked",
            "2026-12-18 09:00:04,000 [ERROR] [pid 1] 何かの失敗",
            "2026-12-18 09:00:05,000 [ERROR] [pid 1] JIKKI_CHECK item=x PARALLEL_JOB_ERROR",
            "Traceback (続きの行。時刻なし) PARALLEL_JOB_ERROR",
            "2026-12-17 08:00:00,000 [ERROR] [pid 1] PARALLEL_JOB_ERROR 昨日",
            "2026-12-10 08:00:00,000 [ERROR] [pid 1] PARALLEL_JOB_ERROR 古い",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let during = scan_log(&lines, at("2026-12-18 09:00:00"), None);
        assert_eq!(during.len(), 4, "{during:?}");
        let recent = scan_log(&lines, at("2026-12-17 08:00:00"), Some(at("2026-12-18 09:00:00")));
        assert_eq!(recent.len(), 1, "{recent:?}");
        assert!(recent[0].contains("昨日"));
    }

    #[test]
    fn csv_shape_counts_data_rows_and_columns() {
        assert_eq!(csv_shape("\u{feff}a,b\r\n1,2\r\n3,4\r\n\r\n".as_bytes()), (2, 2));
        assert_eq!(csv_shape(b"a,b\n"), (0, 2));
        assert_eq!(csv_shape(b""), (0, 0));
    }

    #[test]
    fn many_failure_lines_are_shortened() {
        let lines: Vec<String> = (0..8).map(|i| format!("2026-12-18 09:00:0{i},000 [ERROR] x")).collect();
        let s = show_lines(&lines);
        assert_eq!(s.lines().count(), 6);
        assert!(s.ends_with("（ほか 3 行）"));
    }
}
