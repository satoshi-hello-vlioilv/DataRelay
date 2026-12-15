//! 窓を出さずに描いて PNG にする。使い方: `cargo run --release --example shoot -- <出力フォルダー> [場面の名前…]`
//!
//! 大きさは「論理の大きさ × 表示倍率」。利用者の PC（2160×1440・倍率 125%）は論理 1728×1152、フル HD・125% は 1536×864。
//! 環境変数 DATARELAY_UI_FONT で字を替える（Linux の撮影では日本語の字が要る。例: IPAGothic）。

use datarelay_ui::scene;
use gpui::{px, size, AppContext as _, HeadlessAppContext};
use std::path::PathBuf;
use std::sync::Arc;

const SIZES: [(&str, f32, f32); 2] = [("pc", 1728.0, 1152.0), ("fhd", 1536.0, 864.0)];
const SCALE: f32 = 1.25;

fn main() {
    let mut args = std::env::args().skip(1);
    let out = PathBuf::from(args.next().expect("出力フォルダーを渡してください"));
    let only: Vec<String> = args.collect();
    std::fs::create_dir_all(&out).expect("出力フォルダーを作れません");
    let font = datarelay_ui::theme::font_family();
    for s in scene::all().into_iter().filter(|s| only.is_empty() || only.iter().any(|o| o == s.name)) {
        for (label, w, h) in SIZES {
            // 場面ごとに新しい窓（前の場面の状態を持ち越さない）
            let text = Arc::new(gpui_wgpu::CosmicTextSystem::new(&font));
            let mut cx =
                HeadlessAppContext::with_platform(text, Arc::new(gpui_kit_assets::Assets), gpui_platform::current_headless_renderer);
            // 入力欄などの部品集（gpui-component）の初期化と、窓の根（Root）。本物の窓も同じ並びで作る
            cx.update(gpui_component::init);
            let build = s.build;
            let window = cx
                .open_window(size(px(w), px(h)), move |win, app| {
                    let view = build(win, app);
                    let shell = app.new(|_| Shell { view });
                    app.new(|cx| gpui_component::Root::new(shell, win, cx))
                })
                .expect("窓を開けません");
            cx.simulate_window_scale_factor_change(window.into(), SCALE);
            cx.run_until_parked();
            let img = cx.capture_screenshot(window.into()).expect("撮れません");
            let path = out.join(format!("{}-{label}.png", s.name));
            img.save(&path).expect("PNG を書けません");
            println!("{} {}x{}", path.display(), img.width(), img.height());
        }
    }
}

/// 場面の画面を窓いっぱいに載せる外枠。
struct Shell {
    view: gpui::AnyView,
}

impl gpui::Render for Shell {
    fn render(&mut self, _: &mut gpui::Window, _: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
        use gpui::prelude::*;
        gpui::div().size_full().child(self.view.clone())
    }
}
