//! 配る版を手元の作業場所（`<アプリ>\.update\<版>.stage\`）へ写し、目録（manifest.json）どおりかを全部確かめる。
//!
//! 使うのは 2 か所で、同じ物を使う（写し方と確かめ方を 2 つ持たない）:
//!   - 使っているあいだに裏で取り込む（releaseupdate.rs。開き直しを待たせないため）
//!   - 開き直したとき、入れ替える直前に確かめる（窓の release::apply）
//!
//! **何度呼んでも同じ結果になる**: もう写してあって目録と合うファイルは写し直さず、合わない物だけを写し、目録に無い物は消す。
//! だから裏の取り込みが途中で切れても（アプリを閉じた・置き場が届かなくなった）、次に呼んだときは残りから続く。

use crate::paths::DATA_DIR;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

pub const MANIFEST: &str = "manifest.json";
/// 手元の作業場所（`<アプリ>\.update`）。
pub const WORK: &str = ".update";
/// 写した版のフォルダーの名前の終わり（`<版>.stage`）。
const SUFFIX: &str = ".stage";
/// データと配る物が同居するフォルダー。項目は1段下で数える（Python の `MIXED` と同じ）。
const MIXED: &str = "config";
const FORBIDDEN: [&str; 4] = [WORK, ".git", "__pycache__", DATA_DIR];

/// 版 `want` を写しておく場所。
pub fn dir_of(app_root: &Path, want: &str) -> PathBuf {
    app_root.join(WORK).join(format!("{want}{SUFFIX}"))
}

