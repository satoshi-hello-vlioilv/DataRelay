//! 値ごとに分ける取り方の、中間 CSV の振り分けと判定（lib/navi_variants.py の split_csv・need_relax・relax_hint・relaxed・summary。段 N4-14）。
//!
//! まとめて 1 回で受け取った中間 CSV を、item 列の値ごとの CSV に分ける。値ごとのファイルは「その値の行だけ」を手元で振り分けて作るので、
//! サーバー側の絞り込みが効いていなくても、ほかの値の行は混ざらない。元と同じ文字コード・同じ見出しで書く。
//! 文字コードは cp932・utf-8-sig・utf-8 の順に試す（読み違えたら、書きかけを捨てて次で読み直す）。
//! まだ実行から呼ばれない（値ごとに分ける対象を Rust へ移す段で使う）。
use crate::variantscount::decode_all;
use crate::{navi, pyish, viewer};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

const ENCODINGS: [&str; 3] = ["cp932", "utf-8-sig", "utf-8"];
/// csv.reader の 1 項目の上限を超えたときの Python の文。
const FIELD_LIMIT_MESSAGE: &str = "field larger than field limit (131072)";

/// 分けた値 1 つぶん。
#[derive(Debug, PartialEq)]
pub struct Part {
    pub value: String,
    /// 書いたファイル
    pub path: PathBuf,
    pub rows: i64,
}

/// 振り分けの結果（split_csv の戻り）。
#[derive(Debug)]
pub struct Split {
    pub missing_column: bool,
    pub header: Vec<String>,
    /// item 列に出てきた値（出てきた順）
    pub found: Vec<String>,
    pub rows: i64,
    /// 値が空でどこにも入れなかった行
    pub blank: i64,
    pub encoding: String,
    /// 値ごとのファイル（values を渡したときはその並び。None なら出てきた順）
    pub parts: Vec<Part>,
}

impl Split {
    pub fn to_json(&self) -> Value {
        let mut parts = serde_json::Map::new();
        for p in &self.parts {
            parts.insert(p.value.clone(), json!({"path": p.path.to_string_lossy(), "rows": p.rows}));
        }
        json!({"missing_column": self.missing_column, "header": self.header, "found": self.found, "rows": self.rows, "blank": self.blank,
               "encoding": self.encoding, "parts": parts})
    }
}

/// 行の列を、元の文字コードで書く（Python の `open(..., 'w', encoding=enc, newline='')` の書き）。
fn encode(text: &str, enc: &str) -> Result<Vec<u8>, String> {
    match enc {
        "utf-8-sig" => Ok([&[0xEF, 0xBB, 0xBF][..], text.as_bytes()].concat()),
        "utf-8" => Ok(text.as_bytes().to_vec()),
        _ => cp932(text),
    }
}

/// cp932 で書く。Python の cp932 は、単独の 0x80・0xA0・0xFD〜0xFF（U+0080・U+F8F0〜U+F8F3）も書く（navi::cp932_decode_strict が読む 5 つ）。
/// encoding_rs はそこを書けないので、その 5 つだけ 1 バイトで書き、残りは navi::cp932_encode に任せる。
fn cp932(text: &str) -> Result<Vec<u8>, String> {
    let special = |c: char| match c {
        '\u{80}' => Some(0x80u8),
        '\u{F8F0}' => Some(0xA0),
        '\u{F8F1}' => Some(0xFD),
        '\u{F8F2}' => Some(0xFE),
        '\u{F8F3}' => Some(0xFF),
        _ => None,
    };
    let (mut out, mut run) = (Vec::<u8>::new(), String::new());
    for c in text.chars() {
        match special(c) {
            Some(b) => {
                out.extend(navi::cp932_encode(&run)?);
                run.clear();
                out.push(b);
            }
            None => run.push(c),
        }
    }
    out.extend(navi::cp932_encode(&run)?);
    Ok(out)
}

