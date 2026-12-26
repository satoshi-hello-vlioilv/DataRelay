//! 設定の手元の写しを、使える形にそろえる（app.init_settings_db・_settings_schema・ensure_schema_upgrades・ensure_settings_migrations）。
//!
//! 起動のはじめに1度だけ、次を順に行う。Python（app.py）と同じ手順・同じ言葉の記録で、結果の写し・マスター・控えのファイルが同じになる。
//!   1. マスターがまだ無いとき、旧い置き場（データの直下）の物、無ければ同梱の雛形から作る
//!   2. 別のマスターの写しなら退ける（<名>.other.bak）。壊れている写しは退ける（<名>.broken）
//!   3. マスターのほうが新しい（版。版が両側とも無ければ更新時刻）か、写しが読めないなら、マスターを写しへ取り込む
//!   4. 写しの持ち主（<名>.master.txt）を書き、表を作り、足りない列を足し、設定値の移行を1度だけ行う
//!   5. マスターがまだ無ければ、できた写しをマスターへ書き戻して作る
//!
//! 設定を読む・書く受け口（config::read_with・writer::transact）は、最初に ensure を呼ぶ。1つの処理（プロセス）で1度だけ行い、
//! Python が先に済ませていれば何も変わらない（取り込みも表の追加も済んでいる）。突き合わせ（tests/test_rust_settings_init.py）で、
//! 同じ初めの状態から Python と同じ結果になることを確かめてある。

use crate::config;
use crate::paths;
use crate::pyish;
use crate::settings;
use crate::writer;
use crate::{applog, Core};
use rusqlite::{Connection, ErrorCode, OpenFlags, Transaction, TransactionBehavior};
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};
use std::time::Duration;

const SCHEMA: &str = include_str!("settings_schema.sql");
/// 並列ライン数の既定と、対応済みの上限（app.PARALLEL_LINES_DEFAULT・PARALLEL_LINES_SUPPORTED_MAX）。
const PARALLEL_LINES_DEFAULT: i64 = 12;
const PARALLEL_LINES_SUPPORTED_MAX: i64 = 24;

/// 後方互換で足す列（ensure_schema_upgrades の順）。表が無い（読めない）ときは足さない。
const ADD_COLUMNS: &[(&str, &str, &str)] = &[
    ("jobs", "naming_mode", "TEXT NOT NULL DEFAULT 'fixed'"),
    ("jobs", "output_pattern", "TEXT NOT NULL DEFAULT ''"),
    ("text_layouts", "parse_json", "TEXT NOT NULL DEFAULT ''"),
    ("jobs", "comment", "TEXT NOT NULL DEFAULT ''"),
    ("jobs", "period_json", "TEXT NOT NULL DEFAULT ''"),
    ("jobs", "split_mode", "TEXT NOT NULL DEFAULT 'auto'"),
    ("jobs", "row_axis_mode", "TEXT NOT NULL DEFAULT 'first'"),
    ("jobs", "row_axis_index", "INTEGER NOT NULL DEFAULT 1"),
    ("jobs", "row_axis_name", "TEXT NOT NULL DEFAULT ''"),
    ("jobs", "extra_formats", "TEXT NOT NULL DEFAULT ''"),
    ("jobs", "index_columns", "TEXT NOT NULL DEFAULT ''"),
    ("jobs", "skip_if_unchanged", "INTEGER NOT NULL DEFAULT 0"),
    ("jobs", "source", "TEXT NOT NULL DEFAULT 'rne'"),
    ("jobs", "text_path", "TEXT NOT NULL DEFAULT ''"),
    ("jobs", "layout_id", "TEXT NOT NULL DEFAULT ''"),
    ("jobs", "recipe_id", "TEXT NOT NULL DEFAULT ''"),
    ("jobs", "query_id", "TEXT NOT NULL DEFAULT ''"),
    ("jobs", "query_out", "TEXT NOT NULL DEFAULT ''"),
    ("jobs", "variants_json", "TEXT NOT NULL DEFAULT ''"),
    ("jobs", "post_json", "TEXT NOT NULL DEFAULT ''"),
    ("jobs", "viewer_json", "TEXT NOT NULL DEFAULT ''"),
    ("jobs", "group_name", "TEXT NOT NULL DEFAULT ''"),
    ("jobs", "folder_json", "TEXT NOT NULL DEFAULT ''"),
    ("rne_columns", "classify_json", "TEXT NOT NULL DEFAULT ''"),
    ("rne_columns", "condition_json", "TEXT NOT NULL DEFAULT ''"),
    ("split_trials", "metrics", "TEXT NOT NULL DEFAULT ''"),
    ("job_runs", "metrics", "TEXT NOT NULL DEFAULT ''"),
    ("jobs", "split_shape", "TEXT NOT NULL DEFAULT 'auto'"),
    ("split_plans", "row_json", "TEXT NOT NULL DEFAULT ''"),
];

