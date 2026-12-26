//! 公開してある版（GitHub の Releases）を見に行き、サーバーがその ZIP を落とす。
//!
//! ほかの PC のブラウザーから版を替えられるのは、ここを通した物だけ。画面から来た ZIP をそのまま動かすと、管理する人のパスワードを
//! 知られただけで、サーバーの PC で好きな物を動かされてしまう。だから、どの道で来た ZIP も、公開されている物と指紋（SHA-256）が同じかを確かめる。
//! 指紋は GitHub が付けた物（`digest`）を、サーバーが HTTPS で読む。外へ送るのは、この問い合わせだけ（利用者や PC のことは何も送らない）。

use crate::update::order;
use datarelay_core::paths;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const REPO: &str = "satoshi-hello-vlioilv/DataRelay";
/// 1 つの版の ZIP と、一覧の大きさの上限
const ZIP_BYTES: u64 = 200 * 1024 * 1024;
const LIST_BYTES: u64 = 4 * 1024 * 1024;
/// 一覧を覚えておく長さ（GitHub が 1 時間に答える数には限りがある）と、「もう一度確かめる」でも読み直さない長さ
const KEEP: Duration = Duration::from_secs(60 * 60);
const AGAIN: Duration = Duration::from_secs(20);
/// 名前を戻した版。これより前の `DataRelay_v….zip` は、デスクトップ版
const RENAMED: [u64; 3] = [2, 261, 0];

type Made<T> = Result<T, String>;

/// 公開してある 1 つの版。
#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    title: String,
    at: String,
    url: String,
    size: u64,
    sha256: String,
}

impl Release {
    fn public(&self) -> Value {
        json!({"version": self.version, "title": self.title, "at": self.at, "size": self.size})
    }
}

