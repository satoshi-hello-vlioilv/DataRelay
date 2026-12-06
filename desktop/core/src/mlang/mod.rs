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

pub use xlsx::sheet_titles;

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
