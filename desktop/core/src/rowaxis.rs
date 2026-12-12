//! 行分割に使う「軸」を選ぶ規則（app.py の axis_usable・axis_filter_too_long・row_filter_cost・pick_row_axis・pick_row_axis_by_mode・row_axis_choice。段 N3b-5）。
//!
//! 行を絞れるのは管理ポイントだけ。表側・表頭・条件に置かれている軸のうち、使える物を理由つきで並べ、決め方（表側の 1 番目・番号・名前・散らばり）に沿って 1 本選ぶ。
//! 理由の文は、画面にそのまま出る（Python と一字一句そろえる）。

use crate::config::Pass;
use crate::pyish;
use serde_json::{json, Map, Value};
use std::collections::HashMap;

type R<T> = Result<T, Pass>;

/// 軸 1 件（名前・置き場・値の数などの辞書）。
pub type Axis = Map<String, Value>;
/// 軸を選んだ答え（使う軸・並べた一覧）。
pub type Picked = (Option<Axis>, Vec<Axis>);

/// 軸の置き場の優先順（表側が先。明細データなら必ず在る）。
pub fn axis_priority(location: &str) -> i64 {
    match location {
        "表側" => 0,
        "表頭" => 1,
        "条件" => 2,
        _ => 9,
    }
}

pub const MODES: [&str; 4] = ["first", "index", "name", "balanced"];
pub const MODE_LABELS: [(&str, &str); 4] = [
    ("first", "表側の1番目（調査不要）"),
    ("index", "番号で指定（調査不要）"),
    ("name", "名前で指定（調べて選ぶ）"),
    ("balanced", "偏りが少ないものを自動で選ぶ"),
];

/// 条件式に並べる値の字数・件数の上限（app.ROW_FILTER_MAX_CHARS・ROW_FILTER_MAX_VALUES）。
const MAX_CHARS: i64 = 9000;
const MAX_VALUES: i64 = 2500;

fn truthy(v: Option<&Value>) -> bool {
    v.is_some_and(pyish::truthy)
}

/// `int(v)`（数・数の字・真偽）。読めない値は Python が例外にするので Pass。
fn int_of(v: &Value) -> R<i64> {
    match v {
        Value::Number(_) | Value::Bool(_) => pyish::int_or(Some(v), 0).map_err(|_| Pass),
        Value::String(s) => match pyish::parse_int(s) {
            Ok(Some(n)) => Ok(n),
            _ => Err(Pass),
        },
        _ => Err(Pass),
    }
}

/// `int(a.get(k) or 0)`。
fn int_or0(a: &Map<String, Value>, k: &str) -> R<i64> {
    match a.get(k) {
        Some(v) if pyish::truthy(v) => int_of(v),
        _ => Ok(0),
    }
}

/// その軸で N 分割したとき、1 片が条件式へ並べる値の「数」と「文字数」の見積もり（row_filter_cost）。
pub fn row_filter_cost(axis: &Map<String, Value>, parts: i64) -> R<(i64, i64)> {
    let vals: Vec<String> = match axis.get("categories") {
        Some(Value::Array(a)) => a.iter().map(pyish::py_str).collect(),
        Some(v) if pyish::truthy(v) => return Err(Pass),
        _ => vec![],
    };
    let n = match axis.get("category_count") {
        Some(v) if pyish::truthy(v) => int_of(v)?,
        _ => vals.len() as i64,
    };
    let parts = parts.max(2);
    if n < 2 {
        return Ok((0, 0));
    }
    let avg = if vals.is_empty() { 8.0 } else { vals.iter().map(|v| v.chars().count()).sum::<usize>() as f64 / vals.len() as f64 };
    let excluded = (n as f64 * (parts - 1) as f64 / parts as f64) as i64; // 1 片が外す値の数
    Ok((excluded, (excluded as f64 * (avg + 1.0)) as i64)) // +1 は区切り文字ぶん
}

