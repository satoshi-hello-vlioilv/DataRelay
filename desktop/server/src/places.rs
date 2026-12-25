//! 「読み書きできる場所」（GET・PUT /api/server/places）。決まりそのものは datarelay_core::fence が持つ。
//!
//! 管理する人が場所を決めるときに、いまの対象が使っている場所と、決めた場所の外に出る対象を見せる。

use datarelay_core::fence::{self, Root};
use datarelay_core::{paths, usedplaces, Core};
use serde_json::{json, Value};
use std::path::Path;

/// 1 度に決められる数（まちがって大量に送られた物を受け取らない）。
const LIMIT: usize = 100;

/// 決めてある場所と、対象が使っている場所。
pub fn show(core: &Core) -> Result<Value, String> {
    let kept = fence::folders();
    let used = usedplaces::all(core).ok_or("対象の一覧を読めませんでした。少し待ってから、もう一度試してください")?;
    let roots: Vec<Root> = kept.iter().flatten().map(|f| Root::new(f)).collect();
    let own = Root::new(&paths::local_root().join("data").to_string_lossy());
    let folders: Vec<Value> = kept
        .iter()
        .flatten()
        .zip(&roots)
        .map(|(f, r)| {
            let names: Vec<&String> = used.iter().filter(|(_, ps)| ps.iter().any(|p| r.holds(&p.path))).map(|(n, _)| n).collect();
            json!({"path": f, "there": Path::new(f).is_dir(), "jobs": names})
        })
        .collect();
    // 決めた場所の外で使っているフォルダー。使う対象の多い順
    let mut outside: Vec<(String, Vec<&str>)> = vec![];
    for (name, places) in &used {
        for p in places.iter().filter(|p| !own.holds(&p.path) && !roots.iter().any(|r| r.holds(&p.path))) {
            let at = p.folder();
            match outside.iter_mut().find(|(x, _)| paths::same_text(x, &at)) {
                Some((_, names)) if names.contains(&name.as_str()) => {}
                Some((_, names)) => names.push(name),
                None => outside.push((at, vec![name])),
            }
        }
    }
    let mut outside = under_top(outside);
    outside.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then_with(|| a.0.cmp(&b.0)));
    let outside: Vec<Value> = outside.into_iter().map(|(path, names)| json!({"path": path, "jobs": names})).collect();
    Ok(json!({"ok": true, "folders": folders, "outside": outside, "broken": kept.is_none()}))
}

/// ほかの場所の下にある物を、上の場所にまとめる（上を使えるようにすれば、下も使える）。
fn under_top(mut list: Vec<(String, Vec<&str>)>) -> Vec<(String, Vec<&str>)> {
    list.sort_by_key(|(p, _)| p.len());
    let mut out: Vec<(Root, String, Vec<&str>)> = vec![];
    for (at, names) in list {
        match out.iter_mut().find(|(top, _, _)| top.holds(&at)) {
            Some((_, _, all)) => {
                let more: Vec<&str> = names.into_iter().filter(|n| !all.contains(n)).collect();
                all.extend(more);
            }
            None => out.push((Root::new(&at), at, names)),
        }
    }
    out.into_iter().map(|(_, at, names)| (at, names)).collect()
}

/// 決め直す。→ 決まった場所。
pub fn decide(core: &Core, sent: &Value) -> Result<Vec<String>, String> {
    let bases = core.bases().ok_or("アプリの場所が分かりません")?;
    let home = Root::new(&paths::local_root().to_string_lossy());
    let list = sent["folders"].as_array().filter(|a| a.len() <= LIMIT).ok_or("場所の一覧を読めません")?;
    let mut out: Vec<String> = vec![];
    for x in list {
        let raw = x.as_str().unwrap_or("").trim().trim_matches('"').trim();
        let at = paths::expand(raw);
        if !paths::is_absolute(&paths::py_path(&at)) {
            return Err(format!("場所は、ドライブ（D:\\ など）か共有（\\\\ で始まる道）から書いてください: {raw}"));
        }
        let at = bases.resolve_path(Some(&at), None);
        if home.holds(&at) || home.holds(&paths::resolve(&at)) {
            return Err(format!("アプリ自身の置き場は選べません（出力先の既定は、選ばなくても使えます）: {raw}"));
        }
        if !out.iter().any(|o| paths::same_text(o, &at)) {
            out.push(at);
        }
    }
    fence::save(&out)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_under_another_joins_the_upper_one() {
        let list = vec![("/s/部門/日次".into(), vec!["a", "b"]), ("/s/部門".into(), vec!["b"]), ("/s/部門別".into(), vec!["c"])];
        let got = under_top(list);
        assert_eq!(got, vec![("/s/部門".to_string(), vec!["b", "a"]), ("/s/部門別".to_string(), vec!["c"])]);
    }
}
