//! PC ごとに実体が変わる場所の決まり（lib/navi_paths.py・navi_release.py の置き場の決め方と同じ答え。2.16.0 で移した）。
//!
//! 窓（desktop/src/release.rs・locate.rs）もここを使う（置き場・入れたかの見分けを2か所で持たない）。
//! Python の Path・os.path と同じ字になるよう、道の書き方（区切り・`.`・末尾の区切り）と、`resolve()`（在る所までは
//! 実体へ・無い所は字のまま）をここで真似る。Windows と Linux（手元の試験）で同じ決まりを、それぞれの OS の流儀で。

use crate::pyish;
use serde_json::{json, Map, Value};
use std::path::{Component, Path, PathBuf};

pub const CONFIG_KEY: &str = "update_dir";
pub const LOCAL: &str = "local.json";
pub const MIRROR: &str = "update.json";
pub const SEED: &str = "install.json";
pub const DATA_KEY: &str = "data_root";
pub const FROM_KEY: &str = "from";
pub const VERSIONS: &str = "versions";
/// 写しの中の、この PC のデータ（版の入れ替えでは触らない）
pub const DATA_DIR: &str = "data";
/// 手元のデータとして使い始めた印
pub const DATA_MARK: &str = "data.json";
pub const USERS_DIR: &str = "users";
pub const USERS_KEY: &str = "users_root";
/// デスクトップ版が、写した先（アプリのフォルダー）を覚えておくファイル。作業場所に置く。
pub const INSTALL_NOTE: &str = "install_root.txt";
pub const PC_TOKEN: &str = "<PC>";
/// 相対パスを「相対パスの基準から」と明示する書き出し
pub const EXPLICIT_RELATIVE: [&str; 4] = [".\\", "..\\", "./", "../"];
/// 人が決めたデータの基準（このときはデータの基準を置き場より先に見る）
pub const EXPLICIT_DATA: [&str; 2] = ["local", "env"];

const WINDOWS: bool = cfg!(windows);

// ==== 小さな設定ファイルと環境変数 ======================================

/// 小さな設定ファイル（JSON の辞書）を読む。BOM は外す。無い・読めない・辞書でないなら Null。
pub fn read_json(path: &Path) -> Value {
    std::fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(b.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&b)).ok())
        .filter(Value::is_object)
        .unwrap_or(Value::Null)
}

/// `str(read_json(path).get(key) or '').strip()`。
fn json_text(path: &Path, key: &str) -> String {
    pyish::strip(&pyish::text_or_empty(read_json(path).get(key))).to_string()
}

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

fn home() -> PathBuf {
    let h = if WINDOWS { env("USERPROFILE").or_else(|| env("HOME")) } else { env("HOME").or_else(|| env("USERPROFILE")) };
    PathBuf::from(h.unwrap_or_else(|| ".".into()))
}

/// `%NAME%` と `$NAME` と `~` を展開する（navi_paths.expand）。`%NAME%` は Windows 以外でも展開する。定義されていない名前はそのまま残す。
pub fn expand(value: &str) -> String {
    let raw = expand_percent(pyish::strip(value));
    let raw = expand_user(&raw);
    if WINDOWS {
        expand_vars_nt(&raw)
    } else {
        expand_vars_posix(&raw)
    }
}

/// `os.path.expandvars(os.path.expanduser(s))`（この OS の流儀。%NAME% を先に読む navi_paths.expand とは順が違う）。
pub fn expand_user_vars(s: &str) -> String {
    let raw = expand_user(s);
    if WINDOWS {
        expand_vars_nt(&raw)
    } else {
        expand_vars_posix(&raw)
    }
}

