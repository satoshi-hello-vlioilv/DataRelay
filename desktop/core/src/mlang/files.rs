//! M のファイルを読む口（lib/navi_msource.py）: File.Contents・Folder.Files・Folder.Contents。
//!
//! 返す表の形（列名・並び・型）は Power Query と同じ。貼り付けた式が [Extension]・[Attributes]?[Hidden]? のように列や行を名前で指すため、
//! 形が違うとそこで止まる。ファイルの中身は、読むときに初めて読む（MBinary）。
//!
//! 時刻は Python の `datetime.fromtimestamp(t).replace(microsecond=0)`（この PC の現地時刻）と同じ字にする。属性は Windows ではファイルの属性、
//! それ以外では名前の先頭の「.」（隠し）と書き込めるか（読み取り専用）で決める。作成日時は Windows では作成された時刻、Linux では inode の変更時刻
//! （Python 3.12 の st_birthtime が Windows にだけあるため）。
//!
//! Python と同じに決められない場合は Unsupported（Python へ回す）: パスの書き方が pathlib の整え方で変わる物（区切りの重なり・「.」の部分・末尾の区切り）、
//! 名前が UTF-8 でないファイル、大文字小文字を除くと同じ名前が並ぶ物（Python は並びが決まらない）、1971 年より前・2038 年以降の時刻、
//! 読めないファイル・フォルダー（Python の誤りの文は OS の言葉を含む）、macOS など Windows でも Linux でもない OS。

use super::clock::offset_at_utc;
use super::host;
use super::library::Reg;
use super::parse::MType;
use super::value::{force, merr, EvalErr, MBinary, MErr, MRecord, MTable, Thunk, Value, R};
use crate::casefold::casefold;
use crate::pyish;
use chrono::Duration as Cd;
use std::path::Path;
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

fn unsupported<T>() -> R<T> {
    Err(EvalErr::Unsupported)
}

/// Folder.Files で並べるファイルの上限（Python と同じ。ドライブ全体の指定で際限なく歩かないため）。
const FOLDER_FILES_MAX: usize = 200_000;
const SEP: char = if cfg!(windows) { '\\' } else { '/' };

const FILE_COLUMNS: [&str; 8] =
    ["Content", "Name", "Extension", "Date accessed", "Date modified", "Date created", "Attributes", "Folder Path"];

// ==== 場所の書き方 =========================================================

/// `str(Path(raw)) == raw` になる、きれいな場所だけを通す（pathlib の整え方を再現しない）。
fn clean(raw: &str) -> bool {
    if raw.is_empty() || raw.contains('\0') {
        return false;
    }
    if cfg!(windows) {
        if raw.contains('/') {
            return false;
        }
        let (rest, rooted) = if let Some(unc) = raw.strip_prefix("\\\\") {
            // \\server\share\… （server・share が空でない）
            let mut it = unc.splitn(3, '\\');
            match (it.next(), it.next(), it.next()) {
                (Some(s), Some(h), tail)
                    if !s.is_empty() && !h.is_empty() && !s.contains(':') && !h.contains(':') && !s.starts_with('?') =>
                {
                    (tail.unwrap_or(""), true)
                }
                _ => return false,
            }
        } else if let Some(r) = raw.strip_prefix(|c: char| c.is_ascii_alphabetic()).and_then(|r| r.strip_prefix(":\\")) {
            (r, true)
        } else {
            (raw, false)
        };
        if raw.starts_with('\\') && !raw.starts_with("\\\\") {
            return false; // 先頭が 1 つの区切り（ドライブの無いルート）
        }
        // ルートだけ（X:\ ・\\server\share\）は、末尾が区切りのときだけ pathlib の字と同じ（\\server\share は末尾に区切りが付く）
        return if rest.is_empty() {
            rooted && raw.ends_with('\\')
        } else {
            rest.split('\\').all(|c| !c.is_empty() && c != "." && !c.contains(':'))
        };
    }
    if raw == "/" || raw == "." {
        return true;
    }
    let body = raw.strip_prefix('/').unwrap_or(raw);
    !body.is_empty() && body.split('/').all(|c| !c.is_empty() && c != ".")
}

