//! RNE（Navigator の問い合わせの定義ファイル）を、ファイルを読むだけで読む 2 つのルート。サーバーにも DLL にも触らない。
//!   POST /api/rne-shape … 明細か集計表（表頭あり）か。表側・表頭・データ項目の名前（lib/navi_crosstab.py の read_rne_layout）
//!   POST /api/period-targets … 条件欄の日付の項目と、いま入っている日付・範囲（read_conditions）
//!
//! RNE は行の並びで物を書いていく形式で、値の区切りは NUL。Python と同じ字（cp932）で読み、同じ順で拾う。
//! 数の欄が数として読めない物は、その 1 件だけを無い物として扱う（配置の表そのものが読めなければ None）。

use crate::config::{self, Pass};
use crate::http::{Ask, Reply};
use crate::routes::Core;
use crate::textread::{decode, Enc};
use crate::{naming, period, pyish};
use serde_json::{json, Map, Value};
use std::collections::HashMap;

type R<T> = Result<T, Pass>;

/// 付帯情報（集計しないデータ項目）の物の種類。
const DETAIL_CLASS: &str = "CRNELDataDetailObjectNew";
/// 配置表の目印。LDT=データ項目・LRT=表側・LCT=表頭・LWT=条件。
const TABLE_TAGS: [&str; 4] = ["LDT", "LRT", "LCT", "LWT"];
const OBJ_PREFIX: &str = "CSymnaviObject::";
/// 条件のデータ項目の物の目印と、条件を書く位置の目印。
const COND_ITEM_TAG: &str = "LDDO";
const COND_MARK: &str = "4294967295";

/// RNE の配置（read_rne_layout の答え）。
pub struct Layout {
    pub side: Vec<String>,
    pub head: Vec<String>,
    pub data: Vec<String>,
    pub crosstab: bool,
    pub detail_only: bool,
}

/// 条件欄のデータ項目 1 つぶん。
pub struct Cond {
    pub name: String,
    /// 条件に入っているキー（前後の空白を落とした並び）
    pub keys: Vec<String>,
    /// 条件の種類（RNE の中の数。API の定数とは別の数え方）
    pub code: i64,
    /// 物の番号
    pub id: i64,
    pub value: String,
    pub range: i64,
    pub date: bool,
}

/// `str.isdigit()`。全部が数字（全角・上付きも含む）のときだけ真。
fn is_digit(s: &str) -> bool {
    !s.is_empty() && s.chars().all(crate::pychar::isdigit)
}

/// `_is_number`: `s.lstrip('-').isdigit()`。
fn is_number(s: &str) -> bool {
    is_digit(s.trim_start_matches('-'))
}

/// 数として読む。読めない並び（`--5`・`²`・大きすぎる数）は None で、呼ぶ側はその 1 件だけを無い物として扱う。
fn to_int(s: &str) -> Option<i64> {
    pyish::ascii_number(s).parse().ok()
}

/// `_ids`: '3|10|11|12' → [10, 11, 12]。先頭は個数。個数と合わないものは壊れているとみなす（None）。
fn ids(text: &str) -> Option<Vec<i64>> {
    let mut all = text.split('|').filter(|x| !x.is_empty()).map(|x| if is_digit(x) { to_int(x) } else { None });
    let n = all.next()??;
    let rest: Vec<i64> = all.collect::<Option<_>>()?;
    (rest.len() as i64 == n).then_some(rest)
}

/// RNE を行に分ける（値の区切りの NUL は '|' に置き換え、行の前後の空白と区切りは落とす）。読めなければ None。
fn lines_of(path: &str) -> Option<Vec<String>> {
    let raw = std::fs::read(path).ok()?;
    let (text, _) = decode(Enc::Cp932, &raw);
    Some(
        text.split('\n')
            .map(|x| {
                let x = x.replace('\0', "|");
                pyish::strip(x.as_str()).trim_matches('|').to_string()
            })
            .map(|x| pyish::strip(&x).to_string())
            .collect(),
    )
}

/// 物の名前: 種類の行から 3〜9 行先までの、数字だけでない最初の空でない行。
fn first_name(lines: &[String], i: usize) -> String {
    for x in lines.iter().skip(i + 3).take(7) {
        if !x.is_empty() && !is_number(x) {
            return x.clone();
        }
    }
    String::new()
}

struct Obj {
    cls: String,
    name: String,
}

