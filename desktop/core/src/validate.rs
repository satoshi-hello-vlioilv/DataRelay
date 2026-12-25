//! 事前診断 POST /api/validate（lib/navi_web.py の validate）。設定が本当に使えるかを、種類ごとに 1 項目ずつ並べて答える。
//!
//! 見る順（Python と同じ）: DLL・ランタイム → 接続情報 → RNE の基本フォルダー → RNE の対象（RNE・出力先）→ 結合 → クエリ → テキスト →
//! 同時出力 → ACCDB の空テンプレート。
//!
//! 見つからない RNE は、近くを名前で探して候補を添える（`nearby`）。クエリは、式に書いた場所が在るかも見る。
use crate::config::{self, Pass};
use crate::http::{Ask, Reply};
use crate::{export, fence, login, masters, naming, navidiag, naviscan as ns, nearby, paths, pyish, routes::Core, settings};
use serde_json::{json, Map, Value};
use std::path::PathBuf;

type R<T> = Result<T, Pass>;

fn is_file(p: &str) -> bool {
    std::fs::metadata(p).map(|m| m.is_file()).unwrap_or(false)
}

fn is_dir(p: &str) -> bool {
    std::fs::metadata(p).map(|m| m.is_dir()).unwrap_or(false)
}

/// 項目の並び（add）。
struct Checks(Vec<Value>);

impl Checks {
    fn add(&mut self, group: &str, label: &str, ok: bool, detail: &str, level: Option<&str>, extra: Value) {
        let mut m = Map::new();
        m.insert("group".into(), json!(group));
        m.insert("label".into(), json!(label));
        m.insert("ok".into(), json!(ok));
        m.insert("level".into(), json!(level.unwrap_or(if ok { "ok" } else { "error" })));
        m.insert("detail".into(), json!(detail));
        if let Value::Object(e) = extra {
            m.extend(e);
        }
        self.0.push(Value::Object(m));
    }
}

/// 対象の名前（`j.get('name','対象')`。字でなければ Python が落ちるので Pass）。
fn name_of(j: &Map<String, Value>) -> R<String> {
    match j.get("name") {
        None => Ok("対象".into()),
        Some(Value::String(s)) => Ok(s.clone()),
        Some(_) => Err(Pass),
    }
}

/// 入力の種類（normalize_job_source）。
fn source_of(j: &Map<String, Value>) -> &'static str {
    settings::job_source(&naming::text_or(j.get("source"), ""))
}

/// 別の基準の物を使っているときの注意（where_check）。→ (level, 文)
fn where_check(core: &Core, value: &str, folder: Option<&str>) -> R<(Option<&'static str>, String)> {
    let b = core.bases().ok_or(Pass)?;
    let w = b.locate(value, folder);
    if w.get("fell").and_then(Value::as_bool).unwrap_or(false) {
        Ok((Some("warning"), format!("{}: {}", pyish::text_or_empty(w.get("note")), pyish::text_or_empty(w.get("resolved")))))
    } else {
        Ok((None, String::new()))
    }
}

/// 値が字（無ければ空）であること。字でない値は Python が別の扱いをするので Pass。
fn str_of(v: Option<&Value>) -> R<String> {
    match v {
        None | Some(Value::Null) => Ok(String::new()),
        Some(Value::String(s)) => Ok(s.clone()),
        Some(_) => Err(Pass),
    }
}

fn find_by_id<'a>(items: &'a [Value], id: Option<&Value>) -> R<Option<&'a Value>> {
    let rid = pyish::strip(&str_of(id)?).to_string();
    if rid.is_empty() {
        return Ok(None);
    }
    Ok(items.iter().find(|x| x.get("id").and_then(Value::as_str) == Some(rid.as_str())))
}

