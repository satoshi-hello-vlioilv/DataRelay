//! 後処理（navi_post）の言葉の表と、繰り返し列の検出・整形（2.77.0）。lib/navi_post.py・navi_web.py の受け口と同じ答えを返す。
//!
//! 手順の整え方（normalize_step・normalize_post）は config.rs（2.8.0〜）。ここは、画面が手順を並べる言葉（GET /api/post/meta）と、
//! 繰り返し列の展開（POST /api/m-query/repeat。列名から繰り返しを見つける・並びで決める・足りないところを言う）。
//! 手順を M の式に直す部分（compile）は、使う受け口（add-step・to-query）の段で移す。
//!
//! Python と同じに決められない場合は、書かずに Python へ回す（Pass）: 番号が 64 ビットに収まらない・列名に NUL を含む・
//! `int()` が読めない並びの指定（Python の例外の文をそのまま返すため）。

use crate::config::{self, Pass};
use crate::http::{Ask, Reply};
use crate::mlang::document::INPUT_NAME;
use crate::{pychar, pyish, routes::Core};
use serde_json::{json, Map, Value};
use std::cmp::Reverse;
use std::collections::{BTreeSet, HashMap, HashSet};

type R<T> = Result<T, Pass>;

/// 手順の種類（並びは画面の「手順を足す」の並び）。(鍵, 名前, Power Query が付けるステップ名, 説明)
pub(crate) const OPS: [(&str, &str, &str, &str); 9] = [
    ("unpivot", "ピボット解除", "ピボット解除された列", "横に並んだ列（1月・2月…）を、「属性」「値」の2列の縦持ちにします"),
    (
        "repeat",
        "繰り返し列の展開",
        "展開された繰り返し列",
        "番号付きで横に繰り返す列（品名1・数量1・品名2・数量2…）を、番号を除いた名前の列にまとめ、繰り返しごとの行にします",
    ),
    ("pivot", "ピボット", "ピボットされた列", "1つの列の値（1月・2月…）を見出しにして横に並べ、値の列を集計します"),
    ("group", "グループ化", "グループ化された行", "キーの列ごとに行をまとめ、合計・件数などを出します"),
    ("select", "他の列の削除", "削除された他の列", "選んだ列だけを、選んだ順に残します"),
    ("remove", "列の削除", "削除された列", "選んだ列を消します"),
    ("rename", "名前の変更", "名前が変更された列", "列の名前を変えます"),
    ("sort", "並べ替え", "並べ替えられた行", "列の値で行を並べ替えます"),
    ("m", "M の式", "カスタム", "1つ前の表を「前」で受け取り、M の式で整えます（例: Table.SelectRows(前, each [数量] > 0)）"),
];

/// 集計の仕方。(鍵, 名前)
const AGGS: [(&str, &str); 7] = [
    ("sum", "合計"),
    ("count", "件数"),
    ("average", "平均"),
    ("min", "最小"),
    ("max", "最大"),
    ("first", "最初の値"),
    ("none", "集計しない"),
];

/// グループ化の集計。(鍵, 名前)（navi_post.GROUP_AGGS の並び）
const GROUP_AGGS: [(&str, &str); 6] =
    [("count", "件数"), ("sum", "合計"), ("average", "平均"), ("min", "最小"), ("max", "最大"), ("count_distinct", "個別の件数")];

/// 番号を入れる列の既定の名前。
const REPEAT_INDEX: &str = "番号";
/// 型（番号を抜いた列名）の中で、番号のあった場所。
const MARK: char = '\0';
const SEPS: &str = " 　_-－‐・.:：/／#＃";
const BRACKETS: [(char, char); 8] =
    [('(', ')'), ('（', '）'), ('[', ']'), ('［', '］'), ('【', '】'), ('<', '>'), ('＜', '＞'), ('「', '」')];
/// 番号のすぐ後ろの単位（第1回・1月）は番号の一部として、番号の列の名前に回す。
const UNITS: &str = "回月日年期週号番次目件";

