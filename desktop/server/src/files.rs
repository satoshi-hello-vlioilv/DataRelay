//! サーバーの中のフォルダーを開いて、中身を答える（POST /api/server/files）。
//!
//! 窓の版の「参照」は Windows の選ぶ画面を開くが、サーバーで開くとサーバーの画面に出てしまう。
//! 代わりに、ここが中身を答え、画面（ui/files.js）が選ぶ小窓を描く。読むだけで、作る・消す・開くことはしない。
//!
//! 使えるのは「編集する人」から。開ける範囲は、対象が読み書きできる場所（datarelay_core::fence）と同じ。管理する人は、その場所を決めたり
//! 共通設定に書いたりするので、サーバーの置き場のほかはどこでも開ける。

use datarelay_core::version::local_time;
use serde_json::{json, Value};
use std::fs::Metadata;
use std::path::{Path, PathBuf};

/// 1 つのフォルダーで返す数の上限（フォルダーとファイルを、それぞれこの数まで）。残りは数だけ返し、画面が名前での絞り込みを勧める。
const LIMIT: usize = 2000;

/// その場所を開いてよいか。だめなら理由。
pub type May<'a> = &'a dyn Fn(&Path) -> Result<(), String>;

/// 開く場所。無い場所なら、いちばん近い、ある所まで上がる（消えたフォルダーを指していても、続きを探せるように）。
/// 返すのは（開くフォルダー, 道がファイルを指していればその名前, 道の場所が在ったか）。
fn open_at(path: &Path, may: May) -> Option<(PathBuf, Option<String>, bool)> {
    if path.is_file() {
        return Some((path.parent()?.into(), path.file_name().map(|n| n.to_string_lossy().into_owned()), true));
    }
    let found = path.ancestors().find(|p| may(p).is_ok() && p.is_dir())?;
    Some((found.into(), None, found == path))
}

/// 上から順の道（ドライブ → … → いまの場所）。
fn trail(dir: &Path, may: May) -> Vec<Value> {
    let mut all: Vec<Value> = dir
        .ancestors()
        .filter(|p| !p.as_os_str().is_empty() && may(p).is_ok())
        .map(|p| {
            let full = p.to_string_lossy();
            let short = full.trim_end_matches(['\\', '/']);
            let name = p.file_name().map(|n| n.to_string_lossy().into_owned());
            json!({"name": name.unwrap_or_else(|| if short.is_empty() { full.to_string() } else { short.to_string() }), "path": full})
        })
        .collect();
    all.reverse();
    all
}

/// 欲しい物。
#[derive(Default)]
pub struct Want {
    /// フォルダーだけ（ファイルは数えるだけで返さない）
    pub folders: bool,
    /// 選べる種類（".txt" など、小文字の拡張子）。空ならすべて
    pub exts: Vec<String>,
    /// 名前に入っている字（小文字）。空ならすべて
    pub find: String,
}

impl Want {
    fn kind(&self, name: &str) -> bool {
        !self.folders && (self.exts.is_empty() || self.exts.iter().any(|e| name.to_lowercase().ends_with(e.as_str())))
    }
}

#[cfg(windows)]
fn unseen(m: &Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    // 「システム」だけの物は隠さない。アイコンを変えたフォルダー（Box などの同期フォルダー）に付くことがあり、エクスプローラーでも見える
    const HIDDEN: u32 = 0x2;
    m.file_attributes() & HIDDEN != 0
}
#[cfg(not(windows))]
fn unseen(_: &Metadata) -> bool {
    false
}

/// サーバーのドライブ。
#[cfg(windows)]
fn drives() -> Vec<String> {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetLogicalDrives() -> u32;
    }
    // 引数も後始末も無い問い合わせ。ドライブごとに、在るかどうかの 1 ビットが返る（つながらない共有を待たない）
    let bits = unsafe { GetLogicalDrives() };
    (0..26u8).filter(|i| bits & (1 << i) != 0).map(|i| format!("{}:\\", (b'A' + i) as char)).collect()
}
#[cfg(not(windows))]
fn drives() -> Vec<String> {
    vec!["/".into()]
}

struct Item {
    name: String,
    size: u64,
    at: Option<std::time::SystemTime>,
}

