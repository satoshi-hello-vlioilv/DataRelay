//! ユーザーごとのデータの置き場を変える（POST /api/users-root。lib/navi_web.py の users_root_set）。見る側（GET）は places.rs。
//!
//! 設定は共有の <ユーザーの置き場>\<ログオン名> に持つ。ユーザーの置き場は配布の置き場の config\install.json の users_root
//! （全員が同じ値を見る）。変えると、いまある全員のフォルダーを新しい置き場へ写し（あちらに無い分だけ・元は残す）、開き直して効く。

use crate::config::Pass;
use crate::http::{Ask, Reply};
use crate::routes::Core;
use crate::{paths, pyish, release, writer};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

type R<T> = Result<T, Pass>;

/// 同じ場所か（Path.resolve() どうしの比べ。Windows は大文字小文字を区別しない）。
fn same_place(a: &str, b: &str) -> bool {
    let (x, y) = (paths::resolve(a), paths::resolve(b));
    if cfg!(windows) {
        x.to_lowercase() == y.to_lowercase()
    } else {
        x == y
    }
}

/// `shutil.copytree(src, dst)`（dst は無い前提。中身をそのまま写す）。
fn copy_tree(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for e in std::fs::read_dir(src)? {
        let e = e?;
        let to = dst.join(e.file_name());
        if e.file_type()?.is_dir() {
            copy_tree(&e.path(), &to)?;
        } else {
            std::fs::copy(e.path(), &to)?;
        }
    }
    Ok(())
}

/// POST /api/users-root … ユーザーの置き場を変える。dry なら写さずに見せるだけ。空にすると既定（<置き場>\users）へ戻す。
pub(crate) fn post_set(core: &Core, ask: &Ask, _: &[String]) -> Reply {
    set(core, ask).unwrap_or_else(|_| Reply::pass())
}

fn set(core: &Core, ask: &Ask) -> R<Reply> {
    // request.get_json(silent=True) or {}。辞書でない真の値は Python が落ちる（500）ので、決めた失敗の答え（段 6）
    let data: Map<String, Value> = match writer::body_json(ask, false)? {
        Some(Value::Object(m)) => m,
        Some(v) if pyish::truthy(&v) => return Ok(Reply::body_not_dict()),
        _ => Map::new(),
    };
    let bases = core.bases().ok_or(Pass)?;
    let Some(place) = bases.place.clone() else { return Ok(Reply::error(400, "配布の置き場が分かりません")) };
    if matches!(data.get("value"), Some(Value::Array(a)) if !a.is_empty())
        || matches!(data.get("value"), Some(Value::Object(o)) if !o.is_empty())
    {
        return Err(Pass);
    }
    let raw = pyish::strip(&pyish::text_or_empty(data.get("value"))).to_string();
    let value = if raw.is_empty() { String::new() } else { paths::portable(&raw, None) };
    let new = if value.is_empty() { paths::join(&place, paths::USERS_DIR) } else { paths::py_path(&paths::expand(&value)) };
    let old = paths::py_path(&paths::users_root(Path::new(&place)).to_string_lossy());
    // まだ無いフォルダーは、在る一番近い親で届くかを見る
    let mut probe = PathBuf::from(&new);
    while !probe.exists() {
        match probe.parent() {
            Some(up) if up != probe && !up.as_os_str().is_empty() => probe = up.to_path_buf(),
            _ => break,
        }
    }
    let (ok, why) = release::reachable(&probe.to_string_lossy(), 1.5);
    let same = same_place(&new, &old);
    let view = json!({"value": value, "root": new, "reachable": ok, "why": why, "same": same});
    let merged = |extra: Value| -> Value {
        let mut m = extra.as_object().cloned().unwrap_or_default();
        for (k, v) in view.as_object().cloned().unwrap_or_default() {
            m.insert(k, v);
        }
        Value::Object(m)
    };
    if data.get("dry").is_some_and(pyish::truthy) {
        return Ok(Reply::json(200, &merged(json!({"ok": true, "dry": true}))));
    }
    if !ok {
        return Ok(Reply::error(400, &why));
    }
    if same {
        return Ok(Reply::json(200, &merged(json!({"ok": true, "changed": false}))));
    }
    let mut copied: Vec<String> = Vec::new();
    let done = (|| -> std::io::Result<()> {
        std::fs::create_dir_all(&new)?;
        if Path::new(&old).is_dir() {
            for e in std::fs::read_dir(&old)? {
                let d = e?.path();
                let name = d.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                if d.is_dir() && d.join(paths::DATA_MARK).is_file() && !Path::new(&new).join(&name).exists() {
                    copy_tree(&d, &Path::new(&new).join(&name))?;
                    copied.push(name);
                }
            }
        }
        let conf_path = Path::new(&place).join("config").join(paths::SEED);
        let mut conf = match paths::read_json(&conf_path) {
            Value::Object(m) => m,
            _ => Map::new(),
        };
        if value.is_empty() {
            conf.shift_remove(paths::USERS_KEY);
        } else {
            conf.insert(paths::USERS_KEY.into(), Value::String(value.clone()));
        }
        if let Some(up) = conf_path.parent() {
            std::fs::create_dir_all(up)?;
        }
        let tmp = conf_path
            .with_file_name(format!("{}.tmp", conf_path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()));
        std::fs::write(&tmp, indent1(&Value::Object(conf)))?;
        std::fs::rename(&tmp, &conf_path)
    })();
    if let Err(e) = done {
        // 失敗の文面の後ろ（OS の言い方）は Python と違う。失敗したことと、その向きは同じ
        return Ok(Reply::error(500, &format!("ユーザーの置き場を変えられませんでした: {e}")));
    }
    let listed: Vec<String> = copied.iter().map(|x| pyish::repr_str(x)).collect();
    core.log(&format!("USERS_ROOT from={old} to={new} copied=[{}]", listed.join(", ")));
    Ok(Reply::json(200, &merged(json!({"ok": true, "changed": true, "copied": copied, "restart": bases.data_source == "user"}))))
}

/// `json.dumps(v, ensure_ascii=False, indent=1)`。
fn indent1(v: &Value) -> Vec<u8> {
    use serde::Serialize;
    let mut out = Vec::new();
    let fmt = serde_json::ser::PrettyFormatter::with_indent(b" ");
    let mut ser = serde_json::Serializer::with_formatter(&mut out, fmt);
    let _ = v.serialize(&mut ser);
    out
}
