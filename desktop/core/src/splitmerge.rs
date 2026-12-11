//! 分割で取った片（パート）の割り当てと、1 本の CSV への結合（app.py の _split_part_specs・merge_row_parts・merge_column_parts・
//! _merge_split_results。段 N4-8）。
//!
//! 行で分けた片は縦に積み（見出しは 1 回）、列で分けた片は共通の列（キー）で突き合わせて横につなぐ。行×列は、行の組ごとに列を結んでから縦に積む。
//! 読み書きは Python と同じ cp932・csv（QUOTE_MINIMAL・行の終わり \r\n）。
//! Python と同じ答えになるか分からない物（cp932 で読めない・書けない・ファイルを開けない・欄が上限を超える・行の欄が足りない）は
//! `MergeErr::Unsure` で返し、呼ぶ側が Python へ回す。
//! まだ実行から呼ばれない（分割で取る道を Rust へ移す段で使う）。
use crate::{navi, pyish, viewer};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// 結合の失敗。
#[derive(Debug, PartialEq)]
pub enum MergeErr {
    /// Python が ValueError で出す文（そのまま実行の失敗になる）
    Fail(String),
    /// 分割どうしの行の集合が食い違った（SplitRowsetMismatch。呼ぶ側は、この割り当てを以後使わない）
    Mismatch { message: String, first_rows: usize, other_rows: usize, part: String },
    /// Python と同じ答えになるか分からない（Python へ回す）
    Unsure,
}

type R<T> = Result<T, MergeErr>;

fn fail<T>(s: impl Into<String>) -> R<T> {
    Err(MergeErr::Fail(s.into()))
}

/// 走らせる片 1 つ。
#[derive(Debug, Clone, PartialEq)]
pub struct PartSpec {
    pub index: i64,
    pub label: String,
    /// この片で外す列
    pub drop: Vec<String>,
    /// この片が担当する行（行を分けるとき）
    pub row_axis: Option<Value>,
    pub row_group: Option<i64>,
    pub col_group: Option<i64>,
    pub out_csv: PathBuf,
}

fn int_of(v: Option<&Value>) -> i64 {
    v.and_then(Value::as_i64).unwrap_or(0)
}

fn strings(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array).map(|a| a.iter().map(pyish::py_str).collect()).unwrap_or_default()
}

/// 走らせる片の一覧。列だけ・行だけ・行×列の 3 通りを 1 か所で組み立てる（_split_part_specs）。戻りは (片, 片の数, 形の文)。
/// `chosen` は保存済みの割り当て（plan: [{index, drop}]）、`ap` は行の割り当て（[{index, row_axis}]）。
pub fn split_part_specs(kind: &str, chosen: &Value, ap: &[Value], work: &Path) -> (Vec<PartSpec>, usize, String) {
    let plan: Vec<Value> = chosen.get("plan").and_then(Value::as_array).cloned().unwrap_or_default();
    if kind == "row" {
        let total = ap.len();
        let specs = ap
            .iter()
            .map(|x| {
                let i = int_of(x.get("index"));
                PartSpec {
                    index: i,
                    label: format!("行{i}/{total}"),
                    drop: vec![],
                    row_axis: x.get("row_axis").cloned(),
                    row_group: Some(i),
                    col_group: None,
                    out_csv: work.join(format!("row{i}.csv")),
                }
            })
            .collect();
        return (specs, total, format!("行{total}分割"));
    }
    if kind == "grid" {
        let mut specs: Vec<PartSpec> = vec![];
        for x in ap {
            for cp in &plan {
                let (xi, ci) = (int_of(x.get("index")), int_of(cp.get("index")));
                specs.push(PartSpec {
                    index: specs.len() as i64 + 1,
                    label: format!("行{xi}×列{ci}"),
                    drop: strings(cp.get("drop")),
                    row_axis: x.get("row_axis").cloned(),
                    row_group: Some(xi),
                    col_group: Some(ci),
                    out_csv: work.join(format!("g{xi}_{ci}.csv")),
                });
            }
        }
        let n = specs.len();
        return (specs, n, format!("行{}×列{}", ap.len(), plan.len()));
    }
    let specs = plan
        .iter()
        .map(|p| {
            let i = int_of(p.get("index"));
            PartSpec {
                index: i,
                label: format!("パート{i}/{}", plan.len()),
                drop: strings(p.get("drop")),
                row_axis: None,
                row_group: None,
                col_group: None,
                out_csv: work.join(format!("part{i}.csv")),
            }
        })
        .collect();
    (specs, plan.len(), format!("列{}分割", plan.len()))
}

