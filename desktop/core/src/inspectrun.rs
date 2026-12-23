//! RNE を開いて中身を読み取る作業を、別のプロセスで動かす（段 N3b-2。lib/api_worker.py の `inspect` と app.open_api_catalog に当たる）。
//!
//! DLL は外部のネイティブコードで、読み取り中の異常は例外にならずプロセスごと落ちる。本体と同じプロセスで動かすと画面まで巻き添えになるため、
//! 親（`run_inspect_worker`）は自分と同じ実行ファイルを `--navi-worker <payload.json>` で起こし、結果をファイルで受け取る。
//! 渡す中身（payload.json）にパスワードは書かない。子が自分で置き場から読む（Python のワーカーと同じ）。
use crate::inspect::{self, Ask};
use crate::navi::{Codec, Navi};
use crate::periodrun;
use crate::routes::Core;
use crate::{config, naviscan as ns, paths, pyish, secret};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const NO_LOGIN_MESSAGE: &str =
    "Navigator の接続情報が登録されていません。共通設定 →「接続」の「Navigator の接続情報」で登録してください";

fn text(v: Option<&Value>) -> String {
    pyish::text_or_empty(v)
}

/// 設定の symnavim.conf の実体（在れば）（legacy_conf_path）。
fn legacy_conf_path(core: &Core, cfg: &Map<String, Value>) -> Option<PathBuf> {
    let raw = text(cfg.get("symnavim_conf"));
    let raw = pyish::strip(&raw);
    if raw.is_empty() {
        return None;
    }
    let p = PathBuf::from(core.bases()?.resolve_path(Some(raw), None));
    p.is_file().then_some(p)
}

/// 接続情報と、その出どころ（'vault'＝このPCの置き場・'conf'＝設定の symnavim.conf）（navi_connection）。無ければ None。
pub fn navi_connection(core: &Core, cfg: &Map<String, Value>) -> Result<Option<(Value, &'static str)>, String> {
    let vault = secret::Vault::default_for(&paths::local_root());
    if let Some(d) = vault.load().map_err(|e| e.to_string())?.filter(pyish::truthy) {
        return Ok(Some((d, "vault")));
    }
    match legacy_conf_path(core, cfg) {
        Some(p) => Ok(Some((Value::Object(secret::read_conf(&p).map_err(|e| e.to_string())?), "conf"))),
        None => Ok(None),
    }
}

/// Navigator のセッションを開く (利用者ID, パスワード, サーバー)（navi_login）。
pub fn navi_login(core: &Core, cfg: &Map<String, Value>) -> Result<(String, String, String), String> {
    let (d, _) = navi_connection(core, cfg)?.ok_or_else(|| NO_LOGIN_MESSAGE.to_string())?;
    let get = |k: &str| d.get(k).map(pyish::py_str).ok_or_else(|| format!("'{k}'"));
    Ok((get("user")?, get("password")?, get("server")?))
}

/// DLL へ渡す文字の符号化。製品は OS の ANSI（日本語の Windows では cp932・Python の mbcs と同じ）。
/// 試験だけ `NAVI_TEST_CODEPAGE=cp932` で cp932 に固定する（CI の Windows は英語版で cp1252 のため、日本語の名前が化ける。NAVI_SECRET_FILE と同じ流儀）。
fn codec() -> Codec {
    match std::env::var("NAVI_TEST_CODEPAGE").as_deref() {
        Ok("cp932") => Codec::CP932,
        _ => Codec::ANSI,
    }
}

/// 読み込めた DLL と、候補を試した記録（NavigatorApi.attempts）。
pub struct Opened {
    pub navi: Navi,
    pub attempts: Vec<Value>,
}

/// SymNaviA.dll を探して読み込む（NavigatorApi.__init__ の探し方）。候補は読み込む優先順に並べ、断る・bit 数が違う・無い物は飛ばす。
/// 1 つも読み込めなければ、必要な条件と探した範囲、飛ばした理由を並べた文で失敗する。
pub fn open_navi(core: &Core, cfg: &Map<String, Value>) -> Result<Navi, String> {
    open_navi_traced(core, cfg).map(|o| o.navi).map_err(|e| e.0)
}

