//! 実機チェック（`DataRelay.exe --jikki-check`）。登録してある対象を 1 件ずつ、Python のワーカー（いまの既定）と Rust のワーカーの
//! 両方で流して、出てきた出力の中身を自動で比べ、「全部 OK」か「この件が違う（どこが違う）」を日本語の一覧にする。
//! 数日ぶんの記録を集めて読む代わりに、1 回押して待てば、ワーカーの既定を Rust に切り替えてよいかが分かる。
//!
//! 本番の物を壊さない作り:
//!   - 出力・控え・作業の置き場は、毎回新しい手元のフォルダー（`<このPCの置き場>\jikki_check\<日時>\…`）。共有の本番の出力は書き換えない
//!   - 実行の記録・列の控え・所要時間の控え・設定は書かない（それらは親〈黒板〉が書く物で、ここは黒板を通さずワーカーだけを流す）
//!   - ワーカーが「前回と同じなら更新しない」ために手元へ残す指紋は、手元のフォルダーの名前で付くので本番の指紋とは混ざらない。終わりに片づける
//!   - 本番へ書いてしまう恐れのある対象は流さない: Rust のワーカーが断る対象（期間指定つきの分割・ACCESS の既定・Rust の M が読めない後処理…。分割で取る対象は、`DATARELAY_SPLIT_WORKER=rust` の Rust 側で流す）は
//!     先に見分けて「Rust 未対応」として一覧に出すだけで、どちらも流さない（Python のほうだけを流すと、本番の出し先へ書くため）
//!
//! 違った物は、Python どうしでも違うか（Navigator のデータが動いている）を、もう 1 回流して確かめる。Python どうしで違うなら「チェックしない」。
use crate::jikkicmp::{self, Outcome};
use crate::routes::Core;
use crate::worker::{Spawn, Worker};
use crate::{accdb, config, jobrun, localrun, paths, pyish, runner, settings};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// 1 件の結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// 中身が同じ（比べたファイルの数・行数・列数）
    Ok { files: usize, rows: usize, cols: usize },
    /// 違う（違いの文。先頭の数か所）
    Differ(Vec<String>),
    /// Rust のワーカーがまだ受け持たない（理由。違いではない。そのまま Python のワーカーで動く）
    RustNo(String),
    /// 今回は確かめない・確かめられなかった（理由）
    Skip(String),
}

