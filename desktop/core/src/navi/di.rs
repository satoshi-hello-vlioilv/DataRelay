//! データ項目（列）と、列分割・行の条件。lib/navigator_api.py の list_data_items・get_data_item・classify_columns・column_layout・
//! apply_column_split・remove_data_item・change_condition_di・get_condition_di・条件欄の日付の差し替え（apply_cond_period）・
//! 行の条件（apply_row_condition）・絞り込みを外す（relax_condition）に当たる。
//!
//! どの渡し方が通るかは DLL 任せなので、確からしい順に試し、通った形を持ち帰る。1 件でも外せなければ止める（部分的に外れた状態で
//! 問い合わせると、結合したときに列が食い違う）。RNE ファイル自体は変えない。

use super::*;
use crate::period::{format_like, parse_date, Date};
use crate::pyish;
use serde_json::{json, Map, Value};

type FnDiNumber = unsafe extern "system" fn(L, *mut L, L, *mut L);
type FnDi2 = unsafe extern "system" fn(L, *mut L, L, L) -> L;
type FnNameDi = unsafe extern "system" fn(L, *mut L, *mut c_char);
type FnGetDi = unsafe extern "system" fn(L, *mut L, L, *const c_char, L, L) -> L;
type FnRemoveDi = unsafe extern "system" fn(L, L, *mut L);
type FnChangeCondDi = unsafe extern "system" fn(L, *mut L, L, *const c_char, L, L, L, L, *const c_char, L, *const c_char, *const c_char);
type FnGetCondDi = unsafe extern "system" fn(
    L,
    *mut L,
    *mut L,
    *mut c_char,
    *mut L,
    *mut L,
    *mut L,
    *mut L,
    *mut c_char,
    *mut L,
    *mut c_char,
    *mut c_char,
);
type FnFieldNumber = unsafe extern "system" fn(L, *mut L, *mut L);

/// 列分割で意味を持つエラーの、利用者向けの言い換え（ERROR_HINTS）。
pub fn error_hint(rc: i64) -> &'static str {
    match rc {
        0x68 => "この列は項目間演算に使われているため削除できません",
        0x1B => "問い合わせファイルの実行中です",
        0x12 => "データ項目の取得・削除に失敗しました",
        0x11 => "管理ポイントの取得・削除に失敗しました",
        _ => "",
    }
}

/// データ項目 1 件（list_data_items の 1 件）。
#[derive(Debug, Clone, PartialEq)]
pub struct DataItem {
    pub location: &'static str,
    pub index: L,
    pub handle: L,
    pub name: String,
    pub named: bool,
}

impl DataItem {
    pub fn to_json(&self) -> Value {
        json!({"location": self.location, "index": self.index, "handle": self.handle, "name": self.name, "named": self.named})
    }
}

/// データ項目に、いま設定されている集計条件（get_condition_di）。
#[derive(Debug, Clone, PartialEq)]
pub struct CondInfo {
    pub condition: L,
    pub range: L,
    pub lcheck: L,
    pub rcheck: L,
    pub lvalue: String,
    pub rvalue: String,
}

impl CondInfo {
    pub fn to_json(&self) -> Value {
        json!({"condition": self.condition, "range": self.range, "lcheck": self.lcheck, "rcheck": self.rcheck, "lvalue": self.lvalue, "rvalue": self.rvalue})
    }
}

/// NaviChangeConditionDI の 12 引数（change_condition_di の既定値のまま）。
#[derive(Debug, Clone)]
pub struct Cond {
    pub condition: L,
    pub key: String,
    pub search: L,
    pub nonmatch: L,
    pub rng: L,
    pub lcheck: L,
    pub lvalue: String,
    pub rcheck: L,
    pub rvalue: String,
    pub reserve: String,
}