/// `open_navi` と同じ探し方で、候補ごとの結果（attempts）も返す。失敗でも、そこまでの記録を添える。
pub fn open_navi_traced(core: &Core, cfg: &Map<String, Value>) -> Result<Opened, (String, Vec<Value>)> {
    let mut attempts: Vec<Value> = Vec::new();
    let fail = |m: String, a: &Vec<Value>| (m, a.clone());
    let bases = core.bases().ok_or_else(|| fail("基準になる場所が分かりません".into(), &attempts))?;
    let program = core.program_root().ok_or_else(|| fail("アプリの場所が分かりません".into(), &attempts))?.to_path_buf();
    let configured = text(cfg.get("navigator_api_dll"));
    let configured = (!configured.is_empty()).then(|| bases.resolve_path(Some(&configured), None));
    let extra = [program.join("Config").join("NAVIAP"), program.join("NAVIAP")];
    let roots: Vec<String> =
        crate::navidiag::search_roots(core, cfg).map_err(|_| fail("DLL を探す範囲を決められません".into(), &attempts))?;
    let root_paths: Vec<PathBuf> = roots.iter().map(PathBuf::from).collect();
    let pybits = ns::process_bits();
    let mut errors: Vec<String> = Vec::new();
    for cand in ns::candidate_dlls(configured.as_deref(), &extra, false, None, Some(&root_paths)) {
        let shown = ns::path_text(&cand);
        let refusal = ns::dll_refusal(&shown);
        if !refusal.is_empty() {
            attempts.push(json!({"path": shown, "exists": Value::Null, "dll_bits": Value::Null, "python_bits": pybits, "result": "refused", "error": refusal}));
            errors.push(format!("{shown}: {refusal}"));
            continue;
        }
        let bits = if cand.is_file() { ns::pe_bits(&cand) } else { None };
        if let Some(b) = bits.filter(|b| *b != pybits) {
            attempts.push(json!({"path": shown, "exists": true, "dll_bits": b, "python_bits": pybits, "result": "bit_mismatch"}));
            errors.push(format!("{shown}: DLL={b}bit / Python={pybits}bit のため対象外"));
            continue;
        }
        if cand.is_absolute() && !cand.is_file() {
            attempts.push(json!({"path": shown, "exists": false, "dll_bits": Value::Null, "python_bits": pybits, "result": "not_found"}));
            errors.push(format!("{shown}: ファイルがありません"));
            continue;
        }
        match Navi::load(&cand) {
            Ok(n) => {
                attempts
                    .push(json!({"path": shown, "exists": cand.is_file(), "dll_bits": bits, "python_bits": pybits, "result": "loaded"}));
                return Ok(Opened { navi: n.with_encoding(codec()), attempts });
            }
            Err(e) => {
                let mut detail = e.to_string();
                if cand.is_file() {
                    let vc = ns::missing_vc_runtime();
                    detail = if vc.is_empty() {
                        format!("{detail} / DLL自体は存在します。同一フォルダー内の依存DLLを確認してください")
                    } else {
                        format!(
                            "{detail} / DLL自体は存在します。Visual C++ 再頒布可能パッケージ({pybits}bit)が見つかりません: {}",
                            vc.join(", ")
                        )
                    };
                }
                detail = format!("{detail} [{}]", crate::navi::load_context());
                attempts.push(json!({"path": shown, "exists": cand.is_file(), "dll_bits": bits, "python_bits": pybits, "result": "load_error", "error": detail}));
                errors.push(format!("{shown}: {detail}"));
            }
        }
    }
    let req = ns::dll_requirement(Some(&program), Some(&roots));
    let root_list = req["search_roots"].as_array().map(|a| a.iter().map(pyish::py_str).collect::<Vec<_>>().join(" , ")).unwrap_or_default();
    let mut hint = format!(
        "必要: {}bit版{}/ 探した範囲: {}",
        req["required_bits"].as_i64().unwrap_or(0),
        ns::DLL_FILE_NAME,
        if root_list.is_empty() { "(なし)".to_string() } else { root_list }
    );
    let missing: Vec<String> = req["runtime_missing"].as_array().map(|a| a.iter().map(pyish::py_str).collect()).unwrap_or_default();
    if !missing.is_empty() {
        hint.push_str(&format!(" / Visual C++ ランタイム不足: {}", missing.join(", ")));
    }
    Err((format!("SymNaviA.dllを読み込めません。{hint} | {}", errors.join(" | ")), attempts))
}

