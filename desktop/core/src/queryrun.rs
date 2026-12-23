//! クエリ（Power Query の M の式。入力の種類 mquery）の実行側。lib/navi_mrun.py の write_m_intermediate・write_table_csv・as_table・
//! output_name と、lib/navi_mconv.py の cell_text と同じ結果にする。手元の対象の実行（localrun）が、クエリの対象の中間 CSV を作るのに使う。
//!
//! 流れ: 出すクエリを決める → M を評価する（評価の外側の文脈［場所の読み替え・読んだフォルダーの記録］を渡す） → 表にする →
//! 誤りのセルは空にして数え、入れ子（表・レコード・リスト）は型の名前で書く → 変換に渡す中間 CSV（UTF-8 BOM 付き）へ。
//! 評価できると言えない式（Rust の M が受け持たない関数など）は「Rust のワーカーでは評価できません」と断る。決められない失敗は、
//! 推測で別の文にせず、同じ断りにする（実機チェックが「違う」と見せる）。
use crate::mlang::document::Document;
use crate::mlang::value::{force, EvalErr, Value as MV};
use crate::mlang::{host, ops};
use crate::mpreview;
use crate::paths::{self, Bases};
use serde_json::{json, Map, Value};
use std::path::Path;
use std::rc::Rc;
use std::time::Instant;

/// Rust のワーカーでは評価できないときの文（Python のワーカーなら評価できるかもしれない）。
pub(crate) const NOT_HERE: &str = "この形の式（または値）は、このアプリではまだ計算できません";

