//! 対象が読み書きしてよい場所の決まり（サーバー版だけ）。
//!
//! サーバー版は、サーバーを動かす利用者の権限でファイルを読み書きする。編集する人が道を打ち込めば、その利用者に見える物は何でも
//! 開けてしまうので、次の 2 つで絞る。
//!   1. アプリ自身の置き場（設定・利用者の一覧・ログ・作業中のファイル）は、だれの対象にも使わせない。出力先の既定（data の下）だけは除く。
//!   2. 管理する人が場所を決めたら（置き場の places.json）、その中だけにする。決めていなければ、1 だけを守る。
//!
//! 画面から届いたときだけでなく、読む・公開する直前にも確かめる（クエリの式は、場所を計算で作れるため）。ワーカー（子プロセス）も
//! 同じ環境変数と置き場を受け継ぐので、同じ決まりで動く。places.json が読めないときは、どこも使わせない。
//!
//! デスクトップ版は使う人が自分の権限で動かすので、何も絞らない（`ENV` が無ければ働かない）。

use crate::paths;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// サーバー版が立てる印。
pub const ENV: &str = "DATARELAY_FENCE";
const FILE: &str = "places.json";

/// 場所 1 つ。
#[derive(Clone, Debug)]
pub struct Root {
    /// 管理する人が書いた道
    given: String,
    /// その実体（ネットワークドライブなら、もとの共有）
    real: String,
}

#[derive(Clone, Debug)]
pub struct Fence {
    /// アプリ自身の置き場（書いた道と、その実体）
    home: Root,
    /// 使ってよい場所。空なら、置き場のほかはどこでも
    roots: Vec<Root>,
}

/// 比べる形: 区切りごとの名前。Windows は大文字と小文字を区別しない。
fn parts(p: &str) -> Vec<String> {
    let same = |s: &str| if cfg!(windows) { s.to_lowercase() } else { s.to_string() };
    let at_share = p.starts_with(r"\\") && cfg!(windows);
    let cut = |c: char| c == '/' || cfg!(windows) && c == '\\';
    at_share.then(|| r"\\".to_string()).into_iter().chain(p.split(cut).filter(|s| !s.is_empty()).map(same)).collect()
}

/// p が dir そのものか、その下か（字だけで見る）。
fn inside(p: &str, dir: &str) -> bool {
    let (p, dir) = (parts(p), parts(dir));
    p.len() >= dir.len() && p[..dir.len()] == dir[..]
}

/// 「..」を畳んだ道（ファイルには触らない）。
fn folded(p: &str) -> String {
    if cfg!(windows) {
        return std::path::absolute(p).map_or_else(|_| p.to_string(), |x| x.to_string_lossy().into_owned());
    }
    let mut out: Vec<&str> = vec![];
    for x in p.split('/') {
        match x {
            "" | "." => {}
            ".." => {
                out.pop();
            }
            _ => out.push(x),
        }
    }
    format!("/{}", out.join("/"))
}

impl Root {
    pub fn new(given: &str) -> Root {
        Root { given: folded(given), real: paths::resolve(given) }
    }
    /// この場所そのものか、その下か（ファイルには触らない）。
    pub fn holds(&self, p: &str) -> bool {
        let p = folded(p);
        inside(&p, &self.given) || inside(&p, &self.real)
    }
}

impl Fence {
    pub fn new(home: &Path, roots: &[String]) -> Fence {
        Fence { home: Root::new(&home.to_string_lossy()), roots: roots.iter().map(|r| Root::new(r)).collect() }
    }

