//! 分割の 1 パートを実行して CSV へ保存する（app.py の process_split_part。ワーカーの `split_part`）。
//!
//! 担当外の列を外し、担当する行だけに絞って問い合わせ、CSV へ保存する。出力形式の変換も公開も行わない。RNE ファイルは変更しない。
//! 期間指定が有効な対象は、RNE を開いた直後に相対期間を当てる（`periodrun::apply_dynamic_period`。2.179.0〜。Python と同じく、実行の直前の確かめ直しはしない。
//! 分割の片は、期間の軸でパートごとに期間を変えることがあるため）。
use crate::export::ExportErr;
use crate::inspectrun;
use crate::navi::Navi;
use crate::navi::Spec;
use crate::routes::Core;
use crate::{config, periodrun, pyish, rnelayout};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::time::Instant;

/// 「条件式が長すぎる」失敗か（split_filter_too_long）。この軸では何度やっても同じ結果になる種類の失敗。
pub fn filter_too_long(err: &str) -> bool {
    err.contains("KVR52020") || (err.contains("NAVI_ERROR_EXECMD") && err.contains("長すぎる"))
}

/// 工程の様子を書く（親は書きかけのファイルの大きさしか見られない。どの工程にいるかはここから知らせる）。
struct Status {
    path: Option<PathBuf>,
    label: String,
    started: Instant,
    step: String,
}

impl Status {
    fn step(&mut self, name: &str, extra: &[(&str, Value)]) {
        self.step = name.to_string();
        let Some(path) = &self.path else { return };
        let mut d = Map::new();
        d.insert("part".into(), json!(self.label));
        d.insert("step".into(), json!(name));
        d.insert("elapsed".into(), json!((self.started.elapsed().as_secs_f64() * 100.0).round() / 100.0));
        d.insert("at".into(), json!(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |t| t.as_secs_f64())));
        for (k, v) in extra {
            d.insert((*k).into(), v.clone());
        }
        let tmp = path.with_extension("tmp");
        if std::fs::write(&tmp, Value::Object(d).to_string()).is_ok() {
            let _ = std::fs::rename(&tmp, path);
        }
    }
}

fn int(v: Option<&Value>) -> i64 {
    v.filter(|x| pyish::truthy(x)).and_then(|x| pyish::int_or(Some(x), 0).ok()).unwrap_or(0)
}

fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

/// 行の条件が効かなかった失敗の答え（ほぼ全件が返った）。
#[allow(clippy::too_many_arguments)]
fn ineffective(
    label: &str,
    rows: i64,
    expected: Value,
    applied: &Value,
    locate: &str,
    error: String,
    elapsed: Option<f64>,
) -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("ok".into(), json!(false));
    m.insert("part".into(), json!(label));
    m.insert("row_condition_ineffective".into(), json!(true));
    m.insert("rows".into(), json!(rows));
    m.insert("expected_rows".into(), expected);
    m.insert("row_column".into(), json!(pyish::text_or_empty(applied.get("column"))));
    m.insert("row_locate".into(), json!(locate));
    m.insert("row_form".into(), json!(pyish::text_or_empty(applied.get("form"))));
    m.insert("error".into(), json!(error));
    if let Some(e) = elapsed {
        m.insert("elapsed".into(), json!(round2(e)));
    }
    m
}

/// 1 パートの指定（ワーカーの `split_part` の中身）。
pub struct Part<'a> {
    pub out_csv: &'a Path,
    /// 担当外の列
    pub drop: &'a [String],
    pub label: &'a str,
    pub row_condition: Option<&'a Map<String, Value>>,
    pub row_axis: Option<&'a Value>,
}