/// 3 桁ごとの区切り（`{n:,}`）。
pub(crate) fn commas(n: i64) -> String {
    let s = n.abs().to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    if n < 0 {
        format!("-{out}")
    } else {
        out
    }
}

/// 条件式が長くなりすぎる軸か。なるなら理由を返す（axis_filter_too_long）。
pub fn axis_filter_too_long(axis: &Map<String, Value>, parts: i64) -> R<String> {
    if truthy(axis.get("is_time")) {
        return Ok(String::new()); // 期間は from〜to の 2 つだけ
    }
    let (cnt, chars) = row_filter_cost(axis, parts)?;
    if chars > MAX_CHARS {
        return Ok(format!(
            "値が{}種あり、{parts}分割すると1片で{cnt}種を条件式へ並べます（約{}字）。データベースが受け付ける長さを超えるため使えません",
            int_or0(axis, "category_count")?,
            commas(chars)
        ));
    }
    if cnt > MAX_VALUES {
        return Ok(format!("値が多すぎます（{parts}分割で1片が{cnt}種を外すことになります）"));
    }
    Ok(String::new())
}

/// その軸で行を分けられるか。理由も返す（axis_usable）。
pub fn axis_usable(a: &Map<String, Value>, parts: i64) -> R<(bool, String)> {
    if truthy(a.get("is_time")) {
        let pr = match a.get("period") {
            Some(v) if pyish::truthy(v) => v.as_object().cloned().ok_or(Pass)?,
            _ => Map::new(),
        };
        if truthy(pr.get("from")) && truthy(pr.get("to")) {
            return Ok((true, "期間で区切る".into()));
        }
        return Ok((false, "期間が設定されていません".into()));
    }
    if truthy(a.get("over8000")) {
        return Ok((false, "値が8000件を超えるため一覧にできません".into()));
    }
    let n = match a.get("category_count") {
        None | Some(Value::Null) => {
            let why =
                if truthy(a.get("category_error")) { pyish::py_str(&a["category_error"]) } else { "値の数を読めません".into() };
            return Ok((false, why));
        }
        Some(v) => v.clone(),
    };
    if int_of(&n)? < 2 {
        let tail = if truthy(a.get("category_error")) { format!("（{}）", pyish::py_str(&a["category_error"])) } else { String::new() };
        return Ok((false, format!("値が{}種しかありません{tail}", pyish::py_str(&n))));
    }
    let toolong = axis_filter_too_long(a, parts)?;
    if !toolong.is_empty() {
        return Ok((false, toolong));
    }
    Ok((true, format!("{}種の値を組に分ける", pyish::py_str(&n))))
}

/// 軸の決め方（その場の指定＞対象に保存された設定＞既定）。→ (方針, 番号, 名前)（row_axis_choice）。
pub struct Choice {
    pub mode: String,
    pub index: i64,
    pub name: String,
}

pub fn normalize_mode(v: Option<&Value>) -> String {
    let t = match v {
        Some(x) if pyish::truthy(x) => pyish::py_str(x).to_lowercase(),
        _ => "first".to_string(),
    };
    if MODES.contains(&t.as_str()) {
        t
    } else {
        "first".into()
    }
}

pub fn row_axis_choice(data: &Map<String, Value>, job: &Map<String, Value>) -> Choice {
    let pick = |k: &str| -> Option<Value> {
        match data.get(k) {
            Some(v) if !v.is_null() => Some(v.clone()),
            _ => job.get(k).cloned(),
        }
    };
    let (mut mode, mut name, idx) = (pick("row_axis_mode"), pick("row_axis_name"), pick("row_axis_index"));
    // 「分け方を探す」で選んだ名前を直接渡された場合は、名前指定として扱う
    if !mode.as_ref().is_some_and(pyish::truthy) && !pyish::strip(&pyish::text_or_empty(data.get("row_column"))).is_empty() {
        mode = Some(json!("name"));
        name = data.get("row_column").cloned();
    }
    let index = match idx {
        Some(v) if pyish::truthy(&v) => match &v {
            Value::String(s) => pyish::parse_int(s).ok().flatten().map_or(1, |n| n.clamp(1, 200)),
            Value::Number(_) | Value::Bool(_) => pyish::int_or(Some(&v), 1).map_or(1, |n| n.clamp(1, 200)),
            _ => 1,
        },
        _ => 1,
    };
    Choice {
        mode: normalize_mode(mode.as_ref()),
        index,
        name: pyish::strip(&match &name {
            Some(v) if pyish::truthy(v) => pyish::py_str(v),
            _ => String::new(),
        })
        .to_string(),
    }
}