/// `want` のほかの写しかけを消す（配る版が変わった・もう入れ替えた）。`want` が空なら全部。
pub fn sweep(app_root: &Path, want: &str) {
    let keep = dir_of(app_root, want);
    for e in std::fs::read_dir(app_root.join(WORK)).into_iter().flatten().flatten() {
        if e.file_name().to_string_lossy().ends_with(SUFFIX) && e.path() != keep {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

pub fn sha256_of(p: &Path) -> std::io::Result<String> {
    let mut f = std::fs::File::open(p)?;
    let mut h = Sha256::new();
    std::io::copy(&mut f, &mut h)?;
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// `/` 区切りの道を部品へ（空・`..`・ドライブの `:` を含むなら None）。
fn parts(rel: &str) -> Option<Vec<&str>> {
    let p: Vec<&str> = rel.split('/').collect();
    (!rel.is_empty() && p.iter().all(|x| !x.is_empty() && *x != ".." && *x != "." && !x.contains(':') && !x.contains('\\'))).then_some(p)
}

/// 入れ替えの項目として正しいか: 1段（最上位の名前）か、`config/<名前>` の2段。`config` そのもの・作業場所は不可。
fn valid_item(item: &str) -> bool {
    let Some(p) = parts(item) else { return false };
    let first_mixed = p[0].eq_ignore_ascii_case(MIXED);
    let forbidden = p.iter().any(|x| FORBIDDEN.iter().any(|f| x.eq_ignore_ascii_case(f)));
    !forbidden
        && match p.len() {
            1 => !first_mixed,
            2 => first_mixed,
            _ => false,
        }
}

/// 道 `rel` が項目 `item` の中か（部品の頭がそろう）。
fn under(rel: &[&str], item: &str) -> bool {
    let it: Vec<&str> = item.split('/').collect();
    rel.len() >= it.len() && rel.iter().zip(&it).all(|(a, b)| a == b)
}

pub fn join(root: &Path, rel: &str) -> PathBuf {
    rel.split('/').fold(root.to_path_buf(), |a, p| a.join(p))
}

/// 目録の入れ替える項目（`payload`）。正しくなければ理由。
pub fn payload_of(man: &Value) -> Result<Vec<String>, String> {
    let payload: Vec<String> = man["payload"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(str::to_owned)).collect();
    if payload.is_empty() || !payload.iter().all(|p| valid_item(p)) {
        return Err(format!("入れ替える項目が正しくありません: {payload:?}"));
    }
    Ok(payload)
}

/// `p` が目録の大きさ・sha256 と合うか（読めなければ合わない）。
fn matches(p: &Path, f: &Value) -> bool {
    let size = std::fs::metadata(p).ok().filter(|m| m.is_file()).map(|m| m.len());
    size.is_some() && size == f["size"].as_u64() && sha256_of(p).ok().as_deref() == f["sha256"].as_str()
}

/// 目録に無い物（前に写しかけた残り）を消す。入れ替えは項目ごとまるごとなので、残すとアプリへ混ざる。
fn drop_extras(dir: &Path, keep: &HashSet<PathBuf>) -> std::io::Result<()> {
    for e in std::fs::read_dir(dir)?.flatten() {
        let p = e.path();
        if e.file_type()?.is_dir() {
            drop_extras(&p, keep)?;
        } else if !keep.contains(&p) {
            std::fs::remove_file(&p)?;
        }
    }
    Ok(())
}

/// 版のフォルダー `src` を `stage` へ写し、目録どおりか（大きさ・sha256）を全部確かめる。戻り値は入れ替える項目。
/// `progress` は確かめ終わった数と全部の数を受け取る。
pub fn stage(src: &Path, stage: &Path, progress: &dyn Fn(usize, usize)) -> Result<Vec<String>, String> {
    let man: Value =
        serde_json::from_slice(&std::fs::read(src.join(MANIFEST)).map_err(|e| format!("版の目録（manifest.json）を読めません: {e}"))?)
            .map_err(|e| format!("版の目録の形が違います: {e}"))?;
    let payload = payload_of(&man)?;
    let files = man["files"].as_array().ok_or("版の目録にファイルの並びがありません")?;
    let total = files.len();
    let mut keep = HashSet::new();
    for (i, f) in files.iter().enumerate() {
        let rel = f["path"].as_str().unwrap_or("");
        match parts(rel) {
            Some(p) if payload.iter().any(|it| under(&p, it)) => {}
            _ => return Err(format!("目録に正しくない道があります: {rel}")),
        }
        let to = join(stage, rel);
        if !matches(&to, f) {
            if let Some(d) = to.parent() {
                std::fs::create_dir_all(d).map_err(|e| format!("写す先を作れません（{}）: {e}", d.display()))?;
            }
            std::fs::copy(join(src, rel), &to).map_err(|e| format!("写せません（{rel}）: {e}"))?;
            if !matches(&to, f) {
                return Err(format!("写した物が目録と合いません（{rel}）。置き場の版が壊れているか、写す途中で切れました"));
            }
        }
        keep.insert(to);
        if i % 25 == 0 || i + 1 == total {
            progress(i + 1, total);
        }
    }
    if stage.is_dir() {
        drop_extras(stage, &keep).map_err(|e| format!("前に写しかけた残りを消せません: {e}"))?;
    }
    Ok(payload)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("datarelay-stage-{name}-{}", std::process::id()));
        fs::remove_dir_all(&d).ok();
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn version(src: &Path, files: &[(&str, &str)]) {
        let list: Vec<Value> = files
            .iter()
            .map(|(rel, body)| {
                let p = join(src, rel);
                fs::create_dir_all(p.parent().unwrap()).unwrap();
                fs::write(&p, body).unwrap();
                json!({"path": rel, "size": body.len(), "sha256": sha256_of(&p).unwrap()})
            })
            .collect();
        fs::write(src.join(MANIFEST), json!({"payload": ["lib", "app.py"], "files": list}).to_string()).unwrap();
    }

    #[test]
    fn items_are_checked() {
        for ok in ["lib", "DataRelay.exe", "config/rne"] {
            assert!(valid_item(ok), "{ok}");
        }
        for bad in ["", "config", "Config", "../x", "a/b", "config/a/b", ".update", ".git", "data", "C:", "a\\b", "config/data"] {
            assert!(!valid_item(bad), "{bad}");
        }
    }

    #[test]
    fn a_second_call_copies_only_what_is_missing_or_wrong() {
        let t = tmp("twice");
        let (src, st) = (t.join("src"), t.join("app/.update/2.0.0.stage"));
        version(&src, &[("lib/a.py", "aaa"), ("lib/b.py", "bbb"), ("app.py", "ccc")]);
        assert_eq!(stage(&src, &st, &|_, _| {}).unwrap(), ["lib", "app.py"]);
        // 途中で切れた（b が半端）・前の写しかけが残っている。a は置き場から消えても写し直さない
        fs::write(st.join("lib/b.py"), "b").unwrap();
        fs::write(st.join("lib/old.py"), "前の版の残り").unwrap();
        fs::remove_file(src.join("lib/a.py")).unwrap();
        stage(&src, &st, &|_, _| {}).unwrap();
        assert_eq!(fs::read_to_string(st.join("lib/b.py")).unwrap(), "bbb");
        assert!(!st.join("lib/old.py").exists(), "目録に無い物は混ぜない");
        // 置き場の物が目録と合わなければ、写しても断る
        fs::write(src.join("app.py"), "xxx").unwrap();
        fs::remove_file(st.join("app.py")).unwrap();
        assert!(stage(&src, &st, &|_, _| {}).unwrap_err().contains("目録と合いません（app.py）"));
        fs::remove_dir_all(&t).ok();
    }

    #[test]
    fn sweep_keeps_only_the_wanted_stage() {
        let t = tmp("sweep");
        for d in ["1.0.0.stage", "2.0.0.stage", "0.9.0.old"] {
            fs::create_dir_all(t.join(WORK).join(d)).unwrap();
        }
        sweep(&t, "2.0.0");
        assert!(dir_of(&t, "2.0.0").exists() && !dir_of(&t, "1.0.0").exists());
        assert!(t.join(WORK).join("0.9.0.old").exists(), "前の版の控えは消さない");
        sweep(&t, "");
        assert!(!dir_of(&t, "2.0.0").exists());
        fs::remove_dir_all(&t).ok();
    }
}