/// 1 パートを実行して CSV へ保存する。→ 結果（ok・part・…。失敗は ok=false と error）。ログの行は `log` へ溜める。
pub fn process_split_part(
    core: &Core,
    job: &Map<String, Value>,
    cfg: &Map<String, Value>,
    part: &Part,
    log: &mut Vec<String>,
) -> Map<String, Value> {
    let Part { out_csv, drop, label, row_condition, row_axis } = *part;
    let started = Instant::now();
    let mut st = Status {
        path: std::env::var_os("NAVI_WORKER_STATUS").filter(|p| !p.is_empty()).map(PathBuf::from),
        label: label.to_string(),
        started,
        step: String::new(),
    };
    let mut dropped = 0usize;
    let mut applied_row = Value::Null;
    let mut opened: Option<Navi> = None;
    let result = (|| -> Result<Map<String, Value>, String> {
        let rp = config::rne_path(core, job, cfg).ok_or("RNEの場所を決められません")?;
        st.step("接続", &[]);
        let (api, h) = inspectrun::open_api_catalog(core, cfg, &rp)?;
        let api = opened.insert(api);
        st.step("RNEを開く", &[]);
        if job.get("period").and_then(Value::as_object).and_then(|p| p.get("enabled")).is_some_and(pyish::truthy) {
            // 片ごとに、いまの日で相対期間を当てる（Python は datetime.now()。当てられなければ、誤った期間での公開を避けるため失敗にする）
            let conds = rnelayout::read_conditions(&rp).ok().flatten();
            periodrun::apply_dynamic_period(api, h, job, core.now(), conds.as_deref(), label, log).map_err(|e| match e {
                ExportErr::Fail(m) => m,
                ExportErr::Unsure => "期間を当てられません".to_string(),
            })?;
        }
        if !drop.is_empty() {
            st.step("担当外の列を外す", &[]);
            let t = Instant::now();
            let removed = api.apply_column_split(h, drop).map_err(|e| e.to_string())?;
            dropped = removed.len();
            log.push(format!("SPLIT_PART_REMOVE part={label} removed={dropped} elapsed={:.2}s", t.elapsed().as_secs_f64()));
        }
        if let Some(axis) = row_axis.filter(|v| pyish::truthy(v)) {
            // 管理ポイントで絞る。出力される列（データ欄）と違い、ここは実際に行が減る
            st.step("行の軸で絞る", &[]);
            let spec = Spec::from_json(axis);
            let r = if axis.get("kind") == Some(&json!("period")) {
                api.apply_row_period(h, &spec)
            } else {
                api.apply_row_categories(h, &spec)
            };
            applied_row = r.map_err(|e| e.to_string())?;
            log.push(format!(
                "SPLIT_PART_ROWAXIS part={label} 軸={} 通った形={}",
                pyish::text_or_empty(applied_row.get("column")),
                pyish::text_or_empty(applied_row.get("form"))
            ));
        }
        if let Some(rc) = row_condition.filter(|m| !m.is_empty()) {
            // 担当する行だけに絞る。ここが効かないと同じ行を何度も取ってしまうので、失敗は必ず例外にする
            st.step("行の条件を設定", &[]);
            applied_row = api.apply_row_condition(h, rc).map_err(|e| e.to_string())?;
            log.push(format!(
                "SPLIT_PART_ROWCOND part={label} 列={} 通った形={}",
                pyish::text_or_empty(applied_row.get("column")),
                pyish::text_or_empty(applied_row.get("form"))
            ));
        }
        st.step("問い合わせを実行", &[]);
        let t = Instant::now();
        api.execute(h).map_err(|e| e.to_string())?;
        let exec_elapsed = t.elapsed().as_secs_f64();
        let (rows, cols) = api.dimensions(h).map_err(|e| e.to_string())?;
        let (rows, cols) = (i64::from(rows), i64::from(cols));
        st.step("CSVへ保存", &[("rows", json!(rows)), ("cols", json!(cols))]);
        let t = Instant::now();
        api.save_csv(h, out_csv, false).map_err(|e| e.to_string())?;
        let save_elapsed = t.elapsed().as_secs_f64();
        api.close_catalog();
        let size = std::fs::metadata(out_csv).map(|m| m.len() as i64).unwrap_or(0);
        let total = started.elapsed().as_secs_f64();
        let want = row_condition
            .and_then(|m| m.get("rows"))
            .filter(|v| pyish::truthy(v))
            .or_else(|| row_axis.and_then(|a| a.get("expect_rows")).filter(|v| pyish::truthy(v)))
            .cloned();
        log.push(format!("SPLIT_PART_DONE part={label} dropped={dropped} rows={rows} cols={cols} size={size} 合計={total:.2}s"));
        st.step("完了", &[("rows", json!(rows)), ("cols", json!(cols)), ("size", json!(size))]);
        let locate = |k: &str| pyish::text_or_empty(applied_row.get(k));
        // 軸で絞ったつもりが全件返っていないかを、返ってきた行数で確かめる（データ欄への条件が空振りした前例がある）
        if let (Some(axis), None) = (row_axis.filter(|v| pyish::truthy(v)), row_condition.filter(|m| !m.is_empty())) {
            let full = int(axis.get("total_rows"));
            if full == 0 {
                log.push(format!("SPLIT_ROW_GUARD_UNAVAILABLE part={label} reason=総行数の実績が無いため絞り込みを検証できません"));
                return Ok(ineffective(
                    label,
                    rows,
                    json!(0),
                    &applied_row,
                    &pyish::text_or_empty(axis.get("location")),
                    "全体の行数がまだ分かっていないため、行で分ける前の確認ができません。一度そのまま実行して実績を作ってから、分割をお試しください".into(),
                    None,
                ));
            }
            if rows as f64 >= full as f64 * 0.95 {
                let parts = int(axis.get("parts"));
                // int(expect_rows or full/max(1, int(parts or 2)))。切り捨て
                let expected = match axis.get("expect_rows").filter(|v| pyish::truthy(v)) {
                    Some(v) => json!(int(Some(v))),
                    None => json!((full as f64 / (if parts == 0 { 2 } else { parts.max(1) }) as f64) as i64),
                };
                return Ok(ineffective(
                    label,
                    rows,
                    expected,
                    &applied_row,
                    &pyish::text_or_empty(axis.get("location")),
                    format!(
                        "行の軸「{}」で絞れませんでした。{} で設定できたのに、全体{full}行に対して{rows}行（ほぼ全件）が返っています。",
                        locate("column"),
                        if locate("form").is_empty() { "?".to_string() } else { locate("form") }
                    ),
                    Some(total),
                ));
            }
        }
        if let (Some(rc), Some(want)) = (row_condition.filter(|m| !m.is_empty()), &want) {
            let full = int(rc.get("total_rows"));
            let want_n = int(Some(want));
            if rows as f64 >= want_n as f64 * 1.5 && (full == 0 || rows as f64 >= full as f64 * 0.95) {
                return Ok(ineffective(
                    label,
                    rows,
                    want.clone(),
                    &applied_row,
                    &locate("locate"),
                    format!(
                        "行の条件が効きませんでした。「{}」に条件を設定できた（{} / {}）にもかかわらず、見込み{}行に対して{rows}行（ほぼ全件）が返っています。この列では行を絞れないため、結合すると同じ行が重複します。",
                        locate("column"),
                        if locate("locate").is_empty() { "?".to_string() } else { locate("locate") },
                        if locate("form").is_empty() { "?".to_string() } else { locate("form") },
                        pyish::py_str(want)
                    ),
                    Some(total),
                ));
            }
        }
        let mut m = Map::new();
        m.insert("ok".into(), json!(true));
        m.insert("part".into(), json!(label));
        m.insert("file".into(), json!(out_csv.to_string_lossy()));
        m.insert("rows".into(), json!(rows));
        m.insert("cols".into(), json!(cols));
        m.insert("size".into(), json!(size));
        m.insert("execute_elapsed".into(), json!(round2(exec_elapsed)));
        m.insert("save_elapsed".into(), json!(round2(save_elapsed)));
        m.insert("elapsed".into(), json!(round2(total)));
        m.insert("dropped".into(), json!(dropped));
        m.insert("row_condition".into(), json!(row_condition.is_some_and(|m| !m.is_empty())));
        m.insert("expected_rows".into(), want.or_else(|| row_axis.and_then(|a| a.get("expect_rows")).cloned()).unwrap_or(Value::Null));
        let loc = locate("locate");
        m.insert(
            "row_locate".into(),
            json!(if loc.is_empty() { pyish::text_or_empty(row_axis.and_then(|a| a.get("location"))) } else { loc }),
        );
        m.insert("row_form".into(), json!(locate("form")));
        Ok(m)
    })();
    if let Some(api) = opened.as_mut() {
        // Python の api.close()（開いたままのカタログを閉じて、セッションを閉じる）
        api.close_catalog();
        api.close_session();
    }
    match result {
        Ok(m) => m,
        Err(e) => {
            let toolong = filter_too_long(&e);
            log.push(format!(
                "SPLIT_PART_FAILED part={label} step={}{} error={e}",
                st.step,
                if toolong { " 種別=条件式が長すぎる" } else { "" }
            ));
            st.step("失敗", &[("error", json!(e))]);
            let count = |k: &str| row_axis.and_then(|a| a.get(k)).and_then(Value::as_array).map_or(0, Vec::len);
            let mut m = Map::new();
            m.insert("ok".into(), json!(false));
            m.insert("part".into(), json!(label));
            m.insert("error".into(), json!(e));
            m.insert("step".into(), json!(st.step));
            m.insert("filter_too_long".into(), json!(toolong));
            m.insert("row_axis_name".into(), json!(pyish::text_or_empty(row_axis.and_then(|a| a.get("column")))));
            m.insert("row_axis_values".into(), json!(count("values") + count("others")));
            m.insert("elapsed".into(), json!(round2(started.elapsed().as_secs_f64())));
            m
        }
    }
}

#[cfg(test)]
mod tests {
    use super::filter_too_long;

    #[test]
    fn too_long_condition_is_recognized() {
        assert!(filter_too_long("x KVR52020 y"));
        assert!(filter_too_long("NAVI_ERROR_EXECMD: 条件式が長すぎる"));
        assert!(!filter_too_long("NAVI_ERROR_EXECMD"));
        assert!(!filter_too_long("長すぎる"));
        assert!(!filter_too_long(""));
    }
}
