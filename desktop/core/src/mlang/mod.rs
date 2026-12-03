//! M 言語（Excel の Power Query の式）の処理系を Rust へ移す（段 6）。Python の lib/navi_m.py と同じ答えを返す。
//! 進め方: 字句（lex）→ 構文 → 評価 → 関数 → ファイルを読む口、の順に、段ごとに Python と突き合わせる。

pub mod conv;
pub mod eval;
pub mod lex;
pub mod libnames;
pub mod library;
mod list;
pub mod ops;
pub mod parse;
mod record;
mod text;
pub mod value;
