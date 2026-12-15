//! 対象 1 件を「分割で取る」道（app.py の process_api_parallel_job の分割の分岐。`jobrun.rs` から呼ぶ）。
//!
//! 分割で取るかどうかは、保存済みの裏付けから決まる（`runsplit::plan_run_split`）。取ると決まった回は、片を同時に動かして 1 本の CSV へ結合し、
//! その CSV を中間データとして、ふつうの 1 本と同じ仕上げ（変換・公開・同時出力）へ渡す。分割で転んだら、公開するファイルを落とさないために、
//! 分割なしで取り直す（Python と同じ決まり）。
//!
//! 受け持つ範囲: 片を Rust のワーカーで動かす（既定。環境変数 DATARELAY_SPLIT_WORKER=python の PC を除く）・期間指定のない対象。
//! 受け持たない範囲（親が先に見分けて Python のワーカーへ回す）: 期間指定つきの分割（片が Python のワーカーでないと、期間を当てられない）・DATARELAY_SPLIT_WORKER=python の PC。
use crate::routes::Core;
use crate::splitrun::{self, Env, SplitErr};
use crate::{pyish, rnemaster};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

/// 片を Rust のワーカーで動かす選び方か（既定。DATARELAY_SPLIT_WORKER=python の PC だけ Python のワーカー）。
pub fn rust_worker_chosen() -> bool {
    crate::worker::rust_chosen("DATARELAY_SPLIT_WORKER")
}

/// 分割で取ると決まった対象を、この PC の選び方で Rust のワーカーが受け持てるか。受け持てなければ理由（親は Python のワーカーへ回す）。
pub fn accepts(job: &Map<String, Value>, rust_worker: bool) -> Result<(), &'static str> {
    if job.get("period").and_then(Value::as_object).and_then(|p| p.get("enabled")).is_some_and(pyish::truthy) {
        return Err("期間指定つきの分割は、Python のワーカー");
    }
    if !rust_worker {
        return Err("分割で取る対象は、DATARELAY_SPLIT_WORKER=python の PC では Python のワーカー");
    }
    Ok(())
}

/// 分割で取れた結果。
pub struct Taken {
    pub rows: i64,
    pub cols: i64,
    /// 競争の勝者（"normal"（分割なし）か "split"）。競争でなければ空
    pub winner: &'static str,
    /// 実績の内訳（parts・execute_seconds・transfer_seconds・transfer_bytes・merge_seconds・axis_seconds・row_axis）
    pub stats: Map<String, Value>,
}

/// 結果の言葉の元（何分割で取れたか）。Python の split_shape_label へ渡す引数と同じ作り。
pub fn how(chosen: &Value) -> String {
    let pieces = chosen.get("plan").and_then(Value::as_array).map_or(0, Vec::len) as i64;
    let pieces = if pieces != 0 { pieces } else { chosen.get("parts").and_then(Value::as_i64).unwrap_or(0) };
    let row_parts = chosen.get("row").and_then(|r| r.get("parts")).and_then(Value::as_i64).unwrap_or(0);
    rnemaster::shape_label(chosen.get("mode").and_then(Value::as_str).unwrap_or(""), pieces, row_parts)
}

/// 結果の 1 行へ差し込む、分割の言葉（先頭に " / " を付ける）。
pub fn label(how: &str, winner: &str) -> String {
    match winner {
        "" => format!(" / {how}"),
        "normal" => " / 競争は分割なしの勝ち".to_string(),
        _ => format!(" / 競争は{how}の勝ち"),
    }
}

/// 分割で取る。中間 CSV は `dest_csv` へ作る。失敗・判断のつかない結果は Err（呼ぶ側が、分割なしでやり直す）。作業用のフォルダー（`work`）は、いつも消す。
#[allow(clippy::too_many_arguments)]
pub fn take(
    core: &Core,
    exe: &Path,
    job: &Map<String, Value>,
    cfg: &Map<String, Value>,
    chosen: &Value,
    work: &Path,
    dest_csv: &Path,
    line: &str,
    log: &mut Vec<String>,
) -> Result<Taken, String> {
    let program_root: PathBuf = core.program_root().ok_or("アプリの場所が分かりません")?.to_path_buf();
    let result = (|| {
        std::fs::create_dir_all(work).map_err(|e| e.to_string())?;
        // 片のワーカーは、自分で Navigator へ入る（接続情報は渡さない）。Python のワーカーは使わない（python は空）
        let env = Env { core, exe, python: Path::new(""), program_root: &program_root, rust_worker: true };
        let int = |v: &Value| v.as_i64().unwrap_or(0);
        if chosen.get("race").is_some_and(pyish::truthy) {
            splitrun::run_race_extraction(&env, job, cfg, "", "", work, chosen, dest_csv, line, log).map(|d| Taken {
                rows: int(&d.rows),
                cols: int(&d.cols),
                winner: d.winner,
                stats: d.stats,
            })
        } else {
            splitrun::run_split_extraction(&env, job, cfg, "", "", work, chosen, dest_csv, line, log).map(|d| Taken {
                rows: d.rows as i64,
                cols: d.cols as i64,
                winner: "",
                stats: d.stats,
            })
        }
        .map_err(|e| match e {
            SplitErr::Fail(m) => m,
            SplitErr::Unsure => "分割の結果を確かめられません".to_string(),
        })
    })();
    let _ = std::fs::remove_dir_all(work);
    result
}