/// 場所の引数（_resolve）。文字でない・空白だけは誤り。
fn resolve_arg(v: &Value) -> R<String> {
    let s = match force(v)? {
        Value::Text(s) if !pyish::strip(&s).is_empty() => pyish::strip(&s).to_string(),
        _ => return merr("ファイル・フォルダーの場所（文字）を渡します。"),
    };
    let got = host::resolve(&s);
    if clean(&got) {
        Ok(got)
    } else {
        unsupported()
    }
}

/// os.path.join（区切りで終わっていればそのまま足す）。
fn join(top: &str, name: &str) -> String {
    if top.ends_with(['\\', '/']) {
        format!("{top}{name}")
    } else {
        format!("{top}{SEP}{name}")
    }
}

/// _folder_path: 区切りで終わっていなければ足す（Windows または「\」を含む場所は「\」、ほかは「/」）。
fn folder_path(d: &str) -> String {
    if d.ends_with(['\\', '/']) {
        d.to_string()
    } else {
        format!("{d}{}", if d.contains('\\') || cfg!(windows) { '\\' } else { '/' })
    }
}

pub(super) fn is_clean(raw: &str) -> bool {
    clean(raw)
}

pub(super) fn suffix_of(name: &str) -> &str {
    suffix(name)
}

pub(super) fn join_path(top: &str, name: &str) -> String {
    join(top, name)
}

/// Path.suffix（先頭以外の最後の「.」から。「.」で終わる名前は無し）。
fn suffix(name: &str) -> &str {
    match name.rfind('.') {
        Some(i) if i > 0 && i < name.len() - 1 => &name[i..],
        _ => "",
    }
}

/// os.path.splitext(name)[1]（名前の先頭の「.」だけは拡張子に数えない）。
fn splitext(name: &str) -> &str {
    match name.rfind('.') {
        Some(dot) if name[..dot].chars().any(|c| c != '.') => &name[dot..],
        _ => "",
    }
}

fn content_type(ext: &str) -> &'static str {
    match ext.to_lowercase().as_str() {
        ".xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        ".xlsm" => "application/vnd.ms-excel.sheet.macroEnabled.12",
        ".xls" => "application/vnd.ms-excel",
        ".csv" => "text/csv",
        ".txt" => "text/plain",
        ".json" => "application/json",
        _ => "",
    }
}

fn kind(ext: &str) -> &'static str {
    match ext.to_lowercase().as_str() {
        ".xlsx" | ".xlsm" | ".xls" | ".xlsb" => "Excel File",
        ".csv" | ".txt" | ".tsv" => "Text",
        "" => "",
        _ => "File",
    }
}

// ==== 時刻・属性 ===========================================================

/// `datetime.fromtimestamp(t).replace(microsecond=0)`。t は Python の float（秒 + ナノ秒×1e-9）。
fn stamp(t: SystemTime) -> R<Value> {
    let d = t.duration_since(UNIX_EPOCH).map_err(|_| EvalErr::Unsupported)?;
    let f = d.as_secs() as f64 + f64::from(d.subsec_nanos()) * 1e-9;
    let (mut whole, frac) = (f.trunc() as i64, f - f.trunc());
    // マイクロ秒に丸める（偶数丸め）。切り上がって 1 秒になれば、秒を進める
    let us = (frac * 1e6).round_ties_even();
    if us >= 1e6 {
        whole += 1;
    }
    let utc = chrono::DateTime::from_timestamp(whole, 0).ok_or(EvalErr::Unsupported)?.naive_utc();
    if !(86_400 * 366..=2_145_916_800).contains(&whole) {
        return unsupported(); // 1971 年より前・2038 年より後は、現地の時差の引き方が Python と同じと言えない
    }
    Ok(Value::DateTime(utc + Cd::seconds(i64::from(offset_at_utc(utc)))))
}