impl Cond {
    pub fn new(condition: L) -> Cond {
        Cond {
            condition,
            key: String::new(),
            search: NAVI_COMPLETE,
            nonmatch: 0,
            rng: 0,
            lcheck: NAVI_INCLUDE,
            lvalue: String::new(),
            rcheck: NAVI_INCLUDE,
            rvalue: String::new(),
            reserve: String::new(),
        }
    }
}

fn text_of(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(o) => pyish::py_str(o),
    }
}

/// `a.get(k1) or a.get(k2) or …`（空でない最初の字）。
fn first_text(m: &Map<String, Value>, keys: &[&str]) -> String {
    keys.iter().map(|k| text_of(m.get(*k))).find(|t| !t.is_empty()).unwrap_or_default()
}

/// 以降・以前を「期間」で渡すときの、遠い端。
fn far() -> (Date, Date) {
    (Date { year: 1900, month: 1, day: 1 }, Date { year: 9999, month: 12, day: 31 })
}

fn range_of(name: &str) -> Option<L> {
    match name {
        "between" => Some(NAVI_BETWEEN),
        "from" => Some(NAVI_OVER),
        "to" => Some(NAVI_UNDER),
        _ => None,
    }
}

/// 失敗が NavigatorApiError ならその名前、そうでなければ文の先頭 60 字（`getattr(e,"name","") or str(e)[:60]`）。
fn short_reason(e: &Fail) -> String {
    match e {
        Fail::Api(a) => a.name.to_string(),
        Fail::Other(s) => pyish::head(s, 60),
    }
}

impl Navi {
    /// 列分割ができる DLL か。マニュアルに載っている 2 関数だけで成立する。
    pub fn supports_column_split(&self) -> bool {
        self.has("NaviGetDataItem") && self.has("NaviRemoveDataItem")
    }

    /// 列を索引で列挙できるか。公式マニュアルに記載が無い関数群なので、参考情報の取得にだけ使う。
    pub fn supports_data_item_enum(&self) -> bool {
        self.has("NaviGetDataItemNumber") && self.has("NaviGetDataItem2") && self.has("NaviGetNameDI")
    }

    /// 行を条件で絞れる DLL か（データ項目の集計条件を変えられるか）。
    pub fn supports_row_split(&self) -> bool {
        self.has("NaviChangeConditionDI") && self.has("NaviGetDataItem")
    }

    /// データ項目の見出し。→ (名前, 判定に使った戻り値や読み方)。名前が空なのが呼び出しの失敗か、見出しが無いだけかを区別できる。
    pub fn get_name_di(&self, h_di: L) -> (String, String) {
        let Ok(f) = (unsafe { self.lib.get::<FnNameDi>(b"NaviGetNameDI\0") }) else { return (String::new(), "no_export".into()) };
        let mut buf = vec![0u8; 1024];
        let mut rc: L = -1;
        unsafe { f(h_di, &mut rc, buf.as_mut_ptr().cast()) };
        if rc != NAVI_OK {
            return (String::new(), format!("rc={rc}"));
        }
        let (text, how) = decode_out(&buf, &self.codec, &Process);
        (text, how.to_string())
    }

    /// 出力される列数。取れなければ (None, 理由)。
    pub fn field_number(&self, h: L) -> (Option<L>, String) {
        if !self.has("NaviGetFieldNumber") {
            return (None, "no_export".into());
        }
        let (mut rc, mut num): (L, L) = (-1, -1);
        let Ok(()) = (unsafe { self.call_opt::<FnFieldNumber>(b"NaviGetFieldNumber\0", |f| f(h, &mut rc, &mut num)) }) else {
            return (None, "no_export".into());
        };
        if rc != NAVI_OK {
            return (None, format!("rc={rc}"));
        }
        (Some(num), "ok".into())
    }

