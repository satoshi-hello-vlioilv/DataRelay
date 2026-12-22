//! SymNaviA.dll の探索と素性の判定（DLL を読み込まない部分）。lib/navigator_api.py の pe_bits・pe_exports・describe_dll_folder・
//! dll_requirement・is_network_path・dll_refusal・default_search_roots・scan_dll_roots・candidate_dlls・missing_vc_runtime に当たる。
//!
//! どれもファイルを読む・歩くだけで、DLL そのものは読み込まない（読み込みは navi.rs）。読み込むと、落ちたときに中身ごと消えうるので、
//! 「どれを読み込むか」を決める前の判定は、ここで安全にできるようにしてある。
//!
//! 「bit 数」は、この DLL を読み込むプロセスの幅（Python では Python の bit 数。Rust の窓では窓の bit 数）。

use crate::{paths, pyish};
use serde_json::{json, Value};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

pub const DLL_FILE_NAME: &str = "SymNaviA.dll";
pub const NAVIAP_LOCAL_ROOT: &str = r"C:\NAVIAP";
const DEPLOY_FOLDERS: [&str; 4] = ["debugdllVC14", "debugdllVC14x64", "dllVC14", "dllVC14x64"];
const VC_RUNTIME_DLLS: [&str; 3] = ["vcruntime140.dll", "msvcp140.dll", "vcruntime140_1.dll"];

/// このプロセスの bit 数。
pub fn process_bits() -> u32 {
    (std::mem::size_of::<usize>() * 8) as u32
}

/// `int.from_bytes(data[a:b], 'little')`（範囲が足りなければ、ある分だけ）。
fn le(data: &[u8], a: usize, b: usize) -> u64 {
    let a = a.min(data.len());
    let b = b.min(data.len()).max(a);
    data[a..b].iter().rev().fold(0u64, |acc, &x| (acc << 8) | u64::from(x))
}

/// ファイルの offset から最大 n バイトを読む（足りなければ、ある分だけ）。
fn read_at(f: &mut std::fs::File, offset: u64, n: usize) -> std::io::Result<Vec<u8>> {
    f.seek(SeekFrom::Start(offset))?;
    let mut out = Vec::new();
    f.take(n as u64).read_to_end(&mut out)?;
    Ok(out)
}

/// PE ヘッダーから bit 数を読む（pe_bits）。読めなければ None。
pub fn pe_bits(path: &Path) -> Option<u32> {
    let mut f = std::fs::File::open(path).ok()?;
    let mz = read_at(&mut f, 0, 2).ok()?;
    if mz != b"MZ" {
        return None;
    }
    let off = le(&read_at(&mut f, 0x3c, 4).ok()?, 0, 4);
    if read_at(&mut f, off, 4).ok()? != b"PE\0\0" {
        return None;
    }
    let machine = le(&read_at(&mut f, off + 4, 2).ok()?, 0, 2);
    match machine {
        0x14c => Some(32),
        0x8664 | 0xaa64 => Some(64),
        _ => None,
    }
}

/// DLL が公開している関数名（PE のエクスポート表を、読み込まずに解析する）。壊れていれば空。
/// 名前の終わり（NUL）が無いものが 1 つでもあれば、全体を空として返す（Python と同じ）。
pub fn pe_exports(path: &Path) -> Vec<String> {
    let Ok(data) = std::fs::read(path) else { return vec![] };
    exports_of(&data).unwrap_or_default()
}