/// 軸ごとの散らばり（axis_balance_scores の 1 件）。
#[derive(Debug, Clone)]
pub struct Score {
    pub top_share: f64,
    pub distinct: i64,
    pub rows: i64,
    pub blank_rows: i64,
}

fn axis_loses_rows(name: &str, scores: &HashMap<String, Score>) -> i64 {
    scores.get(name).map_or(0, |s| s.blank_rows)
}

/// 過去にサーバーが拒否した軸（名前 → 理由）。
pub type Blocked = HashMap<String, String>;

/// 行分割に使う軸を選ぶ。名前を指定されたときはそれを優先する（pick_row_axis）。→ (使う軸, 並べた一覧)。
pub fn pick_row_axis(axes: &[Map<String, Value>], parts: i64, prefer: &str, blocked: &Blocked) -> R<Picked> {
    let mut ranked: Vec<(Vec<i64>, Map<String, Value>)> = Vec::new();
    for a in axes {
        let (mut ok, mut why) = axis_usable(a, parts)?;
        let name = pyish::text_or_empty(a.get("name"));
        if ok {
            if let Some(reason) = blocked.get(&name) {
                ok = false;
                why = format!("前回サーバーに拒否されました（{}）", if reason.is_empty() { "理由不明" } else { reason });
            }
        }
        let n = int_or0(a, "category_count")?;
        let rank = vec![
            i64::from(!(!prefer.is_empty() && pyish::text_or_empty(a.get("name")) == prefer)),
            axis_priority(&pyish::text_or_empty(a.get("location"))),
            int_or0(a, "index")?,
        ];
        let mut m = a.clone();
        m.insert("usable".into(), json!(ok));
        m.insert("reason".into(), json!(why));
        m.insert("rank".into(), json!(rank));
        // `a.get('is_time') or n>=parts`（is_time が真ならその値のまま）
        let enough = if truthy(a.get("is_time")) { a["is_time"].clone() } else { json!(n >= parts) };
        m.insert("enough".into(), enough);
        ranked.push((rank, m));
    }
    ranked.sort_by(|x, y| x.0.cmp(&y.0));
    let ranked: Vec<Map<String, Value>> = ranked.into_iter().map(|(_, m)| m).collect();
    let best = ranked.iter().find(|x| truthy(x.get("usable")) && truthy(x.get("enough"))).cloned();
    Ok((best, ranked))
}

