//! 中間 CSV を読み、見出しと本体を取り出す（app.py の read_extract・_stream_csv_extract・unique_headers と、lib/navi_crosstab.py の header_shape・flatten_header・block_suffixes）。
//!
//! 明細は 1 行目が見出し。表頭のある RNE（集計表）は、読込形式の指定に関わらず、段になった見出しを 1 段に畳む
//! （データ項目の名前＋「#」＋そのブロックの表頭の値）。本体は、見出しの列数に合わせて、足りなければ空で埋め、余れば切る。
//! 読んだあとで、件数・列数を確かめる（Python と同じ文で断る）。
use crate::export::ExportErr;
use crate::rnelayout::Layout;
use crate::{pyish, splitdata};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::collections::HashSet;
use std::path::Path;

type R<T> = Result<T, ExportErr>;

/// 表頭の値が空（NULL のカテゴリなど）のときに、列名へ入れる言葉。
const BLANK_LABEL: &str = "空欄";
/// 集計表の見出しの判断に、見出しの段数のほかに先読みする行数。
const EXTRA_SCAN_ROWS: usize = 3;

/// 見出しの読み方（HeaderShape）。
pub enum Shape<'a> {
    /// 先頭 1 行
    Plain,
    /// 「集計表」指定の表頭なし RNE。先頭 1 行を読み飛ばして、2 行目
    SkipFirst,
    Crosstab(&'a Layout),
}

/// 見出しの読み方を決める（header_shape）。
pub fn header_shape<'a>(read_type: Option<&Value>, layout: Option<&'a Layout>) -> Shape<'a> {
    if let Some(l) = layout.filter(|l| l.crosstab) {
        return Shape::Crosstab(l);
    }
    if read_type == Some(&json!("集計表")) {
        return Shape::SkipFirst;
    }
    Shape::Plain
}

impl Shape<'_> {
    /// 判断に使う先頭の行数。
    fn lookahead(&self) -> usize {
        match self {
            Shape::Crosstab(l) => l.head.len() + 1 + EXTRA_SCAN_ROWS,
            Shape::SkipFirst => 2,
            Shape::Plain => 1,
        }
    }

    /// 先頭の行から、(列名, 見出しとして使った行数, 情報)。列名が決まらなければ None。
    fn resolve(&self, rows: &[Vec<String>]) -> (Option<Vec<String>>, usize, Info) {
        let plain = |kind: &'static str| Info { kind, ..Info::default() };
        if rows.is_empty() {
            return (None, 0, plain(self.kind()));
        }
        match self {
            Shape::Crosstab(l) => flatten_header(rows, l),
            Shape::SkipFirst => {
                if rows.len() < 2 {
                    return (None, rows.len(), plain("skip_first"));
                }
                (Some(rows[1].clone()), 2, plain("skip_first"))
            }
            Shape::Plain => (Some(rows[0].clone()), 1, plain("plain")),
        }
    }

    fn kind(&self) -> &'static str {
        match self {
            Shape::Crosstab(_) => "crosstab",
            Shape::SkipFirst => "skip_first",
            Shape::Plain => "plain",
        }
    }
}

/// 見出しの形の情報（flatten_header の 3 つ目の答え）。
#[derive(Default, Debug)]
pub struct Info {
    pub kind: &'static str,
    pub side: usize,
    pub data: usize,
    pub structure_ok: bool,
}

/// セルを文字にする（_cell）。改行を落とし、前後の空白を落とす。
fn cell(row: &[String], i: usize) -> String {
    match row.get(i) {
        None => String::new(),
        Some(v) => pyish::strip(&v.replace(['\r', '\n'], "")).to_string(),
    }
}

/// ブロックごとの表頭の値から、列名の後ろに付ける文字を決める（block_suffixes）。
fn block_suffixes(labels: &[String]) -> Vec<String> {
    let bases: Vec<String> = labels.iter().map(|x| if x.is_empty() { BLANK_LABEL.to_string() } else { x.clone() }).collect();
    let real: HashSet<&String> = bases.iter().collect();
    let mut used: HashSet<String> = HashSet::new();
    let mut out = Vec::new();
    for b in &bases {
        let mut name = b.clone();
        if used.contains(&name) {
            let mut n = 2;
            while used.contains(&format!("{b}_{n}")) || real.contains(&format!("{b}_{n}")) {
                n += 1;
            }
            name = format!("{b}_{n}");
        }
        used.insert(name.clone());
        out.push(name);
    }
    out
}