fn exports_of(data: &[u8]) -> Option<Vec<String>> {
    if data.get(..2)? != b"MZ" {
        return None;
    }
    let pe = le(data, 0x3c, 0x40) as usize;
    if data.get(pe..pe + 4)? != b"PE\0\0" {
        return None;
    }
    let sections = le(data, pe + 6, pe + 8) as usize;
    let opt_size = le(data, pe + 20, pe + 22) as usize;
    let opt = pe + 24;
    let magic = le(data, opt, opt + 2);
    let dd = opt + if magic == 0x10b { 96 } else { 112 }; // DataDirectory[0] = エクスポート表
    let exp_rva = le(data, dd, dd + 4);
    if exp_rva == 0 {
        return None;
    }
    let base = pe + 24 + opt_size;
    let secs: Vec<(u64, u64, u64, u64)> = (0..sections)
        .map(|i| {
            let h = base + i * 40;
            (le(data, h + 12, h + 16), le(data, h + 8, h + 12), le(data, h + 16, h + 20), le(data, h + 20, h + 24))
        })
        .collect();
    let off = |rva: u64| -> Option<usize> {
        secs.iter().find(|(va, vs, rs, _)| *va <= rva && rva < va + (*vs).max(*rs)).map(|(va, _, _, pr)| (rva - va + pr) as usize)
    };
    let e = off(exp_rva)?;
    let count = le(data, e + 24, e + 28) as usize;
    let table = off(le(data, e + 32, e + 36))?;
    let mut out = Vec::new();
    for i in 0..count {
        // 名前の表が終わりまで来たら打ち切る（Python は 0 を読み続けるが、壊れたファイルで何億回も回さないため）
        if table + i * 4 >= data.len() {
            break;
        }
        let r = le(data, table + i * 4, table + i * 4 + 4);
        let Some(o) = off(r) else { continue };
        let end = o + data.get(o..)?.iter().position(|&b| b == 0)?;
        out.push(data[o..end].iter().map(|&b| if b < 0x80 { b as char } else { '\u{fffd}' }).collect::<String>());
    }
    out.sort();
    Some(out)
}

/// NAVIAP の配布フォルダー名から、その DLL の素性を読み取る（describe_dll_folder）。名前の決まりに合わなければ None。
pub fn describe_dll_folder(name: &str) -> Option<Value> {
    let (kind, vc, x64) = parse_folder(pyish::strip(name))?;
    let bits = if x64 { 64 } else { 32 };
    let build = if kind == "debugdll" { "デバッグ版" } else { "製品版" };
    Some(
        json!({"folder": name, "bits": bits, "build": build, "vc": format!("Visual C++ {vc}"), "label": format!("{bits}bit / {build} / VC{vc}")}),
    )
}

/// `^(debugdll|dll)vc(\d+)(x64)?$`（大文字小文字を区別しない。`\d` は Unicode の 10 進数字。末尾の改行 1 つは許す）。→ (種類, VC の番号, x64 か)
fn parse_folder(name: &str) -> Option<(&'static str, String, bool)> {
    let s = name.strip_suffix('\n').unwrap_or(name);
    let lower = s.to_ascii_lowercase(); // 非 ASCII の字はそのまま・長さも変わらない
    let (kind, at) = if lower.starts_with("debugdll") {
        ("debugdll", 8)
    } else if lower.starts_with("dll") {
        ("dll", 3)
    } else {
        return None;
    };
    if !lower[at..].starts_with("vc") {
        return None;
    }
    let tail = &s[at + 2..];
    let end = tail.char_indices().find(|(_, c)| !crate::pychar::isdecimal(*c)).map_or(tail.len(), |(i, _)| i);
    if end == 0 {
        return None;
    }
    let (digits, suffix) = tail.split_at(end);
    match suffix.to_ascii_lowercase().as_str() {
        "" => Some((kind, digits.to_string(), false)),
        "x64" => Some((kind, digits.to_string(), true)),
        _ => None,
    }
}

/// このプロセスが SymNaviA.dll を読み込むために要る Visual C++ ランタイム。
pub fn required_runtime_dlls(bits: u32) -> Vec<&'static str> {
    VC_RUNTIME_DLLS.iter().copied().filter(|x| !(*x == "vcruntime140_1.dll" && bits != 64)).collect()
}

/// このプロセスと同じ bit 数で読み込めない Visual C++ ランタイム。Windows 以外は空。
pub fn missing_vc_runtime() -> Vec<String> {
    #[cfg(windows)]
    {
        let bits = process_bits();
        VC_RUNTIME_DLLS
            .iter()
            .filter(|n| !(**n == "vcruntime140_1.dll" && bits != 64))
            .filter(|n| unsafe { libloading::Library::new(**n) }.is_err())
            .map(|n| n.to_string())
            .collect()
    }
    #[cfg(not(windows))]
    {
        vec![]
    }
}

/// DLL を探す既定の範囲。製品側の配置を先に見て、無ければアプリ同梱側を見る。
pub fn default_search_roots(base_dir: Option<&Path>) -> Vec<PathBuf> {
    let mut roots = vec![PathBuf::from(NAVIAP_LOCAL_ROOT)];
    if let Some(b) = base_dir.map(pypath) {
        roots.push(b.join("Config").join("NAVIAP"));
        roots.push(b.join("NAVIAP"));
    }
    roots
}