    /// 項目名からデータ項目のハンドルを取る（get_data_item）。locate は条件（NAVI_COND）かデータ（NAVI_DATA）。同名が複数なら order で指す。
    pub fn get_data_item(&self, h: L, label: &str, locate: L, order: L) -> R<L> {
        if !self.has("NaviGetDataItem") {
            return other("このDLLは NaviGetDataItem を公開していません");
        }
        let encoded = self.ansi(label)?;
        let mut rc: L = -1;
        let hdi = call!(self, "NaviGetDataItem", FnGetDi, |f| f(h, &mut rc, locate, encoded.as_ptr(), order, 0));
        self.check("NaviGetDataItem", rc, "")?;
        Ok(hdi)
    }

    /// カタログ上のデータ項目を 1 つ削除する（remove_data_item）。実行前にだけ使う。項目間演算に使われている項目は NAVI_ERROR_USEDDATAITEM になる。
    pub fn remove_data_item(&self, h: L, h_di: L) -> R<()> {
        if !self.has("NaviRemoveDataItem") {
            return other("このDLLは NaviRemoveDataItem を公開していません");
        }
        let mut rc: L = -1;
        call!(self, "NaviRemoveDataItem", FnRemoveDi, |f| f(h, h_di, &mut rc));
        self.check("NaviRemoveDataItem", rc, "")?;
        Ok(())
    }

    /// RNE に含まれるデータ項目（列）を、データ→条件の順に列挙する（list_data_items）。読み取りだけ。
    pub fn list_data_items(&self, h: L, read_names: bool) -> R<Vec<DataItem>> {
        if !self.supports_data_item_enum() {
            return other("このDLLはデータ項目の列挙API（NaviGetDataItemNumber/2/NaviGetNameDI）を公開していません");
        }
        let (mut out, mut diag) = (Vec::new(), Vec::new());
        for (locate, locname) in [(NAVI_DATA, "データ"), (NAVI_COND, "条件")] {
            let (mut rc, mut num): (L, L) = (-1, -1);
            call!(self, "NaviGetDataItemNumber", FnDiNumber, |f| f(h, &mut rc, locate, &mut num));
            if rc != NAVI_OK {
                diag.push(format!("{locname}:num_rc={rc}"));
                continue;
            }
            let (mut named, mut handles) = (0, 0);
            let mut reasons: std::collections::BTreeMap<String, i64> = Default::default();
            for idx in 0..num {
                let mut rc2: L = -1;
                let hdi = call!(self, "NaviGetDataItem2", FnDi2, |f| f(h, &mut rc2, locate, idx));
                if rc2 != NAVI_OK || hdi == 0 {
                    *reasons.entry(format!("item_rc={rc2}")).or_insert(0) += 1;
                    continue;
                }
                handles += 1;
                let (name, why) = if read_names { self.get_name_di(hdi) } else { (String::new(), "skipped".into()) };
                if !name.is_empty() {
                    named += 1;
                } else {
                    *reasons.entry(format!("name_{why}")).or_insert(0) += 1;
                }
                out.push(DataItem {
                    location: locname,
                    index: idx,
                    handle: hdi,
                    named: !name.is_empty(),
                    name: if name.is_empty() { format!("データ項目#{}", idx + 1) } else { name },
                });
            }
            let detail = reasons.iter().map(|(k, v)| format!("{k}x{v}")).collect::<Vec<_>>().join(",");
            diag.push(format!(
                "{locname}:num={num} handle={handles} named={named}{}",
                if detail.is_empty() { String::new() } else { format!(" [{detail}]") }
            ));
        }
        *self.di_diag.borrow_mut() = diag.join("; ");
        Ok(out)
    }

    /// 列名ごとに、削除できる列（データ項目）か、必ず残る列（管理ポイント由来）かを判定する（classify_columns）。読み取りだけ。
    /// データ欄だけを見る。条件欄のデータ項目は絞り込み用で、出力の列にならない。
    pub fn classify_columns(&self, h: L, names: &[String]) -> Vec<Value> {
        names
            .iter()
            .map(|name| {
                let handle = self.get_data_item(h, name, NAVI_DATA, 0).unwrap_or(0);
                if handle != 0 {
                    json!({"name": name, "removable": true, "locate": "データ", "handle": handle})
                } else {
                    json!({"name": name, "removable": false, "locate": "表側など", "handle": 0})
                }
            })
            .collect()
    }