const SPLIT_PLANS: &str = "CREATE TABLE split_plans (rne_key TEXT NOT NULL,mode TEXT NOT NULL DEFAULT 'column',parts INTEGER NOT NULL,rne_path TEXT NOT NULL DEFAULT '',rne_mtime_ns TEXT NOT NULL DEFAULT '',rne_size INTEGER NOT NULL DEFAULT 0,columns_json TEXT NOT NULL,plan_json TEXT NOT NULL,keys_json TEXT NOT NULL,anchors_json TEXT NOT NULL DEFAULT '[]',row_json TEXT NOT NULL DEFAULT '',observed_speedup REAL,rows INTEGER,cols INTEGER,source TEXT NOT NULL DEFAULT '',proven_at TEXT NOT NULL,PRIMARY KEY(rne_key,mode,parts))";

type E = Result<(), String>;

/// 置き場の組（app.MASTER_SETTINGS_DB・SETTINGS_DB・OLD_SETTINGS_DB と雛形）。
struct Places {
    master: PathBuf,
    local: PathBuf,
    old: PathBuf,
    templates: Vec<PathBuf>,
}

fn places(core: &Core) -> Option<Places> {
    let b = core.bases()?;
    let cfg = core.config_dir()?;
    Some(Places {
        master: PathBuf::from(paths::join(&cfg, "app_settings.sqlite3")),
        local: settings::local_db(Path::new(&paths::py_path(&b.local_root))),
        old: PathBuf::from(paths::join(&b.data_root, "app_settings.sqlite3")),
        templates: vec![
            PathBuf::from(paths::join(&cfg, "app_settings.template.sqlite3")),
            PathBuf::from(paths::join(&paths::join(&b.program_root, "config"), "app_settings.template.sqlite3")),
        ],
    })
}

fn log(level: &str, msg: &str) {
    applog::write(&paths::local_root(), level, msg);
}

/// shutil.copy2（中身と更新時刻を写す）。
fn copy2(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::copy(src, dst)?;
    writer::keep_mtime(src, dst);
    Ok(())
}

/// 名前の語幹に足して、拡張子を付ける（Path.with_name(stem+x+suffix)）。
fn with_stem(p: &Path, extra: &str) -> PathBuf {
    let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = p.extension().map(|s| format!(".{}", s.to_string_lossy())).unwrap_or_default();
    p.with_file_name(format!("{stem}{extra}{ext}"))
}

/// Path.with_suffix(".x")。
fn with_suffix(p: &Path, suffix: &str) -> PathBuf {
    let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    p.with_file_name(format!("{stem}{suffix}"))
}

fn connect(local: &Path) -> Result<Connection, String> {
    let c = Connection::open_with_flags(
        local,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| format!("設定を開けません: {e}"))?;
    c.busy_timeout(Duration::from_secs(30)).map_err(|e| e.to_string())?;
    c.execute_batch("PRAGMA foreign_keys=ON").map_err(|e| e.to_string())?;
    Ok(c)
}

