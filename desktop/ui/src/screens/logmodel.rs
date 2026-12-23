//! ログ・診断の「読み解き」（Web の `static/app.js` の `logparse` の塊 — `parseLogEntries`・`buildLogRuns`・`logRunTitle`・`logRunState`・`logKind`・`logReportText` — を 1 対 1 で写した物）。
//!
//! GPUI を使わない純粋な関数だけ。同じログを Web 側（node）と Rust 側で読み、答えが同じことを `tests/parity/gpui_logmodel.json`（凍結した期待値）で確かめる
//! （`tests/test_gpui_logmodel.py` が node の答えとの食い違いを見張り、ここの試験が Rust の答えとの食い違いを見張る）。
//!
//! 写していない違い（意図）: JS の `Number()` の 16 進・`Infinity` の読み方、`\s` の細かい空白（U+FEFF）、夏時間のある時刻の差。ログの値（行数・秒数・日時）では起きない。

/// 1 件の記録（行）。時刻で始まらない行（例外の続きなど）は、直前の記録の続きとして `msg` と `raw` に足す。
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub ts: String,
    pub ms: String,
    pub level: String,
    pub pid: String,
    pub msg: String,
    pub raw: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Job {
    pub name: String,
    /// "running" | "ok" | "ng"
    pub state: String,
    pub rows: Option<f64>,
    pub elapsed: Option<f64>,
    pub error: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunKind {
    Run,
    Other,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub kind: RunKind,
    pub no: u32,
    pub ts: String,
    pub end: String,
    pub trigger: String,
    pub job_count: u32,
    pub entries: Vec<Entry>,
    pub jobs: Vec<Job>,
    /// "running" | "ok" | "ng" | "cancelled" | "stopped" | "other"
    pub state: String,
    /// 値ごとの数（「3値」「すべて」）。無ければ None
    pub variants: Option<String>,
    pub reason: Option<String>,
    pub settings: u32,
    pub issues: usize,
    pub failed: usize,
    pub rows: f64,
    pub seconds: Option<i64>,
    pub key: String,
}

/// 時刻の頭 `YYYY-MM-DD HH:MM:SS`（19 字）を読んで、`(頭の 19 字, 残り)` を返す。形が違えば None。
fn split_stamp(s: &str) -> Option<(&str, &str)> {
    let b = s.as_bytes();
    if b.len() < 19 || !s.is_char_boundary(19) {
        return None;
    }
    let d = |i: usize| b[i].is_ascii_digit();
    let ok = (0..4).all(d)
        && b[4] == b'-'
        && d(5)
        && d(6)
        && b[7] == b'-'
        && d(8)
        && d(9)
        && b[10] == b' '
        && d(11)
        && d(12)
        && b[13] == b':'
        && d(14)
        && d(15)
        && b[16] == b':'
        && d(17)
        && d(18);
    ok.then(|| s.split_at(19))
}

/// `LOG_HEAD`: `^(時刻)(?:,(\d{3}))? \[(\w+)\](?: \[pid (\d+)\])? ?(.*)$`
fn match_head(raw: &str) -> Option<Entry> {
    let (ts, mut rest) = split_stamp(raw)?;
    let mut ms = String::new();
    if let Some(r) = rest.strip_prefix(',') {
        let b = r.as_bytes();
        if b.len() >= 3 && b[..3].iter().all(u8::is_ascii_digit) {
            ms = r[..3].to_string();
            rest = &r[3..];
        }
    }
    let r = rest.strip_prefix(" [")?;
    let close = r.find(']')?;
    let level = &r[..close];
    if level.is_empty() || !level.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_') {
        return None;
    }
    let mut rest = &r[close + 1..];
    let mut pid = String::new();
    if let Some(r) = rest.strip_prefix(" [pid ") {
        let n = r.bytes().take_while(u8::is_ascii_digit).count();
        if n > 0 && r[n..].starts_with(']') {
            pid = r[..n].to_string();
            rest = &r[n + 1..];
        }
    }
    let msg = rest.strip_prefix(' ').unwrap_or(rest);
    Some(Entry { ts: ts.to_string(), ms, level: level.to_uppercase(), pid, msg: msg.to_string(), raw: vec![raw.to_string()] })
}