    /// 分割できる列と、必ず残る列を求める（column_layout）。columns（直近の出力ファイルの列名）があれば、その名前で引いて判定する。
    pub fn column_layout(&self, h: L, columns: &[String], read_names: bool) -> R<Value> {
        let items = if self.supports_data_item_enum() { self.list_data_items(h, read_names)? } else { vec![] };
        let points = if self.has("NaviGetControlPointNumber") { self.list_time_control_points(h, read_names)? } else { vec![] };
        let item_json: Vec<Value> = items.iter().map(DataItem::to_json).collect();
        let point_json: Vec<Value> = points
            .iter()
            .map(|p| json!({"location": p.location, "index": p.index, "name": p.name, "type": p.ctype, "type_name": type_name(p.ctype), "is_time": p.is_time}))
            .collect();
        let cond: Vec<Value> = items.iter().filter(|x| x.location == "条件").map(DataItem::to_json).collect();
        let (removable, fixed): (Vec<Value>, Vec<Value>) = if !columns.is_empty() {
            let cls = self.classify_columns(h, columns);
            (
                cls.iter().filter(|x| x["removable"] == json!(true)).map(|x| json!({"name": x["name"], "location": "データ"})).collect(),
                cls.iter().filter(|x| x["removable"] != json!(true)).map(|x| json!({"name": x["name"], "location": "表側など"})).collect(),
            )
        } else {
            (
                items.iter().filter(|x| x.location == "データ").map(DataItem::to_json).collect(),
                point_json.iter().filter(|x| matches!(x["location"].as_str(), Some("表側") | Some("表頭"))).cloned().collect(),
            )
        };
        Ok(json!({"removable": removable, "fixed": fixed, "data_items": item_json, "control_points": point_json, "condition_items": cond}))
    }

    /// 担当外の列をカタログから外す（apply_column_split）。実行前に呼ぶ。1 件でも外せなければ、その時点で失敗にする。
    pub fn apply_column_split(&self, h: L, drop_names: &[String]) -> R<Vec<String>> {
        let mut removed = Vec::new();
        let mut order: std::collections::HashMap<&str, L> = Default::default();
        for name in drop_names {
            // 同名の列が複数ある場合に備え、同じ名前の何番目かを数えながら指定する
            let k = *order.get(name.as_str()).unwrap_or(&0);
            order.insert(name, k + 1);
            let hdi = match self.get_data_item(h, name, NAVI_DATA, k) {
                Ok(v) => v,
                Err(Fail::Api(e)) => {
                    return Err(failure("列分割:列の取得", e.rc, format!("列「{name}」(order={k}) を取得できません: {e}")).into())
                }
                Err(other) => return Err(other),
            };
            if hdi == 0 {
                return Err(failure("列分割:列の取得", i64::from(NAVI_ERROR), format!("列「{name}」(order={k}) のハンドルが0です")).into());
            }
            match self.remove_data_item(h, hdi) {
                Ok(()) => {}
                Err(Fail::Api(e)) => {
                    let hint = error_hint(e.rc);
                    let hint = if hint.is_empty() { String::new() } else { format!("・{hint}") };
                    return Err(failure("列分割:列の削除", e.rc, format!("列「{name}」を外せません{hint}: {e}")).into());
                }
                Err(other) => return Err(other),
            }
            removed.push(name.clone());
        }
        Ok(removed)
    }

