//! ワーカー（lib/api_worker.py）を起こして見守る（2.36.0〜）。navi_lanerun.run_api_process_batch のワーカー1本ぶんと、
//! app.kill_process_tree と同じ決まり。
//!
//! ワーカーとのやり取りはファイルだけ:
//!   - 渡す: payload.json（対象・設定・行き先。パスワードは書かない ―― ワーカーが自分で置き場から読む）
//!   - 受け取る: NAVI_WORKER_STATUS（工程の様子。ワーカーが書き換え続ける）・NAVI_WORKER_RESULT（結果。最後に1回）
//!   - 終了コード: 成功 0・失敗 2（それ以外は落ちた）
//!
//! Navigator の DLL はワーカーの中だけで呼ぶ（同じプロセスで呼ぶと保存が約10倍遅くなり、DLL が落ちると親ごと消えるため）。
//! 分割・競争ではワーカーがさらにワーカーを起こすので、止めるときは子ごと止める（Windows は taskkill /T）。
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// ワーカーの種類（lib/api_worker.py が payload を見分ける順と同じ）。Python を外す前に、どの種類がまだ Python のワーカーで動いているかを
/// 記録（`WORKER_SPAWN`）から数えるために使う。
pub fn worker_mode(payload: &Value) -> &'static str {
    let on = |k: &str| payload.get(k).is_some_and(crate::pyish::truthy);
    if on("diag") {
        "diag"
    } else if on("inspect") {
        "inspect"
    } else if on("split_part") {
        "split_part"
    } else if on("query_inputs") {
        "query_inputs"
    } else if on("local") {
        "local"
    } else {
        "job"
    }
}

/// ワーカーの担当を選ぶ環境変数（種類ごと）。どれも未指定なら **Rust**（2.176.0〜）。`python` を申し出た PC だけ、その種類を Python のワーカーで動かす
/// （逃げ道。実機チェックで差が出たときや、Rust のワーカーで困ったときに戻す）。ACCESS の COM 書き出し（DATARELAY_ACCDB）は別で、既定は Rust（2.197.0〜。`python` と書いた PC だけ Python）。
pub const WORKER_SWITCHES: [&str; 5] =
    ["DATARELAY_JOB_WORKER", "DATARELAY_SPLIT_WORKER", "DATARELAY_LOCAL_WORKER", "DATARELAY_DIAG_WORKER", "DATARELAY_QUERY_WORKER"];

/// 環境変数 `name`（WORKER_SWITCHES の 1 つ）で、その種類を Rust のワーカーに任せるか。`python`（大小・前後の空白は問わない）以外は Rust。
/// 全部の種類の選び方がここ 1 つなので、既定の切り替えも、戻し方の説明も、ここだけ見ればよい。
pub fn rust_chosen(name: &str) -> bool {
    !std::env::var(name).is_ok_and(|v| v.trim().eq_ignore_ascii_case("python"))
}

/// Rust のワーカー（窓の exe。--navi-worker を持つ）の道。環境変数 `name` が `python` の PC は None（Python のワーカー）。
/// 自分の exe が見つからないときも None（Python のワーカーに回る）。
pub fn rust_worker_exe(name: &str) -> Option<PathBuf> {
    if !rust_chosen(name) {
        return None;
    }
    std::env::current_exe().ok().filter(|p| p.is_file())
}

/// 「Python が居ない形」を選ぶ環境変数（2.190.0〜。**2.197.0 から既定は Python が居ない形**）。窓は Python を探さず・pip を入れず・中身（sidecar）を起こさず、
/// Python のワーカーも起こさない。Python が答える所に当たったら、起こさずに決めた失敗の答えを返す。
/// 逃げ道: `python` と書いた PC だけ、Python が居る形で動く。ただし **2.199.0 から配る zip に Python のアプリは入っていない**ので、
/// 配った版では使えない（窓が `python_shipped` で確かめ、無ければ `force_python_off` で居ない形に固定する）。使えるのは、Python のアプリが並ぶ作る途中のフォルダーだけ（試験・作る側）。
pub const PYTHON_SWITCH: &str = "DATARELAY_PYTHON_MODE";

/// Python が居ない形に固定する（窓が、アプリのフォルダーに Python のアプリが無いと分かったとき、起動の最初に 1 度だけ呼ぶ。
/// 子プロセス（Rust のワーカー）にも同じ答えが伝わる）。
pub fn force_python_off() {
    std::env::set_var(PYTHON_SWITCH, "off");
}

/// Python が居ない形か（既定は居ない。環境変数 `DATARELAY_PYTHON_MODE=python` の PC だけ居る形。大小・前後の空白は問わない）。選び方はここ 1 つだけが持つ。
pub fn python_off() -> bool {
    is_off(std::env::var(PYTHON_SWITCH).ok().as_deref())
}

