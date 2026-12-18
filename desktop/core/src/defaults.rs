//! 置き場の「既定の設定」の読み取り（lib/navi_defaults.py・lib/navi_web.py の defaults_state・defaults_offer）。
//!   GET /api/defaults       … 置き場の既定の中身と、このPCの登録（既定へ入れる候補）
//!   GET /api/defaults/offer … 起動時に画面が聞く「3択を出すか」
//!
//! 置き場の `defaults\` は、manifest.json（何が入っているか）・jobs.json 〜 m-queries.json（持ち出しと同じ形）・settings.json・rne\ からなる。
//! ここは読むだけ。書く・当てる側（保存・取り外し・当て方の 3 択）は段を分けて足す。
//! 3 択を出す場合（手元との違いと「開き直してよいか」を添える）は、まだ Python が答える（Rust は書かずに回す）。

use crate::bundle;
use crate::config::{self, Json, Pass};
use crate::http::{Ask, Reply};
use crate::routes::Core;
use crate::{masters, paths, pyish, release};
use serde_json::{json, Map, Value};
use std::path::Path;

type R<T> = Result<T, Pass>;

pub(crate) const DIR: &str = "defaults";
pub(crate) const KIND: &str = "datarelay-defaults";
pub(crate) const SETTINGS_KIND: &str = "datarelay-settings";
/// 共通設定として渡す項目（navi_defaults.COMMON_KEYS）。
pub(crate) const COMMON_KEYS: [&str; 5] = ["default_output_folder", "text_folder", "rne_folder", "backup_folder", "accdb_template"];
/// 手元の形（data.json の印・既定の設定から始める）を使うデータの出どころ（navi_paths.HAND_SOURCES）。
pub(crate) const HAND_SOURCES: [&str; 2] = ["pc", "user"];