/// セッションを開き、データソースへ接続し、RNE を読み込む（open_api_catalog）。呼び出し側で閉じること。
pub fn open_api_catalog(core: &Core, cfg: &Map<String, Value>, rne_path: &str) -> Result<(Navi, i32), String> {
    let (user, password, server) = navi_login(core, cfg)?;
    let mut api = open_navi(core, cfg)?;
    api.open_session(&user, &password, &server).map_err(|e| e.to_string())?;
    let conn = navi_connection(core, cfg)?;
    for profile in inspect::data_source_profiles(conn.as_ref().map(|(d, _)| d), &user, &password) {
        api.connect_data_source(&profile).map_err(|e| e.to_string())?;
    }
    let rne = PathBuf::from(rne_path);
    let prev = std::env::current_dir().ok();
    if let Some(parent) = rne.parent().filter(|p| !p.as_os_str().is_empty()) {
        let _ = std::env::set_current_dir(parent);
    }
    let opened = api.open_catalog(&std::fs::canonicalize(&rne).unwrap_or(rne.clone()));
    if let Some(p) = prev {
        let _ = std::env::set_current_dir(p);
    }
    let (handle, _) = opened.map_err(|e| e.to_string())?;
    Ok((api, handle))
}

/// 転送せずに問い合わせだけを実行し、サーバー側で結果を作るのにかかる時間を測る。通常の実行との差が、受信に費やされている時間になる。
/// 期間指定が有効なら当ててから測る（当てられなければ、違う期間の時間を測らないよう失敗にする）。
fn measure_deferred(
    core: &Core,
    api: &Navi,
    h: i32,
    job: &Map<String, Value>,
    cfg: &Map<String, Value>,
    log: &mut Vec<String>,
) -> Result<Value, String> {
    const LINE: &str = "内訳";
    let conds = config::rne_path(core, job, cfg).and_then(|rp| crate::rnelayout::read_conditions(&rp));
    let mut spec = periodrun::apply_dynamic_period(api, h, job, core.now(), conds.as_deref(), LINE, log).map_err(periodrun::error_text)?;
    periodrun::ensure_period_before_execute(api, spec.as_mut(), LINE, log).map_err(periodrun::error_text)?;
    let (rows, secs) = api.execute_deferred(h).map_err(|e| e.to_string())?;
    api.terminate_download(h);
    Ok(json!({"rows": rows, "execute_seconds": crate::splitmodel::round_n(secs, 2)}))
}

