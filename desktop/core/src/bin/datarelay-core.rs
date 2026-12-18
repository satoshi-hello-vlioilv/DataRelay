//! 中身（Rust の側）を、窓なしで呼ぶ口。突き合わせの試験（tests/test_rust_parity.py）と移行の記録の見張り
//! （tests/test_route_plan.py）が使う。配る exe には入れない（窓は同じ部品をプロセスの中で直接呼ぶ）。
//!
//!   datarelay-core routes   … Rust が答えるルートを JSON の並び（"GET /api/version" など）で出す
//!   datarelay-core answer [--base <アプリの場所>]
//!                           … 標準入力の1行1件の問い合わせ {"method","path","query","body","headers"} に、
//!                             1行1件の答え {"status","headers","body"} で返す（本文は UTF-8 の文字。Rust が答えないルートは status 0）。
//!                             {"sleep": 秒} の行は、その秒だけ待って {"status":0,…,"slept":true} を返す（流している実行を進める間を作る）。
//!                             環境変数 DATARELAY_RUNNER=rust のときは、実行役を載せて裏の係（実行を流す・予定の巡回）も動かす
//!                             （ワーカーを動かす Python は DATARELAY_PYTHON、無ければ python3。ワーカーの置き場は DATARELAY_WORKER_ROOT、無ければ --base）
//!                             {"method":"TICK","path":"/defaults"} の行は、既定の設定の巡回（defaultsapply::tick）を 1 回流す（試験だけ）。
//!   datarelay-core init-settings [--base <アプリの場所>]
//!                           … 設定の手元の写しを使える形にそろえる（settings_init.rs。突き合わせの試験が Python の init_settings_db と比べる）
//!   datarelay-core shortcut-make <.lnk> <行き先> <作業フォルダー> / shortcut-target <.lnk>
//!                           … （Windows だけ）本物の .lnk を作る・行き先を読む。Python の WindowsShell との相互の読み書きの試験が使う
//!   datarelay-core jikki-check [--base <アプリの場所>] [--root <結果の置き場>] [--exe <ワーカーの代役>]
//!                           … 実機チェック（jikki.rs）。窓の `DataRelay.exe --jikki-check` と同じ物を窓なしで流す（試験が使う）。
//!                             `--exe` は、ワーカーを動かす実行ファイルの差し替え（失敗する状況を作る試験の代役。無ければこの exe 自身）
//!   datarelay-core call     … 標準入力の1行1件の問い {"fn","args"} に、{"ok","result"|"error"} で返す（関数ごとの突き合わせ。probe.rs）

use datarelay_core::{Ask, Core, ROUTES};
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::process::ExitCode;

fn main() -> ExitCode {
    match std::env::args().nth(1).as_deref() {
        Some("routes") => {
            let list: Vec<String> = ROUTES.iter().map(|(m, p, _)| format!("{m} {p}")).collect();
            println!("{}", json!(list));
            ExitCode::SUCCESS
        }
        Some("answer") => answer(),
        Some("call") => call(),
        Some("init-settings") => init_settings(),
        Some("jikki-check") => jikki_check(),
        Some("--navi-worker") => {
            ExitCode::from(datarelay_core::inspectrun::worker_main(std::path::Path::new(&std::env::args().nth(2).unwrap_or_default())) as u8)
        }
        #[cfg(windows)]
        Some("shortcut-make") => {
            let a: Vec<String> = std::env::args().collect();
            match datarelay_core::shortcut::probe_make(a[2].as_ref(), a[3].as_ref(), a[4].as_ref()) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("{e}");
                    ExitCode::FAILURE
                }
            }
        }
        #[cfg(windows)]
        Some("shortcut-target") => {
            println!("{}", datarelay_core::shortcut::probe_target(std::env::args().nth(2).unwrap_or_default().as_ref()));
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("使い方: datarelay-core routes | answer | call");
            ExitCode::from(2)
        }
    }
}

fn jikki_check() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(2).collect();
    let base: std::path::PathBuf =
        args.iter().position(|a| a == "--base").and_then(|i| args.get(i + 1)).map_or_else(|| ".".into(), Into::into);
    let core = Core::with_program(&base);
    let exe: std::path::PathBuf = match args.iter().position(|a| a == "--exe").and_then(|i| args.get(i + 1)) {
        Some(p) => p.into(),
        None => std::env::current_exe().unwrap_or_default(),
    };
    ExitCode::from(datarelay_core::jikki::main(&core, &base, &exe, &args, false) as u8)
}