/// 環境変数の値（未指定は None）が「Python が居ない形」か。環境を触らずに試せるよう、読む所と分けてある。
fn is_off(value: Option<&str>) -> bool {
    !value.is_some_and(|v| v.trim().eq_ignore_ascii_case("python"))
}

/// Python が居ない形で、このワーカー（payload）を起こしてよいか。Rust のワーカー（payload に rust_worker）なら起こせる。Python のワーカーなら断る理由（決めた文）。
fn refused_without_python(payload: &Value, off: bool) -> Option<std::io::Error> {
    let rust = payload.get("rust_worker").and_then(Value::as_str).is_some_and(|p| !p.is_empty());
    (off && !rust).then(|| std::io::Error::other(PYTHON_OFF_MESSAGE))
}

/// Python が居ない形で、Python が答える所に当たったときの利用者向けの文（画面にそのまま出る）。
pub const PYTHON_OFF_MESSAGE: &str = "この機能は Python 無しでは未対応です。この版は Python を同梱していません。この機能が要るときは、配る版を前の版（Python が入っている版）へ選び直してください。";

/// 種類ごとの今の担当を 1 行にした物（記録 `WORKER_DEFAULTS` に残す。実機で「いま Rust か Python か」を後から見分けるため）。
/// 例: `job=rust split=rust local=rust diag=rust query=rust accdb=python`
pub fn defaults_note() -> String {
    let who = |name: &str| if rust_chosen(name) { "rust" } else { "python" };
    let accdb = if crate::accdb::rust_enabled() { "rust" } else { "python" };
    let python = if python_off() { "off" } else { "on" };
    format!(
        "job={} split={} local={} diag={} query={} accdb={accdb} python={python}",
        who(WORKER_SWITCHES[0]),
        who(WORKER_SWITCHES[1]),
        who(WORKER_SWITCHES[2]),
        who(WORKER_SWITCHES[3]),
        who(WORKER_SWITCHES[4]),
    )
}

/// 起こしたワーカーを、種類と担当（Python か Rust か）ごとに数える。最初の 1 回と、その後は 100 回ごとに記録へ残す
/// （`WORKER_SPAWN mode=job by=python count=N`。desktop/tools/fallback_report.py が集める）。記録のために本業は止めない。
fn note_spawn(mode: &str, by: &str) {
    static SEEN: Mutex<Option<HashMap<String, u64>>> = Mutex::new(None);
    let key = format!("mode={mode} by={by}");
    let n = {
        let mut guard = SEEN.lock().unwrap_or_else(|e| e.into_inner());
        let seen = guard.get_or_insert_with(HashMap::new);
        let n = seen.entry(key.clone()).or_insert(0);
        *n += 1;
        *n
    };
    if n == 1 || n.is_multiple_of(100) {
        crate::applog::write(&crate::paths::local_root(), "INFO", &format!("WORKER_SPAWN {key} count={n}"));
    }
}

/// 起こすワーカー1本の決め事。
pub struct Spawn<'a> {
    /// ワーカーを動かす Python（窓がサイドカーに使うのと同じ物）
    pub python: &'a Path,
    /// アプリの場所（lib/api_worker.py がある所。ワーカーの今いるフォルダーにもする）
    pub program_root: &'a Path,
    /// このワーカーの作業フォルダー（payload.json・status.json・result.json を置く）
    pub dir: &'a Path,
    pub payload: &'a Value,
    /// 画面のライン名（「ライン 2」など。ワーカーが工程の様子に書く）
    pub line: &'a str,
}

/// 見守っているワーカー1本。
pub struct Worker {
    child: Child,
    pub line: String,
    pub job_name: String,
    pub status_path: PathBuf,
    pub result_path: PathBuf,
    started: Instant,
}

/// 終わったワーカーの結果。
#[derive(Debug)]
pub struct End {
    /// result.json の中身（読めない・打ち切ったときは Python と同じ言い方の失敗）
    pub result: Map<String, Value>,
    /// 終了コード（打ち切ったあと読めなければ None）
    pub code: Option<i32>,
    pub timed_out: bool,
}

fn read_json(p: &Path) -> Option<Value> {
    serde_json::from_str(&std::fs::read_to_string(p).ok()?).ok()
}

/// 終了コード（Windows はそのまま。POSIX の合図で終わったときは、Python の Popen と同じく −合図）。
fn exit_code(s: std::process::ExitStatus) -> Option<i32> {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        s.code().or_else(|| s.signal().map(|g| -g))
    }
    #[cfg(not(unix))]
    {
        s.code()
    }
}

