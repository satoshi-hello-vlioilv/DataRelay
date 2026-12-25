//! 公開 ―― できあがったファイルを、読み手の場所へ安全に差し替える（lib/navi_publish.py。段 N4-5）。
//!
//! 公開先（多くはネットワーク共有）は、他のアプリが読んでいる最中かもしれない。そこで、いったん隠しファイル
//! （`.<名前>.<プロセス番号>.incoming`）へ書き切り、大きさを照合してから、一気に差し替える（rename）。差し替えられなければ
//! `*.pending_*` として残し、次の実行のはじめに適用する（保留は常に最新の 1 件だけ）。
//! 前回と中身が同じかどうかは、出力ファイル同士では判定できない（SQLite3 の出力には作成日時が入る）ので、抽出結果（中間データ）の指紋で見る。
//!
//! 時間の決まり（目印のあとの猶予・粘る長さ・間隔）は `Timing` で渡す（試験では短くする）。
use crate::gates::Hold;
use crate::pyish;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

/// 差し替えを何秒粘るか。
pub const REPLACE_DEADLINE_SECONDS: f64 = 20.0;
/// 使用中のときの、試行の間（だんだん空ける）。
pub const REPLACE_BACKOFF: [f64; 6] = [0.25, 0.5, 1.0, 1.5, 2.0, 3.0];
/// 目印を出してから置き換えるまで、少なくとも空ける秒数（共有の写し方の約束 W2・docs/SHARED_READ.md）。
pub const MARK_GRACE_SECONDS: f64 = 3.0;

/// 時間の決まり。
#[derive(Clone, Debug)]
pub struct Timing {
    pub grace: f64,
    pub deadline: f64,
    pub backoff: Vec<f64>,
}

impl Default for Timing {
    fn default() -> Self {
        Timing { grace: MARK_GRACE_SECONDS, deadline: REPLACE_DEADLINE_SECONDS, backoff: REPLACE_BACKOFF.to_vec() }
    }
}

/// このプロセスの手元の置き場。
#[derive(Clone, Debug)]
pub struct Roots {
    /// 指紋を置く（`cache/fingerprints`）
    pub local_root: PathBuf,
    /// 控えを逃がす先
    pub local_backup: PathBuf,
}

/// 公開の設定。
#[derive(Clone, Debug)]
pub struct Opts {
    pub generations: i64,
    pub backup_enabled: bool,
    pub retention_days: i64,
    /// generations・days・both
    pub backup_mode: String,
    pub timing: Timing,
    /// 試験用: 差し替えを最初のこの回数だけ「使用中」にする
    pub busy_first: u32,
}

impl Opts {
    pub fn new(generations: i64) -> Opts {
        Opts {
            generations,
            backup_enabled: true,
            retention_days: 30,
            backup_mode: "generations".into(),
            timing: Timing::default(),
            busy_first: 0,
        }
    }
}

/// 公開の結果。
#[derive(Debug, PartialEq)]
pub enum Published {
    Done {
        path: String,
    },
    /// 公開先が使用中で、新しいファイルを保留として置いた
    Pending {
        path: String,
        pending: String,
        reason: String,
        winerror: Option<i64>,
        waited: f64,
        attempts: i64,
        advice: Vec<String>,
    },
}

/// 公開の失敗。
#[derive(Debug)]
pub enum PublishErr {
    /// PermissionError（Python と同じ文）
    Permission(String),
    /// それ以外の OSError・IOError
    Io(String),
    /// Python と同じに決められない（グロブの特殊文字を含む名前など）
    Unsure,
}

type R<T> = Result<T, PublishErr>;

fn io_err(e: io::Error) -> PublishErr {
    if e.kind() == io::ErrorKind::PermissionDenied {
        PublishErr::Permission(e.to_string())
    } else {
        PublishErr::Io(e.to_string())
    }
}

// ---- 使用中の理由と、次にすること ---------------------------------------------------------------

fn winerror(e: &io::Error) -> Option<i64> {
    if cfg!(windows) {
        e.raw_os_error().map(i64::from)
    } else {
        None
    }
}