    /// データ項目の集計条件を差し替える（change_condition_di。SymNaviApi.bas の宣言どおり 12 引数）。RNE ファイルは変えない。
    pub fn change_condition_di(&self, h_item: L, c: &Cond) -> R<()> {
        let (key, lv, rv, reserve) = (self.ansi(&c.key)?, self.ansi(&c.lvalue)?, self.ansi(&c.rvalue)?, self.ansi(&c.reserve)?);
        let mut rc: L = 0;
        call!(self, "NaviChangeConditionDI", FnChangeCondDi, |f| f(
            h_item,
            &mut rc,
            c.condition,
            key.as_ptr(),
            c.search,
            c.nonmatch,
            c.rng,
            c.lcheck,
            lv.as_ptr(),
            c.rcheck,
            rv.as_ptr(),
            reserve.as_ptr()
        ));
        self.check(
            "NaviChangeConditionDI",
            rc,
            &format!("condition=0x{:x} range=0x{:x} l={} r={}", c.condition, c.rng, pyish::repr_str(&c.lvalue), pyish::repr_str(&c.rvalue)),
        )?;
        Ok(())
    }

    /// データ項目に、いま設定されている集計条件を読む（get_condition_di）。読めなければ None。
    pub fn get_condition_di(&self, h_item: L) -> Option<CondInfo> {
        let f = unsafe { self.lib.get::<FnGetCondDi>(b"NaviGetConditionDI\0") }.ok()?;
        let (mut rc, mut cond, mut search, mut nonmatch, mut rng, mut lchk, mut rchk): (L, L, L, L, L, L, L) = Default::default();
        let (mut key, mut lv, mut rv, mut res) = (vec![0u8; 256], vec![0u8; 64], vec![0u8; 64], vec![0u8; 64]);
        unsafe {
            f(
                h_item,
                &mut rc,
                &mut cond,
                key.as_mut_ptr().cast(),
                &mut search,
                &mut nonmatch,
                &mut rng,
                &mut lchk,
                lv.as_mut_ptr().cast(),
                &mut rchk,
                rv.as_mut_ptr().cast(),
                res.as_mut_ptr().cast(),
            )
        };
        if rc != NAVI_OK {
            return None;
        }
        Some(CondInfo {
            condition: cond,
            range: rng,
            lcheck: lchk,
            rcheck: rchk,
            lvalue: decode_out(&lv, &self.codec, &Process).0,
            rvalue: decode_out(&rv, &self.codec, &Process).0,
        })
    }

    /// 条件欄の日付の項目を、範囲で差し替える（change_cond_period）。spec['_form']（通った渡し方: 範囲の形・l・r）があればその形で渡す。
    pub fn change_cond_period(&self, h_item: L, spec: &Map<String, Value>) -> R<()> {
        let form = spec.get("_form").and_then(Value::as_array).filter(|a| !a.is_empty());
        let (rng, lo, hi) = match form {
            Some(a) => (a[0].as_i64().unwrap_or(0) as L, text_of(a.get(1)), text_of(a.get(2))),
            None => {
                let r = text_of(spec.get("range"));
                (
                    range_of(&r).ok_or_else(|| Fail::Other(format!("KeyError: {}", pyish::repr_str(&r))))?,
                    text_of(spec.get("lvalue")),
                    text_of(spec.get("rvalue")),
                )
            }
        };
        let mut c = Cond::new(NAVI_RANGE);
        (c.rng, c.lvalue, c.rvalue) = (rng, lo, hi);
        self.change_condition_di(h_item, &c)
    }