/// 分の数を f'{x:g}' と同じ形に（有効数字6桁。小数の終わりの 0 は落とす。10^-4 未満・10^6 以上は指数で書く）。
fn minutes_g(x: f64) -> String {
    if x == 0.0 || !x.is_finite() {
        return format!("{x}");
    }
    let trim = |t: String| if t.contains('.') { t.trim_end_matches('0').trim_end_matches('.').to_string() } else { t };
    // 6桁に丸めてから桁の位置を決める（9.999995 は 10 になる）
    let sci = format!("{x:.5e}");
    let (mant, exp) = sci.split_once('e').unwrap_or((&sci, "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    if !(-4..6).contains(&exp) {
        return format!("{}e{}{:02}", trim(mant.to_string()), if exp < 0 { '-' } else { '+' }, exp.abs());
    }
    let keep = (5 - exp).max(0) as usize;
    trim(format!("{x:.keep$}"))
}

impl Worker {
    /// payload.json を書いて、ワーカーを起こす。
    pub fn spawn(s: &Spawn) -> std::io::Result<Worker> {
        // 段 7 の準備: Python が居ない形では、Python のワーカーを起こさない（何も書かず・数えず、決めた失敗の文を、起こせない理由として返す）
        if let Some(e) = refused_without_python(s.payload, python_off()) {
            return Err(e);
        }
        std::fs::create_dir_all(s.dir)?;
        let payload = s.dir.join("payload.json");
        let status_path = s.dir.join("status.json");
        let result_path = s.dir.join("result.json");
        std::fs::write(&payload, serde_json::to_vec(s.payload).unwrap_or_default())?;
        let at = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
        // payload に rust_worker（窓の実行ファイル）があれば、Python ではなく Rust のワーカー（--navi-worker）で動かす
        let rust = s.payload.get("rust_worker").and_then(Value::as_str).filter(|p| !p.is_empty());
        note_spawn(worker_mode(s.payload), if rust.is_some() { "rust" } else { "python" });
        let mut cmd = match rust {
            Some(exe) => {
                let mut c = Command::new(exe);
                c.arg("--navi-worker");
                c
            }
            None => {
                let mut c = Command::new(s.python);
                c.arg(s.program_root.join("lib").join("api_worker.py"));
                c
            }
        };
        cmd.arg(&payload)
            .current_dir(s.program_root)
            .env("NAVI_WORKER_LINE", s.line)
            .env("NAVI_WORKER_STATUS", &status_path)
            .env("NAVI_WORKER_RESULT", &result_path)
            .env("NAVI_WORKER_SPAWN_AT", format!("{at}"))
            .stdin(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let child = cmd.spawn()?;
        let job_name = s.payload.get("job").and_then(|j| j.get("name")).map(crate::pyish::py_str).unwrap_or_default();
        Ok(Worker { child, line: s.line.into(), job_name, status_path, result_path, started: Instant::now() })
    }

    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    /// 起こしてからの秒。
    pub fn elapsed(&self) -> f64 {
        self.started.elapsed().as_secs_f64()
    }

    /// いまの工程の様子（ワーカーが書いた status.json。まだ無ければ None）。
    pub fn status(&self) -> Option<Map<String, Value>> {
        match read_json(&self.status_path)? {
            Value::Object(m) => Some(m),
            _ => None,
        }
    }

    /// 終わっていれば結果。limit を過ぎても終わらなければ、子ごと止めて打ち切りとして返す。まだなら None。
    pub fn poll(&mut self, limit: Option<Duration>) -> Option<End> {
        let done = self.child.try_wait().ok().flatten();
        let timed_out = done.is_none() && limit.is_some_and(|l| self.started.elapsed() > l);
        if done.is_none() && !timed_out {
            return None;
        }
        let code = match done {
            Some(s) => exit_code(s),
            None => {
                self.kill_tree(Duration::from_secs(5));
                self.child.try_wait().ok().flatten().and_then(exit_code)
            }
        };
        let mut fallback = Map::new();
        fallback.insert("ok".into(), Value::Bool(false));
        fallback.insert("job".into(), Value::String(self.job_name.clone()));
        let why = if timed_out {
            format!("応答が返らないため{}分で打ち切りました", minutes_g(limit.unwrap_or_default().as_secs_f64() / 60.0))
        } else {
            format!("Worker終了コード {}", code.map_or_else(|| "None".to_string(), |c| c.to_string()))
        };
        fallback.insert("error".into(), Value::String(why));
        fallback.insert("elapsed".into(), serde_json::json!(self.elapsed()));
        // 打ち切った側の result.json は書きかけのことがある。信じずに、打ち切りとして締める
        let result = if timed_out {
            fallback
        } else {
            match read_json(&self.result_path) {
                Some(Value::Object(m)) => m,
                _ => fallback,
            }
        };
        Some(End { result, code, timed_out })
    }

    /// 子ごと止める（kill_process_tree）。Windows はまず taskkill /T で木ごと頼み、駄目なら止める。
    pub fn kill_tree(&mut self, wait: Duration) {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            let _ = Command::new("taskkill")
                .args(["/PID", &self.child.id().to_string(), "/T", "/F"])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(0x0800_0000)
                .status();
        }
        let _ = self.child.kill();
        let until = Instant::now() + wait;
        while Instant::now() < until {
            if self.child.try_wait().ok().flatten().is_some() {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minutes_like_python_g() {
        assert_eq!(minutes_g(120.0), "120");
        assert_eq!(minutes_g(0.5), "0.5");
        assert_eq!(minutes_g(1.0 / 3.0), "0.333333");
        assert_eq!(minutes_g(90.25), "90.25");
        assert_eq!(minutes_g(0.025), "0.025");
        assert_eq!(minutes_g(1234567.0), "1.23457e+06");
        assert_eq!(minutes_g(0.00001), "1e-05");
    }

    #[test]
    fn mode_follows_the_order_of_api_worker_py() {
        use serde_json::json;
        // lib/api_worker.py は diag → inspect → split_part → query_inputs → local → 既定（対象 1 件）の順に見分ける
        assert_eq!(worker_mode(&json!({"job": {}, "job_index": 1})), "job");
        assert_eq!(worker_mode(&json!({"local": {"slot": 1}, "job": {}})), "local");
        assert_eq!(worker_mode(&json!({"query_inputs": true, "local": {"slot": 1}})), "query_inputs");
        assert_eq!(worker_mode(&json!({"split_part": {"out_csv": "x"}, "query_inputs": true})), "split_part");
        assert_eq!(worker_mode(&json!({"inspect": {"want": []}, "split_part": {"out_csv": "x"}})), "inspect");
        assert_eq!(worker_mode(&json!({"diag": true, "inspect": {"want": []}})), "diag");
        // 偽（空・false・null）の鍵は見ない（Python の `if payload.get(...)` と同じ）
        assert_eq!(worker_mode(&json!({"diag": false, "inspect": {}, "split_part": null, "local": {}})), "job");
    }

    #[test]
    fn rust_worker_is_the_default_and_python_is_the_way_back() {
        let name = "DATARELAY_TEST_WORKER_SWITCH_ONLY_HERE";
        std::env::remove_var(name);
        assert!(rust_chosen(name) && rust_worker_exe(name).is_some_and(|p| p.is_file()), "既定は Rust");
        for v in ["python", " Python ", "PYTHON"] {
            std::env::set_var(name, v);
            assert!(!rust_chosen(name) && rust_worker_exe(name).is_none(), "{v:?} は Python へ戻す逃げ道");
        }
        for v in ["rust", "", "なにか", "py"] {
            std::env::set_var(name, v);
            assert!(rust_chosen(name), "{v:?} は Rust（python と書いた時だけ Python）");
        }
        std::env::remove_var(name);
    }

    #[test]
    fn python_is_off_unless_asked_with_python() {
        assert!(is_off(None), "既定は Python が居ない形");
        for v in ["python", " PYTHON ", "Python"] {
            assert!(!is_off(Some(v)), "{v:?} は Python が居る形（逃げ道）");
        }
        for v in ["off", "on", "", "py", "0", "false", "pythonn"] {
            assert!(is_off(Some(v)), "{v:?} は Python が居ない形（python と書いた時だけ居る形）");
        }
    }

    #[test]
    fn python_off_refuses_the_python_worker_but_not_the_rust_one() {
        let py = serde_json::json!({"job": {"name": "x"}});
        let rust = serde_json::json!({"job": {"name": "x"}, "rust_worker": "C:/app/DataRelay.exe"});
        let empty = serde_json::json!({"rust_worker": ""});
        assert_eq!(refused_without_python(&py, true).unwrap().to_string(), PYTHON_OFF_MESSAGE, "決めた文がそのまま理由になる");
        assert!(refused_without_python(&empty, true).is_some(), "空の rust_worker は Python のワーカー");
        assert!(refused_without_python(&rust, true).is_none(), "Rust のワーカーは起こせる");
        assert!(refused_without_python(&py, false).is_none(), "既定（Python が居る形）では断らない");
    }

    #[test]
    fn every_kind_has_one_switch_and_the_note_names_them_all() {
        assert_eq!(WORKER_SWITCHES.len(), 5);
        let note = defaults_note();
        for k in ["job=", "split=", "local=", "diag=", "query=", "accdb=", "python="] {
            assert!(note.contains(k), "{note}");
        }
    }
}
