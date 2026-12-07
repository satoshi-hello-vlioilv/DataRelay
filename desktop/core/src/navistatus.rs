//! Navigator API の診断の結果を、画面に出す形へ解釈する部分。lib/navi_diag.py の dll_diagnostic_issues・api_readiness に当たる。
//!
//! どちらも辞書（JSON）を受けて辞書（JSON）を返すだけの純粋な関数で、ファイルや DLL には触れない。
//! 「APIが使えるか、使えないなら何が足りないか」は、画面の 4 か所が別々の言い方で出すと食い違うので、判定はここだけが行う。

use crate::pyish;
use serde_json::{json, Map, Value};

fn get<'a>(v: &'a Value, k: &str) -> Option<&'a Value> {
    v.get(k)
}

fn truthy(v: Option<&Value>) -> bool {
    v.is_some_and(pyish::truthy)
}

/// `str(v)`（None は "None"）。
fn text(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) => "None".into(),
        Some(v) => pyish::py_str(v),
    }
}

fn list(v: Option<&Value>) -> &[Value] {
    v.and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
}

fn strings(v: Option<&Value>) -> Vec<String> {
    list(v).iter().map(|x| text(Some(x))).collect()
}

fn int(v: Option<&Value>) -> i64 {
    match v {
        Some(Value::Number(n)) => n.as_i64().unwrap_or(0),
        Some(Value::Bool(b)) => i64::from(*b),
        Some(Value::String(s)) => pyish::int_text(s).ok().flatten().unwrap_or(0),
        _ => 0,
    }
}

/// `a or b`（Python の真偽で選ぶ）。
fn or<'a>(a: Option<&'a Value>, b: Option<&'a Value>) -> Option<&'a Value> {
    if truthy(a) {
        a
    } else {
        b
    }
}

fn issue(level: &str, title: String, detail: String, action: String) -> Value {
    json!({"level": level, "title": title, "detail": detail, "action": action})
}

