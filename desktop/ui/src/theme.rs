//! 色と大きさ。static/app.css の :root（--line --blue --blue2 --navy --muted --ok --bad --amber --surface --soft）と、
//! よく使う値をそのまま写す。画面ごとに色を決め直さない（統一感のため、色はここだけが持つ）。

use gpui::{rgb, Rgba};

pub const TEXT: u32 = 0x17232d;
pub const BACKGROUND: u32 = 0xf3f6f8;
pub const SURFACE: u32 = 0xffffff;
pub const SOFT: u32 = 0xf6f9fa;
pub const LINE: u32 = 0xd7e0e5;
pub const BLUE: u32 = 0x087c98;
pub const BLUE_DARK: u32 = 0x075f78;
pub const NAVY: u32 = 0x17384e;
pub const MUTED: u32 = 0x647581;
pub const OK: u32 = 0x087a57;
pub const BAD: u32 = 0xb93b32;
pub const AMBER: u32 = 0xa76100;
/// 札（chip）などの淡い面
pub const CHIP_BG: u32 = 0xe7f4f6;
pub const CHIP_TEXT: u32 = 0x216177;
/// モーダルの背面（#0d2433a8）
pub const BACKDROP: u32 = 0x0d2433;

pub fn c(hex: u32) -> Rgba {
    rgb(hex)
}

/// 字の大きさ（px。app.css の既定は 13px）。
pub mod size {
    pub const SMALL: f32 = 11.0;
    pub const BASE: f32 = 13.0;
    pub const LEAD: f32 = 16.0;
    pub const TITLE: f32 = 21.0;
}

/// 日本語を含む字の並び（app.css の font-family は Yu Gothic UI・Meiryo）。環境変数 DATARELAY_UI_FONT で替えられる（撮影・試験で、Windows 以外でも日本語を描くため）。
pub fn font_family() -> String {
    std::env::var("DATARELAY_UI_FONT").ok().filter(|f| !f.trim().is_empty()).unwrap_or_else(|| "Yu Gothic UI".to_string())
}

/// モーダルの背面（app.css の `dialog::backdrop{background:#0d2433a8}`。末尾の a8 が透け具合）
pub const BACKDROP_ALPHA: u32 = 0x0d2433a8;
/// 帯の淡い面・補助の字（app.css の各所で同じ値が繰り返し出てくる物を、ここで 1 回だけ持つ）
pub const SECONDARY_BG: u32 = 0xedf3f6;
pub const SECONDARY_TEXT: u32 = 0x294f63;
pub const SECONDARY_LINE: u32 = 0xd3e0e6;
pub const DANGER_BG: u32 = 0xfff0ee;
pub const FIELD_LINE: u32 = 0xaebdc6;
pub const LABEL: u32 = 0x425661;
pub const FOOT_BG: u32 = 0xf8fafb;

pub fn ca(hex: u32) -> gpui::Rgba {
    gpui::rgba(hex)
}