fn stamps(meta: &std::fs::Metadata) -> R<[Value; 3]> {
    let accessed = meta.accessed().map_err(|_| EvalErr::Unsupported)?;
    let modified = meta.modified().map_err(|_| EvalErr::Unsupported)?;
    #[cfg(windows)]
    let created = meta.created().map_err(|_| EvalErr::Unsupported)?;
    #[cfg(target_os = "linux")]
    let created = {
        use std::os::unix::fs::MetadataExt;
        UNIX_EPOCH
            + std::time::Duration::new(
                u64::try_from(meta.ctime()).map_err(|_| EvalErr::Unsupported)?,
                u32::try_from(meta.ctime_nsec()).map_err(|_| EvalErr::Unsupported)?,
            )
    };
    #[cfg(not(any(windows, target_os = "linux")))]
    let created: SystemTime = return unsupported();
    Ok([stamp(accessed)?, stamp(modified)?, stamp(created)?])
}

/// (読み取り専用, 隠し, システム, アーカイブ)。
fn flags(path: &Path, name: &str, meta: &std::fs::Metadata) -> R<(bool, bool, bool, bool)> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        let _ = (path, name);
        let a = meta.file_attributes();
        Ok((a & 0x1 != 0, a & 0x2 != 0, a & 0x4 != 0, a & 0x20 != 0))
    }
    #[cfg(unix)]
    {
        let _ = meta;
        let c = std::ffi::CString::new(path.to_str().ok_or(EvalErr::Unsupported)?).map_err(|_| EvalErr::Unsupported)?;
        // os.access(p, os.W_OK)
        let writable = unsafe { libc::access(c.as_ptr(), libc::W_OK) } == 0;
        Ok((!writable, name.starts_with('.'), false, false))
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = (path, name, meta);
        unsupported()
    }
}

fn attributes(path: &Path, name: &str, meta: &std::fs::Metadata, directory: bool) -> R<Value> {
    let (readonly, hidden, system, archive) = flags(path, name, meta)?;
    let ext = splitext(name);
    let b = Value::Bool;
    Ok(Value::Record(MRecord::of(vec![
        ("Content Type".into(), Value::Text(content_type(ext).into())),
        ("Kind".into(), Value::Text(kind(ext).into())),
        ("Size".into(), Value::Int(i128::from(meta.len()))),
        ("ReadOnly".into(), b(readonly)),
        ("Hidden".into(), b(hidden)),
        ("System".into(), b(system)),
        ("Directory".into(), b(directory)),
        ("Archive".into(), b(archive)),
        ("Device".into(), b(false)),
        ("Normal".into(), b(false)),
        ("Temporary".into(), b(false)),
    ])))
}

/// ファイル1つの行。stat できなければ None（Python は OSError で読み飛ばす）。
fn file_row(path: &str, name: &str, folder: &str) -> R<Option<Vec<Value>>> {
    let p = Path::new(path);
    let Ok(meta) = std::fs::metadata(p) else { return Ok(None) };
    let [accessed, modified, created] = stamps(&meta)?;
    Ok(Some(vec![
        Value::Binary(Rc::new(MBinary::from_path(path.to_string()))),
        Value::Text(name.to_string()),
        Value::Text(suffix(name).to_string()),
        accessed,
        modified,
        created,
        attributes(p, name, &meta, false)?,
        Value::Text(folder_path(folder)),
    ]))
}

fn file_types(first: &str) -> Vec<Option<MType>> {
    let mut types = vec![Some(MType::new(first))];
    types.extend(["text", "text", "datetime", "datetime", "datetime", "record", "text"].iter().map(|k| Some(MType::new(k))));
    types
}

fn table(rows: Vec<Vec<Value>>, first: &str) -> R<Value> {
    Ok(Value::Table(Rc::new(MTable::new(FILE_COLUMNS.iter().map(|s| s.to_string()).collect(), rows, Some(file_types(first)))?)))
}

fn name_of(entry: &std::fs::DirEntry) -> R<String> {
    entry.file_name().into_string().map_err(|_| EvalErr::Unsupported)
}

