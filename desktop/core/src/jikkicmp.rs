//! 実機チェックの「出力の中身の突き合わせ」（jikki.rs が使う）。
//!
//! 同じ対象を Python のワーカーと Rust のワーカーで流して出した 2 つの出力フォルダーを、形式ごとに中身で比べる。
//!   - CSV・TXT: 文字コードを読み分けて（UTF-8〈BOM 付き可〉→ CP932）、囲み・改行を解いたセルで比べる。バイト列まで同じかも見る
//!   - SQLite3: 表ごとに、列の名前と型、全行の全セル
//!   - XLSX: シートごとに、全セル（文字か数かも）。共有文字列・インライン文字列のどちらで書いても同じ中身なら同じ
//!   - ACCESS: 窓が ADO で CSV に書き出した物（accdb::dump_csv）を、CSV として比べる
//!
//! 違いは「どのファイルの・何行目の・何列目（列の名前）が、Python は何・Rust は何」の形で、先頭の数か所だけ返す。
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// 違いを数えるのは多くても、ファイルごとにこの数まで（残りは「ほか N か所」と数だけ）。
pub const SHOW: usize = 5;

/// 1 つの表（CSV・TXT は 1 つ、SQLite3 は表ごと、XLSX はシートごと）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    pub name: String,
    /// 列の型などの付け足し（SQLite3 の宣言の型）。無い形式は空
    pub meta: String,
    /// 1 行目が見出し（CSV・TXT・XLSX）。SQLite3 は見出しを先頭に足して同じ形にする
    pub rows: Vec<Vec<String>>,
}

/// 数のセルの目印（XLSX の数と文字を区別するため。表示では外す）。
const NUM: char = '\u{1}';

fn show(cell: &str) -> String {
    cell.strip_prefix(NUM).unwrap_or(cell).to_string()
}

// ---- 文字・CSV -------------------------------------------------------------------------------

/// UTF-8（BOM があれば外す）なら UTF-8、読めなければ CP932 として文字にする。
pub fn decode_text(bytes: &[u8]) -> String {
    let b = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    match std::str::from_utf8(b) {
        Ok(s) => s.to_string(),
        Err(_) => encoding_rs::SHIFT_JIS.decode(b).0.into_owned(),
    }
}

/// 区切り文字つきの文字列を、囲み（"…"・"" で " を表す）と改行を解いたセルの並びにする。
pub fn parse_delimited(text: &str, delim: char) -> Vec<Vec<String>> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut cell = String::new();
    let (mut quoted, mut any) = (false, false);
    let mut it = text.chars().peekable();
    while let Some(c) = it.next() {
        any = true;
        if quoted {
            if c == '"' {
                if it.peek() == Some(&'"') {
                    cell.push('"');
                    it.next();
                } else {
                    quoted = false;
                }
            } else {
                cell.push(c);
            }
            continue;
        }
        match c {
            '"' if cell.is_empty() => quoted = true,
            c if c == delim => row.push(std::mem::take(&mut cell)),
            '\r' => {
                if it.peek() == Some(&'\n') {
                    it.next();
                }
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
                any = false;
            }
            '\n' => {
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
                any = false;
            }
            c => cell.push(c),
        }
    }
    if any {
        row.push(cell);
        rows.push(row);
    }
    rows
}

fn delimiter_of(path: &Path, text: &str) -> char {
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if ext == "csv" {
        return ',';
    }
    // TXT: 1 行目に多いほうを区切りとみなす（タブ・カンマ）
    let first = text.lines().next().unwrap_or("");
    if first.matches('\t').count() >= first.matches(',').count() {
        '\t'
    } else {
        ','
    }
}

fn read_text_table(path: &Path) -> Result<Vec<Table>, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let text = decode_text(&bytes);
    let d = delimiter_of(path, &text);
    Ok(vec![Table { name: String::new(), meta: String::new(), rows: parse_delimited(&text, d) }])
}

// ---- SQLite3 ---------------------------------------------------------------------------------

