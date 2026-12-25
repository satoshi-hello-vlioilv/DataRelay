//! フォルダーの中を下の階層まで読み、1 件 1 行の表にする（入力の種類 `folder`）。
//!
//! 読むのは名前・大きさ・日時だけで、ファイルの中身は開かない。表にしたあとは、ほかの入力と同じ中間 CSV から先
//! （後処理・各形式への変換・安全な置き換え）を通るので、ここが持つのは「歩き方」と「行の形」だけ。
//!
//! - フォルダーの行とファイルの行を 1 つの表に置く。`親フォルダー` は親の行の `相対パス` と同じ字なので、表だけで木に戻せる
//! - 段ごとに、その段のフォルダーを同時に読む（共有フォルダーは 1 か所ごとの往復が待ち時間のほとんどを占めるため）
//! - リンク（ジャンクションを含む）の先へは入らない（輪になって終わらないのを防ぐ）
//! - 読む権限の無い所は、黙って抜かさず `状態` に書く。置き場ごとつながらなくなったときは失敗にし、欠けた一覧で前の出力を上書きしない
//! - `配下の…` は、下を全部読めたフォルダーにだけ入れる（途中までの合計を、全体の合計と見分けられなくしない）
use crate::casefold::casefold;
use crate::http::{Ask, Reply};
use crate::masters::grouped;
use crate::routes::Core;
use crate::{export, paths, pyish};
use serde_json::{json, Map, Value};
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

/// 表の列と型。
const COLUMNS: [(&str, &str); 13] = [
    ("種類", "text"),
    ("名前", "text"),
    ("拡張子", "text"),
    ("階層", "integer"),
    ("相対パス", "text"),
    ("親フォルダー", "text"),
    ("フルパス", "text"),
    ("サイズ", "integer"),
    ("更新日時", "datetime"),
    ("作成日時", "datetime"),
    ("配下のファイル数", "integer"),
    ("配下のサイズ", "integer"),
    ("状態", "text"),
];
/// 指定したフォルダーそのものの `相対パス`。
const ROOT_REL: &str = ".";
const SEP: char = std::path::MAIN_SEPARATOR;
/// 並べる上限（EXCEL の行の上限に収まり、ドライブ全体の指定で際限なく歩かない数）。
const MAX_ENTRIES: usize = 1_000_000;
/// 同時に読むフォルダーの数。
const READERS: usize = 8;
/// 深さの上限として選べる最大。
const MAX_DEPTH: i64 = 99;
/// 試し読みの上限（件数・時間）と、画面へ返す行数。
const PEEK_ENTRIES: usize = 20_000;
const PEEK_TIME: Duration = Duration::from_secs(4);
const PEEK_ROWS: usize = 200;
/// 読めなかった所を、場所まで知らせる数（画面と実行の記録）。
const UNREAD_SHOWN: usize = 20;

const DENIED: &str = "読む権限がありません";
const DEPTH_END: &str = "この下は読んでいません（深さの指定）";
const LINK: &str = "リンク（先は読みません）";

// ==== 取り決め ==============================================================

/// 名前の絞り込みを、区切り（; , 、 改行）で分ける。
fn patterns(v: Option<&Value>) -> Vec<String> {
    let raw = match v {
        Some(Value::Array(a)) => a.iter().map(pyish::py_str).collect::<Vec<_>>().join(";"),
        v => pyish::text_or_empty(v),
    };
    let mut out: Vec<String> = Vec::new();
    for p in raw.split([';', ',', '、', '\n']).map(pyish::strip).filter(|p| !p.is_empty()) {
        if !out.iter().any(|x| x == p) {
            out.push(p.to_string());
        }
    }
    out
}