/// path の中身。may は、開いてよい場所か。
pub fn list(path: &Path, want: &Want, may: May) -> Result<Value, String> {
    let raw = path.to_string_lossy();
    if raw.starts_with(r"\\.\") || raw.starts_with(r"\\?\") {
        return Err("この場所は開けません".into());
    }
    may(path)?;
    let (dir, file, there) = open_at(path, may).ok_or_else(|| format!("見つかりません: {raw}"))?;
    let read = std::fs::read_dir(&dir).map_err(|e| {
        let why = if e.kind() == std::io::ErrorKind::PermissionDenied {
            "サーバーに、読む権限がありません"
        } else {
            "読めませんでした"
        };
        format!("「{}」を開けません（{why}）", dir.display())
    })?;
    let (mut dirs, mut files, mut other) = (vec![], vec![], 0usize);
    for e in read.flatten() {
        let Ok(kind) = e.file_type() else { continue };
        // リンクは、指している先で見る
        let to = if kind.is_symlink() { std::fs::metadata(e.path()) } else { e.metadata() };
        let Ok(m) = to else {
            // 指している先を、いまは読めないフォルダー（つながっていない同期フォルダーなど）。在ることは見せ、開けない理由は開いたときに言う
            if want.folders && kind.is_symlink() {
                dirs.push(Item { name: e.file_name().to_string_lossy().into_owned(), size: 0, at: None });
            }
            continue;
        };
        if unseen(&m) {
            continue;
        }
        let name = e.file_name().to_string_lossy().into_owned();
        if !want.find.is_empty() && !name.to_lowercase().contains(&want.find) {
            continue;
        }
        let item = Item { name, size: m.len(), at: m.modified().ok() };
        if m.is_dir() {
            dirs.push(item);
        } else if want.kind(&item.name) {
            files.push(item);
        } else {
            other += 1;
        }
    }
    dirs.sort_by_cached_key(|d| d.name.to_lowercase());
    // 選ぶのは、たいてい届いたばかりの物なので、新しい順
    files.sort_by_cached_key(|f| (std::cmp::Reverse(f.at), f.name.to_lowercase()));
    let cut = dirs.len().saturating_sub(LIMIT) + files.len().saturating_sub(LIMIT);
    let rows = |v: &[Item]| -> Vec<Value> {
        v.iter().take(LIMIT).map(|x| json!({"name": x.name, "size": x.size, "at": x.at.map(|t| local_time(t, "%Y-%m-%d %H:%M"))})).collect()
    };
    Ok(json!({
        "ok": true, "at": dir.to_string_lossy(), "sep": std::path::MAIN_SEPARATOR.to_string(), "trail": trail(&dir, may), "file": file, "there": there,
        "drives": drives().into_iter().filter(|d| may(Path::new(d)).is_ok()).collect::<Vec<_>>(), "dirs": rows(&dirs), "files": rows(&files), "other": other, "cut": cut, "found": !want.find.is_empty(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{Duration, SystemTime};

    const ANY: May = &|_| Ok(());

    fn names(v: &Value, k: &str) -> Vec<String> {
        v[k].as_array().unwrap().iter().map(|x| x["name"].as_str().unwrap().into()).collect()
    }

    fn home(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("datarelay-files-{name}-{}", std::process::id()));
        fs::remove_dir_all(&d).ok();
        fs::create_dir_all(d.join("月次")).unwrap();
        fs::create_dir_all(d.join("Daily")).unwrap();
        for (n, ago) in [("古い.txt", 900), ("新しい.TXT", 1), ("絵.png", 5)] {
            let f = fs::File::create(d.join(n)).unwrap();
            f.set_modified(SystemTime::now() - Duration::from_secs(ago)).unwrap();
        }
        d
    }

    #[test]
    fn newest_first_and_only_the_kinds_asked_for() {
        let d = home("list");
        let v = list(&d, &Want { exts: vec![".txt".into()], ..Want::default() }, ANY).unwrap();
        assert_eq!(
            (names(&v, "dirs"), names(&v, "files")),
            (vec!["Daily".into(), "月次".into()], vec!["新しい.TXT".into(), "古い.txt".into()])
        );
        assert_eq!((&v["other"], &v["there"], &v["file"], &v["cut"]), (&json!(1), &json!(true), &Value::Null, &json!(0)));
        assert_eq!(names(&list(&d, &Want::default(), ANY).unwrap(), "files").len(), 3);
        let v = list(&d, &Want { folders: true, ..Want::default() }, ANY).unwrap();
        assert_eq!((names(&v, "files").len(), &v["other"]), (0, &json!(3)), "フォルダーを選ぶときは、ファイルを出さない");
        let v = list(&d, &Want { find: "い.t".into(), ..Want::default() }, ANY).unwrap();
        assert_eq!((names(&v, "dirs").len(), names(&v, "files")), (0, vec!["新しい.TXT".into(), "古い.txt".to_string()]));
        fs::remove_dir_all(d).ok();
    }

    #[test]
    fn a_file_opens_its_folder_and_a_lost_place_opens_the_nearest() {
        let d = home("lost");
        let v = list(&d.join("古い.txt"), &Want::default(), ANY).unwrap();
        assert_eq!((v["at"].as_str(), v["file"].as_str()), (d.to_str(), Some("古い.txt")));
        let v = list(&d.join("無い").join("もっと無い"), &Want::default(), ANY).unwrap();
        assert_eq!((v["at"].as_str(), &v["there"]), (d.to_str(), &json!(false)));
        let t = v["trail"].as_array().unwrap();
        assert_eq!(t.last().unwrap()["path"].as_str(), d.to_str());
        assert!(t.iter().all(|x| Path::new(x["path"].as_str().unwrap()).is_dir()), "道のどこを押しても開ける");
        assert!(list(Path::new(r"\\.\PhysicalDrive0"), &Want::default(), ANY).is_err());
        assert!(!drives().is_empty());
        // 開いてよい場所が決まっていれば、その上へは出さない
        let only = |p: &Path| if p.starts_with(&d) { Ok(()) } else { Err("外です".to_string()) };
        let v = list(&d.join("月次"), &Want::default(), &only).unwrap();
        assert_eq!((names(&v, "trail").len(), &v["drives"]), (2, &json!([])));
        assert_eq!(list(d.parent().unwrap(), &Want::default(), &only), Err("外です".into()));
        fs::remove_dir_all(d).ok();
    }
}