fn read_sqlite(path: &Path) -> Result<Vec<Table>, String> {
    use rusqlite::{types::ValueRef, Connection, OpenFlags};
    let c =
        Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX).map_err(|e| e.to_string())?;
    let names: Vec<String> = {
        let mut s = c
            .prepare("SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name")
            .map_err(|e| e.to_string())?;
        let v = s
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        v
    };
    let mut out = Vec::new();
    for name in names {
        let q = name.replace('"', "\"\"");
        let mut info = c.prepare(&format!("PRAGMA table_info(\"{q}\")")).map_err(|e| e.to_string())?;
        let cols: Vec<(String, String)> = info
            .query_map([], |r| Ok((r.get::<_, String>(1)?, r.get::<_, String>(2)?)))
            .map_err(|e| e.to_string())?
            .collect::<Result<_, _>>()
            .map_err(|e| e.to_string())?;
        let meta = cols.iter().map(|(n, t)| format!("{n}:{t}")).collect::<Vec<_>>().join(", ");
        let mut rows = vec![cols.iter().map(|(n, _)| n.clone()).collect::<Vec<_>>()];
        let mut s = c.prepare(&format!("SELECT * FROM \"{q}\" ORDER BY rowid")).map_err(|e| e.to_string())?;
        let n = cols.len();
        let mut q = s.query([]).map_err(|e| e.to_string())?;
        while let Some(r) = q.next().map_err(|e| e.to_string())? {
            let mut row = Vec::with_capacity(n);
            for i in 0..n {
                row.push(match r.get_ref(i).map_err(|e| e.to_string())? {
                    ValueRef::Null => "<NULL>".to_string(),
                    ValueRef::Integer(v) => format!("{NUM}{v}"),
                    ValueRef::Real(v) => format!("{NUM}{v}"),
                    ValueRef::Text(t) => String::from_utf8_lossy(t).into_owned(),
                    ValueRef::Blob(b) => format!("<BLOB {} バイト>", b.len()),
                });
            }
            rows.push(row);
        }
        // 書き出した時刻は、流した時刻が違えば必ず違う。違いに数えない
        if name == "_更新情報" {
            for r in rows.iter_mut().filter(|r| r.first().is_some_and(|k| k == "作成日時")) {
                if let Some(v) = r.get_mut(1) {
                    *v = "<日時は比べない>".into();
                }
            }
        }
        out.push(Table { name, meta, rows });
    }
    Ok(out)
}

// ---- XLSX ------------------------------------------------------------------------------------

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let Some(j) = tail.find(';') else {
            out.push_str(tail);
            return out;
        };
        let ent = &tail[1..j];
        let ch = match ent {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            e if e.starts_with("#x") => u32::from_str_radix(&e[2..], 16).ok().and_then(char::from_u32),
            e if e.starts_with('#') => e[1..].parse::<u32>().ok().and_then(char::from_u32),
            _ => None,
        };
        match ch {
            Some(c) => out.push(c),
            None => out.push_str(&tail[..=j]),
        }
        rest = &tail[j + 1..];
    }
    out.push_str(rest);
    out
}

/// `<name ...>…</name>` の並びを順に取り出す（入れ子の無い要素だけ。自己閉じは中身 None）。→ (開きタグの属性部分, 中身)
fn elements<'a>(xml: &'a str, name: &str) -> Vec<(&'a str, Option<&'a str>)> {
    let (open, close) = (format!("<{name}"), format!("</{name}>"));
    let mut out = Vec::new();
    let mut pos = 0;
    while let Some(i) = xml[pos..].find(&open) {
        let start = pos + i + open.len();
        // 名前の続き（<c と <col を取り違えない）
        match xml[start..].chars().next() {
            Some(c) if c == ' ' || c == '>' || c == '/' || c == '\t' || c == '\n' || c == '\r' => {}
            _ => {
                pos = start;
                continue;
            }
        }
        let Some(gt) = xml[start..].find('>') else { break };
        let tag_end = start + gt;
        let attrs = &xml[start..tag_end];
        if let Some(a) = attrs.strip_suffix('/') {
            out.push((a, None));
            pos = tag_end + 1;
            continue;
        }
        let Some(k) = xml[tag_end + 1..].find(&close) else { break };
        out.push((attrs, Some(&xml[tag_end + 1..tag_end + 1 + k])));
        pos = tag_end + 1 + k + close.len();
    }
    out
}

fn attr(attrs: &str, key: &str) -> Option<String> {
    let pat = format!(" {key}=\"");
    let s = attrs.find(&pat)? + pat.len();
    let e = attrs[s..].find('"')?;
    Some(unescape(&attrs[s..s + e]))
}