/// GET /api/post/meta … 手順の種類・集計の仕方の言葉（画面はここから並べる。言葉を2か所に持たない）。
pub(crate) fn get_meta(_: &Core, _: &Ask, _: &[String]) -> Reply {
    let ops: Vec<Value> = OPS.iter().map(|(k, label, step, help)| json!({"op": k, "label": label, "step": step, "help": help})).collect();
    let aggs: Vec<Value> = AGGS.iter().map(|(k, label)| json!({"agg": k, "label": label})).collect();
    let group: Vec<Value> = GROUP_AGGS.iter().map(|(k, label)| json!({"func": k, "label": label})).collect();
    Reply::json(200, &json!({"ok": true, "ops": ops, "aggs": aggs, "group_aggs": group, "input_name": INPUT_NAME}))
}

// ==== 文字の道具（Python の str と同じ決まり） =============================

fn is_sep(c: char) -> bool {
    SEPS.contains(c)
}

fn strip_seps(s: &str) -> &str {
    s.trim_matches(is_sep)
}

/// 番号を囲む括弧を除く（品名(#) → 品名#）。
fn unbracket(t: &str) -> String {
    let mut t = t.to_string();
    for (l, r) in BRACKETS {
        t = t.replace(&format!("{l}{MARK}{r}"), &MARK.to_string());
    }
    t
}

/// 列名の中の数字の連なり（`\d+`。Unicode の十進の数字）と、その値。64 ビットを超える値は、繰り返しの番号ではないので数えない。
fn runs(s: &str) -> Vec<(usize, usize, i64)> {
    let mut out = Vec::new();
    let mut cur: Option<(usize, Option<i64>)> = None;
    for (i, c) in s.char_indices().chain(std::iter::once((s.len(), '\n'))) {
        if i < s.len() && pychar::isdecimal(c) {
            let (start, v) = cur.unwrap_or((i, Some(0)));
            let d = i64::from(pychar::digit_value(c).unwrap_or(0));
            cur = Some((start, v.and_then(|v| v.checked_mul(10)?.checked_add(d))));
        } else if let Some((start, v)) = cur.take() {
            out.extend(v.map(|v| (start, i, v)));
        }
    }
    out
}

/// 型（番号を抜いた列名）→ まとめた列の名前。番号の跡の空の括弧・区切りを除く（品名(1) → 品名、明細_1_品名 → 明細_品名）。
fn clean_name(t: &str) -> String {
    let u = unbracket(t);
    let (a, z) = u.split_once(MARK).unwrap_or((&u, ""));
    let (a, z) = (a.trim_end_matches(is_sep), z.trim_start_matches(is_sep));
    let plain = t.replace(MARK, "");
    let joint = if !a.is_empty() && !z.is_empty() { plain.chars().find(|c| is_sep(*c)).unwrap_or('_').to_string() } else { String::new() };
    let joined = format!("{a}{joint}{z}");
    let joined = strip_seps(&joined);
    if !joined.is_empty() {
        joined.to_string()
    } else if !pyish::strip(&plain).is_empty() {
        pyish::strip(&plain).to_string()
    } else {
        "値".to_string()
    }
}

/// 重ならない名前にする（重なれば「_2」「_3」を付ける）。taken は先に使われている名前。
fn distinct(names: &[String], taken: &[String]) -> Vec<String> {
    let mut seen: HashSet<String> = taken.iter().cloned().collect();
    let mut out = Vec::new();
    for n in names {
        let (mut m, mut k) = (n.clone(), 2);
        while seen.contains(&m) {
            m = format!("{n}_{k}");
            k += 1;
        }
        seen.insert(m.clone());
        out.push(m);
    }
    out
}