/// 置き場の既定（navi_defaults.read の答え）。
pub(crate) struct Defaults {
    pub(crate) manifest: Map<String, Value>,
    /// 部分ごとの中身（読めなければ null）。bundle::PARTS の並び
    pub(crate) parts: Vec<(&'static str, Value)>,
    pub(crate) settings: Option<Map<String, Value>>,
    /// 置いてある RNE の名前
    pub(crate) rne: Vec<String>,
}

/// `navi_defaults._read_json`: 読めなければ None（OSError・ValueError）。Python と同じに読めると言えない書き方は Pass。
fn read_json(path: &Path) -> R<Option<Value>> {
    let Ok(bytes) = std::fs::read(path) else { return Ok(None) };
    let body = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
    let Ok(text) = std::str::from_utf8(body) else { return Ok(None) };
    match config::py_json(text) {
        Json::Ok(v) => Ok(Some(v)),
        Json::Bad => Ok(None),
        Json::Unsure => Err(Pass),
    }
}

pub(crate) fn read(base: &str) -> R<Option<Defaults>> {
    let dir = Path::new(base).join(DIR);
    let Some(Value::Object(manifest)) = read_json(&dir.join("manifest.json"))? else { return Ok(None) };
    if manifest.get("kind").and_then(Value::as_str) != Some(KIND) {
        return Ok(None);
    }
    let mut parts = Vec::new();
    for p in bundle::PARTS {
        parts.push((p, read_json(&dir.join(bundle::file_of(p)))?.unwrap_or(Value::Null)));
    }
    let settings = match read_json(&dir.join("settings.json"))? {
        Some(Value::Object(m)) if m.get("kind").and_then(Value::as_str) == Some(SETTINGS_KIND) => Some(m),
        _ => None,
    };
    let mut rne: Vec<String> = std::fs::read_dir(dir.join("rne"))
        .map(|rd| rd.flatten().filter(|e| e.path().is_file()).map(|e| e.file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    rne.sort();
    Ok(Some(Defaults { manifest, parts, settings, rne }))
}

/// `[str(x.get(field) or '') for x in (payload.get(key) or [])]`。形が違う物（並びでない・辞書でない項目）は Python が落ちる・別の数え方をするので Pass。
pub(crate) fn names_of(part: &str, payload: &Value) -> R<Vec<String>> {
    let Some(obj) = payload.as_object() else { return Ok(vec![]) };
    let (key, field) =
        if part == "schedules" { ("jobs", "job_name") } else { (if part == "jobs" { "jobs" } else { list_key(part) }, "name") };
    let items = match obj.get(key) {
        None | Some(Value::Null) => return Ok(vec![]),
        Some(Value::Array(a)) => a,
        Some(v) if !pyish::truthy(v) => return Ok(vec![]),
        Some(_) => return Err(Pass),
    };
    items
        .iter()
        .map(|x| {
            let m = x.as_object().ok_or(Pass)?;
            text_of(m.get(field))
        })
        .collect()
}

fn list_key(part: &str) -> &'static str {
    match part {
        "layouts" => "layouts",
        "recipes" => "recipes",
        _ => "queries",
    }
}

/// `str(v or '')`。並び・辞書は Python の字の書き方（鍵の順）が決まらないので Pass。
pub(crate) fn text_of(v: Option<&Value>) -> R<String> {
    match v {
        Some(Value::Array(a)) if !a.is_empty() => Err(Pass),
        Some(Value::Object(o)) if !o.is_empty() => Err(Pass),
        v => Ok(pyish::text_or_empty(v)),
    }
}

/// 画面に出す中身（件数と名前）。
pub(crate) fn summary(d: Option<&Defaults>) -> R<Value> {
    let Some(d) = d else { return Ok(json!({"exists": false})) };
    let get = |k: &str| d.manifest.get(k).cloned().unwrap_or_else(|| json!(""));
    let mut parts = Map::new();
    for (p, payload) in &d.parts {
        parts.insert((*p).to_string(), json!(names_of(p, payload)?));
    }
    parts.insert("rne".into(), json!(d.rne));
    let counts: Map<String, Value> = parts.iter().map(|(k, v)| (k.clone(), json!(v.as_array().map_or(0, Vec::len)))).collect();
    let keys: Vec<String> = match d.settings.as_ref().and_then(|s| s.get("top")) {
        None | Some(Value::Null) => vec![],
        Some(Value::Object(o)) => {
            let mut k: Vec<String> = o.keys().cloned().collect();
            k.sort();
            k
        }
        Some(v) if !pyish::truthy(v) => vec![],
        Some(_) => return Err(Pass),
    };
    Ok(json!({
        "exists": true, "id": get("id"), "savedAt": get("savedAt"), "savedBy": get("savedBy"), "pc": get("pc"),
        "appVersion": get("appVersion"), "note": get("note"),
        "parts": parts, "counts": counts, "settings": d.settings.is_some(), "settingsKeys": keys,
    }))
}

/// 置き場と出どころ（共有の設定の update_dir を渡して決める。app._defaults_where）。
pub(crate) fn where_of(core: &Core, cfg: &Map<String, Value>) -> R<(String, &'static str)> {
    let program = core.program_root().ok_or(Pass)?;
    let shared = pyish::strip(&text_of(cfg.get("update_dir"))?).to_string();
    let (dir, source) = paths::update_dir_with(program, Some(&shared));
    Ok((paths::py_path(&dir.to_string_lossy()), source))
}

/// 既定を書いてはいけない理由（無ければ空）。作る途中の木で置き場を変えていなければ書かない。
pub(crate) fn write_block(core: &Core, base: &str, source: &str) -> R<String> {
    let program = core.program_root().ok_or(Pass)?;
    if release::place_kind(program) == "dev" && source == "app" {
        return Ok(
            "作る途中の木（開発用のフォルダー）では、既定の設定を書きません。「置き場を変える」で置き場を決めてから使ってください".into()
        );
    }
    let (ok, why) = release::reachable(base, 3.0);
    Ok(if ok { String::new() } else { why })
}

/// 置き場の既定（届かなければ None と理由）。
pub(crate) fn read_checked(base: &str) -> R<(Option<Defaults>, String)> {
    let (ok, why) = release::reachable(base, 3.0);
    if !ok {
        return Ok((None, why));
    }
    Ok((read(base)?, String::new()))
}

/// 手元の印（data\data.json）。無い・辞書でなければ None。
pub(crate) fn read_mark(data_root: &str) -> R<Option<Map<String, Value>>> {
    Ok(match read_json(&Path::new(data_root).join("data.json"))? {
        Some(Value::Object(m)) => Some(m),
        _ => None,
    })
}

/// このPCの登録を持ち出しと同じ形で（navi_web._local_payloads）。→ 部分ごとの中身。
pub(crate) fn local_payloads(core: &Core, cfg: &Map<String, Value>) -> R<Vec<(&'static str, Value)>> {
    let jobs: Vec<&Value> = masters::jobs(cfg).iter().collect();
    bundle::PARTS.iter().map(|p| Ok((*p, bundle::part_payload(core, cfg, p, &jobs, false)?))).collect()
}

/// 手元に何か登録してあるか（`navi_defaults.has_data`。無ければ聞かずに既定を当てる）。
pub(crate) fn has_data(local: &[(&'static str, Value)]) -> R<bool> {
    for (p, payload) in local {
        if ["jobs", "layouts", "recipes", "queries"].contains(p) && !names_of(p, payload)?.is_empty() {
            return Ok(true);
        }
    }
    Ok(false)
}

/// GET /api/defaults … 画面「既定の設定」。
pub(crate) fn get_state(core: &Core, _: &Ask, _: &[String]) -> Reply {
    answer_state(core).unwrap_or_else(|_| Reply::pass())
}

fn answer_state(core: &Core) -> R<Reply> {
    let cfg = config::read(core)?;
    let bases = core.bases().ok_or(Pass)?;
    let (base, source) = where_of(core, &cfg)?;
    let (d, why) = read_checked(&base)?;
    let local = local_payloads(core, &cfg)?;
    let mut local_names = Map::new();
    for (p, payload) in &local {
        local_names.insert((*p).to_string(), json!(names_of(p, payload)?));
    }
    let mark = if HAND_SOURCES.contains(&bases.data_source.as_str()) { read_mark(&bases.data_root)? } else { None };
    let mut labels = Map::new();
    for p in bundle::PARTS {
        labels.insert(p.to_string(), json!(bundle::label(p)));
    }
    labels.insert("settings".into(), json!("共通設定"));
    labels.insert("rne".into(), json!("RNE"));
    Ok(Reply::json(
        200,
        &json!({
            "ok": true,
            "dir": paths::join(&base, DIR),
            "reachable": why.is_empty(),
            "why": why,
            "defaults": summary(d.as_ref())?,
            "writeBlock": write_block(core, &base, source)?,
            "local": local_names,
            "dataRoot": bases.data_root,
            "dataRootSource": bases.data_source,
            "mark": mark.unwrap_or_default(),
            "labels": labels,
            "commonKeys": COMMON_KEYS,
        }),
    ))
}

/// いま聞くこと。'migrate'＝共有の設定を使ってきた写し、'update'＝手元の写しで既定が新しくなった、''＝聞かない。
pub(crate) fn offer_kind(core: &Core, data_source: &str) -> R<&'static str> {
    let program = core.program_root().ok_or(Pass)?;
    if release::place_kind(program) != "installed" {
        return Ok("");
    }
    Ok(if data_source == "install" {
        "migrate"
    } else if HAND_SOURCES.contains(&data_source) {
        "update"
    } else {
        ""
    })
}

/// GET /api/defaults/offer … 起動時に画面が見る: 3 択を聞くか。
pub(crate) fn get_offer(core: &Core, _: &Ask, _: &[String]) -> Reply {
    answer_offer(core).unwrap_or_else(|_| Reply::pass())
}

fn answer_offer(core: &Core) -> R<Reply> {
    let cfg = config::read(core)?;
    let bases = core.bases().ok_or(Pass)?;
    let kind = offer_kind(core, &bases.data_source)?;
    let said = |extra: Value| -> Reply {
        let mut m = extra.as_object().cloned().unwrap_or_default();
        m.insert("ok".into(), json!(true));
        Reply::json(200, &Value::Object(m))
    };
    if kind.is_empty() {
        return Ok(said(json!({"show": false, "kind": ""})));
    }
    if kind == "update" && super::defaultsapply::tick_busy() {
        // 巡回が既定を当てている最中（設定は入ったが、「答えた」印はまだ）。いまは聞かず、画面は少しあとでもう一度聞く
        return Ok(said(json!({"show": false, "kind": kind, "busy": true})));
    }
    let (base, _) = where_of(core, &cfg)?;
    let (d, _) = read_checked(&base)?;
    let Some(d) = d else { return Ok(said(json!({"show": false, "kind": kind}))) };
    if kind == "update" {
        let mark = read_mark(&bases.data_root)?;
        let ack = mark.as_ref().and_then(|m| m.get("ack")).unwrap_or(&Value::Null);
        if ack == d.manifest.get("id").unwrap_or(&Value::Null) {
            return Ok(said(json!({"show": false, "kind": kind})));
        }
        // 手元が空の写しには聞かない（起動のあとの巡回が、聞かずに既定を入れる）
        if !has_data(&local_payloads(core, &cfg)?)? {
            return Ok(said(json!({"show": false, "kind": kind, "auto": true})));
        }
    }
    // 3 択を出す: 既定の中身・手元との差・開き直してよいか
    let local = local_payloads(core, &cfg)?;
    let dif = diff(&d, &local, &base, &bases.data_root)?;
    let mut counts = Map::new();
    for (p, payload) in &local {
        counts.insert((*p).to_string(), json!(names_of(p, payload)?.len()));
    }
    Ok(said(json!({"show": true, "kind": kind, "defaults": summary(Some(&d))?, "diff": dif, "localCounts": counts,
        "restartBlock": crate::restart::block_reason(core)?})))
}

/// 比べるときに落とす項目（id・書き出した時刻など。中身の違いではない）。
const VOLATILE: [&str; 4] = ["id", "exported_at", "updated_at", "created_at"];

fn strip_volatile(v: &Value) -> Value {
    match v {
        Value::Object(m) => {
            Value::Object(m.iter().filter(|(k, _)| !VOLATILE.contains(&k.as_str())).map(|(k, x)| (k.clone(), strip_volatile(x))).collect())
        }
        Value::Array(a) => Value::Array(a.iter().map(strip_volatile).collect()),
        other => other.clone(),
    }
}

/// 比べるための形（`navi_defaults._canon`。鍵の順・id・書き出した時刻に左右されない。対象の抽出期間は保存の形にそろえてから比べる）。
fn canon(item: &Value) -> R<Value> {
    let mut v = item.clone();
    if let Some(m) = v.as_object_mut() {
        if let Some(p) = m.get("period").cloned() {
            m.insert("period".into(), config::period_value(&p)?);
        }
    }
    Ok(strip_volatile(&v))
}

/// 部分の中身を「名前 → 項目」に（`navi_defaults._items`。同じ名前は後の物）。予定は「対象の名前 → 規則の並び」。
fn items_of(part: &str, payload: &Value) -> R<Vec<(String, Value)>> {
    let Some(obj) = payload.as_object() else { return Ok(vec![]) };
    let (key, field) =
        if part == "schedules" { ("jobs", "job_name") } else { (if part == "jobs" { "jobs" } else { list_key(part) }, "name") };
    let list = match obj.get(key) {
        None | Some(Value::Null) => return Ok(vec![]),
        Some(Value::Array(a)) => a,
        Some(v) if !pyish::truthy(v) => return Ok(vec![]),
        Some(_) => return Err(Pass),
    };
    let mut out: Vec<(String, Value)> = Vec::new();
    for x in list {
        let m = x.as_object().ok_or(Pass)?;
        let name = text_of(m.get(field))?;
        let item = if part == "schedules" {
            match m.get("schedules") {
                Some(v) if pyish::truthy(v) => v.clone(),
                _ => json!([]),
            }
        } else {
            x.clone()
        };
        match out.iter_mut().find(|(n, _)| *n == name) {
            Some(slot) => slot.1 = item,
            None => out.push((name, item)),
        }
    }
    Ok(out)
}

fn sha256_of(p: &Path) -> std::io::Result<String> {
    use sha2::{Digest, Sha256};
    let mut f = std::fs::File::open(p)?;
    let mut h = Sha256::new();
    std::io::copy(&mut f, &mut h)?;
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// 既定 d と手元（持ち出しと同じ形の部分ごとの中身）の違い。部分ごとに add（既定にあって手元に無い）・change（同じ名前で中身が違う）・
/// same・local（手元だけ）の名前（`navi_defaults.diff`）。
pub(crate) fn diff(d: &Defaults, local: &[(&'static str, Value)], base: &str, data_root: &str) -> R<Value> {
    let mut out = Map::new();
    let find =
        |part: &str, list: &[(&'static str, Value)]| list.iter().find(|(p, _)| *p == part).map(|(_, v)| v.clone()).unwrap_or(Value::Null);
    for p in bundle::PARTS {
        let a = items_of(p, &find(p, &d.parts.iter().map(|(k, v)| (*k, v.clone())).collect::<Vec<_>>()))?;
        let b = items_of(p, &find(p, local))?;
        let (mut add, mut change, mut same, mut only) = (vec![], vec![], vec![], vec![]);
        for (n, x) in &a {
            match b.iter().find(|(m, _)| m == n) {
                None => add.push(n.clone()),
                Some((_, y)) => {
                    if canon(x)? == canon(y)? {
                        same.push(n.clone());
                    } else {
                        change.push(n.clone());
                    }
                }
            }
        }
        for (n, _) in &b {
            if !a.iter().any(|(m, _)| m == n) {
                only.push(n.clone());
            }
        }
        for v in [&mut add, &mut change, &mut same, &mut only] {
            v.sort();
        }
        out.insert(p.to_string(), json!({"add": add, "change": change, "same": same, "local": only}));
    }
    let have = Path::new(data_root).join("rne");
    let src_dir = Path::new(base).join(DIR).join("rne");
    let (mut add, mut change, mut same) = (vec![], vec![], vec![]);
    for name in &d.rne {
        let dst = have.join(name);
        if !dst.is_file() {
            add.push(name.clone());
        } else if sha256_of(&dst).map_err(|_| Pass)? != sha256_of(&src_dir.join(name)).map_err(|_| Pass)? {
            change.push(name.clone());
        } else {
            same.push(name.clone());
        }
    }
    out.insert("rne".into(), json!({"add": add, "change": change, "same": same, "local": []}));
    out.insert(
        "settings".into(),
        json!({"add": [], "change": if d.settings.is_some() { vec!["共通設定"] } else { vec![] }, "same": [], "local": []}),
    );
    Ok(Value::Object(out))
}