/// 対象の `folder`（取り決め）を、決めた形にそろえる。場所が空なら空の辞書。
pub fn normalize(v: Option<&Value>) -> Map<String, Value> {
    let Some(Value::Object(m)) = v else { return Map::new() };
    let path = pyish::strip(&pyish::text_or_empty(m.get("path"))).to_string();
    if path.is_empty() {
        return Map::new();
    }
    let include = match pyish::text_or_empty(m.get("include")).as_str() {
        "file" => "file",
        "folder" => "folder",
        _ => "all",
    };
    let depth = m.get("depth").and_then(|d| pyish::int_opt(d).ok().flatten()).unwrap_or(0).clamp(0, MAX_DEPTH);
    let mut out = Map::new();
    out.insert("path".into(), json!(path));
    out.insert("include".into(), json!(include));
    out.insert("depth".into(), json!(depth));
    out.insert("pattern".into(), json!(patterns(m.get("pattern"))));
    out.insert("exclude".into(), json!(patterns(m.get("exclude"))));
    out.insert("hidden".into(), json!(m.get("hidden").is_some_and(pyish::truthy)));
    out
}

/// 歩き方。
pub struct Plan {
    files: bool,
    folders: bool,
    /// 0 は限りなし
    depth: i64,
    pattern: Vec<Vec<char>>,
    exclude: Vec<Vec<char>>,
    hidden: bool,
}

impl Plan {
    /// 決めた形（normalize の答え）から。
    pub fn of(m: &Map<String, Value>) -> Plan {
        let list = |k: &str| -> Vec<Vec<char>> { patterns(m.get(k)).iter().map(|p| casefold(p).chars().collect()).collect() };
        let include = pyish::text_or_empty(m.get("include"));
        Plan {
            files: include != "folder",
            folders: include != "file",
            depth: m.get("depth").and_then(Value::as_i64).unwrap_or(0),
            pattern: list("pattern"),
            exclude: list("exclude"),
            hidden: m.get("hidden").is_some_and(pyish::truthy),
        }
    }
}

/// `*`（何文字でも）と `?`（1 文字）の名前の照合。大文字・小文字は区別しない（両方 casefold 済み）。
fn matches(p: &[char], s: &[char]) -> bool {
    let (mut i, mut j) = (0, 0);
    let mut back: Option<(usize, usize)> = None;
    while j < s.len() {
        if i < p.len() && p[i] == '*' {
            back = Some((i, j));
            i += 1;
        } else if i < p.len() && (p[i] == '?' || p[i] == s[j]) {
            i += 1;
            j += 1;
        } else if let Some((bi, bj)) = back {
            back = Some((bi, bj + 1));
            i = bi + 1;
            j = bj + 1;
        } else {
            return false;
        }
    }
    p[i..].iter().all(|c| *c == '*')
}

fn any_match(ps: &[Vec<char>], name: &str) -> bool {
    let n: Vec<char> = casefold(name).chars().collect();
    ps.iter().any(|p| matches(p, &n))
}

// ==== 歩く ==================================================================

/// 下を読み切れていない理由（大きいほうを親へ伝える）。
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Gap {
    None,
    /// 深さの指定で止めた
    Depth,
    /// 試し読みを途中で止めた
    Cut,
    /// 読めなかった
    Unread,
}

impl Gap {
    /// 自分は読めたのに合計が空になるフォルダーの状態。空の理由を、表だけで分かるようにする。
    fn note(self) -> &'static str {
        match self {
            Gap::None => "",
            Gap::Depth => "合計なし（深さの指定で、下を読んでいません）",
            Gap::Cut => "合計なし（試し読みを途中で止めました）",
            Gap::Unread => "合計なし（中に読めない所があります）",
        }
    }
}

struct Node {
    parent: usize,
    level: i64,
    name: String,
    dir: bool,
    size: Option<u64>,
    modified: Option<SystemTime>,
    created: Option<SystemTime>,
    state: String,
    /// 下を読み切れていない理由（合計を出せるのは None のときだけ）
    gap: Gap,
    files_below: u64,
    bytes_below: u64,
    children: Vec<usize>,
}