/// 型の並び → (まとめた列の名前, 番号の列の名前)。
/// みな同じ前置き（明細1_品名 の「明細」）なら除いて短くし、番号の列を「明細番号」にする。番号のすぐ後ろの単位
/// （2024年1月売上 の「月」）もみな同じなら、番号の一部として名前から除き、番号の列を「2024年月」にする。
fn names_for(templates: &[String]) -> (Vec<String>, String) {
    let mut parts: Vec<(String, String)> = templates
        .iter()
        .map(|t| {
            let u = unbracket(t);
            let (a, z) = u.split_once(MARK).unwrap_or((&u, ""));
            (a.to_string(), z.to_string())
        })
        .collect();
    let full: Vec<String> = templates.iter().map(|t| clean_name(t)).collect();
    let first_of = |z: &str| z.chars().next().map(String::from).unwrap_or_default();
    let units: BTreeSet<String> = parts.iter().map(|p| first_of(&p.1)).collect();
    let unit = if UNITS.contains(first_of(&parts[0].1).as_str()) && units.len() == 1 { first_of(&parts[0].1) } else { String::new() };
    if !unit.is_empty() {
        parts = parts.into_iter().map(|(a, z)| (a, z.chars().skip(1).collect())).collect();
    }
    let heads: BTreeSet<&String> = parts.iter().map(|p| &p.0).collect();
    let head = if parts.len() >= 2 && heads.len() == 1 { parts[0].0.clone() } else { String::new() };
    if !strip_seps(&head).is_empty() || !unit.is_empty() {
        let short: Vec<String> =
            parts.iter().map(|(a, z)| clean_name(&format!("{}{MARK}{z}", if head.is_empty() { a.as_str() } else { "" }))).collect();
        let uniq: HashSet<&String> = short.iter().collect();
        if short.iter().all(|s| !s.is_empty()) && uniq.len() == short.len() {
            let mut base = strip_seps(&head).to_string();
            if base.ends_with('第') {
                base.pop();
            }
            let index = if unit.is_empty() { format!("{base}{REPEAT_INDEX}") } else { format!("{base}{unit}") };
            return (distinct(&short, &[]), if index.is_empty() { REPEAT_INDEX.to_string() } else { index });
        }
    }
    (distinct(&full, &[]), REPEAT_INDEX.to_string())
}

// ==== 繰り返し列の展開 ====================================================

/// 組ごとの列（無い列は None。手で決めた並びでは、空の名前もそのまま持つ）。
type Groups = Vec<Vec<Option<String>>>;

fn named(c: &Option<String>) -> Option<&str> {
    c.as_deref().filter(|s| !s.is_empty())
}

/// 見つけた・決めた繰り返し → 画面に出す1案（手順の形＋説明）。
fn finish(columns: &[String], groups: &Groups, numbers: &[i64], names: &[String], how: &str, index: &str) -> Value {
    let used: BTreeSet<&str> = groups.iter().flatten().filter_map(named).collect();
    let common: Vec<String> = columns.iter().filter(|c| !used.contains(c.as_str())).cloned().collect();
    let idx = distinct(&[index.to_string()], &common).remove(0);
    let names = distinct(names, &[common.clone(), vec![idx.clone()]].concat());
    // 同じ名前の列が重なれば、あとの位置（辞書の組み立てと同じ）
    let at: HashMap<&str, usize> = columns.iter().enumerate().map(|(i, c)| (c.as_str(), i)).collect();
    let mut pos: Vec<usize> = used.iter().filter_map(|c| at.get(c).copied()).collect();
    pos.sort_unstable();
    let rank: HashMap<usize, usize> = pos.iter().enumerate().map(|(r, p)| (*p, r)).collect();
    let first: Vec<&str> = groups.first().map(|g| g.iter().filter_map(named).collect()).unwrap_or_default();
    let block = !names.is_empty()
        && pos.len() == groups.len() * names.len()
        && groups
            .iter()
            .enumerate()
            .all(|(k, g)| g.iter().filter_map(named).all(|c| at.get(c).and_then(|p| rank.get(p)).is_some_and(|r| r / names.len() == k)));
    let step = json!({"op": "repeat", "groups": groups, "numbers": numbers, "names": names, "index": idx, "drop_empty": true});
    json!({
        "how": how, "step": step, "width": names.len(), "count": groups.len(), "columns": used.len(),
        "missing": groups.iter().flatten().filter(|c| named(c).is_none()).count(), "common": common.len(),
        "first": pos.first().map_or(0, |p| p + 1), "last": pos.last().map_or(0, |p| p + 1),
        "layout": if block { "block" } else { "mixed" }, "sample": first.iter().take(4).collect::<Vec<_>>(),
    })
}

