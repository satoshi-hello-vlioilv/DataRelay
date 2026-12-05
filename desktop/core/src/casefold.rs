//! Python の `str.casefold()`（大文字小文字を無視する比べ方で、両方の文を畳んでから比べる）。
//! 表は desktop/tools/gen_casefold.py が作る（casefold_tables.rs）。表に無い字は自分自身。

use crate::casefold_tables::CASEFOLD;

/// 文を畳む。
pub fn casefold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match CASEFOLD.binary_search_by_key(&(c as u32), |(cp, _)| *cp) {
            Ok(i) => out.push_str(CASEFOLD[i].1),
            Err(_) => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::casefold;

    #[test]
    fn folds_like_python() {
        assert_eq!(casefold("ABC"), "abc");
        assert_eq!(casefold("Straße"), "strasse");
        assert_eq!(casefold("ﬁ"), "fi");
        assert_eq!(casefold("ΣΑΣ"), "σασ");
        assert_eq!(casefold("日本語Ａ"), "日本語ａ");
        assert_eq!(casefold(""), "");
    }
}