/// 歩いた結果。
pub struct Tree {
    root: String,
    nodes: Vec<Node>,
    pub folders: usize,
    pub files: usize,
    /// 読めなかったフォルダー（nodes の番号）
    unread: Vec<usize>,
    pub hidden: usize,
    /// 試し読みの上限で止めた
    pub cut: bool,
}

/// 止める条件。
struct Limit {
    entries: usize,
    until: Option<Instant>,
}

struct Found {
    name: String,
    dir: bool,
    link: bool,
    hidden: bool,
    meta: Option<std::fs::Metadata>,
}

/// 隠しファイルか（Windows は隠し・システムの属性、それ以外は先頭の「.」）。
fn is_hidden(name: &str, meta: Option<&std::fs::Metadata>) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        let _ = name;
        meta.is_some_and(|m| m.file_attributes() & 0x6 != 0)
    }
    #[cfg(not(windows))]
    {
        let _ = meta;
        name.starts_with('.')
    }
}

/// 1 つのフォルダーの中（Windows では、一覧の答えに大きさと日時が入っているので、1 件ずつ問い合わせない）。
fn read_one(path: &str) -> std::io::Result<Vec<Found>> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(path)? {
        let e = e?;
        let name = e.file_name().to_string_lossy().into_owned();
        let kind = e.file_type()?;
        let meta = e.metadata().ok();
        out.push(Found { dir: kind.is_dir(), link: kind.is_symlink(), hidden: is_hidden(&name, meta.as_ref()), meta, name });
    }
    Ok(out)
}

fn join(base: &str, name: &str) -> String {
    if base.ends_with(['/', '\\']) {
        format!("{base}{name}")
    } else {
        format!("{base}{SEP}{name}")
    }
}

impl Tree {
    /// root からのパス（root そのものは「.」）。
    fn rel(&self, mut i: usize) -> String {
        if i == 0 {
            return ROOT_REL.into();
        }
        let mut parts = Vec::new();
        while i != 0 {
            parts.push(self.nodes[i].name.as_str());
            i = self.nodes[i].parent;
        }
        parts.reverse();
        parts.join(&SEP.to_string())
    }

    fn full(&self, i: usize) -> String {
        if i == 0 {
            self.root.clone()
        } else {
            join(&self.root, &self.rel(i))
        }
    }
}

/// 指定したフォルダーが、いまも読めるか。
fn alive(root: &str) -> bool {
    std::fs::read_dir(root).is_ok()
}

/// 読めなかった理由。
fn why(e: &std::io::Error) -> String {
    if e.kind() == std::io::ErrorKind::PermissionDenied {
        DENIED.into()
    } else {
        format!("読めません（{e}）")
    }
}

