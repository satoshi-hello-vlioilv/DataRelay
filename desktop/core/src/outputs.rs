//! 対象ごとの、できているファイル（サーバー版が、ブラウザーへ渡す物を決めるために使う）。
//!
//! 数えるのは、対象の出力として決まる場所に、いまある物だけ:
//!   - ふつうの対象 … 出力ファイル 1 つ（データビュワーが開く物と同じ）
//!   - 値ごとに分ける対象 … 値ごとのファイル
//!   - 同時出力の形式 … それぞれの隣に、同じ名前で別の拡張子の物
//!
//! 出力の形式の拡張子でない物は数えない。出力ファイルの名前に別の物（設定や利用者の一覧など）を書いても、それを取り出せないように。
use crate::config::Pass;
use crate::{config, joinplan, naming, paths, schedule, variants, Core};
use serde_json::{json, Map, Value};
use std::path::Path;

/// できているファイル 1 つ。1 つの対象の中では、値と形式の組で決まる。
pub struct Output {
    /// 値ごとに分ける対象の、値。分けない対象は空
    pub value: String,
    pub format: &'static str,
    pub path: String,
}

pub struct JobOutputs {
    pub id: String,
    pub name: String,
    pub files: Vec<Output>,
}

/// 出力として作ることのある拡張子（いまは作らない古い物も含む）。
fn made_here(path: &str) -> bool {
    let ext = paths::py_suffix(path).to_lowercase();
    [".sqlite3", ".sqlite", ".accdb", ".xlsx", ".csv", ".txt", ".parquet"].contains(&ext.as_str()) && crate::fence::is_file(path)
}

/// できているファイル。only を渡せば、その番号の対象だけ。読めなければ None。
pub fn find(core: &Core, only: Option<&str>) -> Option<Vec<JobOutputs>> {
    read(core, only).ok()
}

fn read(core: &Core, only: Option<&str>) -> Result<Vec<JobOutputs>, Pass> {
    let (cfg, runs) = config::read_with(core, |_, conn| schedule::job_runs(conn))?;
    let b = core.bases().ok_or(Pass)?;
    let jobs = cfg.get("jobs").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
    let word = |j: &Map<String, Value>, k: &str| j.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let mut out = vec![];
    for j in jobs.iter().filter_map(Value::as_object) {
        let id = word(j, "id");
        if only.is_some_and(|x| x != id) {
            continue;
        }
        // 1 件の設定が読めなくても、ほかの対象の分は渡せるようにする
        let mains = match variants::active(j) {
            Ok(true) => {
                variants::viewer_files(core, &b, j, &cfg, &runs).unwrap_or_default().into_iter().map(|x| (x.value, x.path)).collect()
            }
            Ok(false) => vec![(String::new(), joinplan::viewer_output_path(core, &b, j, &cfg, &runs))],
            Err(_) => vec![],
        };
        let extras = naming::job_extra_formats(j).unwrap_or_default();
        let files = mains.into_iter().flat_map(|(value, path)| beside(j, &extras, value, path)).filter(|f| made_here(&f.path)).collect();
        out.push(JobOutputs { id, name: word(j, "name"), files });
    }
    Ok(out)
}

/// 主の出力と、その隣に置く同時出力の形式。
fn beside(job: &Map<String, Value>, extras: &[&'static str], value: String, path: String) -> Vec<Output> {
    if path.is_empty() {
        return vec![]; // ほかの値と同じ名前になって、場所が決まらない値
    }
    let name = json!(paths::py_name(&path));
    let folder = Path::new(&path).parent().unwrap_or(Path::new("")).to_string_lossy().into_owned();
    let main = naming::normalize_output_format(job.get("output_format"), Some(&name));
    let more = extras.iter().map(|&format| Output {
        value: value.clone(),
        format,
        path: paths::join(&folder, &naming::canonical_output_file(Some(&name), format)),
    });
    let mut all: Vec<Output> = more.collect();
    all.insert(0, Output { value, format: main, path });
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extra_formats_sit_beside_the_main_one() {
        let job = json!({"output_format": "csv"});
        let got = beside(job.as_object().unwrap(), &["xlsx", "parquet"], "東".into(), "/out/日次_東.csv".into());
        let got: Vec<_> = got.iter().map(|o| (o.value.as_str(), o.format, o.path.as_str())).collect();
        let at = |n: &str| paths::join("/out", n); // Windows では区切りが「\\」になる
        let (xlsx, parquet) = (at("日次_東.xlsx"), at("日次_東.parquet"));
        assert_eq!(got, [("東", "csv", "/out/日次_東.csv"), ("東", "xlsx", xlsx.as_str()), ("東", "parquet", parquet.as_str())]);
        assert!(beside(job.as_object().unwrap(), &["xlsx"], "東".into(), String::new()).is_empty());
    }

    #[test]
    fn only_output_kinds_are_handed_out() {
        let d = std::env::temp_dir().join(format!("dr-outputs-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        for n in ["a.csv", "accounts.json"] {
            std::fs::write(d.join(n), "x").unwrap();
        }
        let at = |n: &str| d.join(n).to_string_lossy().into_owned();
        assert_eq!((made_here(&at("a.csv")), made_here(&at("accounts.json")), made_here(&at("無い.csv"))), (true, false, false));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