fn text(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

/// 評価の失敗の文（M の誤りは説明。決められない物は NOT_HERE）。
pub(crate) fn eval_text(e: EvalErr) -> String {
    match e {
        EvalErr::M(m) => m.message(),
        EvalErr::Unsupported => NOT_HERE.to_string(),
    }
}

/// `{:.15g}`（Python の書式 g。有効数字 15 桁、末尾の 0 は落とす）。指数の形になる数は呼ぶ側が repr に替える。
fn g15(v: f64) -> String {
    if v == 0.0 {
        return if v.is_sign_negative() { "-0".into() } else { "0".into() };
    }
    let sci = format!("{:.14e}", v.abs()); // 例: 1.23450000000000e2
    let (mant, exp) = sci.split_once('e').unwrap_or((&sci, "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    let sign = if v < 0.0 { "-" } else { "" };
    if !(-4..15).contains(&exp) {
        // 指数の形（呼ぶ側は 'e' を見て repr に替える）
        let digits = mant.replace('.', "");
        let digits = digits.trim_end_matches('0');
        let (head, tail) = digits.split_at(1.min(digits.len()));
        let body = if tail.is_empty() { head.to_string() } else { format!("{head}.{tail}") };
        return format!("{sign}{body}e{}{:02}", if exp < 0 { '-' } else { '+' }, exp.abs());
    }
    let digits: String = mant.chars().filter(|c| *c != '.').collect(); // 15 桁
    let point = exp + 1; // 小数点の位置（先頭から）
    let (int_part, frac_part) = if point <= 0 {
        ("0".to_string(), format!("{}{}", "0".repeat((-point) as usize), digits))
    } else {
        let p = point as usize;
        (digits[..p.min(digits.len())].to_string(), digits.get(p..).unwrap_or("").to_string())
    };
    let frac = frac_part.trim_end_matches('0');
    if frac.is_empty() {
        format!("{sign}{int_part}")
    } else {
        format!("{sign}{int_part}.{frac}")
    }
}

/// navi_mconv.format_duration（期間を 1.02:03:04.5000000 の形に）。単位はマイクロ秒。
fn duration_text(micros: i128) -> String {
    let sign = if micros < 0 { "-" } else { "" };
    let a = micros.abs();
    let (days, rest) = (a / 86_400_000_000, a % 86_400_000_000);
    let (secs, micro) = (rest / 1_000_000, rest % 1_000_000);
    let (h, rem) = (secs / 3600, secs % 3600);
    let (mi, se) = (rem / 60, rem % 60);
    let frac = if micro != 0 { format!(".{micro:06}0") } else { String::new() };
    if days != 0 {
        format!("{sign}{days}.{h:02}:{mi:02}:{se:02}{frac}")
    } else {
        format!("{sign}{h:02}:{mi:02}:{se:02}{frac}")
    }
}

/// navi_mconv.cell_text（表のセルを、ファイルへ書く文字にする）。入れ子・型・関数・バイナリは型の名前（頭だけ大文字）。
pub(crate) fn cell_text(v: &MV) -> String {
    match v {
        MV::Null => String::new(),
        MV::Bool(b) => if *b { "TRUE" } else { "FALSE" }.to_string(),
        MV::Int(i) => i.to_string(),
        MV::Float(f) => {
            if !f.is_finite() {
                return String::new();
            }
            let s = g15(*f);
            if s.contains('e') {
                crate::pyish::float_repr(*f)
            } else {
                s
            }
        }
        MV::DateTime(t) | MV::DateTimeZone(t, _) => t.format("%Y-%m-%d %H:%M:%S").to_string(),
        MV::Date(d) => d.format("%Y-%m-%d").to_string(),
        MV::Time(t) => t.format("%H:%M:%S").to_string(),
        MV::Duration(d) => duration_text(*d),
        MV::Text(s) => s.clone(),
        other => mpreview::capitalize(ops::type_name(other)),
    }
}

/// クエリの式を読む（navi_mrun.document）。読めなければ理由の文。
fn open(q: &Value) -> Result<Document, String> {
    let name = text(&q["name"]);
    Document::from_text(text(&q["code"]), if name.is_empty() { "クエリ1" } else { name }).map_err(|e| match e {
        crate::mlang::document::DocErr::Syntax(m) => m,
        crate::mlang::document::DocErr::Unsupported => NOT_HERE.to_string(),
    })
}

/// 対象が出すクエリの名前（事前診断に出す）。決まらなければ理由の文。
pub(crate) fn shown_name(q: &Value, job: &Map<String, Value>) -> Result<String, String> {
    output_name(&open(q)?, q, job)
}

/// どのクエリを出すか（output_name）。対象で選んでいればそれ、無ければクエリの既定、それも無ければ式から決める。
pub(crate) fn output_name(doc: &Document, q: &Value, job: &Map<String, Value>) -> Result<String, String> {
    let from_job = crate::pyish::strip(&crate::pyish::text_or_empty(job.get("query_out"))).to_string();
    let want = if from_job.is_empty() { text(&q["output"]).to_string() } else { from_job };
    let names = doc.names();
    if !want.is_empty() && names.contains(&want) {
        return Ok(want);
    }
    if !want.is_empty() {
        return Err(format!(
            "出すクエリ「{want}」が、クエリ「{}」の式の中にありません（あるのは {}）。",
            text(&q["name"]),
            names.join("・")
        ));
    }
    doc.main_name().map_err(eval_text)
}

/// 書き出した表の内訳（write_table_csv の戻り）。
pub(crate) struct Written {
    pub rows: usize,
    pub types: Map<String, Value>,
    pub errors: i64,
    pub samples: Map<String, Value>,
    pub nested: Vec<String>,
}

/// write_table_csv（表を、変換に渡す中間 CSV［見出し 1 行］へ書く）。誤りのセルは空にして数え、入れ子は型の名前で書く。
pub(crate) fn write_table_csv(
    columns: &[String],
    rows: Vec<Vec<MV>>,
    types: &[Option<crate::mlang::parse::MType>],
    dst: &Path,
) -> Result<Written, String> {
    let forced = mpreview::force_rows(rows).map_err(eval_text)?;
    let mut out_types = Map::new();
    for (i, c) in columns.iter().enumerate() {
        let values: Vec<&MV> = forced.iter().filter_map(|r| r.get(i)).collect();
        out_types.insert(c.clone(), json!(mpreview::column_type(types.get(i).and_then(|t| t.as_ref()), &values)));
    }
    let (mut errors, mut samples) = (0_i64, Map::new());
    let mut nested = std::collections::BTreeSet::new();
    let mut out: Vec<u8> = vec![0xEF, 0xBB, 0xBF];
    crate::export::csv_row(columns, ',', &mut out);
    for r in &forced {
        let mut line = Vec::with_capacity(r.len());
        for (i, v) in r.iter().enumerate() {
            match v {
                MV::ErrorCell(e) => {
                    errors += 1;
                    let name = columns.get(i).cloned().unwrap_or_default();
                    samples.entry(name).or_insert_with(|| json!(e.message()));
                    line.push(String::new());
                }
                MV::Table(_) | MV::Record(_) | MV::List(_) => {
                    nested.insert(columns.get(i).cloned().unwrap_or_default());
                    line.push(cell_text(v));
                }
                _ => line.push(cell_text(v)),
            }
        }
        crate::export::csv_row(&line, ',', &mut out);
    }
    if let Some(dir) = dst.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(dst, out).map_err(|e| e.to_string())?;
    Ok(Written { rows: forced.len(), types: out_types, errors, samples, nested: nested.into_iter().collect() })
}

/// 評価の外側の文脈（場所の読み替え）を渡す。
pub(crate) fn enter(bases: Bases) {
    host::set_resolver(Some(Rc::new(move |p: &str| bases.resolve_path(Some(&paths::expand(p)), None))));
    host::begin(None);
}

/// write_m_intermediate（クエリを評価し、変換に渡す中間 CSV へ書く）。→ (行数, 列数, 内訳)。
/// 内訳は Python の stat と同じ項目（query・output・rows・columns・error_cells・error_samples・nested_columns・types・folders・elapsed）。
pub(crate) fn write_intermediate(
    b: &Bases,
    q: &Value,
    job: &Map<String, Value>,
    reject_zero: bool,
    dst: &Path,
    log: &mut Vec<String>,
) -> Result<(i64, i64, Map<String, Value>), String> {
    let started = Instant::now();
    let name_of = text(&q["name"]);
    let doc = open(q)?;
    let name = output_name(&doc, q, job)?;
    enter(b.clone());
    let evaluated = doc.evaluate(Some(&name), None, vec![]);
    let (_notes, folders) = host::end();
    host::set_resolver(None);
    let v = evaluated.and_then(|v| force(&v)).map_err(eval_text)?;
    if matches!(v, MV::Function(_)) {
        return Err(format!("クエリ「{name}」の結果は関数です。ファイルへ出すのは表を返すクエリを選んでください。"));
    }
    let (columns, rows, types) = mpreview::as_table(v).map_err(eval_text)?;
    if reject_zero && rows.is_empty() {
        return Err(format!("クエリ「{name}」の結果が0件のため出力を中止しました"));
    }
    let w = write_table_csv(&columns, rows, &types, dst)?;
    let elapsed = (started.elapsed().as_secs_f64() * 1000.0).round_ties_even() / 1000.0;
    let mut stat = Map::new();
    stat.insert("query".into(), json!(name_of));
    stat.insert("output".into(), json!(name));
    stat.insert("rows".into(), json!(w.rows));
    stat.insert("columns".into(), json!(columns.len()));
    stat.insert("error_cells".into(), json!(w.errors));
    stat.insert("error_samples".into(), Value::Object(w.samples.clone()));
    stat.insert("nested_columns".into(), json!(w.nested));
    stat.insert("types".into(), Value::Object(w.types.clone()));
    stat.insert("folders".into(), json!(folders));
    stat.insert("elapsed".into(), json!(elapsed));
    log.push(format!(
        "M_QUERY_READ query={name_of} output={name} rows={} columns={} error_cells={} nested={} elapsed={elapsed:.2}s 中間CSV={}",
        w.rows,
        columns.len(),
        w.errors,
        crate::pyish::py_repr(&json!(w.nested)),
        dst.display()
    ));
    if w.errors > 0 {
        let sample: Vec<String> = w.samples.iter().take(3).map(|(k, v)| format!("{k}: {}", text(v))).collect();
        log.push(format!("M_QUERY_ERROR_CELLS query={name_of} 箇所={} 誤りのセルを空にしました 例={}", w.errors, sample.join("、")));
    }
    let typed: Vec<String> = w
        .types
        .iter()
        .filter(|(_, v)| text(v) != "text")
        .map(|(k, v)| format!("{}: {}", crate::pyish::repr_str(k), crate::pyish::repr_str(text(v))))
        .collect();
    if !typed.is_empty() {
        log.push(format!("M_QUERY_COLUMN_TYPES query={name_of} 型を決めた列={} 内訳={{{}}}", typed.len(), typed.join(", ")));
    }
    Ok((w.rows as i64, columns.len() as i64, stat))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn g15_like_python() {
        assert_eq!(g15(1.5), "1.5");
        assert_eq!(g15(100.0), "100");
        assert_eq!(g15(0.1), "0.1");
        assert_eq!(g15(-2.25), "-2.25");
        assert_eq!(g15(0.0001), "0.0001");
        assert_eq!(g15(123456789012345.0), "123456789012345");
        assert!(g15(1e15).contains('e'));
        assert!(g15(0.00001).contains('e'));
        assert_eq!(g15(0.1 + 0.2), "0.3");
    }

    #[test]
    fn duration_like_python() {
        assert_eq!(duration_text(3_723_000_000), "01:02:03");
        assert_eq!(duration_text(90_000_000_000 + 5), "1.01:00:00.0000050");
        assert_eq!(duration_text(-1_000_000), "-00:00:01");
    }
}