    /// 条件欄の日付を差し替える渡し方の候補（確からしい順）→ [(説明, 範囲の形, l, r)]（cond_period_forms）。
    /// 日付の書き方（RNE と同じ・0埋め・区切りなし・ハイフン）と、以降・以前を「期間」で渡す形（遠い端と挟む）を順に試す。意味はどれも同じ。
    pub fn cond_period_forms(&self, spec: &Map<String, Value>) -> R<Vec<(String, L, String, String)>> {
        let lo = parse_date(&text_of(spec.get("from_date")));
        let hi = parse_date(&text_of(spec.get("to_date")));
        let r = text_of(spec.get("range"));
        let (far_lo, far_hi) = far();
        let places: Vec<(&str, L, Option<Date>, Option<Date>)> = match r.as_str() {
            "from" => vec![("以上", NAVI_OVER, lo, None), ("期間（終わりを遠い先に）", NAVI_BETWEEN, lo, Some(far_hi))],
            "to" => vec![("以下", NAVI_UNDER, None, hi), ("期間（始まりを遠い昔に）", NAVI_BETWEEN, Some(far_lo), hi)],
            _ => vec![("期間", NAVI_BETWEEN, lo, hi)],
        };
        let sample = first_text(spec, &["sample", "lvalue", "rvalue"]);
        type Fmt = Box<dyn Fn(Date) -> String>;
        let forms: Vec<(&str, Fmt)> = vec![
            ("RNE と同じ書き方", Box::new(move |d| format_like(&sample, d))),
            ("0埋め", Box::new(|d| format!("{}/{:02}/{:02}", d.year, d.month, d.day))),
            ("区切りなし", Box::new(|d| format!("{}{:02}{:02}", d.year, d.month, d.day))),
            ("ハイフン", Box::new(|d| format!("{}-{:02}-{:02}", d.year, d.month, d.day))),
            ("0埋めなし", Box::new(|d| format!("{}/{}/{}", d.year, d.month, d.day))),
        ];
        let (mut out, mut seen) = (Vec::new(), std::collections::HashSet::new());
        for (pname, rng, a, b) in &places {
            for (fname, f) in &forms {
                let l = a.map(f).unwrap_or_default();
                let rv = b.map(f).unwrap_or_default();
                if !seen.insert((*rng, l.clone(), rv.clone())) {
                    continue;
                }
                out.push((format!("{pname}・{fname}"), *rng, l, rv));
            }
        }
        Ok(out)
    }

    /// 条件欄の日付の項目 item に、相対の期間を当てる（apply_cond_period）。compute(sample) は日付を sample の書き方で並べた期間を返す。
    /// 項目は条件欄（NAVI_COND）からだけ引く（データ欄に条件を付けても 1 行も絞られない）。いまの条件を読んで日付の書き方を決め、
    /// 渡し方を順に試し、通った形を spec['_form'] に持たせる。どれも通らなければ、いまの条件と試した形を添えて止める。
    pub fn apply_cond_period(&self, h: L, item: &str, compute: &dyn Fn(&str) -> Map<String, Value>) -> R<Value> {
        if !self.supports_row_split() {
            return other("このDLLは NaviChangeConditionDI を公開していません");
        }
        let step = "抽出期間:条件の項目";
        let hint = "RNE の条件欄に置いた日付の項目名を選んでください";
        let hdi = match self.get_data_item(h, item, NAVI_COND, 0) {
            Ok(v) => v,
            Err(e) => return Err(failure(step, i64::from(NAVI_ERROR), format!("条件欄に「{item}」がありません（{e}）。{hint}")).into()),
        };
        if hdi == 0 {
            return Err(failure(step, i64::from(NAVI_ERROR), format!("条件欄に「{item}」がありません（ハンドルが0）。{hint}")).into());
        }
        let before = self.get_condition_di(hdi);
        let sample = before.as_ref().map(|b| if b.lvalue.is_empty() { b.rvalue.clone() } else { b.lvalue.clone() }).unwrap_or_default();
        let mut spec = compute(&sample);
        let have = text_of(spec.get("sample"));
        spec.insert("sample".into(), json!(if have.is_empty() { sample.clone() } else { have }));
        let mut tried: Vec<String> = Vec::new();
        for (label, rng, lo, hi) in self.cond_period_forms(&spec)? {
            let mut c = Cond::new(NAVI_RANGE);
            (c.rng, c.lvalue, c.rvalue) = (rng, lo.clone(), hi.clone());
            let shape = format!("range=0x{rng:x} l={} r={}", pyish::repr_str(&lo), pyish::repr_str(&hi));
            if let Err(e) = self.change_condition_di(hdi, &c) {
                tried.push(format!("{label}（{shape}）: {}", short_reason(&e)));
                continue;
            }
            spec.insert("_form".into(), json!([rng, lo, hi]));
            if range_of(&text_of(spec.get("range"))) == Some(rng) {
                // 読み戻しと比べるのも、通った書き方で
                spec.insert("lvalue".into(), json!(lo));
                spec.insert("rvalue".into(), json!(hi));
            }
            return Ok(json!({
                "handle": hdi, "spec": Value::Object(spec), "before": before.as_ref().map(CondInfo::to_json),
                "after": self.get_condition_di(hdi).as_ref().map(CondInfo::to_json), "tried": tried, "form": format!("{label}（{shape}）"),
            }));
        }
        let now = match &before {
            Some(b) => format!(
                "condition=0x{:x} range=0x{:x} l={} r={}",
                b.condition,
                b.range,
                pyish::repr_str(&b.lvalue),
                pyish::repr_str(&b.rvalue)
            ),
            None => "読み出せませんでした".to_string(),
        };
        Err(failure(
            "抽出期間:条件の差し替え",
            i64::from(NAVI_ERROR),
            format!(
                "条件欄の「{item}」に {} を当てられませんでした。いまの条件: {now}。試した形: {}",
                text_of(spec.get("summary")),
                tried.join(" / ")
            ),
        )
        .into())
    }

