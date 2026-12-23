//! 前の回が残した途中ファイルの片づけ（2.234.0）。
//!
//! 実行・診断・分け方を試す測りは、終わると自分の作業場所を消す。強制終了や停電で終わったときだけ残り、中には抽出したデータや
//! 接続の情報が入っているので、次に開いたときに消す。窓は 1 つしか開かないので、起動の時点で残っている物はどれも役目を終えている。
//!
//! 起動を待たせず、これから作る同じ名前の物とも混ざらないように、先に名前を替え（一瞬）、中身は裏で消す。使われていて名前を
//! 替えられない物（前の回のワーカーがまだ動いている）は触らず、次の起動に任せる。読み取りの写し（work\read-cache）は残す。

use std::path::{Path, PathBuf};

/// 名前を替えたあとの頭。途中で終わっても、次の回にこの名前で見つけて消す。
const OLD: &str = "_sweep_";

/// `dir` の直下で `stale` に当たるフォルダーの名前を替える。→ 消す物の一覧。
fn set_aside(dir: &Path, stale: impl Fn(&str) -> bool) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        // リンクの先は、自分で作った物ではないので触らない
        if !e.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        if name.starts_with(OLD) {
            out.push(e.path());
        } else if stale(&name) {
            let to = dir.join(format!("{OLD}{}", uuid::Uuid::new_v4().simple()));
            if std::fs::rename(e.path(), &to).is_ok() {
                out.push(to);
            }
        }
    }
    out
}

/// 前の回の残りの名前を替えて、消す物の一覧を返す（`work` は抽出の途中の置き場、`local` は この PC の置き場）。
pub fn collect(work: &Path, local: &Path) -> Vec<PathBuf> {
    let mut out = set_aside(work, |n| matches!(n, "parallel_runtime" | "query_inputs"));
    out.extend(set_aside(&local.join("runtime"), |n| ["inspect_", "apidiag_", "split_trial_"].iter().any(|p| n.starts_with(p))));
    out
}

/// 一覧の中身を消す。→ 消せた数。
pub fn remove(old: &[PathBuf]) -> usize {
    old.iter().filter(|p| std::fs::remove_dir_all(p).is_ok()).count()
}

/// 起動のときに 1 回呼ぶ。名前を替えるところまでをその場で済ませ、消すのは裏で行う。
pub fn start(work: &Path) {
    let old = collect(work, &crate::paths::local_root());
    if old.is_empty() {
        return;
    }
    std::thread::spawn(move || {
        let n = remove(&old);
        crate::applog::write(&crate::paths::local_root(), "INFO", &format!("WORK_SWEEP found={} removed={n}", old.len()));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leftovers_go_and_the_rest_stays() {
        let top = std::env::temp_dir().join(format!("datarelay-sweep-{}", uuid::Uuid::new_v4().simple()));
        let (work, local) = (top.join("work"), top.join("local"));
        let runtime = local.join("runtime");
        let gone = [
            work.join("parallel_runtime/run_1/line_1_1"),
            work.join("query_inputs/x"),
            work.join("_sweep_前の回"),
            runtime.join("inspect_1"),
        ];
        let keep = [work.join("read-cache/a"), runtime.join("ほか"), work.join("利用者が置いた物")];
        for d in gone.iter().chain(&keep) {
            std::fs::create_dir_all(d).unwrap();
            std::fs::write(d.join("中身.csv"), "a").unwrap();
        }
        std::fs::write(runtime.join("api_diagnostic_cache.json"), "{}").unwrap();
        let old = collect(&work, &local);
        assert_eq!(old.len(), 4);
        assert!(gone.iter().all(|d| !d.exists() || d.ends_with("_sweep_前の回")), "起動の時点で、同じ名前の場所は空いている");
        // 次の実行が同じ名前で作り始めても、消えるのは前の回の物だけ
        std::fs::create_dir_all(work.join("parallel_runtime/run_2")).unwrap();
        assert_eq!(remove(&old), 4);
        assert!(work.join("parallel_runtime/run_2").is_dir());
        assert!(keep.iter().all(|d| d.join("中身.csv").is_file()));
        assert!(runtime.join("api_diagnostic_cache.json").is_file());
        assert!(!work.join("_sweep_前の回").exists());
        std::fs::remove_dir_all(&top).unwrap();
    }
}