/// `parseLogEntries`。
pub fn parse_entries(text: &str) -> Vec<Entry> {
    let mut out: Vec<Entry> = Vec::new();
    for raw in text.split('\n') {
        let raw = raw.strip_suffix('\r').unwrap_or(raw);
        if raw.is_empty() {
            continue;
        }
        if let Some(e) = match_head(raw) {
            out.push(e);
        } else if let Some(e) = out.last_mut() {
            e.msg.push('\n');
            e.msg.push_str(raw);
            e.raw.push(raw.to_string());
        } else {
            out.push(Entry {
                ts: String::new(),
                ms: String::new(),
                level: "INFO".into(),
                pid: String::new(),
                msg: raw.to_string(),
                raw: vec![raw.to_string()],
            });
        }
    }
    out
}

/// `logKV`: 先頭か空白のあとの `key=値`（値は空白まで）の最初の 1 つ。
pub fn kv(msg: &str, key: &str) -> Option<String> {
    let needle = format!("{key}=");
    let mut from = 0;
    while let Some(i) = msg[from..].find(&needle) {
        let at = from + i;
        let before_ok = at == 0 || msg[..at].chars().next_back().is_some_and(char::is_whitespace);
        if before_ok {
            let v: String = msg[at + needle.len()..].chars().take_while(|c| !c.is_whitespace()).collect();
            if !v.is_empty() {
                return Some(v);
            }
        }
        from = at + needle.len();
    }
    None
}

pub fn is_issue(e: &Entry) -> bool {
    e.level == "ERROR" || e.level == "WARNING" || e.msg.starts_with("異常終了")
}

pub fn trigger_name(t: &str) -> String {
    let k = t.split(':').next().unwrap_or("");
    match k {
        "manual" => "手動".into(),
        "manual-single" => "手動（1件）".into(),
        "schedule-batch" => "自動".into(),
        "schedule-retry" => "自動の取り直し".into(),
        _ if !t.is_empty() => t.to_string(),
        _ => "不明".into(),
    }
}

/// JS の `Number(文字)`（行数の読み）。読めなければ NaN → None。整数と小数・指数だけを読む。
fn js_number(s: &str) -> Option<f64> {
    if s.is_empty() || !s.bytes().all(|c| c.is_ascii_digit() || matches!(c, b'+' | b'-' | b'.' | b'e' | b'E')) {
        return None;
    }
    s.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// JS の `parseFloat(文字)`（頭から読めるだけ読む）。
fn parse_float_prefix(s: &str) -> Option<f64> {
    let b = s.trim_start().as_bytes();
    let mut i = 0;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        i += 1;
    }
    let int_start = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    let mut digits = i - int_start;
    if i < b.len() && b[i] == b'.' {
        let frac_start = i + 1;
        let mut j = frac_start;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        if digits > 0 || j > frac_start {
            digits += j - frac_start;
            i = j;
        }
    }
    if digits == 0 {
        return None;
    }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        let mut j = i + 1;
        if j < b.len() && (b[j] == b'+' || b[j] == b'-') {
            j += 1;
        }
        let es = j;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        if j > es {
            i = j;
        }
    }
    let t = std::str::from_utf8(&s.trim_start().as_bytes()[..i]).ok()?;
    t.parse::<f64>().ok().filter(|v| v.is_finite())
}

pub(crate) fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// `days_from_civil` の逆（1970-01-01 からの日数 → 年・月・日）。
pub(crate) fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// `Date.parse('YYYY-MM-DDTHH:MM:SS')`（この PC の時刻として）の秒。読めなければ None。
fn stamp_seconds(s: &str) -> Option<i64> {
    let (head, rest) = split_stamp(s)?;
    if !rest.is_empty() {
        return None;
    }
    let n = |a: usize, b: usize| head[a..b].parse::<i64>().ok();
    let (y, mo, d, h, mi, se) = (n(0, 4)?, n(5, 7)?, n(8, 10)?, n(11, 13)?, n(14, 16)?, n(17, 19)?);
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) || h > 23 || mi > 59 || se > 59 {
        return None;
    }
    Some(days_from_civil(y, mo, d) * 86_400 + h * 3600 + mi * 60 + se)
}

