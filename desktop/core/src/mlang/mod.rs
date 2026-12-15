//! M 言語（Excel の Power Query の式）の処理系を Rust へ移す（段 6）。Python の lib/navi_m.py と同じ答えを返す。
//! 進め方: 字句（lex）→ 構文 → 評価 → 関数 → ファイルを読む口、の順に、段ごとに Python と突き合わせる。

mod binary;
mod build;
mod calendar;
pub mod clock;
pub mod conv;
mod convert;
mod csvjson;
mod datefmt;
mod datetext;
pub mod document;
pub mod eval;
mod files;
pub mod host;
pub mod lex;
pub mod libnames;
pub mod library;
mod list;
mod mathfn;
mod misc;
mod numfmt;
pub mod ops;
pub mod parse;
mod record;
mod table;
mod temporal;
mod text;
mod unavailable;
pub mod value;
mod values;
mod xlsx;
mod xmlmini;
mod zipmini;

pub use xlsx::{header_names, sheet_titles, text_sheet_rows};

/// ZIP を作る（deflate）。files は (名前〈ASCII〉, 中身)。dos は（時刻, 日付）の DOS 形式。
pub fn zip_bytes(files: &[(&str, Vec<u8>)], dos: (u16, u16)) -> Vec<u8> {
    zipmini::write(files, dos)
}

/// 持ち込まれた ZIP の中の名前と、1つずつ取り出す手だて（zipfile.ZipFile）。読めない形・大きすぎる部品（上限を超える展開）は Unsupported。
pub struct ZipView<'a>(zipmini::Zip<'a>);

impl<'a> ZipView<'a> {
    pub fn open(blob: &'a [u8]) -> value::R<ZipView<'a>> {
        zipmini::Zip::open(blob).map(ZipView)
    }

    pub fn names(&self) -> Vec<&str> {
        self.0.names()
    }

    /// 展開したあとの大きさ（ZipInfo.file_size）。無ければ None。
    pub fn size(&self, name: &str) -> Option<usize> {
        self.0.size_of(name)
    }

    /// 部品を読む。max を超える展開は Unsupported（Python は ValueError の文を返すので、その文は作らない）。
    pub fn read(&self, name: &str, max: usize) -> value::R<Option<Vec<u8>>> {
        if self.0.size_of(name).is_some_and(|n| n > max) {
            return Err(value::EvalErr::Unsupported);
        }
        self.0.read(name)
    }
}

/// Python の int(s)。読めなければ None（ValueError）。非 ASCII は決まらないので Unsupported。
pub fn py_int(s: &str) -> value::R<Option<i128>> {
    xlsx::py_int(s)
}

/// Python の float(s)。読めなければ None（ValueError）。非 ASCII は決まらないので Unsupported。
pub fn py_float(s: &str) -> value::R<Option<f64>> {
    if !s.is_ascii() {
        return Err(value::EvalErr::Unsupported);
    }
    let t = s.trim_matches(|c: char| matches!(c, ' ' | '\t' | '\n' | '\x0b' | '\x0c' | '\r' | '\x1c'..='\x1f'));
    let (neg, body) = match t.as_bytes().first() {
        Some(b'-') => (true, &t[1..]),
        Some(b'+') => (false, &t[1..]),
        _ => (false, t),
    };
    let lower = body.to_ascii_lowercase();
    if matches!(lower.as_str(), "inf" | "infinity") {
        return Ok(Some(if neg { f64::NEG_INFINITY } else { f64::INFINITY }));
    }
    if lower == "nan" {
        return Ok(Some(f64::NAN));
    }
    // 数字の間の 1 つの下線だけ許す
    let b = body.as_bytes();
    let mut clean = String::with_capacity(b.len());
    for (i, &c) in b.iter().enumerate() {
        if c == b'_' {
            let ok = i > 0 && i + 1 < b.len() && b[i - 1].is_ascii_digit() && b[i + 1].is_ascii_digit();
            if !ok {
                return Ok(None);
            }
        } else {
            clean.push(c as char);
        }
    }
    // 符号・数字・小数点・指数だけ（先頭の符号はもう外した）
    let cb = clean.as_bytes();
    let mut i = 0;
    let digits = |i: &mut usize| {
        let s = *i;
        while *i < cb.len() && cb[*i].is_ascii_digit() {
            *i += 1;
        }
        *i - s
    };
    let mut n = digits(&mut i);
    if i < cb.len() && cb[i] == b'.' {
        i += 1;
        n += digits(&mut i);
    }
    if n == 0 {
        return Ok(None);
    }
    if i < cb.len() && (cb[i] == b'e' || cb[i] == b'E') {
        i += 1;
        if i < cb.len() && (cb[i] == b'+' || cb[i] == b'-') {
            i += 1;
        }
        if digits(&mut i) == 0 {
            return Ok(None);
        }
    }
    if i != cb.len() {
        return Ok(None);
    }
    let v: f64 = clean.parse().map_err(|_| value::EvalErr::Unsupported)?;
    Ok(Some(if neg { -v } else { v }))
}

/// Text.From（文化圏の指定なし）。日付・時刻・期間も含む。
pub fn to_text_default(v: &value::Value) -> value::R<Option<String>> {
    datefmt::to_text(v, &value::Value::Null)
}

/// pathlib が整え直さない、きれいな場所か（Python の str(Path(p)) == p）。
pub fn is_clean_path(p: &str) -> bool {
    files::is_clean(p)
}

/// Path.suffix。
pub fn path_suffix(name: &str) -> &str {
    files::suffix_of(name)
}

/// os.path.join 相当。
pub fn path_join(top: &str, name: &str) -> String {
    files::join_path(top, name)
}

/// 日付・時刻の値の str（突き合わせの出力・誤りの文）。
pub fn temporal_str(v: &value::Value) -> String {
    temporal::str_of(v).unwrap_or_default()
}

/// 日時の isoformat（期間は合計のマイクロ秒）。
pub fn temporal_iso(v: &value::Value) -> String {
    temporal::iso_of(v).unwrap_or_default()
}

#[cfg(test)]
mod pynum_tests {
    use super::{py_float, py_int};

    #[test]
    fn py_float_follows_the_python_grammar() {
        let f = |s: &str| py_float(s).ok().unwrap();
        assert_eq!(f("1_000.5"), Some(1000.5));
        assert_eq!(f(" -1.5e-2 "), Some(-0.015));
        assert_eq!(f(".5"), Some(0.5));
        assert_eq!(f("5."), Some(5.0));
        assert_eq!(f("+7"), Some(7.0));
        assert!(f("inf").is_some_and(f64::is_infinite));
        assert!(f("-Infinity").is_some_and(|x| x == f64::NEG_INFINITY));
        assert!(f("NaN").is_some_and(f64::is_nan));
        for bad in ["_1", "1_", "1__0", "1_.5", "1._5", "e5", "1e", "1e+", ".", "", "abc", "0x10", "1 2", "--1", "1,5"] {
            assert_eq!(f(bad), None, "{bad}");
        }
        assert!(py_float("１２").is_err());
    }

    #[test]
    fn py_int_follows_the_python_grammar() {
        let i = |s: &str| py_int(s).ok().unwrap();
        assert_eq!(i("1_000"), Some(1000));
        assert_eq!(i(" -5 "), Some(-5));
        assert_eq!(i("007"), Some(7));
        for bad in ["_1", "1_", "1__0", "1.5", "", "-", "1e3", "0x1"] {
            assert_eq!(i(bad), None, "{bad}");
        }
    }
}