fn init_settings() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let core = match args.iter().position(|a| a == "--base").and_then(|i| args.get(i + 1)) {
        Some(base) => Core::with_program(std::path::Path::new(base)),
        None => Core::new(),
    };
    match if datarelay_core::settings_init::ensure(&core) { Ok(()) } else { Err("設定の写しを整えられません".to_string()) } {
        Ok(()) => {
            core.settle_writes("exit"); // Python も終わるときに、書き戻していない変更をマスターへ書き戻す
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

fn answer() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let mut core = match args.iter().position(|a| a == "--base").and_then(|i| args.get(i + 1)) {
        Some(base) => Core::with_program(std::path::Path::new(base)),
        None => Core::new(),
    };
    // 試験だけ: いまの日時を決め打ちにする（2026-11-01T09:05:07.123456 の形。Python の側も同じ日時にして比べる）
    if let Ok(t) = std::env::var("DATARELAY_FIXED_NOW") {
        core.fixed_now = chrono::NaiveDateTime::parse_from_str(&t, "%Y-%m-%dT%H:%M:%S%.f").ok();
    }
    let core = std::sync::Arc::new(core);
    core.bind();
    // 実行役を載せる（窓と同じ組み立て）
    let background = (std::env::var("DATARELAY_RUNNER").is_ok_and(|v| v.eq_ignore_ascii_case("rust"))).then(|| {
        let base = args.iter().position(|a| a == "--base").and_then(|i| args.get(i + 1)).cloned().unwrap_or_else(|| ".".into());
        let env = datarelay_core::runner::Env {
            python: std::env::var_os("DATARELAY_PYTHON").map(Into::into).unwrap_or_else(|| "python3".into()),
            // ワーカー（lib/api_worker.py）のあるアプリの場所。試験は偽のワーカーの置き場を指す
            program_root: std::env::var_os("DATARELAY_WORKER_ROOT").map(Into::into).unwrap_or_else(|| base.clone().into()),
            work: datarelay_core::paths::local_root().join("work"),
            tick: std::time::Duration::from_millis(100),
        };
        let runner = datarelay_core::runner::Runner::new(&format!("{}-web", datarelay_core::version::version()), env);
        core.set_runner(runner.clone());
        (runner.clone(), runner.spawn_background(core.clone()))
    });
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { return ExitCode::FAILURE };
        if line.trim().is_empty() {
            continue;
        }
        let q: Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("問い合わせを読めません: {e}");
                return ExitCode::FAILURE;
            }
        };
        if let Some(secs) = q.get("sleep").and_then(Value::as_f64) {
            std::thread::sleep(std::time::Duration::from_secs_f64(secs.clamp(0.0, 120.0)));
            if writeln!(out, "{}", json!({"status": 0, "headers": [], "body": "", "slept": true})).and_then(|_| out.flush()).is_err() {
                return ExitCode::FAILURE;
            }
            continue;
        }
        let s = |k: &str| q.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        let (method, path, query, body) = (s("method"), s("path"), s("query"), s("body"));
        // headers: {"Content-Type": "application/json"} の形（無ければ空）
        let headers: Vec<(String, String)> = q
            .get("headers")
            .and_then(Value::as_object)
            .map(|m| m.iter().map(|(k, v)| (k.clone(), v.as_str().unwrap_or("").to_string())).collect())
            .unwrap_or_default();
        // 文字でない本文（ZIP など）は body_b64 で受ける（試験だけ）
        let raw: Vec<u8> = match q.get("body_b64").and_then(Value::as_str) {
            Some(t) => unb64(t),
            None => body.into_bytes(),
        };
        // 試験だけ: 既定の設定の巡回（窓は起動の直後と配る版を読み直すたびに回す）を 1 回流す
        if method == "TICK" && path == "/defaults" {
            datarelay_core::defaultsapply::tick(&core);
            if writeln!(out, "{}", json!({"status": 200, "headers": [], "body": "{}"})).and_then(|_| out.flush()).is_err() {
                return ExitCode::FAILURE;
            }
            continue;
        }
        let ask = Ask { method: &method, path: &path, query: &query, headers, body: &raw };
        let reply = match core.handle(&ask) {
            Some(r) => {
                json!({"status": r.status, "headers": r.headers, "body": String::from_utf8_lossy(&r.body), "body_b64": b64(&r.body)})
            }
            None => json!({"status": 0, "headers": [], "body": ""}),
        };
        if writeln!(out, "{reply}").and_then(|_| out.flush()).is_err() {
            return ExitCode::FAILURE;
        }
    }
    // 実行役は、先に後始末して止める
    if let Some((runner, bg)) = background {
        runner.prepare_exit(&core, 15.0);
        bg.join();
    }
    // 保存のあとの裏の書き戻しを待ってから終わる（試験がマスターを確かめられるように）
    core.settle_writes("answer-end");
    ExitCode::SUCCESS
}

fn call() -> ExitCode {
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { return ExitCode::FAILURE };
        if line.trim().is_empty() {
            continue;
        }
        let q: Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("問いを読めません: {e}");
                return ExitCode::FAILURE;
            }
        };
        let reply = match datarelay_core::probe::call(q["fn"].as_str().unwrap_or(""), &q["args"]) {
            Ok(v) => json!({"ok": true, "result": v}),
            Err(e) => json!({"ok": false, "error": e}),
        };
        if writeln!(out, "{reply}").and_then(|_| out.flush()).is_err() {
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}

/// 試験のために、本文のバイト列を base64 で添える（ZIP など、文字でない本文を比べるため）。
fn unb64(text: &str) -> Vec<u8> {
    let val = |c: u8| match c {
        b'A'..=b'Z' => Some(c - b'A'),
        b'a'..=b'z' => Some(c - b'a' + 26),
        b'0'..=b'9' => Some(c - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    };
    let (mut out, mut acc, mut bits) = (Vec::new(), 0u32, 0u32);
    for v in text.bytes().filter_map(val) {
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    out
}

fn b64(data: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = c.iter().enumerate().fold(0u32, |acc, (i, &b)| acc | (u32::from(b) << (16 - 8 * i)));
        for i in 0..4 {
            out.push(if i <= c.len() { A[((n >> (18 - 6 * i)) & 63) as usize] as char } else { '=' });
        }
    }
    out
}