/// 子の中身（process_catalog_inspect）。→ {ok, error?, elapsed, …}。ログの行は `log` へ溜める。
pub fn process_catalog_inspect(
    core: &Core,
    job: &Map<String, Value>,
    cfg: &Map<String, Value>,
    want: &[String],
    log: &mut Vec<String>,
) -> Map<String, Value> {
    let started = Instant::now();
    let want: Vec<String> = if want.is_empty() { vec!["points".into(), "items".into()] } else { want.to_vec() };
    let read_names = job.get("_read_names").is_none_or(pyish::truthy);
    let known: Vec<String> =
        job.get("_known_columns").and_then(Value::as_array).map(|a| a.iter().map(pyish::py_str).collect()).unwrap_or_default();
    // `int((cfg.get('settings') or {}).get('row_axis_category_limit',8000) or 8000)`。数でも、数の字でも読む。読めない字は Python と同じ ValueError の文で失敗にする
    let limit: Result<i64, String> = {
        let s = cfg.get("settings").and_then(Value::as_object);
        match s.and_then(|s| s.get("row_axis_category_limit")) {
            Some(v) if pyish::truthy(v) => match v {
                Value::String(t) => match pyish::parse_int(t) {
                    Ok(Some(n)) => Ok(n),
                    Ok(None) => Err(format!("invalid literal for int() with base 10: {}", pyish::py_repr(v))),
                    Err(_) => Ok(8000),
                },
                _ => pyish::int_or(Some(v), 8000).map_err(|_| "Python int too large to convert to C long".to_string()),
            },
            _ => Ok(8000),
        }
    };
    let elapsed = |t: Instant| (t.elapsed().as_secs_f64() * 100.0).round() / 100.0;
    let mut run = || -> Result<Map<String, Value>, String> {
        let rne = config::rne_path(core, job, cfg).ok_or("RNEの場所を決められません")?;
        let (mut api, h) = open_api_catalog(core, cfg, &rne)?;
        // 上限の読み違いも、開いたあとの失敗として扱う（Python は finally で必ず閉じる）
        let got = match if want.iter().any(|w| w == "axis_values") { limit.clone() } else { Ok(8000) } {
            Ok(limit) => inspect::catalog_inspect(&api, h, &Ask { want: &want, known: &known, read_names, axis: job.get("_axis"), limit }),
            Err(e) => Err(crate::navi::Fail::Other(e)),
        };
        let mut done = got.map_err(|e| e.to_string());
        // 値ごとの件数（出てきた値を数える）は、開いたカタログでそのまま問い合わせる（閉じる前に）
        if let (Ok(d), true) = (&mut done, want.iter().any(|w| w == "variant_count")) {
            match crate::variantscount::count_variant_values(core, &api, h, job, cfg, log) {
                Ok(v) => {
                    d.out.insert("variant_count".into(), v);
                }
                Err(e) => done = Err(e),
            }
        }
        if let (Ok(d), true) = (&mut done, want.iter().any(|w| w == "timing")) {
            match measure_deferred(core, &api, h, job, cfg, log) {
                Ok(v) => {
                    d.out.insert("deferred".into(), v);
                }
                Err(e) => done = Err(e),
            }
        }
        api.close_catalog();
        api.close_session();
        let done = done?;
        log.extend(done.log);
        Ok(done.out)
    };
    match run() {
        Ok(mut out) => {
            out.insert("ok".into(), json!(true));
            out.insert("elapsed".into(), json!(elapsed(started)));
            out
        }
        Err(e) => {
            let mut m = Map::new();
            m.insert("ok".into(), json!(false));
            m.insert("error".into(), json!(e));
            m.insert("elapsed".into(), json!(elapsed(started)));
            m
        }
    }
}

pub(crate) fn write_atomic(path: &Path, v: &Value) -> std::io::Result<()> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec(v)?)?;
    std::fs::rename(&tmp, path)
}