/// 書き込みの取引を、最初から書き手として始める（BEGIN IMMEDIATE）。
/// 既定（DEFERRED）は、読んだあとで書き手へ格上げするとき、別のプロセスが先に書き手になっていると、待たずに「database is locked」を返す
/// （待ち合って行き詰まるのを避ける SQLite の決まり。busy_timeout は効かない）。並列ラインが同時に起きる起動で、これが出ていた。
/// IMMEDIATE なら、錠が取れるまで busy_timeout（30 秒）まで待つ。
fn write_tx(c: &mut Connection) -> rusqlite::Result<Transaction<'_>> {
    c.transaction_with_behavior(TransactionBehavior::Immediate)
}

/// 表を整える手順の失敗。`busy` は「錠が取れなかった」（ほかのプロセスが書いている）で、写しが壊れているのではない。
struct SchemaFail {
    busy: bool,
    msg: String,
}

impl From<rusqlite::Error> for SchemaFail {
    fn from(e: rusqlite::Error) -> Self {
        let busy = matches!(e.sqlite_error_code(), Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked));
        SchemaFail { busy, msg: e.to_string() }
    }
}

impl From<String> for SchemaFail {
    fn from(msg: String) -> Self {
        SchemaFail { busy: false, msg }
    }
}

/// 1度だけ init を行う（失敗したら false）。
pub fn ensure(core: &Core) -> bool {
    static DONE: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());
    let Some(p) = places(core) else { return false };
    let mut done = DONE.lock().unwrap_or_else(|e| e.into_inner());
    if done.contains(&p.local) {
        return true;
    }
    match init(core) {
        Ok(()) => {
            done.push(p.local);
            drop(done);
            migrate_legacy(core); // 保存を呼ぶ（そこでまた ensure を通る）ので、錠を放してから
            true
        }
        Err(e) => {
            log("ERROR", &format!("SETTINGS_INIT_FAILED {e}"));
            false
        }
    }
}

/// 起動のはじめの手順を行う（app.init_settings_db）。失敗しても Python と同じく続けられる所は続け、記録に残す。
pub fn init(core: &Core) -> E {
    let p = places(core).ok_or("置き場を決められません")?;
    // 共有の users\<名前> は、本人だけのアクセス権で作る（中の Config を作る前に）
    if let Some(b) = core.bases().filter(|b| b.data_source == "user") {
        crate::privatedir::ensure_logged(Path::new(&b.data_root), "users").map_err(|e| e.to_string())?;
    }
    if let Some(d) = p.master.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    if let Some(d) = p.local.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    // 旧い置き場（アプリ直下・データの直下）の物は、1度だけマスターへ引き上げる
    if !p.master.exists() && p.old.is_file() {
        match copy2(&p.old, &p.master) {
            Ok(()) => log("INFO", &format!("設定DBを移行しました old={} master={}", p.old.display(), p.master.display())),
            Err(_) => log("ERROR", "SETTINGS_MASTER_SEED_FAILED"),
        }
    }
    // 無ければ、同梱の雛形から作る（設定の実体は配布物に含めない）
    if !p.master.exists() {
        for t in &p.templates {
            if !t.is_file() || !writer::readable(t) {
                continue;
            }
            match copy2(t, &p.master) {
                Ok(()) => {
                    log("INFO", &format!("設定DBを雛形から作りました template={} master={}", t.display(), p.master.display()));
                    break;
                }
                Err(_) => log("ERROR", "SETTINGS_TEMPLATE_SEED_FAILED"),
            }
        }
    }
    drop_foreign_cache(&p);
    pull(&p);
    // 持ち主の記録
    // すでに同じ中身なら書かない。書くたびに空へ切り詰めるので、同時に起きたほかのラインが空を読んで「別のマスターの写し」と取り違え、
    // 使用中の写しを取り上げてしまう
    let owner = p.local.with_file_name(crate::settings::OWNER);
    let now = config::owner_text(&p.master.to_string_lossy());
    let same = std::fs::read(&owner).is_ok_and(|raw| String::from_utf8(raw).is_ok_and(|had| had == now));
    if !same && std::fs::write(&owner, now).is_err() {
        log("ERROR", "SETTINGS_OWNER_WRITE_FAILED");
    }
    if let Err(e) = schema(&p.local) {
        // 錠が取れないだけ（ほかのラインが書いている）なら、控えは壊れていない。取り上げずに、失敗として返す
        if e.busy {
            log("ERROR", &format!("SETTINGS_SCHEMA_BUSY（控えは退避しません） {}", e.msg));
            return Err(e.msg);
        }
        // 開けない形の控えが残っていると画面が二度と出ない。退避して作り直す
        log("ERROR", &format!("SETTINGS_SCHEMA_FAILED（控えを退避して作り直します） {}", e.msg));
        let _ = std::fs::rename(&p.local, with_stem(&p.local, ".broken"));
        schema(&p.local).map_err(|e| e.msg)?;
    }
    upgrades(&p.local)?;
    migrations(core, &p.local);
    // マスターがまだ無ければ、初期状態の写しをマスターへ書き戻して作る
    if !p.master.exists() {
        writer::flush(&p.local, &p.master, "initial-seed");
    }
    Ok(())
}

