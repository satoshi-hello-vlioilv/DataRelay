//! Excel が書き出したファイルから、Power Query の式を取り出す（旧 lib/navi_mimport.py）。
//!
//! - .odc（「接続ファイルのエクスポート」）: HTML の中の <odc:PowerQueryMashupData> に、クエリごとの名前と式がある。
//!   出すクエリは接続文字列の Location=…。古い形では、接続文字列の Extended Properties に式の包み（下）が base64 で入る。
//! - .xlsx・.xlsm（ブックそのもの）: customXml の <DataMashup> に、式の包みが base64 で入る。
//!   出すクエリは、シートに読み込んでいるもの（xl/queryTables の接続 → xl/connections.xml の Location）。
//! - 式の包み（MS-QDEFF）: 版 4 バイト・長さ 4 バイト・ZIP（中の Formulas/Section1.m が section の形の式）・…
//!
//! ここはファイルを読むだけ。取り出した式を 1 つのクエリにまとめるのは mqueries。

use super::document::{read_queries, DocErr};
use super::xmlmini::{self, El};
use super::zipmini::Zip;

/// 取り出した式（名前, 式）の並びと、出すクエリの名前（分からなければ空）。
pub type Found = (Vec<(String, String)>, String);

const NS: &str = "{http://schemas.microsoft.com/DataMashup}";
const SHEET_NS: &str = "{http://schemas.openxmlformats.org/spreadsheetml/2006/main}";
/// 取り込む包みの中の 1 つの部品の上限（展開したあと）。ZIP 爆弾でメモリを使い切らないように
const PART_MAX: usize = 64 * 1024 * 1024;
const BAD_ZIP: &str = "ファイルの入れ物（ZIP）を開けません（壊れているか、パスワード付きなど対応していない形です）";
const BAD_MASHUP: &str = "Power Query の式の入れ物を読めません（壊れているか、対応していない形です）";

fn part(z: &Zip, name: &str) -> Result<Vec<u8>, String> {
    if z.size_of(name).is_some_and(|n| n > PART_MAX) {
        return Err(format!("{name} が大きすぎます（展開すると {} MB。{} MB まで）", z.size_of(name).unwrap_or(0) >> 20, PART_MAX >> 20));
    }
    z.read(name).ok().flatten().ok_or_else(|| BAD_ZIP.to_string())
}

/// XML の部品を木にする。Excel は customXml を UTF-16 で書くので、BOM で見分けて字にし、文字の種類の宣言は外してから読む。
fn xml(raw: &[u8]) -> Option<El> {
    let text = encoding_rs::Encoding::for_bom(raw).map_or(encoding_rs::UTF_8, |(e, _)| e).decode(raw).0;
    let body = match text.trim_start().strip_prefix("<?xml") {
        Some(rest) => &rest[rest.find("?>")? + 2..],
        None => &text,
    };
    xmlmini::parse(body.trim_start().as_bytes()).ok()
}

fn b64(text: &str) -> Result<Vec<u8>, String> {
    let solid: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    super::binary::b64decode(&solid).map_err(|_| BAD_MASHUP.to_string())
}

/// 式の包み（MS-QDEFF）か ZIP そのものから、Section1.m の式を読む。
fn from_package(raw: &[u8]) -> Result<Vec<(String, String)>, String> {
    let body = if !raw.starts_with(b"PK\x03\x04") && raw.len() > 8 {
        let n = u32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]]) as usize;
        &raw[8..raw.len().min(8usize.saturating_add(n))]
    } else {
        raw
    };
    let z = Zip::open(body).map_err(|_| BAD_MASHUP.to_string())?;
    let name = z.names().into_iter().find(|n| n.to_lowercase().ends_with("formulas/section1.m"));
    let name = name.ok_or("Power Query の式（Formulas/Section1.m）が入っていません")?;
    let raw = part(&z, name)?;
    let text = String::from_utf8_lossy(&raw);
    let found = read_queries(&text, "クエリ1").map_err(|e| match e {
        DocErr::Syntax(m) => m,
        DocErr::Unsupported => crate::queryrun::NOT_HERE.to_string(),
    })?;
    Ok(found.into_iter().map(|q| (q.name, q.text)).collect())
}

