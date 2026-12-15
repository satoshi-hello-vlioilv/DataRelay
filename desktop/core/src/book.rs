//! マスタを EXCEL で出し入れする（lib/navi_book.py と、lib/navi_web.py の EXCEL の道を Rust へ）。
//!
//! 読む側: 1 行目の見出しの名前で拾い、画面の言葉でも中の言葉でも受ける（`from_label`）。
//! 読めた物は JSON の取り込みと同じ門（normalize → validate → 同じ名前は置き換え）を通る。
//! Python と同じ答えにできると言えない形（小数や日付のセル・読めない EXCEL など）は、Pass で Python へ回す。

use crate::config::Pass;
use crate::http::{Ask, Reply};
use crate::masters::{self, Import, COLUMN_TYPES, DELIMITERS, ENCODINGS, MODES, QUOTES, TRIMS, UNITS};
use crate::routes::Core;
use crate::{config, pyish};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::rc::Rc;

type R<T> = Result<T, Pass>;
type Row = HashMap<String, String>;

pub(crate) const LAYOUT_SHEET: &str = "読取マスタ";
pub(crate) const LAYOUT_COLS_SHEET: &str = "列";
pub(crate) const RECIPE_SHEET: &str = "結合マスタ";
pub(crate) const RECIPE_SRC_SHEET: &str = "ファイル";
pub(crate) const RECIPE_JOIN_SHEET: &str = "つなぎ目";
pub(crate) const RECIPE_COL_SHEET: &str = "出す列";

/// navi_join.JOIN_TYPE_LABEL（画面に並べる 3 つのほかに、昔の「右を全部残す」を持つ）。
pub(crate) const JOIN_LABELS: [(&str, &str); 4] =
    [("inner", "両方にあるものだけ"), ("left", "左を全部残す"), ("right", "右を全部残す"), ("full", "どちらも全部残す")];

// ==== 読む =================================================================

/// navi_web._from_label。空は既定、鍵・言葉・前方一致の順で探し、どれにも当たらなければ fallback（無ければ既定）。
fn from_label(table: &[(&str, &str)], default: &str, value: &str, fallback: Option<fn(&str) -> String>) -> String {
    let t = pyish::strip(value);
    if t.is_empty() {
        return default.to_string();
    }
    if table.iter().any(|(k, _)| *k == t) {
        return t.to_string();
    }
    if let Some((k, _)) = table.iter().find(|(_, v)| *v == t) {
        return k.to_string();
    }
    for (k, v) in table {
        if t.starts_with(v) || v.starts_with(t) {
            return k.to_string();
        }
    }
    fallback.map_or_else(|| default.to_string(), |f| f(t))
}

/// navi_output.normalize_column_type。
fn column_type(value: &str) -> String {
    let v = pyish::strip(value).to_lowercase();
    let v = match v.as_str() {
        "str" | "string" | "char" => "text",
        "int" => "integer",
        "number" | "float" | "decimal" | "double" | "num" => "numeric",
        "time" | "timestamp" => "datetime",
        other => other,
    };
    if COLUMN_TYPES.iter().any(|(k, _, _)| *k == v) { v } else { "text" }.to_string()
}

fn label_pairs() -> Vec<(&'static str, &'static str)> {
    COLUMN_TYPES.iter().map(|(k, l, _)| (*k, *l)).collect()
}

/// `_txt`（前後の空白を取る。無いものは空）。
fn txt(row: &Row, label: &str) -> String {
    row.get(label).map(|v| pyish::strip(v).to_string()).unwrap_or_default()
}

/// `_num`: `int(float(str(v).strip()))`。読めなければ既定。Python の float() の細かい書き方（桁区切りの _・指数・全角の数字）は決まらないので回す。
fn num(row: &Row, label: &str, default: i64) -> R<i64> {
    let Some(v) = row.get(label) else { return Ok(default) };
    let t = pyish::strip(v);
    if !t.is_ascii() {
        return Err(Pass);
    }
    let body = t.strip_prefix(['+', '-']).unwrap_or(t);
    if matches!(body.to_ascii_lowercase().as_str(), "inf" | "infinity" | "nan") {
        return Ok(default);
    }
    if t.contains(['_', 'e', 'E']) {
        return Err(Pass);
    }
    let (whole, frac) = body.split_once('.').unwrap_or((body, ""));
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    if body.is_empty() || !digits(whole) || !digits(frac) || (whole.is_empty() && frac.is_empty()) {
        return Ok(default);
    }
    if whole.trim_start_matches('0').len() > 15 {
        return Err(Pass);
    }
    let n: i64 = if whole.is_empty() { 0 } else { whole.parse().map_err(|_| Pass)? };
    Ok(if t.starts_with('-') { -n } else { n })
}