/// `logSeconds`
pub fn seconds_between(a: &str, b: &str) -> Option<i64> {
    let d = stamp_seconds(b)? - stamp_seconds(a)?;
    (d >= 0).then_some(d)
}

fn starts_with_word(msg: &str, words: &[&str]) -> bool {
    words.iter().any(|w| msg.strip_prefix(w).is_some_and(|r| r.starts_with(' ')))
}

/// `buildLogRuns`: 実行のまとまりにする（新しい順）。
pub fn build_runs(entries: &[Entry]) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    // cur / other は runs の添字
    let mut cur: Option<usize> = None;
    let mut other: Option<usize> = None;
    let mut n = 0u32;
    for e in entries {
        if e.msg.starts_with("処理開始 trigger=") {
            other = None;
            n += 1;
            runs.push(Run {
                kind: RunKind::Run,
                no: n,
                ts: e.ts.clone(),
                end: e.ts.clone(),
                trigger: kv(&e.msg, "trigger").unwrap_or_default(),
                job_count: kv(&e.msg, "jobs").and_then(|s| js_number(&s)).map_or(0, |v| v as u32),
                entries: vec![],
                jobs: vec![],
                state: "running".into(),
                variants: None,
                reason: None,
                settings: 0,
                issues: 0,
                failed: 0,
                rows: 0.0,
                seconds: None,
                key: String::new(),
            });
            cur = Some(runs.len() - 1);
        }
        let Some(ci) = cur else {
            let oi = match other {
                Some(i) => i,
                None => {
                    runs.push(Run {
                        kind: RunKind::Other,
                        no: 0,
                        ts: e.ts.clone(),
                        end: e.ts.clone(),
                        trigger: String::new(),
                        job_count: 0,
                        entries: vec![],
                        jobs: vec![],
                        state: "other".into(),
                        variants: None,
                        reason: None,
                        settings: 0,
                        issues: 0,
                        failed: 0,
                        rows: 0.0,
                        seconds: None,
                        key: String::new(),
                    });
                    other = Some(runs.len() - 1);
                    runs.len() - 1
                }
            };
            let o = &mut runs[oi];
            o.entries.push(e.clone());
            if !e.ts.is_empty() {
                o.end = e.ts.clone();
            }
            if e.msg.starts_with("設定保存 ") {
                o.settings += 1;
            }
            continue;
        };
        let r = &mut runs[ci];
        r.entries.push(e.clone());
        if !e.ts.is_empty() {
            r.end = e.ts.clone();
        }
        if let Some(job) = kv(&e.msg, "job") {
            const WORDS: [&str; 7] = [
                "PIPELINE",
                "WORKER_START",
                "VARIANTS_START",
                "PARALLEL_JOB_RESULT",
                "PARALLEL_JOB_ERROR",
                "JOB_RESULT",
                "LOCAL_JOB_FAILED",
            ];
            if starts_with_word(&e.msg, &WORDS) {
                let ji = match r.jobs.iter().position(|j| j.name == job) {
                    Some(i) => i,
                    None => {
                        r.jobs.push(Job { name: job.clone(), state: "running".into(), rows: None, elapsed: None, error: String::new() });
                        r.jobs.len() - 1
                    }
                };
                let j = &mut r.jobs[ji];
                if starts_with_word(&e.msg, &["PARALLEL_JOB_RESULT", "JOB_RESULT"]) {
                    j.state = "ok".into();
                    // Number(null) は 0（`rows=` が無いとき）
                    j.rows = match kv(&e.msg, "rows") {
                        None => Some(0.0),
                        Some(s) => js_number(&s),
                    };
                    j.elapsed = kv(&e.msg, "elapsed").and_then(|s| parse_float_prefix(&s));
                } else if starts_with_word(&e.msg, &["PARALLEL_JOB_ERROR", "LOCAL_JOB_FAILED"]) {
                    j.state = "ng".into();
                    j.elapsed = kv(&e.msg, "elapsed").and_then(|s| parse_float_prefix(&s)).filter(|v| *v != 0.0);
                    j.error = match e.msg.find("error=") {
                        Some(i) => e.msg[i + 6..].split('\n').next().unwrap_or("").to_string(),
                        None => e.msg.split('\n').next().unwrap_or("").to_string(),
                    };
                } else if starts_with_word(&e.msg, &["VARIANTS_START"]) {
                    let vs = kv(&e.msg, "values").unwrap_or_default();
                    r.variants = Some(if vs == "all" {
                        "すべて".to_string()
                    } else {
                        format!("{}値", vs.split(',').filter(|x| !x.is_empty()).count())
                    });
                }
            }
        }
        // 自分の結果を残せずに落ちたワーカー（DLL の異常終了など）は、親が残す終わりの行で失敗と分かる
        if starts_with_word(&e.msg, &["WORKER_END"]) && kv(&e.msg, "ok").as_deref() == Some("False") {
            if let Some(job) = kv(&e.msg, "job") {
                match r.jobs.iter_mut().find(|j| j.name == job) {
                    Some(j) if j.state == "running" => j.state = "ng".into(),
                    Some(_) => {}
                    None => r.jobs.push(Job { name: job, state: "ng".into(), rows: None, elapsed: None, error: String::new() }),
                }
            }
        }
        if e.msg.starts_with("正常終了") {
            r.state = "ok".into();
            cur = None;
        } else if let Some(rest) = e.msg.strip_prefix("RUN_CANCELLED ") {
            r.state = "cancelled".into();
            let rest = rest.strip_prefix("中断されました:").map_or(rest, str::trim_start);
            r.reason = Some(rest.split('\n').next().unwrap_or("").to_string());
            cur = None;
        } else if e.msg.starts_with("異常終了") {
            r.state = if e.msg.contains("中断") { "cancelled".into() } else { "ng".into() };
            let rest = match e.msg.strip_prefix("異常終了:") {
                Some(t) => t.trim_start(),
                None => e.msg.as_str(),
            };
            r.reason = Some(rest.split('\n').next().unwrap_or("").to_string());
            cur = None;
        }
    }
    let last_run = runs.iter().rposition(|r| r.kind == RunKind::Run);
    for (i, r) in runs.iter_mut().enumerate() {
        if r.kind == RunKind::Run && r.state == "running" && Some(i) != last_run {
            r.state = "stopped".into();
        }
        r.issues = r.entries.iter().filter(|e| is_issue(e)).count();
        r.failed = r.jobs.iter().filter(|j| j.state == "ng").count();
        if r.kind == RunKind::Run && r.state == "ng" && r.failed == 0 && r.jobs.len() == 1 {
            r.jobs[0].state = "ng".into();
        }
        r.rows = r.jobs.iter().map(|j| j.rows.unwrap_or(0.0)).sum();
        r.seconds = seconds_between(&r.ts, &r.end);
        let kind = if r.kind == RunKind::Run { "run" } else { "other" };
        r.key = format!("{}|{}|{}", r.ts, kind, r.entries.first().map_or("", |e| e.raw[0].as_str()));
    }
    runs.reverse();
    runs
}