/// root の下を歩く。`tell` には、見つけた件数を時々知らせる。
fn walk(root: &str, plan: &Plan, limit: &Limit, tell: &mut dyn FnMut(usize)) -> Result<Tree, String> {
    let meta = std::fs::metadata(root).map_err(|e| format!("フォルダーを読めません: {root}（{e}）"))?;
    if !meta.is_dir() {
        return Err(format!("フォルダーではありません: {root}"));
    }
    let top = Node {
        parent: 0,
        level: 0,
        name: paths::py_name(root),
        dir: true,
        size: None,
        modified: meta.modified().ok(),
        created: meta.created().ok(),
        state: String::new(),
        gap: Gap::None,
        files_below: 0,
        bytes_below: 0,
        children: vec![],
    };
    let mut t = Tree { root: root.to_string(), nodes: vec![top], folders: 0, files: 0, unread: vec![], hidden: 0, cut: false };
    let mut turn = vec![0usize];
    while !turn.is_empty() {
        let mut next_turn = Vec::new();
        // 一度に抱える読み取りの答えを抑えるため、段を区切って読む
        for part in turn.chunks(READERS * 64) {
            if t.cut {
                for &i in part {
                    t.nodes[i].gap = Gap::Cut;
                }
                continue;
            }
            let jobs: Vec<(usize, String)> = part.iter().map(|&i| (i, t.full(i))).collect();
            let answers = read_many(&jobs, limit, t.nodes.len(), tell);
            for (i, a) in answers {
                match a {
                    Some(Ok(found)) => take(&mut t, i, found, plan, &mut next_turn),
                    Some(Err(e)) => {
                        if i == 0 {
                            return Err(format!("フォルダーを読めません: {root}（{}）", why(&e)));
                        }
                        // 権限のほかの失敗は、置き場ごと切れたのかを確かめる
                        if e.kind() != std::io::ErrorKind::PermissionDenied && !alive(root) {
                            return Err(format!("読んでいる途中でフォルダーにつながらなくなりました: {root}（{e}）"));
                        }
                        t.nodes[i].state = why(&e);
                        t.nodes[i].gap = Gap::Unread;
                        t.unread.push(i);
                    }
                    None => {
                        t.nodes[i].gap = Gap::Cut;
                        t.cut = true;
                    }
                }
                if t.nodes.len() > limit.entries {
                    if limit.until.is_none() {
                        return Err(format!(
                            "中の件数が {} 件を超えました。もっと下のフォルダーを指定するか、深さ・除くフォルダーで絞ってください: {root}",
                            grouped(limit.entries)
                        ));
                    }
                    t.cut = true;
                }
            }
            tell(t.nodes.len());
        }
        turn = next_turn;
    }
    // 子は必ず親より後ろにあるので、後ろから足し上げる
    for i in (1..t.nodes.len()).rev() {
        let n = &t.nodes[i];
        let (p, gap, files, bytes) =
            if n.dir { (n.parent, n.gap, n.files_below, n.bytes_below) } else { (n.parent, Gap::None, 1, n.size.unwrap_or(0)) };
        let up = &mut t.nodes[p];
        up.gap = up.gap.max(gap);
        up.files_below += files;
        up.bytes_below += bytes;
    }
    Ok(t)
}

type Answer = Option<std::io::Result<Vec<Found>>>;

/// フォルダーの並びを同時に読む（答えは頼んだ順）。None は、時間・件数の上限で読まなかった物。
fn read_many(jobs: &[(usize, String)], limit: &Limit, have: usize, tell: &mut dyn FnMut(usize)) -> Vec<(usize, Answer)> {
    let (next, seen, live) = (AtomicUsize::new(0), AtomicUsize::new(have), AtomicUsize::new(0));
    let stop = AtomicBool::new(false);
    let out: Mutex<Vec<(usize, Answer)>> = Mutex::new(Vec::with_capacity(jobs.len()));
    let work = || loop {
        let n = next.fetch_add(1, Ordering::Relaxed);
        let Some((_, path)) = jobs.get(n) else { break };
        let late = stop.load(Ordering::Relaxed) || limit.until.is_some_and(|u| Instant::now() >= u);
        let answer = (!late).then(|| read_one(path));
        if let Some(Ok(v)) = &answer {
            if seen.fetch_add(v.len(), Ordering::Relaxed) + v.len() > limit.entries {
                stop.store(true, Ordering::Relaxed);
            }
        }
        out.lock().unwrap_or_else(|e| e.into_inner()).push((n, answer));
    };
    if jobs.len() == 1 {
        work();
    } else {
        std::thread::scope(|s| {
            for _ in 0..READERS.min(jobs.len()) {
                live.fetch_add(1, Ordering::SeqCst);
                s.spawn(|| {
                    work();
                    live.fetch_sub(1, Ordering::SeqCst);
                });
            }
            let mut told = Instant::now();
            while live.load(Ordering::SeqCst) > 0 {
                std::thread::sleep(Duration::from_millis(5));
                if told.elapsed() >= Duration::from_millis(500) {
                    tell(seen.load(Ordering::Relaxed));
                    told = Instant::now();
                }
            }
        });
    }
    let mut v = out.into_inner().unwrap_or_else(|e| e.into_inner());
    v.sort_by_key(|(n, _)| *n);
    v.into_iter().map(|(n, a)| (jobs[n].0, a)).collect()
}