fn folder_check(core: &Core, cfg: &Map<String, Value>, j: &Map<String, Value>, out: &mut Checks, name: &str) -> R<()> {
    let b = core.bases().ok_or(Pass)?;
    let value = match j.get("output_folder").filter(|v| pyish::truthy(v)) {
        Some(v) => str_of(Some(v))?,
        None => match cfg.get("default_output_folder").filter(|v| pyish::truthy(v)) {
            Some(v) => str_of(Some(v))?,
            None => ".\\output".to_string(),
        },
    };
    let op = b.resolve_path(Some(&value), None);
    if let Err(why) = crate::fence::check(&op) {
        out.add("出力先", &format!("{name} 出力先"), false, &why, None, json!({"item": ""}));
        return Ok(());
    }
    let ok = is_dir(&op);
    let (lv, note) = if ok { where_check(core, &value, None)? } else { (None, String::new()) };
    out.add("出力先", &format!("{name} 出力先"), ok, if note.is_empty() { &op } else { &note }, lv, json!({"item": ""}));
    Ok(())
}

/// クエリ 1 つの確認（式が読めるか・出すクエリが決まるか・式に書いた場所が在るか）。→ (よいか, 文, 見つからない場所があるか)
fn query_check(b: &paths::Bases, q: &Value, job: &Map<String, Value>) -> (bool, String, bool) {
    let (mut bad, _) = crate::mqueries::validate(q);
    let (files, folders) = crate::queryinputs::literal_paths(&pyish::text_or_empty(q.get("code"))).unwrap_or_default();
    let at = |raw: &String| crate::queryinputs::place(b, raw);
    let lost: Vec<String> = files
        .iter()
        .filter(|x| !fence::is_file(&at(x)))
        .chain(folders.iter().filter(|x| !fence::is_dir(&at(x))))
        .take(3)
        .cloned()
        .collect();
    let mut shown = String::new();
    if bad.is_empty() {
        match crate::queryrun::shown_name(q, job) {
            Ok(n) => shown = n,
            Err(m) => bad.push(m),
        }
    }
    if bad.is_empty() && lost.is_empty() {
        let places = files.len() + folders.len();
        return (true, format!("{} / 出すクエリ {shown} / 読む場所 {places}か所", pyish::text_or_empty(q.get("name"))), false);
    }
    if !lost.is_empty() {
        let shut = lost.iter().find_map(|x| fence::check(&at(x)).err());
        bad.push(shut.unwrap_or_else(|| format!("見つからない場所: {}", lost.join("、"))));
    }
    (false, bad.join("／"), !lost.is_empty())
}

/// POST /api/validate
pub(crate) fn post_validate(core: &Core, _: &Ask, _: &[String]) -> Reply {
    answer(core).unwrap_or_else(|_| Reply::pass())
}