/// `logRunTitle`
pub fn run_title(r: &Run) -> String {
    if r.kind == RunKind::Other {
        return if r.settings > 0 {
            format!("起動・設定の保存など（設定の保存 {}回）", r.settings)
        } else {
            "起動・設定の保存など".into()
        };
    }
    let names: Vec<&str> = r.jobs.iter().map(|j| j.name.as_str()).collect();
    match names.len() {
        1 => format!("{}{}", names[0], r.variants.as_ref().map_or(String::new(), |v| format!("（値ごと {v}）"))),
        0 => format!("{}件", if r.job_count > 0 { r.job_count.to_string() } else { "?".into() }),
        n => format!("{}件（{}{}）", n, names.iter().take(2).copied().collect::<Vec<_>>().join("・"), if n > 2 { " ほか" } else { "" }),
    }
}

/// `logRunState`: (色の名前, 字)。色の名前は Web の `.pill.is-…` と同じ（n・run・warn・ng・ok）。
pub fn run_state(r: &Run) -> (&'static str, String) {
    if r.kind == RunKind::Other {
        return ("n", "その他".into());
    }
    match r.state.as_str() {
        "running" => ("run", "実行中".into()),
        "stopped" => ("warn", "終わりの記録なし".into()),
        "cancelled" => ("warn", "中断".into()),
        _ if r.state == "ng" || r.failed > 0 => ("ng", if r.failed > 0 { format!("失敗 {}", r.failed) } else { "失敗".into() }),
        _ if r.issues > 0 => ("warn", "成功（注意あり）".into()),
        _ => ("ok", "成功".into()),
    }
}