// ---- 読み書き（cp932・csv） -------------------------------------------------------------------

fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
}

/// 1 つの CSV を、行の並びとして読む（open(encoding='cp932', newline='') と csv.reader）。読めなければ Unsure。
fn read_rows(p: &Path) -> R<Vec<Vec<String>>> {
    let bytes = std::fs::read(p).map_err(|_| MergeErr::Unsure)?;
    let text = navi::cp932_decode_strict(&bytes).ok_or(MergeErr::Unsure)?;
    viewer::read_csv(&text, ',').map_err(|_| MergeErr::Unsure)
}

/// 書き出す（cp932・csv.writer）。書けなければ Unsure。`mkdir` は、置き場のフォルダーが無ければ作るか（merge_row_parts だけが作る）。
fn write_rows(dest: &Path, rows: &[Vec<String>], mkdir: bool) -> R<()> {
    let mut text = String::new();
    for r in rows {
        text.push_str(&viewer::csv_row(r, ','));
    }
    let bytes = navi::cp932_encode(&text).map_err(|_| MergeErr::Unsure)?;
    if let Some(d) = dest.parent().filter(|_| mkdir) {
        std::fs::create_dir_all(d).map_err(|_| MergeErr::Unsure)?;
    }
    std::fs::write(dest, bytes).map_err(|_| MergeErr::Unsure)
}

/// 同じ名前が 2 回以上現れる列（duplicate_columns）。(名前, 数) を最初に出た順に。
fn duplicates(cols: &[String]) -> Vec<(String, usize)> {
    let mut seen: Vec<(String, usize)> = vec![];
    for c in cols {
        match seen.iter_mut().find(|(n, _)| n == c) {
            Some((_, k)) => *k += 1,
            None => seen.push((c.clone(), 1)),
        }
    }
    seen.into_iter().filter(|(_, k)| *k > 1).collect()
}

fn dup_text(d: &[(String, usize)]) -> String {
    d.iter().take(5).map(|(n, k)| format!("{n}×{k}")).collect::<Vec<_>>().join("、")
}

fn list_repr(v: &[String]) -> String {
    format!("[{}]", v.iter().take(5).map(|s| pyish::repr_str(s)).collect::<Vec<_>>().join(", "))
}

// ---- 行の片を縦に積む --------------------------------------------------------------------------

/// 行分割の結果を縦に積む（merge_row_parts）。見出しは 1 回だけ。見出しが 1 つでも食い違えば失敗。戻りは (行数, 列数)。
/// 失敗したときも、そこまで積んだ分は書いてある（Python はファイルを開いたまま失敗する）。
pub fn merge_row_parts(files: &[PathBuf], dest: &Path) -> R<(usize, usize)> {
    if files.is_empty() {
        return fail("結合するパートがありません");
    }
    let mut out: Vec<Vec<String>> = vec![];
    let mut head: Option<Vec<String>> = None;
    let mut rows = 0usize;
    let mut err: Option<MergeErr> = None;
    for f in files {
        let all = match read_rows(f) {
            Ok(a) => a,
            Err(e) => {
                err = Some(e);
                break;
            }
        };
        let mut it = all.into_iter();
        let Some(hd) = it.next() else {
            err = Some(MergeErr::Fail(format!("{} が空です", file_name(f))));
            break;
        };
        match &head {
            None => {
                head = Some(hd.clone());
                out.push(hd);
            }
            Some(h) if *h != hd => {
                err = Some(MergeErr::Fail(format!(
                    "{} の見出しが1つ目と違います（{}列 対 {}列）。行分割では全パートが同じ列を返すはずです",
                    file_name(f),
                    hd.len(),
                    h.len()
                )));
                break;
            }
            Some(_) => {}
        }
        for r in it {
            out.push(r);
            rows += 1;
        }
    }
    // 開いたあとの失敗でも、書けたところまでは残る
    write_rows(dest, &out, true)?;
    match err {
        Some(e) => Err(e),
        None => Ok((rows, head.map_or(0, |h| h.len()))),
    }
}