fn answer(core: &Core) -> R<Reply> {
    let c = config::read(core)?;
    let b = core.bases().ok_or(Pass)?;
    let program = core.program_root().ok_or(Pass)?.to_path_buf();
    let config_dir = core.config_dir().ok_or(Pass)?;
    let mut out = Checks(vec![]);
    let jobs: Vec<&Map<String, Value>> = match c.get("jobs") {
        None => vec![],
        Some(Value::Array(a)) => a.iter().map(|x| x.as_object().ok_or(Pass)).collect::<R<_>>()?,
        Some(_) => return Err(Pass),
    };

    // ---- Navigator API の DLL とランタイム ----
    let pybits = ns::process_bits();
    let roots = navidiag::search_roots(core, &c)?;
    let root_paths: Vec<PathBuf> = roots.iter().map(PathBuf::from).collect();
    let configured = match c.get("navigator_api_dll").filter(|v| pyish::truthy(v)) {
        Some(v) => Some(b.resolve_path(Some(&str_of(Some(v))?), None)),
        None => None,
    };
    let extra = [
        PathBuf::from(paths::join(&config_dir, "NAVIAP")),
        PathBuf::from(paths::join(&paths::join(&ns::path_text(&program), "config"), "NAVIAP")),
        PathBuf::from(paths::join(&b.data_root, "NAVIAP")),
    ];
    let candidates = ns::candidate_dlls(configured.as_deref(), &extra, false, None, Some(&root_paths));
    let found: Vec<&PathBuf> = candidates.iter().filter(|x| x.is_file()).collect();
    let selected = found.iter().find(|x| ns::pe_bits(x) == Some(pybits));
    let detail = if let Some(s) = selected {
        format!("利用候補: {} / このPCで必要なのは {pybits}bit版 / 一致", ns::path_text(s))
    } else if !found.is_empty() {
        let mut kinds: Vec<String> =
            found.iter().map(|x| format!("{}bit", ns::pe_bits(x).map_or("不明".to_string(), |b| b.to_string()))).collect();
        kinds.sort();
        kinds.dedup();
        format!("見つかったDLLは{}。必要なのは{pybits}bit版です", kinds.join(", "))
    } else {
        format!("検索範囲にSymNaviA.dllがありません（範囲: {}）", roots.join(" / "))
    };
    out.add(
        "実行環境",
        "Navigator API DLL",
        selected.is_some(),
        &detail,
        None,
        json!({"configured": c.get("navigator_api_dll").cloned().unwrap_or(json!("")), "item": "navigator_api_dll",
               "candidates": found.iter().map(|x| ns::path_text(x)).collect::<Vec<_>>(), "needs_reselect": selected.is_none()}),
    );
    let req = navidiag::requirement_of(core, &c)?;
    let missing: Vec<String> =
        req.get("runtime_missing").and_then(Value::as_array).map(|a| a.iter().map(pyish::py_str).collect()).unwrap_or_default();
    let have: Vec<String> = req.get("runtime").and_then(Value::as_array).map(|a| a.iter().map(pyish::py_str).collect()).unwrap_or_default();
    let detail = if missing.is_empty() {
        format!("必要な{pybits}bit版ランタイムは揃っています: {}", have.join(", "))
    } else {
        format!("不足: {}（{pybits}bit版の再頒布可能パッケージが必要です）", missing.join(", "))
    };
    out.add("実行環境", "Visual C++ ランタイム", missing.is_empty(), &detail, None, json!({"item": "vc_runtime"}));

    // ---- 接続情報 ----
    let ls = login::login_state(core).map_err(|_| Pass)?;
    let lget = |k: &str| pyish::text_or_empty(ls.get(k));
    let conf_ok = ls.get("conf").and_then(|x| x.get("ok")).is_some_and(|x| x == &json!(true));
    if ls.get("saved").is_some_and(pyish::truthy) {
        let d = format!("このPCに登録済みです（{}・サーバー {}・利用者ID {}）", lget("where"), lget("server"), lget("user"));
        out.add("接続設定", "Navigator の接続情報", true, &d, None, json!({"item": "login"}));
    } else if lget("source") == "conf" && conf_ok {
        let path = pyish::text_or_empty(ls["conf"].get("path"));
        let d = format!("このPCには未登録で、{path} から読んでいます。「接続」で取り込むと、このファイルは要らなくなります");
        out.add("接続設定", "Navigator の接続情報", true, &d, Some("warning"), json!({"item": "login"}));
    } else if ls.get("error").is_some_and(pyish::truthy) {
        out.add("接続設定", "Navigator の接続情報", false, &lget("error"), None, json!({"item": "login"}));
    } else if ls.get("needed").is_some_and(pyish::truthy) {
        out.add("接続設定", "Navigator の接続情報", false, crate::inspectrun::NO_LOGIN_MESSAGE, None, json!({"item": "login"}));
    } else {
        out.add(
            "接続設定",
            "Navigator の接続情報",
            true,
            "未登録です（RNE の対象が無いので、いまは要りません）",
            Some("ok"),
            json!({"item": "login"}),
        );
    }

    // ---- RNE の基本フォルダー ----
    let rne_folder = match c.get("rne_folder") {
        None => ".\\rne".to_string(),
        Some(v) => str_of(Some(v))?,
    };
    if rne_folder.is_empty() {
        return Err(Pass);
    }
    let configured_root = b.resolve_path(Some(&rne_folder), None);
    let standard = [
        configured_root.clone(),
        paths::join(&config_dir, "rne"),
        paths::join(&paths::join(&b.data_root, "config"), "rne"),
        paths::join(&b.data_root, "rne"),
        paths::join(&paths::join(&ns::path_text(&program), "config"), "rne"),
    ];
    let mut existing: Vec<String> = vec![];
    for r in &standard {
        if is_dir(r) && !existing.iter().any(|x| x.to_lowercase() == r.to_lowercase()) {
            existing.push(r.clone());
        }
    }
    let mut job_results: Vec<(&Map<String, Value>, String, bool)> = vec![];
    for j in &jobs {
        if source_of(j) != "rne" {
            continue;
        }
        let rp = config::rne_path(core, j, &c).ok_or(Pass)?;
        let exists = fence::is_file(&rp);
        job_results.push((j, rp, exists));
    }
    let all_ok = job_results.iter().all(|x| x.2);
    let root_ok = !existing.is_empty() || all_ok;
    let root_detail = if !existing.is_empty() {
        format!("利用可能: {}", existing.join(" / "))
    } else if all_ok && !job_results.is_empty() {
        "基本フォルダーは未検出ですが、登録済みRNEはすべて個別パスで解決できるため処理可能です。".to_string()
    } else if job_results.is_empty() {
        "対象未登録のため基本フォルダーは任意です。".to_string()
    } else {
        format!("設定先がありません: {configured_root}。未解決RNEがあるため基本フォルダーまたは個別パスを修正してください。")
    };
    out.add(
        "RNE配置",
        "RNE参照構成",
        root_ok,
        &root_detail,
        Some(if root_ok { "ok" } else { "error" }),
        json!({"configured": c.get("rne_folder").cloned().unwrap_or(json!("")), "item": "rne_folder", "needs_reselect": !root_ok}),
    );
    // 見つからない RNE の候補は、名前をまとめて 1 回で探す
    let lost: Vec<String> = job_results
        .iter()
        .filter(|x| !x.2)
        .map(|(j, rp, _)| Some(pyish::text_or_empty(j.get("rne"))).filter(|n| !n.is_empty()).unwrap_or_else(|| paths::py_name(rp)))
        .collect();
    let mut near = if lost.is_empty() { vec![] } else { nearby::find(core, &lost) }.into_iter();
    for (j, rp, exists) in &job_results {
        let name = name_of(j)?;
        let raw = match j.get("rne_path").filter(|v| pyish::truthy(v)) {
            Some(v) => str_of(Some(v))?,
            None => str_of(j.get("rne"))?,
        };
        let folder = naming::text_or(c.get("rne_folder"), ".\\rne");
        let (lv, note) =
            if *exists { where_check(core, &raw, Some(&folder))? } else { (None, b.missing_message("RNE", &raw, Some(&folder))) };
        let candidates = if *exists { vec![] } else { near.next().unwrap_or_default() };
        out.add(
            "RNE配置",
            &format!("{name} RNE"),
            *exists,
            if note.is_empty() { rp } else { &note },
            lv,
            json!({"configured": j.get("rne_path").cloned().unwrap_or(Value::Null), "item": "rne", "job_id": j.get("id").cloned().unwrap_or(Value::Null),
                   "needs_reselect": !exists && candidates.is_empty(), "candidates": candidates}),
        );
        folder_check(core, &c, j, &mut out, &name)?;
    }

    let text_folder = naming::text_or(c.get("text_folder"), config::TEXT_FOLDER_DEFAULT);
    let join_recipes = masters::list(&c, "join_recipes");
    let text_layouts = masters::list(&c, "text_layouts");

    // ---- 結合 ----
    for j in &jobs {
        if source_of(j) != "join" {
            continue;
        }
        let name = name_of(j)?;
        let id = j.get("id").cloned().unwrap_or(Value::Null);
        match find_by_id(join_recipes, j.get("recipe_id"))? {
            None => out.add(
                "ファイル結合",
                &format!("{name} 結合マスタ"),
                false,
                "結合マスタが選ばれていません（または削除されています）",
                None,
                json!({"job_id": id, "item": ""}),
            ),
            Some(rp) => {
                let bad = masters::validate_recipe(rp);
                let sources = rp["sources"].as_array().map(Vec::as_slice).unwrap_or(&[]);
                let mut miss: Vec<String> = vec![];
                for x in sources {
                    let p = crate::joinplan::join_path(&b, &c, x.get("path").unwrap_or(&Value::Null));
                    if !fence::is_file(&p) {
                        miss.push(str_of(x.get("path"))?);
                    }
                }
                let ok_all = bad.is_empty() && miss.is_empty();
                let joins = rp["joins"].as_array().map_or(0, Vec::len);
                let detail = if ok_all {
                    format!("{} / {}ファイル / つなぎ目 {}", pyish::text_or_empty(rp.get("name")), sources.len(), joins)
                } else {
                    let mut parts = bad;
                    if !miss.is_empty() {
                        parts.push(format!("見つからないファイル: {}", miss.iter().take(3).cloned().collect::<Vec<_>>().join("、")));
                    }
                    parts.join("／")
                };
                out.add(
                    "ファイル結合",
                    &format!("{name} 結合マスタ"),
                    ok_all,
                    &detail,
                    None,
                    json!({"job_id": id, "item": "", "needs_reselect": !miss.is_empty()}),
                );
            }
        }
        folder_check(core, &c, j, &mut out, &name)?;
    }

    // ---- クエリ ----
    for j in &jobs {
        if source_of(j) != "mquery" {
            continue;
        }
        let name = name_of(j)?;
        let id = j.get("id").cloned().unwrap_or(Value::Null);
        let (ok, detail, extra) = match find_by_id(masters::list(&c, "m_queries"), j.get("query_id"))? {
            None => (false, "クエリが選ばれていません（または削除されています）".to_string(), json!({"job_id": id, "item": ""})),
            Some(q) => {
                let (ok, detail, lost) = query_check(&b, q, j);
                (ok, detail, json!({"job_id": id, "item": "", "needs_reselect": lost}))
            }
        };
        out.add("クエリ", &format!("{name} クエリ"), ok, &detail, None, extra);
        folder_check(core, &c, j, &mut out, &name)?;
    }

    // ---- フォルダーの一覧 ----
    for j in &jobs {
        if source_of(j) != "folder" {
            continue;
        }
        let name = name_of(j)?;
        let path = pyish::text_or_empty(crate::folderlist::normalize(j.get("folder")).get("path"));
        let at = b.resolve_path(Some(&path), None);
        let ok = !path.is_empty() && fence::is_dir(&at);
        let detail = if ok {
            at
        } else if path.is_empty() {
            "一覧にするフォルダーが決まっていません".into()
        } else {
            b.missing_message("フォルダー", &path, None)
        };
        out.add(
            "フォルダーの一覧",
            &format!("{name} 読むフォルダー"),
            ok,
            &detail,
            None,
            json!({"configured": path, "item": "folder", "job_id": j.get("id").cloned().unwrap_or(Value::Null), "needs_reselect": !ok}),
        );
        folder_check(core, &c, j, &mut out, &name)?;
    }

    // ---- テキスト ----
    for j in &jobs {
        if source_of(j) != "text" {
            continue;
        }
        let name = name_of(j)?;
        let id = j.get("id").cloned().unwrap_or(Value::Null);
        let text_path = str_of(j.get("text_path"))?;
        let tp = b.resolve_in(&text_path, Some(&text_folder));
        let ok = fence::is_file(&tp);
        let (lv, note) = if ok { where_check(core, &text_path, Some(&text_folder))? } else { (None, String::new()) };
        let detail = if !note.is_empty() {
            note
        } else if ok {
            tp
        } else {
            b.missing_message("テキストファイル", &text_path, Some(&text_folder))
        };
        out.add("テキスト読取", &format!("{name} 読取ファイル"), ok, &detail, lv,
                json!({"configured": j.get("text_path").cloned().unwrap_or(Value::Null), "item": "text_path", "job_id": id, "needs_reselect": !ok}));
        match find_by_id(text_layouts, j.get("layout_id"))? {
            None => out.add(
                "テキスト読取",
                &format!("{name} 読取マスタ"),
                false,
                "読取マスタが選ばれていません（または削除されています）",
                None,
                json!({"job_id": id, "item": ""}),
            ),
            Some(lay) => {
                let bad = masters::validate_layout(lay);
                let detail = if bad.is_empty() {
                    format!("{} / {}", pyish::text_or_empty(lay.get("name")), masters::layout_shape(lay))
                } else {
                    bad.join("／")
                };
                out.add("テキスト読取", &format!("{name} 読取マスタ"), bad.is_empty(), &detail, None, json!({"job_id": id, "item": ""}));
                let n = lay["columns"].as_array().map_or(0, Vec::len) as i64;
                let primary = naming::normalize_output_format(j.get("output_format"), j.get("output_file"));
                let extras = naming::job_extra_formats(j).ok_or(Pass)?;
                for f in std::iter::once(primary).chain(extras) {
                    if let Some(lim) = export::column_limit(f).filter(|lim| n > *lim) {
                        let label = format_label(f);
                        let d = format!(
                            "{label}は{}列までですが、読取マスタは{}列あります。列数に上限の無いCSV／TXTで出すか、読取マスタの列を減らしてください",
                            masters::grouped(lim as usize),
                            masters::grouped(n as usize)
                        );
                        out.add("テキスト読取", &format!("{name} 列数（{label}）"), false, &d, None, json!({"job_id": id, "item": ""}));
                    }
                }
            }
        }
        folder_check(core, &c, j, &mut out, &name)?;
    }

    // ---- 同時出力 ----
    for j in &jobs {
        let extras = naming::job_extra_formats(j).ok_or(Pass)?;
        if extras.is_empty() {
            continue;
        }
        let name = name_of(j)?;
        let rp = config::rne_path(core, j, &c);
        let names = match naming::job_output_plan(j, rp.as_deref(), core.now()) {
            Ok(Some(Value::Array(plan))) => plan.iter().map(|x| pyish::text_or_empty(x.get("file"))).collect::<Vec<_>>().join(" / "),
            Ok(_) => return Err(Pass),
            Err(_) => String::new(),
        };
        out.add(
            "出力先",
            &format!("{name} 同時出力"),
            true,
            &format!("1回の抽出から {}形式を作ります: {names}", extras.len() + 1),
            None,
            json!({"item": ""}),
        );
    }

    // ---- ACCDB の空テンプレート ----
    let mut accdb = false;
    for j in &jobs {
        let extras = naming::job_extra_formats(j).ok_or(Pass)?;
        if naming::normalize_output_format(j.get("output_format"), j.get("output_file")) == "accdb" || extras.contains(&"accdb") {
            accdb = true;
        }
    }
    if accdb {
        let av = match c.get("accdb_template") {
            None => ".\\assets\\empty.accdb".to_string(),
            Some(v) => str_of(Some(v))?,
        };
        let ap = b.resolve_path(Some(&av), None);
        let ok = is_file(&ap);
        let (lv, note) = if ok { where_check(core, &av, None)? } else { (None, String::new()) };
        out.add(
            "変換環境",
            "ACCDB空テンプレート",
            ok,
            if note.is_empty() { &ap } else { &note },
            lv,
            json!({"configured": c.get("accdb_template").cloned().unwrap_or(json!("")), "item": "accdb_template", "needs_reselect": !ok}),
        );
    }

    let n = |lv: &str| out.0.iter().filter(|x| x["level"] == json!(lv)).count();
    let counts = json!({"ok": n("ok"), "warning": n("warning"), "error": n("error")});
    let good = n("error") == 0;
    Ok(Reply::json(
        200,
        &json!({"ok": good, "checks": out.0, "counts": counts, "summary": if good { "実行可能です" } else { "修正が必要な項目があります" },
                "search_scope": "設定値、標準配置 Config\\rne、個別RNEパスを統合して判定"}),
    ))
}

/// OUTPUT_FORMAT_LABEL。
fn format_label(f: &str) -> &str {
    match crate::export::label(f) {
        "" => f,
        l => l,
    }
}