/// Python の `Path(p)` と同じ書き方に（`.` の部分と、重なった区切りを畳む。`..` は畳まない）。
fn pypath(p: &Path) -> PathBuf {
    PathBuf::from(text(p))
}

/// 道を、Python の `str(Path)` と同じ書き方の文字にする（外から使うとき用）。
pub fn path_text(p: &Path) -> String {
    text(p)
}

/// Python の `str(Path)` と同じ書き方（Windows は区切りを `\` にそろえる）。
fn text(p: &Path) -> String {
    paths::py_path(&p.to_string_lossy())
}

/// このPCで必要なDLLの条件を、そのまま画面に出せる形で（dll_requirement）。
pub fn dll_requirement(base_dir: Option<&Path>, search_roots: Option<&[String]>) -> Value {
    let bits = process_bits();
    let fits: Vec<Value> = DEPLOY_FOLDERS.iter().filter_map(|x| describe_dll_folder(x)).collect();
    let bits_of = |v: &Value| v["bits"].as_u64().unwrap_or(0) as u32;
    let defaults: Vec<String> = default_search_roots(base_dir).iter().map(|p| text(p)).collect();
    let roots: Vec<String> = match search_roots {
        Some(r) if !r.is_empty() => r.to_vec(),
        _ => defaults.clone(),
    };
    json!({
        "file_name": DLL_FILE_NAME,
        "python_bits": bits,
        "required_bits": bits,
        "reason": format!("このアプリを動かしているPythonが{bits}bitのため、SymNaviA.dllも{bits}bit版でなければ読み込めません。"),
        "folders": fits,
        "preferred_folders": fits.iter().filter(|x| bits_of(x) == bits).map(|x| x["folder"].clone()).collect::<Vec<_>>(),
        "rejected_folders": fits.iter().filter(|x| bits_of(x) != bits).map(|x| x["folder"].clone()).collect::<Vec<_>>(),
        "runtime": required_runtime_dlls(bits),
        "runtime_missing": missing_vc_runtime(),
        "default_roots": defaults,
        "search_roots": roots,
        "summary": format!("{bits}bit版の{DLL_FILE_NAME}（フォルダー名の末尾がx64{}）と、同じフォルダーにある依存DLLが必要です。", if bits == 64 { "のもの" } else { "でないもの" }),
    })
}

/// ドライブ文字（例 `Z:`）がネットワークの割り当てか（Windows の GetDriveTypeW が DRIVE_REMOTE=4）。Windows 以外は偽。
fn drive_is_remote(drive: &str) -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;
        if drive.is_empty() {
            return false;
        }
        let w: Vec<u16> = drive.trim_end_matches(['\\', '/']).encode_utf16().chain("\\".encode_utf16()).chain(std::iter::once(0)).collect();
        unsafe { GetDriveTypeW(w.as_ptr()) == 4 }
    }
    #[cfg(not(windows))]
    {
        let _ = drive;
        false
    }
}

/// 共有（UNC の `\\サーバー\…`・ネットワークに割り当てたドライブ）上の道か（is_network_path）。
pub fn is_network_path(path: &str) -> bool {
    let mut s = path.replace('/', "\\");
    if s.starts_with("\\\\?\\UNC\\") {
        return true;
    }
    if let Some(rest) = s.strip_prefix("\\\\?\\") {
        s = rest.to_string(); // \\?\C:\… は手元の長い道
    } else if s.starts_with("\\\\") {
        return true; // \\サーバー\共有・\\.\デバイス
    }
    // ntpath.splitdrive: 2 文字目が `:` なら、先頭 2 文字がドライブ
    let mut it = s.chars();
    let drive: String = match (it.next(), it.next()) {
        (Some(a), Some(':')) => format!("{a}:"),
        _ => String::new(),
    };
    drive_is_remote(&drive)
}

