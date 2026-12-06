//! 評価の外側から渡す文脈（navi_m.Host）。いまは、ファイル・フォルダーの場所の読み替え（相対の場所 → 配布の置き場 など）だけ。
//!
//! 無ければ、渡された場所のまま（Python の `Host()` の既定と同じ）。下読みの行数の上限（row_cap）・読んだファイルの記録・開いたブックの控えは、
//! それを使う関数（Excel.Workbook・Csv.Document の下読み）を移す段で足す。

use std::cell::RefCell;
use std::rc::Rc;

type Resolver = Rc<dyn Fn(&str) -> String>;

thread_local! {
    static RESOLVER: RefCell<Option<Resolver>> = const { RefCell::new(None) };
}

/// 場所の読み替えを入れる（None で戻す）。
pub fn set_resolver(f: Option<Resolver>) {
    RESOLVER.with(|r| *r.borrow_mut() = f);
}

/// `host.resolve(path)`（無ければそのまま）。
pub fn resolve(path: &str) -> String {
    match RESOLVER.with(|r| r.borrow().clone()) {
        Some(f) => f(path),
        None => path.to_string(),
    }
}
