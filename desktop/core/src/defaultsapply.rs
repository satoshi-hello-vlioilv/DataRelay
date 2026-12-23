//! 置き場の既定を、このPCの手元の設定へ当てる（POST /api/defaults/apply。lib/navi_web.py の defaults_apply・_apply_defaults、lib/navi_defaults.py の picks・backup）。
//!
//! 当て方は 3 つ: overwrite（既定にある物は既定の中身にする）・add（既定にあって手元に無い物だけを足す）・keep（何も変えない）。
//! どれを選んでも、当てる前に手元の設定の控え（data\backup\）を取る。当てたあとは、手元の印（data.json）に「この既定まで答えた」を残す。
//! 共有の設定を使ってきた写しは、先に手元へ移す支度をして（migrate）、開き直したあとで当てる（印の pending。tick）。

use crate::bundle;
use crate::config::{self, Pass};
use crate::defaults::{self, Defaults, COMMON_KEYS};
use crate::http::{Ask, Reply};
use crate::paths::{self, Bases};
use crate::routes::Core;
use crate::{masters, pyish, restart, writer};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

type R<T> = Result<T, Pass>;

const MODES: [&str; 3] = ["overwrite", "add", "keep"];
/// 控えを残す数（古い物から消す）。
const BACKUP_KEEP: usize = 10;

fn fail(status: u16, msg: &str) -> Reply {
    Reply::error(status, msg)
}

/// 選んだ当て方で、部分ごとに当てる名前（`navi_defaults.picks`）。上書き＝add+change、差分追加＝add、今のまま＝なし。
fn picks(mode: &str, dif: &Value) -> Map<String, Value> {
    let take: &[&str] = match mode {
        "overwrite" => &["add", "change"],
        "add" => &["add"],
        _ => &[],
    };
    let mut out = Map::new();
    for (p, v) in dif.as_object().cloned().unwrap_or_default() {
        let names: Vec<Value> = take.iter().flat_map(|k| v.get(*k).and_then(Value::as_array).cloned().unwrap_or_default()).collect();
        out.insert(p, Value::Array(names));
    }
    out
}

fn names_in(pick: &Map<String, Value>, part: &str) -> Vec<String> {
    pick.get(part).and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default()
}

/// 当てる部分の中身を、選んだ名前だけに絞る（`only`）。
fn only(part: &str, body: &Value, names: &[String]) -> R<Value> {
    let mut m = body.as_object().cloned().ok_or(Pass)?;
    let (key, field) = match part {
        "schedules" => ("jobs", "job_name"),
        "jobs" => ("jobs", "name"),
        "layouts" => ("layouts", "name"),
        "recipes" => ("recipes", "name"),
        _ => ("queries", "name"),
    };
    let items: Vec<Value> = match m.get(key) {
        None | Some(Value::Null) => vec![],
        Some(Value::Array(a)) => a.clone(),
        Some(v) if !pyish::truthy(v) => vec![],
        Some(_) => return Err(Pass),
    };
    let mut kept = Vec::new();
    for x in items {
        let name = defaults::text_of(x.as_object().ok_or(Pass)?.get(field))?;
        if names.contains(&name) {
            kept.push(x);
        }
    }
    m.insert(key.into(), Value::Array(kept));
    Ok(Value::Object(m))
}

/// 当てる前の控え（`navi_defaults.backup`。data\backup\<時刻>-<label>\）。古い物は BACKUP_KEEP 個まで残す。→ 控えのフォルダー。
fn backup(core: &Core, data_root: &str, files: &[(&str, std::path::PathBuf)], label: &str) -> R<String> {
    let root = Path::new(data_root).join("backup");
    let dest = root.join(format!("{}-{label}", core.now().format("%Y%m%d-%H%M%S")));
    std::fs::create_dir_all(&dest).map_err(|_| Pass)?;
    for (name, src) in files {
        if src.is_dir() {
            copy_dir(src, &dest.join(name)).map_err(|_| Pass)?;
        } else if src.is_file() {
            if let Some(up) = dest.join(name).parent() {
                std::fs::create_dir_all(up).map_err(|_| Pass)?;
            }
            std::fs::copy(src, dest.join(name)).map_err(|_| Pass)?;
            writer::keep_mtime(src, &dest.join(name));
        }
    }
    let mut olds: Vec<_> = std::fs::read_dir(&root).map_err(|_| Pass)?.flatten().filter(|e| e.path().is_dir()).map(|e| e.path()).collect();
    olds.sort();
    let drop = olds.len().saturating_sub(BACKUP_KEEP);
    for x in olds.into_iter().take(drop) {
        let _ = std::fs::remove_dir_all(x);
    }
    Ok(crate::paths::py_path(&dest.to_string_lossy()))
}

