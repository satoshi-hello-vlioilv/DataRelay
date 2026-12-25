//! 窓を持つ exe（デスクトップ版・サーバー版）が、同じに使う決まり。窓の部品（Tauri）には依らない。

use serde_json::Value;
use std::collections::HashSet;

/// 窓の外（既定のブラウザー・メール）へ渡してよい所。file: は渡さない（ShellExecute に渡ると、共有に置かれた
/// .exe・.bat・.lnk を開く＝実行することになる。画面の JS が乗っ取られたときの入口になる）。フォルダーを開くのは /api/open-path の道だけ。
pub fn may_open_outside(scheme: &str) -> bool {
    matches!(scheme, "http" | "https" | "mailto")
}

/// まだ OS へ出していない知らせ（/api/alerts の alerts のうち、info 以外）。題と本文の組を返す。
/// seen は「いま中身が持っている知らせ」で置き換える（読んで消えた知らせを覚え続けない）。
pub fn fresh_alerts(seen: &mut HashSet<String>, v: &Value) -> Vec<(String, String)> {
    let items = v["alerts"].as_array().cloned().unwrap_or_default();
    let mut out = Vec::new();
    let mut now = HashSet::new();
    for a in &items {
        let Some(id) = a["id"].as_str() else { continue };
        now.insert(id.to_string());
        if seen.contains(id) || a["kind"].as_str() == Some("info") {
            continue;
        }
        let title = a["title"].as_str().unwrap_or("DataRelay").to_string();
        let detail: String = a["detail"].as_str().filter(|d| !d.is_empty()).unwrap_or(&title).chars().take(200).collect();
        out.push((title, detail));
    }
    *seen = now;
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn alerts_are_notified_once_and_info_is_not() {
        let mut seen = HashSet::new();
        let v = json!({"alerts": [
            {"id": "a", "kind": "error", "title": "抽出に失敗", "detail": "対象 X"},
            {"id": "b", "kind": "info", "title": "完了", "detail": ""},
            {"id": "c", "kind": "warn", "title": "取り直し待ち", "detail": ""}
        ]});
        assert_eq!(
            fresh_alerts(&mut seen, &v),
            vec![("抽出に失敗".into(), "対象 X".into()), ("取り直し待ち".into(), "取り直し待ち".into())]
        );
        assert!(fresh_alerts(&mut seen, &v).is_empty(), "同じ知らせは2回出さない");
        let v2 = json!({"alerts": [{"id": "c", "kind": "warn", "title": "取り直し待ち"}, {"id": "d", "kind": "error", "title": "公開に失敗", "detail": "共有が使用中"}]});
        assert_eq!(fresh_alerts(&mut seen, &v2), vec![("公開に失敗".into(), "共有が使用中".into())]);
        assert!(!seen.contains("a"), "読んで消えた知らせは覚え続けない");
    }
}