/// 子の入り口（`--navi-worker <payload.json>`）。結果は環境変数 NAVI_WORKER_RESULT の場所へ書く。終了コードは成功 0・失敗 2。
pub fn worker_main(payload_path: &Path) -> i32 {
    let result_path = std::env::var_os("NAVI_WORKER_RESULT").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("worker_result.json"));
    let fail = |msg: String| {
        let _ = write_atomic(&result_path, &json!({"ok": false, "job": "", "error": msg}));
        2
    };
    let payload: Value = match std::fs::read_to_string(payload_path)
        .map_err(|e| e.to_string())
        .and_then(|t| serde_json::from_str(&t).map_err(|e| e.to_string()))
    {
        Ok(v) => v,
        Err(e) => return fail(e),
    };
    #[allow(unused_mut)]
    let mut core = match payload.get("program").and_then(Value::as_str) {
        Some(p) => Core::with_program(Path::new(p)),
        None => Core::new(),
    };
    // 試験だけ: いまの日時を決め打ちにする（Python の側も同じ日時にして比べる）
    if let Ok(t) = std::env::var("DATARELAY_FIXED_NOW") {
        core.fixed_now = chrono::NaiveDateTime::parse_from_str(&t, "%Y-%m-%dT%H:%M:%S%.f").ok();
    }
    let obj = |k: &str| payload.get(k).and_then(Value::as_object).cloned().unwrap_or_default();
    // 診断の道は、DLL を読み込む前に分ける（lib/api_worker.py と同じ順: diag → inspect → split_part → query_inputs → job）
    if payload.get("diag").is_some_and(pyish::truthy) {
        return crate::diagworker::main(&core, &payload, &result_path);
    }
    if let Some(sp) = payload.get("split_part").filter(|v| pyish::truthy(v)) {
        return split_part_main(&core, &payload, sp, &result_path);
    }
    if payload.get("query_inputs").is_some_and(pyish::truthy) && payload.get("inspect").is_none() {
        return crate::queryinputs::main(&core, &payload, &result_path);
    }
    // 手元のファイルから作る対象 1 件（lib/api_worker.py の `local`）
    if let Some(lc) = payload.get("local").filter(|v| pyish::truthy(v)) {
        return local_main(&core, &payload, lc, &result_path);
    }
    // 対象 1 件の実行（lib/api_worker.py の既定の道。job_index・dde_work・backup が付く）
    if payload.get("job_index").is_some() && payload.get("dde_work").is_some() && payload.get("inspect").is_none() {
        return job_main(&core, &payload, &result_path);
    }
    let Some(insp) = payload.get("inspect").filter(|v| pyish::truthy(v)) else {
        return fail("この入り口が受け持つ種類の作業ではありません".into());
    };
    let want: Vec<String> = insp.get("want").and_then(Value::as_array).map(|a| a.iter().map(pyish::py_str).collect()).unwrap_or_default();
    let mut log = Vec::new();
    let out = process_catalog_inspect(&core, &obj("job"), &obj("cfg"), &want, &mut log);
    for line in &log {
        core.log(line);
    }
    let ok = out.get("ok").is_some_and(pyish::truthy);
    let _ = write_atomic(&result_path, &Value::Object(out));
    if ok {
        0
    } else {
        2
    }
}

/// 対象 1 件の実行（lib/api_worker.py の既定の道）。→ 終了コード（成功 0・失敗 2）。
/// 公開の猶予は、試験のために環境変数 DATARELAY_PUBLISH_GRACE（秒）で変えられる。
fn job_main(core: &Core, payload: &Value, result_path: &Path) -> i32 {
    let obj = |k: &str| payload.get(k).and_then(Value::as_object).cloned().unwrap_or_default();
    let (job, cfg) = (obj("job"), obj("cfg"));
    let path = |k: &str| PathBuf::from(pyish::text_or_empty(payload.get(k)));
    let int = |k: &str, d: i64| payload.get(k).and_then(Value::as_i64).unwrap_or(d);
    let mut timing = crate::publish::Timing::default();
    if let Some(g) = std::env::var("DATARELAY_PUBLISH_GRACE").ok().and_then(|v| v.parse::<f64>().ok()) {
        timing.grace = g;
    }
    let mut log = Vec::new();
    let out = match crate::jobrun::eligible(&job, &cfg) {
        Err(why) => {
            let mut m = Map::new();
            m.insert("ok".into(), json!(false));
            m.insert("job".into(), json!(pyish::text_or_empty(job.get("name"))));
            m.insert("error".into(), json!(format!("この対象は Rust のワーカーでは取れません（{why}）")));
            m
        }
        Ok(()) => {
            let (work, backup) = (path("dde_work"), path("backup"));
            let run = crate::jobrun::Run {
                core,
                job: &job,
                cfg: &cfg,
                job_index: int("job_index", 1),
                total_jobs: int("total_jobs", 1),
                work: &work,
                backup: &backup,
                now: core.now(),
                timing,
                line: "ライン 1".into(),
                exe: std::env::current_exe().ok(),
            };
            crate::jobrun::process(&run, &mut log)
        }
    };
    for line in &log {
        core.log(line);
    }
    let ok = out.get("ok").is_some_and(pyish::truthy);
    let _ = write_atomic(result_path, &Value::Object(out));
    if ok {
        0
    } else {
        2
    }
}

