//! 窓を出さずに描く場面。撮影（examples/shoot.rs）と試験が、同じ場面の一覧を使う。

use gpui::{AnyView, App, Window};

/// 1 つの場面。`build` が、場面の状態を持った画面（AnyView）を作る。前の場面の状態は持ち越さない。
pub struct Scene {
    pub name: &'static str,
    pub build: fn(&mut Window, &mut App) -> AnyView,
}

/// すべての場面。画面を足したら、ここに並べる。
pub fn all() -> Vec<Scene> {
    let mut v = Vec::new();
    v.extend(crate::screens::version::scenes());
    v.extend(crate::screens::alert::scenes());
    v.extend(crate::screens::group::scenes());
    v.extend(crate::screens::waiting::scenes());
    v.extend(crate::screens::login::scenes());
    v.extend(crate::screens::candidates::scenes());
    v.extend(crate::screens::diagnostic::scenes());
    v.extend(crate::screens::logs::scenes());
    v.extend(crate::screens::calendar::scenes());
    v.extend(crate::screens::appbar::scenes());
    v.extend(crate::shell::scenes());
    v
}
