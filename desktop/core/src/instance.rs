//! 中身の名乗り（GET /api/instance。lib/navi_web.py の instance_info）。
//!
//! 窓の自己診断（desktop/src/selftest.js）が、`instance_id` の変わるのを見て「中身が起こし直された」と見分ける。
//! instance_id は、この Rust の中身（プロセス）が起きるたびに変わる値を持つ。
//!
//! 中身の Python が居るあいだは Python が答える（Python の中身だけが起こし直されるとき、その instance_id が変わらないと見分けがつかないため）。
//! Python が居なければ、Rust が答える。

use crate::http::{Ask, Reply};
use crate::routes::Core;
use crate::{paths, version};
use serde_json::json;
use std::sync::OnceLock;

/// このプロセスの名乗り（起きるたびに変わる）。
fn instance_id() -> &'static str {
    static ID: OnceLock<String> = OnceLock::new();
    ID.get_or_init(|| uuid::Uuid::new_v4().to_string())
}

/// GET /api/instance
pub(crate) fn get_instance(core: &Core, _: &Ask, _: &[String]) -> Reply {
    if core.peer_alive() {
        return Reply::pass();
    }
    let Some(root) = core.program_root() else { return Reply::pass() };
    let running = version::running(core);
    let mut r = Reply::json(
        200,
        &json!({
            "app": "DataRelay",
            "instance_id": instance_id(),
            "display_name": "DataRelay",
            "version": running,
            "build_version": format!("{running}-web"),
            "pid": std::process::id(),
            "path": paths::py_path(&root.to_string_lossy()),
        }),
    );
    r.headers.push(("Cache-Control".into(), "no-store".into()));
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::Ask;
    use std::path::Path;

    fn ask() -> Ask<'static> {
        Ask { method: "GET", path: "/api/instance", query: "", headers: vec![], body: b"" }
    }

    #[test]
    fn answers_only_when_python_is_gone() {
        let core = Core::with_program(Path::new("."));
        let r = core.handle(&ask()).expect("中身（Python）が居なければ Rust が答える");
        let v: serde_json::Value = serde_json::from_slice(&r.body).unwrap();
        assert_eq!(v["instance_id"], json!(instance_id()));
        assert!(r.headers.iter().any(|(k, v)| k == "Cache-Control" && v == "no-store"));
        core.set_peer_alive(Box::new(|| true));
        assert!(core.handle(&ask()).is_none(), "Python が居るあいだは Python が答える（Python だけの起こし直しを見分けるため）");
    }
}