/// DLL を探した試みの一覧から、利用者に見せる問題の一覧を作る（dll_diagnostic_issues）。
/// requirement は、呼び出し側が「必要な条件」を求めて渡す（Python は渡されなければ自分で求める）。bit_default は、どちらも無いときの既定（このプロセスの幅）。
pub fn dll_diagnostic_issues(
    attempts: &[Value],
    python_bits: Option<&Value>,
    exports: Option<&Value>,
    bound: Option<&Value>,
    requirement: &Value,
    bit_default: i64,
) -> Vec<Value> {
    let req = requirement;
    let existing: Vec<&Value> = attempts.iter().filter(|x| truthy(get(x, "exists"))).collect();
    let bits_v = or(python_bits, or(get(req, "required_bits"), None));
    let bits = if truthy(bits_v) { int(bits_v) } else { bit_default };
    let want = strings(get(req, "preferred_folders")).join(", ");
    let roots = strings(get(req, "search_roots")).join(" / ");
    let mut issues = Vec::new();
    // 「何が必要か」を最初に置く。読み込めた場合でも、別の PC へ移すときに要る情報はこれ
    let reason = get(req, "reason")
        .filter(|r| pyish::truthy(r))
        .map(pyish::py_str)
        .unwrap_or_else(|| format!("このアプリを動かしているPythonが{bits}bitのため、DLLも{bits}bit版でなければ読み込めません。"));
    let action = format!(
        "{}{}",
        if want.is_empty() {
            String::new()
        } else {
            format!("標準の配布フォルダーなら {want} の中にあるものが該当します。")
        },
        if roots.is_empty() { String::new() } else { format!(" 探した範囲: {roots}") }
    );
    issues.push(issue("ok", format!("このPCで必要なDLL: {bits}bit版 SymNaviA.dll"), reason, action));
    if existing.is_empty() {
        issues.push(issue(
            "error",
            "DLLが見つかりません".into(),
            format!("検索範囲（{}）と手動指定のどちらにも SymNaviA.dll がありません。", if roots.is_empty() { "既定" } else { &roots }),
            "「検索するフォルダー」に置き場所を追加して再検索するか、「手動で指定」でDLLを直接選んでください。".into(),
        ));
    }
    let mismatches: Vec<&&Value> = existing.iter().filter(|x| truthy(get(x, "dll_bits")) && int(get(x, "dll_bits")) != bits).collect();
    let loaded: Vec<&Value> = attempts.iter().filter(|x| get(x, "result").and_then(Value::as_str) == Some("loaded")).collect();
    if !mismatches.is_empty() && loaded.is_empty() {
        let mut seen: Vec<String> = mismatches.iter().map(|x| format!("{}bit", text(get(x, "dll_bits")))).collect();
        seen.sort();
        seen.dedup();
        issues.push(issue(
            "error",
            "見つかったDLLのbit数が合いません".into(),
            format!("必要なのは{bits}bit版ですが、検出できたのは{}のDLLだけです。", seen.join(", ")),
            if want.is_empty() {
                format!("{bits}bit版のDLLを配置してください。")
            } else {
                format!("{want} のような{bits}bit版フォルダーを配置するか、そのフォルダーを検索範囲へ追加してください。")
            },
        ));
    } else if !mismatches.is_empty() {
        issues.push(issue(
            "ok",
            "bit数が合わない候補は自動で除外しました".into(),
            format!("{}件を対象外にしています。", mismatches.len()),
            format!("{bits}bit版だけを使用します。除外は正常な動作です。"),
        ));
    }
    let errors: Vec<&Value> =
        attempts.iter().filter(|x| get(x, "result").and_then(Value::as_str) == Some("load_error") || truthy(get(x, "error"))).collect();
    if let Some(first) = errors.first() {
        let missing = strings(get(req, "runtime_missing"));
        let detail = get(first, "error")
            .filter(|e| pyish::truthy(e))
            .map(pyish::py_str)
            .unwrap_or_else(|| "WindowsがDLLをロードできませんでした。".into());
        let action = if !missing.is_empty() {
            format!("Visual C++ 再頒布可能パッケージ（{bits}bit）が不足しています: {}", missing.join(", "))
        } else {
            "同一フォルダーの依存DLL、Visual C++ランタイム、アクセス権を確認してください。".into()
        };
        issues.push(issue("error", "DLLは存在しますが読み込めません".into(), detail, action));
    }
    if truthy(get(req, "runtime_missing")) {
        issues.push(issue(
            "error",
            format!("Visual C++ ランタイム（{bits}bit）が不足しています"),
            format!("見つからないDLL: {}", strings(get(req, "runtime_missing")).join(", ")),
            format!("Microsoft Visual C++ 再頒布可能パッケージの{bits}bit版を導入してください。"),
        ));
    } else if truthy(get(req, "runtime")) {
        issues.push(issue(
            "ok",
            format!("Visual C++ ランタイム（{bits}bit）は揃っています"),
            format!("確認済み: {}", strings(get(req, "runtime")).join(", ")),
            "このPCでは追加導入は不要です。".into(),
        ));
    }
    if let Some(first) = loaded.first() {
        issues.push(issue(
            "ok",
            "DLLを正常に読み込みました".into(),
            text_or_empty(get(first, "path")),
            "Navigator APIを利用できます。".into(),
        ));
    }
    // このDLLで何ができるかは、アプリが使っている関数だけでは分からない。公開されている関数も提示する
    let ex = strings(exports);
    if truthy(exports) && !ex.is_empty() {
        let used: std::collections::HashSet<String> = strings(bound).into_iter().collect();
        let unused: Vec<&String> = ex.iter().filter(|x| !used.contains(*x)).collect();
        issues.push(issue(
            "ok",
            format!("DLLが公開しているNavigator API関数 {}件", ex.len()),
            format!("このアプリが使用中 {}件 / 未使用 {}件", list(bound).len(), unused.len()),
            if unused.is_empty() {
                "すべて使用しています。".into()
            } else {
                format!("未使用: {}", unused.iter().map(|x| x.as_str()).collect::<Vec<_>>().join(", "))
            },
        ));
    }
    issues
}

/// `str(v or '')`。
fn text_or_empty(v: Option<&Value>) -> String {
    match v {
        Some(v) if pyish::truthy(v) => pyish::py_str(v),
        _ => String::new(),
    }
}