/// 書き手 1 つ（値ごとのファイル）。
struct Sink {
    value: String,
    path: PathBuf,
    text: String,
    rows: i64,
}

/// split_csv。`values` が None なら出てきた値すべて（`limit` を超えたら失敗）。失敗は Python が投げる例外の文。
pub fn split_csv(path: &Path, item: &str, values: Option<&[String]>, out_dir: &Path, limit: i64) -> Result<Split, String> {
    let buf = std::fs::read(path).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(out_dir).map_err(|e| e.to_string())?;
    for enc in ENCODINGS {
        let Some(text) = decode_all(&buf, enc) else { continue };
        let records = crate::splitdata::csv_records(&text, ',').map_err(|_| FIELD_LIMIT_MESSAGE.to_string())?;
        let mut it = records.into_iter();
        let head = it.next();
        let names: Vec<String> = head.iter().flatten().map(|x| pyish::strip(x).to_string()).collect();
        let idx = head.as_ref().and_then(|_| names.iter().position(|n| n == item));
        let (Some(head), Some(i)) = (head, idx) else {
            return Ok(Split {
                missing_column: true,
                header: names,
                found: vec![],
                rows: 0,
                blank: 0,
                encoding: enc.into(),
                parts: vec![],
            });
        };
        let mut sinks: Vec<Sink> = vec![];
        // 値 → 書き手の位置（None は、その値を捨てる）
        let mut seen: Vec<(String, Option<usize>)> = vec![];
        let (mut found, mut last, mut rows, mut blank) = (Vec::<String>::new(), String::new(), 0i64, 0i64);
        let open = |value: &str, sinks: &mut Vec<Sink>| -> Result<Option<usize>, String> {
            if let Some(w) = values {
                if !w.iter().any(|x| x == value) {
                    return Ok(None);
                }
            } else if sinks.len() as i64 >= limit {
                return Err(format!(
                    "出てきた値が {limit} を超えました。値ごとのファイルは {limit} までです。分ける項目が合っているか（日時や番号のように値が多い項目でないか）を確かめてください"
                ));
            }
            let n = match values {
                Some(w) => w.iter().position(|x| x == value).unwrap_or(0),
                None => sinks.len(),
            };
            sinks.push(Sink {
                value: value.into(),
                path: out_dir.join(format!("part_{n:02}.csv")),
                text: viewer::csv_row(&head, ','),
                rows: 0,
            });
            Ok(Some(sinks.len() - 1))
        };
        for row in it {
            if !row.iter().any(|c| !pyish::strip(c).is_empty()) {
                continue;
            }
            rows += 1;
            let own = row.get(i).map(|c| pyish::strip(c).to_string()).unwrap_or_default();
            let inherited = own.is_empty();
            let cell = if inherited { last.clone() } else { own };
            last = cell.clone();
            if cell.is_empty() {
                blank += 1;
                continue;
            }
            let slot = match seen.iter().find(|(v, _)| *v == cell) {
                Some((_, s)) => *s,
                None => {
                    found.push(cell.clone());
                    let s = open(&cell, &mut sinks)?;
                    seen.push((cell.clone(), s));
                    s
                }
            };
            if let Some(s) = slot {
                let mut row = row;
                if inherited {
                    if i >= row.len() {
                        return Err("list assignment index out of range".into());
                    }
                    row[i] = cell;
                }
                sinks[s].text.push_str(&viewer::csv_row(&row, ','));
                sinks[s].rows += 1;
            }
        }
        // 指定した値は、1 行も無くても空のファイルを作る（0 件を断るのは、あとの変換）
        for v in values.unwrap_or(&[]) {
            if !sinks.iter().any(|s| s.value == *v) {
                open(v, &mut sinks)?;
            }
        }
        let mut parts: Vec<Part> = vec![];
        let order: Vec<&Sink> = match values {
            Some(w) => w.iter().filter_map(|v| sinks.iter().find(|s| s.value == *v)).collect(),
            None => sinks.iter().collect(),
        };
        for s in order {
            if parts.iter().any(|p| p.value == s.value) {
                continue;
            }
            std::fs::write(&s.path, encode(&s.text, enc)?).map_err(|e| e.to_string())?;
            parts.push(Part { value: s.value.clone(), path: s.path.clone(), rows: s.rows });
        }
        return Ok(Split { missing_column: false, header: names, found, rows, blank, encoding: enc.into(), parts });
    }
    Err(format!("中間CSVの文字コードを読めません: {}", path.display()))
}