/// `_unb`（はい・true・1 …）。
fn yes(v: &str) -> bool {
    matches!(pyish::strip(v).to_lowercase().as_str(), "はい" | "true" | "1" | "yes" | "y" | "on" | "o" | "✓")
}

/// `_unb(_pick(row, label, default))`: 欄が無いときは default の言葉。
fn flag(row: &Row, label: &str, default: &str) -> bool {
    yes(row.get(label).map(String::as_str).unwrap_or(default))
}

/// 名前ごとに束ねる（現れた順）。
fn group(rows: &[Row], key: &str) -> Vec<(String, Vec<Row>)> {
    let mut out: Vec<(String, Vec<Row>)> = Vec::new();
    for r in rows {
        let name = txt(r, key);
        if name.is_empty() {
            continue;
        }
        match out.iter_mut().find(|(n, _)| *n == name) {
            Some((_, v)) => v.push(r.clone()),
            None => out.push((name, vec![r.clone()])),
        }
    }
    out
}

/// layouts_from_xlsx（読めた物と、読めなかった理由）。
pub(crate) fn layouts_from_rows(heads: &[Row], cols: &[Row]) -> R<(Vec<Value>, Vec<String>)> {
    if heads.is_empty() {
        return Ok((
            vec![],
            vec![format!("「{LAYOUT_SHEET}」シートが見つからないか、中身がありません（書き出したEXCELと同じ形にしてください）")],
        ));
    }
    let mut bad = Vec::new();
    let by = group(cols, "マスタ名");
    let types = label_pairs();
    let mut out = Vec::new();
    for h in heads {
        let name = txt(h, "マスタ名");
        if name.is_empty() {
            continue;
        }
        let mine: Vec<&Row> = by.iter().find(|(n, _)| *n == name).map(|(_, v)| v.iter().collect()).unwrap_or_default();
        // 「順」があればその順、無ければ書いてある順（同じ値は元の順）
        let mut keyed = Vec::new();
        for c in mine {
            keyed.push((num(c, "順", 1_000_000)?, c));
        }
        keyed.sort_by_key(|(k, _)| *k);
        if keyed.is_empty() {
            bad.push(format!("「{name}」に列が1つもありません（「{LAYOUT_COLS_SHEET}」シートを確認してください）"));
        }
        let mut columns: Vec<Value> = Vec::new();
        for (_, c) in keyed {
            let cn = txt(c, "列名");
            if cn.is_empty() {
                continue;
            }
            let field = num(c, "項目番号", columns.len() as i64 + 1)?;
            columns.push(json!({
                "name": cn, "start": num(c, "開始位置", 1)?, "length": num(c, "長さ", 1)?, "field": field,
                "type": from_label(&types, "text", &txt(c, "型"), Some(column_type)),
                "scale": num(c, "小数桁", 0)?, "format": txt(c, "書式"), "note": txt(c, "メモ"),
            }));
        }
        out.push(json!({
            "name": name, "description": txt(h, "用途メモ"),
            "encoding": from_label(&ENCODINGS, "cp932", &txt(h, "文字コード"), None),
            "unit": from_label(&UNITS, "byte", &txt(h, "単位"), None),
            "trim": from_label(&TRIMS, "both", &txt(h, "空白の扱い"), None),
            "skip_head": num(h, "先頭を読み飛ばす", 0)?, "skip_tail": num(h, "末尾を読み飛ばす", 0)?,
            "skip_blank": flag(h, "空行を飛ばす", "はい"), "header_row": flag(h, "1行目は見出し", ""),
            "table": txt(h, "テーブル名"),
            // 読み方の列が無い EXCEL はこれまでどおり固定長（from_label の既定が fixed）
            "mode": from_label(&MODES, "fixed", &txt(h, "読み方"), None),
            "delimiter": from_label(&DELIMITERS, "comma", &txt(h, "区切り"), None),
            // 区切りの文字は前後の空白も意味を持つので、削らずに受ける
            "delimiter_text": h.get("区切りの文字").cloned().unwrap_or_default(),
            "quote": from_label(&QUOTES, "double", &txt(h, "囲み文字"), None),
            "collapse": flag(h, "続いた区切りは1つ", ""),
            "columns": columns,
        }));
    }
    if out.is_empty() {
        bad.push("取り込める読取マスタが1件もありませんでした".to_string());
    }
    Ok((out, bad))
}

