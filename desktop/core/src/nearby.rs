//! 見つからないファイルを、近くのフォルダーから名前で探す（場所の確認 `/api/path-check` と、事前診断 `/api/validate` の「候補」）。
//!
//! 探す所は、アプリの場所とその 2 つ上まで・データの置き場とその上（旧 Python の find_nearby_file と同じ）。
//! 旧 Python は、見つかるまで端から端まで歩いた。共有フォルダーでは何分も返らないことがあるので、**近い所から順に広げ、決めた時間で切り上げる**。
//! 探す名前が何個あっても、歩くのは 1 回だけ。
use crate::routes::Core;
use crate::{naviscan as ns, paths};
use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// 1 つの名前に出す候補の数。
const LIMIT: usize = 8;
/// 探すのに使う時間の上限（1 回の問い合わせで）。
const BUDGET: Duration = Duration::from_secs(3);

/// names のファイル（大小文字は区別しない）を近くから探す。→ 名前ごとの候補（絶対の場所。近い順）。
pub(crate) fn find(core: &Core, names: &[String]) -> Vec<Vec<String>> {
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Some(p) = core.program_root() {
        roots.extend(p.ancestors().take(3).map(Path::to_path_buf));
    }
    if let Some(b) = core.bases() {
        roots.extend(Path::new(&b.data_root).ancestors().take(2).map(Path::to_path_buf));
    }
    find_in(roots, names, LIMIT, BUDGET)
}

/// 1 つの名前の候補。
pub(crate) fn find_one(core: &Core, name: &str) -> Vec<String> {
    find(core, &[name.to_string()]).pop().unwrap_or_default()
}

fn find_in(roots: Vec<PathBuf>, names: &[String], limit: usize, budget: Duration) -> Vec<Vec<String>> {
    let targets: Vec<String> = names.iter().map(|n| paths::py_name(n).to_lowercase()).collect();
    let mut found: Vec<Vec<String>> = vec![Vec::new(); names.len()];
    let started = Instant::now();
    let mut queue: VecDeque<PathBuf> = roots.into();
    let mut seen: HashSet<String> = HashSet::new();
    while let Some(dir) = queue.pop_front() {
        let open = targets.iter().zip(&found).any(|(t, f)| !t.is_empty() && f.len() < limit);
        if !open || started.elapsed() > budget {
            break;
        }
        if !seen.insert(ns::path_text(&dir).to_lowercase()) {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else { continue }; // 読めないフォルダーは飛ばす
        let mut entries: Vec<_> = entries.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            let path = e.path();
            // リンクの先のフォルダーは歩かない（同じ所を回り続けないため）
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                queue.push_back(path);
                continue;
            }
            let name = e.file_name().to_string_lossy().to_lowercase();
            for (t, out) in targets.iter().zip(found.iter_mut()) {
                if *t != name || out.len() >= limit || !path.is_file() {
                    continue;
                }
                let at = paths::resolve(&ns::path_text(&path));
                if !out.iter().any(|x| x.to_lowercase() == at.to_lowercase()) {
                    out.push(at);
                }
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nearest_first_and_each_name_once() {
        let top = std::env::temp_dir().join(format!("dr-nearby-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&top);
        for p in ["a/b/c/在庫.RNE", "a/在庫.rne", "z/売上.RNE", "a/別.txt"] {
            let p = top.join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, b"x").unwrap();
        }
        let names = ["在庫.RNE", "前の場所/売上.rne", "無い.RNE", ""].map(String::from);
        let look = |limit, budget| find_in(vec![top.join("a"), top.clone()], &names, limit, budget);
        let ends = |v: &[String]| {
            let n = top.canonicalize().unwrap().components().count();
            v.iter()
                .map(|x| Path::new(x).components().skip(n).map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/"))
                .collect::<Vec<_>>()
        };
        let got = look(8, Duration::from_secs(20));
        assert_eq!(ends(&got[0]), ["a/在庫.rne", "a/b/c/在庫.RNE"]);
        assert_eq!(ends(&got[1]), ["z/売上.RNE"]);
        assert!(got[2].is_empty() && got[3].is_empty());
        assert_eq!(look(1, Duration::from_secs(20))[0].len(), 1);
        // 時間が無ければ、見つからないまま返す（待たせ続けない）
        assert!(find_in(vec![top.clone()], &names, 8, Duration::ZERO).iter().all(Vec::is_empty));
        let _ = std::fs::remove_dir_all(&top);
    }
}