/// RNE の条件欄の絞り込みを外す必要があるか（need_relax）。
pub fn need_relax(values: &[String], rne_keys: &[String], everything: bool) -> bool {
    if everything {
        return !rne_keys.is_empty();
    }
    values.iter().any(|v| !rne_keys.contains(v))
}

/// 問い合わせの前に出す一言（query_text。値を絞る段・実行中）。ov は実行時の条件の差し替え。
pub fn query_text(ov: &serde_json::Map<String, serde_json::Value>) -> String {
    let item = pyish::text_or_empty(ov.get("item"));
    if ov.get("all").is_some_and(pyish::truthy) {
        return format!("{item} の絞り込みを外し、出てきた値すべてを1回で問い合わせます");
    }
    let values: Vec<String> =
        ov.get("values").and_then(serde_json::Value::as_array).map(|a| a.iter().map(pyish::py_str).collect()).unwrap_or_default();
    format!("{item} を {}値（{}）に絞ります", values.len(), values.join("・"))
}

/// 外す形の 2 つ目に渡すキー（relax_hint）。指定した値の 1 つ目、無ければ RNE のいまのキー。
pub fn relax_hint(values: &[String], rne_keys: &[String]) -> String {
    values.first().or_else(|| rne_keys.first()).cloned().unwrap_or_default()
}

/// RNE の条件を外せたか（relaxed）。
pub fn relaxed(found: &[String], rne_keys: &[String], values: &[String], everything: bool) -> bool {
    if rne_keys.is_empty() || !need_relax(values, rne_keys, everything) {
        return true;
    }
    found.iter().any(|v| !rne_keys.contains(v))
}

/// 値ごとの結果をまとめた 1 行（summary）。results: [{value, ok, rows, error}]。
pub fn summary(results: &[Value]) -> String {
    let ok: Vec<&Value> = results.iter().filter(|r| r.get("ok").is_some_and(pyish::truthy)).collect();
    let ng: Vec<&Value> = results.iter().filter(|r| !r.get("ok").is_some_and(pyish::truthy)).collect();
    let rows = |r: &Value| r.get("rows").filter(|v| pyish::truthy(v)).and_then(Value::as_i64).unwrap_or(0);
    let parts: Vec<String> = ok.iter().map(|r| format!("{} {}件", pyish::text_or_empty(r.get("value")), group3(rows(r)))).collect();
    let mut text = if parts.is_empty() {
        format!("0/{}ファイル", results.len())
    } else {
        format!("{}/{}ファイル（{}）", ok.len(), results.len(), parts.join("・"))
    };
    if !ng.is_empty() {
        let bad: Vec<String> = ng
            .iter()
            .map(|r| {
                let e = pyish::text_or_empty(r.get("error"));
                format!("{}（{}）", pyish::text_or_empty(r.get("value")), e.chars().take(60).collect::<String>())
            })
            .collect();
        text.push_str(&format!(" / 失敗: {}", bad.join("・")));
    }
    text
}

/// f'{n:,}'（3 桁区切り）。
pub fn group3(n: i64) -> String {
    let s = n.abs().to_string();
    let mut out = String::new();
    for (k, c) in s.chars().enumerate() {
        if k > 0 && (s.len() - k).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    if n < 0 {
        format!("-{out}")
    } else {
        out
    }
}
