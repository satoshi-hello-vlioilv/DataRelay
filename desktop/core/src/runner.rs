//! 実行の受け付けと、指令1つを最後まで流す役（2.41.0〜）。app.py の process・command_dispatcher・join_running・
//! absorb_waiting・command_absorber・finish_batch と同じ決まり。まだ使わない（受け口を移して切り替えるのは 5e-2c）。
//!
//! 持ち物は1か所（Runner の中の State）にまとめ、受け口のスレッド・流す役のスレッド・合流の見張りが同じ物を見る:
//!   - 待機キュー・知らせ・取り直し（commands.rs）
//!   - 実行の状態（画面の /api/status が読む。Python の status と同じ鍵）
//!   - いま走っている実行の黒板（board.rs。あとから入れた手動の実行を合流させる先）
//!
//! 引き受けない実行（Err(Pass)）: 材料の関係を Rust で決められないとき（Power Query の対象が設定にある。M の式を読むのは段 6）。
//! 呼ぶ側（5e-2c）は、そのとき Python の実行役へ回す。
use crate::board::{Board, Settings};
use crate::commands::{self, Commands};
use crate::config::{self, Pass};
use crate::paths::Bases;
use crate::worker::{Spawn, Worker};
use crate::{joinplan, lane, naming, pyish, routes::Core, schedule, secret};
use chrono::NaiveDateTime;
use serde_json::{json, Map, Value};
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

type R<T> = Result<T, Pass>;
type Deps = HashMap<String, BTreeSet<String>>;
/// クエリの対象が読む材料（ファイル, フォルダー）。
type Inputs = (Vec<String>, Vec<String>);

/// 接続情報が無いときの言い方（app.NO_LOGIN_MESSAGE）。
pub const NO_LOGIN_MESSAGE: &str =
    "Navigator の接続情報が登録されていません。共通設定 →「接続」の「Navigator の接続情報」で登録してください";

/// 実行の外から決まる物（ワーカーを動かす Python・アプリの場所・作業の置き場）。
#[derive(Clone)]
pub struct Env {
    pub python: PathBuf,
    pub program_root: PathBuf,
    /// 作業の置き場（app.dde_staging_folder）
    pub work: PathBuf,
    /// 輪を回す間隔
    pub tick: Duration,
}

/// 走っている実行へ足す計画（plan_join）。
struct JoinPlan {
    board: Arc<Mutex<Board>>,
    jobs: Vec<Map<String, Value>>,
    deps: Deps,
    kinds: HashMap<String, String>,
}

/// 受け口・流す役・見張りが共有する持ち物。
#[derive(Default)]
pub struct State {
    pub cmds: Commands,
    pub status: Map<String, Value>,
    /// 中止が押された（次の輪で黒板を止める）
    pub cancel: bool,
    pub live: Option<Arc<Mutex<Board>>>,
    /// run_state.json を最後に書いた時（書きすぎない）
    pub published: Option<Instant>,
    /// 終わる準備に入った（もう実行も予定も受けない）
    pub stopping: bool,
}

impl State {
    /// Runner::pending_ids の中身（状態の鍵を握ったまま、待機キュー・流している指令・状態の3つを同じ瞬間に見る）。
    pub fn pending_ids(&self) -> Vec<String> {
        if self.status.get("running").is_some_and(pyish::truthy) {
            return Vec::new();
        }
        let ids_of = |x: &Map<String, Value>| {
            x.get("job_ids").and_then(Value::as_array).into_iter().flatten().map(pyish::py_str).collect::<Vec<_>>()
        };
        let mut out = Vec::new();
        if let Some(a) = &self.cmds.active {
            // 流し始めた指令は、process が run_id（＝指令の id）を状態へ入れて running にするまでが「開始前」
            if a.get("id") != self.status.get("run_id") {
                out.extend(ids_of(a));
            }
        }
        for q in &self.cmds.queue {
            out.extend(ids_of(q));
        }
        out
    }
}

/// 実行の受け付けと、流す役。
pub struct Runner {
    pub st: Mutex<State>,
    pub env: Env,
}

/// 裏で動く係（Runner::spawn_background）。
pub struct Background {
    stop: Arc<AtomicBool>,
    handles: Vec<std::thread::JoinHandle<()>>,
}

impl Background {
    /// 止める合図を出す（流している実行は、prepare_exit で先に止める）。
    pub fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }

    /// 係が終わるのを待つ（試験用）。
    pub fn join(self) {
        self.stop();
        for h in self.handles {
            let _ = h.join();
        }
    }
}

/// 抽出の途中のファイルを置く場所（app.dde_staging_folder）。Navigator は ASCII の道しか読めないので、ASCII で書ける場所を
/// 順に探す（このPCの置き場の work → 一時置き場の DataRelay\work → Windows だけ C:\DataRelayWork）。
/// C:\ の直下を本人だけのアクセス権にする手当て（2.5.3）は、まだ移していない（最後の手段なので、使うのはまれ）。
pub fn staging_folder() -> Option<PathBuf> {
    let mut cands = vec![crate::paths::local_root().join("work"), std::env::temp_dir().join("DataRelay").join("work")];
    if cfg!(windows) {
        cands.push(PathBuf::from("C:/DataRelayWork"));
    }
    cands.into_iter().find(|p| {
        p.to_string_lossy().is_ascii() && std::fs::create_dir_all(p).is_ok() && {
            let t = p.join(".write_test");
            let ok = std::fs::write(&t, b"ok").is_ok();
            let _ = std::fs::remove_file(&t);
            ok
        }
    })
}

/// 窓の外（Python）が見る、いまの実行の様子の置き場（app.RUN_STATE_FILE）。
fn run_state_path() -> PathBuf {
    crate::paths::local_root().join("cache").join("run_state.json")
}