/// PureWindowsPath(s).is_absolute()（ドライブと根の両方がある。UNC は `\\サーバー\共有` まで）。
pub fn windows_is_absolute(s: &str) -> bool {
    let n = s.replace('/', "\\");
    // `\\?\` `\\.\` の中は、`C:\…` か `UNC\サーバー\共有`
    let unc_ok = |r: &str| {
        let mut p = r.split('\\');
        matches!((p.next(), p.next()), (Some(a), Some(b)) if !a.is_empty() && !b.is_empty())
    };
    let drive_root = |r: &str| {
        let b: Vec<char> = r.chars().take(3).collect();
        // Python 3.12 の ntpath は、`:` の前が何の 1 字でもドライブとみなす（3.11 までは英字だけ）。アプリが使うのは 3.12
        b.len() == 3 && b[0] != '\\' && b[1] == ':' && b[2] == '\\'
    };
    if let Some(r) = n.strip_prefix("\\\\?\\").or_else(|| n.strip_prefix("\\\\.\\")) {
        return match r.strip_prefix("UNC\\").or_else(|| r.strip_prefix("unc\\")) {
            Some(u) => unc_ok(u),
            None => drive_root(r),
        };
    }
    match n.strip_prefix("\\\\") {
        Some(r) => unc_ok(r),
        None => drive_root(&n),
    }
}

/// この道の DLL を読み込まない理由（読んでよければ空）（dll_refusal）。読み込んだ DLL はこのアプリと同じ権限で動き、Navigator と
/// データベースのパスワードを受け取る。だから他人が置き換えられる場所の物は読まない。
pub fn dll_refusal(path: &str) -> String {
    if is_network_path(path) {
        return "共有（ネットワーク）上の DLL は読み込みません（書ける人が置き換えられる場所のため）。この PC の C:\\NAVIAP など、手元のフォルダーに置いてください".into();
    }
    // Path(s).is_absolute() は、Windows ではドライブと根の両方（PureWindowsPath と同じ）・それ以外は先頭が `/`
    if !(windows_is_absolute(path) || (!cfg!(windows) && path.starts_with('/'))) {
        return "名前だけの指定は読み込みません（作業フォルダーや PATH の、別の DLL を読みうるため）".into();
    }
    String::new()
}

/// `os.path.normcase(os.path.normpath(p))`。
pub fn norm_key(p: &str) -> String {
    let n = paths::normpath(p);
    if cfg!(windows) {
        n.replace('/', "\\").to_lowercase()
    } else {
        n
    }
}

fn dedupe(seq: impl IntoIterator<Item = PathBuf>) -> Vec<PathBuf> {
    let mut seen = std::collections::HashSet::new();
    seq.into_iter().map(|c| pypath(&c)).filter(|c| seen.insert(norm_key(&text(c)))).collect()
}

fn describe_found(path: &Path, root: &Path, bits: u32) -> Value {
    let folder = path.parent().and_then(|p| p.file_name()).map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let info = describe_dll_folder(&folder);
    let dll_bits = pe_bits(path);
    let (size, modified) = match std::fs::metadata(path) {
        Ok(m) => {
            let t = m
                .modified()
                .ok()
                .map(|t| chrono::DateTime::<chrono::Local>::from(t).format("%Y-%m-%d %H:%M").to_string())
                .unwrap_or_default();
            (m.len(), t)
        }
        Err(_) => (0, String::new()),
    };
    let usable = dll_bits == Some(bits);
    let reason = if usable {
        format!("Python {bits}bitと一致するため、そのまま使えます。")
    } else if let Some(d) = dll_bits {
        format!("DLLが{d}bit、Pythonが{bits}bitのため使えません。")
    } else {
        "PEヘッダーを読めませんでした。DLLとして壊れているか、読み取り権限がありません。".to_string()
    };
    let get = |k: &str| info.as_ref().and_then(|i| i[k].as_str()).unwrap_or("").to_string();
    let siblings = std::fs::read_dir(path.parent().unwrap_or(Path::new("."))).map_or(0i64, |rd| {
        rd.filter_map(Result::ok)
            .filter(|e| e.path().is_file() && e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("dll")))
            .count() as i64
            - 1
    });
    json!({
        "path": text(path), "root": text(root), "folder": folder, "dll_bits": dll_bits, "python_bits": bits, "usable": usable, "reason": reason,
        "size": size, "modified": modified, "label": get("label"), "build": get("build"), "siblings": siblings,
    })
}

