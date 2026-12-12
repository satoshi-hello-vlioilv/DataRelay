//! 値ごとに分けて出す回の問い合わせ条件（app.py の _variant_conditions。段 N4-17）。実行前に呼び、指定の値だけが返るようにする。
//!
//! 1. RNE の条件欄のキー（例: LS4）に無い値を頼んでいれば、条件欄の絞り込みを外す（外さないと LS4 以外が 0 件になる）
//! 2. 表側の同じ名前の管理ポイントのカテゴリを、指定の値だけにする（行分割で実績のある apply_row_categories）
//!
//! 2 が通らなければ、外したまま全部の値を取る（遅いが、手元で値ごとに振り分けるのでファイルは正しい）。→ 何をしたか（note）。
//! 出てきた値すべて（ov.all）のときは 1 だけ（RNE がキーで絞っていれば外す）。全部の値が欲しいので、表側は絞らない。
use crate::navi::{Navi, Spec, NAVI_SIDE};
use crate::{pyish, variantsplit};
use serde_json::{json, Map, Value};

fn strings(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array).map(|a| a.iter().map(pyish::py_str).collect()).unwrap_or_default()
}

/// 条件を当てる。→ note（relax・restrict・restrict_error。絞れたときは restrict_count・others_hidden も）。
/// 外す段が失敗したときは、Python と同じに例外（Err）で返す。
pub fn variant_conditions(
    api: &Navi,
    h: i32,
    job_name: &str,
    ov: &Map<String, Value>,
    line: &str,
    log: &mut Vec<String>,
) -> Result<Map<String, Value>, String> {
    let item = pyish::text_or_empty(ov.get("item"));
    let values = strings(ov.get("values"));
    let rne_keys = strings(ov.get("rne_keys"));
    let every = ov.get("all").is_some_and(pyish::truthy);
    let mut note = Map::new();
    for k in ["relax", "restrict", "restrict_error"] {
        note.insert(k.into(), json!(""));
    }
    if variantsplit::need_relax(&values, &rne_keys, every) {
        let got = api.relax_condition(h, &item, &variantsplit::relax_hint(&values, &rne_keys)).map_err(|e| e.to_string())?;
        note.insert("relax".into(), json!(pyish::text_or_empty(got.get("form"))));
    }
    if every {
        // 全部の値が欲しいので、表側は絞らない
    } else if ov.get("side_index").is_none_or(Value::is_null) {
        note.insert("restrict_error".into(), json!(format!("表側に「{item}」の管理ポイントが無いため、サーバー側では絞れません")));
    } else {
        let spec = Spec::from_json(&json!({
            "column": item, "locate": NAVI_SIDE, "index": ov.get("side_index").and_then(Value::as_i64).unwrap_or(0), "location": "表側",
            "values": values, "others": [], "part": 0, "parts": 1
        }));
        match api.apply_row_categories(h, &spec) {
            Ok(got) => {
                note.insert("restrict".into(), json!(pyish::text_or_empty(got.get("form"))));
                note.insert("restrict_count".into(), got.get("values").cloned().unwrap_or(Value::Null));
                note.insert("others_hidden".into(), got.get("others").cloned().unwrap_or(Value::Null));
            }
            Err(e) => {
                note.insert("restrict_error".into(), json!(e.to_string()));
            }
        }
    }
    let t = |k: &str| {
        let s = pyish::text_or_empty(note.get(k));
        if s.is_empty() {
            "-".to_string()
        } else {
            s
        }
    };
    log.push(format!(
        "VARIANT_CONDITION line={line} job={job_name} item={item} values={} relax={} restrict={} restrict_error={}",
        pyish::py_str(&json!(values)),
        t("relax"),
        t("restrict"),
        t("restrict_error")
    ));
    Ok(note)
}