/// read_rne_layout。読めなければ None。
pub fn read_layout(path: &str) -> Option<Layout> {
    let Some(lines) = lines_of(path) else { return None };
    if lines.first().map(String::as_str) != Some("NAVI>") {
        return None;
    }
    let mut objs: HashMap<i64, Obj> = HashMap::new();
    for i in 0..lines.len().saturating_sub(2) {
        let cls = &lines[i];
        if !cls.starts_with(OBJ_PREFIX) || !is_number(&lines[i + 1]) {
            continue;
        }
        let name = first_name(&lines, i);
        if let Some(id) = to_int(&lines[i + 1]) {
            objs.insert(id, Obj { cls: cls.clone(), name });
        }
    }
    // 配置表は定義の最後にある。同じ目印が途中に現れても、最後のものを使う
    let pos: Vec<Option<usize>> = TABLE_TAGS.iter().map(|t| lines.iter().rposition(|x| x == t)).collect();
    if pos.iter().any(Option::is_none) {
        return None;
    }
    // 目印の次は版番号（32）。その次から count 行が番号の並び（使うのは 1 行目だけ）。並びとして読めない行があるか、1 行も無ければ、配置を読めない
    let lists = |idx: usize, count: usize| -> Option<Vec<Vec<i64>>> {
        let got: Vec<_> = lines.iter().skip(pos[idx]? + 2).take(count).map(|x| ids(x)).collect::<Option<_>>()?;
        (!got.is_empty()).then_some(got)
    };
    let (ldt, lrt, lct, lwt) = (lists(0, 1)?, lists(1, 2)?, lists(2, 2)?, lists(3, 2)?);
    let names = |ids: &[i64]| -> Option<Vec<String>> {
        let got: Vec<String> = ids.iter().map(|k| objs.get(k).map(|o| o.name.clone()).unwrap_or_default()).collect();
        got.iter().all(|n| !n.is_empty()).then_some(got)
    };
    let (side, head, data, cond) = (names(&lrt[0]), names(&lct[0]), names(&ldt[0]), names(&lwt[0]));
    let (Some(side), Some(head), Some(data), Some(_)) = (side, head, data, cond) else { return None };
    let detail_only = ldt[0].iter().all(|k| objs.get(k).is_some_and(|o| o.cls.contains(DETAIL_CLASS)));
    Some(Layout { crosstab: !head.is_empty(), side, head, data, detail_only })
}

/// 条件の名前が日付の項目らしいか（`(日|日付|年月日|日時|date)$` を大文字小文字なしで）。
fn date_name(name: &str) -> bool {
    name.ends_with('日') || name.ends_with("日付") || name.ends_with("日時") || name.to_lowercase().ends_with("date")
}

/// read_conditions。読めなければ None。
pub fn read_conditions(path: &str) -> Option<Vec<Cond>> {
    let Some(lines) = lines_of(path) else { return None };
    if lines.first().map(String::as_str) != Some("NAVI>") {
        return None;
    }
    let Some(pos) = lines.iter().rposition(|x| x == "LWT") else { return None };
    let ids_ = ids(lines.get(pos + 3)?)?;
    let mut starts: HashMap<i64, usize> = HashMap::new();
    for i in 0..lines.len().saturating_sub(2) {
        if lines[i].starts_with(OBJ_PREFIX) && is_number(&lines[i + 1]) {
            if let Some(id) = to_int(&lines[i + 1]) {
                starts.entry(id).or_insert(i);
            }
        }
    }
    let mut out = Vec::new();
    for k in ids_ {
        let Some(&i) = starts.get(&k) else { continue };
        if lines[i + 2] != COND_ITEM_TAG {
            continue;
        }
        let name = first_name(&lines, i);
        let cap = lines.len().min(i + 80);
        let end = (i + 3..cap).find(|&j| lines[j].starts_with(OBJ_PREFIX) || TABLE_TAGS.contains(&lines[j].as_str())).unwrap_or(cap);
        let Some(mark) = (i + 3..end).find(|&j| lines[j] == COND_MARK) else { continue };
        if mark + 2 >= end || !is_number(&lines[mark + 1]) {
            continue;
        }
        let parts: Vec<&str> = lines[mark + 2].split('|').filter(|x| !pyish::strip(x).is_empty()).collect();
        if parts.first().filter(|p| is_digit(p)).and_then(|p| to_int(p)) != Some(parts.len() as i64 - 1) {
            continue;
        }
        let Some(code) = to_int(&lines[mark + 1]) else { continue };
        let keys: Vec<String> = parts.iter().skip(1).map(|x| pyish::strip(x).to_string()).collect();
        // 範囲の条件: 印の 2 つ前が値（例: 2026/1/1）、1 つ前が範囲の形
        let value = if mark > i + 2 { pyish::strip(&lines[mark - 2]).to_string() } else { String::new() };
        let range = Some(&lines[mark - 1]).filter(|x| is_number(x)).and_then(|x| to_int(x)).unwrap_or(0);
        let date = period::parse_date(&value).is_some() || date_name(&name);
        out.push(Cond { name, keys, code, id: k, value, range, date });
    }
    Some(out)
}

/// 画面とログに出す一言（describe）。
pub fn describe(l: &Layout) -> String {
    if !l.crosstab {
        return format!("明細（表側{}・データ{}）", l.side.len(), l.data.len());
    }
    format!(
        "集計表（表側{}・表頭{}・データ{}{}）",
        l.side.len(),
        l.head.join("／"),
        l.data.len(),
        if l.detail_only { "・付帯情報" } else { "" }
    )
}