/// 別のマスターの写しは退ける（_settings_drop_foreign_cache）。記録の無い写しは、これまでどおり版で比べる。
fn drop_foreign_cache(p: &Places) {
    let owner = p.local.with_file_name(crate::settings::OWNER);
    let Ok(raw) = std::fs::read(&owner) else { return };
    let Ok(had) = String::from_utf8(raw) else { return };
    let had = pyish::strip(&had).to_string();
    let now = config::owner_text(&p.master.to_string_lossy());
    // 空は、ほかのラインがいま書いている最中の記録（書き始めに空へ切り詰める）。別のマスターの物ではない
    if had.is_empty() || had == now || !p.local.is_file() {
        return;
    }
    let aside = with_stem(&p.local, ".other.bak");
    match std::fs::rename(&p.local, &aside) {
        Ok(()) => log(
            "INFO",
            &format!("SETTINGS_CACHE_FOREIGN moved_to={} was={had} now={now}（別のマスターの写しなので取り直します）", aside.display()),
        ),
        Err(_) => log("ERROR", "SETTINGS_CACHE_FOREIGN_MOVE_FAILED"),
    }
}

/// マスター → 写しの取り込み。開けるかを両側で確かめてから、版（無ければ更新時刻）で新旧を決める。
fn pull(p: &Places) {
    let (local_ok, master_ok) = (writer::readable(&p.local), writer::readable(&p.master));
    if p.master.is_file() && !master_ok {
        let size = std::fs::metadata(&p.master).map(|m| m.len()).unwrap_or(0);
        log(
            "ERROR",
            &format!(
                "SETTINGS_MASTER_BROKEN path={} size={size} detail=読めないので取り込みません（手元の控えをそのまま使います）",
                p.master.display()
            ),
        );
    }
    if p.local.is_file() && !local_ok {
        let broken = with_stem(&p.local, ".broken");
        match std::fs::rename(&p.local, &broken) {
            Ok(()) => log("ERROR", &format!("SETTINGS_LOCAL_BROKEN moved_to={}（マスターから取り直します）", broken.display())),
            Err(_) => log("ERROR", "SETTINGS_LOCAL_BROKEN_MOVE_FAILED"),
        }
    }
    let need = if !master_ok {
        false
    } else if !writer::readable(&p.local) {
        true
    } else {
        let (m, l) = (writer::revision_of(&p.master), writer::revision_of(&p.local));
        if m != 0 || l != 0 {
            m > l
        } else {
            match (std::fs::metadata(&p.master).and_then(|x| x.modified()), std::fs::metadata(&p.local).and_then(|x| x.modified())) {
                (Ok(m), Ok(l)) => m > l,
                _ => false,
            }
        }
    };
    let t = std::time::Instant::now();
    if need {
        if p.local.is_file() {
            let _ = copy2(&p.local, &with_suffix(&p.local, ".bak"));
        }
        // Python も同じ時期に取り込むので、下書きの名前は分ける（同じ名前へ両方が書くと壊れる）
        let tmp = with_suffix(&p.local, &format!(".pull.rust.{}.tmp", std::process::id()));
        let r = copy2(&p.master, &tmp).and_then(|_| writer::replace_retry(&tmp, &p.local));
        match r {
            Ok(()) => {
                let size = std::fs::metadata(&p.local).map(|m| m.len()).unwrap_or(0);
                log(
                    "INFO",
                    &format!(
                        "SETTINGS_PULL master->local elapsed={:.2}s size={size} rev={}",
                        t.elapsed().as_secs_f64(),
                        writer::revision_of(&p.local)
                    ),
                );
            }
            Err(e) => log("ERROR", &format!("SETTINGS_PULL_FAILED {e}")),
        }
    } else {
        log("INFO", &format!("SETTINGS_PULL skip(local up-to-date) elapsed={:.2}s", t.elapsed().as_secs_f64()));
    }
}