fn copy_dir(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for e in std::fs::read_dir(src)? {
        let e = e?;
        if e.file_type()?.is_dir() {
            copy_dir(&e.path(), &dst.join(e.file_name()))?;
        } else {
            std::fs::copy(e.path(), dst.join(e.file_name()))?;
        }
    }
    Ok(())
}

/// POST /api/defaults/apply
pub(crate) fn post_apply(core: &Core, ask: &Ask, _: &[String]) -> Reply {
    apply(core, ask).unwrap_or_else(|_| Reply::pass())
}

fn apply(core: &Core, ask: &Ask) -> R<Reply> {
    let data: Map<String, Value> = crate::writer::body_object(ask, false)?;
    let mode = defaults::text_of(data.get("mode"))?;
    if !MODES.contains(&mode.as_str()) {
        return Ok(fail(400, &format!("当て方が分かりません: {}", pyish::repr_str(&mode))));
    }
    let cfg = config::read(core)?;
    let bases = core.bases().ok_or(Pass)?;
    let kind = defaults::offer_kind(core, &bases.data_source)?;
    if kind.is_empty() {
        return Ok(fail(400, "このPCは配布から写したアプリではないので、既定の設定は当てません"));
    }
    let why = restart::block_reason(core)?;
    if !why.is_empty() {
        return Ok(fail(409, &format!("{why}。終わってから選んでください")));
    }
    let (base, _) = defaults::where_of(core, &cfg)?;
    let (d, rwhy) = defaults::read_checked(&base)?;
    if kind == "migrate" {
        return migrate(core, &cfg, &bases, d.as_ref(), &mode);
    }
    let Some(d) = d else { return Ok(fail(400, &if rwhy.is_empty() { "既定の設定がありません".to_string() } else { rwhy })) };
    let result = apply_defaults(core, &cfg, &bases, &base, &d, &mode, &mode)?;
    let id = d.manifest.get("id").cloned().unwrap_or(Value::Null);
    super::defaultswrite::write_mark(core, &bases.data_root, &[("ack", id), ("lastMode", json!(mode)), ("pending", Value::Null)])?;
    let mut out = result;
    out.insert("ok".into(), json!(true));
    out.insert("restart".into(), json!(false));
    Ok(Reply::json(200, &Value::Object(out)))
}

/// 共有の設定を使ってきた写しを、手元へ移す支度をする。データの基準が変わるので、開き直して効く。
/// 今のまま・差分追加は、今の設定（共有）を手元へ写す。上書きは空から始める。既定を当てるのは開き直したあと（印の pending）。
fn migrate(core: &Core, cfg: &Map<String, Value>, bases: &Bases, d: Option<&Defaults>, mode: &str) -> R<Reply> {
    // 移す先は、共有のユーザーのフォルダー（届かなければアプリの data）
    let place = bases.place.as_ref().map(PathBuf::from);
    let dest = paths::user_dir(place.as_deref(), &paths::real_env).unwrap_or_else(|| Path::new(&bases.program_root).join(paths::DATA_DIR));
    if dest.join(paths::DATA_MARK).is_file() {
        return Ok(Reply::json(200, &json!({"ok": false, "error": "もう移してあります（開き直すと効きます）"})));
    }
    let id = d.and_then(|d| d.manifest.get("id")).cloned();
    let carry = mode != "overwrite";
    // 移す先が共有の users\<名前> なら、本人だけのアクセス権で作ってから写す
    if let Err(e) = crate::privatedir::ensure_logged(&dest, "users") {
        return Ok(fail(400, &format!("手元へ移せません: {e}")));
    }
    let copied = match carry_settings(core, cfg, bases, &dest, carry) {
        Ok(v) => v,
        Err(e) => return Ok(fail(400, &format!("手元へ移せません: {e}"))),
    };
    let pending = if d.is_some() && mode != "keep" { json!({"mode": mode, "id": id}) } else { Value::Null };
    let to = dest.to_string_lossy();
    super::defaultswrite::write_mark(
        core,
        &to,
        &[
            ("origin", json!(if carry { "shared" } else { "defaults" })),
            ("movedFrom", json!(bases.data_root)),
            ("pending", pending),
            ("ack", id.unwrap_or(json!(""))),
        ],
    )?;
    // 作業用の写し（cache）は、開き直したときに settings_init が退ける（共有の正本の写しなので）
    core.log(&format!("DEFAULTS_MIGRATE mode={mode} from={} to={to} rne={}", bases.data_root, copied.len()));
    Ok(Reply::json(200, &json!({"ok": true, "restart": true, "copied": copied, "to": to})))
}