/// 差し替えられなかった理由を、そのまま人が読める形にする（busy_reason）。
pub fn busy_reason(err: Option<&io::Error>) -> String {
    let Some(e) = err else { return "理由を取得できませんでした".into() };
    match winerror(e) {
        Some(5) => "アクセスが拒否されました（WinError 5）".into(),
        Some(32) => "別のプロセスがこのファイルを使用しています（WinError 32）".into(),
        Some(33) => "ファイルの一部がロックされています（WinError 33）".into(),
        w => {
            let msg = strerror(e);
            match w {
                Some(n) => format!("{msg}（WinError {n}）"),
                None => msg,
            }
        }
    }
}

/// Python の OSError.strerror に当たる文（Rust の表示から「 (os error N)」を除く）。
fn strerror(e: &io::Error) -> String {
    let s = e.to_string();
    match s.rfind(" (os error ") {
        Some(i) => s[..i].to_string(),
        None => s,
    }
}

/// 次に何をすればよいか（busy_advice）。
pub fn busy_advice(dst: &Path, err: Option<&io::Error>) -> Vec<String> {
    let name = dst.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut tips = Vec::new();
    if err.and_then(winerror) == Some(5) {
        tips.push(format!("{name} が読み取り専用になっていないか、書き込みの権限があるかを確かめてください"));
    }
    tips.push("このファイルを開いているアプリを閉じてください（EXCEL・ACCESS・ほかのPCのビュワーなど）".into());
    tips.push("共有側で誰が開いているかは、ファイルサーバーの「共有フォルダー → 開いているファイル」で確認できます".into());
    tips.push("新しいデータは公開先の横に控えてあります。次の実行のはじめに自動で反映します（取り直しは起きません）".into());
    tips
}

/// エラーの写し（OS の番号があれば、それごと。Windows の使用中の番号を残す）。
fn clone_err(e: &io::Error) -> io::Error {
    match e.raw_os_error() {
        Some(n) => io::Error::from_raw_os_error(n),
        None => io::Error::new(e.kind(), strerror(e)),
    }
}

fn is_busy(e: &io::Error) -> bool {
    e.kind() == io::ErrorKind::PermissionDenied || matches!(winerror(e), Some(5 | 32 | 33))
}

// ---- 指紋 --------------------------------------------------------------------------------------

fn sha1_hex(bytes: &[u8]) -> String {
    use sha1::{Digest, Sha1};
    Sha1::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

fn fingerprint_path(roots: &Roots, target: &Path) -> PathBuf {
    let key = sha1_hex(target.to_string_lossy().to_lowercase().as_bytes());
    roots.local_root.join("cache").join("fingerprints").join(format!("{}.json", &key[..16]))
}

/// 抽出した中身の指紋（intermediate_fingerprint）。読めなければ空。
pub fn intermediate_fingerprint(path: &Path) -> String {
    use sha1::{Digest, Sha1};
    use std::io::Read;
    let Ok(mut f) = fs::File::open(path) else { return String::new() };
    let mut h = Sha1::new();
    let mut buf = vec![0u8; 1024 * 1024];
    loop {
        match f.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => h.update(&buf[..n]),
            Err(_) => return String::new(),
        }
    }
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// 前回公開したものと中身が同じで、公開先も当時のまま残っているか（unchanged_since_last）。
pub fn unchanged_since_last(roots: &Roots, target: &Path, digest: &str) -> bool {
    if digest.is_empty() {
        return false;
    }
    let Ok(text) = fs::read_to_string(fingerprint_path(roots, target)) else { return false };
    let Ok(saved) = serde_json::from_str::<serde_json::Value>(&text) else { return false };
    if saved.get("digest").and_then(serde_json::Value::as_str) != Some(digest) {
        return false;
    }
    let Ok(m) = fs::metadata(target) else { return false }; // 公開先が消えていれば作り直す
    let size = saved.get("size").filter(|v| pyish::truthy(v)).and_then(|v| pyish::int_or(Some(v), -1).ok()).unwrap_or(-1);
    size == m.len() as i64
}

/// 公開したものの指紋を控える（remember_published）。控えられなくても公開は成功のまま。
pub fn remember_published(roots: &Roots, target: &Path, digest: &str, rows: i64, cols: i64, now: &str) {
    if digest.is_empty() {
        return;
    }
    let Ok(m) = fs::metadata(target) else { return };
    let rec =
        serde_json::json!({"target": target.to_string_lossy(), "digest": digest, "size": m.len(), "rows": rows, "cols": cols, "at": now});
    let p = fingerprint_path(roots, target);
    if let Some(d) = p.parent() {
        let _ = fs::create_dir_all(d);
    }
    let _ = fs::write(p, crate::writer::py_dumps(&rec));
}

// ---- ファイル操作 ------------------------------------------------------------------------------

/// shutil.copy2（中身・権限・更新時刻を写す）。
fn copy2(src: &Path, dst: &Path) -> io::Result<()> {
    fs::copy(src, dst)?;
    let m = fs::metadata(src)?;
    let f = fs::OpenOptions::new().write(true).open(dst)?;
    let mut t = fs::FileTimes::new();
    if let Ok(x) = m.modified() {
        t = t.set_modified(x);
    }
    if let Ok(x) = m.accessed() {
        t = t.set_accessed(x);
    }
    f.set_times(t)
}

fn mtime(p: &Path) -> SystemTime {
    fs::metadata(p).and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH)
}

