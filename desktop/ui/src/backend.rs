//! 画面から中身を呼ぶ口。`/api/…` と同じ問い合わせ・同じ JSON を、HTTP ではなく関数で呼ぶ（窓の Rust が持つ中身＝datarelay-core を直接）。
//!
//! 画面のコードは、本物の窓でも撮影の道具でも同じ `Backend` を通る。呼ぶのは裏の糸で、画面の糸を止めない（呼ぶ側の決まり）。

use datarelay_core::http::Ask;
use datarelay_core::routes::Core;
use serde_json::Value;

pub struct Backend {
    core: Core,
}

impl Default for Backend {
    fn default() -> Self {
        Self::new()
    }
}

impl Backend {
    /// アプリのフォルダーを持たない中身（版・更新履歴のように、フォルダーが要らない問い合わせだけが答えられる）。
    pub fn new() -> Self {
        Backend { core: Core::new() }
    }

    pub fn get(&self, path: &str) -> Result<Value, String> {
        self.call("GET", path, b"")
    }

    pub fn post(&self, path: &str, body: &Value) -> Result<Value, String> {
        let body = serde_json::to_vec(body).map_err(|e| e.to_string())?;
        self.call("POST", path, &body)
    }

    fn call(&self, method: &str, path: &str, body: &[u8]) -> Result<Value, String> {
        let ask = Ask { method, path, query: "", headers: vec![], body };
        let reply = self.core.handle(&ask).ok_or_else(|| format!("中身が答えません: {method} {path}"))?;
        serde_json::from_slice(&reply.body).map_err(|e| format!("答えを読めません: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_is_answered_without_http() {
        let v = Backend::new().get("/api/version").expect("版は答えられる");
        assert!(v["version"].as_str().is_some_and(|s| !s.is_empty()));
        assert!(v["changelog"].as_array().is_some_and(|a| !a.is_empty()));
    }

    #[test]
    fn unknown_route_is_an_error_not_a_panic() {
        assert!(Backend::new().get("/api/no-such-route").is_err());
    }
}