/// 指定した範囲を実際に歩いて SymNaviA.dll を集める（scan_dll_roots）。名前ではなくファイルで探す。深さは呼び出し側（画面）が決める。
pub fn scan_dll_roots(roots: &[PathBuf], max_depth: usize, limit: usize) -> Value {
    let bits = process_bits();
    let (mut found, mut seen, mut scanned): (Vec<Value>, std::collections::HashSet<String>, Vec<Value>) = Default::default();
    for root in dedupe(roots.iter().cloned()) {
        let mut files = 0;
        let exists = root.is_dir();
        if exists {
            // os.walk（上から・深さが max_depth に届いた所の下は見ない・シンボリックリンクの先のフォルダーには入らない）
            let mut stack = vec![(root.clone(), 0usize)];
            'walk: while let Some((dir, depth)) = stack.pop() {
                let Ok(rd) = std::fs::read_dir(&dir) else { continue };
                let (mut dirs, mut names) = (Vec::new(), Vec::new());
                for e in rd.filter_map(Result::ok) {
                    let p = e.path();
                    if p.is_dir() {
                        if !e.file_type().map(|t| t.is_symlink()).unwrap_or(false) {
                            dirs.push(p);
                        }
                    } else {
                        names.push(e.file_name().to_string_lossy().into_owned());
                    }
                }
                for name in names {
                    if !name.eq_ignore_ascii_case(DLL_FILE_NAME) {
                        continue;
                    }
                    let p = dir.join(&name);
                    if !seen.insert(norm_key(&text(&p))) {
                        continue;
                    }
                    files += 1;
                    found.push(describe_found(&p, &root, bits));
                    if found.len() >= limit {
                        break 'walk;
                    }
                }
                if depth < max_depth {
                    stack.extend(dirs.into_iter().rev().map(|d| (d, depth + 1)));
                }
            }
        }
        scanned.push(json!({"root": text(&root), "exists": exists, "files": files, "error": ""}));
    }
    // 使えるものを先に、同じなら製品側（C:\NAVIAP）を先に。画面の一番上が「そのまま使える候補」になる
    let local = norm_key(NAVIAP_LOCAL_ROOT);
    let key = |x: &Value| {
        let path = x["path"].as_str().unwrap_or("");
        (!x["usable"].as_bool().unwrap_or(false), !norm_key(path).starts_with(&local), path.to_lowercase())
    };
    found.sort_by_key(key);
    let usable: Vec<Value> = found.iter().filter(|x| x["usable"].as_bool() == Some(true)).cloned().collect();
    let truncated = found.len() >= limit;
    json!({"python_bits": bits, "max_depth": max_depth, "roots": scanned, "found": found, "usable": usable, "truncated": truncated})
}