/// 落とした・受け取った物の指紋。
pub fn print_of(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// 一覧の答えから、このサーバーで動く版を取り出す（新しい順）。指紋の無い物・作りかけの物は使わない。
fn read(list: &Value) -> Vec<Release> {
    let one = |r: &Value| {
        if r["draft"] == true || r["prerelease"] == true {
            return None;
        }
        let version = r["tag_name"].as_str()?.strip_prefix('v').filter(|v| paths::safe_version(v))?;
        let (now, old) = (format!("DataRelay_v{version}.zip"), format!("DataRelayServer_v{version}.zip"));
        let named = |a: &&Value| a["name"] == *old || a["name"] == *now && order(version) >= RENAMED.to_vec();
        let zip = r["assets"].as_array()?.iter().find(named)?;
        let body = r["body"].as_str().unwrap_or("");
        let title = body.lines().next().and_then(|l| l.strip_prefix("## ")?.strip_prefix(version)).unwrap_or("").trim();
        Some(Release {
            version: version.into(),
            title: title.into(),
            at: r["published_at"].as_str().and_then(|t| t.get(..10)).unwrap_or("").into(),
            url: zip["browser_download_url"].as_str()?.into(),
            size: zip["size"].as_u64().filter(|n| *n <= ZIP_BYTES)?,
            sha256: zip["digest"].as_str()?.strip_prefix("sha256:").filter(|d| d.len() == 64)?.to_lowercase(),
        })
    };
    let mut all: Vec<Release> = list.as_array().into_iter().flatten().filter_map(one).collect();
    all.sort_by_key(|r| std::cmp::Reverse(order(&r.version)));
    all
}

/// 確かめのときの、GitHub の代わり（環境変数で決める）。配る exe そのもので替え方を試すため、どの作りでも効くが、向けられるのはこの PC の中だけ。
/// 画面からは決められない（この PC でサーバーを起こす人だけが決められ、その人はもともと好きな exe を動かせる）。
pub fn stand_in() -> Option<String> {
    std::env::var("DATARELAY_RELEASES").ok().filter(|u| on_this_pc(u))
}

pub fn on_this_pc(url: &str) -> bool {
    let port = url.strip_prefix("http://127.0.0.1:").and_then(|r| r.split('/').next());
    port.is_some_and(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
}

/// 見に行く先。試験の exe（debug）は、代わりが決まっていなければ、どこも見ない（試験のたびに外へ出ないため）。
fn source() -> Option<String> {
    stand_in().or_else(|| (!cfg!(debug_assertions)).then(|| format!("https://api.github.com/repos/{REPO}/releases?per_page=20")))
}

#[derive(Default)]
struct Seen {
    at: Option<Instant>,
    list: Vec<Release>,
}

/// 公開してある版の一覧（1 度見たら、しばらく覚えておく）。
#[derive(Default)]
pub struct Releases(Mutex<Seen>);

impl Releases {
    fn all(&self, again: bool) -> Made<Vec<Release>> {
        // 見に行くのは 1 人ずつ（待っていた人は、いま見た物を使う）
        let mut seen = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if seen.at.is_some_and(|t| t.elapsed() < if again { AGAIN } else { KEEP }) {
            return Ok(seen.list.clone());
        }
        let from = source().ok_or("この版では、公開されている版を見に行きません")?;
        let got = crate::fetch::get(&from, LIST_BYTES)?;
        let list = serde_json::from_slice(&got).map_err(|_| "GitHub の答えを読めませんでした".to_string())?;
        *seen = Seen { at: Some(Instant::now()), list: read(&list) };
        Ok(seen.list.clone())
    }

    /// 画面に出す一覧。
    pub fn show(&self, again: bool) -> Made<Value> {
        Ok(json!({"ok": true, "releases": self.all(again)?.iter().map(Release::public).collect::<Vec<_>>()}))
    }

    /// 選んだ版の ZIP を落とす。大きさと指紋が、公開されている物と同じでなければ使わない。
    pub fn bring(&self, want: &str) -> Made<Vec<u8>> {
        let r = self.all(false)?.into_iter().find(|r| r.version == want).ok_or_else(|| format!("{want} は、公開されていません"))?;
        let zip = crate::fetch::get(&r.url, r.size)?;
        match zip.len() as u64 == r.size && print_of(&zip) == r.sha256 {
            true => Ok(zip),
            false => Err(format!("落とした {want} の ZIP が、公開されている物と同じになりませんでした。もう一度試してください")),
        }
    }

    /// ほかの PC から届いた ZIP が、公開されている物か。
    pub fn known(&self, zip: &[u8]) -> Made<()> {
        let print = print_of(zip);
        let has = |again| self.all(again).map(|l| l.iter().any(|r| r.sha256 == print));
        let look = |e| format!("公開されている ZIP かどうかを確かめられないので、使いません。サーバーの PC の画面で替えてください（{e}）");
        // 出たばかりの版なら、覚えている一覧に無いことがある
        match has(false).map_err(look)? || has(true).map_err(look)? {
            true => Ok(()),
            false => Err("公開されている ZIP と中身が違うので、使いません。GitHub の Releases から落とした DataRelay_v….zip を、そのまま落としてください".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str, name: &str) -> Value {
        json!({"tag_name": tag, "draft": false, "prerelease": false, "published_at": "2026-12-26T01:02:03Z", "body": format!("## {} 題\n\n本文", tag.trim_start_matches('v')),
               "assets": [{"name": "DataRelay.exe", "size": 1, "digest": format!("sha256:{}", "0".repeat(64)), "browser_download_url": "https://example.com/x"},
                          {"name": name, "size": 10, "digest": format!("sha256:{}", "A".repeat(64)), "browser_download_url": "https://example.com/z"}]})
    }

    #[test]
    fn only_zips_this_server_can_use_are_listed() {
        let mut list = json!([
            release("v2.260.0", "DataRelayServer_v2.260.0.zip"),
            release("v2.262.0", "DataRelay_v2.262.0.zip"),
            release("v2.248.0", "DataRelay_v2.248.0.zip"),
            release("v2.263.0", "DataRelay_v9.9.9.zip"),
            release("v2.264.0", "DataRelay_v2.264.0.zip"),
            release("v2.265.0", "DataRelay_v2.265.0.zip"),
            release("v../x", "DataRelay_v../x.zip")
        ]);
        list[4]["draft"] = json!(true);
        list[5]["assets"][1].as_object_mut().unwrap().remove("digest");
        let got = read(&list);
        assert_eq!(
            got.iter().map(|r| r.version.as_str()).collect::<Vec<_>>(),
            ["2.262.0", "2.260.0"],
            "デスクトップ版・作りかけ・指紋の無い物は出さない"
        );
        assert_eq!((got[0].title.as_str(), got[0].at.as_str(), got[0].sha256.as_str()), ("題", "2026-12-26", "a".repeat(64).as_str()));
        assert!(read(&json!({"message": "rate limit"})).is_empty());
    }

    #[test]
    fn the_print_is_the_usual_one() {
        assert_eq!(print_of(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }
}