/// 要素の中の `<t>…</t>` をつなぐ（書式つきの文字列は <r> に分かれる）。
fn text_of(inner: &str) -> String {
    elements(inner, "t").iter().filter_map(|(_, c)| *c).map(unescape).collect()
}

fn col_index(r: &str) -> usize {
    let mut n = 0usize;
    for c in r.chars().take_while(char::is_ascii_alphabetic) {
        n = n * 26 + (c.to_ascii_uppercase() as usize - 'A' as usize + 1);
    }
    n.saturating_sub(1)
}

fn read_xlsx(path: &Path) -> Result<Vec<Table>, String> {
    use std::io::Read;
    let f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(f).map_err(|e| format!("XLSX を開けません: {e}"))?;
    let mut read = |name: &str| -> Option<String> {
        let mut s = String::new();
        zip.by_name(name).ok()?.read_to_string(&mut s).ok()?;
        Some(s)
    };
    let shared: Vec<String> = read("xl/sharedStrings.xml")
        .map(|x| elements(&x, "si").into_iter().map(|(_, c)| c.map(text_of).unwrap_or_default()).collect())
        .unwrap_or_default();
    let book = read("xl/workbook.xml").ok_or("XLSX に workbook.xml がありません")?;
    let rels = read("xl/_rels/workbook.xml.rels").unwrap_or_default();
    let targets: BTreeMap<String, String> =
        elements(&rels, "Relationship").into_iter().filter_map(|(a, _)| Some((attr(a, "Id")?, attr(a, "Target")?))).collect();
    let mut out = Vec::new();
    for (i, (a, _)) in elements(&book, "sheet").into_iter().enumerate() {
        let name = attr(a, "name").unwrap_or_default();
        let target = attr(a, "r:id")
            .and_then(|id| targets.get(&id).cloned())
            .map(|t| t.trim_start_matches('/').trim_start_matches("xl/").to_string())
            .unwrap_or_else(|| format!("worksheets/sheet{}.xml", i + 1));
        let xml = read(&format!("xl/{target}")).ok_or_else(|| format!("シート「{name}」の中身がありません"))?;
        let mut rows: Vec<Vec<String>> = Vec::new();
        for (ra, inner) in elements(&xml, "row") {
            let r = attr(ra, "r").and_then(|v| v.parse::<usize>().ok()).unwrap_or(rows.len() + 1);
            while rows.len() < r {
                rows.push(Vec::new());
            }
            let mut row: Vec<String> = Vec::new();
            for (ca, cin) in elements(inner.unwrap_or(""), "c") {
                let at = attr(ca, "r").map_or(row.len(), |v| col_index(&v));
                let kind = attr(ca, "t").unwrap_or_default();
                let cin = cin.unwrap_or("");
                let v = elements(cin, "v").first().and_then(|(_, c)| *c).map(unescape);
                let cell = match kind.as_str() {
                    "s" => v.and_then(|i| i.parse::<usize>().ok()).and_then(|i| shared.get(i).cloned()).unwrap_or_default(),
                    "inlineStr" => text_of(cin),
                    "str" | "e" => v.unwrap_or_default(),
                    "b" => v.unwrap_or_default(),
                    _ => match v {
                        // 数は書き方（1・1.0・1E0）をそろえて比べる
                        Some(x) => format!("{NUM}{}", x.parse::<f64>().map_or(x.clone(), |f| format!("{f}"))),
                        None => String::new(),
                    },
                };
                while row.len() < at {
                    row.push(String::new());
                }
                row.push(cell);
            }
            rows[r - 1] = row;
        }
        out.push(Table { name, meta: String::new(), rows });
    }
    Ok(out)
}

// ---- ファイルの読み分け・比べ ----------------------------------------------------------------

/// ファイルの中身を表の並びにする。読めなければ理由。形式は拡張子で決める（accdb は窓が先に CSV にしたもの `.accdb.csv` を渡す）。
pub fn read_tables(path: &Path) -> Result<Vec<Table>, String> {
    let name = path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "csv" | "txt" => read_text_table(path),
        "sqlite3" | "sqlite" | "db" => read_sqlite(path),
        "xlsx" | "xlsm" => read_xlsx(path),
        _ => Err(format!("{name}: 中身を読み分けられない形式です")),
    }
}