/// 移す先を作り、carry なら今の設定と、対象が相対の道で指している RNE（アプリのフォルダーの .\rne など）を同じ相対の場所へ写す。→ 写した RNE。
fn carry_settings(core: &Core, cfg: &Map<String, Value>, bases: &Bases, dest: &Path, carry: bool) -> std::io::Result<Vec<String>> {
    std::fs::create_dir_all(dest.join("Config"))?;
    let mut copied: Vec<String> = Vec::new();
    if !carry {
        return Ok(copied);
    }
    writer::flush_now(core, "defaults-migrate");
    let conf = core.config_dir().ok_or_else(|| std::io::Error::other("設定の置き場が分かりません"))?;
    std::fs::copy(Path::new(&conf).join("app_settings.sqlite3"), dest.join("Config").join("app_settings.sqlite3"))?;
    let root = std::fs::canonicalize(&bases.data_root)?;
    for j in masters::jobs(cfg).iter().filter_map(Value::as_object) {
        let raw = pyish::strip(&pyish::text_or_empty(j.get("rne_path"))).to_string();
        let is_rne = matches!(pyish::text_or_empty(j.get("source")).as_str(), "" | "rne");
        if !is_rne || raw.is_empty() || paths::is_absolute(&raw) || raw.starts_with('\\') {
            continue;
        }
        // 両側を正規化して比べる（短い名前・リンクの道だと、そのままでは外と判定される）
        let Some(src) = config::rne_path(core, j, cfg).and_then(|p| std::fs::canonicalize(p).ok()).filter(|p| p.is_file()) else {
            continue;
        };
        let Ok(rel) = src.strip_prefix(&root) else { continue };
        let name = rel.to_string_lossy().replace('\\', "/");
        if !copied.contains(&name) {
            let to = dest.join(rel);
            std::fs::create_dir_all(to.parent().unwrap_or(dest))?;
            std::fs::copy(&src, to)?;
            copied.push(name);
        }
    }
    Ok(copied)
}