/// データ項目の名前が並ぶ段を探す（_names_row）。表側より右が、データ項目の名前の繰り返しになっている行。
fn names_row(rows: &[Vec<String>], s: usize, data: &[String]) -> Option<usize> {
    let d = data.len();
    for (r, row) in rows.iter().enumerate() {
        let mut cells: Vec<String> = (s..row.len()).map(|c| cell(row, c)).collect();
        while cells.last().is_some_and(String::is_empty) {
            cells.pop();
        }
        if d > 0 && !cells.is_empty() && cells.len().is_multiple_of(d) && cells.iter().enumerate().all(|(k, x)| *x == data[k % d]) {
            return Some(r);
        }
    }
    None
}

/// 段になった見出しを 1 段に畳む（flatten_header）。
fn flatten_header(rows: &[Vec<String>], layout: &Layout) -> (Option<Vec<String>>, usize, Info) {
    let s = layout.side.len();
    let data = &layout.data;
    let h = layout.head.len();
    let found_row = names_row(rows, s, data);
    let found = found_row.is_some();
    // 見つからなければ RNE の段数どおりに読む
    let r = found_row.unwrap_or_else(|| h.min(rows.len() - 1));
    let depth = r + 1;
    let head_rows = &rows[..r];
    let names_row_cells = &rows[r];
    let width = rows[..depth].iter().map(Vec::len).max().unwrap_or(0);
    let mut names: Vec<String> = Vec::new();
    for c in 0..s.min(width) {
        let cells: Vec<String> = rows[..depth].iter().map(|x| cell(x, c)).collect();
        names.push(cells.iter().rev().find(|x| !x.is_empty()).cloned().unwrap_or_else(|| layout.side[c].clone()));
    }
    // ブロックの境目は項目名の並びで決める（同じ項目名が 2 度目に出たら次のブロック）
    let mut blocks: Vec<Vec<usize>> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut cols: Vec<(String, usize)> = Vec::new();
    for (k, c) in (s..width).enumerate() {
        let mut item = cell(names_row_cells, c);
        if item.is_empty() {
            item = if data.is_empty() { format!("Column{}", c + 1) } else { data[k % data.len()].clone() };
        }
        if blocks.is_empty() || seen.contains(&item) {
            blocks.push(Vec::new());
            seen.clear();
        }
        seen.insert(item.clone());
        if let Some(b) = blocks.last_mut() {
            b.push(c);
        }
        cols.push((item, blocks.len() - 1));
    }
    // ブロックの値。各段とも、そのブロックの列の中で最初に書かれている値を使う
    let mut labels: Vec<String> = Vec::new();
    let mut above: Vec<String> = vec![String::new(); head_rows.len().saturating_sub(1)];
    for cs in &blocks {
        let mut vals: Vec<String> =
            head_rows.iter().map(|hr| cs.iter().map(|&c| cell(hr, c)).find(|v| !v.is_empty()).unwrap_or_default()).collect();
        for i in 0..above.len() {
            if !vals[i].is_empty() {
                above[i] = vals[i].clone();
            }
            vals[i] = above[i].clone();
        }
        labels.push(vals.iter().filter(|x| !x.is_empty()).cloned().collect::<Vec<_>>().join("／"));
    }
    let suffixes = block_suffixes(&labels);
    for (item, b) in &cols {
        names.push(format!("{item}#{}", suffixes[*b]));
    }
    let d = data.len();
    // Python の (width - S) % D == 0（負の数でも、割り切れるかだけを見る）
    let structure_ok = found && d > 0 && (width as i64 - s as i64).rem_euclid(d as i64) == 0;
    (Some(names), depth, Info { kind: "crosstab", side: s, data: d, structure_ok })
}

/// 見出しの名前をそろえる（unique_headers）。空は ColumnN、重なれば 2 つ目から _2・_3 …
pub fn unique_headers(values: &[String]) -> Vec<String> {
    let mut used: HashMap<String, usize> = HashMap::new();
    let mut out = Vec::new();
    for (i, x) in values.iter().enumerate() {
        let cleaned = pyish::strip(&x.replace(['\r', '\n'], "")).to_string();
        let name = if cleaned.is_empty() { format!("Column{}", i + 1) } else { cleaned };
        let n = used.entry(name.clone()).or_insert(0);
        *n += 1;
        out.push(if *n == 1 { name } else { format!("{name}_{n}") });
    }
    out
}