    /// この絶対の道を使ってよいか。だめなら、画面に出す理由。
    pub fn check(&self, path: &str) -> Result<(), String> {
        if [r"\\.\", r"\\?\", r"\??\"].iter().any(|x| path.starts_with(x)) || path.contains('\0') {
            return Err(format!("この書き方の場所は使えません: {path}"));
        }
        let text = folded(path);
        let out = || Err(format!("使ってよい場所の外です: {path}（管理する人が、共通設定の「読み書きできる場所」で決めています）"));
        // 先に字だけで見る。外の道は、在るかどうかも確かめない（知らないサーバーへ、つなぎに行かないため）
        let own = self.home.holds(&text) && self.holds_output(&text);
        if !own && !self.roots.is_empty() && !self.roots.iter().any(|r| r.holds(&text)) {
            return out();
        }
        // 途中のリンクが外を指していても、実体で見分ける
        let real = paths::resolve(&text);
        if self.home.holds(&text) || self.home.holds(&real) {
            return match self.holds_output(&real) {
                true => Ok(()),
                false => Err(format!("アプリ自身の置き場なので使えません: {path}")),
            };
        }
        if self.roots.is_empty() || self.roots.iter().any(|r| r.holds(&real)) {
            return Ok(());
        }
        out()
    }

    /// 置き場の中で、出力先として使ってよい所か（data の下。設定の DB がある data/Config は除く）。
    fn holds_output(&self, p: &str) -> bool {
        [&self.home.given, &self.home.real].iter().any(|h| {
            let data = paths::join(h, "data");
            inside(p, &data) && !inside(p, &paths::join(&data, "Config"))
        })
    }
}

fn file() -> PathBuf {
    paths::local_root().join(FILE)
}

/// 決めてある場所。まだ決めていなければ空。読めなければ None。
pub fn folders() -> Option<Vec<String>> {
    match std::fs::read(file()) {
        Ok(b) => read(&b),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(vec![]),
        Err(_) => None,
    }
}

fn read(b: &[u8]) -> Option<Vec<String>> {
    let v: Value = serde_json::from_slice(b).ok()?;
    v["folders"].as_array()?.iter().map(|x| x.as_str().map(str::to_string)).collect()
}

/// 場所を決め直す。書きかけを読ませないよう、別の名前で書いてから入れ替える。
pub fn save(folders: &[String]) -> Result<(), String> {
    let (to, part) = (file(), file().with_extension("json.new"));
    let text = serde_json::to_vec_pretty(&json!({"folders": folders})).unwrap_or_default();
    std::fs::write(&part, text).and_then(|_| std::fs::rename(&part, &to)).map_err(|e| format!("場所の一覧を保存できませんでした: {e}"))
}

/// いまの決まり。場所の一覧が同じあいだは、作った物を使い回す（共有の実体を毎回聞きに行かない）。
fn now() -> Result<Fence, String> {
    static KEPT: Mutex<Option<(PathBuf, Vec<String>, Fence)>> = Mutex::new(None);
    let roots = folders().ok_or("読み書きできる場所の一覧（places.json）が読めないため、どの場所も使えません。管理する人が、共通設定の「読み書きできる場所」で決め直してください")?;
    let home = paths::local_root();
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, _, f)) = kept.as_ref().filter(|(h, r, _)| *h == home && *r == roots) {
        return Ok(f.clone());
    }
    let f = Fence::new(&home, &roots);
    // つながらない共有は、つながったときに実体が変わるので、まだ覚えない
    if roots.iter().all(|r| Path::new(r).is_dir()) {
        *kept = Some((home, roots, f.clone()));
    }
    Ok(f)
}

pub fn active() -> bool {
    std::env::var_os(ENV).is_some()
}

/// 対象が、この絶対の道を使ってよいか。デスクトップ版では、いつもよい。
pub fn check(path: &str) -> Result<(), String> {
    if !active() {
        return Ok(());
    }
    now()?.check(path)
}

/// 使ってよい場所にある、ファイルか。使えない場所なら、在るかどうかも答えない（無いのと同じ）。
pub fn is_file(path: &str) -> bool {
    check(path).is_ok() && Path::new(path).is_file()
}