/// 列名から、番号付きで繰り返す列のまとまりを見つける。→ 覆う列の多い順の案。
/// 列名の中の数字を1か所ずつ抜いて「型」にし（品名12 → 品名#）、2つ以上の番号を持つ型を、同じ番号の組を持つもの同士でまとめる。
/// 番号の一部が無い型（備考が 1〜8 だけ など）は、範囲の中にあれば同じまとまりに入れ、無い回は空にする。
fn find_repeats(columns: &[String], limit: usize) -> R<Vec<Value>> {
    // 型 → {番号: 列の位置}（出てきた順。同じ番号は最初の列）
    let mut tpl: Vec<(String, Vec<(i64, usize)>)> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for (ci, c) in columns.iter().enumerate() {
        for (s, e, n) in runs(c) {
            let t = format!("{}{MARK}{}", &c[..s], &c[e..]);
            let slot = *index.entry(t.clone()).or_insert_with(|| {
                tpl.push((t, Vec::new()));
                tpl.len() - 1
            });
            if !tpl[slot].1.iter().any(|(k, _)| *k == n) {
                tpl[slot].1.push((n, ci));
            }
        }
    }
    tpl.retain(|(_, v)| v.len() >= 2);
    let positions: HashMap<&str, &Vec<(i64, usize)>> = tpl.iter().map(|(t, v)| (t.as_str(), v)).collect();
    let mut by_set: Vec<(BTreeSet<i64>, Vec<String>)> = Vec::new();
    let mut set_index: HashMap<BTreeSet<i64>, usize> = HashMap::new();
    for (t, v) in &tpl {
        let key: BTreeSet<i64> = v.iter().map(|(n, _)| *n).collect();
        let slot = *set_index.entry(key.clone()).or_insert_with(|| {
            by_set.push((key, Vec::new()));
            by_set.len() - 1
        });
        by_set[slot].1.push(t.clone());
    }
    let mut clusters: Vec<&(BTreeSet<i64>, Vec<String>)> = by_set.iter().collect();
    clusters.sort_by_key(|c| (Reverse(c.0.len() * c.1.len()), Reverse(c.0.len())));
    let (mut out, mut taken): (Vec<Value>, HashSet<usize>) = (Vec::new(), HashSet::new());
    for (nums, ts) in clusters {
        if nums.len() * ts.len() < 2 {
            continue;
        }
        let span: Vec<usize> = ts.iter().flat_map(|t| positions[t.as_str()].iter().map(|(_, i)| *i)).collect();
        let (lo, hi) = (*span.iter().min().ok_or(Pass)?, *span.iter().max().ok_or(Pass)?);
        // 番号の欠けた型（ほかのまとまりで、番号がこのまとまりの一部で、列がこのまとまりの範囲の中にある）を足す
        let mut ts: Vec<String> = ts.clone();
        for (n2, t2) in &by_set {
            if n2.is_subset(nums) && n2.len() < nums.len() && n2.len() * 2 >= nums.len() {
                for t in t2 {
                    if positions[t.as_str()].iter().all(|(_, i)| (lo..=hi).contains(i)) && !ts.contains(t) {
                        ts.push(t.clone());
                    }
                }
            }
        }
        // 同じ位置どうしの並びは Python の set の順（実行ごとに変わる）なので、決まらない。位置が重なる型があれば Python へ
        let firsts: Vec<usize> = ts.iter().map(|t| positions[t.as_str()].iter().map(|(_, i)| *i).min().unwrap_or(0)).collect();
        if firsts.iter().collect::<HashSet<_>>().len() != firsts.len() {
            return Err(Pass);
        }
        ts.sort_by_key(|t| positions[t.as_str()].iter().map(|(_, i)| *i).min().unwrap_or(0));
        let cols_of = |ts: &[String]| -> HashSet<usize> { ts.iter().flat_map(|t| positions[t.as_str()].iter().map(|(_, i)| *i)).collect() };
        let mut cols = cols_of(&ts);
        if cols.iter().any(|c| taken.contains(c)) {
            // 同じ列を別の数字で読んだまとまり（2024年1月 の 2024 など）は、多く覆う方だけ
            ts.retain(|t| !positions[t.as_str()].iter().any(|(_, i)| taken.contains(i)));
            cols = cols_of(&ts);
            if ts.len() * nums.len() < 2 || ts.is_empty() {
                continue;
            }
        }
        taken.extend(cols);
        let order: Vec<i64> = nums.iter().copied().collect();
        let groups: Groups = order
            .iter()
            .map(|k| ts.iter().map(|t| positions[t.as_str()].iter().find(|(n, _)| n == k).map(|(_, ci)| columns[*ci].clone())).collect())
            .collect();
        let (names, idx) = names_for(&ts);
        out.push(finish(columns, &groups, &order, &names, "auto", &idx));
        if out.len() >= limit {
            break;
        }
    }
    out.sort_by_key(|c| Reverse(c["columns"].as_u64().unwrap_or(0)));
    Ok(out)
}