fn cell_name(head: Option<&Vec<String>>, c: usize) -> String {
    match head.and_then(|h| h.get(c)).map(|h| show(h)).filter(|h| !h.is_empty()) {
        Some(h) => format!("{}列目（{h}）", c + 1),
        None => format!("{}列目", c + 1),
    }
}

/// 2 つの表を比べ、違いの文を返す（全部。呼ぶ側が先頭だけ出す）。
pub fn diff_tables(py: &[Table], rs: &[Table]) -> Vec<String> {
    let mut out = Vec::new();
    if py.len() != rs.len() || py.iter().zip(rs).any(|(a, b)| a.name != b.name) {
        let names = |t: &[Table]| t.iter().map(|x| format!("「{}」", x.name)).collect::<Vec<_>>().join("");
        out.push(format!("表（シート）の並びが違う: Python {} / Rust {}", names(py), names(rs)));
        return out;
    }
    for (a, b) in py.iter().zip(rs) {
        let tag = if a.name.is_empty() { String::new() } else { format!("表「{}」の", a.name) };
        if a.meta != b.meta {
            out.push(format!("{tag}列の型が違う: Python「{}」 / Rust「{}」", a.meta, b.meta));
        }
        if a.rows.len() != b.rows.len() {
            out.push(format!("{tag}行数が違う: Python {} 行 / Rust {} 行（見出しを含む）", a.rows.len(), b.rows.len()));
        }
        let head = a.rows.first();
        for (r, (x, y)) in a.rows.iter().zip(&b.rows).enumerate() {
            if x.len() != y.len() {
                out.push(format!("{tag}{}行目の列数が違う: Python {} 列 / Rust {} 列", r + 1, x.len(), y.len()));
            }
            for (c, (p, q)) in x.iter().zip(y).enumerate() {
                if p != q {
                    out.push(format!("{tag}{}行目 {}: Python「{}」 / Rust「{}」", r + 1, cell_name(head, c), show(p), show(q)));
                }
            }
        }
    }
    out
}

/// フォルダーの中のファイル（相対の道・大きさの順）。作りかけ・一時の物（.tmp・.incoming・_bulk フォルダー）は数えない。
pub fn list_files(dir: &Path) -> Vec<PathBuf> {
    fn walk(base: &Path, dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().to_lowercase();
            if p.is_dir() {
                if !(name.ends_with("_bulk") || name == "_dump") {
                    walk(base, &p, out);
                }
            } else if !(name.ends_with(".tmp")
                || name.contains(".incoming")
                || name.ends_with("-journal")
                || name.ends_with("-wal")
                || name.ends_with(".ldb")
                || name.ends_with(".laccdb"))
            {
                out.push(p.strip_prefix(base).unwrap_or(&p).to_path_buf());
            }
        }
    }
    let mut v = Vec::new();
    walk(dir, dir, &mut v);
    v.sort();
    v
}

/// ファイル名の数字をそろえた名前（日時が入る名前を、秒のずれで取り違えない）。
fn shape(p: &Path) -> String {
    p.to_string_lossy().chars().map(|c| if c.is_ascii_digit() { '#' } else { c }).collect()
}

/// 比べた結果。
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    /// 違いの文（ファイル名つき。全部）
    pub diffs: Vec<String>,
    /// 中身を読めなかった・形式を読み分けられなかった理由（違いではなく「比べられなかった」）
    pub unreadable: Vec<String>,
    /// 比べたファイルの数と、Python 側の行数×列数（見出しを含む。表示用）
    pub files: usize,
    pub rows: usize,
    pub cols: usize,
}