/// `%NAME%` だけを展開する（正規表現 `%([^%]+)%` と同じ当て方）。
pub fn expand_percent(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('%') {
        out.push_str(&rest[..i]);
        let tail = &rest[i + 1..];
        match tail.find('%') {
            Some(0) => {
                // "%%" は名前が空なので当たらない。1文字進めて、2つ目の % から探し直す
                out.push('%');
                rest = tail;
            }
            Some(j) => {
                let name = &tail[..j];
                match env(name) {
                    Some(v) => out.push_str(&v),
                    None => out.push_str(&rest[i..i + j + 2]),
                }
                rest = &tail[j + 1..];
            }
            None => {
                out.push_str(&rest[i..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

/// os.path.expanduser。先頭の `~` と、その直後が区切りか終わりのとき。`~名前` は Windows だけ（ホームの隣の名前のフォルダー）。
/// `os.path.expanduser`（この OS の流儀）。
pub fn expand_user(s: &str) -> String {
    if WINDOWS {
        return expand_user_nt(s, &real_env);
    }
    let Some(rest) = s.strip_prefix('~') else { return s.to_string() };
    if !(rest.is_empty() || rest.starts_with('/')) {
        return s.to_string(); // ~名前（posix は利用者の一覧を引く。ここでは使わないので変えない）
    }
    let Some(h) = env("HOME") else { return s.to_string() };
    let h = if h != "/" { h.trim_end_matches('/').to_string() } else { h };
    let joined = format!("{h}{rest}");
    if joined.is_empty() {
        "/".into()
    } else {
        joined
    }
}

/// ntpath.expanduser（Python 3.12）。ホームは USERPROFILE、無ければ HOMEDRIVE＋HOMEPATH。
/// `~名前` は、名前がいまの利用者（USERNAME）と違えば、ホームの最後の段をその名前に替える（ホームの最後の段がいまの利用者のときだけ）。
/// OS によらずコンパイルする（Linux の試験でも Python の ntpath と比べられるように）。
pub fn expand_user_nt(s: &str, env: Env) -> String {
    let Some(rest) = s.strip_prefix('~') else { return s.to_string() };
    let n = rest.find(['\\', '/']).unwrap_or(rest.len());
    let home = match env("USERPROFILE") {
        Some(h) => h,
        None => match (env("HOMEPATH"), env("HOMEDRIVE")) {
            (Some(p), d) => format!("{}{p}", d.unwrap_or_default()),
            (None, _) => return s.to_string(),
        },
    };
    let mut home = home;
    if n != 0 {
        let target = &rest[..n];
        let current = env("USERNAME");
        if current.as_deref() != Some(target) {
            let (head, base) = split_nt(&home);
            if current.as_deref() != Some(base.as_str()) {
                return s.to_string();
            }
            home = join_nt(&head, target);
        }
    }
    format!("{home}{}", &rest[n..])
}

/// ntpath.split（最後の段と、その前）。前は末尾の区切りを外す（根は残す）。
fn split_nt(p: &str) -> (String, String) {
    let p = p.replace('/', "\\");
    let (root, tail) = split_root_nt(&p);
    let tail = tail.to_string();
    let i = tail.rfind('\\').map(|i| i + 1).unwrap_or(0);
    let (head, base) = (tail[..i].trim_end_matches('\\').to_string(), tail[i..].to_string());
    (format!("{root}{head}"), base)
}

/// ntpath.join（2つ）。
fn join_nt(a: &str, b: &str) -> String {
    if a.is_empty() || a.ends_with(['\\', '/']) || a.ends_with(':') {
        format!("{a}{b}")
    } else {
        format!("{a}\\{b}")
    }
}

/// posixpath.expandvars: `$name`・`${name}`（name は ASCII の英数字と _）。無い名前はそのまま。
fn expand_vars_posix(s: &str) -> String {
    if !s.contains('$') {
        return s.to_string();
    }
    let b: Vec<char> = s.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] != '$' {
            out.push(b[i]);
            i += 1;
            continue;
        }
        let (name, end) = if b.get(i + 1) == Some(&'{') {
            match b[i + 2..].iter().position(|&c| c == '}') {
                Some(j) => (b[i + 2..i + 2 + j].iter().collect::<String>(), i + 3 + j),
                None => (String::new(), i + 1),
            }
        } else {
            let n = b[i + 1..].iter().take_while(|c| c.is_ascii_alphanumeric() || **c == '_').count();
            (b[i + 1..i + 1 + n].iter().collect(), i + 1 + n)
        };
        match (name.is_empty(), env(&name)) {
            (false, Some(v)) => {
                out.push_str(&v);
                i = end;
            }
            _ => {
                // 当たらなければ、その $ をそのまま出して次の字から探し直す（Python と同じ）
                out.push('$');
                i += 1;
            }
        }
    }
    out
}

/// ntpath.expandvars: `'…'` の中はそのまま・`%%`→`%`・`%name%`・`$$`→`$`・`${name}`・`$name`（英数字・_・-）。
fn expand_vars_nt(s: &str) -> String {
    if !s.contains('$') && !s.contains('%') {
        return s.to_string();
    }
    let b: Vec<char> = s.chars().collect();
    let var_char = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
    let mut out = String::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        match c {
            '\'' => match b[i + 1..].iter().position(|&x| x == '\'') {
                Some(j) => {
                    out.extend(&b[i..=i + 1 + j]);
                    i += j + 2;
                }
                None => {
                    out.extend(&b[i..]);
                    i = b.len();
                }
            },
            '%' => {
                if b.get(i + 1) == Some(&'%') {
                    out.push('%');
                    i += 2;
                } else {
                    match b[i + 1..].iter().position(|&x| x == '%') {
                        Some(j) => {
                            let name: String = b[i + 1..i + 1 + j].iter().collect();
                            match env(&name) {
                                Some(v) => out.push_str(&v),
                                None => out.push_str(&format!("%{name}%")),
                            }
                            i += j + 2;
                        }
                        None => {
                            out.extend(&b[i..]);
                            i = b.len();
                        }
                    }
                }
            }
            '$' => {
                if b.get(i + 1) == Some(&'$') {
                    out.push('$');
                    i += 2;
                } else if b.get(i + 1) == Some(&'{') {
                    match b[i + 2..].iter().position(|&x| x == '}') {
                        Some(j) => {
                            let name: String = b[i + 2..i + 2 + j].iter().collect();
                            match env(&name) {
                                Some(v) => out.push_str(&v),
                                None => out.push_str(&format!("${{{name}}}")),
                            }
                            i += j + 3;
                        }
                        None => {
                            out.extend(&b[i..]);
                            i = b.len();
                        }
                    }
                } else {
                    let n = b[i + 1..].iter().take_while(|c| var_char(**c)).count();
                    let name: String = b[i + 1..i + 1 + n].iter().collect();
                    match (n, env(&name)) {
                        (0, _) => out.push('$'),
                        (_, Some(v)) => out.push_str(&v),
                        (_, None) => out.push_str(&format!("${name}")),
                    }
                    i += 1 + n;
                }
            }
            _ => {
                out.push(c);
                i += 1;
            }
        }
    }
    out
}

// ==== Python の Path と同じ字 ===========================================

/// `str(Path(s))`。区切りをそろえ（Windows は \\）、重なった区切り・`.` の段・末尾の区切りを落とす。`..` は残す。
pub fn py_path(s: &str) -> String {
    if WINDOWS {
        py_path_nt(s)
    } else {
        py_path_posix(s)
    }
}

fn py_path_posix(s: &str) -> String {
    if s.is_empty() {
        return ".".into();
    }
    let lead = if s.starts_with("//") && !s.starts_with("///") {
        "//"
    } else if s.starts_with('/') {
        "/"
    } else {
        ""
    };
    let body = s.split('/').filter(|x| !x.is_empty() && *x != ".").collect::<Vec<_>>().join("/");
    if lead.is_empty() && body.is_empty() {
        ".".into()
    } else {
        format!("{lead}{body}")
    }
}

/// `str(PureWindowsPath(s))`。OS によらずコンパイルする（Linux の試験でも Python の PureWindowsPath と比べられるように）。
pub fn py_path_nt(s: &str) -> String {
    if s.is_empty() {
        return ".".into();
    }
    let s = s.replace('/', "\\");
    let (prefix, rest) = split_root_nt(&s);
    let body = rest.split('\\').filter(|x| !x.is_empty() && *x != ".").collect::<Vec<_>>().join("\\");
    if prefix.is_empty() && body.is_empty() {
        ".".into()
    } else {
        format!("{prefix}{body}")
    }
}

/// Windows の道を（ドライブ＋根, 残り）に分ける（Python 3.12 の ntpath.splitroot と、pathlib が UNC の共有に根を足す決まり）。
/// 例: `C:\\x` → (`C:\\`, x)・`C:x` → (`C:`, x)・`\\\\srv\\share\\x` → (`\\\\srv\\share\\`, x)・`\\x` → (`\\`, x)・`\\\\\\a` → (`\\\\\\a`, "")
fn split_root_nt(s: &str) -> (String, &str) {
    let b = s.as_bytes();
    let (drive, root, tail): (&str, &str, &str) = if b.first() == Some(&b'\\') {
        if b.get(1) == Some(&b'\\') {
            let start = if s.len() >= 8 && s.is_char_boundary(8) && s[..8].eq_ignore_ascii_case("\\\\?\\UNC\\") { 8 } else { 2 };
            match s[start..].find('\\').map(|i| i + start) {
                None => (s, "", ""),
                Some(i) => match s[i + 1..].find('\\').map(|j| j + i + 1) {
                    None => (s, "", ""),
                    Some(j) => (&s[..j], &s[j..j + 1], &s[j + 1..]),
                },
            }
        } else {
            ("", &s[..1], &s[1..])
        }
    } else if b.len() >= 2 && b[1] == b':' && s.is_char_boundary(2) {
        if b.get(2) == Some(&b'\\') {
            (&s[..2], &s[2..3], &s[3..])
        } else {
            (&s[..2], "", &s[2..])
        }
    } else {
        ("", "", s)
    };
    // pathlib: 根の無い UNC の共有（\\\\srv\\share）には根を足す（\\\\?\\UNC\\srv\\share も）
    let mut root = root.to_string();
    if root.is_empty() && drive.starts_with('\\') && !drive.ends_with('\\') {
        let parts: Vec<&str> = drive.split('\\').collect();
        if (parts.len() == 4 && !"?.".contains(parts[2])) || parts.len() == 6 {
            root = "\\".into();
        }
    }
    (format!("{drive}{root}"), tail)
}

/// `Path(s).name`（根・ドライブは名前に入らない。`.` だけなら空）。
pub fn py_name(s: &str) -> String {
    if WINDOWS {
        py_name_nt(s)
    } else {
        let p = py_path_posix(s);
        let tail = p.trim_start_matches('/');
        if tail.is_empty() || tail == "." {
            return String::new();
        }
        tail.rsplit('/').next().unwrap_or("").to_string()
    }
}

/// `PureWindowsPath(s).name`（OS によらずコンパイルする）。
pub fn py_name_nt(s: &str) -> String {
    let p = py_path_nt(s);
    let (root, rest) = split_root_nt(&p);
    if rest.is_empty() || (root.is_empty() && rest == ".") {
        return String::new();
    }
    rest.rsplit('\\').next().unwrap_or("").to_string()
}

/// 名前の拡張子（`Path.suffix`。最後の . から。先頭の . と末尾の . は拡張子にしない）。
pub fn name_suffix(name: &str) -> &str {
    match name.rfind('.') {
        Some(i) if i > 0 && i + 1 < name.len() => &name[i..],
        _ => "",
    }
}

/// 名前から拡張子を除いた物（`Path.stem`）。
pub fn name_stem(name: &str) -> &str {
    &name[..name.len() - name_suffix(name).len()]
}

/// `Path(s).stem`。
pub fn py_stem(s: &str) -> String {
    name_stem(&py_name(s)).to_string()
}

/// `Path(s).suffix`。
pub fn py_suffix(s: &str) -> String {
    name_suffix(&py_name(s)).to_string()
}

fn sep() -> char {
    if WINDOWS {
        '\\'
    } else {
        '/'
    }
}

/// 道の字を比べる（Windows は大文字小文字を区別しない・Python の Path の == と同じ）。
pub fn same_text(a: &str, b: &str) -> bool {
    if WINDOWS {
        a.to_lowercase() == b.to_lowercase()
    } else {
        a == b
    }
}

/// `Path(a) / b`。b が絶対なら b。Windows で b が根だけ（`\x`）なら a のドライブに付け、別のドライブ（`D:x`）なら b。
pub fn join(a: &str, b: &str) -> String {
    let bp = py_path(b);
    if b.is_empty() {
        return py_path(a);
    }
    if a.is_empty() || a == "." {
        return bp;
    }
    if WINDOWS {
        let (root_b, rest_b) = split_root_nt(&bp);
        if root_b.len() > 1 && root_b.ends_with('\\') {
            return bp; // ドライブか UNC の付いた絶対
        }
        let (root_a, _) = split_root_nt(a);
        if root_b == "\\" {
            return py_path(&format!("{}\\{rest_b}", root_a.trim_end_matches('\\')));
        }
        if !root_b.is_empty() {
            // C:x（ドライブだけ）。同じドライブなら a に付け、違えば b
            if !same_text(&root_b, root_a.trim_end_matches('\\')) {
                return bp;
            }
            return py_path(&format!("{a}\\{rest_b}"));
        }
        return py_path(&format!("{a}\\{bp}"));
    }
    if bp.starts_with('/') {
        return bp;
    }
    py_path(&format!("{a}/{bp}"))
}

/// Path.is_absolute()（Windows は根とドライブの両方が要る。`\x` は絶対ではない）。
pub fn is_absolute(p: &str) -> bool {
    if WINDOWS {
        is_absolute_nt(p)
    } else {
        p.starts_with('/')
    }
}

/// Windows の `Path(p).is_absolute()`。pathlib は `/` を `\` にそろえてから根を見る（`D:/data/a.csv` も `//srv/share/a` も絶対）。
pub(crate) fn is_absolute_nt(p: &str) -> bool {
    let (root, _) = split_root_nt(&p.replace('/', "\\"));
    root.len() > 1 && root.ends_with('\\')
}

/// os.path.abspath（いまのフォルダーに付けて、字のまま正規化する。`..` も字で畳む）。
fn abspath(p: &str) -> String {
    let full = if is_absolute(p) {
        p.to_string()
    } else {
        let cwd = std::env::current_dir().map(|c| c.to_string_lossy().into_owned()).unwrap_or_else(|_| ".".into());
        if WINDOWS && p.starts_with('\\') && !p.starts_with("\\\\") {
            let (root, _) = split_root_nt(&cwd);
            format!("{}{}", root.trim_end_matches('\\'), p)
        } else {
            format!("{cwd}{}{p}", sep())
        }
    };
    normpath(&full)
}

/// os.path.normpath（`..` を字で畳む）。
pub fn normpath(p: &str) -> String {
    let p = py_path(p);
    let (root, rest) = if WINDOWS {
        let (r, rest) = split_root_nt(&p);
        (r, rest.to_string())
    } else if let Some(r) = p.strip_prefix("//") {
        ("//".into(), r.to_string())
    } else if let Some(r) = p.strip_prefix('/') {
        ("/".into(), r.to_string())
    } else {
        (String::new(), p.clone())
    };
    let mut out: Vec<&str> = Vec::new();
    for part in rest.split(sep()).filter(|x| !x.is_empty() && *x != ".") {
        if part == ".." {
            if out.last().is_some_and(|x| *x != "..") {
                out.pop();
                continue;
            }
            if root.ends_with(sep()) {
                continue; // 根より上へは行かない
            }
        }
        out.push(part);
    }
    let body = out.join(&sep().to_string());
    if root.is_empty() && body.is_empty() {
        ".".into()
    } else {
        format!("{root}{body}")
    }
}

/// OS が答える実体の道（Windows は \\?\ を外す。UNC は \\?\UNC\ → \\）。
fn canonical(p: &Path) -> Option<String> {
    let c = std::fs::canonicalize(p).ok()?.to_string_lossy().into_owned();
    Some(if let Some(rest) = c.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = c.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        c
    })
}

/// `Path(p).resolve()`（strict でない）。Windows は先に字で畳み、在る所までを実体へ直して、残りを付ける。
/// Linux は段ごとに、在る段は実体へ（リンクをたどる）、無い段からは字のまま。
pub fn resolve(p: &str) -> String {
    if WINDOWS {
        let full = abspath(p);
        let mut head = full.clone();
        let mut tail: Vec<String> = Vec::new();
        loop {
            if let Some(c) = canonical(Path::new(&head)) {
                let mut out = c;
                for t in tail.iter().rev() {
                    out = format!("{}\\{}", out.trim_end_matches('\\'), t);
                }
                return out;
            }
            let (root, rest) = split_root_nt(&head);
            if rest.is_empty() {
                return full;
            }
            match rest.rfind('\\') {
                Some(i) => {
                    tail.push(rest[i + 1..].to_string());
                    head = format!("{root}{}", &rest[..i]);
                }
                None => {
                    tail.push(rest.to_string());
                    head = root;
                }
            }
        }
    } else {
        let start = if p.starts_with('/') { PathBuf::from("/") } else { std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/")) };
        let mut cur = start;
        for comp in Path::new(&py_path(p)).components() {
            match comp {
                Component::RootDir | Component::Prefix(_) | Component::CurDir => {}
                Component::ParentDir => {
                    cur.pop();
                }
                Component::Normal(n) => {
                    cur.push(n);
                    // リンクなら実体へ（無い段・壊れたリンクは字のまま。Python の realpath と同じ）
                    if std::fs::symlink_metadata(&cur).is_ok_and(|m| m.file_type().is_symlink()) {
                        if let Ok(c) = std::fs::canonicalize(&cur) {
                            cur = c;
                        }
                    }
                }
            }
        }
        cur.to_string_lossy().into_owned()
    }
}

/// os.path.relpath(target, start)。別のドライブ・別の UNC の共有なら None（Python は ValueError）。
pub fn relpath(target: &str, start: &str) -> Option<String> {
    let (t, s) = (abspath(target), abspath(start));
    let split = |p: &str| -> (String, Vec<String>) {
        if WINDOWS {
            let (root, rest) = split_root_nt(p);
            (root, rest.split('\\').filter(|x| !x.is_empty()).map(String::from).collect())
        } else {
            ("/".into(), p.split('/').filter(|x| !x.is_empty()).map(String::from).collect())
        }
    };
    let (tr, tp) = split(&t);
    let (sr, sp) = split(&s);
    if !same_text(&tr, &sr) {
        return None;
    }
    let common = tp.iter().zip(sp.iter()).take_while(|(a, b)| same_text(a, b)).count();
    let mut parts: Vec<String> = std::iter::repeat_n("..".to_string(), sp.len() - common).collect();
    parts.extend(tp[common..].iter().cloned());
    Some(if parts.is_empty() { ".".into() } else { parts.join(&sep().to_string()) })
}

/// `Path(path).relative_to(root)`（どちらも resolve 済みの字）。外なら None。
fn relative_to(path: &str, root: &str) -> Option<String> {
    let (p, r) = (py_path(path), py_path(root));
    let s = sep();
    if same_text(&p, &r) {
        return Some(".".into());
    }
    let r2 = if r.ends_with(s) { r.clone() } else { format!("{r}{s}") };
    if p.len() > r2.len() && same_text(&p[..r2.len()], &r2) {
        Some(p[r2.len()..].to_string())
    } else {
        None
    }
}

fn exists(p: &str) -> bool {
    Path::new(p).exists()
}

// ==== 置き場（navi_release.dir_choice・place_root） ======================

/// 版の字として使えるか（数字で始まり、英数字・点・ハイフンだけ・41字まで）。道に混ぜる前に確かめる。
pub fn safe_version(v: &str) -> bool {
    !v.is_empty()
        && v.len() <= 41
        && v.starts_with(|c: char| c.is_ascii_digit())
        && v.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
}

/// 配布の置き場から写したアプリか（窓が `config\install.json` を書く）。
pub fn installed(app_root: &Path) -> bool {
    app_root.join("config").join(SEED).is_file()
}

/// 置き場として渡された場所を、`versions` が直下に並ぶ置き場の根へ直す（navi_release.release_root）。
/// `…\versions` → その親、`…\versions\<版>` → 2つ上。それ以外はそのまま。
pub fn release_root(p: &Path) -> PathBuf {
    // 親が空（相対の `versions` だけ）なら、Python の Path と同じく `.` とみなす
    let parent = |q: &Path| q.parent().map(|u| if u.as_os_str().is_empty() { PathBuf::from(".") } else { u.to_path_buf() });
    let named = |q: &Path, s: &str| q.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.eq_ignore_ascii_case(s));
    if named(p, VERSIONS) {
        if let Some(up) = parent(p) {
            return up;
        }
    }
    if let (Some(name), Some(up)) = (p.file_name().and_then(|n| n.to_str()), parent(p)) {
        if safe_version(name) && named(&up, VERSIONS) {
            if let Some(root) = parent(&up) {
                return root;
            }
        }
    }
    p.to_path_buf()
}

/// `release_root` が道を直したときの理由（直さなければ空）（navi_release.release_root の第 2 の値）。
pub fn release_root_note(p: &Path) -> String {
    let parent = |q: &Path| q.parent().map(|u| if u.as_os_str().is_empty() { PathBuf::from(".") } else { u.to_path_buf() });
    let name_of = |q: &Path| q.file_name().map(|n| n.to_string_lossy().into_owned());
    let named = |q: &Path, s: &str| name_of(q).is_some_and(|n| n.eq_ignore_ascii_case(s));
    if named(p, VERSIONS) {
        if let (Some(n), Some(up)) = (name_of(p), parent(p)) {
            return format!("「{n}」フォルダーそのものではなく、その親（{}）を置き場にします", py_path(&up.to_string_lossy()));
        }
    }
    if let (Some(name), Some(up)) = (name_of(p), parent(p)) {
        if safe_version(&name) && named(&up, VERSIONS) {
            if let (Some(root), Some(vn)) = (parent(&up), name_of(&up)) {
                return format!(
                    "版のフォルダー（{vn}\\{name}）の中ではなく、2つ上（{}）を置き場にします",
                    py_path(&root.to_string_lossy())
                );
            }
        }
    }
    String::new()
}

/// 置き場と出どころ。`config\local.json`（この PC だけの上書き）→ 共有の設定（`shared`。None なら控えの `config\update.json`）→
/// `config\install.json` の `from`（この PC を入れた元）→ アプリのフォルダー（navi_release.dir_choice・place_root）。
pub fn update_dir_with(app_root: &Path, shared: Option<&str>) -> (PathBuf, &'static str) {
    let (raw, source) = raw_update_dir_with(app_root, shared);
    (release_root(&raw), source)
}

/// `update_dir_with` の、置き場の根へ直す前の道（navi_release._raw_dir_choice）。直した理由を出すのに使う。
pub fn raw_update_dir_with(app_root: &Path, shared: Option<&str>) -> (PathBuf, &'static str) {
    let conf = app_root.join("config");
    let local = json_text(&conf.join(LOCAL), CONFIG_KEY);
    if !local.is_empty() {
        return (PathBuf::from(py_path(&expand(&local))), "local");
    }
    let shared = match shared {
        Some(s) => pyish::strip(s).to_string(),
        None => json_text(&conf.join(MIRROR), CONFIG_KEY),
    };
    if !shared.is_empty() {
        return (PathBuf::from(py_path(&expand(&shared))), "shared");
    }
    let origin = json_text(&conf.join(SEED), FROM_KEY);
    if !origin.is_empty() {
        return (PathBuf::from(py_path(&expand(&origin))), "install");
    }
    (app_root.to_path_buf(), "app")
}

/// この PC が使う配布の置き場。
pub struct Place {
    pub dir: PathBuf,
    pub source: &'static str,
    /// 指していた場所を置き場の根へ直したときの説明（直していなければ空）
    pub note: String,
    /// 設定が、この PC で確かめていない別の置き場を指しているときの、その場所
    pub asked: Option<PathBuf>,
}

/// 同じ場所か（Windows は大文字小文字・区切りの向きを問わない）。
fn same_place(a: &Path, b: &Path) -> bool {
    let key = |p: &Path| {
        let s = py_path(&p.to_string_lossy());
        if cfg!(windows) {
            s.to_lowercase()
        } else {
            s
        }
    };
    key(a) == key(b)
}

/// 配布の置き場を決める。置き場からは exe を写して動かすので、設定（共有のフォルダーにあり、ほかの人が書けることがある）だけを
/// 根拠に置き場を移さない。設定がこの PC の控え（`config\update.json`。「置き場を変える」を押したときに書く）や入れた元と違う場所を
/// 指していたら、いまの置き場のまま、`asked` に入れて利用者に確かめる。設定が空なら、入れた元へ戻るだけなので確かめない。
pub fn place(app_root: &Path, setting: &str) -> Place {
    let of = |shared: Option<&str>| {
        let (raw, source) = raw_update_dir_with(app_root, shared);
        (release_root(&raw), source, release_root_note(&raw))
    };
    let (dir, source, note) = of(Some(setting));
    if source == "shared" {
        let known = of(None);
        if !same_place(&dir, &known.0) {
            return Place { dir: known.0, source: known.1, note: known.2, asked: Some(dir) };
        }
    }
    Place { dir, source, note, asked: None }
}

/// 置き場と出どころ（共有の設定は控えの `config\update.json` から）。窓が Python を起こす前にも使う。
pub fn update_dir(app_root: &Path) -> (PathBuf, &'static str) {
    update_dir_with(app_root, None)
}

// ==== このPC・データの基準・ユーザーごとのデータ ========================

/// この PC の作業場所（NAVI_LOCAL_ROOT、無ければ %LOCALAPPDATA%\DataRelay、無ければ %TEMP%・ホーム）。
pub fn local_root() -> PathBuf {
    if let Some(p) = std::env::var_os("NAVI_LOCAL_ROOT") {
        return PathBuf::from(p);
    }
    let base = std::env::var_os("LOCALAPPDATA").or_else(|| std::env::var_os("TEMP")).map(PathBuf::from).unwrap_or_else(home);
    base.join("DataRelay")
}

/// デスクトップ版の窓が、動いているあいだ持つ錠。
pub fn window_lock(local_root: &Path) -> PathBuf {
    local_root.join("runtime").join("window.lock")
}

/// 環境の読み口（試験で差し替える。Python の data_root(…, env=…) と同じ）。
pub type Env<'a> = &'a dyn Fn(&str) -> Option<String>;

/// 本物の環境変数。
pub fn real_env(name: &str) -> Option<String> {
    env(name)
}

/// Windows のログオン名（フォルダー名に使えない字は _ に）。分からなければ空。
pub fn logon_name(env: Env) -> String {
    let raw = env("USERNAME").filter(|v| !v.is_empty()).or_else(|| env("USER")).unwrap_or_default();
    let raw = pyish::strip(&raw);
    let mut out = String::new();
    let mut in_bad = false;
    for c in raw.chars() {
        if "\\/:*?\"<>|".contains(c) {
            if !in_bad {
                out.push('_');
            }
            in_bad = true;
        } else {
            out.push(c);
            in_bad = false;
        }
    }
    out.trim_matches(|c| c == '.' || c == ' ').to_string()
}

/// ユーザーごとのデータを置くフォルダー。置き場の `config\install.json` の users_root、無ければ `<置き場>\users`。
pub fn users_root(place: &Path) -> PathBuf {
    let value = json_text(&place.join("config").join(SEED), USERS_KEY);
    if value.is_empty() {
        PathBuf::from(join(&place.to_string_lossy(), USERS_DIR))
    } else {
        PathBuf::from(py_path(&expand(&value)))
    }
}

/// このユーザーのデータのフォルダー。置き場が届かない・ログオン名が分からないなら None。
pub fn user_dir(place: Option<&Path>, env: Env) -> Option<PathBuf> {
    let name = logon_name(env);
    let place = place.filter(|p| !p.as_os_str().is_empty())?;
    if name.is_empty() || !place.is_dir() {
        return None;
    }
    Some(PathBuf::from(join(&users_root(place).to_string_lossy(), &name)))
}

/// データの基準と出どころ（env／local／user／pc／install／app）。navi_paths.data_root と同じ決める順。
pub fn data_root(base: &Path, env: Env, place: Option<&Path>) -> (PathBuf, &'static str) {
    let b = base.to_string_lossy();
    if let Some(v) = env("NAVI_DATA_ROOT").filter(|v| !pyish::strip(v).is_empty()) {
        return (PathBuf::from(py_path(&expand(&v))), "env");
    }
    let conf = base.join("config");
    let value = json_text(&conf.join(LOCAL), DATA_KEY);
    if !value.is_empty() {
        return (PathBuf::from(py_path(&expand(&value))), "local");
    }
    if conf.join(SEED).is_file() {
        let mine = PathBuf::from(join(&b, DATA_DIR));
        let seed = json_text(&conf.join(SEED), DATA_KEY);
        if let Some(you) = user_dir(place, env) {
            if you.join(DATA_MARK).is_file() || !(mine.join(DATA_MARK).is_file() || !seed.is_empty()) {
                return (you, "user");
            }
        }
        if mine.join(DATA_MARK).is_file() {
            return (mine, "pc");
        }
        if !seed.is_empty() {
            return (PathBuf::from(py_path(&expand(&seed))), "install");
        }
        return (mine, "pc");
    }
    (PathBuf::from(py_path(&b)), "app")
}

/// 書き方の種類。'empty'・'pc'（<PC>\…）・'env'（%NAME%・~・$ で始まる）・'unc'（\\サーバー\…）・'abs'（C:\… ／ / ／ \…）・'rel'。
pub fn path_kind(value: &str) -> &'static str {
    let raw = pyish::strip(value);
    if raw.is_empty() {
        return "empty";
    }
    if raw.starts_with(PC_TOKEN) {
        return "pc";
    }
    let starts_env = raw.starts_with('~') || raw.starts_with('$') || (raw.starts_with('%') && raw[1..].find('%').is_some_and(|j| j > 0));
    if starts_env {
        return "env";
    }
    if raw.starts_with("\\\\") {
        return "unc";
    }
    let b = raw.as_bytes();
    let drive = b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/');
    if drive || raw.starts_with('/') || raw.starts_with('\\') {
        return "abs";
    }
    "rel"
}

/// 利用者プロファイルの根（C:\Users\<誰か>）。無ければ None。
fn profile_root(p: &str) -> Option<String> {
    let parts: Vec<&str> = p.split(['\\', '/']).filter(|x| !x.is_empty()).collect();
    for (i, x) in parts.iter().enumerate() {
        if ["users", "ユーザー", "documents and settings"].contains(&x.to_lowercase().as_str()) && i + 1 < parts.len() {
            return Some(parts[..i + 2].join("\\"));
        }
    }
    None
}

/// 自分のプロファイルの下を指すパスを %USERPROFILE%\… へ直す（共有の設定・新しい PC へ渡す値に書く前に通す）。
pub fn portable(value: &str, home_dir: Option<&Path>) -> String {
    let raw = pyish::strip(value);
    if raw.is_empty() || raw.starts_with('%') {
        return raw.to_string();
    }
    let h = home_dir.map(Path::to_path_buf).unwrap_or_else(home);
    let hs = h.to_string_lossy();
    let mine = profile_root(&hs).unwrap_or_else(|| hs.split(['\\', '/']).filter(|x| !x.is_empty()).collect::<Vec<_>>().join("\\"));
    let Some(root) = profile_root(raw) else { return raw.to_string() };
    if root.to_lowercase() != mine.to_lowercase() {
        return raw.to_string();
    }
    let parts: Vec<&str> = raw.split(['\\', '/']).filter(|x| !x.is_empty()).collect();
    let n = root.split('\\').count();
    std::iter::once("%USERPROFILE%").chain(parts[n..].iter().copied()).collect::<Vec<_>>().join("\\")
}

// ==== 相対パスの基準と、道の読み方（navi_paths.setup・set_place のあと） ====

/// 基準になる場所。Python の navi_paths の DATA_ROOT・LOCAL_ROOT・PROGRAM_ROOT・DATA_SOURCE・PLACE_ROOT に当たる。
#[derive(Debug, Clone)]
pub struct Bases {
    pub data_root: String,
    pub data_source: String,
    pub local_root: String,
    pub program_root: String,
    pub place: Option<String>,
}

/// 画面・知らせの言葉（navi_paths.BASE_LABEL）。
pub fn base_label(key: &str) -> &'static str {
    match key {
        "place" => "置き場",
        "data" => "データの基準",
        "app" => "アプリの場所",
        "local" => "このPC",
        _ => "",
    }
}