/// 列名 c が、型 t（番号の場所が MARK）の番号の列なら、その番号。
fn match_number(t: &str, c: &str) -> R<Option<i64>> {
    let (a, z) = t.split_once(MARK).ok_or(Pass)?;
    if c.starts_with(a) && c.ends_with(z) && c.chars().count() > a.chars().count() + z.chars().count() {
        let mid = c.get(a.len()..c.len().checked_sub(z.len()).ok_or(Pass)?).ok_or(Pass)?;
        let r = runs(mid);
        if r.len() == 1 && r[0].0 == 0 && r[0].1 == mid.len() {
            return Ok(Some(r[0].2));
        }
    }
    Ok(None)
}

/// 並びで決める（手で）: start 列目（1から）から width 列ずつ count 回。名前は、回ごとに変わる番号を除いた共通の部分。
/// 範囲が表を超えるときは Err（その文は画面にそのまま出す）。
fn repeat_by_layout(columns: &[String], start: i64, width: i64, count: i64) -> R<Result<Value, String>> {
    let (s, w, c, n) = (start as i128, width as i128, count as i128, columns.len() as i128);
    if s < 1 || w < 1 || c < 1 || s - 1 + w * c > n {
        return Ok(Err(format!("{start}列目から {width}列×{count}回 は、表の列（{}列）を超えます", columns.len())));
    }
    let (s, w, c) = ((s - 1) as usize, w as usize, c as usize);
    let groups: Vec<Vec<String>> = (0..c).map(|k| columns[s + k * w..s + (k + 1) * w].to_vec()).collect();
    let mut names = Vec::new();
    let mut nums: Option<Vec<i64>> = None;
    for j in 0..w {
        let col: Vec<&String> = groups.iter().map(|g| &g[j]).collect();
        let mut name = col[0].clone();
        for (rs, re, _) in runs(col[0]) {
            let t = format!("{}{MARK}{}", &col[0][..rs], &col[0][re..]);
            let got: Vec<Option<i64>> = col.iter().map(|x| match_number(&t, x)).collect::<R<_>>()?;
            if got.iter().all(Option::is_some) && got.iter().flatten().collect::<HashSet<_>>().len() == c {
                name = clean_name(&t);
                if nums.is_none() {
                    let v: Vec<i64> = got.iter().flatten().copied().collect();
                    nums = v.windows(2).all(|p| p[1] > p[0]).then_some(v);
                }
                break;
            }
        }
        names.push(name);
    }
    let groups: Groups = groups.into_iter().map(|g| g.into_iter().map(Some).collect()).collect();
    let nums = nums.filter(|v| !v.is_empty()).unwrap_or_else(|| (1..=c as i64).collect());
    Ok(Ok(finish(columns, &groups, &nums, &distinct(&names, &[]), "layout", REPEAT_INDEX)))
}

/// 整えた繰り返しの手順の中身（config::normalize_step の形）。
struct Repeat {
    groups: Vec<Vec<Option<String>>>,
    names: Vec<String>,
    index: String,
}