/// glob の特殊文字を含む名前は、Python の glob と同じに決められない。
fn glob_safe(s: &str) -> bool {
    !s.contains(['*', '?', '['])
}

fn stem_of(p: &Path) -> String {
    crate::paths::py_stem(&p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())
}

fn suffix_of(p: &Path) -> String {
    crate::paths::py_suffix(&p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())
}

/// `<フォルダー>/<前>*<後>` に当たるファイル（隠しファイルは除く。glob と同じ）。
fn glob_in(dir: &Path, prefix: &str, suffix: &str) -> Vec<PathBuf> {
    let Ok(rd) = fs::read_dir(dir) else { return Vec::new() };
    rd.filter_map(Result::ok)
        .filter(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            !n.starts_with('.') && n.len() >= prefix.len() + suffix.len() && n.starts_with(prefix) && n.ends_with(suffix)
        })
        .map(|e| e.path())
        .collect()
}

fn pending_files(dst: &Path) -> R<Vec<PathBuf>> {
    let (stem, suffix) = (stem_of(dst), suffix_of(dst));
    if !glob_safe(&stem) || !glob_safe(&suffix) {
        return Err(PublishErr::Unsure);
    }
    let dir = dst.parent().unwrap_or(Path::new("."));
    Ok(glob_in(dir, &format!("{stem}.pending_"), &suffix))
}

/// 保留の版を、公開先へ入れる（apply_pending）。→ 入れた保留のファイル。保留が無い・入れられなければ None。
#[allow(clippy::too_many_arguments)]
pub fn apply_pending(
    dst: &Path,
    backup_root: &Path,
    roots: &Roots,
    opts: &Opts,
    now: chrono::NaiveDateTime,
    gate: Option<&dyn Hold>,
    on_found: Option<&dyn Fn()>,
    log: &mut Vec<String>,
) -> R<Option<PathBuf>> {
    crate::fence::check(&dst.to_string_lossy()).map_err(PublishErr::Io)?;
    let mut pending = {
        let _g = gate.map(|g| g.hold());
        pending_files(dst)?
    };
    pending.sort_by_key(|p| std::cmp::Reverse(mtime(p)));
    log.push(format!("PENDING_SCAN dir={} matched={}", dst.parent().unwrap_or(Path::new(".")).display(), pending.len()));
    let Some(newest) = pending.first().cloned() else { return Ok(None) };
    if let Some(f) = on_found {
        f();
    }
    match publish(&newest, dst, backup_root, roots, opts, true, now, gate, log) {
        Ok(_) => {
            for old in &pending[1..] {
                let _ = fs::remove_file(old);
            }
            log.push(format!("保留ファイル適用完了 {} -> {}", newest.display(), dst.display()));
            Ok(Some(newest))
        }
        // 保留ファイルの適用は最善努力。ここで失敗しても保留は残るので、これから行う抽出は止めない
        Err(PublishErr::Permission(m) | PublishErr::Io(m)) => {
            log.push(format!("PENDING_APPLY_DEFERRED pending={} target={} error={m}", newest.display(), dst.display()));
            Ok(None)
        }
        Err(PublishErr::Unsure) => Err(PublishErr::Unsure),
    }
}