impl Bases {
    /// 相対パスを読む基準の順（先頭が主）。同じ場所は1度だけ。
    pub fn rel_bases(&self) -> Vec<String> {
        let (d, p) = (Some(self.data_root.clone()), Some(self.program_root.clone()));
        let order: Vec<Option<String>> = if EXPLICIT_DATA.contains(&self.data_source.as_str()) {
            vec![d, p]
        } else if self.place.is_some() {
            vec![self.place.clone(), d, p]
        } else if self.data_source == "install" {
            vec![p, d]
        } else {
            vec![d, p]
        };
        let mut out: Vec<String> = Vec::new();
        for x in order.into_iter().flatten() {
            if !out.iter().any(|o| same_text(o, &x)) {
                out.push(x);
            }
        }
        if out.is_empty() {
            out.push(self.data_root.clone());
        }
        out
    }

    pub fn rel_root(&self) -> String {
        self.rel_bases().remove(0)
    }

    /// 相対の道を基準の順に探す。→ (使う道, 見つかった基準の番号, 探した道)。どこにも無ければ主な基準の道。
    fn search(&self, p: &str) -> (String, usize, Vec<String>) {
        let tried: Vec<String> = self.rel_bases().iter().map(|b| resolve(&join(b, p))).collect();
        for (i, x) in tried.iter().enumerate() {
            if exists(x) {
                return (x.clone(), i, tried);
            }
        }
        (tried[0].clone(), 0, tried)
    }

