//! できたファイルを、ブラウザーへ渡す（/api/server/outputs・/api/server/take）。
//!
//! 渡すのは、対象の出力として決まる物だけ（datarelay_core::outputs）。画面からは「どの対象の・どの値の・どの形式か」だけを受け取り、
//! ファイルの場所は受け取らない。サーバーの置き場（利用者の一覧・設定・パスワードの控え）の中にある物も渡さない。
//!
//! 公開先は直接開かず、手元の写し（localcopy）を送る。送っているあいだに次の実行が公開しても、中身が混ざらず、公開も止めない。
//! 大きいファイルでもメモリに載せないよう、読みながら送る。2 つ以上は、手元で ZIP に固めてから送る。

use axum::body::{Body, Bytes};
use axum::http::Response;
use chrono::{Datelike, Timelike};
use datarelay_core::outputs::{self, JobOutputs, Output};
use datarelay_core::version::local_time;
use datarelay_core::{localcopy, masters, paths, Core};
use futures_core::Stream;
use serde_json::{json, Map, Value};
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::Path;
use std::pin::Pin;
use std::task::{Context, Poll};
use tokio::sync::mpsc;

/// 1 度に送る大きさと、送り先が遅いときに先に読んでおく個数。
const PIECE: usize = 256 * 1024;
const AHEAD: usize = 4;

/// 欲しい物。値と形式が None なら、その対象のすべて（2 つ以上あれば ZIP）。
pub struct Want {
    pub job: String,
    pub one: Option<(String, String)>,
}

impl Want {
    pub fn read(sent: impl Fn(&str) -> Option<String>) -> Option<Want> {
        let one = match (sent("value"), sent("format")) {
            (v, Some(f)) => Some((v.unwrap_or_default(), f)),
            _ => None,
        };
        Some(Want { job: sent("job").filter(|j| !j.is_empty())?, one })
    }
}

/// 渡す用意ができた物（写しを開いてある）。
pub struct Ready {
    /// 受け取る側での名前
    pub name: String,
    files: Vec<Piece>,
}

struct Piece {
    name: String,
    file: File,
    size: u64,
    /// 公開先の更新時刻（ZIP の中の日付に使う）
    at: std::time::SystemTime,
}

/// サーバーの置き場の中の物か。出力先の既定（data の下）だけは除く。設定の DB（data/Config）は渡さない。
fn kept_inside(path: &Path, home: &Path) -> bool {
    let real = |p: &Path| std::fs::canonicalize(p).ok();
    let (Some(path), Some(home)) = (real(path), real(home)) else { return true };
    let data = home.join("data");
    path.starts_with(&home) && (!path.starts_with(&data) || path.starts_with(data.join("Config")))
}

fn found(core: &Core, only: Option<&str>) -> Result<Vec<JobOutputs>, String> {
    let mut all = outputs::find(core, only).ok_or("対象の一覧を読めませんでした。少し待ってから、もう一度試してください")?;
    let home = paths::local_root();
    all.iter_mut().for_each(|j| j.files.retain(|f| !kept_inside(Path::new(&f.path), &home)));
    Ok(all)
}

/// 対象ごとの、できているファイル（まだ無い対象は、空の並び）。
pub fn list(core: &Core) -> Result<Value, String> {
    let one = |f: &Output| {
        let m = std::fs::metadata(&f.path).ok()?;
        Some(json!({"value": f.value, "format": f.format, "name": paths::py_name(&f.path), "size": m.len(),
                    "at": m.modified().ok().map(|t| local_time(t, "%Y-%m-%d %H:%M"))}))
    };
    let jobs: Map<String, Value> =
        found(core, None)?.into_iter().map(|j| (j.id, j.files.iter().filter_map(one).collect::<Vec<_>>().into())).collect();
    Ok(json!({"ok": true, "jobs": jobs}))
}

/// 欲しい物の写しを作り、開く。返す理由の文は、そのまま画面へ出す。
pub fn ready(core: &Core, want: &Want) -> Result<Ready, String> {
    let job = found(core, Some(&want.job))?.pop().ok_or("対象が見つかりません。一覧を読み直してください")?;
    let wanted = |f: &&Output| want.one.as_ref().is_none_or(|(v, k)| *v == f.value && k == f.format);
    let picked: Vec<&Output> = job.files.iter().filter(wanted).collect();
    if picked.is_empty() {
        return Err("このファイルは、いまはありません。実行し直すと、受け取れるようになります".into());
    }
    let names = inside_names(&picked);
    let mut files = vec![];
    for (f, name) in picked.iter().zip(names) {
        // 写したらすぐ開く。後の写しで置き場が一杯になって古い写しが消されても、開いてあれば読める
        let copy = localcopy::read_copy(&f.path, &|m| core.log(m)).map_err(|e| e.reason(&f.path))?;
        let open = || -> io::Result<Piece> {
            let file = File::open(&copy)?;
            Ok(Piece { name, size: file.metadata()?.len(), file, at: std::fs::metadata(&f.path)?.modified()? })
        };
        files.push(open().map_err(|_| "ファイルを読めませんでした。もう一度試してください")?);
    }
    let name = match &files[..] {
        [one] => one.name.clone(),
        _ => format!("{}.zip", plain(&job.name)),
    };
    Ok(Ready { name, files })
}