/// `str(v or '').strip()`。並びや辞書は Python の字の書き方（鍵の順）が決まらないので Pass。
fn stripped(v: Option<&Value>) -> R<String> {
    match v {
        Some(Value::Array(a)) if !a.is_empty() => Err(Pass),
        Some(Value::Object(o)) if !o.is_empty() => Err(Pass),
        _ => Ok(pyish::strip(&pyish::text_or_empty(v)).to_string()),
    }
}

fn say(ok: bool, error: String) -> Reply {
    debug_assert!(!ok);
    Reply::json(200, &json!({"ok": false, "error": error}))
}

/// 指定された RNE の在りかを求める。→ Err(メッセージ) は「見つからない」知らせ（答えにそのまま入る）。
fn locate(core: &Core, cfg: &Map<String, Value>, value: &str) -> R<Result<String, String>> {
    let tmp = json!({"rne_path": value, "rne": std::path::Path::new(value).file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()});
    let job = tmp.as_object().cloned().unwrap_or_default();
    let rp = config::rne_path(core, &job, cfg).ok_or(Pass)?;
    if std::fs::metadata(&rp).map(|m| m.is_file()).unwrap_or(false) {
        return Ok(Ok(rp));
    }
    let bases = core.bases().ok_or(Pass)?;
    let folder = naming::text_or(cfg.get("rne_folder"), r".\rne");
    Ok(Err(bases.missing_message("RNE", value, Some(&folder))))
}

/// POST /api/rne-shape … RNE が明細か集計表（表頭あり）かを、ファイルを読むだけで答える。入力のたびに呼んでよい。
pub(crate) fn post_shape(core: &Core, ask: &Ask, _: &[String]) -> Reply {
    answer_shape(core, ask).unwrap_or_else(|_| Reply::pass())
}

fn answer_shape(core: &Core, ask: &Ask) -> R<Reply> {
    let data = crate::writer::body_object(ask, true)?;
    let cfg = config::read(core)?;
    let value = stripped(data.get("rne_path"))?;
    if value.is_empty() {
        return Ok(say(false, "RNEファイルを指定してください".into()));
    }
    let rp = match locate(core, &cfg, &value)? {
        Ok(p) => p,
        Err(m) => return Ok(say(false, m)),
    };
    let Some(lay) = read_layout(&rp) else {
        return Ok(say(false, "RNEの配置を読み取れませんでした（明細として読みます）".into()));
    };
    // 表頭の値は実行するまで分からないので、例は「名前#〈表頭名〉」の形で見せる
    let example: Vec<String> =
        if lay.crosstab { lay.data.iter().take(2).map(|d| format!("{d}#〈{}〉", lay.head.join("／"))).collect() } else { vec![] };
    Ok(Reply::json(
        200,
        &json!({"ok": true, "crosstab": lay.crosstab, "detail_only": lay.detail_only, "head": lay.head, "side": lay.side, "data": lay.data,
                "summary": describe(&lay), "example": example}),
    ))
}

/// POST /api/period-targets … 抽出期間を当てられる、条件欄の日付の項目。RNE を読むだけで、Navigator にもサーバーにも触らない。
pub(crate) fn post_period_targets(core: &Core, ask: &Ask, _: &[String]) -> Reply {
    answer_period_targets(core, ask).unwrap_or_else(|_| Reply::pass())
}

fn answer_period_targets(core: &Core, ask: &Ask) -> R<Reply> {
    let data = crate::writer::body_object(ask, true)?;
    let cfg = config::read(core)?;
    // job_id の対象（あれば、その RNE を既定にする）
    let job_id = data.get("job_id").filter(|v| pyish::truthy(v));
    let job: Option<&Map<String, Value>> = match job_id {
        None => None,
        Some(Value::String(id)) => {
            let jobs = cfg.get("jobs").and_then(Value::as_array).into_iter().flatten();
            jobs.filter_map(Value::as_object).find(|m| m.get("id").and_then(Value::as_str) == Some(id))
        }
        Some(_) => None,
    };
    let mut value = stripped(data.get("rne_path"))?;
    if data.get("rne_path").is_none_or(|v| !pyish::truthy(v)) {
        value = stripped(job.and_then(|j| j.get("rne_path")))?;
    }
    if value.is_empty() {
        return Ok(say(false, "RNEファイルを指定してください".into()));
    }
    let rp = match locate(core, &cfg, &value)? {
        Ok(p) => p,
        Err(m) => return Ok(say(false, m)),
    };
    let Some(conds) = read_conditions(&rp) else {
        return Ok(say(false, "RNEの条件欄を読めませんでした".into()));
    };
    let list: Vec<Value> = conds.iter().map(|c| json!({"name": c.name, "value": c.value, "range": c.range, "date": c.date})).collect();
    Ok(Reply::json(200, &json!({"ok": true, "conditions": list})))
}