/// `logKind`（行の種類。絞り込みの「種類」）
pub fn line_kind(line: &str) -> &'static str {
    let has = |ws: &[&str]| ws.iter().any(|w| line.contains(w));
    if has(&["[ERROR]", "異常終了", "FAILED", "失敗"]) {
        "error"
    } else if line.contains("設定保存") {
        "setting"
    } else if line.contains("COMMAND_QUEUE") {
        "queue"
    } else if has(&["PUBLISH_", "phase=publish"]) {
        "publish"
    } else if has(&[
        "STARTUP_PHASE",
        "STEP_END",
        "elapsed=",
        "SQLITE_",
        "INTERMEDIATE_VALIDATION",
        "PARALLEL_BATCH_END",
        "JOB_RESULT",
        "JOB_PROFILE",
        "RUN_ENVIRONMENT",
        "WORKER_READY",
    ]) {
        "performance"
    } else {
        "execution"
    }
}

/// `logLevel`
pub fn line_level(line: &str) -> &'static str {
    if line.contains("[ERROR]") {
        "error"
    } else if line.contains("[WARNING]") {
        "warning"
    } else {
        "info"
    }
}

/// JS の `toLocaleString()`（3 桁区切り。整数）。
pub fn thousands(v: f64) -> String {
    let n = v.round() as i64;
    let s = n.abs().to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    if n < 0 {
        out.insert(0, '-');
    }
    out
}

/// JS の `x.toFixed(1)`。ちょうど真ん中（2.25 など）は大きいほうへ丸める（Rust の `{:.1}` は偶数へ丸めるので、そのままは使えない）。
pub(crate) fn fixed1(v: f64) -> String {
    let neg = v < 0.0;
    // 2 進数の値の正確な 10 進展開（Rust は正確に出す）。小数 1 桁目の次の桁が 5 以上なら繰り上げる
    let exact = format!("{:.25}", v.abs());
    let (int, frac) = exact.split_once('.').unwrap_or((&exact, ""));
    let mut digits: Vec<u8> = format!("{int}{}", &frac[..1]).bytes().map(|b| b - b'0').collect();
    if frac.as_bytes().get(1).is_some_and(|d| *d >= b'5') {
        let mut i = digits.len();
        loop {
            if i == 0 {
                digits.insert(0, 1);
                break;
            }
            i -= 1;
            if digits[i] == 9 {
                digits[i] = 0;
            } else {
                digits[i] += 1;
                break;
            }
        }
    }
    let n = digits.len();
    let text: String = digits.iter().map(|d| char::from(b'0' + d)).collect();
    format!("{}{}.{}", if neg && text.bytes().any(|b| b != b'0') { "-" } else { "" }, &text[..n - 1], &text[n - 1..])
}

#[derive(Clone, Copy, Default)]
pub struct ReportParts {
    pub summary: bool,
    pub env: bool,
    pub issues: bool,
    pub full: bool,
}

