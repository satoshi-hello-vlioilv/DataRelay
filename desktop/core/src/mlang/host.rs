//! 評価の外側から渡す文脈（navi_m.Host）。いまは、ファイル・フォルダーの場所の読み替え（相対の場所 → 配布の置き場 など）だけ。
//!
//! 無ければ、渡された場所のまま（Python の `Host()` の既定と同じ）。下読みの行数の上限（row_cap）・省いたことの書き留め（notes）・
//! 読んだフォルダーの記録（files_read）は、`begin` から `end` の間だけ働く（Python で Host が渡されている間に当たる）。
//! 開いたブックの控え（Host.cache）は持たない（同じ式の中で同じブックを読み直すだけで、答えは変わらない）。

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

#[derive(Default)]
struct Ctx {
    row_cap: usize,
    notes: Vec<String>,
    files_read: Vec<String>,
}

thread_local! {
    static CTX: RefCell<Option<Ctx>> = const { RefCell::new(None) };
}

/// 文脈を渡して評価を始める（Python の Host(row_cap=…)。0 や None は上限なし）。
pub fn begin(row_cap: Option<usize>) {
    CTX.with(|c| *c.borrow_mut() = Some(Ctx { row_cap: row_cap.unwrap_or(0), ..Ctx::default() }));
}

/// 評価を終え、書き留めた物（省いたこと・読んだフォルダー）を返す。
pub fn end() -> (Vec<String>, Vec<String>) {
    CTX.with(|c| c.borrow_mut().take()).map(|c| (c.notes, c.files_read)).unwrap_or_default()
}

/// 下読みの行数の上限（`h.row_cap if h else None`。0 は上限なし）。
pub fn row_cap() -> usize {
    CTX.with(|c| c.borrow().as_ref().map_or(0, |c| c.row_cap))
}

/// Host.note: 同じ文は 1 回だけ。文脈が無ければ何もしない。
pub fn note(text: String) {
    CTX.with(|c| {
        if let Some(c) = c.borrow_mut().as_mut() {
            if !c.notes.contains(&text) {
                c.notes.push(text);
            }
        }
    });
}

/// Host.files_read: 読んだフォルダーを記録する。文脈が無ければ何もしない。
pub fn file_read(root: &str) {
    CTX.with(|c| {
        if let Some(c) = c.borrow_mut().as_mut() {
            c.files_read.push(root.to_string());
        }
    });
}