    /// 行の条件の渡し方の候補を、確からしい順に並べる（row_condition_forms）。NaviChangeConditionDI の引数の意味は宣言からは読み切れず、
    /// 実測で NAVI_ERROR_VALUE が返る形があるので、いくつか試して通る形を見つける。
    pub fn row_condition_forms(&self, spec: &Map<String, Value>) -> Vec<(&'static str, Cond)> {
        let int = |k: &str, d: L| match spec.get(k).and_then(Value::as_i64) {
            Some(n) if n != 0 => n as L,
            _ => d,
        };
        let cond = int("condition", NAVI_RANGE);
        let (lo, hi) = (text_of(spec.get("lvalue")), text_of(spec.get("rvalue")));
        let (lchk, rchk) = (int("lcheck", NAVI_INCLUDE), int("rcheck", NAVI_INCLUDE));
        let base = |condition: L, lcheck: L, rcheck: L| {
            let mut c = Cond::new(condition);
            (c.rng, c.lcheck, c.lvalue, c.rcheck, c.rvalue) = (NAVI_BETWEEN, lcheck, lo.clone(), rcheck, hi.clone());
            c
        };
        let mut with_key = base(cond, lchk, rchk);
        (with_key.search, with_key.nonmatch) = (NAVI_COMPLETE, NAVI_NONMATCH);
        vec![
            ("両端で挟む", base(cond, lchk, rchk)),
            ("両端で挟む(境界を両方含む)", base(cond, NAVI_INCLUDE, NAVI_INCLUDE)),
            ("範囲のみ(condition=RANGE単独)", base(NAVI_RANGE, lchk, rchk)),
            ("keyに列名を渡す", with_key),
        ]
    }

