//! Python の文字の判定（str.isalpha・isdigit・isdecimal・isnumeric・isalnum・isspace と、unicodedata.category の一部）。
//!
//! Rust 標準の char::is_alphabetic などは、Python の isalpha と対象の範囲が違う（例: 上付きの数字・一部の結合文字）ので、
//! Python から生成した表（pychar_tables.rs。desktop/tools/gen_pychar.py）を引く。M 言語の字句解析（mlang/lex.rs）が使う。
//! 表の Unicode の版は pychar_tables::UNICODE_VERSION。tests/test_rust_mlex.py が全コードポイントで Python と比べる。

use crate::pychar_tables as t;

/// 表を作った Python の Unicode の版
pub const UNICODE_VERSION: &str = t::UNICODE_VERSION;

fn has(table: &[(u32, u32)], c: char) -> bool {
    let cp = c as u32;
    let i = table.partition_point(|&(_, hi)| hi < cp);
    table.get(i).is_some_and(|&(lo, _)| lo <= cp)
}

pub fn isalpha(c: char) -> bool {
    has(t::ALPHA, c)
}

pub fn isdigit(c: char) -> bool {
    has(t::DIGIT, c)
}

pub fn isdecimal(c: char) -> bool {
    has(t::DECIMAL, c)
}

pub fn isnumeric(c: char) -> bool {
    has(t::NUMERIC, c)
}

/// str.isalnum()（isalpha・isdecimal・isdigit・isnumeric のどれか）
pub fn isalnum(c: char) -> bool {
    isalpha(c) || isdecimal(c) || isdigit(c) || isnumeric(c)
}

pub fn isspace(c: char) -> bool {
    has(t::SPACE, c)
}

/// unicodedata.category(c) が Mn・Mc・Pc・Cf のどれか
pub fn is_id_extra(c: char) -> bool {
    has(t::ID_EXTRA, c)
}

/// 表を作った Unicode の版で、割り当てが無い字（category が Cn）
pub fn is_unassigned(c: char) -> bool {
    has(t::UNASSIGNED, c)
}

/// isdigit の字を NFKC にして int() が読む 1 桁の値。読めない字（⑴ など）は None。
pub fn digit_value(c: char) -> Option<u8> {
    let cp = c as u32;
    let i = t::DIGIT_VALUE.partition_point(|&(_, hi, _)| hi < cp);
    t::DIGIT_VALUE.get(i).filter(|&&(lo, _, _)| lo <= cp).map(|&(lo, _, v0)| v0 + (cp - lo) as u8)
}

/// 全コードポイント（サロゲートを除く）を走査して、判定が真の連なりを返す（突き合わせの試験用）。
pub fn ranges_of(f: impl Fn(char) -> bool) -> Vec<(u32, u32)> {
    let mut out: Vec<(u32, u32)> = Vec::new();
    for cp in 0..0x110000u32 {
        let Some(c) = char::from_u32(cp) else { continue };
        if f(c) {
            match out.last_mut() {
                Some(last) if last.1 + 1 == cp => last.1 = cp,
                _ => out.push((cp, cp)),
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn like_python() {
        assert!(isalpha('あ') && isalpha('a') && isalpha('売') && !isalpha('1') && !isalpha('_'));
        assert!(isdigit('²') && isdigit('１') && !isdecimal('²') && isdecimal('１'));
        assert!(isalnum('²') && isalnum('Ⅻ') && !isalpha('Ⅻ') && isnumeric('Ⅻ'));
        assert!(isspace('　') && isspace('\u{1c}') && !isspace('a'));
        assert!(is_id_extra('\u{200d}') && is_id_extra('\u{0301}') && is_id_extra('‿') && !is_id_extra('a'));
        assert_eq!(
            (digit_value('7'), digit_value('７'), digit_value('²'), digit_value('٣'), digit_value('⑴'), digit_value('a')),
            (Some(7), Some(7), Some(2), Some(3), None, None)
        );
    }
}