/// API が使えるか、使えないなら何が足りないかを、ここだけで決める（api_readiness）。
pub fn api_readiness(info: &Value) -> Value {
    let empty = json!({});
    let req = or(get(info, "requirement"), Some(&empty)).unwrap_or(&empty);
    let attempts = list(get(info, "attempts"));
    let pybits = {
        let v = or(get(info, "python_bits"), get(req, "python_bits"));
        if truthy(v) {
            int(v)
        } else {
            0
        }
    };
    let used = text_or_empty(get(info, "dll"));
    let loaded = truthy(get(info, "ok"));
    let found: Vec<&Value> = attempts.iter().filter(|a| truthy(get(a, "exists"))).collect();
    let fit: Vec<&&Value> = found.iter().filter(|a| truthy(get(a, "dll_bits")) && int(get(a, "dll_bits")) == pybits).collect();
    let exports: Vec<&Value> = list(get(info, "exports")).iter().filter(|x| text(Some(x)).to_lowercase().starts_with("navi")).collect();
    let miss_rt = strings(get(req, "runtime_missing"));
    let roots_v = or(get(info, "search_roots"), get(req, "search_roots"));
    let roots = strings(roots_v);
    let mut items: Vec<Value> = Vec::new();
    let file_name = get(req, "file_name").map(|v| text(Some(v))).unwrap_or_else(|| "SymNaviA.dll".into());
    let have_dll = if !used.is_empty() { used.clone() } else { found.first().map(|f| text_or_empty(get(f, "path"))).unwrap_or_default() };
    let dll_ok = loaded && !used.is_empty();
    items.push(json!({
        "key": "dll", "label": "SymNaviA.dll 本体", "need": format!("{file_name} が、探す範囲のどこかにあること"), "have": have_dll,
        "state": if dll_ok { "ok" } else if !found.is_empty() { "warn" } else { "ng" },
        "fix": if dll_ok { "" } else if !found.is_empty() { "見つかってはいますが読み込めていません。下のbit数と依存ランタイムを確認してください" } else { "「DLLを探すフォルダー」に置き場所を足すか、「手動で指定」でファイルを直接選んでください" },
    }));
    let dbits_v = {
        let a = get(info, "dll_bits");
        if truthy(a) {
            int(a)
        } else if let Some(f) = fit.first() {
            int(get(f, "dll_bits"))
        } else if let Some(f) = found.first() {
            int(get(f, "dll_bits"))
        } else {
            0
        }
    };
    let bits_ok = dbits_v != 0 && dbits_v == pybits;
    items.push(json!({
        "key": "bits", "label": "bit数の一致", "need": format!("このアプリのPythonは {pybits}bit。DLLも {pybits}bit 版であること"),
        "have": if dbits_v != 0 { format!("{dbits_v}bit") } else { String::new() },
        "state": if bits_ok { "ok" } else if !found.is_empty() { "ng" } else { "unknown" },
        "fix": if bits_ok { String::new() } else if dbits_v != 0 {
            format!("見つかったDLLは {dbits_v}bit です。{pybits}bit 版（フォルダー名の末尾が{}）を指してください", if pybits == 64 { "x64" } else { "x64でないもの" })
        } else { "DLLが見つかっていないため確認できません".into() },
    }));
    items.push(json!({
        "key": "runtime", "label": "依存ランタイム（Visual C++）", "need": "DLLが要求するVisual C++ 再頒布可能パッケージがこのPCに入っていること",
        "have": if miss_rt.is_empty() { "不足なし".to_string() } else { format!("不足: {}", miss_rt.join("、")) },
        "state": if miss_rt.is_empty() { "ok" } else { "ng" },
        "fix": if miss_rt.is_empty() { "" } else { "Microsoft Visual C++ 再頒布可能パッケージを入れてください" },
    }));
    items.push(json!({
        "key": "exports", "label": "必要な関数", "need": "NaviOpenCatalog などの関数がDLLに含まれていること",
        "have": if exports.is_empty() { String::new() } else { format!("{}個を確認", exports.len()) },
        "state": if !exports.is_empty() { "ok" } else if !found.is_empty() { "ng" } else { "unknown" },
        "fix": if !exports.is_empty() { "" } else if !found.is_empty() { "このファイルはNavigator APIのDLLではない可能性があります" } else { "DLLが見つかっていないため確認できません" },
    }));
    items.push(json!({
        "key": "roots", "label": "探す範囲", "need": "DLLの置き場所が、探す範囲に入っていること",
        "have": if roots.is_empty() { String::new() } else { format!("{}か所を探して {}件を検出", roots.len(), found.len()) },
        "state": if !found.is_empty() { "ok" } else { "ng" },
        "fix": if !found.is_empty() { "" } else { "「DLLを探すフォルダー」へ、NAVIAPの置き場所を足してください" },
    }));
    let of = |s: &str| -> Vec<&Value> { items.iter().filter(|x| x["state"] == s).collect() };
    let (ng, warn) = (of("ng"), of("warn"));
    let blocking = ng.first().or(warn.first()).map(|x| (*x).clone()).unwrap_or(Value::Null);
    let first_fix = ng.first().or(warn.first()).map(|x| x["fix"].as_str().unwrap_or("").to_string());
    let used_bits = {
        let v = get(info, "dll_bits");
        if truthy(v) {
            v.cloned().unwrap_or(json!(0))
        } else {
            json!(0)
        }
    };
    let shown_bits = if truthy(get(info, "dll_bits")) { text(get(info, "dll_bits")) } else { pybits.to_string() };
    let ready = of("ok").len();
    let mut out = Map::new();
    out.insert("ok".into(), json!(loaded));
    out.insert("ready".into(), json!(ready));
    out.insert("total".into(), json!(items.len()));
    out.insert("blocking".into(), blocking);
    out.insert("used".into(), json!(used));
    out.insert("used_bits".into(), used_bits);
    out.insert("python_bits".into(), json!(pybits));
    out.insert("candidates".into(), json!(found.len()));
    out.insert("fit".into(), json!(fit.len()));
    out.insert("headline".into(), json!(if loaded { "Navigator APIを使えます" } else { "Navigator APIを使えません" }));
    out.insert(
        "detail".into(),
        json!(if loaded {
            format!("{used}（{shown_bits}bit）を使用します")
        } else {
            first_fix.unwrap_or_else(|| "原因を特定できませんでした".into())
        }),
    );
    out.insert("items".into(), json!(items));
    Value::Object(out)
}