/// 既定 d を、いまの手元の設定へ mode で当てる（`_apply_defaults`）。当てる前に控えを取る（控えの名前の終わりは label）。→ 何をしたか。
fn apply_defaults(
    core: &Core,
    cfg: &Map<String, Value>,
    bases: &Bases,
    base: &str,
    d: &Defaults,
    mode: &str,
    label: &str,
) -> R<Map<String, Value>> {
    let jobs: Vec<&Value> = masters::jobs(cfg).iter().collect();
    let mut local = Vec::new();
    for p in bundle::PARTS {
        local.push((p, bundle::part_payload(core, cfg, p, &jobs, false)?));
    }
    let dif = defaults::diff(d, &local, base, &bases.data_root)?;
    let pick = picks(mode, &dif);
    let mut done: Map<String, Value> = pick.clone();
    let mut out = Map::new();
    out.insert("mode".into(), json!(mode));
    if mode == "keep" {
        out.insert("done".into(), Value::Object(done));
        return Ok(out);
    }
    writer::flush_now(core, "defaults-backup");
    let data_root = &bases.data_root;
    let config_dir = core.config_dir().ok_or(Pass)?;
    let kept = backup(
        core,
        data_root,
        &[("app_settings.sqlite3", Path::new(&config_dir).join("app_settings.sqlite3")), ("rne", Path::new(data_root).join("rne"))],
        label,
    )?;
    let part = |p: &str| d.parts.iter().find(|(k, _)| *k == p).map(|(_, v)| v.clone()).unwrap_or(Value::Null);
    // 順番が要る。対象は読取マスタ・結合マスタ・クエリを名前で引き、予定は対象を名前で引く（持ち込みと同じ）
    for (p, how) in [("layouts", &masters::LAYOUT_IMPORT), ("recipes", &masters::RECIPE_IMPORT), ("queries", &crate::mqueries::IMPORT)] {
        let names = names_in(&pick, p);
        let body = part(p);
        if !names.is_empty() && pyish::truthy(&body) {
            let (items, _skipped) = masters::read_import_value(only(p, &body, &names)?, how)?;
            masters::merge_items(core, items, how)?;
        }
    }
    // 予定: 上書きは既定にある予定へ置き換える。差分追加は、いま足した対象の予定だけ（手元の対象へ勝手に自動実行を足さない）
    let sched_names: Vec<String> = if mode == "overwrite" {
        names_in(&pick, "schedules")
    } else {
        let have = defaults::names_of("schedules", &part("schedules"))?;
        let added: Vec<String> = dif
            .get("jobs")
            .and_then(|j| j.get("add"))
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
            .unwrap_or_default();
        added.into_iter().filter(|n| have.contains(n)).collect()
    };
    done.insert("schedules".into(), json!(sched_names));
    let job_names = names_in(&pick, "jobs");
    let jobs_body = part("jobs");
    let sched_body = part("schedules");
    let settings = d.settings.clone();
    let pick_jobs = !job_names.is_empty() && pyish::truthy(&jobs_body);
    let jobs_val = if pick_jobs { Some(only("jobs", &jobs_body, &job_names)?) } else { None };
    let jobs_items = jobs_val.as_ref().map(bundle::jobs_import).transpose()?;
    let sched_val =
        if !sched_names.is_empty() && pyish::truthy(&sched_body) { Some(only("schedules", &sched_body, &sched_names)?) } else { None };
    let sched_items = sched_val.as_ref().map(bundle::schedules_import).transpose()?;
    let overwrite_settings = mode == "overwrite" && settings.is_some();
    if !overwrite_settings {
        done.insert("settings".into(), json!([]));
    }
    writer::transact(core, |tx, lines| {
        let mut c = config::load(core, tx)?;
        if let Some((items, _)) = jobs_items {
            bundle::merge_jobs(&mut c, items)?;
        }
        if let Some((items, _)) = sched_items {
            if !items.is_empty() {
                bundle::merge_schedules(&mut c, items)?;
            }
        }
        if let (true, Some(st)) = (overwrite_settings, settings.as_ref()) {
            if let Some(Value::Object(top)) = st.get("top").filter(|v| pyish::truthy(v)) {
                for (k, v) in top {
                    if COMMON_KEYS.contains(&k.as_str()) {
                        c.insert(k.clone(), v.clone());
                    }
                }
            }
            if let Some(Value::Object(extra)) = st.get("settings").filter(|v| pyish::truthy(v)) {
                let cur = c.entry("settings").or_insert_with(|| json!({}));
                let m = cur.as_object_mut().ok_or(Pass)?;
                for (k, v) in extra {
                    m.insert(k.clone(), v.clone());
                }
            }
        }
        writer::save_in(core, tx, &c, false, lines)?;
        Ok(())
    })?;
    writer::flush_soon(core, "config-save");
    // RNE
    let rne_dir = Path::new(data_root).join("rne");
    std::fs::create_dir_all(&rne_dir).map_err(|_| Pass)?;
    for name in names_in(&pick, "rne") {
        if d.rne.contains(&name) {
            std::fs::copy(Path::new(base).join(defaults::DIR).join("rne").join(&name), rne_dir.join(&name)).map_err(|_| Pass)?;
        }
    }
    let counts: Map<String, Value> = done.iter().map(|(k, v)| (k.clone(), json!(v.as_array().map_or(0, Vec::len)))).collect();
    core.log(&format!(
        "DEFAULTS_APPLIED mode={mode} id={} backup={kept} done={}",
        pyish::py_str(d.manifest.get("id").unwrap_or(&Value::Null)),
        pyish::py_str(&Value::Object(counts))
    ));
    out.insert("done".into(), Value::Object(done));
    out.insert("backup".into(), json!(kept));
    Ok(out)
}

/// 巡回の錠（`DEFAULTS_LOCK`）。取れなければ今回は見送る（画面の当てる操作と重ならないよう、待たない）。
static TICK_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// 巡回（既定を当てる・印を付ける）が動いている最中か。当て終わる前（設定は入ったが印がまだ）に「3 択を聞く」と答えて、
/// 聞かなくてよい既定を聞いてしまわないよう、GET /api/defaults/offer が見る。
pub(crate) fn tick_busy() -> bool {
    TICK_LOCK.try_lock().is_err()
}