/// recipes_from_xlsx。`layout_ids` は読取マスタの名前 → id（名前が重なれば、あとの物）。
pub(crate) fn recipes_from_rows([heads, srcs, joins, cols]: [&[Row]; 4], layout_ids: &[(String, String)]) -> R<(Vec<Value>, Vec<String>)> {
    if heads.is_empty() {
        return Ok((
            vec![],
            vec![format!("「{RECIPE_SHEET}」シートが見つからないか、中身がありません（書き出したEXCELと同じ形にしてください）")],
        ));
    }
    let mut bad = Vec::new();
    let key = "結合マスタ名";
    let (gs, gj, gc) = (group(srcs, key), group(joins, key), group(cols, key));
    let find = |g: &[(String, Vec<Row>)], n: &str| g.iter().find(|(k, _)| k == n).map(|(_, v)| v.clone()).unwrap_or_default();
    let mut out = Vec::new();
    for h in heads {
        let name = txt(h, key);
        if name.is_empty() {
            continue;
        }
        let mut sources = Vec::new();
        for s in find(&gs, &name) {
            let path = txt(&s, "場所");
            if path.is_empty() {
                continue;
            }
            let layout = txt(&s, "読取マスタ");
            let id = layout_ids.iter().rev().find(|(n, _)| *n == layout).map(|(_, id)| id.clone()).unwrap_or_default();
            sources.push(json!({
                "alias": txt(&s, "記号"), "name": txt(&s, "表示名"), "path": path,
                "format": txt(&s, "形式").to_lowercase(), "table": txt(&s, "テーブル"), "sheet": txt(&s, "シート"),
                "layout_id": id,
            }));
        }
        // つなぎ目は「何番目か」でまとめる（キーを何組も書けるように）
        let mut byn: Vec<(i64, Value)> = Vec::new();
        for j in find(&gj, &name) {
            let n = num(&j, "つなぎ目", 1)?;
            let at = match byn.iter().position(|(k, _)| *k == n) {
                Some(i) => i,
                None => {
                    byn.push((n, json!({"type": from_label(&JOIN_LABELS, "inner", &txt(&j, "繋ぎ方"), None), "keys": []})));
                    byn.len() - 1
                }
            };
            let (left, right) = (txt(&j, "左の列"), txt(&j, "右の列"));
            if !left.is_empty() || !right.is_empty() {
                if let Some(keys) = byn[at].1["keys"].as_array_mut() {
                    keys.push(json!({"left": left, "right": right}));
                }
            }
        }
        byn.sort_by_key(|(k, _)| *k);
        let joins_out: Vec<Value> = byn.into_iter().map(|(_, v)| v).collect();
        let columns: Vec<Value> = find(&gc, &name)
            .iter()
            .filter(|c| !txt(c, "列名").is_empty())
            .map(|c| json!({"source": txt(c, "元"), "name": txt(c, "列名"), "as": txt(c, "別名")}))
            .collect();
        if sources.len() < 2 {
            bad.push(format!("「{name}」のファイルが{}件です（「{RECIPE_SRC_SHEET}」シートに2件以上必要です）", sources.len()));
            continue;
        }
        out.push(json!({"name": name, "description": txt(h, "用途メモ"), "sources": sources, "joins": joins_out, "columns": columns}));
    }
    if out.is_empty() && bad.is_empty() {
        bad.push("取り込める結合マスタが1件もありませんでした".to_string());
    }
    Ok((out, bad))
}

/// 取り込みの門（JSON と同じ検査）。はねた物の理由は EXCEL 側の言い方（「名前」: 中身）で bad に足す。
fn gate(items: Vec<Value>, bad: &mut Vec<String>, how: &Import) -> R<Vec<Value>> {
    let mut out = Vec::new();
    for x in items {
        let mut l = (how.normalize)(x.as_object().ok_or(Pass)?)?;
        l["id"] = json!("");
        let problems = (how.validate)(&l)?;
        if !problems.is_empty() {
            let name = crate::masters::s(&l["name"]);
            bad.push(format!("「{}」: {}", if name.is_empty() { "名前なし" } else { name }, problems.join("／")));
            continue;
        }
        out.push(l);
    }
    Ok(out)
}

/// EXCEL の持ち込み（読取マスタ）。→ (読めた物, 読めなかった理由)
pub(crate) fn import_layouts(blob: &[u8], how: &Import) -> R<(Vec<Value>, Vec<String>)> {
    let sheets = crate::mlang::text_sheet_rows(Rc::new(blob.to_vec()), &[LAYOUT_SHEET, LAYOUT_COLS_SHEET]).ok_or(Pass)?;
    let (layouts, mut bad) = layouts_from_rows(&sheets[0], &sheets[1])?;
    let checked = gate(layouts, &mut bad, how)?;
    Ok((checked, bad))
}