/// 大文字小文字を除くと同じ名前が並ぶと、Python の並びは OS の返す順に依る（決まらない）。
fn no_fold_ties(names: &[String]) -> R<()> {
    let mut seen = std::collections::HashSet::new();
    if names.iter().all(|n| seen.insert(casefold(n))) {
        Ok(())
    } else {
        unsupported()
    }
}

fn missing_folder(p: &str) -> R<Value> {
    Err(EvalErr::M(MErr::with_reason(format!("フォルダーが見つかりませんでした: {p}"), "DataSource.NotFound", p)))
}

// ==== File.Contents・Folder.Files・Folder.Contents ========================

fn file_contents(a: &[Value]) -> R<Value> {
    let p = resolve_arg(&a[0])?;
    if !Path::new(&p).is_file() {
        return Err(EvalErr::M(MErr::with_reason(format!("ファイルが見つかりませんでした: {p}"), "DataSource.NotFound", &p)));
    }
    Ok(Value::Binary(Rc::new(MBinary::from_path(p))))
}

/// os.walk(root) の1か所ぶん: (下のフォルダー, ファイル)。読めないフォルダーは、Python と同じく何も無いこと（onerror なし）にする。
fn scan(top: &str) -> R<(Vec<String>, Vec<String>)> {
    let Ok(rd) = std::fs::read_dir(top) else { return Ok((vec![], vec![])) };
    let (mut dirs, mut files) = (Vec::new(), Vec::new());
    for entry in rd {
        let Ok(entry) = entry else { continue };
        let name = name_of(&entry)?;
        // entry.is_dir()（リンクの先を見る。見られなければ False）
        if std::fs::metadata(entry.path()).map(|m| m.is_dir()).unwrap_or(false) {
            dirs.push(name);
        } else {
            files.push(name);
        }
    }
    Ok((dirs, files))
}

fn walk(top: &str, root: &str, rows: &mut Vec<Vec<Value>>) -> R<()> {
    let (mut dirs, mut files) = scan(top)?;
    no_fold_ties(&dirs)?;
    no_fold_ties(&files)?;
    dirs.sort_by_key(|n| casefold(n));
    files.sort_by_key(|n| casefold(n));
    if rows.len() + files.len() > FOLDER_FILES_MAX {
        return Err(EvalErr::M(MErr::with_reason(
            format!("フォルダーの中のファイルが {} 件を超えました。もっと狭いフォルダーを指定してください: {root}", "200,000"),
            "Expression.Error",
            root,
        )));
    }
    for name in &files {
        if let Some(row) = file_row(&join(top, name), name, top)? {
            rows.push(row);
        }
    }
    for name in &dirs {
        let next = join(top, name);
        // os.path.islink（リンクの先のフォルダーには入らない）
        if std::fs::symlink_metadata(&next).map(|m| m.file_type().is_symlink()).unwrap_or(false) {
            continue;
        }
        walk(&next, root, rows)?;
    }
    Ok(())
}

fn folder_files(a: &[Value]) -> R<Value> {
    let root = resolve_arg(&a[0])?;
    if !Path::new(&root).is_dir() {
        return missing_folder(&root);
    }
    let mut rows = Vec::new();
    walk(&root, &root, &mut rows)?;
    host::file_read(&root);
    table(rows, "binary")
}

fn folder_contents_of(root: &str) -> R<Value> {
    if !Path::new(root).is_dir() {
        return missing_folder(root);
    }
    let rd = std::fs::read_dir(root).map_err(|_| EvalErr::Unsupported)?;
    let mut names = Vec::new();
    for entry in rd {
        names.push(name_of(&entry.map_err(|_| EvalErr::Unsupported)?)?);
    }
    no_fold_ties(&names)?;
    names.sort_by_key(|n| casefold(n));
    let mut rows = Vec::new();
    for name in &names {
        let path = join(root, name);
        let p = Path::new(&path);
        if p.is_dir() {
            let Ok(meta) = std::fs::metadata(p) else { continue };
            let [accessed, modified, created] = stamps(&meta)?;
            let sub = path.clone();
            rows.push(vec![
                Value::Lazy(Thunk::new(move || folder_contents_of(&resolve_text(&sub)?), None, None)),
                Value::Text(name.clone()),
                Value::Text(String::new()),
                accessed,
                modified,
                created,
                attributes(p, name, &meta, true)?,
                Value::Text(folder_path(root)),
            ]);
        } else if let Some(row) = file_row(&path, name, root)? {
            rows.push(row);
        }
    }
    table(rows, "any")
}