    /// 設定の道を読む（navi_paths.resolve_path）。`base` を渡したときは、その基準だけを見る。`value` が None なら基準そのもの。
    pub fn resolve_path(&self, value: Option<&str>, base: Option<&str>) -> String {
        let default = base.is_none();
        let base = base.map(String::from).unwrap_or_else(|| self.rel_root());
        let Some(value) = value else { return base };
        let raw = pyish::strip(value);
        if let Some(rest) = raw.strip_prefix(PC_TOKEN) {
            let rest = pyish::strip(rest).trim_start_matches(['\\', '/']);
            return if rest.is_empty() { self.local_root.clone() } else { join(&self.local_root, rest) };
        }
        let mut raw = expand(raw);
        if raw.starts_with("\\\\") {
            return py_path(&raw);
        }
        if !WINDOWS {
            raw = raw.replace('\\', "/");
        }
        let p = py_path(&raw);
        if is_absolute(&p) || raw.starts_with('\\') {
            return p;
        }
        if !default {
            return resolve(&join(&base, &p));
        }
        self.search(&p).0
    }

    /// 基準の場所の名前（同じ場所なら置き場を先に名乗る）。
    fn base_key(&self, root: &str) -> &'static str {
        let r = resolve(root);
        for (key, x) in [("place", self.place.clone()), ("data", Some(self.data_root.clone())), ("app", Some(self.program_root.clone()))] {
            if let Some(x) = x {
                if same_text(&resolve(&x), &r) {
                    return key;
                }
            }
        }
        "place"
    }

    fn tail(&self, path: &str, root: &str) -> String {
        match relative_to(&resolve(path), &resolve(root)) {
            Some(rel) if rel == "." => "\\".into(),
            Some(rel) => format!("\\{}", rel.replace('/', "\\")),
            None => path.to_string(),
        }
    }

    /// 設定値が、どこの物を指すのか（navi_paths.locate）。`folder` を渡すと、名前だけの指定はそのフォルダーの中として読む。
    /// missing_message（ファイルが見つからないときの知らせ。探した場所を、先に見た順にすべて並べる）。
    pub fn missing_message(&self, what: &str, value: &str, folder: Option<&str>) -> String {
        let at = if folder.is_some() { self.resolve_in(value, folder) } else { self.resolve_path(Some(value), None) };
        if let Err(why) = crate::fence::check(&at) {
            return format!("{what}を開けません。{why}");
        }
        let d = self.locate(value, folder);
        let list = |k: &str| {
            d[k].as_array().map(|a| a.iter().map(|x| x.as_str().unwrap_or("").to_string()).collect::<Vec<String>>()).unwrap_or_default()
        };
        let (tried, from) = (list("tried"), list("tried_from"));
        let where_: Vec<String> =
            tried.iter().zip(from.iter()).map(|(x, lb)| if lb.is_empty() { x.clone() } else { format!("{lb} {x}") }).collect();
        if where_.len() <= 1 {
            return format!("{what}が見つかりません: {}", where_.first().cloned().unwrap_or_else(|| value.to_string()));
        }
        format!("{what}が見つかりません（設定: {}）。探した順: {}", pyish::strip(value), where_.join(" → "))
    }

    pub fn locate(&self, value: &str, folder: Option<&str>) -> Map<String, Value> {
        let mut out = self.locate_raw(value, folder);
        let label = base_label(out["base"].as_str().unwrap_or(""));
        let primary = base_label(out["primary"].as_str().unwrap_or(""));
        let fell = out["fell"].as_bool().unwrap_or(false);
        out.insert("label".into(), json!(label));
        out.insert("primary_label".into(), json!(primary));
        out.insert("note".into(), json!(if fell { format!("{primary}に無いので、{label}の物を使っています") } else { String::new() }));
        out
    }

    fn locate_raw(&self, value: &str, folder: Option<&str>) -> Map<String, Value> {
        let raw = pyish::strip(value);
        let kind = path_kind(raw);
        let mut out = Map::new();
        out.insert("kind".into(), json!(kind));
        out.insert("resolved".into(), json!(""));
        out.insert("exists".into(), json!(false));
        out.insert("base".into(), json!(""));
        out.insert("rest".into(), json!(""));
        out.insert("primary".into(), json!(self.base_key(&self.rel_root())));
        out.insert("fell".into(), json!(false));
        out.insert("tried".into(), json!([]));
        out.insert("tried_from".into(), json!([]));
        if kind == "empty" {
            return out;
        }
        if let (Some(folder), "rel") = (folder, kind) {
            if !EXPLICIT_RELATIVE.iter().any(|x| raw.starts_with(x)) {
                let inner = self.locate(folder, None);
                let root = inner["resolved"].as_str().unwrap_or("").to_string();
                let real = self.resolve_path(Some(raw), Some(if root.is_empty() { "." } else { &root }));
                let ib = inner["base"].as_str().unwrap_or("").to_string();
                let rest = if ib.is_empty() {
                    String::new()
                } else {
                    format!("{}\\{}", inner["rest"].as_str().unwrap_or("").trim_end_matches('\\'), raw.replace('/', "\\"))
                };
                out.insert("exists".into(), json!(exists(&real)));
                out.insert("resolved".into(), json!(real));
                out.insert("base".into(), json!(ib));
                out.insert("fell".into(), inner["fell"].clone());
                out.insert("tried".into(), json!([real]));
                out.insert("tried_from".into(), json!([base_label(&ib)]));
                out.insert("rest".into(), json!(rest));
                return out;
            }
        }
        if kind == "rel" {
            let e = expand(raw);
            let p = py_path(&if WINDOWS { e } else { e.replace('\\', "/") });
            let (got, i, tried) = self.search(&p);
            let bases = self.rel_bases();
            let key = self.base_key(&bases[i]);
            out.insert("resolved".into(), json!(got));
            out.insert("exists".into(), json!(exists(&got)));
            out.insert("base".into(), json!(key));
            out.insert("rest".into(), json!(self.tail(&got, &bases[i])));
            out.insert("fell".into(), json!(i > 0));
            out.insert("tried".into(), json!(tried));
            out.insert("tried_from".into(), json!(bases.iter().map(|b| base_label(self.base_key(b))).collect::<Vec<_>>()));
            return out;
        }
        let real = self.resolve_path(Some(raw), None);
        out.insert("resolved".into(), json!(real));
        out.insert("exists".into(), json!(exists(&real)));
        out.insert("tried".into(), json!([real]));
        out.insert("tried_from".into(), json!([""]));
        if kind == "pc" {
            out.insert("base".into(), json!("local"));
            out.insert("rest".into(), json!(self.tail(&real, &self.local_root)));
            out.insert("tried_from".into(), json!([base_label("local")]));
        }
        out
    }

    /// ファイルの指定を読む（RNE・テキスト・結合で同じ決まり。navi_paths.resolve_in）。
    pub fn resolve_in(&self, value: &str, folder: Option<&str>) -> String {
        let root = self.resolve_path(folder, None);
        let raw = expand(value);
        if raw.is_empty() {
            return root;
        }
        if EXPLICIT_RELATIVE.iter().any(|x| raw.starts_with(x)) {
            return self.resolve_path(Some(&raw), None);
        }
        self.resolve_path(Some(&raw), Some(&root))
    }

    /// 絶対パスを、相対パスの基準からの書き方（.\… ／ ..\…）へ直す。読み直して同じ物に着くときだけ。直せなければ None。
    pub fn to_relative(&self, path: &str, inside_only: bool) -> Option<String> {
        let root = resolve(&self.rel_root());
        let target = resolve(path);
        let rel = relpath(&target, &root)?.replace('/', "\\");
        let text = if rel.starts_with("..") {
            if inside_only {
                return None;
            }
            rel
        } else {
            format!(".\\{rel}")
        };
        same_text(&resolve(&self.resolve_path(Some(&text), None)), &target).then_some(text)
    }
}