/// 表を作る（_settings_schema）。
fn schema(local: &Path) -> Result<(), SchemaFail> {
    let mut c = connect(local)?;
    let tx = write_tx(&mut c)?;
    tx.execute_batch(SCHEMA)?;
    tx.execute("INSERT OR REPLACE INTO schema_info(key,value) VALUES('schema_version','2')", [])?;
    Ok(tx.commit()?)
}

fn columns(c: &Connection, table: &str) -> Vec<String> {
    c.prepare(&format!("SELECT name FROM pragma_table_info('{table}')"))
        .and_then(|mut s| s.query_map([], |r| r.get::<_, String>(0)).and_then(|m| m.collect()))
        .unwrap_or_default()
}

/// 既存の写しへ、後方互換で列を足す（ensure_schema_upgrades）。
fn upgrades(local: &Path) -> E {
    let mut c = connect(local)?;
    let tx = write_tx(&mut c).map_err(|e| e.to_string())?;
    // 列の有無は、はじめに1度だけ読む（Python と同じ）
    let tables = ["jobs", "text_layouts", "rne_columns", "split_trials", "job_runs", "split_plans"];
    let have: Vec<(&str, Vec<String>)> = tables.iter().map(|t| (*t, columns(&tx, t))).collect();
    let cols = |t: &str| have.iter().find(|(n, _)| *n == t).map(|(_, v)| v.clone()).unwrap_or_default();
    for (t, name, ddl) in ADD_COLUMNS.iter() {
        if *t == "split_plans" {
            continue; // 下で分け方ごとの鍵の作り直しと一緒に扱う
        }
        let cur = cols(t);
        // jobs は表があれば必ず足す。ほかの表は、あるときだけ（無い表へ足さない）
        if *t != "jobs" && cur.is_empty() {
            continue;
        }
        if !cur.iter().any(|x| x == name) {
            tx.execute(&format!("ALTER TABLE {t} ADD COLUMN {name} {ddl}"), []).map_err(|e| e.to_string())?;
        }
    }
    let sp = cols("split_plans");
    if !sp.is_empty() && !sp.iter().any(|x| x == "mode") {
        // 割り当ては分け方ごとに持つ。鍵は作り直すしかないので、古い表の中身を列分割として移し替える
        tx.execute("ALTER TABLE split_plans RENAME TO split_plans_old", []).map_err(|e| e.to_string())?;
        tx.execute(SPLIT_PLANS, []).map_err(|e| e.to_string())?;
        tx.execute(
            "INSERT INTO split_plans(rne_key,mode,parts,rne_path,rne_mtime_ns,rne_size,columns_json,plan_json,keys_json,anchors_json,row_json,observed_speedup,rows,cols,source,proven_at) SELECT rne_key,'column',parts,rne_path,rne_mtime_ns,rne_size,columns_json,plan_json,keys_json,anchors_json,'',observed_speedup,rows,cols,source,proven_at FROM split_plans_old",
            [],
        )
        .map_err(|e| e.to_string())?;
        tx.execute("DROP TABLE split_plans_old", []).map_err(|e| e.to_string())?;
        log("INFO", "SCHEMA_UPGRADE split_plans 分け方ごとに保存できるようにしました（既存は列分割として引き継ぎ）");
    } else if !sp.is_empty() && !sp.iter().any(|x| x == "row_json") {
        tx.execute("ALTER TABLE split_plans ADD COLUMN row_json TEXT NOT NULL DEFAULT ''", []).map_err(|e| e.to_string())?;
    }
    tx.commit().map_err(|e| e.to_string())
}