/// 中のフォルダーの Content が呼ぶ folder_contents(str(p))（もう一度、場所を読み替える）。
fn resolve_text(p: &str) -> R<String> {
    resolve_arg(&Value::Text(p.to_string()))
}

fn folder_contents(a: &[Value]) -> R<Value> {
    folder_contents_of(&resolve_arg(&a[0])?)
}

pub(super) fn register(r: &mut Reg) {
    r.add(&["File.Contents"], 1, 2, file_contents);
    r.add(&["Folder.Files"], 1, 2, folder_files);
    r.add(&["Folder.Contents"], 1, 2, folder_contents);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suffix_and_splitext_like_python() {
        // Path.suffix と os.path.splitext は、先頭の「.」と末尾の「.」の扱いが違う
        assert_eq!((suffix("a.txt"), splitext("a.txt")), (".txt", ".txt"));
        assert_eq!((suffix(".bashrc"), splitext(".bashrc")), ("", ""));
        assert_eq!((suffix("a."), splitext("a.")), ("", "."));
        assert_eq!((suffix("..double"), splitext("..double")), (".double", ""));
        assert_eq!((suffix("a.tar.gz"), splitext("a.tar.gz")), (".gz", ".gz"));
        assert_eq!((suffix("noext"), splitext("noext")), ("", ""));
        assert_eq!((suffix("あ.json"), splitext("あ.json")), (".json", ".json"));
    }

    #[test]
    fn folder_path_adds_a_separator_once() {
        assert_eq!(folder_path("/"), "/");
        assert_eq!(folder_path("C:\\"), "C:\\");
        assert_eq!(folder_path("a\\b"), "a\\b\\");
        assert_eq!(folder_path("a/"), "a/");
        assert_eq!(folder_path("a"), if cfg!(windows) { "a\\" } else { "a/" });
    }

    #[test]
    fn join_adds_a_separator_unless_there_is_one() {
        assert_eq!(join("/", "x"), "/x");
        assert_eq!(join("C:\\", "x"), "C:\\x");
        assert_eq!(join("a", "x"), format!("a{SEP}x"));
    }

    #[test]
    fn clean_paths_are_the_ones_pathlib_keeps() {
        if cfg!(windows) {
            for p in ["C:\\a", "C:\\a\\b", "C:\\", "\\\\srv\\share\\a", "\\\\srv\\share\\", "a", "a\\b"] {
                assert!(clean(p), "{p}");
            }
            for p in
                ["", "C:", "C:a", "C:\\a\\", "C:\\a\\\\b", "C:\\.\\a", "C:/a", "\\a", "\\\\srv\\share", "\\\\srv", "a\\", "a\\.\\b", "a:b"]
            {
                assert!(!clean(p), "{p}");
            }
        } else {
            for p in ["/", ".", "/a", "/a/b", "a", "a/b", "../a", "あ/い"] {
                assert!(clean(p), "{p}");
            }
            for p in ["", "//", "/a/", "/a//b", "/./a", "a/./b", "a/", "a\0b"] {
                assert!(!clean(p), "{p}");
            }
        }
    }

    #[test]
    fn kind_and_content_type_by_extension() {
        assert_eq!(kind(".XLSB"), "Excel File");
        assert_eq!(kind(".tsv"), "Text");
        assert_eq!(kind(".zip"), "File");
        assert_eq!(kind(""), "");
        assert_eq!(content_type(".CSV"), "text/csv");
        assert_eq!(content_type(".zip"), "");
    }
}