// ---- 列の片を横につなぐ ------------------------------------------------------------------------

/// 列分割の結果を横に結合する（merge_column_parts）。突き合わせの列は、全パートに共通して現れる列。食い違いは必ず失敗にする。
/// `log` には、Python が log.info に出す文を足す。戻りは (行数, 列数)。
pub fn merge_column_parts(
    files: &[PathBuf],
    dest: &Path,
    key_columns: &[String],
    column_order: &[String],
    log: &mut Vec<String>,
) -> R<(usize, usize)> {
    let mut parts: Vec<(String, Vec<String>, Vec<Vec<String>>)> = vec![];
    for pf in files {
        let mut rows = read_rows(pf)?;
        if rows.is_empty() {
            return fail(format!("分割結果が空です: {}", pf.display()));
        }
        let hdr = rows.remove(0);
        parts.push((file_name(pf), hdr, rows));
    }
    if parts.is_empty() {
        return Err(MergeErr::Unsure); // Python は parts[0] で IndexError
    }
    for (name, hdr, _) in &parts {
        let d = duplicates(hdr);
        if !d.is_empty() {
            return fail(format!("{name} に同じ名前の列があります: {}", dup_text(&d)));
        }
    }
    if !column_order.is_empty() {
        let d = duplicates(column_order);
        if !d.is_empty() {
            return fail(format!("出力に同じ名前の列があるため結合できません: {}", dup_text(&d)));
        }
    }
    let mut common: HashSet<&String> = parts[0].1.iter().collect();
    for (_, hdr, _) in &parts[1..] {
        let h: HashSet<&String> = hdr.iter().collect();
        common.retain(|c| h.contains(c));
    }
    let keys: Vec<String> = parts[0].1.iter().filter(|c| common.contains(c)).cloned().collect();
    if keys.is_empty() {
        return fail("全パートに共通する列がないため、突き合わせられません");
    }
    if !key_columns.is_empty() && !key_columns.iter().all(|c| common.contains(c)) {
        let missing: Vec<String> = key_columns.iter().filter(|c| !common.contains(c)).cloned().collect();
        log.push(format!(
            "SPLIT_MERGE_KEYS 想定していた固定列のうち {} 件が全パートには無いため、共通列 {} 件で突き合わせます（不足例: {}）",
            missing.len(),
            keys.len(),
            list_repr(&missing)
        ));
    }
    let mut order: Vec<Vec<String>> = vec![];
    let mut base: HashMap<Vec<String>, Vec<String>> = HashMap::new();
    let mut header: Vec<String> = vec![];
    for (n, (name, hdr, body)) in parts.iter().enumerate() {
        let ki: Vec<usize> = keys.iter().map(|c| hdr.iter().position(|h| h == c).unwrap_or(0)).collect();
        let kset: HashSet<usize> = ki.iter().copied().collect();
        let rest: Vec<usize> = (0..hdr.len()).filter(|i| !kset.contains(i)).collect();
        let need = ki.iter().chain(rest.iter()).copied().max().map_or(0, |m| m + 1);
        let mut m: HashMap<Vec<String>, Vec<String>> = HashMap::new();
        for r in body {
            if r.len() < need {
                return Err(MergeErr::Unsure); // Python は IndexError
            }
            m.insert(ki.iter().map(|&i| r[i].clone()).collect(), rest.iter().map(|&i| r[i].clone()).collect());
        }
        if m.len() != body.len() {
            return fail(format!("キーが一意ではありません: {name}"));
        }
        if n == 0 {
            order = body.iter().map(|r| ki.iter().map(|&i| r[i].clone()).collect()).collect();
            base = m;
            header = keys.iter().cloned().chain(rest.iter().map(|&i| hdr[i].clone())).collect();
        } else {
            let same = m.len() == base.len() && m.keys().all(|k| base.contains_key(k));
            if !same {
                return Err(MergeErr::Mismatch {
                    message: format!(
                        "分割間で行集合が一致しません（1つ目 {}行 / {name} {}行）。データ項目を外すと返ってくる行が変わる問い合わせのため、列分割は使えません。",
                        base.len(),
                        m.len()
                    ),
                    first_rows: base.len(),
                    other_rows: m.len(),
                    part: name.clone(),
                });
            }
            let have: HashSet<String> = header.iter().cloned().collect();
            let keep: Vec<usize> = (0..rest.len()).filter(|&j| !have.contains(&hdr[rest[j]])).collect();
            header.extend(keep.iter().map(|&j| hdr[rest[j]].clone()));
            for k in &order {
                let add: Vec<String> = keep.iter().map(|&j| m[k][j].clone()).collect();
                if let Some(b) = base.get_mut(k) {
                    b.extend(add);
                }
            }
        }
    }
    let mut merged: Vec<Vec<String>> = order
        .iter()
        .map(|k| {
            let mut r = k.clone();
            r.extend(base[k].iter().cloned());
            r
        })
        .collect();
    // 元の列順へ戻す（並びが違うだけで内容が同じでも、比較で不一致になるため）
    if !column_order.is_empty() {
        let pos: HashMap<&String, usize> = header.iter().enumerate().map(|(i, c)| (c, i)).collect();
        let missing: Vec<String> = column_order.iter().filter(|c| !pos.contains_key(c)).cloned().collect();
        if !missing.is_empty() {
            return fail(format!("結合後に足りない列があります: {}", list_repr(&missing)));
        }
        if header.len() != column_order.len() {
            let want: HashSet<&String> = column_order.iter().collect();
            let extra: Vec<String> = header.iter().filter(|c| !want.contains(c)).cloned().collect();
            let tail = if extra.is_empty() { String::new() } else { format!("（余分: {}）", list_repr(&extra)) };
            return fail(format!("結合後の列数が違います: {} != {}{tail}", header.len(), column_order.len()));
        }
        let idx: Vec<usize> = column_order.iter().map(|c| pos[c]).collect();
        header = column_order.to_vec();
        merged = merged.iter().map(|r| idx.iter().map(|&i| r[i].clone()).collect()).collect();
    }
    let dup: Vec<(String, usize)> = duplicates(&header);
    if !dup.is_empty() {
        let names: Vec<String> = dup.into_iter().map(|(n, _)| n).collect();
        return fail(format!("結合後に同じ名前の列が残っています: {}", list_repr(&names)));
    }
    let (rows, cols) = (merged.len(), header.len());
    let mut all = vec![header];
    all.extend(merged);
    write_rows(dest, &all, false)?;
    Ok((rows, cols))
}