/// こちらの知らせを渡してもらう置き場（app.ALERT_SPOOL）。
fn spool_path() -> PathBuf {
    crate::paths::local_root().join("cache").join("alerts_spool.jsonl")
}

/// 書き込みを待たずに読めるよう、一時の名前で書いてから置き換える。
fn write_atomic(p: &std::path::Path, bytes: &[u8]) {
    let tmp = p.with_extension("tmp");
    if std::fs::write(&tmp, bytes).is_ok() {
        let _ = std::fs::rename(&tmp, p);
    }
}

/// 画面の状態の最初の形（app.status の初期値）。
pub fn idle_status(build: &str) -> Map<String, Value> {
    let v = json!({"build_version": build, "running": false, "current": "", "current_job_id": "", "current_job_name": "", "current_index": 0,
                   "total_jobs": 0, "step": "idle", "step_label": "待機中", "step_percent": 0, "completed_jobs": 0, "failed_jobs": 0,
                   "started_at": "", "elapsed_seconds": 0, "last_result": "未実行", "last_finished_at": "", "error_detail": "",
                   "activity_detail": "", "activity_value": "", "heartbeat_at": "", "parallel_lines": [], "batch_job_ids": [],
                   "queue_completed_ids": [], "queue_failed_ids": [], "queue_running_ids": [], "queue_waiting_ids": [],
                   "job_errors": [], "job_results": []});
    v.as_object().cloned().unwrap_or_default()
}

fn stamp(now: NaiveDateTime) -> String {
    now.format("%Y-%m-%dT%H:%M:%S").to_string()
}

fn id_of(j: &Map<String, Value>) -> String {
    j.get("id").map(pyish::py_str).unwrap_or_default()
}

fn jobs_of(cfg: &Map<String, Value>) -> Vec<Map<String, Value>> {
    cfg.get("jobs").and_then(Value::as_array).into_iter().flatten().filter_map(|j| j.as_object().cloned()).collect()
}

fn kind_of(j: &Map<String, Value>) -> String {
    crate::settings::job_source(&pyish::text_or_empty(j.get("source"))).to_string()
}