/// 使ってよい場所にある、フォルダーか。
pub fn is_dir(path: &str) -> bool {
    check(path).is_ok() && Path::new(path).is_dir()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Room(PathBuf);
    impl Room {
        fn new(name: &str) -> Room {
            let d = std::env::temp_dir().join(format!("datarelay-fence-{name}-{}", std::process::id()));
            std::fs::remove_dir_all(&d).ok();
            for x in ["home/data/Config", "home/data/output", "home/secrets", "share/sub", "share2", "other"] {
                std::fs::create_dir_all(d.join(x)).unwrap();
            }
            Room(d)
        }
        fn at(&self, p: &str) -> String {
            p.split('/').fold(self.0.clone(), |d, x| d.join(x)).to_string_lossy().into_owned()
        }
        fn fence(&self, roots: &[&str]) -> Fence {
            Fence::new(Path::new(&self.at("home")), &roots.iter().map(|r| self.at(r)).collect::<Vec<_>>())
        }
    }
    impl Drop for Room {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).ok();
        }
    }

    #[test]
    fn the_apps_own_place_is_never_open_but_its_output_is() {
        let r = Room::new("own");
        for f in [r.fence(&[]), r.fence(&["share"]), r.fence(&["home"])] {
            for bad in
                ["home", "home/accounts.json", "home/secrets/x", "home/data/Config/app_settings.sqlite3", "home/data/output/../Config/a"]
            {
                assert!(f.check(&r.at(bad)).is_err(), "{bad}");
            }
            for good in ["home/data/output/a.csv", "home/data/output/まだ無い/a.csv", "home/data/b.csv"] {
                assert_eq!(f.check(&r.at(good)), Ok(()), "{good}");
            }
        }
        assert!(r.fence(&[]).check(&r.at("other/a.csv")).is_ok(), "場所を決めていなければ、ほかはどこでも");
    }

    #[test]
    fn only_inside_the_chosen_places() {
        let r = Room::new("in");
        let f = r.fence(&["share", "まだ無い場所"]);
        for good in ["share", "share/a.csv", "share/sub/無い/a.csv", "share/sub/../a.csv", "まだ無い場所/a.csv"] {
            assert_eq!(f.check(&r.at(good)), Ok(()), "{good}");
        }
        for bad in ["other/a.csv", "share2/a.csv", "share/../other/a.csv", "share/無い/../../other/a", ""] {
            assert!(f.check(&r.at(bad)).is_err(), "{bad}");
        }
        for bad in [r"\\.\PhysicalDrive0", r"\\?\C:\x", "a\0b", ""] {
            assert!(f.check(bad).is_err(), "{bad:?}");
        }
        if cfg!(windows) {
            assert!(f.check(&r.at("share/sub").to_uppercase()).is_ok(), "大文字と小文字は同じ");
        }
    }

    #[cfg(unix)]
    #[test]
    fn links_are_followed_to_where_they_really_are() {
        let r = Room::new("link");
        std::os::unix::fs::symlink(r.at("other"), r.at("share/out")).unwrap();
        std::os::unix::fs::symlink(r.at("home/secrets"), r.at("other/keys")).unwrap();
        std::os::unix::fs::symlink(r.at("share"), r.at("alias")).unwrap();
        assert!(r.fence(&["share"]).check(&r.at("share/out/a.csv")).is_err(), "中のリンクで外へは出られない");
        assert!(r.fence(&[]).check(&r.at("other/keys/a")).is_err(), "遠回りしても、置き場には届かない");
        let f = r.fence(&["alias"]);
        assert!(f.check(&r.at("alias/a.csv")).is_ok() && f.check(&r.at("share/a.csv")).is_ok(), "別の名前で決めても、同じ場所");
    }

    #[test]
    fn the_way_a_place_is_written_does_not_matter() {
        // 決めた場所も、比べる相手も、同じ形に直してから比べる（Windows では、ドライブの無い道にドライブが付く）
        let top = Root::new("/s/./部門");
        for good in ["/s/部門", "/s/部門/日次", "/s/x/../部門/日次", "/s/./部門"] {
            assert!(top.holds(good), "{good}");
        }
        for bad in ["/s", "/s/部門別", "/s/部門/../ほか"] {
            assert!(!top.holds(bad), "{bad}");
        }
    }

    #[test]
    fn a_list_that_cannot_be_read_is_not_an_empty_list() {
        assert_eq!(read(br#"{"folders":["a"]}"#), Some(vec!["a".to_string()]));
        for bad in [&b""[..], b"{", b"{}", br#"{"folders":[1]}"#, br#"["a"]"#] {
            assert_eq!(read(bad), None);
        }
    }
}
