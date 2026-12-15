//! DataRelay の画面（GPUI）。Web の画面（static/app.js・templates・app.css）を、同じ意味で 1 つずつ写していく置き場。
//!
//! - `backend` … 中身（datarelay-core）を `/api/…` と同じ JSON で、HTTP を通さず関数で呼ぶ口。画面はここだけを通す
//! - `theme`   … 色・字の大きさ・間隔（app.css の値をそのまま写した物）。画面の各ファイルが同じ値を使う
//! - `screens` … 画面。1 画面 = 1 ファイル。中身の答えを読む部分（model）と描く部分（view）を分け、model は GPUI なしで試験する
//! - `shell`   … 窓の外枠。画面が出した「押された」を受けて、中身を呼び、小窓（事前診断結果・接続情報・グループ）を出し入れする
//! - `scene`   … 窓を出さずに描く場面（撮影と試験が使う）。docs/GPUI_PLAN.md

pub mod backend;
pub mod parts;
pub mod scene;
pub mod screens;
pub mod shell;
pub mod theme;
