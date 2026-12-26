//! 役割と、問い合わせごとに要る役割の表。
//!
//! **表に無い問い合わせは、だれにも通さない**（中身にルートを足したのに表へ書き忘れたとき、開いてしまうのではなく閉じる側へ倒す）。
//! 書き忘れ・消し忘れは試験（`every_route_has_one_rule`）が止める。

use datarelay_core::routes::match_path;
use datarelay_core::writer::SKIP_TOP;
use datarelay_core::ROUTES;
use serde_json::Value;

/// 役割。後の物ほど多くのことができる（前の物ができることは、すべてできる）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Role {
    View,
    Run,
    Edit,
    Manage,
}

/// 役割と、その番号・名前・できること（前の役割に加わる分）。
pub const ROLES: [(Role, &str, &str, &str); 4] = [
    (Role::View, "view", "見る人", "一覧と結果を見る・ファイルを受け取る"),
    (Role::Run, "run", "実行する人", "登録済みの対象を実行する・止める"),
    (Role::Edit, "edit", "編集する人", "対象や予定を作る・直す・消す"),
    (Role::Manage, "manage", "管理する人", "利用者・接続情報・共通設定を扱う"),
];

impl Role {
    pub fn parse(s: &str) -> Option<Role> {
        ROLES.iter().find(|r| r.1 == s).map(|r| r.0)
    }
    pub fn id(self) -> &'static str {
        ROLES[self as usize].1
    }
    pub fn label(self) -> &'static str {
        ROLES[self as usize].2
    }
}

/// 1 つの問い合わせの決まり。act は、何かを変える操作の言い方（操作の記録に残す）。空なら、読むだけ・調べるだけ。
pub struct Rule {
    pub role: Role,
    pub act: &'static str,
}

const VIEW: Role = Role::View;
const RUN: Role = Role::Run;
const EDIT: Role = Role::Edit;
const MANAGE: Role = Role::Manage;