fn pause(secs: f64) {
    std::thread::sleep(Duration::from_secs_f64(secs.max(0.0)));
}

/// 公開する（publish）。from_pending なら、保留のファイル src を入れる。
/// gate（鍵）を渡すと、共有を触るところだけをその鍵の中で行い、待ちは鍵の外で待つ。
#[allow(clippy::too_many_arguments)]
pub fn publish(
    src: &Path,
    dst: &Path,
    backup_root: &Path,
    roots: &Roots,
    opts: &Opts,
    from_pending: bool,
    now: chrono::NaiveDateTime,
    gate: Option<&dyn Hold>,
    log: &mut Vec<String>,
) -> R<Published> {
    crate::fence::check(&dst.to_string_lossy()).map_err(PublishErr::Io)?;
    let lock = || gate.map(|g| g.hold());
    let dst_dir = dst.parent().unwrap_or(Path::new(".")).to_path_buf();
    fs::create_dir_all(&dst_dir).map_err(io_err)?;
    let (stem, suffix) = (stem_of(dst), suffix_of(dst));
    let dst_name = dst.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut bdir = backup_root.join(&stem);
    let mut backup_enabled = opts.backup_enabled;
    let stamp = now.format("%Y%m%d_%H%M%S").to_string();
    let incoming = dst_dir.join(format!(".{dst_name}.{}.incoming", std::process::id()));
    // 控えを置く場所を用意する。使えなければローカルへ逃がし、それも駄目なら控えを諦める
    let ensure_bdir = |bdir: &mut PathBuf, backup_enabled: &mut bool, log: &mut Vec<String>| -> bool {
        if !*backup_enabled {
            return false;
        }
        if bdir.is_dir() {
            return true;
        }
        match fs::create_dir_all(&*bdir) {
            Ok(()) => true,
            Err(e) => {
                let fallback = roots.local_backup.join(&stem);
                log.push(format!("BACKUP_DIR_UNUSABLE path={} error={e} → {} へ切り替えます", bdir.display(), fallback.display()));
                match fs::create_dir_all(&fallback) {
                    Ok(()) => {
                        *bdir = fallback;
                        true
                    }
                    Err(e2) => {
                        log.push(format!("BACKUP_DISABLED_THIS_RUN error={e2} 控えを取らずに公開します"));
                        *backup_enabled = false;
                        false
                    }
                }
            }
        }
    };
    let result = (|| -> R<Published> {
        let marked_at = Instant::now();
        {
            let _g = lock();
            if from_pending {
                // 保留の版も目印の名前へ移してから置き換える（約束の W1）
                fs::rename(src, &incoming).map_err(io_err)?;
            } else {
                copy2(src, &incoming).map_err(io_err)?;
                let (a, b) = (fs::metadata(&incoming).map_err(io_err)?.len(), fs::metadata(src).map_err(io_err)?.len());
                if a != b {
                    return Err(PublishErr::Io("公開先へのコピーサイズが一致しません".into()));
                }
            }
        }
        // 照合用サイズは incoming を動かす前に確定させる
        let expected_size = fs::metadata(&incoming).map_err(io_err)?.len();
        // 目印を出してから grace は置き換えない（約束の W2）
        let grace = opts.timing.grace - marked_at.elapsed().as_secs_f64();
        if grace > 0.0 {
            log.push(format!("PUBLISH_MARK_GRACE target={} wait={grace:.2}s", dst.display()));
            pause(grace);
        }
        let started_wait = Instant::now();
        let deadline = opts.timing.deadline;
        let mut last: Option<io::Error> = None;
        let (mut backed_up, mut attempts) = (false, 0i64);
        let mut busy_left = opts.busy_first;
        while started_wait.elapsed().as_secs_f64() < deadline {
            attempts += 1;
            let step = (|| -> R<Option<Published>> {
                let _g = lock();
                if dst.exists() && backup_enabled && !backed_up && ensure_bdir(&mut bdir, &mut backup_enabled, log) {
                    let backup = bdir.join(format!("{stem}_{stamp}{suffix}"));
                    // 成功した控えは取り直さない（使用中のやり直しで、同じコピーを繰り返さないため）
                    match copy2(dst, &backup) {
                        Ok(()) => backed_up = true,
                        Err(e) => log.push(format!("PUBLISH_BACKUP_SKIP error={e}")),
                    }
                }
                if busy_left > 0 {
                    busy_left -= 1;
                    return Err(PublishErr::Permission("busy".into()));
                }
                fs::rename(&incoming, dst).map_err(|e| {
                    if is_busy(&e) {
                        last = Some(clone_err(&e));
                    }
                    io_err(e)
                })?;
                // 世代と日数で控えを整理する
                let old: Vec<PathBuf> = if backup_enabled && bdir.is_dir() {
                    if !glob_safe(&stem) || !glob_safe(&suffix) {
                        return Err(PublishErr::Unsure);
                    }
                    let mut v = glob_in(&bdir, &format!("{stem}_"), &suffix);
                    v.sort_by_key(|p| std::cmp::Reverse(mtime(p)));
                    v
                } else {
                    Vec::new()
                };
                let cutoff = SystemTime::now() - Duration::from_secs(opts.retention_days.max(1) as u64 * 86400);
                for (index, item) in old.iter().enumerate() {
                    let by_generation = (index as i64) < opts.generations;
                    let by_days = mtime(item) >= cutoff;
                    let keep = match opts.backup_mode.as_str() {
                        "days" => by_days,
                        "generations" | "" => by_generation,
                        _ => by_generation && by_days,
                    };
                    if !keep {
                        let _ = fs::remove_file(item);
                    }
                }
                let published = fs::metadata(dst).map_err(io_err)?.len();
                if published != expected_size {
                    return Err(PublishErr::Io(format!("公開後サイズ不一致 source={expected_size} target={published}")));
                }
                Ok(Some(Published::Done { path: dst.to_string_lossy().into_owned() }))
            })();
            match step {
                Ok(Some(done)) => return Ok(done),
                Ok(None) => {}
                // 使用中: 粘る（PermissionError・Windows の使用中の番号）
                Err(PublishErr::Permission(m)) => {
                    if last.is_none() {
                        // 試験用の「使用中」。OS の番号を持たない PermissionError（Python の PermissionError(13, 'Permission denied') と同じ）
                        last = Some(io::Error::new(io::ErrorKind::PermissionDenied, "Permission denied"));
                    }
                    log.push(format!("PUBLISH_BUSY_RETRY target={} 回={attempts} 理由={m}", dst.display()));
                    let gap = opts.timing.backoff[((attempts - 1) as usize).min(opts.timing.backoff.len().saturating_sub(1))];
                    pause(gap);
                }
                Err(e) => return Err(e),
            }
        }
        let waited = started_wait.elapsed().as_secs_f64();
        let reason = busy_reason(last.as_ref());
        log.push(format!("PUBLISH_BUSY_GIVEUP target={} 粘った時間={waited:.1}秒 試した回数={attempts} 理由={reason}", dst.display()));
        let _g = lock();
        if from_pending {
            fs::rename(&incoming, src).map_err(io_err)?; // 保留の名前へ戻す（次の実行でまた入れる）
            return Err(PublishErr::Permission(format!(
                "公開先が使用中のため差し替えられませんでした（{reason}／{waited:.0}秒 {attempts}回 試しました）: {}",
                dst.display()
            )));
        }
        // 保留ファイルは「次に公開できるようになるまでの 1 枚」であればよい。古い保留を消してから、新しい保留を置く
        let mut removed_old = 0;
        for item in pending_files(dst)? {
            if fs::remove_file(item).is_ok() {
                removed_old += 1;
            }
        }
        let pending = dst_dir.join(format!("{stem}.pending_{stamp}{suffix}"));
        fs::rename(&incoming, &pending).map_err(io_err)?;
        log.push(format!("公開先使用中。新しいファイルを更新保留として保存 {}（古い保留 {removed_old}件を整理）", pending.display()));
        Ok(Published::Pending {
            path: dst.to_string_lossy().into_owned(),
            pending: pending.to_string_lossy().into_owned(),
            reason,
            winerror: last.as_ref().and_then(winerror),
            waited: (waited * 10.0).round() / 10.0,
            attempts,
            advice: busy_advice(dst, last.as_ref()),
        })
    })();
    if incoming.exists() {
        // 保留の版は捨てない（途中で失敗しても、保留の名前へ戻して次の実行に回す）。新しく写した目印は消す
        if from_pending && !src.exists() {
            let _ = fs::rename(&incoming, src);
        } else {
            let _ = fs::remove_file(&incoming);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn busy_reason_without_an_error_says_so() {
        assert_eq!(busy_reason(None), "理由を取得できませんでした");
    }

    /// 段 9k: 公開先を差し替えられない理由の文は、Windows の OS の番号（5・32・33）を人が読める形にする。
    /// 期待する文は lib/navi_publish.py の BUSY_WINERROR_LABEL（Windows の CI の生の Python との突き合わせで一致していた文）。
    /// 番号は Windows でしか意味を持たないので、Windows の `cargo test` だけで走る。
    #[cfg(windows)]
    #[test]
    fn busy_reason_names_the_winerror_like_python() {
        let r = |n: i32| busy_reason(Some(&io::Error::from_raw_os_error(n)));
        assert_eq!(r(5), "アクセスが拒否されました（WinError 5）");
        assert_eq!(r(32), "別のプロセスがこのファイルを使用しています（WinError 32）");
        assert_eq!(r(33), "ファイルの一部がロックされています（WinError 33）");
        for n in [5, 32, 33] {
            assert!(is_busy(&io::Error::from_raw_os_error(n)), "{n}");
        }
        let tips = busy_advice(Path::new("D:\\x\\out.csv"), Some(&io::Error::from_raw_os_error(5)));
        assert!(tips[0].starts_with("out.csv が読み取り専用になっていないか"), "{tips:?}");
    }

    // ==== 書き手の約束（docs/SHARED_READ.md の W1〜W3） ====

    use crate::gates::Held;
    use std::cell::Cell;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Mutex;

    /// 公開先と、公開するファイル（終わったら消す）。
    struct Place {
        root: PathBuf,
        src: PathBuf,
        dst: PathBuf,
        roots: Roots,
    }

    impl Place {
        fn new(name: &str) -> Place {
            let root = std::env::temp_dir().join(format!("dr-publish-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(root.join("share")).unwrap();
            let me = Place {
                src: root.join("built.csv"),
                dst: root.join("share").join("out.csv"),
                roots: Roots { local_root: root.join("local"), local_backup: root.join("backup") },
                root,
            };
            fs::write(&me.src, "new").unwrap();
            fs::write(&me.dst, "old").unwrap();
            me
        }

        fn pending(&self) -> PathBuf {
            let p = self.root.join("share").join("out.pending_20261011_120000.csv");
            fs::write(&p, "pending").unwrap();
            p
        }

        /// 公開先のフォルダーにある目印。
        fn marks(&self) -> Vec<String> {
            let names = fs::read_dir(self.root.join("share")).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned());
            names.filter(|n| n.starts_with(".out.csv.") && n.ends_with(".incoming")).collect()
        }

        fn text(&self) -> String {
            fs::read_to_string(&self.dst).unwrap()
        }

        fn publish(&self, opts: &Opts, gate: Option<&dyn Hold>) -> R<Published> {
            let now = chrono::NaiveDateTime::default();
            publish(&self.src, &self.dst, &self.root.join("backup"), &self.roots, opts, false, now, gate, &mut Vec::new())
        }

        fn apply(&self, opts: &Opts, gate: Option<&dyn Hold>, found: Option<&dyn Fn()>) -> Option<PathBuf> {
            let now = chrono::NaiveDateTime::default();
            apply_pending(&self.dst, &self.root.join("backup"), &self.roots, opts, now, gate, found, &mut Vec::new()).unwrap()
        }
    }

    impl Drop for Place {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    fn quick(grace: f64) -> Opts {
        Opts { backup_enabled: false, timing: Timing { grace, deadline: 0.3, backoff: vec![0.05] }, ..Opts::new(3) }
    }

    /// 鍵を握るたびに、その時点で見えている物（目印の数・公開先の中身）を控える。
    struct Watch<'a> {
        place: &'a Place,
        held: AtomicBool,
        seen: Mutex<Vec<(usize, String, Instant)>>,
    }

    struct Release<'a>(&'a AtomicBool);
    impl Drop for Release<'_> {
        fn drop(&mut self) {
            self.0.store(false, Ordering::SeqCst);
        }
    }

    impl Hold for Watch<'_> {
        fn hold(&self) -> Box<dyn Held + '_> {
            assert!(!self.held.swap(true, Ordering::SeqCst), "鍵を重ねて取らない");
            self.seen.lock().unwrap().push((self.place.marks().len(), self.place.text(), Instant::now()));
            Box::new(Release(&self.held))
        }
    }

    impl<'a> Watch<'a> {
        fn new(place: &'a Place) -> Self {
            Watch { place, held: AtomicBool::new(false), seen: Mutex::new(Vec::new()) }
        }
    }

    #[test]
    fn the_real_grace_is_three_seconds_and_the_real_deadline_is_twenty() {
        let t = Timing::default();
        assert_eq!((t.grace, t.deadline), (3.0, 20.0), "docs/SHARED_READ.md の W2・W3 と同じ");
    }

    #[test]
    fn the_mark_is_out_for_the_grace_before_the_file_is_replaced() {
        let p = Place::new("mark");
        let w = Watch::new(&p);
        assert!(matches!(p.publish(&quick(0.4), Some(&w)).unwrap(), Published::Done { .. }));
        let seen = w.seen.lock().unwrap();
        // 1 回目に握るとき（目印へ写す前）と、2 回目に握るとき（置き換える前）
        assert_eq!((seen.len(), seen[0].0), (2, 0));
        assert_eq!((seen[1].0, seen[1].1.as_str()), (1, "old"), "W1: 置き換える前に目印が見える");
        assert!(seen[1].2 - seen[0].2 >= Duration::from_millis(380), "W2: 目印を出してから猶予だけ空ける（待ちは鍵の外）");
        assert_eq!((p.text().as_str(), p.marks().len()), ("new", 0));
    }

    #[test]
    fn a_pending_version_also_goes_through_the_mark() {
        let p = Place::new("pending");
        let pending = p.pending();
        let w = Watch::new(&p);
        let found = Cell::new(0);
        assert_eq!(p.apply(&quick(0.0), Some(&w), Some(&|| found.set(found.get() + i32::from(pending.exists())))), Some(pending.clone()));
        assert_eq!(found.get(), 1, "入れ始める前に 1 回だけ知らせる");
        // 一覧・目印へ移す・置き換える、の 3 回
        let seen = w.seen.lock().unwrap();
        assert_eq!(seen.iter().map(|x| x.0).collect::<Vec<_>>(), [0, 0, 1], "W1");
        assert_eq!((p.text().as_str(), pending.exists(), p.marks().len()), ("pending", false, 0));
    }

    #[test]
    fn nothing_is_said_when_there_is_no_pending_version() {
        let p = Place::new("none");
        assert_eq!(p.apply(&quick(0.0), None, Some(&|| panic!("保留が無いのに知らせた"))), None);
    }

    #[test]
    fn a_pending_version_stays_when_the_target_is_still_busy() {
        let p = Place::new("busy");
        let pending = p.pending();
        let busy = Opts { busy_first: u32::MAX, ..quick(0.0) };
        assert_eq!(p.apply(&busy, None, None), None);
        assert_eq!(fs::read_to_string(&pending).unwrap(), "pending", "W3: 保留の名前へ戻す");
        assert_eq!((p.text().as_str(), p.marks().len()), ("old", 0), "目印は残さない");
    }

    #[test]
    fn a_new_version_becomes_pending_when_the_target_is_busy() {
        let p = Place::new("busy-new");
        let busy = Opts { busy_first: u32::MAX, ..quick(0.0) };
        let Published::Pending { pending, .. } = p.publish(&busy, None).unwrap() else { panic!("公開できた") };
        assert_eq!((fs::read_to_string(pending).unwrap().as_str(), p.text().as_str(), p.marks().len()), ("new", "old", 0), "W3");
    }
}