/// EXCEL の持ち込み（結合マスタ）。読取マスタの名前から id を引く。
pub(crate) fn import_recipes(blob: &[u8], layout_ids: &[(String, String)], how: &Import) -> R<(Vec<Value>, Vec<String>)> {
    let sheets =
        crate::mlang::text_sheet_rows(Rc::new(blob.to_vec()), &[RECIPE_SHEET, RECIPE_SRC_SHEET, RECIPE_JOIN_SHEET, RECIPE_COL_SHEET])
            .ok_or(Pass)?;
    let (recipes, mut bad) = recipes_from_rows([&sheets[0], &sheets[1], &sheets[2], &sheets[3]], layout_ids)?;
    let checked = gate(recipes, &mut bad, how)?;
    Ok((checked, bad))
}

// ==== 書く =================================================================

/// 1 つのセル。空（''・None）は書かない（読み戻すと None。openpyxl の空のセルと同じ読み戻し）。
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum V {
    Empty,
    Text(String),
    Int(i64),
}

/// 1 枚のシート。`header` を見出しの体裁（太字・色・塗り・見出しの固定・絞り込み）にする物と、体裁の無い物（「このファイルについて」）。
pub(crate) struct Sheet {
    pub(crate) title: &'static str,
    pub(crate) headers: Vec<&'static str>,
    pub(crate) rows: Vec<Vec<V>>,
    pub(crate) widths: Vec<u32>,
    /// 見出しの体裁（太字・塗り・固定・絞り込み）をつけるか
    pub(crate) table: bool,
    /// 太字にするセル（行番号, 列番号。1 から）
    pub(crate) bold: Vec<(usize, usize)>,
}

/// openpyxl が受け付けず（IllegalCharacterError）、読み戻しも決まらない字（制御文字・\r・`_x`・数式に化ける `=` 始まり）は Pass。
fn plain(s: &str) -> R<()> {
    let bad = s.chars().any(|c| {
        (c.is_control() && !matches!(c, '\t' | '\n') && !('\u{7f}'..='\u{9f}').contains(&c))
            || c == '\r'
            || c == '\u{fffe}'
            || c == '\u{ffff}'
    });
    if bad || s.contains("_x") || s.starts_with('=') {
        return Err(Pass);
    }
    Ok(())
}

/// JSON の値 → セル（文字・整数・空だけ。真偽・小数・入れ子は Python の書き方に頼るので Pass）。
pub(crate) fn cell_of(v: Option<&Value>) -> R<V> {
    match v {
        None | Some(Value::Null) => Ok(V::Empty),
        Some(Value::String(s)) if s.is_empty() => Ok(V::Empty),
        Some(Value::String(s)) => {
            plain(s)?;
            Ok(V::Text(s.clone()))
        }
        Some(Value::Number(n)) => n.as_i64().map(V::Int).ok_or(Pass),
        Some(_) => Err(Pass),
    }
}

fn text(s: &str) -> R<V> {
    cell_of(Some(&Value::String(s.to_string())))
}