/// 手元のファイルから作る対象 1 件（lib/api_worker.py の `local`）。→ 終了コード（成功 0・失敗 2）。
fn local_main(core: &Core, payload: &Value, lc: &Value, result_path: &Path) -> i32 {
    let obj = |k: &str| payload.get(k).and_then(Value::as_object).cloned().unwrap_or_default();
    let (job, cfg) = (obj("job"), obj("cfg"));
    let path = |k: &str| PathBuf::from(pyish::text_or_empty(payload.get(k)));
    let int = |k: &str, d: i64| payload.get(k).and_then(Value::as_i64).unwrap_or(d);
    let mut timing = crate::publish::Timing::default();
    if let Some(g) = std::env::var("DATARELAY_PUBLISH_GRACE").ok().and_then(|v| v.parse::<f64>().ok()) {
        timing.grace = g;
    }
    let mut log = Vec::new();
    let out = match crate::localrun::route(&job) {
        Err(why) => {
            let mut m = Map::new();
            m.insert("ok".into(), json!(false));
            m.insert("job".into(), json!(pyish::text_or_empty(job.get("name"))));
            m.insert("error".into(), json!(format!("この対象は Rust のワーカーでは取れません（{why}）")));
            m
        }
        Ok(()) => {
            let (work, backup) = (path("work"), path("backup"));
            let run = crate::localrun::Run {
                core,
                job: &job,
                cfg: &cfg,
                job_index: int("job_index", 1),
                total_jobs: int("total_jobs", 1),
                work: &work,
                backup: &backup,
                now: core.now(),
                timing,
                line: "ライン 1".into(),
                waited: lc.get("held").and_then(|h| h.get("waited")).and_then(Value::as_f64),
            };
            crate::localrun::process(&run, &mut log)
        }
    };
    for line in &log {
        core.log(line);
    }
    let ok = out.get("ok").is_some_and(pyish::truthy);
    let _ = write_atomic(result_path, &Value::Object(out));
    if ok {
        0
    } else {
        2
    }
}

/// 分割の 1 パート（lib/api_worker.py の `split_part`）。→ 終了コード（成功 0・失敗 2）。
fn split_part_main(core: &Core, payload: &Value, sp: &Value, result_path: &Path) -> i32 {
    let obj = |k: &str| payload.get(k).and_then(Value::as_object).cloned().unwrap_or_default();
    let drop: Vec<String> = sp.get("drop").and_then(Value::as_array).map(|a| a.iter().map(pyish::py_str).collect()).unwrap_or_default();
    let out_csv = PathBuf::from(pyish::text_or_empty(sp.get("out_csv")));
    let label = pyish::text_or_empty(sp.get("label"));
    let mut log = Vec::new();
    let part = crate::splitpart::Part {
        out_csv: &out_csv,
        drop: &drop,
        label: &label,
        row_condition: sp.get("row").and_then(Value::as_object).filter(|m| !m.is_empty()),
        row_axis: sp.get("row_axis").filter(|v| pyish::truthy(v)),
    };
    let out = crate::splitpart::process_split_part(core, &obj("job"), &obj("cfg"), &part, &mut log);
    for line in &log {
        core.log(line);
    }
    let ok = out.get("ok").is_some_and(pyish::truthy);
    let _ = write_atomic(result_path, &Value::Object(out));
    if ok {
        0
    } else {
        2
    }
}