/// Python 側の出力フォルダーと Rust 側の出力フォルダーを比べる。accdb の `.accdb` は `dump` が CSV にした道を返したときだけ比べる
/// （`dump(accdb のファイル)` → その中身の CSV。読めなければ Err〈理由〉で「比べられなかった」になる）。
pub fn compare_dirs(py: &Path, rs: &Path, dump: &dyn Fn(&Path) -> Result<PathBuf, String>) -> Outcome {
    let mut o = Outcome::default();
    let (fp, fr) = (list_files(py), list_files(rs));
    if fp.is_empty() && fr.is_empty() {
        o.diffs.push("どちらも出力ファイルがありません".into());
        return o;
    }
    let (mut a, mut b): (Vec<&PathBuf>, Vec<&PathBuf>) = (fp.iter().collect(), fr.iter().collect());
    a.sort_by_key(|p| shape(p));
    b.sort_by_key(|p| shape(p));
    let names = |v: &[&PathBuf]| v.iter().map(|p| format!("「{}」", p.display())).collect::<Vec<_>>().join("");
    if a.len() != b.len() || a.iter().zip(&b).any(|(x, y)| shape(x) != shape(y)) {
        o.diffs.push(format!("出したファイルが違う: Python {} / Rust {}", names(&a), names(&b)));
        return o;
    }
    for (x, y) in a.into_iter().zip(b) {
        let (px, py_) = (py.join(x), rs.join(y));
        let label = x.display().to_string();
        o.files += 1;
        let is_accdb = px.extension().is_some_and(|e| e.to_string_lossy().eq_ignore_ascii_case("accdb"));
        let (px, py_) = if is_accdb {
            match (dump(&px), dump(&py_)) {
                (Ok(p), Ok(q)) => (p, q),
                (Err(e), _) | (_, Err(e)) => {
                    o.unreadable.push(format!("{label}: ACCESS の中身を読み出せませんでした（{e}）"));
                    continue;
                }
            }
        } else {
            (px, py_)
        };
        let same_bytes = std::fs::read(&px).ok().zip(std::fs::read(&py_).ok()).is_some_and(|(p, q)| p == q);
        let (tp, tr) = match (read_tables(&px), read_tables(&py_)) {
            (Ok(p), Ok(q)) => (p, q),
            (Err(e), _) | (_, Err(e)) => {
                if same_bytes {
                    // 読み分けられない形式でも、バイト列が同じなら同じ
                    continue;
                }
                o.unreadable.push(format!("{label}: {e}"));
                continue;
            }
        };
        o.rows += tp.iter().map(|t| t.rows.len()).sum::<usize>();
        o.cols = o.cols.max(tp.iter().flat_map(|t| t.rows.iter().map(Vec::len)).max().unwrap_or(0));
        let d = diff_tables(&tp, &tr);
        if d.is_empty() {
            // セルは同じ。文字コード・改行・囲み方・BOM の違いは、バイト列で見る（CSV・TXT だけ。XLSX・SQLite3 は毎回バイトが違う）
            let text = matches!(px.extension().map(|e| e.to_string_lossy().to_lowercase()).as_deref(), Some("csv" | "txt"));
            if text && !same_bytes {
                o.diffs
                    .push(format!("{label}: セルの値は同じですが、ファイルのバイト列が違います（文字コード・改行・囲み方・BOM のどれか）"));
            }
        } else {
            let n = d.len();
            for line in d.into_iter().take(SHOW) {
                o.diffs.push(format!("{label}: {line}"));
            }
            if n > SHOW {
                o.diffs.push(format!("{label}: ほか {} か所", n - SHOW));
            }
        }
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("jikkicmp-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn no_dump(_: &Path) -> Result<PathBuf, String> {
        Err("読み出せない".into())
    }

    #[test]
    fn csv_quotes_and_newlines() {
        let r = parse_delimited("a,\"b,\"\"c\"\"\r\nd\",e\r\nf,g,h\n", ',');
        assert_eq!(r, vec![vec!["a", "b,\"c\"\r\nd", "e"], vec!["f", "g", "h"]]);
        assert_eq!(parse_delimited("", ','), Vec::<Vec<String>>::new());
        assert_eq!(parse_delimited("x,\n", ','), vec![vec!["x", ""]]);
    }

    #[test]
    fn decodes_utf8_bom_and_cp932() {
        assert_eq!(decode_text(b"\xEF\xBB\xBFabc"), "abc");
        assert_eq!(decode_text(&[0x93, 0xfa, 0x96, 0x7b]), "日本");
    }

    #[test]
    fn same_dirs_are_same_and_a_cell_change_is_found() {
        let (p, r) = (tmp("a1"), tmp("a2"));
        std::fs::write(p.join("out.csv"), "番号,数量\r\nA,1\r\nB,2\r\n").unwrap();
        std::fs::write(r.join("out.csv"), "番号,数量\r\nA,1\r\nB,2\r\n").unwrap();
        let o = compare_dirs(&p, &r, &no_dump);
        assert!(o.diffs.is_empty() && o.unreadable.is_empty(), "{o:?}");
        assert_eq!((o.files, o.rows, o.cols), (1, 3, 2));
        std::fs::write(r.join("out.csv"), "番号,数量\r\nA,1\r\nB,3\r\n").unwrap();
        let o = compare_dirs(&p, &r, &no_dump);
        assert_eq!(o.diffs, vec!["out.csv: 3行目 2列目（数量）: Python「2」 / Rust「3」"]);
    }

    #[test]
    fn bytes_only_differences_are_reported() {
        let (p, r) = (tmp("b1"), tmp("b2"));
        std::fs::write(p.join("o.csv"), "a,b\r\n1,2\r\n").unwrap();
        std::fs::write(r.join("o.csv"), "a,b\n1,2\n").unwrap();
        let o = compare_dirs(&p, &r, &no_dump);
        assert_eq!(o.diffs.len(), 1);
        assert!(o.diffs[0].contains("バイト列が違います"), "{:?}", o.diffs);
    }

    #[test]
    fn row_count_and_file_set_differences() {
        let (p, r) = (tmp("c1"), tmp("c2"));
        std::fs::write(p.join("o.csv"), "a\r\n1\r\n2\r\n").unwrap();
        std::fs::write(r.join("o.csv"), "a\r\n1\r\n").unwrap();
        let o = compare_dirs(&p, &r, &no_dump);
        assert!(o.diffs.iter().any(|d| d.contains("行数が違う: Python 3 行 / Rust 2 行")), "{:?}", o.diffs);
        std::fs::write(r.join("extra.csv"), "a\r\n").unwrap();
        let o = compare_dirs(&p, &r, &no_dump);
        assert!(o.diffs[0].starts_with("出したファイルが違う"), "{:?}", o.diffs);
    }

    #[test]
    fn digits_in_names_are_not_a_difference() {
        let (p, r) = (tmp("d1"), tmp("d2"));
        std::fs::write(p.join("o_20261213_101010.csv"), "a\r\n1\r\n").unwrap();
        std::fs::write(r.join("o_20261213_101011.csv"), "a\r\n1\r\n").unwrap();
        let o = compare_dirs(&p, &r, &no_dump);
        assert!(o.diffs.is_empty(), "{:?}", o.diffs);
    }

    #[test]
    fn sqlite_compares_types_and_cells() {
        use rusqlite::Connection;
        let (p, r) = (tmp("e1"), tmp("e2"));
        for (d, v) in [(&p, 2), (&r, 3)] {
            let c = Connection::open(d.join("o.sqlite3")).unwrap();
            c.execute_batch(&format!("CREATE TABLE 仕掛 (番号 TEXT, 数量 INTEGER); INSERT INTO 仕掛 VALUES ('A',1),('B',{v});")).unwrap();
        }
        let o = compare_dirs(&p, &r, &no_dump);
        assert_eq!(o.diffs, vec!["o.sqlite3: 表「仕掛」の3行目 2列目（数量）: Python「2」 / Rust「3」"]);
        let c = Connection::open(r.join("o.sqlite3")).unwrap();
        c.execute_batch("UPDATE 仕掛 SET 数量 = 2 WHERE 番号 = 'B'").unwrap();
        drop(c);
        let o = compare_dirs(&p, &r, &no_dump);
        assert!(o.diffs.is_empty(), "{:?}", o.diffs);
    }

    #[test]
    fn sqlite_creation_time_is_not_compared_but_other_info_is() {
        use rusqlite::Connection;
        let (p, r) = (tmp("h1"), tmp("h2"));
        for (d, t, n) in [(&p, "2026-12-13T10:00:00", "3"), (&r, "2026-12-13T10:00:09", "3")] {
            let c = Connection::open(d.join("o.sqlite3")).unwrap();
            c.execute_batch(&format!(
                "CREATE TABLE _更新情報 (項目 TEXT PRIMARY KEY, 値 TEXT); INSERT INTO _更新情報 VALUES ('作成日時','{t}'),('件数','{n}');"
            ))
            .unwrap();
        }
        assert!(compare_dirs(&p, &r, &no_dump).diffs.is_empty());
        Connection::open(r.join("o.sqlite3")).unwrap().execute_batch("UPDATE _更新情報 SET 値='4' WHERE 項目='件数'").unwrap();
        assert_eq!(compare_dirs(&p, &r, &no_dump).diffs.len(), 1);
    }

    fn xlsx(path: &Path, shared: bool, cells: &[(&str, &str, &str)]) {
        use std::io::Write;
        let mut z = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        let o = zip::write::SimpleFileOptions::default();
        z.start_file("xl/workbook.xml", o).unwrap();
        z.write_all(b"<workbook><sheets><sheet name=\"S\" sheetId=\"1\" r:id=\"rId1\"/></sheets></workbook>").unwrap();
        z.start_file("xl/_rels/workbook.xml.rels", o).unwrap();
        z.write_all(b"<Relationships><Relationship Id=\"rId1\" Target=\"worksheets/sheet1.xml\"/></Relationships>").unwrap();
        let mut strings = Vec::new();
        let mut body = String::from("<worksheet><sheetData>");
        let mut cur = 0usize;
        for (r, kind, v) in cells {
            let row: usize = r[1..].parse().unwrap();
            if row != cur {
                if cur != 0 {
                    body.push_str("</row>");
                }
                body.push_str(&format!("<row r=\"{row}\">"));
                cur = row;
            }
            match (*kind, shared) {
                ("s", true) => {
                    strings.push(v.to_string());
                    body.push_str(&format!("<c r=\"{r}\" t=\"s\"><v>{}</v></c>", strings.len() - 1));
                }
                ("s", false) => body.push_str(&format!("<c r=\"{r}\" t=\"inlineStr\"><is><t>{v}</t></is></c>")),
                _ => body.push_str(&format!("<c r=\"{r}\"><v>{v}</v></c>")),
            }
        }
        body.push_str("</row></sheetData></worksheet>");
        z.start_file("xl/worksheets/sheet1.xml", o).unwrap();
        z.write_all(body.as_bytes()).unwrap();
        if shared {
            z.start_file("xl/sharedStrings.xml", o).unwrap();
            let si: String = strings.iter().map(|s| format!("<si><t>{s}</t></si>")).collect();
            z.write_all(format!("<sst>{si}</sst>").as_bytes()).unwrap();
        }
        z.finish().unwrap();
    }

    #[test]
    fn xlsx_shared_and_inline_strings_are_the_same_and_text_vs_number_differs() {
        let (p, r) = (tmp("f1"), tmp("f2"));
        let cells = [("A1", "s", "番号"), ("B1", "s", "数量"), ("A2", "s", "A&amp;B"), ("B2", "n", "10")];
        xlsx(&p.join("o.xlsx"), true, &cells);
        xlsx(&r.join("o.xlsx"), false, &cells);
        let o = compare_dirs(&p, &r, &no_dump);
        assert!(o.diffs.is_empty() && o.unreadable.is_empty(), "{o:?}");
        let cells2 = [("A1", "s", "番号"), ("B1", "s", "数量"), ("A2", "s", "A&amp;B"), ("B2", "s", "10")];
        xlsx(&r.join("o.xlsx"), false, &cells2);
        let o = compare_dirs(&p, &r, &no_dump);
        assert_eq!(o.diffs.len(), 1, "{:?}", o.diffs);
        assert!(o.diffs[0].contains("2行目 2列目（数量）"), "{:?}", o.diffs);
    }

    #[test]
    fn accdb_that_cannot_be_read_is_unreadable_not_a_difference() {
        let (p, r) = (tmp("g1"), tmp("g2"));
        std::fs::write(p.join("o.accdb"), b"x").unwrap();
        std::fs::write(r.join("o.accdb"), b"y").unwrap();
        let o = compare_dirs(&p, &r, &no_dump);
        assert!(o.diffs.is_empty());
        assert_eq!(o.unreadable.len(), 1);
        // 読み出せたときは、CSV として比べる
        let dump = |path: &Path| -> Result<PathBuf, String> {
            let out = path.with_extension("accdb.csv");
            let v = if path.starts_with(&p) { "1" } else { "2" };
            std::fs::write(&out, format!("a\r\n{v}\r\n")).map_err(|e| e.to_string())?;
            Ok(out)
        };
        let o = compare_dirs(&p, &r, &dump);
        assert_eq!(o.diffs, vec!["o.accdb: 2行目 1列目（a）: Python「1」 / Rust「2」"]);
    }
}