/// 候補の DLL を、読み込む優先順に並べる（candidate_dlls）。C:\NAVIAP を最優先し、使えるローカルの DLL が無ければ共有側を返す。
pub fn candidate_dlls(
    configured: Option<&str>,
    extra_roots: &[PathBuf],
    local_only: bool,
    local_root: Option<&Path>,
    search_roots: Option<&[PathBuf]>,
) -> Vec<PathBuf> {
    let bits = process_bits();
    let local_root = local_root.map(pypath).unwrap_or_else(|| PathBuf::from(NAVIAP_LOCAL_ROOT));
    let roots: Vec<PathBuf> = match search_roots {
        Some(r) if !r.is_empty() => r.to_vec(),
        _ => vec![local_root],
    };
    let folder_dirs = |root: &Path| -> Vec<PathBuf> {
        std::fs::read_dir(root)
            .map(|rd| {
                rd.filter_map(Result::ok)
                    .map(|e| e.path())
                    .filter(|p| p.is_dir() && p.file_name().is_some_and(|n| parse_folder(&n.to_string_lossy()).is_some()))
                    .collect()
            })
            .unwrap_or_default()
    };
    let mut local: Vec<PathBuf> = Vec::new();
    for root in &roots {
        local.extend(DEPLOY_FOLDERS.iter().map(|n| root.join(n).join(DLL_FILE_NAME)));
        if root.is_dir() {
            local.extend(folder_dirs(root).into_iter().map(|d| d.join(DLL_FILE_NAME)));
            local.push(root.join(DLL_FILE_NAME));
        }
    }
    let mut local = dedupe(local);
    // 手動で指定された DLL が実在して bit 数も合うなら、それを最優先で使う（自動探索が黙って追い越さない）
    let mut configured_path: Option<PathBuf> = None;
    if let Some(c) = configured.filter(|c| !pyish::strip(c).is_empty()) {
        let cp = pypath(Path::new(&paths::expand_user_vars(pyish::strip(c))));
        let full = if cp.extension().is_some_and(|x| x.eq_ignore_ascii_case("dll")) { cp } else { cp.join(DLL_FILE_NAME) };
        if full.is_file() && pe_bits(&full) == Some(bits) {
            local = dedupe(std::iter::once(full.clone()).chain(local));
        }
        configured_path = Some(full);
    }
    // 64/32bit 一致の実在 DLL がローカルにあれば、共有側には一切触れない
    let (usable, other): (Vec<PathBuf>, Vec<PathBuf>) = local.iter().cloned().partition(|c| c.is_file() && pe_bits(c) == Some(bits));
    if !usable.is_empty() || local_only {
        return [usable, other].concat();
    }
    let mut fallback: Vec<PathBuf> = Vec::new();
    let mut roots2: Vec<PathBuf> = extra_roots.iter().map(|x| pypath(x)).collect();
    if let Some(c) = &configured_path {
        fallback.push(c.clone());
        if let Some(anc) = c.ancestors().skip(1).find(|a| a.file_name().is_some_and(|n| n.to_string_lossy().to_uppercase() == "NAVIAP")) {
            roots2.push(anc.to_path_buf());
        }
    }
    for root in dedupe(roots2) {
        fallback.extend(DEPLOY_FOLDERS.iter().map(|n| root.join(n).join(DLL_FILE_NAME)));
        if root.is_dir() {
            fallback.extend(folder_dirs(&root).into_iter().map(|d| d.join(DLL_FILE_NAME)));
        }
    }
    [local, dedupe(fallback)].concat()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Python の `str(Path)` と同じ書き方（Windows は区切りを `\` にそろえる）で出す。
    #[test]
    fn paths_are_written_like_python() {
        let roots: Vec<String> = default_search_roots(Some(Path::new("/opt/app"))).iter().map(|p| path_text(p)).collect();
        if cfg!(windows) {
            assert_eq!(roots, [r"C:\NAVIAP", r"\opt\app\Config\NAVIAP", r"\opt\app\NAVIAP"]);
        } else {
            assert_eq!(roots, [r"C:\NAVIAP", "/opt/app/Config/NAVIAP", "/opt/app/NAVIAP"]);
        }
        assert_eq!(path_text(Path::new("/tmp/a/./b//c")), if cfg!(windows) { r"\tmp\a\b\c" } else { "/tmp/a/b/c" });
    }

    #[test]
    fn the_drive_is_any_one_character_like_python_312() {
        assert!(windows_is_absolute(r"1:\x"));
        assert!(!windows_is_absolute(r"1:x"));
    }

    #[test]
    fn a_rootless_verbatim_drive_is_not_absolute() {
        assert!(!windows_is_absolute(r"\\?\c:x"));
        assert!(windows_is_absolute(r"\\?\C:\a\b.dll"));
        assert!(!dll_refusal(r"\\?\C:\a\b.dll").contains("名前だけ"));
        assert!(dll_refusal(r"\\?\c:x").contains("名前だけ"), "根の無い形は、どの OS でも名前だけの指定と同じに断る");
    }

    /// 段 9k: Windows の `os.path.normcase(os.path.normpath(p))`（RNE・DLL の「同じ物か」の鍵）。表は Python（3.12 の ntpath）で計算した固定値。
    /// Linux では別の答え（そのまま）なので Windows だけで走る（Windows の CI の `cargo test`）。
    #[cfg(windows)]
    #[test]
    fn norm_key_like_ntpath() {
        let table: &[(&str, &str)] = &[
            ("C:/A//B/./c", "c:\\a\\b\\c"),
            ("C:\\Nowhere\\Dir\\A.RNE", "c:\\nowhere\\dir\\a.rne"),
            ("D:\\X\\..\\Y\\Z.RNE", "d:\\y\\z.rne"),
            ("\\\\SRV\\Share\\Dir\\F.RNE", "\\\\srv\\share\\dir\\f.rne"),
        ];
        for (p, want) in table {
            assert_eq!(norm_key(p), *want, "{p:?}");
        }
    }
}