/// socket.gethostname（このPCの名前）。Windows は GetComputerNameExW(ComputerNamePhysicalDnsHostname)、Linux は uname の nodename。
/// 読めなければ None（呼ぶ側が理由を返す）。
pub fn host_name() -> Option<String> {
    #[cfg(windows)]
    {
        computer_name(windows_sys::Win32::System::SystemInformation::ComputerNamePhysicalDnsHostname)
    }
    #[cfg(not(windows))]
    {
        std::fs::read_to_string("/proc/sys/kernel/hostname").ok().map(|s| s.trim_end_matches('\n').to_string()).filter(|s| !s.is_empty())
    }
}

/// この PC の、所属（ドメイン）まで付けた名前。所属が無ければ host_name と同じ。Windows のほかでは None。
pub fn host_full_name() -> Option<String> {
    #[cfg(windows)]
    {
        computer_name(windows_sys::Win32::System::SystemInformation::ComputerNamePhysicalDnsFullyQualified)
    }
    #[cfg(not(windows))]
    {
        None
    }
}

#[cfg(windows)]
fn computer_name(kind: windows_sys::Win32::System::SystemInformation::COMPUTER_NAME_FORMAT) -> Option<String> {
    let mut buf = vec![0u16; 1024];
    let mut n = buf.len() as u32;
    // SAFETY: buf は n 字ぶんの書ける場所。成功すれば n に書いた字の数（終わりの 0 を含まない）が入る
    let ok = unsafe { windows_sys::Win32::System::SystemInformation::GetComputerNameExW(kind, buf.as_mut_ptr(), &mut n) };
    (ok != 0).then(|| String::from_utf16(&buf[..n as usize]).ok()).flatten()
}