    /// 1 パートぶんの行の条件を適用する（apply_row_condition）。実行前に呼ぶ。対象の列が見つからない、どの形でも設定できないときは失敗にする
    /// （黙って全件を取ると、結合したときに行が重複する）。通った形は form に入れて持ち帰る。
    pub fn apply_row_condition(&self, h: L, spec: &Map<String, Value>) -> R<Value> {
        if !self.supports_row_split() {
            return other("このDLLは NaviChangeConditionDI を公開していません");
        }
        let name = text_of(spec.get("column"));
        // 条件欄を先に探す。絞り込みの条件は条件欄の項目に付くもので、データ欄の項目に付けても rc=OK が返るだけで 1 行も絞られない
        let mut tried: Vec<String> = Vec::new();
        let (mut hdi, mut where_) = (0, "");
        for (locate, label) in [(NAVI_COND, "条件欄"), (NAVI_DATA, "データ欄")] {
            match self.get_data_item(h, &name, locate, 0) {
                Err(e) => {
                    tried.push(format!("{label}から取得: {e}"));
                    continue;
                }
                Ok(got) if got != 0 => {
                    (hdi, where_) = (got, label);
                    break;
                }
                Ok(_) => tried.push(format!("{label}から取得: ハンドルが0")),
            }
        }
        if hdi == 0 {
            return Err(failure(
                "行分割:列の取得",
                i64::from(NAVI_ERROR),
                format!("列「{name}」のハンドルが0です（{}）。この列がパートから外されていると起きます（行の条件に使う列は全パートに残す必要があります）", tried.join(" / ")),
            )
            .into());
        }
        for (label, c) in self.row_condition_forms(spec) {
            match self.change_condition_di(hdi, &c) {
                Ok(()) => {
                    return Ok(json!({
                        "column": name, "handle": hdi, "form": label, "locate": where_, "tried": tried,
                        "condition": c.condition, "range": c.rng, "lvalue": c.lvalue, "rvalue": c.rvalue,
                    }))
                }
                Err(e) => tried.push(format!("{label}: {e}")),
            }
        }
        Err(failure(
            "行分割:条件の設定",
            i64::from(NAVI_ERROR),
            format!("列「{name}」に条件を設定できませんでした。試した形: {}", tried.join(" / ")),
        )
        .into())
    }

    /// 条件欄の項目のキーの絞り込みを外す渡し方の候補（relax_condition_forms）。値ごとに分けて出すときは、指定した値をまとめて 1 回で取り、
    /// 手元で値ごとに分ける。そのために RNE の条件が他の値を落とさないよう、絞り込みを外す。
    pub fn relax_condition_forms(&self, hint: &str) -> Vec<(&'static str, Cond)> {
        let mut a = Cond::new(NAVI_EXCEPTNULL);
        (a.key, a.search, a.nonmatch) = (String::new(), NAVI_COMPLETE, 0);
        let mut b = Cond::new(NAVI_MATCH);
        (b.key, b.search, b.nonmatch) = (hint.to_string(), NAVI_COMPLETE, 0);
        vec![("NULL以外（キーの絞り込みを外す）", a), ("一致＋キー1つ（実機でほぼ全件が返った形）", b)]
    }

    /// 条件欄のデータ項目 item のキーの絞り込みを外す（relax_condition。実行前に呼ぶ）。
    pub fn relax_condition(&self, h: L, item: &str, hint: &str) -> R<Value> {
        if !self.supports_row_split() {
            return other("このDLLは NaviChangeConditionDI を公開していません");
        }
        let step = "値ごとの出力:条件の項目";
        let advice = "RNEの条件に置いた項目名を指定してください";
        let hdi = match self.get_data_item(h, item, NAVI_COND, 0) {
            Ok(v) => v,
            Err(e) => return Err(failure(step, i64::from(NAVI_ERROR), format!("条件欄に「{item}」がありません（{e}）。{advice}")).into()),
        };
        if hdi == 0 {
            return Err(failure(step, i64::from(NAVI_ERROR), format!("条件欄に「{item}」がありません（ハンドルが0）。{advice}")).into());
        }
        let mut tried: Vec<String> = Vec::new();
        for (label, c) in self.relax_condition_forms(hint) {
            match self.change_condition_di(hdi, &c) {
                Ok(()) => return Ok(json!({"item": item, "handle": hdi, "form": label, "tried": tried})),
                Err(e) => tried.push(format!("{label}: {e}")),
            }
        }
        Err(failure(
            "値ごとの出力:条件を外す",
            i64::from(NAVI_ERROR),
            format!("「{item}」の絞り込みを外せませんでした。試した形: {}", tried.join(" / ")),
        )
        .into())
    }
}