/// 列数の検査を、集計表の形に合わせて行う（columns_consistent）。
fn columns_consistent(info: &Info, actual: usize, expected: Option<i64>) -> bool {
    let Some(e) = expected else { return true };
    if e == actual as i64 {
        return true;
    }
    if info.kind != "crosstab" || !info.structure_ok {
        return false;
    }
    e == (info.side + info.data) as i64
}

fn decode(buf: &[u8], enc: &str) -> Option<String> {
    match enc {
        "utf-8-sig" => std::str::from_utf8(buf.strip_prefix(&[0xEF, 0xBB, 0xBF][..]).unwrap_or(buf)).ok().map(String::from),
        "utf-8" => std::str::from_utf8(buf).ok().map(String::from),
        _ => crate::navi::cp932_decode_strict(buf),
    }
}

/// 読んだ結果（見出しと本体）。
pub struct Extract {
    pub headers: Vec<String>,
    pub body: Vec<Vec<String>>,
}

/// 中間 CSV を読む（read_extract）。`intermediate_encoding` は、何で書いたかが分かっているときに先に試す文字コード。
pub fn read_extract(
    source: &Path,
    shape: &Shape,
    intermediate_encoding: &str,
    reject: bool,
    expected_rows: Option<i64>,
    expected_cols: Option<i64>,
) -> R<Extract> {
    let suffix = crate::paths::py_suffix(&source.to_string_lossy());
    if suffix.to_lowercase() != ".csv" {
        let name = crate::paths::py_name(&source.to_string_lossy());
        return Err(ExportErr::Fail(format!("中間ファイルの形式に対応していません（CSVだけ読みます）: {name}")));
    }
    let buf = std::fs::read(source).map_err(|e| ExportErr::Fail(e.to_string()))?;
    let mut order: Vec<&str> = Vec::new();
    for e in std::iter::once(intermediate_encoding).filter(|x| !x.is_empty()).chain(["cp932", "utf-8-sig", "utf-8"]) {
        if !order.contains(&e) {
            order.push(e);
        }
    }
    // Python は決めた順に試し、読めない文字コードなら次へ。どれでも読めなければ UnicodeError（文は読み進めた位置で変わる）
    // 文字コードの名前が cp932・utf-8-sig・utf-8 以外なら、Rust では読めないので Python へ
    let mut got: Option<String> = None;
    for e in &order {
        if !matches!(*e, "cp932" | "utf-8-sig" | "utf-8") {
            return Err(ExportErr::Unsure);
        }
        if let Some(t) = decode(&buf, e) {
            got = Some(t);
            break;
        }
    }
    let Some(text) = got else { return Err(ExportErr::Unsure) };
    let records = splitdata::csv_records(&text, ',').map_err(|_| ExportErr::Fail("field larger than field limit (131072)".into()))?;
    let la = shape.lookahead();
    let head: Vec<Vec<String>> = records.iter().take(la).cloned().collect();
    let (names, used, info) = shape.resolve(&head);
    let Some(names) = names else {
        return Err(ExportErr::Fail(format!("{suffix}にデータがありません")));
    };
    let headers = unique_headers(&names);
    let n = headers.len();
    let mut body: Vec<Vec<String>> = Vec::new();
    for row in records.into_iter().skip(used) {
        let c = row.len();
        body.push(match c.cmp(&n) {
            std::cmp::Ordering::Equal => row,
            std::cmp::Ordering::Less => row.into_iter().chain(std::iter::repeat_n(String::new(), n - c)).collect(),
            std::cmp::Ordering::Greater => row.into_iter().take(n).collect(),
        });
    }
    if reject && body.is_empty() {
        return Err(ExportErr::Fail("抽出0件のため出力を中止しました".into()));
    }
    let row_match = expected_rows.is_none_or(|e| body.len() as i64 == e);
    let col_match = columns_consistent(&info, headers.len(), expected_cols);
    if !row_match || !col_match {
        let show = |v: Option<i64>| v.map_or("None".to_string(), |x| x.to_string());
        return Err(ExportErr::Fail(format!(
            "中間データ件数検査に失敗 expected={}x{} actual={}x{}",
            show(expected_rows),
            show(expected_cols),
            body.len(),
            headers.len()
        )));
    }
    Ok(Extract { headers, body })
}