/// クエリ（Power Query）の対象が読む材料を、ワーカーに聞く（M の式を読むのは Python の側だけ）。聞く対象を同時に起こして待つ。
/// 式を読めなかった・クエリが無いときは、Python と同じく材料なし（navi_orderrun の except）。ワーカーを起こせなければ None。
fn mquery_inputs(env: &Env, jobs: &[Map<String, Value>]) -> Option<HashMap<String, Inputs>> {
    let mut running = Vec::new();
    // 既定は、材料の場所も Rust のワーカーに聞く（2.176.0〜）。環境変数 DATARELAY_QUERY_WORKER=python を申し出た PC だけ Python（逃げ道）
    let rust = crate::worker::rust_worker_exe("DATARELAY_QUERY_WORKER");
    for j in jobs.iter().filter(|j| kind_of(j) == "mquery") {
        let dir = env.work.join("query_inputs").join(uuid::Uuid::new_v4().simple().to_string());
        let mut payload = json!({"query_inputs": true, "job": j});
        if let Some(exe) = &rust {
            payload["rust_worker"] = json!(exe.to_string_lossy());
            payload["program"] = json!(env.program_root.to_string_lossy());
        }
        let w =
            Worker::spawn(&Spawn { python: &env.python, program_root: &env.program_root, dir: &dir, payload: &payload, line: "材料" })
                .ok()?;
        running.push((id_of(j), w, dir));
    }
    let mut out = HashMap::new();
    for (id, mut w, dir) in running {
        let end = loop {
            if let Some(e) = w.poll(Some(Duration::from_secs(60))) {
                break e;
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        let list =
            |k: &str| -> Vec<String> { end.result.get(k).and_then(Value::as_array).into_iter().flatten().map(pyish::py_str).collect() };
        let _ = std::fs::remove_dir_all(&dir);
        // Rust のワーカーが読めない式だと答えたら、Python のワーカーに聞き直す（呼び出し側は Pass）
        if end.result.get("unsupported") == Some(&json!(true)) {
            return None;
        }
        let got = if end.result.get("ok") == Some(&json!(true)) { (list("files"), list("folders")) } else { (vec![], vec![]) };
        out.insert(id, got);
    }
    Some(out)
}

/// 流す対象の材料の関係（navi_orderrun.job_dependencies(jobs)）。持ち主は設定の全部の対象から引く。
/// Power Query の対象は、材料の場所をワーカーに聞く（ワーカーを起こせなければ Pass）。
fn run_deps(
    core: &Core,
    env: &Env,
    b: &Bases,
    cfg: &Map<String, Value>,
    runs: &[(Value, Map<String, Value>)],
    jobs: &[Map<String, Value>],
) -> R<Deps> {
    let asked = mquery_inputs(env, jobs).ok_or(Pass)?;
    joinplan::dependencies(core, b, cfg, runs, jobs, &|j| asked.get(&id_of(j)).cloned())
}

/// navi_connection（利用者ID・サーバー。パスワードはワーカーが自分で置き場から読むので持たない）。
pub(crate) fn login_of(core: &Core, cfg: &Map<String, Value>) -> Result<Option<(String, String)>, String> {
    let vault = secret::Vault::default_for(&PathBuf::from(crate::paths::py_path(&crate::paths::local_root().to_string_lossy())));
    let pick = |d: &Value| Some((pyish::text_or_empty(d.get("user")), pyish::text_or_empty(d.get("server"))));
    match vault.load() {
        Ok(Some(d)) if pyish::truthy(&d) => return Ok(pick(&d)),
        Ok(_) => {}
        Err(e) => return Err(e.to_string()),
    }
    let raw = pyish::strip(&pyish::text_or_empty(cfg.get("symnavim_conf"))).to_string();
    if raw.is_empty() {
        return Ok(None);
    }
    let Some(b) = core.bases() else { return Ok(None) };
    let p = PathBuf::from(b.resolve_path(Some(&raw), None));
    if !p.is_file() {
        return Ok(None);
    }
    secret::read_conf(&p).map(|d| pick(&Value::Object(d))).map_err(|e| e.to_string())
}

/// 設定の数（`int(settings.get(k, 既定) or 0)`）。キーが無いときだけ既定。あって 0・空・null なら 0（「0 で止める」の意味を持つ設定の読み方）。
/// 数に読めない字は、既定を使う（Python は ValueError で落ちるか、既定へ戻すかが設定ごとに違うが、どちらも実害のない既定へ寄せる）。
fn num_zero(s: &Map<String, Value>, k: &str, default: f64) -> f64 {
    match s.get(k) {
        None => default,
        Some(v) if !pyish::truthy(v) => 0.0,
        Some(v) => v.as_f64().or_else(|| pyish::text_or_empty(Some(v)).trim().parse().ok()).unwrap_or(default),
    }
}

impl Runner {
    pub fn new(build: &str, env: Env) -> Arc<Runner> {
        Arc::new(Runner { st: Mutex::new(State { status: idle_status(build), ..State::default() }), env })
    }

    /// 窓の外（Python）へ、いまの実行の様子を知らせる（run_state.json）。実行中は変わるたびに、待っているあいだも
    /// 数秒おきに書く（止まったら Python は窓が落ちたとみて、走っていないことにする）。force なら間引かない。
    pub fn publish_state(&self, force: bool) {
        let body = {
            let mut st = self.lock();
            if !force && st.published.is_some_and(|t| t.elapsed() < Duration::from_secs(2)) {
                return;
            }
            st.published = Some(Instant::now());
            let n = |k: &str| st.status.get(k).and_then(Value::as_i64).unwrap_or(0);
            let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
            json!({"pid": std::process::id(), "at": at, "running": st.status.get("running").is_some_and(pyish::truthy),
                   "pending": st.cmds.queue.len() + usize::from(st.cmds.active.is_some()), "completed": n("completed_jobs"), "total": n("total_jobs")})
        };
        let p = run_state_path();
        if let Some(d) = p.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        write_atomic(&p, body.to_string().as_bytes());
    }

    /// Python が積んだ知らせ（add_alert の spool）を、知らせの一覧へ取り込む。取り込んだ数。
    /// 読む前に名前を付け替えて取る（読んでいるあいだに Python が足しても、消さずに次へ回る）。
    pub fn drain_spool(&self) -> usize {
        let (p, claim) = (spool_path(), spool_path().with_extension("claim"));
        if p.exists() && !claim.exists() {
            let _ = std::fs::rename(&p, &claim);
        }
        let Ok(text) = std::fs::read_to_string(&claim) else { return 0 };
        let items: Vec<Map<String, Value>> =
            text.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()).filter_map(|v| v.as_object().cloned()).collect();
        let _ = std::fs::remove_file(&claim);
        let n = items.len();
        self.lock_cmds(|c| items.into_iter().for_each(|i| c.push_alert(i)));
        n
    }

    /// GET /api/alerts（Python が積んだ知らせも含める）。
    pub fn alerts_view(&self) -> Value {
        self.drain_spool();
        self.lock_cmds(|c| c.alerts_view())
    }

    /// POST /api/alerts/ack。(消した数, 残りの数)。
    pub fn ack(&self, ids: &[Value]) -> (usize, usize) {
        self.drain_spool();
        self.lock_cmds(|c| c.ack(ids))
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.st.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// set_status。
    pub fn set_status(&self, v: Map<String, Value>) {
        self.lock().status.extend(v);
    }

    pub fn status(&self) -> Map<String, Value> {
        self.lock().status.clone()
    }

    /// enqueue_command（手動なら、走っている実行へまず合流を試す。合流できなければ待機キューの後ろへ）。(指令, 順番)。
    pub fn enqueue(
        &self,
        core: &Core,
        job_ids: &[String],
        trigger: &str,
        lines: Option<&Value>,
        attempt: i64,
    ) -> Result<(Map<String, Value>, usize), String> {
        if self.lock().stopping {
            return Err("アプリを終了しています".into());
        }
        let cfg = config::read(core).map_err(|_| "設定を読めませんでした".to_string())?;
        let mut item = Commands::new_item(&cfg, job_ids, trigger, lines, attempt, core.now())?;
        if trigger.starts_with("manual") {
            let plan = {
                let st = self.lock();
                (st.cmds.active.is_some() && st.cmds.queue.is_empty()).then(|| st.live.clone()).flatten()
            }
            .and_then(|board| self.plan_join(core, &cfg, &item, board));
            let mut st = self.lock();
            // 計画を立てているあいだに、先に並んだ指令・実行の終わりがあれば、合流せず並ぶ
            if let Some(plan) = plan.filter(|_| st.cmds.active.is_some() && st.cmds.queue.is_empty()) {
                if self.apply_join(core, &mut st, &item, plan) {
                    item.insert("joined".into(), json!(true));
                    item.insert("joined_to".into(), st.cmds.active.as_ref().and_then(|a| a.get("id").cloned()).unwrap_or(Value::Null));
                    core.log(&format!(
                        "COMMAND_QUEUE_JOIN id={} into={} jobs={} trigger={trigger}",
                        pyish::py_str(&item["id"]),
                        pyish::py_str(&item["joined_to"]),
                        pyish::py_str(&item["job_names"])
                    ));
                    drop(st);
                    self.publish_state(true);
                    return Ok((item, 0));
                }
            }
        }
        let pos = self.lock().cmds.enqueue(item.clone());
        self.publish_state(true);
        core.log(&format!(
            "COMMAND_QUEUE_ENQUEUE id={} position={pos} jobs={} lines={} trigger={trigger}",
            pyish::py_str(&item["id"]),
            pyish::py_str(&item["job_names"]),
            pyish::py_str(&item["parallel_lines"])
        ));
        Ok((item, pos))
    }

    /// 走っている実行へ足す計画（足す対象・合わせた全体の材料の関係・種類）。空きが無ければ None。
    /// 状態の鍵を握らずに作る（Power Query の対象はワーカーに聞くので、数秒かかることがある）。
    fn plan_join(&self, core: &Core, cfg: &Map<String, Value>, item: &Map<String, Value>, board: Arc<Mutex<Board>>) -> Option<JoinPlan> {
        let ids: Vec<String> = item.get("job_ids").and_then(Value::as_array).into_iter().flatten().map(pyish::py_str).collect();
        let jobs: Vec<Map<String, Value>> =
            jobs_of(cfg).into_iter().filter(|j| j.get("enabled").is_some_and(pyish::truthy) && ids.contains(&id_of(j))).collect();
        if jobs.is_empty() {
            return None;
        }
        // 足せないなら、材料の関係を引かない（待っているあいだ毎回ワーカーを起こさない）
        let existing = {
            let b = board.lock().unwrap_or_else(|e| e.into_inner());
            if !b.has_room(&jobs.iter().map(id_of).collect::<Vec<_>>()) {
                return None;
            }
            b.jobs_in_order()
        };
        let b = core.bases()?;
        let (_, runs) = config::read_with(core, |_, c| schedule::job_runs(c)).ok()?;
        let mut all = existing;
        all.extend(jobs.iter().cloned());
        let deps = run_deps(core, &self.env, &b, cfg, &runs, &all).ok()?;
        let kinds = jobs.iter().map(|j| (id_of(j), kind_of(j))).collect();
        Some(JoinPlan { board, jobs, deps, kinds })
    }

    /// 計画を黒板へ当てる（状態の鍵の中で。黒板の鍵は 状態 → 黒板 の順）。足せたら流している指令に合流の印を足して true。
    fn apply_join(&self, core: &Core, st: &mut State, item: &Map<String, Value>, plan: JoinPlan) -> bool {
        // 計画を立てた黒板が、いまの黒板と同じことを確かめる（別の実行に替わっていたら足さない）
        if !st.live.as_ref().is_some_and(|b| Arc::ptr_eq(b, &plan.board)) {
            return false;
        }
        let trigger = pyish::text_or_empty(item.get("trigger"));
        let ok = plan.board.lock().unwrap_or_else(|e| e.into_inner()).join(core, plan.jobs, &plan.deps, &plan.kinds, &trigger);
        if ok {
            // 合流の瞬間に、画面の状態（件数・待機の一覧）へ反映する（Python の join は、その場で _publish_locked を呼ぶ）
            let v = plan.board.lock().unwrap_or_else(|e| e.into_inner()).status();
            st.status.extend(v);
            if let Some(a) = st.cmds.active.as_mut() {
                for (k, src) in [("joined_ids", "job_ids"), ("joined_names", "job_names")] {
                    let mut cur = a.get(k).and_then(Value::as_array).cloned().unwrap_or_default();
                    cur.extend(item.get(src).and_then(Value::as_array).cloned().unwrap_or_default());
                    a.insert(k.into(), json!(cur));
                }
            }
        }
        ok
    }

    /// absorb_waiting（待機キューの先頭から、手動の指令を走っている実行へ合流させる。追い越さない）。合流させた数。
    pub fn absorb_waiting(&self, core: &Core) -> usize {
        // 待っている指令が無い・走っている実行が無いなら、設定を読まずに戻る（毎回の輪から呼ばれる）
        {
            let st = self.lock();
            if st.cmds.queue.is_empty() || st.live.is_none() {
                return 0;
            }
        }
        let Ok(cfg) = config::read(core) else { return 0 };
        let mut n = 0;
        loop {
            // 先頭と黒板を借りて、鍵を離して計画を立てる
            let (head, board) = {
                let st = self.lock();
                let Some(head) = st.cmds.queue.first().cloned() else { return n };
                let Some(board) = st.live.clone().filter(|_| st.cmds.active.is_some()) else { return n };
                (head, board)
            };
            if !pyish::text_or_empty(head.get("trigger")).starts_with("manual") {
                return n;
            }
            let Some(plan) = self.plan_join(core, &cfg, &head, board) else { return n };
            let mut st = self.lock();
            // 計画を立てているあいだに、先頭が替わっていたら（消された・動かされた）やり直す
            if st.cmds.queue.first().and_then(|x| x.get("id")) != head.get("id") {
                continue;
            }
            if !self.apply_join(core, &mut st, &head, plan) {
                return n;
            }
            st.cmds.queue.remove(0);
            n += 1;
            core.log(&format!(
                "COMMAND_QUEUE_JOIN_WAITING id={} into={} jobs={} trigger={}",
                pyish::py_str(&head["id"]),
                pyish::py_str(st.cmds.active.as_ref().and_then(|a| a.get("id")).unwrap_or(&Value::Null)),
                pyish::py_str(&head["job_names"]),
                pyish::py_str(&head["trigger"])
            ));
            drop(st);
            self.publish_state(true);
        }
    }

    /// POST /api/run/cancel（待機キューを空にし、走っていれば止める）。(走っていたか, 空にした数, 止めるワーカーの数)。
    pub fn cancel(&self) -> (bool, usize, usize) {
        let mut st = self.lock();
        let cleared = st.cmds.clear_queue();
        let running = st.status.get("running").is_some_and(pyish::truthy);
        let workers = st.live.as_ref().map(|b| b.lock().unwrap_or_else(|e| e.into_inner()).active_count()).unwrap_or(0);
        if running {
            st.cancel = true;
        }
        drop(st);
        self.publish_state(true);
        (running, cleared, workers)
    }

    /// 待っている実行の数（待機キュー＋いま動かしている 1 本）。
    pub fn pending_count(&self) -> usize {
        let st = self.lock();
        st.cmds.queue.len() + usize::from(st.cmds.active.is_some())
    }

    /// 受け付けたが、まだ実行中にならない指令の対象の id（2.219.0）。待機キューで順番を待つ指令と、流し始めたが
    /// 状態に run_id がまだ入っていない指令（設定を読む・材料の関係を決める・ワーカーを起こすあいだ）の和。
    /// 実行中（running）の間は空。受け付けた瞬間から running になるまで途切れず空でない（画面が「開始中」を出し続ける根拠）。
    pub fn pending_ids(&self) -> Vec<String> {
        let st = self.lock();
        st.pending_ids()
    }

    /// いま実行が走っているか。
    pub fn is_running(&self) -> bool {
        self.lock().status.get("running").is_some_and(pyish::truthy)
    }

    /// 終わる前の後始末（app.prepare_exit の、実行役の分）。待機キューを空にして、予定も受けなくし、走っていれば中断して
    /// 止まるまで（最大 wait_seconds 秒）待つ。待ち切っても実行中のままだったか、を返す。
    pub fn prepare_exit(&self, core: &Core, wait_seconds: f64) -> bool {
        {
            let mut st = self.lock();
            st.stopping = true;
            st.cmds.clear_queue();
        }
        core.log(&format!("APP_EXIT_PREPARE_RUNNER running={}", self.is_running()));
        if self.is_running() {
            self.lock().cancel = true;
            let until = Instant::now() + Duration::from_secs_f64(wait_seconds.max(0.0));
            while self.is_running() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        self.lock().cmds.clear_queue();
        self.publish_state(true);
        self.is_running()
    }

    /// 予定の巡回の1回ぶん（app.scheduler の輪の中身）。実行中は何もせず、手が空いたところで、実行中に猶予の切れた予定を知らせる。
    /// busy_since は呼ぶ側が持ち回る（実行中になった時刻）。
    pub fn scheduler_step(&self, core: &Core, busy_since: &mut Option<NaiveDateTime>) {
        if self.lock().stopping {
            return;
        }
        if self.is_running() {
            busy_since.get_or_insert_with(|| core.now());
            return;
        }
        let (Ok(cfg), Ok(mut st)) = (config::read(core), crate::scheduler::load_state(core)) else {
            core.log("SCHEDULER_ERROR 設定か予定の状態を読めませんでした");
            return;
        };
        let now = core.now();
        if let Some(since) = busy_since.take() {
            crate::scheduler::report_missed(core, self, &cfg, &st, since, now);
        }
        if crate::scheduler::tick(core, self, &cfg, &mut st, now).is_err() {
            core.log("SCHEDULER_ERROR 予定の判定を続けられませんでした");
        }
    }

    /// 裏で動く係を起こす（実行を流す係・予定の巡回）。止めるときは Background::stop。
    pub fn spawn_background(self: &Arc<Self>, core: Arc<Core>) -> Background {
        let stop = Arc::new(AtomicBool::new(false));
        let mut handles = Vec::new();
        {
            let (me, core, stop) = (self.clone(), core.clone(), stop.clone());
            handles.push(std::thread::spawn(move || {
                while !stop.load(Ordering::SeqCst) {
                    if !me.dispatch_one(&core) {
                        std::thread::sleep(Duration::from_millis(30));
                    }
                }
            }));
        }
        {
            let (me, stop) = (self.clone(), stop.clone());
            handles.push(std::thread::spawn(move || {
                let nap = |secs: u64| {
                    for _ in 0..secs * 5 {
                        if stop.load(Ordering::SeqCst) {
                            return false;
                        }
                        std::thread::sleep(Duration::from_millis(200));
                    }
                    true
                };
                // 起動の直後は避ける（app.scheduler の最初の 3 秒）。そのあとは 15 秒おき
                let mut busy_since = None;
                if !nap(3) {
                    return;
                }
                while !stop.load(Ordering::SeqCst) {
                    me.scheduler_step(&core, &mut busy_since);
                    if !nap(15) {
                        return;
                    }
                }
            }));
        }
        Background { stop, handles }
    }

    /// command_dispatcher の1回ぶん（流している指令が無く、待機キューに指令があれば、先頭を最後まで流して締める）。流したら true。
    pub fn dispatch_one(&self, core: &Core) -> bool {
        let (item, remaining) = {
            let mut st = self.lock();
            if st.cmds.active.is_some() || st.cmds.queue.is_empty() {
                drop(st);
                // 待っているあいだも、生きていることを知らせ続ける。Python が積んだ知らせも取り込む
                self.publish_state(false);
                self.drain_spool();
                return false;
            }
            let item = st.cmds.queue.remove(0);
            st.cmds.active = Some(item.clone());
            (item, st.cmds.queue.len())
        };
        self.publish_state(true);
        core.log(&format!(
            "COMMAND_QUEUE_START id={} remaining={remaining} jobs={} lines={}",
            pyish::py_str(&item["id"]),
            pyish::py_str(&item["job_names"]),
            pyish::py_str(&item["parallel_lines"])
        ));
        let err = match self.process(core, &item) {
            Ok(()) => String::new(),
            Err(e) => e,
        };
        let cfg = config::read(core).unwrap_or_default();
        let mut st = self.lock();
        let done = st.cmds.active.take().unwrap_or(item);
        let status = st.status.clone();
        let cancelled = status.get("step").and_then(Value::as_str) == Some("cancelled");
        st.cmds.after_command(&done, &status, &err, cancelled, &cfg, core.now());
        core.log(&format!("COMMAND_QUEUE_END id={} remaining={}", pyish::py_str(&done["id"]), st.cmds.queue.len()));
        drop(st);
        self.publish_state(true);
        true
    }

    /// 待機キュー・知らせ・取り直しを触る（スケジューラーの巡回が、取り直しを取り出す・知らせを足すのに使う）。
    pub fn lock_cmds<T>(&self, f: impl FnOnce(&mut Commands) -> T) -> T {
        f(&mut self.lock().cmds)
    }

    /// process（指令1つを最後まで流す）。中止は正常に戻る（status の step が cancelled）。失敗は Err(画面へ出す文)。
    fn process(&self, core: &Core, item: &Map<String, Value>) -> Result<(), String> {
        let env = &self.env;
        let started = Instant::now();
        self.lock().cancel = false;
        let ids: Vec<String> = item.get("job_ids").and_then(Value::as_array).into_iter().flatten().map(pyish::py_str).collect();
        let trigger = pyish::text_or_empty(item.get("trigger"));
        let Ok((cfg, runs)) = config::read_with(core, |_, c| schedule::job_runs(c)) else {
            return self.finish_error(core, started, "設定を読めませんでした".into());
        };
        let Some(b) = core.bases() else { return self.finish_error(core, started, "置き場が分かりません".into()) };
        let jobs: Vec<Map<String, Value>> = jobs_of(&cfg)
            .into_iter()
            .filter(|j| j.get("enabled").is_some_and(pyish::truthy) && (ids.is_empty() || ids.contains(&id_of(j))))
            .collect();
        if jobs.is_empty() {
            return self.finish_error(core, started, "実行対象がありません".into());
        }
        let deps = run_deps(core, env, &b, &cfg, &runs, &jobs);
        let Ok(deps) = deps else {
            return self.finish_error(core, started, "材料の関係を決められません（Python の窓口を起こせませんでした）".into());
        };
        let s = cfg.get("settings").and_then(Value::as_object).cloned().unwrap_or_default();
        let lines = commands::clamp_lines(item.get("parallel_lines"), &cfg, 1);
        let api_lines = (lines).min(commands::lines_cap(&cfg)).max(1);
        let cap = api_lines.max(commands::clamp_lines(s.get("api_parallel_lines"), &cfg, 1));
        // 状態の初め（process の2つの set_status）
        let first = &jobs[0];
        let fmt = naming::normalize_output_format(first.get("output_format"), first.get("output_file"));
        let file = naming::canonical_output_file(first.get("output_file"), fmt);
        let now = core.now();
        let mut v = Map::new();
        for (k, x) in [
            ("run_id", item.get("id").cloned().unwrap_or(json!(""))),
            ("execution_mode", json!("parallel")),
            ("requested_lines", json!(lines.min(jobs.len() as i64).max(1))),
            ("parallel_mode", json!(true)),
            ("parallel_lines", json!([])),
            ("queue_total", json!(0)),
            ("queue_waiting", json!(0)),
            ("queue_active", json!(0)),
            ("queue_completed", json!(0)),
            ("queue_completed_ids", json!([])),
            ("queue_failed_ids", json!([])),
            ("queue_running_ids", json!([])),
            ("queue_waiting_ids", json!(jobs.iter().map(id_of).collect::<Vec<_>>())),
            ("job_results", json!([])),
            ("parallel_max_lines", json!(lines.min(jobs.len() as i64).max(1))),
            ("parallel_speedup", json!(0)),
            ("batch_job_ids", json!(jobs.iter().map(id_of).collect::<Vec<_>>())),
            ("running", json!(true)),
            ("current", json!("準備中")),
            ("current_job_id", json!(id_of(first))),
            ("current_job_name", first.get("name").cloned().unwrap_or(json!(""))),
            ("current_index", json!(1)),
            ("total_jobs", json!(jobs.len())),
            ("completed_jobs", json!(0)),
            ("failed_jobs", json!(0)),
            ("output_format", json!(fmt)),
            ("output_file", json!(file)),
            ("output_target", json!(crate::paths::join(&joinplan::output_folder(&b, first, &cfg), &file))),
            ("started_at", json!(stamp(now))),
            ("elapsed_seconds", json!(0)),
            ("step", json!("prepare")),
            ("step_label", json!("設定を確認しています")),
            ("step_percent", json!(3)),
            ("last_result", json!("実行中")),
            ("error_detail", json!("")),
            ("job_errors", json!([])),
        ] {
            v.insert(k.into(), x);
        }
        self.set_status(v);
        // 画面の「実行の記録」は、この行から「正常終了」「異常終了」「RUN_CANCELLED」までを 1 回の実行に数える（app.js の buildLogRuns）
        core.log(&format!(
            "処理開始 trigger={trigger} jobs={} 対象={}",
            jobs.len(),
            pyish::py_str(&json!(jobs.iter().map(|j| pyish::text_or_empty(j.get("name"))).collect::<Vec<_>>()))
        ));
        // 流す順（材料を作る側を先に）と、接続情報（RNE があるときだけ）
        let order: Vec<String> = lane::order_jobs(&jobs.iter().map(id_of).collect::<Vec<_>>(), &deps).0;
        let by: HashMap<String, Map<String, Value>> = jobs.iter().map(|j| (id_of(j), j.clone())).collect();
        let ordered: Vec<Map<String, Value>> = order.iter().filter_map(|i| by.get(i).cloned()).collect();
        let kinds: HashMap<String, String> = ordered.iter().map(|j| (id_of(j), kind_of(j))).collect();
        let has_rne = kinds.values().any(|k| k == "rne");
        let login = match login_of(core, &cfg) {
            Ok(Some(l)) => Some(l),
            Ok(None) if has_rne => return self.finish_error(core, started, NO_LOGIN_MESSAGE.into()),
            Ok(None) => None,
            Err(e) if has_rne => return self.finish_error(core, started, e),
            Err(_) => None,
        };
        let cells: HashMap<String, i64> = runs
            .iter()
            .map(|(k, r)| {
                (pyish::py_str(k), r.get("rows").and_then(Value::as_i64).unwrap_or(0) * r.get("cols").and_then(Value::as_i64).unwrap_or(0))
            })
            .collect();
        let local_count = kinds.values().filter(|k| lane::LOCAL_KINDS.contains(&k.as_str())).count() as i64;
        let wait = joinplan::wait_settings_of(&cfg).unwrap_or(json!({"enabled": true, "max_wait": 600, "poll": 5, "lookahead": 60}));
        let limit = num_zero(&s, "api_worker_timeout_minutes", 120.0);
        let settings = Settings {
            python: env.python.clone(),
            program_root: env.program_root.clone(),
            work: env.work.join("parallel_runtime").join(format!("run_{}", pyish::py_str(item.get("id").unwrap_or(&json!("x"))))),
            backup: PathBuf::from(b.resolve_path(cfg.get("backup_folder").map(pyish::py_str).as_deref(), None)),
            cfg: Value::Object(cfg.clone()),
            api_lines: api_lines as usize,
            local_lines: lane::local_lines(s.get("local_parallel_lines").unwrap_or(&Value::Null), api_lines, local_count).max(0) as usize,
            cap: cap as usize,
            trigger: trigger.clone(),
            worker_limit: (limit > 0.0).then(|| Duration::from_secs_f64(limit * 60.0)),
            stagger: Duration::from_millis(num_zero(&s, "api_worker_stagger_ms", 700.0).max(0.0) as u64),
            login,
            wait_enabled: wait["enabled"].as_bool().unwrap_or(true),
            max_wait: Duration::from_secs(wait["max_wait"].as_u64().unwrap_or(600)),
            poll: Duration::from_secs(wait["poll"].as_u64().unwrap_or(5)),
        };
        let board = Arc::new(Mutex::new(Board::new(settings, ordered, &deps, &kinds, &cells)));
        self.lock().live = Some(board.clone());
        // 材料の待ち（別の実行・別の PC が作っている間。自分の実行の中の材料は黒板が見る）
        let lookahead = wait["lookahead"].as_i64().unwrap_or(60);
        let names: HashMap<String, String> = jobs_of(&cfg).iter().map(|j| (id_of(j), pyish::text_or_empty(j.get("name")))).collect();
        // 黒板を握っている間（tick の中）に状態の鍵を取らない（受け口は 状態 → 黒板 の順に取るので、逆にすると止まり合う）
        let running_now = std::cell::RefCell::new(BTreeSet::<String>::new());
        let waiter = |job: &Map<String, Value>| -> Vec<Value> {
            let me = id_of(job);
            let running: BTreeSet<String> = running_now.borrow().iter().filter(|x| **x != me).cloned().collect();
            let next_run_of = |id: &str| {
                let j = jobs_of(&cfg).into_iter().find(|j| id_of(j) == id)?;
                let p = schedule::job_schedule_preview(&Value::Object(j), core.now());
                NaiveDateTime::parse_from_str(p.get("next_run")?.as_str()?, "%Y-%m-%dT%H:%M").ok()
            };
            let inputs = joinplan::job_inputs(&b, &cfg, job);
            lane::wait_reasons(&me, &deps, &running, &BTreeSet::new(), next_run_of, &inputs, core.now(), lookahead, |i| {
                names.get(i).cloned().unwrap_or_else(|| i.to_string())
            })
        };
        loop {
            if std::mem::take(&mut self.lock().cancel) {
                board.lock().unwrap_or_else(|e| e.into_inner()).cancel();
            }
            *running_now.borrow_mut() =
                self.status().get("queue_running_ids").and_then(Value::as_array).into_iter().flatten().map(pyish::py_str).collect();
            let more = board.lock().unwrap_or_else(|e| e.into_inner()).tick(core, &waiter);
            let mut v = board.lock().unwrap_or_else(|e| e.into_inner()).status();
            v.insert("elapsed_seconds".into(), json!(started.elapsed().as_secs()));
            v.insert("heartbeat_at".into(), json!(stamp(core.now())));
            self.set_status(v);
            self.publish_state(false);
            if !more {
                break;
            }
            self.absorb_waiting(core);
            std::thread::sleep(env.tick);
        }
        self.lock().live = None;
        let out = board.lock().unwrap_or_else(|e| e.into_inner()).outcome();
        self.finish(core, started, &out)
    }

    /// finish_batch と process の締め（正常終了・失敗・中断）。
    fn finish(&self, core: &Core, started: Instant, out: &Value) -> Result<(), String> {
        let results: Vec<String> = out["results"].as_array().into_iter().flatten().map(pyish::py_str).collect();
        let failures = out["failures"].as_array().cloned().unwrap_or_default();
        let total = out["total"].as_u64().unwrap_or(0);
        let now = core.now();
        let mut v = Map::new();
        let r = if out["cancelled"] == json!(true) {
            let msg = format!("中断されました: {}/{total}件完了後に中断されました", results.len());
            for (k, x) in [
                ("step", json!("cancelled")),
                ("step_label", json!("ユーザーの操作により中断しました")),
                ("step_percent", json!(100)),
                ("last_result", json!(msg)),
                ("error_detail", json!("")),
                ("queue_running_ids", json!([])),
            ] {
                v.insert(k.into(), x);
            }
            core.log(&format!("RUN_CANCELLED {msg}"));
            Ok(())
        } else if !failures.is_empty() {
            let lines: Vec<String> = failures
                .iter()
                .map(|f| format!("・{}: {}", pyish::text_or_empty(f.get("job")), pyish::text_or_empty(f.get("error"))))
                .collect();
            let msg = format!("{}件失敗しました\n{}", failures.len(), lines.join("\n"));
            for (k, x) in [
                (
                    "job_errors",
                    json!(failures
                        .iter()
                        .map(|f| json!({"job": f["job"], "error": pyish::text_or_empty(f.get("error"))}))
                        .collect::<Vec<_>>()),
                ),
                ("failed_jobs", json!(failures.len())),
                ("step", json!("error")),
                ("step_label", json!("処理を完了できませんでした")),
                ("step_percent", json!(100)),
                ("last_result", json!(format!("異常終了: {msg}"))),
                ("error_detail", json!(msg)),
            ] {
                v.insert(k.into(), x);
            }
            core.log_error(&format!("異常終了: {msg}"));
            Err(msg)
        } else {
            let msg = if results.len() == 1 {
                format!("正常終了 | {}", results[0])
            } else {
                format!(
                    "正常終了 | 全件{}ファイル / {:.1}秒 | {}",
                    results.len(),
                    out["elapsed"].as_f64().unwrap_or(0.0),
                    results.join(" | ")
                )
            };
            for (k, x) in [
                ("step", json!("complete")),
                ("step_label", json!("すべての処理が完了しました")),
                ("step_percent", json!(100)),
                ("current", json!("すべての処理が完了しました")),
                ("last_result", json!(msg)),
            ] {
                v.insert(k.into(), x);
            }
            core.log(&msg);
            Ok(())
        };
        v.insert("last_finished_at".into(), json!(stamp(now)));
        v.insert("elapsed_seconds".into(), json!(started.elapsed().as_secs()));
        v.insert("running".into(), json!(false));
        v.insert("current".into(), json!(""));
        v.insert("current_job_id".into(), json!(""));
        self.set_status(v);
        r
    }

    /// 黒板に入る前の失敗（接続情報が無いなど）の締め。
    fn finish_error(&self, core: &Core, started: Instant, msg: String) -> Result<(), String> {
        let mut v = Map::new();
        for (k, x) in [
            ("step", json!("error")),
            ("step_label", json!("処理を完了できませんでした")),
            ("failed_jobs", json!(1)),
            ("step_percent", json!(100)),
            ("last_result", json!(format!("異常終了: {msg}"))),
            ("error_detail", json!(msg)),
            ("last_finished_at", json!(stamp(core.now()))),
            ("elapsed_seconds", json!(started.elapsed().as_secs())),
            ("running", json!(false)),
            ("current", json!("")),
            ("current_job_id", json!("")),
        ] {
            v.insert(k.into(), x);
        }
        let name = self.status().get("current_job_name").cloned().unwrap_or(json!("実行対象"));
        v.insert("job_errors".into(), json!([{"job": name, "error": msg}]));
        self.set_status(v);
        core.log_error(&format!("異常終了: {msg}"));
        Err(msg)
    }
}

#[cfg(test)]
mod pending_tests {
    use super::*;

    fn item(id: &str, jobs: &[&str]) -> Map<String, Value> {
        json!({"id": id, "job_ids": jobs}).as_object().cloned().unwrap_or_default()
    }

    fn state() -> State {
        State { status: idle_status("t"), ..State::default() }
    }

    #[test]
    fn accepted_command_is_pending_from_queue_to_running_without_a_gap() {
        let mut st = state();
        assert!(st.pending_ids().is_empty(), "何も受けていなければ空");
        // 受け付けた（待機キューにいる）
        st.cmds.queue.push(item("c1", &["a", "b"]));
        assert_eq!(st.pending_ids(), ["a", "b"]);
        // 流し始めた（待機キューから出て active になったが、run_id はまだ入っていない）— ここで空にならない
        let c = st.cmds.queue.remove(0);
        st.cmds.active = Some(c);
        assert_eq!(st.pending_ids(), ["a", "b"], "待機キューを出た直後も受付済みのまま");
        // 前の実行の run_id が残っていても、別の指令なら開始前
        st.status.insert("run_id".into(), json!("old"));
        assert_eq!(st.pending_ids(), ["a", "b"]);
        // 実行中になった（run_id が指令の id、running が true）
        st.status.insert("run_id".into(), json!("c1"));
        st.status.insert("running".into(), json!(true));
        assert!(st.pending_ids().is_empty(), "実行中は受付済みの印を出さない");
        // 終わった（running が false、active は締めるまで残る）— 終わった指令は開始前に戻らない
        st.status.insert("running".into(), json!(false));
        assert!(st.pending_ids().is_empty(), "終わった指令を開始前と見ない");
    }

    #[test]
    fn waiting_commands_behind_a_finished_one_stay_pending() {
        let mut st = state();
        st.cmds.active = Some(item("c1", &["a"]));
        st.status.insert("run_id".into(), json!("c1"));
        st.cmds.queue.push(item("c2", &["b"]));
        assert_eq!(st.pending_ids(), ["b"], "次の指令だけが受付済み");
    }
}

#[cfg(test)]
mod num_tests {
    use super::*;

    fn s(v: Value) -> Map<String, Value> {
        v.as_object().cloned().unwrap_or_default()
    }

    #[test]
    fn zero_means_zero_only_when_the_key_is_there() {
        // 0・空・null は「0（ずらさない・時間制限なし）」。キーが無いときだけ既定
        assert_eq!(num_zero(&s(json!({})), "k", 700.0), 700.0, "キーが無ければ既定");
        for zero in [json!(0), json!(""), json!(null), json!(false), json!(0.0)] {
            assert_eq!(num_zero(&s(json!({"k": zero.clone()})), "k", 700.0), 0.0, "{zero}");
        }
        assert_eq!(num_zero(&s(json!({"k": 250})), "k", 700.0), 250.0);
        assert_eq!(num_zero(&s(json!({"k": "300"})), "k", 700.0), 300.0, "字で書いた数も読む");
        assert_eq!(num_zero(&s(json!({"k": "abc"})), "k", 700.0), 700.0, "数に読めなければ既定");
    }
}