/// 結果の辞書へ入れる、分割の欄（split_parts・split_shape・split_how・row_axis・axis_seconds・race_winner）。分割しなかった回は、いつもの空の値。
pub fn fields(chosen: Option<&Value>, taken: Option<&Taken>) -> Vec<(&'static str, Value)> {
    let (Some(c), Some(t)) = (chosen, taken) else {
        return vec![
            ("split_parts", json!(0)),
            ("split_shape", json!("")),
            ("split_how", json!("")),
            ("row_axis", json!("")),
            ("axis_seconds", Value::Null),
            ("race_winner", json!("")),
        ];
    };
    let parts = t
        .stats
        .get("parts")
        .and_then(Value::as_i64)
        .filter(|n| *n != 0)
        .unwrap_or_else(|| c.get("plan").and_then(Value::as_array).map_or(0, Vec::len) as i64);
    vec![
        ("split_parts", json!(parts)),
        ("split_shape", c.get("mode").cloned().unwrap_or(Value::Null)),
        ("split_how", json!(how(c))),
        ("row_axis", json!(t.stats.get("row_axis").filter(|v| pyish::truthy(v)).cloned().unwrap_or_else(|| json!("")))),
        ("axis_seconds", t.stats.get("axis_seconds").cloned().unwrap_or(Value::Null)),
        ("race_winner", json!(t.winner)),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_without_period_and_when_rust_is_chosen() {
        let plain = json!({"name": "a"}).as_object().cloned().unwrap();
        let period = json!({"name": "a", "period": {"enabled": true}}).as_object().cloned().unwrap();
        let off = json!({"name": "a", "period": {"enabled": false}}).as_object().cloned().unwrap();
        assert!(accepts(&plain, true).is_ok());
        assert!(accepts(&off, true).is_ok());
        assert!(accepts(&period, true).unwrap_err().contains("期間指定"));
        assert!(accepts(&plain, false).unwrap_err().contains("DATARELAY_SPLIT_WORKER"));
        assert!(accepts(&period, false).unwrap_err().contains("期間指定"), "期間指定が先に出る（環境変数を足しても取れない）");
    }

    #[test]
    fn words_follow_the_python_result_line() {
        let row = json!({"mode": "row", "plan": [], "parts": 3, "row": {"parts": 3}});
        let grid = json!({"mode": "grid", "plan": [{}, {}, {}, {}, {}, {}], "parts": 6, "row": {"parts": 2}});
        let column = json!({"mode": "column", "plan": [{}, {}], "parts": 2});
        assert_eq!(how(&row), "行3分割");
        assert_eq!(how(&grid), "行2×列3（6片）");
        assert_eq!(how(&column), "列2分割");
        assert_eq!(label("行3分割", ""), " / 行3分割");
        assert_eq!(label("行3分割", "split"), " / 競争は行3分割の勝ち");
        assert_eq!(label("行3分割", "normal"), " / 競争は分割なしの勝ち");
    }

    #[test]
    fn fields_are_empty_unless_taken() {
        let f: Map<String, Value> = fields(None, None).into_iter().map(|(k, v)| (k.to_string(), v)).collect();
        assert_eq!(f["split_parts"], json!(0));
        assert_eq!(f["split_how"], json!(""));
        assert!(f["axis_seconds"].is_null());
        let chosen = json!({"mode": "row", "plan": [], "parts": 2, "row": {"parts": 2}});
        let mut stats = Map::new();
        stats.insert("row_axis".into(), json!("得意先"));
        stats.insert("parts".into(), json!(2));
        let taken = Taken { rows: 3, cols: 2, winner: "", stats };
        let f: Map<String, Value> = fields(Some(&chosen), Some(&taken)).into_iter().map(|(k, v)| (k.to_string(), v)).collect();
        assert_eq!((f["split_parts"].clone(), f["split_shape"].clone(), f["row_axis"].clone()), (json!(2), json!("row"), json!("得意先")));
    }
}