/// 起動の少しあとと、配る版を確かめるたびに呼ぶ（`navi_web.defaults_tick`）。手元の写しで、聞かずに済むことをする:
/// 手元が空（新しく写した）なら既定をそのまま当てる・開き直す前に選んだ当て方（印の pending）があれば当てる・
/// 既定が新しくなっても手元との違いが 1 つも無ければ、聞かずに「答えた」と印を付ける。
/// 失敗は記録に残して見送る（Python の DEFAULTS_TICK_FAILED と同じ。次の巡回でまた試す）。
pub fn tick(core: &Core) {
    let Ok(_lock) = TICK_LOCK.try_lock() else { return };
    if tick_once(core).is_err() {
        core.log("DEFAULTS_TICK_FAILED note=既定の設定を確かめられませんでした（次の巡回でもう一度試します）");
    }
}

fn tick_once(core: &Core) -> R<()> {
    let bases = core.bases().ok_or(Pass)?;
    if defaults::offer_kind(core, &bases.data_source)? != "update" {
        return Ok(());
    }
    let data_root = bases.data_root.as_str();
    let mark = match defaults::read_mark(data_root)? {
        Some(m) => m,
        None => {
            super::defaultswrite::write_mark(core, data_root, &[("origin", json!("new"))])?;
            defaults::read_mark(data_root)?.ok_or(Pass)?
        }
    };
    let cfg = config::read(core)?;
    let (base, _) = defaults::where_of(core, &cfg)?;
    let (d, _) = defaults::read_checked(&base)?;
    let Some(d) = d else { return Ok(()) };
    let id = d.manifest.get("id").cloned().unwrap_or(Value::Null);
    let running = || core.runner().is_some_and(|r| r.is_running());
    let local = || defaults::local_payloads(core, &cfg);
    let pending = mark.get("pending").filter(|p| pyish::truthy(p));
    if let Some(p) = pending.filter(|p| p.get("id").unwrap_or(&Value::Null) == &id && !running()) {
        // 開き直す前に選んだ当て方（無い・空なら差分追加）
        let mode = match p.get("mode").filter(|m| pyish::truthy(m)) {
            None => "add".to_string(),
            Some(Value::String(s)) if MODES.contains(&s.as_str()) => s.clone(),
            Some(_) => return Err(Pass),
        };
        apply_defaults(core, &cfg, &bases, &base, &d, &mode, "pending")?;
        super::defaultswrite::write_mark(core, data_root, &[("pending", Value::Null), ("ack", id), ("lastMode", json!(mode))])?;
    } else if mark.get("ack").unwrap_or(&Value::Null) != &id && defaults::has_data(&local()?)? {
        // 既定が新しくなっても、手元との違いが 1 つも無ければ聞かない（選ぶ意味のない 3 択を出さない）
        let dif = defaults::diff(&d, &local()?, &base, data_root)?;
        let differs = bundle::PARTS.iter().chain(["rne"].iter()).any(|p| {
            ["add", "change"].iter().any(|k| dif.get(*p).and_then(|v| v.get(*k)).and_then(Value::as_array).is_some_and(|a| !a.is_empty()))
        });
        if !differs {
            super::defaultswrite::write_mark(core, data_root, &[("ack", id), ("lastMode", json!("same"))])?;
        }
    } else if mark.get("ack").unwrap_or(&Value::Null) != &id && !defaults::has_data(&local()?)? && !running() {
        apply_defaults(core, &cfg, &bases, &base, &d, "overwrite", "first")?;
        super::defaultswrite::write_mark(core, data_root, &[("ack", id), ("lastMode", json!("first"))])?;
        let saved = pyish::py_str(d.manifest.get("savedAt").unwrap_or(&json!("")));
        if let Some(runner) = core.runner() {
            let detail = format!("置き場の既定の設定（{saved}）を、このPCの手元に入れました");
            runner.lock_cmds(|c| c.add_alert("info", "既定の設定から始めました", &detail, &[], core.now()));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 巡回が動いている間（TICK_LOCK を持っている間）だけ busy。持ち主が居なくなれば busy ではない。
    #[test]
    fn tick_busy_follows_the_lock() {
        // 他の試験が巡回を流さない（この静的な鍵を使うのはここだけ）ので、持つ前は空いている
        assert!(!tick_busy());
        let guard = TICK_LOCK.lock().unwrap();
        assert!(tick_busy());
        drop(guard);
        assert!(!tick_busy());
    }
}