fn repeat_of(step: &Value) -> Repeat {
    let strs = |v: &Value| -> Vec<String> {
        v.as_array().map(|a| a.iter().map(|x| x.as_str().unwrap_or("").to_string()).collect()).unwrap_or_default()
    };
    let groups = step["groups"]
        .as_array()
        .map(|a| {
            a.iter().map(|g| g.as_array().map(|g| g.iter().map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default()).collect()
        })
        .unwrap_or_default();
    Repeat { groups, names: strs(&step["names"]), index: step["index"].as_str().unwrap_or("").to_string() }
}

/// 繰り返し列の展開の足りないところ。columns（いまの表の列）が分かれば、無い列・共通の列との名前の重なりも見る。
pub(crate) fn repeat_problems(step: &Value, columns: Option<&[String]>) -> Vec<String> {
    let s = repeat_of(step);
    let mut bad = Vec::new();
    if s.groups.len() < 2 {
        bad.push("繰り返しを2回分以上選んでください".to_string());
    }
    if s.names.is_empty() {
        bad.push("まとめる列（1回分の列）を選んでください".into());
        return bad;
    }
    if s.names.iter().any(String::is_empty) {
        bad.push("まとめた列の名前を、すべて入れてください".into());
    }
    let used: Vec<&str> = s.groups.iter().flatten().filter_map(named).collect();
    let dup: BTreeSet<&str> = used.iter().filter(|c| used.iter().filter(|x| x == c).count() > 1).copied().collect();
    if !dup.is_empty() {
        bad.push(format!("同じ列が2回以上入っています（{}）", dup.iter().take(5).copied().collect::<Vec<_>>().join("・")));
    }
    if s.groups.iter().any(|g| g.iter().all(Option::is_none)) {
        bad.push("列が1つも無い回があります".into());
    }
    let outs: Vec<&str> = s.names.iter().map(String::as_str).chain(std::iter::once(s.index.as_str())).collect();
    let same: BTreeSet<&str> = outs.iter().filter(|n| !n.is_empty() && outs.iter().filter(|x| x == n).count() > 1).copied().collect();
    if !same.is_empty() {
        bad.push(format!("まとめた列の名前が重なっています（{}）", same.iter().copied().collect::<Vec<_>>().join("・")));
    }
    if outs.iter().any(|n| n.starts_with("__")) {
        bad.push("「__」で始まる名前は使えません（中で使う列の名前です）".into());
    }
    if let Some(columns) = columns {
        let have: HashSet<&str> = columns.iter().map(String::as_str).collect();
        let lost: Vec<&str> = used.iter().filter(|c| !have.contains(*c)).copied().collect();
        if !lost.is_empty() {
            let more = if lost.len() > 5 { "ほか" } else { "" };
            bad.push(format!("表に無い列があります（{}{more}）", lost.iter().take(5).copied().collect::<Vec<_>>().join("・")));
        }
        let used_set: HashSet<&str> = used.iter().copied().collect();
        let clash: Vec<&str> = outs.iter().filter(|n| have.contains(*n) && !used_set.contains(*n)).copied().collect();
        if !clash.is_empty() {
            bad.push(format!("共通の列と同じ名前です（{}）。まとめた列の名前を変えてください", clash.join("・")));
        }
    }
    bad
}

fn repeat_summary(step: &Value) -> String {
    let s = repeat_of(step);
    let names = s.names.iter().take(3).cloned().collect::<Vec<_>>().join("・") + if s.names.len() > 3 { "ほか" } else { "" };
    format!("{}列×{}回 を行に（{names}）", s.names.len(), s.groups.len())
}

/// POST /api/m-query/repeat … 「変換」の札の「繰り返し列の展開」: いまの表の列名から、番号付きで繰り返す列のまとまりを見つける（候補）。
/// layout（start・width・count）を渡すと並びで決めた形を、step を渡すとその形の足りないところ（列名の重なりなど）も返す。
pub(crate) fn post_repeat(_: &Core, ask: &Ask, _: &[String]) -> Reply {
    answer_repeat(ask).unwrap_or_else(|_| Reply::pass())
}

fn answer_repeat(ask: &Ask) -> R<Reply> {
    let d: Map<String, Value> = crate::writer::body_object(ask, true)?;
    let cols: Vec<String> = pyish::py_iter(d.get("columns")).ok_or(Pass)?.iter().take(5000).map(pyish::py_str).collect();
    if cols.iter().any(|c| c.contains(MARK)) {
        return Err(Pass);
    }
    let mut out = json!({"ok": true, "candidates": find_repeats(&cols, 5)?, "layout": null, "problems": []});
    if let Some(Value::Object(lay)) = d.get("layout") {
        let int = |k: &str| lay.get(k).and_then(|v| pyish::int_opt(v).ok().flatten());
        let made = match (int("start"), int("width"), int("count")) {
            (Some(start), Some(width), Some(count)) => repeat_by_layout(&cols, start, width, count)?,
            _ => Err("始まりの列・列の数・回数は、数字で入れてください".into()),
        };
        match made {
            Ok(v) => out["layout"] = v,
            Err(msg) => out["layout_error"] = json!(msg),
        }
    }
    if let Some(Value::Object(step)) = d.get("step") {
        let mut s = step.clone();
        s.insert("op".into(), json!("repeat"));
        let step = config::normalize_step(&Value::Object(s))?.ok_or(Pass)?;
        out["problems"] = json!(repeat_problems(&step, Some(&cols)));
        out["summary"] = json!(repeat_summary(&step));
    }
    Ok(Reply::json(200, &out))
}