/// `logReportText`。`env` は（見出し, 値）の並び（値が空の物は出さない）。
pub fn report_text(r: &Run, parts: ReportParts, env: Option<&[(String, String)]>, ctx: usize) -> String {
    let mut out: Vec<String> = Vec::new();
    let head = format!(
        "{} · {}{} · {}",
        if r.kind == RunKind::Run { format!("実行指令 {}", r.no) } else { "その他".into() },
        r.ts,
        if r.kind == RunKind::Run { format!(" · {}", trigger_name(&r.trigger)) } else { String::new() },
        run_title(r)
    );
    out.push(format!("■ {head}"));
    if parts.summary {
        let (_, state) = run_state(r);
        out.push(format!(
            "結果: {}{}{}{}",
            state,
            r.seconds.map_or(String::new(), |s| format!(" / {s}秒")),
            if r.rows > 0.0 { format!(" / {}行", thousands(r.rows)) } else { String::new() },
            r.reason.as_ref().filter(|x| !x.is_empty()).map_or(String::new(), |x| format!(" / 理由: {x}")),
        ));
        for j in &r.jobs {
            out.push(format!(
                "  - {}: {}{}{}{}",
                j.name,
                match j.state.as_str() {
                    "ok" => "成功",
                    "ng" => "失敗",
                    _ => "途中",
                },
                j.rows.map_or(String::new(), |v| format!(" {}行", thousands(v))),
                j.elapsed.map_or(String::new(), |v| format!(" {}秒", fixed1(v))),
                if j.error.is_empty() { String::new() } else { format!(" / {}", j.error) },
            ));
        }
    }
    if parts.env {
        if let Some(env) = env {
            out.push("■ 環境".into());
            for (k, v) in env.iter().filter(|(_, v)| !v.is_empty()) {
                out.push(format!("  {k}: {v}"));
            }
        }
    }
    if parts.issues {
        let idx: Vec<usize> = r.entries.iter().enumerate().filter(|(_, e)| is_issue(e)).map(|(i, _)| i).collect();
        let mut keep = std::collections::BTreeSet::new();
        for &i in &idx {
            for k in i.saturating_sub(ctx)..=(i + ctx).min(r.entries.len().saturating_sub(1)) {
                keep.insert(k);
            }
        }
        out.push(format!(
            "■ エラーと注意の行{}",
            if idx.is_empty() { "（ありません）".to_string() } else { format!("（{}件・前後{}行）", idx.len(), ctx) }
        ));
        let mut last: i64 = -2;
        for &k in &keep {
            if k as i64 != last + 1 && last >= 0 {
                out.push("  …".into());
            }
            out.extend(r.entries[k].raw.iter().cloned());
            last = k as i64;
        }
    }
    if parts.full {
        out.push("■ この実行のログの全文".into());
        out.extend(r.entries.iter().flat_map(|e| e.raw.iter().cloned()));
    }
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    /// JSON の数。整数で書ける物は整数にする（node の `JSON.stringify` の書き方と合わせる）
    fn num(v: f64) -> Value {
        if v.fract() == 0.0 && v.abs() < 1e15 {
            json!(v as i64)
        } else {
            json!(v)
        }
    }

    fn summary(r: &Run) -> Value {
        let (tone, label) = run_state(r);
        json!({
            "kind": if r.kind == RunKind::Run { "run" } else { "other" },
            "no": r.no, "ts": r.ts, "end": r.end, "trigger": r.trigger, "state": r.state,
            "failed": r.failed, "issues": r.issues, "rows": num(r.rows), "seconds": r.seconds,
            "variants": r.variants, "reason": r.reason.as_ref().filter(|x| !x.is_empty()), "key": r.key,
            "title": run_title(r), "tone": tone, "label": label,
            "trigger_name": if r.kind == RunKind::Run { json!(trigger_name(&r.trigger)) } else { Value::Null },
            "jobs": r.jobs.iter().map(|j| json!({"name": j.name, "state": j.state, "rows": j.rows.map(num), "elapsed": j.elapsed.map(num), "error": j.error})).collect::<Vec<_>>(),
            "entries": r.entries.iter().map(|e| {
                let line = e.raw.join("\n");
                json!([e.ts, e.ms, e.level, e.pid, e.msg, line_kind(&line), line_level(&line), is_issue(e)])
            }).collect::<Vec<_>>(),
        })
    }

    fn env_of(v: &Value) -> Vec<(String, String)> {
        v.as_object()
            .map_or(vec![], |o| o.iter().map(|(k, x)| (k.clone(), x.as_str().map_or_else(|| x.to_string(), str::to_string))).collect())
    }

    /// 凍結した期待値（node で `app.js` の logparse を動かした答え）と、Rust の答えが、同じログで一致する。
    #[test]
    fn rust_reads_the_logs_like_the_web_does() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/parity/gpui_logmodel.json");
        let golden: Value = serde_json::from_str(&std::fs::read_to_string(path).expect("期待値の置き場")).expect("JSON");
        let cases = golden["cases"].as_array().expect("cases");
        assert!(cases.len() >= 4, "試験のログが少なすぎる");
        for c in cases {
            let name = c["name"].as_str().unwrap_or("?");
            let runs = build_runs(&parse_entries(c["text"].as_str().expect("text")));
            let got: Vec<Value> = runs.iter().map(summary).collect();
            assert_eq!(Value::Array(got), c["runs"], "ログの読み解きが Web と違う: {name}");
            for (i, rep) in c["reports"].as_array().expect("reports").iter().enumerate() {
                let (ri, parts, env, ctx) = (
                    rep["run"].as_u64().unwrap_or(0) as usize,
                    ReportParts {
                        summary: rep["parts"]["summary"].as_bool().unwrap_or(false),
                        env: rep["parts"]["env"].as_bool().unwrap_or(false),
                        issues: rep["parts"]["issues"].as_bool().unwrap_or(false),
                        full: rep["parts"]["full"].as_bool().unwrap_or(false),
                    },
                    (!rep["env"].is_null()).then(|| env_of(&rep["env"])),
                    rep["ctx"].as_u64().unwrap_or(3) as usize,
                );
                let text = report_text(&runs[ri], parts, env.as_deref(), ctx);
                assert_eq!(text, rep["text"].as_str().unwrap_or(""), "報告用の文が Web と違う: {name} #{i}");
            }
        }
    }

    #[test]
    fn small_pieces_follow_the_web() {
        assert_eq!(trigger_name("schedule-batch:3"), "自動");
        assert_eq!(trigger_name(""), "不明");
        assert_eq!(trigger_name("custom"), "custom");
        assert_eq!(thousands(1234567.0), "1,234,567");
        assert_eq!(thousands(12.0), "12");
        assert_eq!(parse_float_prefix("149.88s"), Some(149.88));
        assert_eq!(
            (fixed1(2.25), fixed1(2.35), fixed1(0.04), fixed1(9.96), fixed1(0.0), fixed1(149.88)),
            ("2.3".into(), "2.4".into(), "0.0".into(), "10.0".into(), "0.0".into(), "149.9".into())
        );
        assert_eq!(parse_float_prefix("abc"), None);
        assert_eq!(kv("a job=x rows=3", "rows").as_deref(), Some("3"));
        assert_eq!(kv("xjob=1", "job"), None, "語の途中の `job=` は拾わない");
        assert_eq!(seconds_between("2026-10-11 07:40:12", "2026-10-11 07:42:42"), Some(150));
        assert_eq!(seconds_between("", "2026-10-11 07:42:42"), None);
    }

    #[test]
    fn continuation_lines_join_the_previous_entry() {
        let e = parse_entries("2026-10-11 06:00:01,123 [ERROR] [pid 9] 失敗\nTraceback\n  boom\n2026-10-11 06:00:02 [INFO] 次");
        assert_eq!(e.len(), 2);
        assert_eq!(e[0].raw.len(), 3);
        assert_eq!(e[0].msg, "失敗\nTraceback\n  boom");
        assert_eq!((e[0].ms.as_str(), e[0].pid.as_str()), ("123", "9"));
    }
}