type Row = (&'static str, &'static str, Role, &'static str);
#[rustfmt::skip]
const RULES: &[Row] = &[
    // ---- 見る: 一覧・結果・予定・状態
    ("GET", "/favicon.ico", VIEW, ""),
    ("GET", "/api/version", VIEW, ""),
    ("GET", "/api/docs", VIEW, ""),
    ("GET", "/api/docs/<doc_id>", VIEW, ""),
    ("GET", "/api/config", VIEW, ""),
    ("GET", "/api/status", VIEW, ""),
    ("GET", "/api/alerts", VIEW, ""),
    ("GET", "/api/log", VIEW, ""),
    ("GET", "/api/residency", VIEW, ""),
    ("GET", "/api/background-tasks", VIEW, ""),
    ("GET", "/api/execution-queue", VIEW, ""),
    ("GET", "/api/schedule-preview", VIEW, ""),
    ("GET", "/api/calendar", VIEW, ""),
    ("GET", "/api/job-trend/<job_id>", VIEW, ""),
    ("GET", "/api/data-map", VIEW, ""),
    ("GET", "/api/freshness", VIEW, ""),
    ("GET", "/api/machine-paths", VIEW, ""),
    ("GET", "/api/output-capabilities", VIEW, ""),
    ("GET", "/api/text-layouts", VIEW, ""),
    ("GET", "/api/join-recipes", VIEW, ""),
    ("GET", "/api/join-candidates", VIEW, ""),
    ("GET", "/api/m-queries", VIEW, ""),
    ("GET", "/api/post/meta", VIEW, ""),
    ("GET", "/api/data-viewer/jobs", VIEW, ""),
    ("GET", "/api/data-viewer/<job_id>", VIEW, ""),
    ("POST", "/api/data-viewer/export-pivot", VIEW, ""),
    ("GET", "/api/navigator-api-status", VIEW, ""),
    ("GET", "/api/navigator-api/requirement", VIEW, ""),
    ("GET", "/api/column-split-trial/status", VIEW, ""),
    ("GET", "/api/split-trial/options", VIEW, ""),
    ("GET", "/api/split-trial-batch/status", VIEW, ""),
    ("GET", "/api/inspect-task/<kind>", VIEW, ""),
    ("POST", "/api/path-convert", VIEW, ""),
    ("POST", "/api/period-preview", VIEW, ""),
    // ---- 実行する: 登録済みの対象を流す・止める・知らせを片づける
    ("POST", "/api/run", RUN, "実行"),
    ("POST", "/api/run/<job_id>", RUN, "実行"),
    ("POST", "/api/run/cancel", RUN, "実行を止める"),
    ("DELETE", "/api/execution-queue/<queue_id>", RUN, "待っている実行を取り消す"),
    ("POST", "/api/execution-queue/<queue_id>/move", RUN, "待っている実行の順を変える"),
    ("POST", "/api/retries/cancel", RUN, "取り直しを取り消す"),
    ("POST", "/api/alerts/ack", RUN, "知らせを確認済みにする"),
    ("POST", "/api/validate", RUN, ""),
    // ---- 編集する: 対象・予定・マスタを作る・直す・消す。その途中で、サーバーの中のファイルを読んで試す
    ("PUT", "/api/config", EDIT, "設定を保存"),
    ("POST", "/api/settings/columns", EDIT, "一覧の列を変える"),
    ("POST", "/api/schedule/quick-add", EDIT, "予定を足す"),
    ("POST", "/api/schedule-pause", EDIT, "自動実行を止める・再開する"),
    ("POST", "/api/run-history/delete", EDIT, "実行の記録を消す"),
    ("POST", "/api/text-layouts", EDIT, "読取マスタを保存"),
    ("POST", "/api/text-layouts/import", EDIT, "読取マスタを取り込む"),
    ("GET", "/api/text-layouts/export", EDIT, ""),
    ("DELETE", "/api/text-layouts/<layout_id>", EDIT, "読取マスタを消す"),
    ("POST", "/api/join-recipes", EDIT, "ファイル結合を保存"),
    ("POST", "/api/join-recipes/import", EDIT, "ファイル結合を取り込む"),
    ("GET", "/api/join-recipes/export", EDIT, ""),
    ("DELETE", "/api/join-recipes/<recipe_id>", EDIT, "ファイル結合を消す"),
    ("POST", "/api/m-queries", EDIT, "クエリを保存"),
    ("POST", "/api/m-queries/import", EDIT, "クエリを取り込む"),
    ("GET", "/api/m-queries/export", EDIT, ""),
    ("DELETE", "/api/m-queries/<query_id>", EDIT, "クエリを消す"),
    ("GET", "/api/bundle/info", EDIT, ""),
    ("GET", "/api/bundle/export", EDIT, ""),
    ("POST", "/api/bundle/import", EDIT, "登録内容を取り込む"),
    ("POST", "/api/apply-path-suggestion", EDIT, "見つからないファイルの場所を直す"),
    ("POST", "/api/run-split-state", EDIT, "分けて取り出す決まりを変える"),
    ("POST", "/api/split-trial-batch", EDIT, "分け方を試す"),
    ("POST", "/api/split-trial-batch/stop", EDIT, "分け方を試すのを止める"),
    ("POST", "/api/rne-master/clear-blocks", EDIT, "RNE の調べた結果を消す"),
    ("POST", "/api/join-cache/clear", EDIT, "結合の控えを消す"),
    ("POST", "/api/inspect-task/all", EDIT, "RNE を調べる"),
    ("POST", "/api/inspect-task/<kind>", EDIT, "RNE を調べる"),
    ("POST", "/api/rne-master", EDIT, ""),
    ("POST", "/api/rne-shape", EDIT, ""),
    ("POST", "/api/column-plan", EDIT, ""),
    ("POST", "/api/row-split-plan", EDIT, ""),
    ("POST", "/api/period-control-points", EDIT, ""),
    ("POST", "/api/period-targets", EDIT, ""),
    ("POST", "/api/variants/preview", EDIT, ""),
    ("POST", "/api/variants/count", EDIT, ""),
    ("POST", "/api/preview-filename", EDIT, ""),
    ("POST", "/api/path-check", EDIT, ""),
    ("POST", "/api/folder-peek", EDIT, ""),
    ("POST", "/api/text-preview", EDIT, ""),
    ("POST", "/api/text-sniff", EDIT, ""),
    ("POST", "/api/join-order", EDIT, ""),
    ("POST", "/api/join-source", EDIT, ""),
    ("POST", "/api/join-keys", EDIT, ""),
    ("POST", "/api/join-preview", EDIT, ""),
    ("POST", "/api/post/preview", EDIT, ""),
    ("POST", "/api/post/to-query", EDIT, "後処理をクエリにする"),
    ("POST", "/api/m-query/repeat", EDIT, ""),
    ("POST", "/api/m-query/folder", EDIT, ""),
    ("POST", "/api/m-query/samples", EDIT, ""),
    ("POST", "/api/m-query/preview", EDIT, ""),
    ("POST", "/api/m-query/add-step", EDIT, ""),
    ("POST", "/api/m-query/build", EDIT, ""),
    // ---- 管理する: 接続情報・置き場・DLL・配布・記録の消去
    ("GET", "/api/login", MANAGE, ""),
    ("POST", "/api/login", MANAGE, "接続情報を保存"),
    ("POST", "/api/login/import", MANAGE, "接続情報を取り込む"),
    ("POST", "/api/login/delete", MANAGE, "接続情報を消す"),
    ("POST", "/api/login/decline", MANAGE, "接続情報を使わない"),
    ("POST", "/api/navigator-api/search-roots", MANAGE, "Navigator API を探す場所を変える"),
    ("POST", "/api/navigator-api/scan", MANAGE, ""),
    ("POST", "/api/navigator-api/select", MANAGE, "Navigator API を選ぶ"),
    ("POST", "/api/log/clear", MANAGE, "ログを消す"),
    ("POST", "/api/log/rotate", MANAGE, "ログを切り替える"),
    ("POST", "/api/log/delete-lines", MANAGE, "ログを消す"),
    ("POST", "/api/log/delete-old", MANAGE, "ログを消す"),
];

/// この問い合わせの決まり。中身のルートに無い・表に無いなら None（通さない）。
/// 中身と同じく、最初に当たったルートで決める。
pub fn rule(method: &str, path: &str) -> Option<Rule> {
    let method = if method == "HEAD" { "GET" } else { method };
    let (_, pattern, _) = ROUTES.iter().find(|(m, p, _)| *m == method && match_path(p, path).is_some())?;
    RULES.iter().find(|(m, p, _, _)| *m == method && p == pattern).map(|(_, _, role, act)| Rule { role: *role, act })
}

/// 編集する人の問い合わせを、中身を見て止める理由。
#[derive(Debug, PartialEq)]
pub enum Stop {
    /// 管理する人だけの所（その名前）を変えようとしている
    Common(String),
    /// 設定が先へ進んでいる（いまの版）。変えたのか、古いだけなのかを見分けられないので、中身へは渡さずに断る
    Moved(i64),
}

/// 編集する人が送った本文に、管理する人だけの所が入っているか。
/// 1 つの問い合わせで両方を変えられる物（設定の丸ごとの保存・場所の修正）だけを見る。
/// now は、いまの設定（GET /api/config の答え）。
pub fn beyond_edit(method: &str, path: &str, body: &[u8], now: impl FnOnce() -> Value) -> Option<Stop> {
    let sent = || serde_json::from_slice::<Value>(body).unwrap_or(Value::Null);
    match (method, path) {
        ("PUT", "/api/config") => {
            let (now, sent) = (now(), sent());
            moved(&now, &sent).or_else(|| changed_setting(&now, &sent).map(Stop::Common))
        }
        ("POST", "/api/apply-path-suggestion") => {
            let item = sent()["item"].as_str().unwrap_or("").to_string();
            (item != "rne").then_some(Stop::Common(item))
        }
        _ => None,
    }
}

/// サーバーの PC の画面からだけ変えられる共通設定（Navigator API の DLL の場所と、探す範囲）。
/// 読み込んだ DLL は、サーバーと同じ権限で動く。通信を暗号化しないあいだ、ログインの印を盗み見られても、ここへは届かないようにする。
const HERE_KEYS: [&str; 3] = ["navigator_api_dll", "navigator_api_search_roots", "navigator_api_search_depth"];

/// ほかの PC から送られた設定の保存が、サーバーの PC でしか変えられない所を変えようとしているか。
pub fn beyond_far(body: &[u8], now: impl FnOnce() -> Value) -> Option<Stop> {
    let (now, sent) = (now(), serde_json::from_slice::<Value>(body).unwrap_or(Value::Null));
    moved(&now, &sent).or_else(|| HERE_KEYS.into_iter().find(|k| !same_value(&now[*k], &sent[*k])).map(|k| Stop::Common(k.into())))
}

/// 送られた設定が、いまの版から作った物でなければ、いまの版。
fn moved(now: &Value, sent: &Value) -> Option<Stop> {
    let rev = now["settings_revision"].as_i64()?;
    (sent.is_object() && sent["settings_revision"].as_i64() != Some(rev)).then_some(Stop::Moved(rev))
}

/// 共通設定（置き場・DLL・控えの決まりなど）のうち、いまと違う最初の物。
/// 保存は丸ごとの入れ替えなので、送られていない物（消える）と、いま無い物（増える）も「違う」に数える。
fn changed_setting(now: &Value, sent: &Value) -> Option<String> {
    let (Some(now), Some(sent)) = (now.as_object(), sent.as_object()) else { return Some("設定の全体".into()) };
    let common = |k: &&String| !SKIP_TOP.contains(&k.as_str());
    let gone_or_changed = now.iter().filter(|(k, v)| common(k) && !sent.get(*k).is_some_and(|x| same_value(x, v)));
    let added = sent.keys().filter(|k| common(k) && !now.contains_key(*k));
    gone_or_changed.map(|(k, _)| k).chain(added).next().cloned()
}

/// 同じ値か。画面の JS を通ると 2.0 が 2 になるので、数は大きさで比べる。
fn same_value(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x == y || x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same_value(p, q)),
        (Value::Object(x), Value::Object(y)) => x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same_value(v, w))),
        _ => a == b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn every_route_has_one_rule() {
        let missing: Vec<_> =
            ROUTES.iter().filter(|(m, p, _)| RULES.iter().filter(|r| (r.0, r.1) == (*m, *p)).count() != 1).map(|r| (r.0, r.1)).collect();
        assert!(missing.is_empty(), "要る役割が決まっていない（または 2 つある）: {missing:?}");
        let stale: Vec<_> = RULES.iter().filter(|r| !ROUTES.iter().any(|(m, p, _)| (*m, *p) == (r.0, r.1))).map(|r| (r.0, r.1)).collect();
        assert!(stale.is_empty(), "もう無いルート: {stale:?}");
    }

    #[test]
    fn roles_are_ordered_and_named() {
        assert!(Role::View < Role::Run && Role::Run < Role::Edit && Role::Edit < Role::Manage);
        for (r, id, label, _) in ROLES {
            assert_eq!((Role::parse(id), r.id(), r.label()), (Some(r), id, label));
        }
        assert_eq!(Role::parse("root"), None);
    }

    #[test]
    fn what_each_role_may_do() {
        let need = |m, p| rule(m, p).map(|r| r.role);
        assert_eq!(need("GET", "/api/data-viewer/jobs"), Some(VIEW));
        assert_eq!(need("HEAD", "/api/config"), Some(VIEW));
        assert_eq!(need("POST", "/api/run/cancel"), Some(RUN), "/api/run/<job_id> より先に当たる");
        assert_eq!(
            (need("POST", "/api/run"), need("PUT", "/api/config"), need("POST", "/api/login")),
            (Some(RUN), Some(EDIT), Some(MANAGE))
        );
        assert_eq!((need("GET", "/api/nothing"), need("PATCH", "/api/config")), (None, None), "表に無ければ、だれにも通さない");
        // 見る人が触れる物に、何かを変える操作が混ざっていない
        assert!(RULES.iter().all(|(_, p, role, act)| *role != VIEW || act.is_empty() || panic!("{p}")));
    }

    #[test]
    fn the_dll_is_chosen_only_at_the_server() {
        let now = json!({"navigator_api_dll": "C:\\a.dll", "navigator_api_search_roots": ["C:\\N"], "navigator_api_search_depth": 3,
                         "settings": {"x": 1}, "settings_revision": 3});
        let ask = |k: &str, v: Value| {
            let mut sent = now.clone();
            sent[k] = v;
            beyond_far(sent.to_string().as_bytes(), || now.clone())
        };
        assert_eq!(ask("settings", json!({"x": 2})), None, "ほかの共通設定は、離れた所からも変えられる");
        assert_eq!(ask("navigator_api_search_depth", json!(3.0)), None);
        for (k, v) in
            [("navigator_api_dll", json!("D:\\b.dll")), ("navigator_api_dll", json!(null)), ("navigator_api_search_roots", json!([]))]
        {
            assert_eq!(ask(k, v), Some(Stop::Common(k.into())));
        }
        assert_eq!(ask("settings_revision", json!(2)), Some(Stop::Moved(3)), "古い画面からの保存は、変えたのではなく古いだけ");
        assert!(beyond_far(b"{", || now.clone()).is_some(), "読めない本文は通さない");
    }

    #[test]
    fn editors_cannot_touch_the_common_settings() {
        let now = json!({"navigator_api_dll": "C:\\a.dll", "settings": {"x": 2.0, "y": [1, 5.0]}, "jobs": [], "settings_revision": 3, "setting_defaults": {"x": 1}});
        let name = |s: Option<Stop>| match s {
            Some(Stop::Common(x)) => Some(x),
            None => None,
            moved => panic!("{moved:?}"),
        };
        let ask = |v: Value| name(beyond_edit("PUT", "/api/config", v.to_string().as_bytes(), || now.clone()));
        let ok =
            json!({"navigator_api_dll": "C:\\a.dll", "settings": {"x": 2, "y": [1, 5]}, "jobs": [{"id": "a"}], "settings_revision": 3});
        assert_eq!(ask(ok.clone()), None, "対象だけを変えた（2.0 は 2 で返ってくる）");
        let with = |k: &str, v: Value| {
            let mut x = ok.clone();
            x[k] = v;
            x
        };
        assert_eq!(ask(with("navigator_api_dll", json!("D:\\evil.dll"))).as_deref(), Some("navigator_api_dll"));
        assert_eq!(ask(with("settings", json!({"x": 3, "y": [1, 5]}))).as_deref(), Some("settings"));
        assert_eq!(ask(with("update_dir", json!("D:\\"))).as_deref(), Some("update_dir"), "いま無い物を足すのも");
        let mut less = ok.clone();
        less.as_object_mut().unwrap().remove("settings");
        assert_eq!(ask(less).as_deref(), Some("settings"), "送らなければ消えるので、それも");
        assert!(ask(json!([])).is_some() && beyond_edit("PUT", "/api/config", b"{", || now.clone()).is_some(), "読めない本文は通さない");
        for rev in [json!(2), json!(4), json!(null), json!("3")] {
            let old = with("settings_revision", rev);
            assert_eq!(beyond_edit("PUT", "/api/config", old.to_string().as_bytes(), || now.clone()), Some(Stop::Moved(3)), "{old}");
        }
        let fix = |item: &str| {
            name(beyond_edit("POST", "/api/apply-path-suggestion", json!({"item": item}).to_string().as_bytes(), || now.clone()))
        };
        assert_eq!((fix("rne"), fix("symnavim_conf").as_deref()), (None, Some("symnavim_conf")));
    }
}
