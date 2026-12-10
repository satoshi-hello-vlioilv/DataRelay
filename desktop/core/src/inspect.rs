//! RNE を開いて中身を読み取る（app.py の process_catalog_inspect。段 N3b-1）。
//!
//! Navigator の DLL を呼ぶ側。落ちても本体が生き残るよう、呼ぶ側（ルート）は別のプロセスで動かす。
//! ここは「開いたあと何を読んで、どんな辞書にするか」だけを持つ。DLL を開く・ログオンする・つなぐ部分は呼ぶ側の仕事。
//! 読めるのは 点（points）・項目（items）・軸（axes）・軸の値（axis_values）。値ごとの件数（variant_count）は variantscount.rs が受け持つ。
//! 所要時間の測定（timing）は、まだ Python のまま（呼ぶ側が先に Python へ回す）。
use crate::navi::{type_name, Navi, Spec, R};
use serde_json::{json, Map, Value};

/// まだ Rust で読めない種類（Python へ回す）。
pub const UNSUPPORTED: [&str; 1] = ["timing"];

pub struct Ask<'a> {
    pub want: &'a [String],
    pub known: &'a [String],
    pub read_names: bool,
    /// axis_values で読む軸（Spec）
    pub axis: Option<&'a Value>,
    /// row_axis_category_limit（既定 8000）
    pub limit: i64,
}

/// 読み取った辞書（Python の `out`）と、画面のログへ出す行。失敗は文で返す。
pub struct Done {
    pub out: Map<String, Value>,
    pub log: Vec<String>,
}

fn has(want: &[String], k: &str) -> bool {
    want.iter().any(|w| w == k)
}

fn names_of(v: &Value) -> Vec<Value> {
    v.as_array().map(|a| a.iter().map(|x| x.get("name").cloned().unwrap_or(Value::Null)).collect()).unwrap_or_default()
}

pub fn catalog_inspect(api: &Navi, h: i32, ask: &Ask) -> R<Done> {
    let mut out = Map::new();
    let mut log: Vec<String> = Vec::new();
    if has(ask.want, "points") {
        let pts = api.list_time_control_points(h, ask.read_names)?;
        let all: Vec<Value> = pts
            .iter()
            .map(|p| json!({"location": p.location, "index": p.index, "name": p.name, "type": p.ctype, "type_name": type_name(p.ctype), "is_time": p.is_time}))
            .collect();
        out.insert("time_points".into(), Value::Array(all.iter().filter(|p| p["is_time"] == json!(true)).cloned().collect()));
        out.insert("points".into(), Value::Array(all));
    }
    if has(ask.want, "axes") {
        let axes = api.list_control_points(h, ask.read_names, 6)?;
        for a in &axes {
            log.push(axis_line(a));
            for t in &a.load_tried {
                log.push(format!("ROW_AXIS_LOAD {}#{} {} {}", a.location, a.index + 1, a.name, t));
            }
        }
        out.insert("axes".into(), Value::Array(axes.iter().map(|a| a.to_json()).collect()));
    }
    if has(ask.want, "items") {
        let lay = api.column_layout(h, ask.known, ask.read_names)?;
        out.insert(
            "layout".into(),
            json!({
                "removable": names_of(&lay["removable"]), "fixed": names_of(&lay["fixed"]), "condition": names_of(&lay["condition_items"]),
                "data_item_count": lay["data_items"].as_array().map_or(0, Vec::len),
                "control_point_count": lay["control_points"].as_array().map_or(0, Vec::len),
            }),
        );
        out.insert("data_items".into(), lay["data_items"].clone());
        out.insert("di_diag".into(), json!(api.di_diag()));
        let (fields, why) = api.field_number(h);
        out.insert("field_count".into(), json!(fields));
        out.insert("field_why".into(), json!(why));
    }
    if has(ask.want, "axis_values") {
        let spec = Spec::from_json(ask.axis.unwrap_or(&Value::Null));
        let av = api.axis_categories(h, &spec, ask.limit)?;
        log.push(format!(
            "AXIS_VALUES 軸={} つかみ方={} 値の数={} 読めた={} 完全={} 読み込み={}{}",
            crate::pyish::py_str(&av["name"]),
            crate::pyish::py_str(&av["how"]),
            crate::pyish::py_str(&av["count"]),
            av["values"].as_array().map_or(0, Vec::len),
            crate::pyish::py_str(&av["complete"]),
            crate::pyish::py_str(&av["load_form"]),
            match av["error"].as_str() {
                Some(e) if !e.is_empty() => format!(" error={e}"),
                _ => String::new(),
            }
        ));
        for t in av["load_tried"].as_array().into_iter().flatten() {
            log.push(format!("AXIS_VALUES_TRIED {}", crate::pyish::py_str(t)));
        }
        out.insert("axis_values".into(), av);
    }
    out.insert("column_split_ready".into(), json!(api.supports_column_split()));
    Ok(Done { out, log })
}

/// ROW_AXIS の 1 行（Python の log.info と同じ文）。
pub fn axis_line(a: &crate::navi::Point) -> String {
    let examples = if !a.categories.is_empty() {
        let joined = a.categories.iter().take(8).cloned().collect::<Vec<_>>().join(" | ");
        format!(" 読めた値={}", joined.chars().take(120).collect::<String>())
    } else if !a.category_error.is_empty() {
        format!(" 値の読み取り={}", a.category_error)
    } else {
        String::new()
    };
    let prefix = match &a.prefix {
        Some(p) => format!(" 先頭一致の下見={}", serde_json::to_string(&p.to_json()).unwrap_or_default()),
        None => String::new(),
    };
    let period = match &a.period {
        Some(p) => format!("{{'condition': {}, 'from': '{}', 'to': '{}'}}", p.condition, p.from, p.to),
        None => "None".to_string(),
    };
    format!(
        "ROW_AXIS {}#{} 名前={} 型={} 値の数={} 読み込み={} 期間={}{}{}",
        a.location,
        a.index + 1,
        a.name,
        type_name(a.ctype),
        a.category_count.map_or("None".to_string(), |n| n.to_string()),
        if a.load_form.is_empty() { "(未)" } else { &a.load_form },
        period,
        examples,
        prefix
    )
}

/// 追加のデータソース接続の一覧（app.py の data_source_profiles）。保存済みの接続情報の `profiles` に、Oracle の指定が無ければ、
/// Navigator の認証を Oracle 接続へ 1 回だけ流用する指定を先頭へ足す。明示した指定を常に優先する。
pub fn data_source_profiles(conn: Option<&Value>, user: &str, password: &str) -> Vec<Value> {
    let mut profiles: Vec<Value> = conn
        .and_then(|d| d.get("profiles"))
        .and_then(Value::as_array)
        .map(|a| a.iter().map(|x| x.as_object().map_or_else(|| x.clone(), |o| Value::Object(o.clone()))).collect())
        .unwrap_or_default();
    if !profiles.iter().any(|x| x.get("kind") == Some(&json!("oracle"))) {
        profiles.insert(
            0,
            json!({"section": "NavigatorCredentialFallback", "kind": "oracle", "user": user, "password": password, "server": "", "option": "",
                   "resource": "", "resource_kind": "0", "credential_source": "navigator_session"}),
        );
    }
    profiles
}