fn col_letters(mut n: usize) -> String {
    let mut out = String::new();
    while n > 0 {
        out.insert(0, (b'A' + ((n - 1) % 26) as u8) as char);
        n = (n - 1) / 26;
    }
    out
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

const XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#;
const MAIN_NS: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const REL_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// 書式。0 = 既定・1 = 見出し（太字・濃い青緑の字・薄い青緑の塗り・縦は中央）・2 = 太字だけ。
const STYLES: &str = concat!(
    r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">"#,
    r#"<fonts count="3"><font><sz val="11"/><name val="Calibri"/><family val="2"/></font>"#,
    r#"<font><b val="1"/><color rgb="FF1F4E5A"/></font><font><b val="1"/></font></fonts>"#,
    r#"<fills count="3"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill>"#,
    r#"<fill><patternFill patternType="solid"><fgColor rgb="FFEAF3F5"/></patternFill></fill></fills>"#,
    r#"<borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders>"#,
    r#"<cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs>"#,
    r#"<cellXfs count="3"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/>"#,
    r#"<xf numFmtId="0" fontId="1" fillId="2" borderId="0" xfId="0" applyFont="1" applyFill="1" applyAlignment="1"><alignment vertical="center"/></xf>"#,
    r#"<xf numFmtId="0" fontId="2" fillId="0" borderId="0" xfId="0" applyFont="1"/></cellXfs>"#,
    r#"<cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles></styleSheet>"#
);

fn sheet_xml(sh: &Sheet) -> String {
    let width = sh.headers.len().max(sh.rows.iter().map(Vec::len).max().unwrap_or(0));
    let last_row = sh.rows.len() + usize::from(sh.table);
    let dim = format!("A1:{}{}", col_letters(width.max(1)), last_row.max(1));
    let mut x = format!(r#"{XML}<worksheet xmlns="{MAIN_NS}"><dimension ref="{dim}"/><sheetViews><sheetView workbookViewId="0">"#);
    if sh.table {
        x.push_str(r#"<pane ySplit="1" topLeftCell="A2" activePane="bottomLeft" state="frozen"/><selection pane="bottomLeft" activeCell="A1" sqref="A1"/>"#);
    } else {
        x.push_str(r#"<selection activeCell="A1" sqref="A1"/>"#);
    }
    x.push_str(r#"</sheetView></sheetViews><sheetFormatPr baseColWidth="8" defaultRowHeight="15"/><cols>"#);
    for (i, w) in sh.widths.iter().enumerate() {
        x.push_str(&format!(r#"<col min="{0}" max="{0}" width="{w}" customWidth="1"/>"#, i + 1));
    }
    x.push_str("</cols><sheetData>");
    let mut all: Vec<Vec<V>> = Vec::new();
    if sh.table {
        all.push(sh.headers.iter().map(|h| V::Text((*h).to_string())).collect());
    }
    all.extend(sh.rows.iter().cloned());
    for (r, row) in all.iter().enumerate() {
        x.push_str(&format!(r#"<row r="{}">"#, r + 1));
        for (c, v) in row.iter().enumerate() {
            let at = format!("{}{}", col_letters(c + 1), r + 1);
            let style = if sh.table && r == 0 {
                r#" s="1""#
            } else if sh.bold.contains(&(r + 1, c + 1)) {
                r#" s="2""#
            } else {
                ""
            };
            match v {
                V::Empty => {}
                V::Int(i) => x.push_str(&format!(r#"<c r="{at}"{style} t="n"><v>{i}</v></c>"#)),
                V::Text(t) => {
                    let keep = if t.starts_with(pyish::is_space) || t.ends_with(pyish::is_space) { r#" xml:space="preserve""# } else { "" };
                    x.push_str(&format!(r#"<c r="{at}"{style} t="inlineStr"><is><t{keep}>{}</t></is></c>"#, esc(t)));
                }
            }
        }
        x.push_str("</row>");
    }
    x.push_str("</sheetData>");
    if sh.table {
        x.push_str(&format!(r#"<autoFilter ref="{dim}"/>"#));
    }
    x.push_str(r#"<pageMargins left="0.75" right="0.75" top="1" bottom="1" header="0.5" footer="0.5"/></worksheet>"#);
    x
}

/// ブック全体（openpyxl の Workbook.save と同じ並びのシート・見出しの体裁）。
pub(crate) fn write_book(sheets: &[Sheet], stamp_iso: &str) -> R<Vec<u8>> {
    use std::io::Write;
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let mut put = |name: &str, data: &str| -> R<()> {
        z.start_file(name, opts).map_err(|_| Pass)?;
        z.write_all(data.as_bytes()).map_err(|_| Pass)
    };
    let mut types = format!(
        r#"{XML}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/><Override PartName="/docProps/core.xml" ContentType="application/vnd.openxmlformats-package.core-properties+xml"/><Override PartName="/docProps/app.xml" ContentType="application/vnd.openxmlformats-officedocument.extended-properties+xml"/>"#
    );
    let mut rels = format!(r#"{XML}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#);
    let mut listed = String::new();
    let mut filters = String::new();
    for (i, sh) in sheets.iter().enumerate() {
        let n = i + 1;
        types.push_str(&format!(r#"<Override PartName="/xl/worksheets/sheet{n}.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>"#));
        rels.push_str(&format!(r#"<Relationship Id="rId{n}" Type="{REL_NS}/worksheet" Target="/xl/worksheets/sheet{n}.xml"/>"#));
        listed.push_str(&format!(r#"<sheet name="{}" sheetId="{n}" r:id="rId{n}"/>"#, esc(sh.title)));
        if sh.table {
            let last = sh.rows.len() + 1;
            let width = sh.headers.len();
            filters.push_str(&format!(
                r#"<definedName name="_xlnm._FilterDatabase" localSheetId="{i}" hidden="1">'{}'!$A$1:${}${last}</definedName>"#,
                esc(sh.title),
                col_letters(width)
            ));
        }
        put(&format!("xl/worksheets/sheet{n}.xml"), &sheet_xml(sh))?;
    }
    rels.push_str(&format!(r#"<Relationship Id="rId{}" Type="{REL_NS}/styles" Target="styles.xml"/></Relationships>"#, sheets.len() + 1));
    types.push_str("</Types>");
    put("[Content_Types].xml", &types)?;
    put(
        "_rels/.rels",
        &format!(
            r#"{XML}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{REL_NS}/officeDocument" Target="xl/workbook.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/><Relationship Id="rId3" Type="{REL_NS}/extended-properties" Target="docProps/app.xml"/></Relationships>"#
        ),
    )?;
    put(
        "xl/workbook.xml",
        &format!(
            r#"{XML}<workbook xmlns="{MAIN_NS}" xmlns:r="{REL_NS}"><bookViews><workbookView activeTab="0"/></bookViews><sheets>{listed}</sheets><definedNames>{filters}</definedNames></workbook>"#
        ),
    )?;
    put("xl/_rels/workbook.xml.rels", &rels)?;
    put("xl/styles.xml", STYLES)?;
    put(
        "docProps/app.xml",
        &format!(r#"{XML}<Properties xmlns="{REL_NS}/extended-properties"><Application>DataRelay</Application></Properties>"#),
    )?;
    put(
        "docProps/core.xml",
        &format!(
            r#"{XML}<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:dcterms="http://purl.org/dc/terms/" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><dc:creator>DataRelay</dc:creator><dcterms:created xsi:type="dcterms:W3CDTF">{stamp_iso}Z</dcterms:created><dcterms:modified xsi:type="dcterms:W3CDTF">{stamp_iso}Z</dcterms:modified></cp:coreProperties>"#
        ),
    )?;
    Ok(z.finish().map_err(|_| Pass)?.into_inner())
}

/// 「このファイルについて」（navi_book._stamp_sheet）。
fn stamp_sheet(kind: &str, count: usize, now: &str) -> R<Sheet> {
    let pair = |a: &str, b: V| -> R<Vec<V>> { Ok(vec![text(a)?, b]) };
    let rows = vec![
        pair("種類", text(kind)?)?,
        pair("書き出した日時", text(now)?)?,
        pair("件数", V::Int(count as i64))?,
        pair("", V::Empty)?,
        pair("使い方", text("値を直してから、取り込みで読み込みます。")?)?,
        pair("", text("見出しの名前で拾うので、列を並べ替えても、右へ列を足しても構いません。")?)?,
        pair("", text("見出しの行そのものは消さないでください。")?)?,
        pair("", text("このシートは読み込みでは見ません。")?)?,
    ];
    Ok(Sheet {
        title: "このファイルについて",
        headers: vec![],
        rows,
        widths: vec![18, 76],
        table: false,
        bold: vec![(1, 1), (2, 1), (3, 1), (5, 1)],
    })
}

fn shown<'a>(table: &[(&'a str, &'a str)], v: Option<&'a Value>) -> Value {
    match v {
        Some(Value::String(k)) => Value::String(table.iter().find(|(key, _)| key == k).map_or(k.as_str(), |(_, l)| l).to_string()),
        Some(other) => other.clone(),
        None => Value::String(String::new()),
    }
}

fn flag_cell(v: Option<&Value>) -> R<V> {
    text(if v.is_some_and(pyish::truthy) { "はい" } else { "いいえ" })
}

/// 読取マスタ → ブック（layouts_to_xlsx。画面の言葉に直した上で）。→ (本体, 列の総数)
pub(crate) fn layouts_book(items: &[Value], now: &str) -> R<(Vec<Sheet>, usize)> {
    use crate::masters::{DELIMITERS as DL, ENCODINGS as EN, MODES as MD, QUOTES as QU, TRIMS as TR, UNITS as UN};
    let types = label_pairs();
    let mut rows = Vec::new();
    let mut crows = Vec::new();
    for x in items {
        let get = |k: &str| x.get(k);
        let labeled = |t: &[(&str, &str)], k: &str| cell_of(Some(&shown(t, get(k))));
        rows.push(vec![
            cell_of(get("name"))?,
            cell_of(get("description"))?,
            labeled(&EN, "encoding")?,
            labeled(&UN, "unit")?,
            labeled(&TR, "trim")?,
            cell_of(get("skip_head"))?,
            cell_of(get("skip_tail"))?,
            flag_cell(get("skip_blank"))?,
            flag_cell(get("header_row"))?,
            cell_of(get("table"))?,
            labeled(&MD, "mode")?,
            labeled(&DL, "delimiter")?,
            cell_of(get("delimiter_text"))?,
            labeled(&QU, "quote")?,
            flag_cell(get("collapse"))?,
        ]);
        // 使わない側の欄は空にする（区切りの開始位置・固定長の項目番号）
        let mode_text = match shown(&MD, get("mode")) {
            Value::String(s) => s,
            _ => String::new(),
        };
        let delimited = mode_text == "delimited" || mode_text.starts_with("区切り");
        let unused: &[&str] = if delimited { &["start", "length"] } else { &["field"] };
        let cols = match get("columns") {
            Some(Value::Array(a)) => a.as_slice(),
            None | Some(Value::Null) => &[],
            Some(_) => return Err(Pass),
        };
        for (i, c) in cols.iter().enumerate() {
            let pick = |k: &str| -> R<V> {
                if unused.contains(&k) {
                    Ok(V::Empty)
                } else {
                    cell_of(c.get(k))
                }
            };
            crows.push(vec![
                cell_of(get("name"))?,
                V::Int(i as i64 + 1),
                pick("name")?,
                pick("start")?,
                pick("length")?,
                pick("field")?,
                cell_of(Some(&shown(&types, c.get("type"))))?,
                pick("scale")?,
                pick("format")?,
                pick("note")?,
            ]);
        }
    }
    let n = crows.len();
    let head = |t: &[&'static str]| t.to_vec();
    Ok((
        vec![
            Sheet {
                title: LAYOUT_SHEET,
                headers: head(&[
                    "マスタ名",
                    "用途メモ",
                    "文字コード",
                    "単位",
                    "空白の扱い",
                    "先頭を読み飛ばす",
                    "末尾を読み飛ばす",
                    "空行を飛ばす",
                    "1行目は見出し",
                    "テーブル名",
                    "読み方",
                    "区切り",
                    "区切りの文字",
                    "囲み文字",
                    "続いた区切りは1つ",
                ]),
                rows,
                widths: vec![26, 34, 12, 8, 12, 15, 15, 12, 13, 16, 20, 14, 12, 18, 16],
                table: true,
                bold: vec![],
            },
            Sheet {
                title: LAYOUT_COLS_SHEET,
                headers: head(&["マスタ名", "順", "列名", "開始位置", "長さ", "項目番号", "型", "小数桁", "書式", "メモ"]),
                rows: crows,
                widths: vec![26, 6, 28, 11, 9, 10, 9, 9, 20, 30],
                table: true,
                bold: vec![],
            },
            stamp_sheet("読取マスタ", items.len(), now)?,
        ],
        n,
    ))
}

/// 結合マスタ → ブック（recipes_to_xlsx）。`layout_names` は読取マスタの id → 名前（名前が重なれば、あとの物）。
pub(crate) fn recipes_book(items: &[Value], layout_names: &[(String, String)], now: &str) -> R<(Vec<Sheet>, usize, usize)> {
    let list = |x: &Value, k: &str| -> R<Vec<Value>> {
        match x.get(k) {
            Some(Value::Array(a)) => Ok(a.clone()),
            None | Some(Value::Null) => Ok(vec![]),
            Some(_) => Err(Pass),
        }
    };
    let (mut heads, mut srows, mut jrows, mut crows) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for x in items {
        heads.push(vec![cell_of(x.get("name"))?, cell_of(x.get("description"))?]);
        for s in list(x, "sources")? {
            let id = s.get("layout_id").and_then(Value::as_str).unwrap_or("");
            let lname = layout_names.iter().rev().find(|(k, _)| k == id).map(|(_, n)| n.as_str()).unwrap_or("");
            srows.push(vec![
                cell_of(x.get("name"))?,
                cell_of(s.get("alias"))?,
                cell_of(s.get("name"))?,
                cell_of(s.get("path"))?,
                cell_of(s.get("format"))?,
                cell_of(s.get("table"))?,
                cell_of(s.get("sheet"))?,
                text(lname)?,
            ]);
        }
        for (i, j) in list(x, "joins")?.iter().enumerate() {
            let keys = match j.get("keys") {
                Some(Value::Array(a)) if !a.is_empty() => a.clone(),
                None | Some(Value::Null) => vec![json!({})],
                Some(Value::Array(_)) => vec![json!({})],
                Some(_) => return Err(Pass),
            };
            let kind = match j.get("type") {
                None => Value::String("inner".into()),
                other => shown(&JOIN_LABELS, other),
            };
            for k in keys {
                jrows.push(vec![
                    cell_of(x.get("name"))?,
                    V::Int(i as i64 + 1),
                    cell_of(Some(&kind))?,
                    cell_of(k.get("left"))?,
                    cell_of(k.get("right"))?,
                ]);
            }
        }
        for c in list(x, "columns")? {
            crows.push(vec![cell_of(x.get("name"))?, cell_of(c.get("source"))?, cell_of(c.get("name"))?, cell_of(c.get("as"))?]);
        }
    }
    let (ns, nj) = (srows.len(), jrows.len());
    let head = |t: &[&'static str]| t.to_vec();
    Ok((
        vec![
            Sheet {
                title: RECIPE_SHEET,
                headers: head(&["結合マスタ名", "用途メモ"]),
                rows: heads,
                widths: vec![30, 44],
                table: true,
                bold: vec![],
            },
            Sheet {
                title: RECIPE_SRC_SHEET,
                headers: head(&["結合マスタ名", "記号", "表示名", "場所", "形式", "テーブル", "シート", "読取マスタ"]),
                rows: srows,
                widths: vec![30, 7, 22, 56, 11, 16, 14, 22],
                table: true,
                bold: vec![],
            },
            Sheet {
                title: RECIPE_JOIN_SHEET,
                headers: head(&["結合マスタ名", "つなぎ目", "繋ぎ方", "左の列", "右の列"]),
                rows: jrows,
                widths: vec![30, 9, 22, 26, 26],
                table: true,
                bold: vec![],
            },
            Sheet {
                title: RECIPE_COL_SHEET,
                headers: head(&["結合マスタ名", "元", "列名", "別名"]),
                rows: crows,
                widths: vec![30, 7, 28, 28],
                table: true,
                bold: vec![],
            },
            stamp_sheet("結合マスタ", items.len(), now)?,
        ],
        ns,
        nj,
    ))
}

/// Content-Disposition（flask の send_file と同じ。ASCII だけの名前と、UTF-8 の名前の両方）。
pub(crate) fn disposition(name: &str) -> String {
    let ascii: String = name.chars().filter(char::is_ascii).collect();
    format!("attachment; filename={ascii}; filename*=UTF-8''{}", crate::masters::url_quote(name))
}

pub(crate) const XLSX_TYPE: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";

// ==== 受け口 ================================================================

fn xlsx_reply(core: &Core, name: &str, sheets: &[Sheet]) -> R<Reply> {
    let now = core.now();
    let body = write_book(sheets, &now.format("%Y-%m-%dT%H:%M:%S").to_string())?;
    let mut r = masters::file_reply(body, XLSX_TYPE, disposition(name));
    r.headers.push(("Cache-Control".into(), "no-store".into()));
    Ok(r)
}

/// GET /api/text-layouts/export?format=xlsx
pub(crate) fn export_layouts(core: &Core, ask: &Ask) -> R<Reply> {
    let cfg = config::read(core)?;
    let items = masters::renormalize(&masters::pick(masters::list(&cfg, "text_layouts"), &masters::wanted(ask)), config::normalize_layout)?;
    let now = core.now();
    let name = format!("読取マスタ_{}.xlsx", now.format("%Y%m%d_%H%M%S"));
    let (sheets, columns) = layouts_book(&items, &now.format("%Y-%m-%d %H:%M:%S").to_string())?;
    let reply = xlsx_reply(core, &name, &sheets)?;
    core.log(&format!("BOOK_EXPORT kind=読取マスタ count={} columns={columns} file={name}", items.len()));
    core.log(&format!("TEXT_LAYOUT_EXPORT format=xlsx count={} file={name}", items.len()));
    Ok(reply)
}

/// GET /api/join-recipes/export?format=xlsx（読取マスタは名前で書く）
pub(crate) fn export_recipes(core: &Core, ask: &Ask) -> R<Reply> {
    let cfg = config::read(core)?;
    let items = masters::renormalize(&masters::pick(masters::list(&cfg, "join_recipes"), &masters::wanted(ask)), config::normalize_recipe)?;
    let names = layout_pairs(&cfg, "id", "name");
    let now = core.now();
    let name = format!("結合マスタ_{}.xlsx", now.format("%Y%m%d_%H%M%S"));
    let (sheets, sources, joins) = recipes_book(&items, &names, &now.format("%Y-%m-%d %H:%M:%S").to_string())?;
    let reply = xlsx_reply(core, &name, &sheets)?;
    core.log(&format!("BOOK_EXPORT kind=結合マスタ count={} ファイル={sources} つなぎ目={joins} file={name}", items.len()));
    core.log(&format!("JOIN_RECIPE_EXPORT format=xlsx count={} file={name}", items.len()));
    Ok(reply)
}

/// 設定の読取マスタの (a, b) の並び（文字でない物は Pass）。
fn layout_pairs(cfg: &serde_json::Map<String, Value>, a: &str, b: &str) -> Vec<(String, String)> {
    masters::list(cfg, "text_layouts").iter().map(|l| (masters::s(&l[a]).to_string(), masters::s(&l[b]).to_string())).collect()
}

/// POST …/import の EXCEL（読取マスタ・結合マスタ）。
pub(crate) fn import_xlsx(core: &Core, blob: &[u8], how: &Import) -> R<Reply> {
    let (items, bad) = if how.table == "text_layouts" {
        import_layouts(blob, how)?
    } else {
        let cfg = config::read(core)?;
        import_recipes(blob, &layout_pairs(&cfg, "name", "id"), how)?
    };
    masters::apply_import(core, items, bad, how)
}
