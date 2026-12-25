//! 対象が読み書きする場所を集める（サーバー版の「読み書きできる場所」で使う）。
//!
//! 管理する人が場所を決めるときに、いま使っている場所を見せるためと、保存のときに、足された場所だけを確かめるため。
//! クエリの式が計算で作る場所は、ここでは分からない（読む直前に fence が確かめる）。

use crate::paths::Bases;
use crate::{config, fence, joinplan, naming, pyish, queryinputs, routes::Core};
use serde_json::{Map, Value};

/// 対象が使う場所 1 つ。
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub path: String,
    /// ファイルそのものの道か（フォルダーなら false）
    pub file: bool,
}

impl Place {
    /// この場所を含むフォルダー。
    pub fn folder(&self) -> String {
        let up = std::path::Path::new(&self.path).parent().filter(|_| self.file);
        up.map_or_else(|| self.path.clone(), |p| p.to_string_lossy().into_owned())
    }
}

fn found<'a>(cfg: &'a Map<String, Value>, list: &str, id: Option<&Value>) -> Option<&'a Value> {
    cfg.get(list)?.as_array()?.iter().find(|x| id.is_some_and(pyish::truthy) && x.get("id") == id)
}

/// 1 つの対象が読み書きする場所。
pub fn of(core: &Core, b: &Bases, job: &Map<String, Value>, cfg: &Map<String, Value>) -> Vec<Place> {
    let word = |k: &str| pyish::text_or_empty(job.get(k));
    let file = |path: String| Place { path, file: true };
    let folder = |path: String| Place { path, file: false };
    let mut out = vec![folder(joinplan::output_folder(b, job, cfg))];
    match word("source").as_str() {
        "text" if !word("text_path").is_empty() => {
            let base = naming::text_or(cfg.get("text_folder"), config::TEXT_FOLDER_DEFAULT);
            out.push(file(b.resolve_in(&word("text_path"), Some(&base))));
        }
        "folder" => {
            let at = pyish::text_or_empty(crate::folderlist::normalize(job.get("folder")).get("path"));
            if !at.is_empty() {
                out.push(folder(b.resolve_path(Some(&at), None)));
            }
        }
        "join" => {
            let sources = found(cfg, "join_recipes", job.get("recipe_id")).and_then(|r| r["sources"].as_array());
            let paths = sources.into_iter().flatten().filter(|s| pyish::truthy(&s["path"]));
            out.extend(paths.map(|s| file(joinplan::join_path(b, cfg, &s["path"]))));
        }
        "mquery" => {
            let code = found(cfg, "m_queries", job.get("query_id")).map(|q| pyish::text_or_empty(q.get("code"))).unwrap_or_default();
            let (files, folders) = queryinputs::literal_paths(&code).unwrap_or_default();
            out.extend(files.iter().map(|p| file(queryinputs::place(b, p))));
            out.extend(folders.iter().map(|p| folder(queryinputs::place(b, p))));
        }
        "" | "rne" if !word("rne_path").is_empty() || !word("rne").is_empty() => out.extend(config::rne_path(core, job, cfg).map(file)),
        _ => {}
    }
    out
}

fn jobs(cfg: &Value) -> impl Iterator<Item = &Map<String, Value>> {
    cfg["jobs"].as_array().into_iter().flatten().filter_map(Value::as_object)
}

/// いまの設定の対象が使う場所。→ (対象の名前, 場所) の並び。設定を読めなければ None。
pub fn all(core: &Core) -> Option<Vec<(String, Vec<Place>)>> {
    let (cfg, b) = (config::read(core).ok()?, core.bases()?);
    let cfg = Value::Object(cfg);
    let map = cfg.as_object()?;
    Some(jobs(&cfg).map(|j| (pyish::text_or_empty(j.get("name")), of(core, &b, j, map))).collect())
}

/// これから保存する設定で、対象に足された場所のうち、使えない最初の物。→ (対象の名前, 理由)。
/// その対象に前からある場所は、場所を後から絞ったときに、名前などを直せなくならないよう、ここでは止めない（実行のときに止まる）。
pub fn newly_refused(core: &Core, now: &Value, sent: &Value) -> Option<(String, String)> {
    let b = core.bases()?;
    let (now_map, sent_map) = (now.as_object()?, sent.as_object()?);
    jobs(sent).find_map(|j| {
        let before = jobs(now).find(|x| x.get("id") == j.get("id")).map_or_else(Vec::new, |x| of(core, &b, x, now_map));
        let mut new = of(core, &b, j, sent_map).into_iter().filter(|p| !before.contains(p));
        new.find_map(|p| fence::check(&p.path).err()).map(|why| (pyish::text_or_empty(j.get("name")), why))
    })
}