/// 保存された1行（app._decode_setting）。読めなければ Err。
fn decode(value: &str, kind: &str) -> Result<Value, String> {
    match kind {
        "json" => serde_json::from_str(value).map_err(|e| e.to_string()),
        "bool" => Ok(Value::Bool(value == "1")),
        "int" => match pyish::int_text(value) {
            Ok(Some(i)) => Ok(Value::from(i)),
            _ => Err(format!("数ではありません: {value}")),
        },
        _ => Ok(Value::String(value.to_string())),
    }
}

/// 実行の記録（run_history）→ 日ごとの集計（made_daily）。形式は、出力ファイルの拡張子から決める。
const MADE_FROM_HISTORY: &str = "INSERT OR IGNORE INTO made_daily(day,job_id,format,job_name,runs,rows) \
    SELECT substr(finished_at,1,10),job_id,CASE \
      WHEN lower(output_file) LIKE '%.parquet' THEN 'parquet' WHEN lower(output_file) LIKE '%.accdb' THEN 'accdb' \
      WHEN lower(output_file) LIKE '%.xlsx' THEN 'xlsx' WHEN lower(output_file) LIKE '%.csv' THEN 'csv' \
      WHEN lower(output_file) LIKE '%.txt' THEN 'txt' WHEN lower(output_file) LIKE '%.sqlite%' THEN 'sqlite3' ELSE '' END,\
      coalesce(max(job_name),''),count(*),max(rows) FROM run_history \
    WHERE status='ok' AND coalesce(job_id,'')<>'' AND length(finished_at)>=10 GROUP BY 1,2,3;\
    INSERT OR REPLACE INTO schema_info(key,value) VALUES('migrated_made_daily','1')";