/// 接続文字列の Location=…（名前に ; や空白があると "…" で囲まれ、中の " は 2 つ重ねる）。
fn location(conn: &str) -> String {
    let Some((_, rest)) = conn.split_once("Location=") else { return String::new() };
    let Some(quoted) = rest.strip_prefix('"') else {
        return rest.split(';').next().unwrap_or("").trim().to_string();
    };
    let (mut out, mut it) = (String::new(), quoted.chars().peekable());
    while let Some(c) = it.next() {
        if c != '"' {
            out.push(c);
        } else if it.next_if_eq(&'"').is_some() {
            out.push('"');
        } else {
            break;
        }
    }
    out
}

/// html.unescape のうち、Office が書く形（名前の付いた 6 つと、番号）。知らない物はそのまま残す。
fn unescape(text: &str) -> String {
    let (mut out, mut rest) = (String::with_capacity(text.len()), text);
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let end = rest.char_indices().take(12).find(|(_, c)| *c == ';').map(|(i, _)| i);
        let one = end.and_then(|end| {
            let body = &rest[1..end];
            let ch = match body {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "nbsp" => Some('\u{a0}'),
                _ => body.strip_prefix('#').and_then(|n| {
                    let hex = n.strip_prefix(['x', 'X']).map(|h| u32::from_str_radix(h, 16));
                    char::from_u32(hex.unwrap_or_else(|| n.parse()).ok()?)
                }),
            };
            ch.map(|c| (c, end + 1))
        });
        let (c, used) = one.unwrap_or(('&', 1));
        out.push(c);
        rest = &rest[used..];
    }
    out.push_str(rest);
    out
}

/// `open` と `close` に挟まれた最初の中身。
fn between<'a>(text: &'a str, open: &str, close: &str) -> Option<&'a str> {
    let rest = &text[text.find(open)? + open.len()..];
    Some(&rest[..rest.find(close)?])
}

/// .odc の字（書いてある文字の種類 → UTF-8 → CP932 の順に、崩れずに読める物）。
fn odc_text(blob: &[u8]) -> String {
    let head = String::from_utf8_lossy(&blob[..blob.len().min(2000)]).into_owned();
    let named =
        head.split_once("charset=").map(|(_, r)| r.split(|c: char| !(c.is_ascii_alphanumeric() || "_-".contains(c))).next().unwrap_or(""));
    let named = named.and_then(|n| encoding_rs::Encoding::for_label(n.as_bytes()));
    for e in named.into_iter().chain([encoding_rs::UTF_8, encoding_rs::SHIFT_JIS]) {
        let (text, _, broken) = e.decode(blob);
        if !broken {
            return text.into_owned();
        }
    }
    String::from_utf8_lossy(blob).into_owned()
}

/// .odc → 式と、出すクエリ。
pub fn from_odc(blob: &[u8]) -> Result<Found, String> {
    let text = odc_text(blob);
    let conn = between(&text, "<odc:ConnectionString>", "</odc:ConnectionString>").unwrap_or(&text);
    let conn = unescape(conn);
    // 接続文字列の印が無いファイルでは、続きの印（</…）の手前までを読む
    let main = location(&conn).split("</").next().unwrap_or("").trim().to_string();
    if let Some(m) = between(&text, "<odc:PowerQueryMashupData>", "</odc:PowerQueryMashupData>") {
        let root = xml(unescape(m).as_bytes()).ok_or(BAD_MASHUP)?;
        let mut all = Vec::new();
        root.descendants(&mut all);
        let mut out: Vec<(String, String)> = Vec::new();
        for q in all.into_iter().filter(|e| e.name == format!("{NS}Query")) {
            let Some(f) = q.child(&format!("{NS}Formula")).filter(|f| !f.text.trim().is_empty()) else { continue };
            let name = q.get("Name").filter(|n| !n.is_empty()).map(str::to_string);
            out.push((name.unwrap_or_else(|| format!("クエリ{}", out.len() + 1)), f.text.clone()));
        }
        return if out.is_empty() { Err("Power Query の式が入っていません".into()) } else { Ok((out, main)) };
    }
    let pkg = between(&conn, "Extended Properties=\"", "\"").filter(|p| p.len() >= 40);
    match pkg {
        Some(p) => Ok((from_package(&b64(p)?)?, main)),
        None => Err("Power Query の式が入っていません（Power Query の接続ではない .odc です）".into()),
    }
}