/// 読み取りを別のプロセスで行う（run_inspect_worker）。`exe` は `--navi-worker` を受け付ける実行ファイル。
/// 結果を書く前に落ちたとき（DLL の異常終了）は、名前の読み取りが原因のことがあるので、一度だけ名前なしでやり直す。
pub fn run_inspect_worker(
    core: &Core,
    exe: &Path,
    job: &Map<String, Value>,
    cfg: &Map<String, Value>,
    want: &[String],
    timeout: Duration,
) -> Map<String, Value> {
    let mut job = job.clone();
    loop {
        let work = paths::local_root().join("runtime").join(format!("inspect_{:08x}", rand_tag()));
        let _ = std::fs::create_dir_all(&work);
        let result = (|| -> Map<String, Value> {
            let payload = json!({"job": job, "cfg": cfg, "inspect": {"want": want}, "program": core.program_root().map(|p| p.to_string_lossy().to_string())});
            let pp = work.join("payload.json");
            let rp = work.join("result.json");
            if let Err(e) = std::fs::write(&pp, payload.to_string()) {
                return err_map(&format!("読み取りの準備に失敗しました: {e}"), false, None);
            }
            let mut cmd = std::process::Command::new(exe);
            cmd.arg("--navi-worker").arg(&pp).env("NAVI_WORKER_RESULT", &rp).env("NAVI_WORKER_LINE", "調査");
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x0800_0000);
            }
            let mut child = match cmd.spawn() {
                Ok(c) => c,
                Err(e) => return err_map(&format!("読み取りのプロセスを起こせません: {e}"), false, None),
            };
            let start = Instant::now();
            let code = loop {
                match child.try_wait() {
                    Ok(Some(s)) => break s.code(),
                    Ok(None) if start.elapsed() >= timeout => {
                        let _ = child.kill();
                        let _ = child.wait();
                        core.log(&format!("INSPECT_WORKER_TIMEOUT job={} timeout={}s", text(job.get("name")), timeout.as_secs()));
                        return err_map(&format!("読み取りが{}秒を超えたため中止しました", timeout.as_secs()), false, None);
                    }
                    Ok(None) => std::thread::sleep(Duration::from_millis(50)),
                    Err(_) => break None,
                }
            };
            let res =
                std::fs::read_to_string(&rp).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).and_then(|v| v.as_object().cloned());
            core.log(&format!(
                "INSPECT_WORKER job={} returncode={} ok={} read_names={} elapsed={:.2}s",
                text(job.get("name")),
                code.map_or("None".to_string(), |c| c.to_string()),
                res.as_ref().is_some_and(|r| r.get("ok").is_some_and(pyish::truthy)),
                if job.get("_read_names").is_none_or(pyish::truthy) { "True" } else { "False" },
                start.elapsed().as_secs_f64()
            ));
            match res {
                Some(mut r) => {
                    if !job.get("_read_names").is_none_or(pyish::truthy) {
                        r.insert("names_skipped".into(), json!(true));
                    }
                    r
                }
                None => {
                    let mut m = err_map(
                        &format!(
                            "RNEの読み取り中に読み取りプロセスが異常終了しました（終了コード {}）。このRNEでは読み取りを行えません。通常の実行には影響しません。",
                            code.map_or("None".to_string(), |c| c.to_string())
                        ),
                        true,
                        code,
                    );
                    m.insert("retry".into(), json!(true));
                    m
                }
            }
        })();
        let _ = std::fs::remove_dir_all(&work);
        let mut result = result;
        if result.remove("retry").is_some() && job.get("_read_names").is_none_or(pyish::truthy) {
            core.log(&format!(
                "INSPECT_WORKER_RETRY_WITHOUT_NAMES job={} returncode={}",
                text(job.get("name")),
                result.get("returncode").map_or("None".into(), pyish::py_str)
            ));
            job.insert("_read_names".into(), json!(false));
            continue;
        }
        return result;
    }
}

fn err_map(msg: &str, crashed: bool, code: Option<i32>) -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("ok".into(), json!(false));
    m.insert("error".into(), json!(msg));
    if crashed {
        m.insert("crashed".into(), json!(true));
        m.insert("returncode".into(), json!(code));
    }
    m
}

fn rand_tag() -> u32 {
    use std::time::{SystemTime, UNIX_EPOCH};
    let n = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.subsec_nanos());
    n ^ std::process::id().wrapping_mul(2_654_435_761)
}