/// Path.home()（os.path.expanduser('~')。この OS の流儀で決まらなければ None）。
pub fn home_dir() -> Option<String> {
    let h = expand_user("~");
    (h != "~").then_some(h)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_setting_alone_does_not_move_the_release_place() {
        let t = std::env::temp_dir().join(format!("datarelay-place-{}", uuid::Uuid::new_v4().simple()));
        let conf = t.join("app/config");
        std::fs::create_dir_all(&conf).unwrap();
        let app = t.join("app");
        let write = |f: &str, k: &str, v: &str| std::fs::write(conf.join(f), json!({ k: v }).to_string()).unwrap();
        let ask = |setting: &str| {
            let p = place(&app, setting);
            (p.dir.to_string_lossy().replace('\\', "/"), p.source, p.asked.map(|a| a.to_string_lossy().replace('\\', "/")))
        };
        write(SEED, FROM_KEY, "/origin");
        assert_eq!(ask(""), ("/origin".into(), "install", None));
        assert_eq!(ask("/origin/versions"), ("/origin".into(), "shared", None), "入れた元と同じ場所なら、確かめなくてよい");
        assert_eq!(ask("/elsewhere"), ("/origin".into(), "install", Some("/elsewhere".into())), "設定だけでは移らない");
        write(MIRROR, CONFIG_KEY, "/chosen");
        assert_eq!(ask("/chosen"), ("/chosen".into(), "shared", None), "この PC で選んだ置き場");
        assert_eq!(ask("/elsewhere"), ("/chosen".into(), "shared", Some("/elsewhere".into())));
        assert_eq!(ask(""), ("/origin".into(), "install", None), "空に戻したら、入れた元へ");
        write(LOCAL, CONFIG_KEY, "/mine");
        assert_eq!(ask("/elsewhere"), ("/mine".into(), "local", None), "この PC の上書きがいちばん先");
        std::fs::remove_dir_all(&t).unwrap();
    }

    #[test]
    fn python_path_text() {
        if WINDOWS {
            assert_eq!(py_path("C:/a//b/./c/"), "C:\\a\\b\\c");
            assert_eq!(py_path("\\\\srv\\share\\x\\"), "\\\\srv\\share\\x");
            assert_eq!(py_path("C:"), "C:");
        } else {
            assert_eq!(py_path("/a//b/./c/"), "/a/b/c");
            assert_eq!(py_path("//a/b"), "//a/b", "先頭のちょうど2つの / は残す");
            assert_eq!(py_path("///a"), "/a");
            assert_eq!(py_path("a/../b"), "a/../b", ".. は残す");
        }
        assert_eq!(py_path(""), ".");
        assert_eq!(py_path("./"), ".");
    }

    #[test]
    fn release_root_like_python() {
        assert_eq!(release_root(Path::new("/s/versions")), PathBuf::from("/s"));
        assert_eq!(release_root(Path::new("/s/versions/1.98.0")), PathBuf::from("/s"));
        assert_eq!(release_root(Path::new("/s/old/1.98.0")), PathBuf::from("/s/old/1.98.0"));
        assert_eq!(release_root(Path::new("/s/versions/作業")), PathBuf::from("/s/versions/作業"));
    }

    #[test]
    fn kinds() {
        for (v, k) in [
            ("", "empty"),
            ("<PC>\\x", "pc"),
            ("%USERPROFILE%\\x", "env"),
            ("~/x", "env"),
            ("$HOME", "env"),
            ("\\\\s\\x", "unc"),
            ("C:\\x", "abs"),
            ("/x", "abs"),
            ("\\x", "abs"),
            (".\\rne", "rel"),
            ("X.RNE", "rel"),
            ("%%x", "rel"),
        ] {
            assert_eq!(path_kind(v), k, "{v}");
        }
    }

    #[test]
    fn logon_names() {
        let e = |n: &'static str| move |k: &str| (k == "USERNAME").then(|| n.to_string());
        assert_eq!(logon_name(&e("a:b??c")), "a_b_c");
        assert_eq!(logon_name(&e(" .x. ")), "x");
        assert_eq!(logon_name(&|_: &str| None), "");
    }

    /// Windows の Path(p).is_absolute()。表は、Python（PureWindowsPath）の答え。`/` で書いた道も、`\\` と同じに読む（実機の並べ比べで食い違った）。
    #[test]
    fn nt_is_absolute_reads_forward_slashes_like_pathlib() {
        let table: &[(&str, bool)] = &[
            ("a.csv", false),
            (".\\a.csv", false),
            ("..\\a.csv", false),
            ("./a.csv", false),
            ("../a.csv", false),
            ("C:\\data\\a.csv", true),
            ("D:/data/a.csv", true),
            ("\\\\srv\\share\\a.csv", true),
            ("//srv/share/a.csv", true),
            ("/abs/a.csv", false),
            ("\\a.csv", false),
            ("C:a.csv", false),
            ("~\\a.csv", false),
            ("<PC>\\a.csv", false),
            ("\"C:\\data\\a.csv\"", false),
            ("\\\\?\\C:\\data\\a.csv", true),
            ("\\\\?\\UNC\\srv\\share\\a.csv", true),
            ("file:///C:/a.csv", false),
            ("C:/", true),
            ("C:\\", true),
            ("//srv", false),
            ("//srv/share", true),
            ("\\\\srv\\share", true),
            ("//?/C:/x", true),
            ("C:\\data/a.csv", true),
            ("c:/Data/a.csv", true),
            ("/", false),
        ];
        for (p, want) in table {
            assert_eq!(is_absolute_nt(p), *want, "{p:?}");
        }
    }

    #[test]
    fn portable_profile() {
        let home = PathBuf::from("C:\\Users\\me");
        assert_eq!(portable("C:\\Users\\me\\Box\\x", Some(&home)), "%USERPROFILE%\\Box\\x");
        assert_eq!(portable("C:\\Users\\you\\Box", Some(&home)), "C:\\Users\\you\\Box");
        assert_eq!(portable("D:\\x", Some(&home)), "D:\\x");
        assert_eq!(portable("%APPDATA%\\x", Some(&home)), "%APPDATA%\\x");
    }

    #[test]
    fn relpath_like_python() {
        if !WINDOWS {
            assert_eq!(relpath("/a/b/c", "/a").as_deref(), Some("b/c"));
            assert_eq!(relpath("/a", "/a/b").as_deref(), Some(".."));
            assert_eq!(relpath("/a", "/a").as_deref(), Some("."));
        }
    }

    /// 段 9k: Windows の流儀（PureWindowsPath）の答え。表は Python（3.12）の `str(PureWindowsPath(x))` で計算した固定値（OS によらず、Python 無しで守る）。
    /// Windows で `py_path` が返す物と同じ（Path は Windows では PureWindowsPath 系）。写しが Windows で飛ばす呼び出しの守りの 1 つ。
    #[test]
    fn py_path_nt_like_purewindowspath() {
        let table: &[(&str, &str)] = &[
            ("///a", "\\\\\\a"),
            ("//a", "\\\\a"),
            ("//a/b", "\\\\a\\b\\"),
            ("//a/b/", "\\\\a\\b\\"),
            ("//a/b/c/", "\\\\a\\b\\c"),
            ("\\\\srv\\share", "\\\\srv\\share\\"),
            ("\\\\srv", "\\\\srv"),
            ("\\\\?\\UNC\\srv\\share", "\\\\?\\UNC\\srv\\share\\"),
            ("\\\\?\\C:\\x", "\\\\?\\C:\\x"),
            ("\\\\.\\dev\\x", "\\\\.\\dev\\x"),
            ("C:", "C:"),
            ("C:x", "C:x"),
            ("c:/a//b/./", "c:\\a\\b"),
            ("\\x", "\\x"),
            ("x/./y/", "x\\y"),
            ("", "."),
            (".", "."),
            ("a\\..\\b", "a\\..\\b"),
            ("C:\\", "C:\\"),
            ("////a/b", "\\\\\\\\a\\b"),
            ("C:/a//b/./c/", "C:\\a\\b\\c"),
            ("\\\\srv\\share\\x\\", "\\\\srv\\share\\x"),
            ("./", "."),
            ("a//b", "a\\b"),
            ("x\\y", "x\\y"),
            ("C:\\a\\..\\b", "C:\\a\\..\\b"),
            ("/a/b", "\\a\\b"),
            ("d:\\Data\\", "d:\\Data"),
            ("\\\\srv\\share\\", "\\\\srv\\share\\"),
        ];
        for (p, want) in table {
            assert_eq!(py_path_nt(p), *want, "{p:?}");
        }
    }

    /// 段 9k: ntpath.expanduser（Python 3.12）。表は、環境を与えて Python の ntpath.expanduser で計算した固定値。
    #[test]
    fn expand_user_nt_like_ntpath() {
        type Row = (&'static str, &'static [(&'static str, &'static str)], &'static str);
        let table: &[Row] = &[
            ("~", &[("USERPROFILE", "C:\\Users\\me"), ("USERNAME", "me")], "C:\\Users\\me"),
            ("~\\x", &[("USERPROFILE", "C:\\Users\\me"), ("USERNAME", "me")], "C:\\Users\\me\\x"),
            ("~/x", &[("USERPROFILE", "C:\\Users\\me"), ("USERNAME", "me")], "C:\\Users\\me/x"),
            ("~x", &[("USERPROFILE", "C:\\Users\\me"), ("USERNAME", "me")], "C:\\Users\\x"),
            ("~x\\y", &[("USERPROFILE", "C:\\Users\\me"), ("USERNAME", "me")], "C:\\Users\\x\\y"),
            ("~me\\y", &[("USERPROFILE", "C:\\Users\\me"), ("USERNAME", "me")], "C:\\Users\\me\\y"),
            ("a~", &[("USERPROFILE", "C:\\Users\\me"), ("USERNAME", "me")], "a~"),
            ("~x", &[("USERPROFILE", "C:\\Users\\me"), ("USERNAME", "other")], "~x"),
            ("~x", &[("USERPROFILE", "C:\\Users\\me")], "~x"),
            ("~\\x", &[("HOMEDRIVE", "D:"), ("HOMEPATH", "\\home\\u")], "D:\\home\\u\\x"),
            ("~\\x", &[("HOMEPATH", "\\home\\u")], "\\home\\u\\x"),
            ("~\\x", &[], "~\\x"),
            ("~", &[("USERPROFILE", "C:\\Users\\me\\")], "C:\\Users\\me\\"),
            ("~\\a", &[("USERPROFILE", "\\\\srv\\share\\me"), ("USERNAME", "me")], "\\\\srv\\share\\me\\a"),
            ("~you", &[("USERPROFILE", "\\\\srv\\share\\me"), ("USERNAME", "me")], "\\\\srv\\share\\you"),
        ];
        for (v, env, want) in table {
            let look = |k: &str| env.iter().find(|(n, _)| *n == k).map(|(_, x)| x.to_string());
            assert_eq!(expand_user_nt(v, &look), *want, "{v:?} {env:?}");
        }
    }

    /// 段 9k: ntpath.expandvars（Python 3.12）。表は、同じ環境（下の DRT_*）を与えて Python の ntpath.expandvars で計算した固定値。
    /// 環境の名前の大文字小文字は Windows では区別されないが、ここでは区別する OS でも通るよう、表は同じ綴りだけを使う。
    #[test]
    fn expand_vars_nt_like_ntpath() {
        std::env::set_var("DRT_A", "alpha");
        std::env::set_var("DRT_B", "C:\\Users\\b");
        std::env::set_var("DRT_EMPTY", "");
        let table: &[(&str, &str)] = &[
            ("%DRT_A%", "alpha"),
            ("%DRT_A%\\x", "alpha\\x"),
            ("%%", "%"),
            ("%%DRT_A%%", "%DRT_A%"),
            ("a%DRT_A%b%DRT_B%", "aalphabC:\\Users\\b"),
            ("%DRT_NONE%", "%DRT_NONE%"),
            ("%DRT_A", "%DRT_A"),
            ("100%", "100%"),
            ("$DRT_A", "alpha"),
            ("${DRT_A}", "alpha"),
            ("$DRT_A\\x", "alpha\\x"),
            ("$$", "$"),
            ("$$DRT_A", "$DRT_A"),
            ("'%DRT_A%'", "'%DRT_A%'"),
            ("'$DRT_A' $DRT_A", "'$DRT_A' alpha"),
            ("${DRT_NONE}", "${DRT_NONE}"),
            ("$DRT_NONE", "$DRT_NONE"),
            ("${DRT_A", "${DRT_A"),
            ("%DRT_EMPTY%x", "x"),
            ("$DRT_EMPTY", ""),
            ("%%%DRT_A%%%", "%alpha%"),
            ("$", "$"),
            ("%", "%"),
            ("${", "${"),
            ("%DRT_A%%DRT_B%", "alphaC:\\Users\\b"),
            ("x-$DRT_A-y", "x-$DRT_A-y"),
            ("$DRT_A-y", "$DRT_A-y"),
            ("$DRT_B\\z", "C:\\Users\\b\\z"),
        ];
        for (v, want) in table {
            assert_eq!(expand_vars_nt(v), *want, "{v:?}");
        }
    }
}