/// 読んだ 1 か所の中を、木に足す。
fn take(t: &mut Tree, at: usize, found: Vec<Found>, plan: &Plan, next: &mut Vec<usize>) {
    let level = t.nodes[at].level + 1;
    let mut add: Vec<(String, Found)> = Vec::with_capacity(found.len());
    for f in found {
        if f.hidden && !plan.hidden {
            t.hidden += 1;
            continue;
        }
        let skip = if f.dir {
            any_match(&plan.exclude, &f.name)
        } else {
            !plan.pattern.is_empty() && !f.link && !any_match(&plan.pattern, &f.name)
        };
        if !skip {
            add.push((casefold(&f.name), f));
        }
    }
    // ファイルが先、その下にフォルダー（エクスプローラーの木を上から読む順）。同じ鍵は元の名前で決める
    add.sort_by(|(a, x), (b, y)| (x.dir, a, &x.name).cmp(&(y.dir, b, &y.name)));
    for (_, f) in add {
        let i = t.nodes.len();
        let deeper = f.dir && (plan.depth == 0 || level < plan.depth);
        if f.dir {
            t.folders += 1;
        } else {
            t.files += 1;
        }
        t.nodes.push(Node {
            parent: at,
            level,
            name: f.name,
            dir: f.dir,
            size: if f.dir || f.link { None } else { f.meta.as_ref().map(|m| m.len()) },
            modified: f.meta.as_ref().and_then(|m| m.modified().ok()),
            created: f.meta.as_ref().and_then(|m| m.created().ok()),
            state: if f.link {
                LINK.into()
            } else if f.dir && !deeper {
                DEPTH_END.into()
            } else if f.meta.is_none() {
                "大きさと日時を読めません".into()
            } else {
                String::new()
            },
            gap: if f.dir && !deeper { Gap::Depth } else { Gap::None },
            files_below: 0,
            bytes_below: 0,
            children: vec![],
        });
        t.nodes[at].children.push(i);
        if deeper {
            next.push(i);
        }
    }
}

// ==== 表にする ==============================================================

fn stamp(t: Option<SystemTime>) -> String {
    t.map(|t| chrono::DateTime::<chrono::Local>::from(t).format("%Y-%m-%d %H:%M:%S").to_string()).unwrap_or_default()
}

/// 名前の最後の「.」から後ろ（小文字。先頭の「.」だけの名前は拡張子なし）。
fn extension(name: &str) -> String {
    match name.rfind('.') {
        Some(i) if i > 0 && i + 1 < name.len() => name[i + 1..].to_lowercase(),
        _ => String::new(),
    }
}

impl Tree {
    fn row(&self, i: usize) -> Vec<String> {
        let n = &self.nodes[i];
        let sum = |v: u64| if n.dir && n.gap == Gap::None { v.to_string() } else { String::new() };
        vec![
            if n.dir { "フォルダー" } else { "ファイル" }.into(),
            n.name.clone(),
            if n.dir { String::new() } else { extension(&n.name) },
            n.level.to_string(),
            self.rel(i),
            if i == 0 { String::new() } else { self.rel(n.parent) },
            self.full(i),
            n.size.map(|s| s.to_string()).unwrap_or_default(),
            stamp(n.modified),
            stamp(n.created),
            sum(n.files_below),
            sum(n.bytes_below),
            if n.state.is_empty() { n.gap.note().into() } else { n.state.clone() },
        ]
    }