/// 決められた方針で軸を 1 本選ぶ。選べなければ理由を付けて返す（pick_row_axis_by_mode）。→ (使う軸, 並べた一覧, 理由)。
pub fn pick_row_axis_by_mode(
    axes: &[Map<String, Value>],
    parts: i64,
    mode: &str,
    index: i64,
    name: &str,
    scores: &HashMap<String, Score>,
    blocked: &Blocked,
) -> R<(Option<Axis>, Vec<Axis>, String)> {
    let nm = |a: &Map<String, Value>| pyish::text_or_empty(a.get("name"));
    let mut usable: Vec<&Map<String, Value>> = Vec::new();
    for a in axes {
        if axis_usable(a, parts)?.0 && !blocked.contains_key(&nm(a)) {
            usable.push(a);
        }
    }
    // 空の行がある軸は結果が合わなくなるので、選ぶ対象から外す。ただし全部が該当するときは外さない
    let safe: Vec<&Map<String, Value>> = usable.iter().copied().filter(|a| axis_loses_rows(&nm(a), scores) == 0).collect();
    if !scores.is_empty() && !safe.is_empty() {
        usable = safe;
    }
    let mut note = String::new();
    let want = pyish::strip(name);
    if mode == "name" && !want.is_empty() {
        let lost = axis_loses_rows(want, scores);
        if lost != 0 {
            note = format!("指定された「{name}」は値が空の行が{lost}行あり、分けるとその行が結果から落ちます。ほかの軸に切り替えます");
        } else {
            let (best, ranked) = pick_row_axis(axes, parts, want, blocked)?;
            if let Some(b) = best.filter(|b| nm(b) == want) {
                return Ok((Some(b), ranked, format!("名前で指定された「{name}」を使います")));
            }
            note = format!("指定された「{name}」は使えないので、表側の1番目に戻します");
        }
    } else if mode == "index" {
        let want_n = index.max(1);
        let hit =
            usable.iter().find(|a| pyish::text_or_empty(a.get("location")) == "表側" && int_or0(a, "index").unwrap_or(0) + 1 == want_n);
        if let Some(h) = hit {
            let (best, ranked) = pick_row_axis(axes, parts, &nm(h), blocked)?;
            if let Some(b) = best.filter(|b| nm(b) == nm(h)) {
                return Ok((Some(b), ranked, format!("指定された表側#{want_n}「{}」を使います", nm(h))));
            }
        }
        note = format!("指定された表側#{want_n}は使えないので、表側の1番目に戻します");
    } else if mode == "balanced" {
        let mut cand: Vec<(f64, i64, &Map<String, Value>)> = usable
            .iter()
            .filter(|a| pyish::text_or_empty(a.get("location")) == "表側" && scores.contains_key(&nm(a)))
            .map(|a| (scores[&nm(a)].top_share, int_or0(a, "index").unwrap_or(0), *a))
            .collect();
        cand.sort_by(|x, y| x.0.partial_cmp(&y.0).unwrap_or(std::cmp::Ordering::Equal).then(x.1.cmp(&y.1)));
        if let Some((share, _, a)) = cand.first() {
            let (best, ranked) = pick_row_axis(axes, parts, &nm(a), blocked)?;
            if let Some(b) = best.filter(|b| nm(b) == nm(a)) {
                let why = format!(
                    "表側のうち最も散らばっている「{}」を選びました（いちばん多い値が{:.0}%。候補{}本から）",
                    nm(a),
                    share * 100.0,
                    cand.len()
                );
                return Ok((Some(b), ranked, why));
            }
        }
        note = "直近の出力から散らばりを測れないので、表側の1番目に戻します".into();
    }
    // first、および上の方針で決まらなかった場合。表側の 1 番目から順に、使える軸を探す
    let key = |a: &&Map<String, Value>| (axis_priority(&pyish::text_or_empty(a.get("location"))), int_or0(a, "index").unwrap_or(0));
    let mut order = usable.clone();
    order.sort_by_key(key);
    let head = order.first().map(|a| nm(a)).unwrap_or_default();
    let (best, ranked) = pick_row_axis(axes, parts, &head, blocked)?;
    if let Some(b) = best {
        let mut skipped = String::new();
        if !scores.is_empty() {
            let mut all: Vec<&Map<String, Value>> = Vec::new();
            for a in axes {
                if axis_usable(a, parts)?.0 {
                    all.push(a);
                }
            }
            all.sort_by_key(key);
            if nm(&b) != all.first().map(|a| nm(a)).unwrap_or_default() {
                skipped = "（手前の軸は値が空の行があり、分けると行が落ちるので飛ばしました）".into();
            }
        }
        let why = format!(
            "{}表側から順に見て「{}」を使います{skipped}",
            if note.is_empty() { String::new() } else { format!("{note}。") },
            nm(&b)
        );
        return Ok((Some(b), ranked, why));
    }
    Ok((None, ranked, if note.is_empty() { "使える軸がありません".into() } else { note }))
}
