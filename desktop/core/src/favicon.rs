//! GET /favicon.ico（lib/navi_web.py の favicon）。アイコンの実体は static\ にある。ICO を優先し、無い環境では SVG へ、それも無ければアプリの直下の favicon.ico。
//! どれも無ければ 404（空）。

use crate::http::{Ask, Reply};
use crate::routes::Core;

pub(crate) fn get_favicon(core: &Core, _: &Ask, _: &[String]) -> Reply {
    let Some(prog) = core.program_root() else { return Reply::pass() };
    let candidates = [
        (prog.join("static").join("favicon.ico"), "image/x-icon"),
        (prog.join("static").join("favicon.svg"), "image/svg+xml"),
        (prog.join("favicon.ico"), "image/x-icon"),
    ];
    for (path, ctype) in candidates {
        if !path.is_file() {
            continue;
        }
        return match std::fs::read(&path) {
            Ok(body) => Reply {
                status: 200,
                headers: vec![("Content-Type".into(), ctype.into()), ("Cache-Control".into(), "public, max-age=86400".into())],
                body,
            },
            Err(_) => Reply::pass(), // 読めない（Python は例外で 500）なら、Python に任せる
        };
    }
    Reply { status: 404, headers: vec![("Content-Type".into(), "text/html; charset=utf-8".into())], body: Vec::new() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(files: &[(&str, &str)]) -> (crate::Core, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("dr-fav-{}-{}", std::process::id(), files.len()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("static")).unwrap();
        for (p, body) in files {
            std::fs::write(dir.join(p), body).unwrap();
        }
        (Core::with_program(&dir), dir)
    }

    fn ask() -> Ask<'static> {
        Ask { method: "GET", path: "/favicon.ico", query: "", headers: vec![], body: b"" }
    }

    #[test]
    fn ico_comes_first_then_svg_then_the_root_file_then_404() {
        let (core, dir) = tree(&[("static/favicon.ico", "ICO"), ("static/favicon.svg", "SVG"), ("favicon.ico", "ROOT")]);
        let r = get_favicon(&core, &ask(), &[]);
        assert_eq!((r.status, r.body.as_slice()), (200, b"ICO".as_slice()));
        assert!(r.headers.iter().any(|(k, v)| k == "Content-Type" && v == "image/x-icon"));
        assert!(r.headers.iter().any(|(k, v)| k == "Cache-Control" && v == "public, max-age=86400"));
        std::fs::remove_file(dir.join("static/favicon.ico")).unwrap();
        let r = get_favicon(&core, &ask(), &[]);
        assert_eq!((r.status, r.body.as_slice()), (200, b"SVG".as_slice()));
        assert!(r.headers.iter().any(|(k, v)| k == "Content-Type" && v == "image/svg+xml"));
        std::fs::remove_file(dir.join("static/favicon.svg")).unwrap();
        assert_eq!(get_favicon(&core, &ask(), &[]).body, b"ROOT");
        std::fs::remove_file(dir.join("favicon.ico")).unwrap();
        let r = get_favicon(&core, &ask(), &[]);
        assert_eq!((r.status, r.body.len()), (404, 0));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