    /// 木を上から読む順に、出す行を渡す。`f` が偽を返したら止める。
    fn each(&self, plan: &Plan, f: &mut dyn FnMut(Vec<String>) -> Result<bool, String>) -> Result<(), String> {
        let mut stack = vec![0usize];
        while let Some(i) = stack.pop() {
            let n = &self.nodes[i];
            if (if n.dir { plan.folders } else { plan.files }) && !f(self.row(i))? {
                return Ok(());
            }
            stack.extend(n.children.iter().rev());
        }
        Ok(())
    }

    /// 読めなかった所の場所と理由（先頭だけ）。ファイルだけの一覧ではその行が表に出ないので、別に知らせる。
    fn unread_at(&self) -> Vec<Value> {
        self.unread.iter().take(UNREAD_SHOWN).map(|&i| json!({"path": self.rel(i), "why": self.nodes[i].state})).collect()
    }

    /// 1 行の内訳（実行の記録と試し読みで同じ言い方）。
    pub fn summary(&self) -> String {
        let mut s = format!("フォルダー {}・ファイル {}", grouped(self.folders), grouped(self.files));
        if !self.unread.is_empty() {
            s.push_str(&format!("・読めない所 {}", grouped(self.unread.len())));
        }
        s
    }
}

/// 中間 CSV（UTF-8 BOM 付き）を書く。→ (件数, 列数, 内訳)
pub fn write_intermediate(
    root: &str,
    spec: &Map<String, Value>,
    dst: &Path,
    reject_zero: bool,
    tell: &mut dyn FnMut(usize),
    log: &mut Vec<String>,
) -> Result<(i64, i64, Map<String, Value>), String> {
    let started = Instant::now();
    let plan = Plan::of(spec);
    let t = walk(root, &plan, &Limit { entries: MAX_ENTRIES, until: None }, tell)?;
    if let Some(dir) = dst.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let mut out = std::io::BufWriter::new(std::fs::File::create(dst).map_err(|e| e.to_string())?);
    let headers: Vec<String> = COLUMNS.iter().map(|(n, _)| n.to_string()).collect();
    let mut buf: Vec<u8> = vec![0xEF, 0xBB, 0xBF];
    export::csv_row(&headers, ',', &mut buf);
    let mut rows = 0i64;
    t.each(&plan, &mut |r| {
        export::csv_row(&r, ',', &mut buf);
        rows += 1;
        if buf.len() > 1 << 16 {
            out.write_all(&buf).map_err(|e| e.to_string())?;
            buf.clear();
        }
        Ok(true)
    })?;
    out.write_all(&buf).and_then(|_| out.flush()).map_err(|e| e.to_string())?;
    if reject_zero && rows == 0 {
        return Err("読み取り0件のため出力を中止しました".into());
    }
    log.push(format!(
        "FOLDER_READ folder={root} フォルダー={} ファイル={} 読めない所={} 隠し={} 行={rows} 秒={:.2} 中間CSV={}",
        t.folders,
        t.files,
        t.unread.len(),
        t.hidden,
        started.elapsed().as_secs_f64(),
        dst.display()
    ));
    for x in t.unread_at() {
        log.push(format!("FOLDER_UNREAD folder={} 理由={}", pyish::text_or_empty(x.get("path")), pyish::text_or_empty(x.get("why"))));
    }
    let stat = json!({"folders": t.folders, "files": t.files, "unread": t.unread.len(), "hidden": t.hidden, "summary": t.summary()});
    Ok((rows, COLUMNS.len() as i64, stat.as_object().cloned().unwrap_or_default()))
}

/// 列名 → 型（書き出す側へ渡す）。
pub fn column_types() -> Value {
    Value::Object(COLUMNS.iter().map(|(n, t)| (n.to_string(), json!(t))).collect())
}

// ==== 画面の試し読み ========================================================