/// ブックのシートに読み込んでいるクエリの名前（xl/queryTables の接続 → xl/connections.xml の Location）。
/// 補助のクエリ（サンプル ファイル など）は「接続のみ」なので、ここに入るのは出すクエリだけ。
fn loaded(z: &Zip) -> Vec<String> {
    let read = |name: &str| part(z, name).ok().and_then(|raw| xml(&raw));
    let Some(root) = read("xl/connections.xml") else { return Vec::new() };
    let mut all = Vec::new();
    root.descendants(&mut all);
    let conns: Vec<(&str, String)> = all
        .into_iter()
        .filter(|c| c.name == format!("{SHEET_NS}connection"))
        .map(|c| (c.get("id").unwrap_or(""), location(c.child(&format!("{SHEET_NS}dbPr")).and_then(|d| d.get("connection")).unwrap_or(""))))
        .collect();
    let mut tables = z.names();
    tables.retain(|n| n.to_lowercase().starts_with("xl/querytables/") && n.to_lowercase().ends_with(".xml"));
    tables.sort_unstable();
    tables
        .into_iter()
        .filter_map(read)
        .filter_map(|t| conns.iter().find(|(id, _)| Some(*id) == t.get("connectionId")).map(|(_, n)| n.clone()))
        .filter(|n| !n.is_empty())
        .collect()
}

/// Excel のブック（.xlsx・.xlsm）→ 式と、出すクエリ（シートに読み込んでいるもの。無ければ空）。
pub fn from_workbook(blob: &[u8]) -> Result<Found, String> {
    let z = Zip::open(blob).map_err(|_| BAD_ZIP.to_string())?;
    for n in z.names() {
        let low = n.to_lowercase();
        if !(low.starts_with("customxml/item") && low.ends_with(".xml")) {
            continue;
        }
        let Some(root) = xml(&part(&z, n)?) else { continue };
        if root.name == format!("{NS}DataMashup") && !root.text.trim().is_empty() {
            let pairs = from_package(&b64(&root.text)?)?;
            let main = loaded(&z).into_iter().find(|x| pairs.iter().any(|(p, _)| p == x)).unwrap_or_default();
            return Ok((pairs, main));
        }
    }
    Err("このブックには Power Query のクエリが入っていません".into())
}

/// 「// 名前」で区切った 1 つの式（詳細エディターの中身と同じ書き方。出すクエリを先頭に）。
pub fn blocks(found: &Found) -> String {
    let (pairs, main) = found;
    let first = pairs.iter().filter(|(n, _)| n == main);
    let rest = pairs.iter().filter(|(n, _)| n != main);
    let all: Vec<String> = first.chain(rest).map(|(n, t)| format!("// {n}\n{}", crate::pyish::strip(t))).collect();
    all.join("\n\n") + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_in_connection_strings() {
        assert_eq!(location("Provider=x;Location=集約;Extended Properties=\"\""), "集約");
        assert_eq!(location("Location=\"計画 \"\"A\"\"; 集約\";x=1"), "計画 \"A\"; 集約");
        assert_eq!(location("Provider=x"), "");
    }

    #[test]
    fn office_escapes() {
        assert_eq!(unescape("&lt;a b=&quot;1&quot;&gt; &amp;amp; &#12354;&#x3044; & &unknown; &"), "<a b=\"1\"> &amp; あい & &unknown; &");
    }

    #[test]
    fn utf16_parts_are_read() {
        let mut raw = vec![0xff, 0xfe];
        for u in "<?xml version=\"1.0\" encoding=\"utf-16\"?><a>中身</a>".encode_utf16() {
            raw.extend(u.to_le_bytes());
        }
        assert_eq!(xml(&raw).map(|e| e.text), Some("中身".to_string()));
    }
}