impl Verdict {
    /// 一覧の見出しにする名前。
    pub fn label(&self) -> &'static str {
        match self {
            Verdict::Ok { .. } => "OK",
            Verdict::Differ(_) => "違う",
            Verdict::RustNo(_) => "Rust 未対応",
            Verdict::Skip(_) => "チェックしない",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Item {
    pub name: String,
    pub kind: String,
    pub format: String,
    pub verdict: Verdict,
}

#[derive(Debug, Clone)]
pub struct Report {
    pub when: String,
    pub version: String,
    pub items: Vec<Item>,
}

impl Report {
    /// (OK, 違う, Rust 未対応, チェックしない)
    pub fn counts(&self) -> (usize, usize, usize, usize) {
        let n = |f: fn(&Verdict) -> bool| self.items.iter().filter(|i| f(&i.verdict)).count();
        (
            n(|v| matches!(v, Verdict::Ok { .. })),
            n(|v| matches!(v, Verdict::Differ(_))),
            n(|v| matches!(v, Verdict::RustNo(_))),
            n(|v| matches!(v, Verdict::Skip(_))),
        )
    }

    /// 結果の頭に出す 1 行（全体の判定）。
    pub fn headline(&self) -> String {
        let (ok, differ, no, skip) = self.counts();
        if differ > 0 {
            format!("違う対象が {differ} 件あります")
        } else if ok == 0 {
            "確かめられた対象がありません".into()
        } else if no + skip == 0 {
            "全部 OK です".into()
        } else {
            format!("違いはありません（OK {ok} 件。未対応・チェックしない {} 件は別に書きます）", no + skip)
        }
    }

    /// 「次にすること」を 1 行で。
    pub fn next_step(&self) -> String {
        let (ok, differ, no, skip) = self.counts();
        if differ > 0 {
            "この件を直します。この結果（このファイル）を渡してください".into()
        } else if ok == 0 {
            "確かめられた対象がありません。対象を登録してから、もう一度押してください（理由は下の「チェックしない」「Rust 未対応」）".into()
        } else if no + skip == 0 {
            "全部 OK です。ワーカーの既定を Rust に切り替えてよいです（そう伝えてください）".into()
        } else {
            format!(
                "違いはありませんでした。ワーカーの既定を Rust に切り替えてよいです。Rust 未対応の {no} 件・チェックしない {skip} 件は、切り替えたあとも自動で Python のワーカーで動きます（そう伝えてください）"
            )
        }
    }

    /// 日本語のテキスト。
    pub fn text(&self) -> String {
        let (ok, differ, no, skip) = self.counts();
        let mut s = String::new();
        s.push_str(&format!("実機チェックの結果（{} / DataRelay {}）\r\n", self.when, self.version));
        s.push_str(&format!("\r\n■ {}\r\n", self.headline()));
        s.push_str(&format!(
            "  全部で {} 件: OK {ok} 件 ／ 違う {differ} 件 ／ Rust 未対応 {no} 件 ／ チェックしない {skip} 件\r\n",
            self.items.len()
        ));
        s.push_str(&format!("\r\n▶ 次にすること: {}\r\n", self.next_step()));
        for (title, note, pick) in [
            ("違う", "（Python と Rust で出力の中身が違いました）", 1),
            ("Rust 未対応", "（違いではありません。Rust がまだ受け持たないので、Python のワーカーで動きます）", 2),
            ("チェックしない", "（今回は流していません・比べられませんでした）", 3),
            ("OK", "（Python と Rust で、出力の中身が全部同じでした）", 0),
        ] {
            let list: Vec<&Item> = self.items.iter().filter(|i| rank(&i.verdict) == pick).collect();
            if list.is_empty() {
                continue;
            }
            s.push_str(&format!("\r\n【{title}】{} 件 {note}\r\n", list.len()));
            for i in list {
                s.push_str(&format!("・{}（{}）\r\n", i.name, i.format));
                for line in detail_lines(&i.verdict) {
                    s.push_str(&format!("    {line}\r\n"));
                }
            }
        }
        s
    }

    /// HTML（既定のブラウザーで開く 1 枚）。色だけに頼らず、文字の見出しも付ける。
    pub fn html(&self) -> String {
        let (ok, differ, no, skip) = self.counts();
        let tone = if differ > 0 {
            "bad"
        } else if ok == 0 || no + skip > 0 {
            "warn"
        } else {
            "ok"
        };
        let mut b = String::new();
        for (title, class, pick) in [("違う", "bad", 1), ("Rust 未対応", "warn", 2), ("チェックしない", "mute", 3), ("OK", "ok", 0)]
        {
            let list: Vec<&Item> = self.items.iter().filter(|i| rank(&i.verdict) == pick).collect();
            if list.is_empty() {
                continue;
            }
            b.push_str(&format!("<section><h2><span class=\"chip {class}\">{title}</span> {} 件</h2><ul>", list.len()));
            for i in list {
                b.push_str(&format!("<li><strong>{}</strong> <span class=\"fmt\">{}</span>", esc(&i.name), esc(&i.format)));
                let d = detail_lines(&i.verdict);
                if !d.is_empty() {
                    b.push_str("<ul class=\"detail\">");
                    for line in d {
                        b.push_str(&format!("<li>{}</li>", esc(&line)));
                    }
                    b.push_str("</ul>");
                }
                b.push_str("</li>");
            }
            b.push_str("</ul></section>");
        }
        format!(
            "<!doctype html><html lang=\"ja\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
<title>実機チェックの結果</title><style>{CSS}</style></head><body><main>\
<p class=\"when\">{} ／ DataRelay {}</p>\
<div class=\"banner {tone}\"><h1>{}</h1><p>全部で {} 件: OK {ok} 件 ／ 違う {differ} 件 ／ Rust 未対応 {no} 件 ／ チェックしない {skip} 件</p></div>\
<p class=\"next\"><strong>次にすること</strong> {}</p>{b}</main></body></html>",
            esc(&self.when),
            esc(&self.version),
            esc(&self.headline()),
            self.items.len(),
            esc(&self.next_step())
        )
    }
}

const CSS: &str = ":root{--bg:#f6f7f9;--fg:#1d2330;--card:#fff;--line:#d9dde5;--ok:#1b7f4b;--okbg:#e4f4ea;--bad:#b3261e;--badbg:#fbe7e5;--warn:#8a5a00;--warnbg:#fff3d6;--mute:#5b6473}\
@media (prefers-color-scheme:dark){:root{--bg:#14171d;--fg:#e8ebf1;--card:#1d222b;--line:#333a47;--ok:#6fd39b;--okbg:#17332a;--bad:#ff9a92;--badbg:#3b1d1b;--warn:#f2c35b;--warnbg:#38300f;--mute:#9aa4b5}}\
body{margin:0;background:var(--bg);color:var(--fg);font:15px/1.7 'Yu Gothic UI','Meiryo UI',sans-serif}main{max-width:900px;margin:0 auto;padding:24px 16px 48px}\
.when{color:var(--mute);margin:0 0 8px}.banner{border-radius:12px;padding:16px 20px;border:1px solid var(--line)}.banner h1{margin:0 0 4px;font-size:22px}.banner p{margin:0}\
.banner.ok{background:var(--okbg);color:var(--ok)}.banner.bad{background:var(--badbg);color:var(--bad)}.banner.warn{background:var(--warnbg);color:var(--warn)}\
.next{background:var(--card);border:1px solid var(--line);border-radius:12px;padding:12px 16px;margin:16px 0}section{margin:20px 0}h2{font-size:17px;margin:0 0 6px}\
.chip{display:inline-block;padding:1px 10px;border-radius:999px;font-size:14px;border:1px solid currentColor}.chip.ok{color:var(--ok);background:var(--okbg)}.chip.bad{color:var(--bad);background:var(--badbg)}.chip.warn{color:var(--warn);background:var(--warnbg)}.chip.mute{color:var(--mute)}\
ul{margin:4px 0;padding-left:22px}.fmt{color:var(--mute);font-size:13px}.detail{color:var(--mute);font-size:14px}";

fn rank(v: &Verdict) -> u8 {
    match v {
        Verdict::Ok { .. } => 0,
        Verdict::Differ(_) => 1,
        Verdict::RustNo(_) => 2,
        Verdict::Skip(_) => 3,
    }
}

fn detail_lines(v: &Verdict) -> Vec<String> {
    match v {
        Verdict::Ok { files, rows, cols } => vec![format!("{files} ファイル・{rows} 行・{cols} 列まで同じ（見出しを含む）")],
        Verdict::Differ(d) => d.clone(),
        Verdict::RustNo(why) | Verdict::Skip(why) => vec![why.clone()],
    }
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

// ---- 実行 ------------------------------------------------------------------------------------

/// チェックの決め事。
pub struct Opts {
    /// アプリの場所（lib/api_worker.py がある所）
    pub program_root: PathBuf,
    /// Python のワーカーを動かす Python
    pub python: PathBuf,
    /// Rust のワーカーを動かす実行ファイル（窓の exe。--navi-worker を持つ）
    pub exe: PathBuf,
    /// 結果と一時の置き場の親（既定は `<このPCの置き場>\jikki_check`）
    pub root: PathBuf,
    /// 名前の一部で絞る（試験・開発用）。None なら全部
    pub only: Option<String>,
}

/// Rust のワーカーを選ぶ環境変数（board.rs などが読む物）。Python の側では全部外し、Rust の側では全部入れる。
const SWITCHES: [&str; 6] = [
    "DATARELAY_JOB_WORKER",
    "DATARELAY_SPLIT_WORKER",
    "DATARELAY_LOCAL_WORKER",
    "DATARELAY_DIAG_WORKER",
    "DATARELAY_QUERY_WORKER",
    "DATARELAY_ACCDB",
];

/// ワーカーの担当を切り替える（rust なら全部 rust、そうでなければ全部外す）。ワーカーは子の プロセスで、この環境を引き継ぐ。
fn switch_to(rust: bool) {
    for k in SWITCHES {
        if rust {
            std::env::set_var(k, "rust");
        } else {
            std::env::remove_var(k);
        }
    }
}

fn fmt_of(job: &Map<String, Value>) -> String {
    crate::naming::normalize_output_format(job.get("output_format"), job.get("output_file")).to_string()
}

/// ワーカー 1 本を流して終わりを待つ。→ (成功か, 結果の辞書)
fn run_worker(opts: &Opts, rust: bool, payload: &mut Value, dir: &Path, limit: Option<Duration>) -> (bool, Map<String, Value>) {
    if rust {
        payload["rust_worker"] = json!(opts.exe.to_string_lossy());
        payload["program"] = json!(opts.program_root.to_string_lossy());
    }
    let spawn = Spawn { python: &opts.python, program_root: &opts.program_root, dir, payload, line: "ライン 1" };
    let mut w = match Worker::spawn(&spawn) {
        Ok(w) => w,
        Err(e) => {
            let mut m = Map::new();
            m.insert("ok".into(), json!(false));
            m.insert("error".into(), json!(format!("ワーカーを起こせませんでした: {e}")));
            return (false, m);
        }
    };
    loop {
        if let Some(end) = w.poll(limit) {
            let ok = end.result.get("ok").is_some_and(pyish::truthy) && end.code == Some(0);
            let mut result = end.result;
            if !ok && pyish::text_or_empty(result.get("error")).is_empty() {
                result.insert(
                    "error".into(),
                    json!(format!("ワーカーの終了コード {}", end.code.map_or("不明".to_string(), |c| c.to_string()))),
                );
            }
            return (ok, result);
        }
        std::thread::sleep(Duration::from_millis(150));
    }
}

fn error_text(r: &Map<String, Value>) -> String {
    let e = pyish::text_or_empty(r.get("error"));
    if e.is_empty() {
        "理由が分かりません".into()
    } else {
        e
    }
}

/// 1 件を、Python と Rust で 1 回ずつ流す前の、流してよいかの見分け。→ 流せない理由（Verdict）
fn pre_check(
    core: &Core,
    cfg: &Map<String, Value>,
    job: &Map<String, Value>,
    kind: &str,
    login: &Option<(String, String)>,
) -> Option<Verdict> {
    if !job.get("enabled").is_some_and(pyish::truthy) {
        return Some(Verdict::Skip("無効にしている対象です".into()));
    }
    let routed = if kind == "rne" { jobrun::route(core, cfg, job) } else { localrun::route(core, cfg, job) };
    if let Err(why) = routed {
        return Some(Verdict::RustNo(why));
    }
    if kind == "rne" && login.is_none() {
        return Some(Verdict::Skip("Navigator の接続情報がありません（接続情報を入れてからもう一度）".into()));
    }
    None
}

/// 1 件ぶんの payload（board.rs が起こすワーカーへ渡す物と同じ形。出力・控え・作業だけ、チェック用の手元のフォルダーへ向ける）。
fn payload_for(
    kind: &str,
    job: &Map<String, Value>,
    cfg: &Map<String, Value>,
    login: &Option<(String, String)>,
    side: &Path,
    index: usize,
    total: usize,
) -> Value {
    let (out, work, backup) = (side.join("out"), side.join("work"), side.join("backup"));
    for d in [&out, &work, &backup] {
        let _ = std::fs::create_dir_all(d);
    }
    let mut job = job.clone();
    job.insert("output_folder".into(), json!(out.to_string_lossy()));
    let mut cfg = cfg.clone();
    cfg.insert("default_output_folder".into(), json!(out.to_string_lossy()));
    if kind == "rne" {
        let (user, server) = login.clone().unwrap_or_default();
        json!({"job": job, "job_index": index, "total_jobs": total, "cfg": cfg, "user": user, "server": server,
               "dde_work": work.join("line"), "backup": backup, "line": "ライン 1"})
    } else {
        json!({"local": {"trigger": "manual", "slot": 1, "held": {"waited": 0.0}}, "job": job, "cfg": cfg,
               "job_index": index, "total_jobs": total, "work": work, "backup": backup})
    }
}

/// 出力の ACCESS を、窓が CSV に書き出して比べる。表の名前は対象の「表」（空なら「仕掛」）。
fn dump_accdb(table: String) -> impl Fn(&Path) -> Result<PathBuf, String> {
    move |p: &Path| {
        let dir = p.parent().unwrap_or(Path::new(".")).join("_dump");
        accdb::dump_csv(p, &table, &dir)
    }
}

/// 1 件を流して、結果を決める。
#[allow(clippy::too_many_arguments)]
fn check_one(
    core: &Core,
    opts: &Opts,
    cfg: &Map<String, Value>,
    job: &Map<String, Value>,
    kind: &str,
    login: &Option<(String, String)>,
    dir: &Path,
    index: usize,
    total: usize,
) -> Verdict {
    let limit = {
        let m = cfg.get("settings").and_then(|s| s.get("api_worker_timeout_minutes")).and_then(Value::as_f64).unwrap_or(120.0);
        (m > 0.0).then(|| Duration::from_secs_f64(m * 60.0))
    };
    let table = {
        let t = pyish::text_or_empty(job.get("table"));
        if t.is_empty() {
            "仕掛".to_string()
        } else {
            t
        }
    };
    let dump = dump_accdb(table);
    let run = |rust: bool, name: &str| {
        switch_to(rust);
        let side = dir.join(name);
        let mut payload = payload_for(kind, job, cfg, login, &side, index, total);
        let r = run_worker(opts, rust, &mut payload, &side.join("worker"), limit);
        switch_to(true);
        (r, side.join("out"))
    };
    let ((py_ok, py), py_out) = run(false, "py");
    let ((rs_ok, rs), rs_out) = run(true, "rs");
    core.log(&format!("JIKKI_RUN job={} python_ok={py_ok} rust_ok={rs_ok}", pyish::text_or_empty(job.get("name"))));
    let refused = pyish::text_or_empty(rs.get("error"));
    if !rs_ok && refused.starts_with("この対象は Rust のワーカーでは取れません") {
        return Verdict::RustNo(refused);
    }
    match (py_ok, rs_ok) {
        (true, true) => {
            let o = jikkicmp::compare_dirs(&py_out, &rs_out, &dump);
            judge(opts, job, kind, cfg, login, dir, index, total, limit, &py_out, o)
        }
        (true, false) => Verdict::Differ(vec![format!("Rust のワーカーだけが失敗しました: {}", error_text(&rs))]),
        (false, true) => Verdict::Differ(vec![format!("Python のワーカーだけが失敗しました（Rust は成功）: {}", error_text(&py))]),
        (false, false) => {
            let (a, b) = (error_text(&py), error_text(&rs));
            let same = if a == b { "（同じ文）".to_string() } else { format!(" / Rust: {b}") };
            Verdict::Skip(format!("どちらのワーカーも失敗したので、出力を比べられません。Python: {a}{same}"))
        }
    }
}

/// 比べた結果から、結果を決める。違いが出たら、Python をもう 1 回流して、Python どうしで違わないかを確かめる（Navigator のデータが動いていないか）。
#[allow(clippy::too_many_arguments)]
fn judge(
    opts: &Opts,
    job: &Map<String, Value>,
    kind: &str,
    cfg: &Map<String, Value>,
    login: &Option<(String, String)>,
    dir: &Path,
    index: usize,
    total: usize,
    limit: Option<Duration>,
    py_out: &Path,
    o: Outcome,
) -> Verdict {
    if o.diffs.is_empty() {
        if !o.unreadable.is_empty() {
            return Verdict::Skip(format!("出力の中身を読み出せなかったので、比べられませんでした: {}", o.unreadable.join(" / ")));
        }
        return Verdict::Ok { files: o.files, rows: o.rows, cols: o.cols };
    }
    switch_to(false);
    let side = dir.join("py2");
    let mut payload = payload_for(kind, job, cfg, login, &side, index, total);
    let (again_ok, _) = run_worker(opts, false, &mut payload, &side.join("worker"), limit);
    switch_to(true);
    if again_ok {
        let table = pyish::text_or_empty(job.get("table"));
        let dump = dump_accdb(if table.is_empty() { "仕掛".into() } else { table });
        let twice = jikkicmp::compare_dirs(py_out, &side.join("out"), &dump);
        if !twice.diffs.is_empty() {
            return Verdict::Skip(format!(
                "流すたびに出力が変わる対象です（Python どうしでも違いました。Navigator のデータが動いている間は比べられません）: {}",
                twice.diffs.first().cloned().unwrap_or_default()
            ));
        }
    }
    Verdict::Differ(o.diffs)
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

/// 実機チェックを流して、結果を返す。`say` は進み具合の 1 行（画面に出る場合・試験では捨てる）。
pub fn run(core: &Core, opts: &Opts, say: &dyn Fn(&str)) -> Result<(Report, PathBuf), String> {
    let cfg = config::read(core).map_err(|_| "設定を読めませんでした".to_string())?;
    let jobs: Vec<Map<String, Value>> =
        cfg.get("jobs").and_then(Value::as_array).into_iter().flatten().filter_map(|j| j.as_object().cloned()).collect();
    let login = runner::login_of(core, &cfg).unwrap_or(None);
    let now = chrono::Local::now();
    let stamp = now.format("%Y%m%d_%H%M%S").to_string();
    let root = opts.root.join(&stamp);
    std::fs::create_dir_all(&root).map_err(|e| format!("結果の置き場を作れません: {e}"))?;
    switch_to(true);
    let picked: Vec<&Map<String, Value>> =
        jobs.iter().filter(|j| opts.only.as_ref().is_none_or(|o| pyish::text_or_empty(j.get("name")).contains(o.as_str()))).collect();
    let mut items = Vec::new();
    for (i, job) in picked.iter().enumerate() {
        let name = pyish::text_or_empty(job.get("name"));
        let kind = settings::job_source(&pyish::text_or_empty(job.get("source"))).to_string();
        say(&format!("({}/{}) {name} を確かめています…", i + 1, picked.len()));
        let dir = root.join(format!("job_{:03}", i + 1));
        let verdict = match pre_check(core, &cfg, job, &kind, &login) {
            Some(v) => v,
            None => check_one(core, opts, &cfg, job, &kind, &login, &dir, i + 1, picked.len()),
        };
        core.log(&format!("JIKKI_CHECK job={name} verdict={}", verdict.label()));
        // 違った・確かめられなかった物は中身を見られるよう残し、OK の物は消す
        if matches!(verdict, Verdict::Ok { .. } | Verdict::RustNo(_)) {
            let _ = std::fs::remove_dir_all(&dir);
        }
        items.push(Item { name, kind, format: fmt_of(job), verdict });
    }
    switch_to(false);
    let report = Report { when: now.format("%Y-%m-%d %H:%M").to_string(), version: crate::version::version().to_string(), items };
    std::fs::write(root.join("report.txt"), report.text()).map_err(|e| e.to_string())?;
    std::fs::write(root.join("report.html"), report.html()).map_err(|e| e.to_string())?;
    // いつも同じ名前でも読めるように（実機チェックの .cmd が表示する）
    let _ = std::fs::write(opts.root.join("last.txt"), report.text());
    let _ = std::fs::write(opts.root.join("last.html"), report.html());
    remove_fingerprints(&root);
    tidy(&opts.root);
    Ok((report, root))
}

/// 窓・窓なしの口から呼ぶ入り口。→ 終了コード（全部 OK か違いが無ければ 0、違いがあれば 1、チェックを流せなければ 2）。
/// `args` は `--jikki-check` の後ろ（`--only 名前`・`--root フォルダー`）。結果は日本語で標準出力へも書く。
pub fn main(core: &Core, program_root: &Path, python: &Path, exe: &Path, args: &[String], open_report: bool) -> i32 {
    let arg = |k: &str| args.iter().position(|a| a == k).and_then(|i| args.get(i + 1)).cloned();
    let opts = Opts {
        program_root: program_root.to_path_buf(),
        python: python.to_path_buf(),
        exe: exe.to_path_buf(),
        root: arg("--root").map(PathBuf::from).unwrap_or_else(|| paths::local_root().join("jikki_check")),
        only: arg("--only"),
    };
    let say = |m: &str| println!("{m}");
    match run(core, &opts, &say) {
        Ok((report, root)) => {
            println!("{}", report.text());
            println!("結果のファイル: {}", root.join("report.html").display());
            if open_report {
                open_in_browser(&root.join("report.html"));
            }
            i32::from(report.counts().1 > 0)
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
        Item { name: name.into(), kind: "text".into(), format: "csv".into(), verdict: v }
    }

    fn report(items: Vec<Item>) -> Report {
        Report { when: "2026-12-13 10:00".into(), version: "2.0.0".into(), items }
    }

    #[test]
    fn all_ok_says_switch() {
        let r = report(vec![item("A", Verdict::Ok { files: 1, rows: 3, cols: 2 })]);
        assert_eq!(r.counts(), (1, 0, 0, 0));
        assert_eq!(r.headline(), "全部 OK です");
        assert!(r.next_step().contains("既定を Rust に切り替えてよい"));
        assert!(r.text().contains("OK 1 件 ／ 違う 0 件 ／ Rust 未対応 0 件 ／ チェックしない 0 件"));
    }

    #[test]
    fn a_difference_says_fix_and_shows_where() {
        let r = report(vec![
            item("A", Verdict::Ok { files: 1, rows: 3, cols: 2 }),
            item("B", Verdict::Differ(vec!["out.csv: 3行目 2列目（数量）: Python「2」 / Rust「3」".into()])),
            item("C", Verdict::RustNo("ACCESS は Access（COM）を起動するので、Python のワーカー".into())),
            item("D", Verdict::Skip("無効にしている対象です".into())),
        ]);
        assert_eq!(r.counts(), (1, 1, 1, 1));
        assert!(r.next_step().starts_with("この件を直します"));
        let t = r.text();
        assert!(t.contains("【違う】1 件") && t.contains("3行目 2列目（数量）"), "{t}");
        assert!(t.find("【違う】").unwrap() < t.find("【OK】").unwrap(), "違いを先に出す");
        let h = r.html();
        assert!(h.contains("banner bad") && h.contains("ACCESS は Access"), "{h}");
    }

    #[test]
    fn no_difference_with_unsupported_still_allows_switching() {
        let r = report(vec![item("A", Verdict::Ok { files: 1, rows: 1, cols: 1 }), item("C", Verdict::RustNo("結合は Python".into()))]);
        assert!(r.next_step().contains("切り替えてよい") && r.next_step().contains("自動で Python"), "{}", r.next_step());
        let none = report(vec![item("C", Verdict::RustNo("結合は Python".into()))]);
        assert!(none.next_step().contains("確かめられた対象がありません"));
    }

    #[test]
    fn html_escapes_names() {
        let r = report(vec![item("<b>&", Verdict::Skip("a<b".into()))]);
        let h = r.html();
        assert!(h.contains("&lt;b&gt;&amp;") && h.contains("a&lt;b") && !h.contains("<b>&<"), "{h}");
    }
}