/// POST /api/folder-peek … 保存する前に、どんな一覧になるかを見せる（{folder:{…}} → 列・先頭の行・数）。大きなフォルダーは途中で止める。
pub(crate) fn post_peek(core: &Core, ask: &Ask, _: &[String]) -> Reply {
    let bad = |e: String| Reply::json(400, &json!({"ok": false, "error": e}));
    let Ok(d) = crate::writer::body_object(ask, true) else { return Reply::body_not_dict() };
    let spec = normalize(d.get("folder"));
    if spec.is_empty() {
        return bad("フォルダーの場所を入れてください".into());
    }
    let Some(b) = core.bases() else { return Reply::error(500, "アプリの場所が分かりません") };
    let path = pyish::text_or_empty(spec.get("path"));
    let root = b.resolve_path(Some(&path), None);
    if !crate::fence::is_dir(&root) {
        return bad(b.missing_message("フォルダー", &path, None));
    }
    let plan = Plan::of(&spec);
    let limit = Limit { entries: PEEK_ENTRIES, until: Some(Instant::now() + PEEK_TIME) };
    let t = match walk(&root, &plan, &limit, &mut |_| ()) {
        Ok(t) => t,
        Err(e) => return bad(e),
    };
    let (mut rows, mut total) = (Vec::new(), 0usize);
    let _ = t.each(&plan, &mut |r| {
        total += 1;
        if rows.len() < PEEK_ROWS {
            rows.push(r);
        }
        Ok(true)
    });
    Reply::json(
        200,
        &json!({"ok": true, "folder": root, "columns": COLUMNS.iter().map(|(n, t)| json!({"name": n, "type": t})).collect::<Vec<_>>(),
                "rows": rows, "total": total, "folders": t.folders, "files": t.files, "unread": t.unread.len(), "hidden": t.hidden,
                "bytes": t.nodes[0].bytes_below, "unread_at": t.unread_at(), "cut": t.cut, "summary": t.summary()}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn tree(name: &str) -> String {
        let d = std::env::temp_dir().join(format!("datarelay-folder-{name}-{}", std::process::id()));
        fs::remove_dir_all(&d).ok();
        for (rel, size) in [("b.txt", 3), ("A.XLSX", 5), ("営業/2026/売上.csv", 7), ("営業/.ds", 1), ("tmp/x.log", 11), ("営業2/y.txt", 13)]
        {
            let p = d.join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(&p, vec![b'x'; size]).unwrap();
        }
        d.to_string_lossy().into_owned()
    }

    fn spec(root: &str, extra: Value) -> Map<String, Value> {
        let mut m = extra.as_object().cloned().unwrap();
        m.insert("path".into(), json!(root));
        normalize(Some(&Value::Object(m)))
    }

    fn rows(root: &str, extra: Value) -> Vec<Vec<String>> {
        let plan = Plan::of(&spec(root, extra));
        let t = walk(root, &plan, &Limit { entries: MAX_ENTRIES, until: None }, &mut |_| ()).unwrap();
        let mut out = vec![];
        t.each(&plan, &mut |r| {
            out.push(r);
            Ok(true)
        })
        .unwrap();
        out
    }

    fn col<'a>(r: &'a [String], name: &str) -> &'a str {
        &r[COLUMNS.iter().position(|(n, _)| *n == name).unwrap()]
    }

    fn rels(rows: &[Vec<String>]) -> Vec<String> {
        rows.iter().map(|r| col(r, "相対パス").replace(SEP, "/")).collect()
    }

    #[test]
    fn the_table_can_be_turned_back_into_the_tree() {
        let root = tree("all");
        let got = rows(&root, json!({"hidden": true}));
        assert_eq!(
            rels(&got),
            [".", "A.XLSX", "b.txt", "tmp", "tmp/x.log", "営業", "営業/.ds", "営業/2026", "営業/2026/売上.csv", "営業2", "営業2/y.txt"]
        );
        let all = rels(&got);
        for r in &got[1..] {
            let parent = col(r, "親フォルダー").replace(SEP, "/");
            assert!(all.contains(&parent), "親の行がある: {parent}");
            assert!(Path::new(col(r, "フルパス")).exists());
        }
        assert_eq!((col(&got[0], "配下のファイル数"), col(&got[0], "配下のサイズ"), col(&got[0], "階層")), ("6", "40", "0"));
        assert_eq!((col(&got[5], "配下のファイル数"), col(&got[5], "配下のサイズ")), ("2", "8"));
        assert_eq!((col(&got[1], "拡張子"), col(&got[1], "サイズ"), col(&got[1], "配下のサイズ")), ("xlsx", "5", ""));
        assert_eq!(col(&got[6], "拡張子"), "", "先頭の点だけの名前に拡張子は無い");
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn choices_narrow_the_rows() {
        let root = tree("narrow");
        assert!(!rels(&rows(&root, json!({}))).contains(&"営業/.ds".to_string()) || cfg!(windows));
        assert_eq!(
            rels(&rows(&root, json!({"include": "file", "pattern": "*.csv; ?.TXT"}))),
            ["b.txt", "営業/2026/売上.csv", "営業2/y.txt"]
        );
        assert_eq!(rels(&rows(&root, json!({"include": "folder", "exclude": ["TMP", "営業?"]}))), [".", "営業", "営業/2026"]);
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn a_depth_limit_does_not_pretend_to_know_the_totals() {
        let root = tree("depth");
        let got = rows(&root, json!({"depth": 1}));
        assert_eq!(rels(&got), [".", "A.XLSX", "b.txt", "tmp", "営業", "営業2"]);
        assert_eq!(col(&got[0], "配下のサイズ"), "", "下を読んでいないので合計は出さない");
        assert_eq!((col(&got[0], "状態"), col(&got[4], "状態")), (Gap::Depth.note(), DEPTH_END));
        fs::remove_dir_all(root).ok();
    }

    #[cfg(unix)]
    #[test]
    fn links_are_listed_but_not_followed() {
        let root = tree("link");
        std::os::unix::fs::symlink(&root, Path::new(&root).join("輪")).unwrap();
        let got = rows(&root, json!({}));
        let r = got.iter().find(|r| col(r, "名前") == "輪").unwrap();
        assert_eq!((col(r, "状態"), col(r, "サイズ")), (LINK, ""));
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn too_many_is_an_error_for_a_run_and_a_cut_for_a_peek() {
        let root = tree("many");
        let plan = Plan::of(&spec(&root, json!({})));
        let e = walk(&root, &plan, &Limit { entries: 4, until: None }, &mut |_| ()).err().unwrap();
        assert!(e.contains("4 件を超えました"), "{e}");
        let t = walk(&root, &plan, &Limit { entries: 4, until: Some(Instant::now() + Duration::from_secs(60)) }, &mut |_| ()).unwrap();
        assert!(t.cut && t.nodes[0].gap == Gap::Cut);
        assert!(walk(&format!("{root}/無い"), &plan, &Limit { entries: 4, until: None }, &mut |_| ()).is_err());
        fs::remove_dir_all(root).ok();
    }

    #[test]
    fn the_choices_are_put_in_one_shape() {
        assert!(normalize(None).is_empty() && normalize(Some(&json!({"path": "  "}))).is_empty());
        let m = normalize(Some(&json!({"path": " C:\\x ", "include": "?", "depth": "3", "pattern": "*.a、*.b;;*.a", "hidden": 1})));
        assert_eq!(
            Value::Object(m),
            json!({"path": "C:\\x", "include": "all", "depth": 3, "pattern": ["*.a", "*.b"], "exclude": [], "hidden": true})
        );
        for (p, s, want) in
            [("*.xls?", "a.xlsx", true), ("*.xls?", "a.xls", false), ("*", "", true), ("a*b*c", "axxbyyc", true), ("a*b", "abx", false)]
        {
            assert_eq!(any_match(&[p.chars().collect()], s), want, "{p} {s}");
        }
    }
}