/// 片を 1 本へまとめる。行は縦に積み、列は横につなぐ。行×列はその両方（_merge_split_results）。
/// `files` は各片の出力ファイル（specs と同じ並び）。行×列の途中のファイルは work の下の rowgroup<N>.csv。
pub fn merge_split_results(
    kind: &str,
    specs: &[PartSpec],
    files: &[PathBuf],
    chosen: &Value,
    work: &Path,
    dest: &Path,
    log: &mut Vec<String>,
) -> R<(usize, usize)> {
    let keys = strings(chosen.get("keys"));
    let columns = strings(chosen.get("columns"));
    if kind == "row" {
        return merge_row_parts(files, dest);
    }
    if kind == "grid" {
        let mut byrow: std::collections::BTreeMap<i64, Vec<PathBuf>> = Default::default();
        for (spec, f) in specs.iter().zip(files) {
            byrow.entry(spec.row_group.unwrap_or(0)).or_default().push(f.clone());
        }
        let mut stitched = vec![];
        for (g, fs) in &byrow {
            let out = work.join(format!("rowgroup{g}.csv"));
            merge_column_parts(fs, &out, &keys, &columns, log)?;
            stitched.push(out);
        }
        return merge_row_parts(&stitched, dest);
    }
    merge_column_parts(files, dest, &keys, &columns, log)
}

/// 試験の入り口用（結果を JSON にする）。
pub fn result_json(r: R<(usize, usize)>, log: &[String]) -> Value {
    match r {
        Ok((rows, cols)) => json!({"ok": true, "rows": rows, "cols": cols, "log": log}),
        Err(MergeErr::Fail(m)) => json!({"ok": false, "kind": "fail", "error": m, "log": log}),
        Err(MergeErr::Mismatch { message, first_rows, other_rows, part }) => {
            json!({"ok": false, "kind": "mismatch", "error": message, "first_rows": first_rows, "other_rows": other_rows, "part": part, "log": log})
        }
        Err(MergeErr::Unsure) => json!({"ok": false, "kind": "unsure", "log": log}),
    }
}