/// 設定値そのものの移行。実施済みを schema_info へ記録して、1度だけ行う（ensure_settings_migrations）。
fn migrations(core: &Core, local: &Path) {
    let r = (|| -> Result<bool, String> {
        let mut c = connect(local)?;
        let tx = write_tx(&mut c).map_err(|e| e.to_string())?;
        let done: Vec<String> = tx
            .prepare("SELECT key FROM schema_info WHERE key LIKE 'migrated_%'")
            .and_then(|mut s| s.query_map([], |r| r.get::<_, String>(0)).and_then(|m| m.collect()))
            .map_err(|e| e.to_string())?;
        let mut row: Option<(String, String)> =
            tx.query_row("SELECT value,value_type FROM app_settings WHERE key='settings'", [], |r| Ok((r.get(0)?, r.get(1)?))).ok();
        let now = core.now().format("%Y-%m-%dT%H:%M:%S").to_string();
        let as_map = |row: &(String, String)| -> Result<Map<String, Value>, String> {
            match decode(&row.0, &row.1)? {
                Value::Object(m) => Ok(m),
                v if !pyish::truthy(&v) => Ok(Map::new()),
                _ => Err("設定が辞書ではありません".into()),
            }
        };
        let store = |tx: &Connection, m: Map<String, Value>| -> Result<(String, String), String> {
            let (enc, kind) = writer::encode_setting(&Value::Object(m));
            tx.execute("UPDATE app_settings SET value=?,value_type=?,updated_at=? WHERE key='settings'", rusqlite::params![enc, kind, now])
                .map_err(|e| e.to_string())?;
            Ok((enc, kind.to_string()))
        };
        let has12 = done.iter().any(|k| k == "migrated_parallel_lines_12");
        if !has12 {
            if let Some(r) = &row {
                let mut s = as_map(r)?;
                let six = s.get("api_parallel_lines").is_some_and(|v| matches!(v, Value::Number(n) if n.as_f64() == Some(6.0)));
                if six {
                    s.insert("api_parallel_lines".into(), Value::from(PARALLEL_LINES_DEFAULT));
                    row = Some(store(&tx, s)?);
                    log("INFO", &format!("SETTINGS_MIGRATION api_parallel_lines 6 -> {PARALLEL_LINES_DEFAULT}"));
                }
            }
            tx.execute("INSERT OR REPLACE INTO schema_info(key,value) VALUES('migrated_parallel_lines_12','1')", [])
                .map_err(|e| e.to_string())?;
        }
        let has_made = done.iter().any(|k| k == "migrated_made_daily");
        if !has_made {
            // 残っている実行の記録から、日ごとの集計を起こす（大きさは残っていないので、回数と行数だけ）
            tx.execute_batch(MADE_FROM_HISTORY).map_err(|e| e.to_string())?;
        }
        if done.iter().any(|k| k == "migrated_parallel_max_lines_24") {
            tx.commit().map_err(|e| e.to_string())?;
            return Ok(!has12 || !has_made);
        }
        if let Some(r) = &row {
            let mut s = as_map(r)?;
            let raw = s.get("api_parallel_max_lines").cloned().unwrap_or(Value::from(0));
            let current = if pyish::truthy(&raw) {
                match pyish::int_opt(&raw) {
                    Ok(Some(i)) => i,
                    Ok(None) => return Err("api_parallel_max_lines を数にできません".into()),
                    Err(_) => i64::MAX,
                }
            } else {
                0
            };
            // 旧版の上限8が保存されたままだと、対応済みの24を選んでも黙って8へ切り詰められる
            if 0 < current && current < PARALLEL_LINES_SUPPORTED_MAX {
                s.insert("api_parallel_max_lines".into(), Value::from(PARALLEL_LINES_SUPPORTED_MAX));
                store(&tx, s)?;
                log("INFO", &format!("SETTINGS_MIGRATION api_parallel_max_lines {current} -> {PARALLEL_LINES_SUPPORTED_MAX}"));
            }
        }
        tx.execute("INSERT OR REPLACE INTO schema_info(key,value) VALUES('migrated_parallel_max_lines_24','1')", [])
            .map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(true)
    })();
    match r {
        Ok(true) => writer::mark_dirty(core),
        Ok(false) => {}
        Err(_) => log("ERROR", "SETTINGS_MIGRATION_FAILED key=api_parallel_max_lines"),
    }
}

/// 古い config.json（設定をまだ SQLite へ移す前の版）があり、設定が空なら、取り込んで app_settings へ移す（app.migrate_legacy_settings）。
/// 取り込めない（辞書でない・読めない・保存できない）ときは触らない。
fn migrate_legacy(core: &Core) {
    let (Some(p), Some(b)) = (places(core), core.bases()) else { return };
    let legacy = PathBuf::from(paths::join(&b.data_root, "config.json"));
    if !legacy.is_file() {
        return;
    }
    let count: i64 = connect(&p.local)
        .and_then(|c| c.query_row("SELECT COUNT(*) FROM app_settings", [], |r| r.get(0)).map_err(|e| e.to_string()))
        .unwrap_or(-1);
    if count != 0 {
        return;
    }
    let Ok(raw) = std::fs::read(&legacy) else { return };
    let Ok(Value::Object(data)) = serde_json::from_slice::<Value>(raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&raw)) else { return };
    if writer::save_legacy(core, &data).is_err() {
        return;
    }
    writer::flush_soon(core, "config-save");
    let backup = PathBuf::from(paths::join(&b.data_root, "config.migrated.json"));
    if !backup.exists() {
        let _ = copy2(&legacy, &backup);
    }
    let _ = std::fs::remove_file(&legacy);
    log("INFO", &format!("config.jsonをapp_settings.sqlite3へ移行しました backup={}", backup.display()));
}