/// ファイルの名前に使えない字を直す。
fn plain(s: &str) -> String {
    let t: String = s.chars().map(|c| if c.is_control() || r#"\/:*?"<>|"#.contains(c) { '_' } else { c }).collect();
    let t = t.trim().trim_end_matches('.');
    if t.is_empty() {
        "ファイル".into()
    } else {
        t.into()
    }
}

/// 受け取る側での名前。値ごとに別のフォルダーへ同じ名前で出す対象は、値のフォルダーに分ける（ZIP の中で重ならないように）。
fn inside_names(files: &[&Output]) -> Vec<String> {
    let names: Vec<String> = files.iter().map(|f| paths::py_name(&f.path)).collect();
    let twice = |n: &String| names.iter().filter(|x| x.to_lowercase() == n.to_lowercase()).count() > 1;
    files.iter().zip(&names).map(|(f, n)| if twice(n) { format!("{}/{n}", plain(&f.value)) } else { n.clone() }).collect()
}

impl Ready {
    /// 送る 1 つのファイルにする。2 つ以上なら、手元で ZIP に固める（固め終えてから送るので、途中の失敗は送る前に分かる）。
    pub fn pack(mut self) -> io::Result<Parcel> {
        if self.files.len() == 1 {
            let one = self.files.remove(0);
            return Ok(Parcel { name: self.name, file: one.file, size: one.size, _made: None });
        }
        let made = Made(paths::join(&localcopy::cache_dir(), &format!("take-{}.tmp", uuid::Uuid::new_v4().simple())));
        let mut z = zip::ZipWriter::new(io::BufWriter::with_capacity(PIECE, File::create(&made.0)?));
        for f in &mut self.files {
            z.start_file(f.name.as_str(), zip_options(f))?;
            io::copy(&mut io::BufReader::with_capacity(PIECE, &mut f.file), &mut z)?;
        }
        z.finish()?.flush()?;
        let file = File::open(&made.0)?;
        Ok(Parcel { name: self.name, size: file.metadata()?.len(), file, _made: Some(made) })
    }
}

/// 送る物。
pub struct Parcel {
    pub name: String,
    size: u64,
    file: File,
    /// 固めた ZIP。閉じたあとに消す（欄は上から順に片づくので、file より下に置く）
    _made: Option<Made>,
}

struct Made(String);
impl Drop for Made {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

impl Parcel {
    /// 読みながら送る。
    pub fn send(self) -> Response<Body> {
        let quoted = masters::url_quote(&self.name).replace('/', "%2F");
        let head = Response::builder()
            .header("Content-Type", "application/octet-stream")
            .header("Content-Length", self.size)
            .header("Content-Disposition", format!("attachment; filename*=UTF-8''{quoted}"))
            .header("Cache-Control", "no-store")
            .header("X-Content-Type-Options", "nosniff")
            .header("X-DR-By", "server");
        let (to, from) = mpsc::channel(AHEAD);
        tokio::task::spawn_blocking(move || {
            let mut all = self; // 丸ごと受け取る（file だけだと、固めた ZIP を送り始めたところで消してしまう）
            loop {
                let mut b = vec![0; PIECE];
                let got = all.file.read(&mut b);
                let end = !matches!(got, Ok(n) if n > 0);
                let piece = got.map(|n| {
                    b.truncate(n);
                    Bytes::from(b)
                });
                // 受け取る側がやめたら、読むのもやめる。読めなくなったら打ち切る（欠けた物を、できあがりとして受け取らせない）
                if (end && piece.is_ok()) || to.blocking_send(piece).is_err() || end {
                    return;
                }
            }
        });
        head.body(Body::from_stream(Pieces(from))).unwrap_or_default()
    }
}

/// すでに縮めてある形式は、そのまま入れる。日付は、公開先の更新時刻。
fn zip_options(f: &Piece) -> zip::write::SimpleFileOptions {
    let packed = [".xlsx", ".parquet"].iter().any(|x| f.name.to_lowercase().ends_with(x));
    let how = if packed { zip::CompressionMethod::Stored } else { zip::CompressionMethod::Deflated };
    let t = chrono::DateTime::<chrono::Local>::from(f.at);
    let (y, part) = (t.year().clamp(1980, 2107) as u16, |n: u32| n as u8);
    let at =
        zip::DateTime::from_date_and_time(y, part(t.month()), part(t.day()), part(t.hour()), part(t.minute()), part(t.second().min(59)));
    zip::write::SimpleFileOptions::default().compression_method(how).last_modified_time(at.unwrap_or_default())
}

struct Pieces(mpsc::Receiver<io::Result<Bytes>>);
impl Stream for Pieces {
    type Item = io::Result<Bytes>;
    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context) -> Poll<Option<Self::Item>> {
        self.0.poll_recv(cx)
    }
}
