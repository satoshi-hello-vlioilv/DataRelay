//! 管理ポイントのカテゴリ（その軸が取り得る値）と、行分割の絞り込み。lib/navigator_api.py の list_control_points・reload_categories・
//! category_number・list_categories・axis_categories・probe_category_prefix・control_point_handle・apply_row_categories・
//! change_condition_cp・apply_row_period に当たる。
//!
//! 出力文字列の読み方は cp.rs（decode_out）と同じ。どの渡し方が通るかは DLL 任せなので、確からしい順に試して、通った形を持ち帰る。

use super::cp::{FnChangePeriod, FnCpNumber, FnCpType, FnGetCp, FnGetCp2};
use super::*;
use crate::pyish;
use serde_json::{json, Value};

type FnReload = unsafe extern "system" fn(L, *mut L, L, *const c_char, L, L, *const c_char);
type FnCatNumber = unsafe extern "system" fn(L, *mut L, L, *mut L);
type FnGetCategory = unsafe extern "system" fn(L, *mut L, L, L, L, *const c_char, *mut c_char);
type FnChangeCategory = unsafe extern "system" fn(L, *mut L, *const c_char, L, L, L, *const c_char);
type FnChangeCond = unsafe extern "system" fn(L, *mut L, *const c_char, L, L);

/// 行分割が指す軸（呼び出し側が、軸を調べたときの記録から渡す）。lib 側の `spec`（辞書）に当たる。
#[derive(Debug, Clone, Default)]
pub struct Spec {
    pub locate: L,
    pub index: L,
    pub column: String,
    pub location: String,
    pub name: String,
    pub values: Vec<String>,
    pub others: Vec<String>,
    pub part: i64,
    pub parts: i64,
    pub from: String,
    pub to: String,
}

impl Spec {
    /// `int(spec.get('locate') or NAVI_SIDE)` など、Python と同じ既定で読む。
    pub fn from_json(v: &Value) -> Spec {
        let text = |k: &str| match v.get(k) {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Null) | None => String::new(),
            Some(o) => pyish::py_str(o),
        };
        let int = |k: &str| v.get(k).and_then(Value::as_i64).unwrap_or(0);
        let list = |k: &str| v.get(k).and_then(Value::as_array).map(|a| a.iter().map(pyish::py_str).collect()).unwrap_or_default();
        Spec {
            locate: if int("locate") == 0 { NAVI_SIDE } else { int("locate") as L },
            index: int("index") as L,
            column: text("column"),
            location: text("location"),
            name: text("name"),
            values: list("values"),
            others: list("others"),
            part: int("part"),
            parts: int("parts"),
            from: text("from"),
            to: text("to"),
        }
    }
}

/// カテゴリを読み込めたか（reload_categories の答え）。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Loaded {
    pub loaded: bool,
    pub form: String,
    pub tried: Vec<String>,
}

/// カテゴリの一覧（list_categories の答え）。diag は、読み込みの記録（Python の category_diag）。
#[derive(Debug, Clone, PartialEq)]
pub struct Categories {
    pub count: Option<L>,
    pub values: Vec<String>,
    pub error: String,
    pub diag: Loaded,
}

/// 先頭一致で分けられるかの確かめ（probe_category_prefix）。
#[derive(Debug, Clone, PartialEq)]
pub enum Prefix {
    Failed { key: String, reason: String },
    Done { key: String, ok: bool, count: Option<L>, error: String, form: String },
}

impl Prefix {
    pub fn to_json(&self) -> Value {
        match self {
            Prefix::Failed { key, reason } => json!({"key": key, "ok": false, "reason": reason}),
            Prefix::Done { key, ok, count, error, form } => json!({"key": key, "ok": ok, "count": count, "error": error, "form": form}),
        }
    }
}

/// 管理ポイント 1 本の記録（list_control_points の 1 件）。
#[derive(Debug, Clone, PartialEq)]
pub struct Point {
    pub locate: L,
    pub location: &'static str,
    pub index: L,
    pub name: String,
    pub ctype: Option<L>,
    pub is_time: bool,
    pub category_count: Option<L>,
    pub categories: Vec<String>,
    pub category_error: String,
    pub period: Option<Period>,
    pub load_form: String,
    pub load_tried: Vec<String>,
    pub over8000: bool,
    pub prefix: Option<Prefix>,
}

impl Point {
    pub fn to_json(&self) -> Value {
        json!({
            "locate": self.locate, "location": self.location, "index": self.index, "name": self.name,
            "type": self.ctype, "type_name": type_name(self.ctype), "is_time": self.is_time,
            "category_count": self.category_count, "categories": self.categories, "category_error": self.category_error,
            "period": self.period.as_ref().map(|p| json!({"condition": p.condition, "from": p.from, "to": p.to})),
            "load_form": self.load_form, "load_tried": self.load_tried, "over8000": self.over8000,
            "prefix": self.prefix.as_ref().map(Prefix::to_json),
        })
    }
}

fn detail_text(rc: L, code: i64) -> String {
    format!("rc=0x{} detail=0x{} {}", hex(i64::from(rc)), hex(code), error_name(code))
}

impl Navi {
    /// カテゴリをデータベースから読み込む（reload_categories）。全値型の管理ポイントは、値の一覧を持たず、読み込ませるまで 0 件のまま。
    /// 通らない環境もあるので、渡し方を順に試して、通った形を持ち帰る。
    pub fn reload_categories(&self, cp: L, key: &str, search: L) -> R<Loaded> {
        if !self.has("NaviReloadCategory") {
            return Ok(Loaded { loaded: false, form: "no_export".into(), tried: vec![] });
        }
        // nonmatch=NAVI_NONMATCH は実測で拒否された（NAVI_ERROR_ZERO）。通る形（0）を先に試す。空の行の取りこぼしは、軸を選ぶ側で避ける
        let forms: [(&str, L, L); 4] = [
            ("すべて読み込む", search, 0),
            ("すべて読み込む（当てはまらない値も残す）", search, NAVI_NONMATCH),
            ("前方一致で読み込む", NAVI_FROMSTART, 0),
            ("部分一致で読み込む", NAVI_PARTIAL, 0),
        ];
        let mut tried = Vec::new();
        for (label, mode, nonmatch) in forms {
            let (k, sep) = (self.ansi(key)?, self.ansi("")?);
            let mut rc: L = -1;
            call!(self, "NaviReloadCategory", FnReload, |f| f(cp, &mut rc, NAVI_LABEL, k.as_ptr(), mode, nonmatch, sep.as_ptr()));
            if rc == NAVI_OK {
                return Ok(Loaded { loaded: true, form: label.into(), tried });
            }
            let code = self.error_code();
            tried.push(format!("{label}: {}", detail_text(rc, code)));
            if code == 0x16 {
                // NAVI_ERROR_OVER8000 は形の問題ではないので、ここで打ち切る
                return Ok(Loaded { loaded: false, form: "over8000".into(), tried });
            }
        }
        Ok(Loaded { loaded: false, form: String::new(), tried })
    }

    /// その管理ポイントに、いま何件のカテゴリがあるか。→ (件数, 失敗の文)
    pub fn category_number(&self, cp: L, locate: L) -> R<(Option<L>, String)> {
        if !self.has("NaviGetCategoryNumber") {
            return Ok((None, "no_export".into()));
        }
        let (mut rc, mut num): (L, L) = (0, 0);
        call!(self, "NaviGetCategoryNumber", FnCatNumber, |f| f(cp, &mut rc, locate, &mut num));
        if rc != NAVI_OK {
            return Ok((None, detail_text(rc, self.error_code())));
        }
        Ok((Some(num), String::new()))
    }

    /// カテゴリを先頭から limit 件まで読む（list_categories）。全値型は先に読み込ませないと 0 件なので、reload なら読み込みを試みる。
    /// 件数だけは常に返す。8000 件を超えるものは DLL が扱えない（NAVI_ERROR_OVER8000）。
    pub fn list_categories(&self, cp: L, limit: i64, locate: L, reload: bool, key: &str) -> R<Categories> {
        let mut diag = Loaded::default();
        if reload {
            diag = self.reload_categories(cp, key, NAVI_COMPLETE)?;
            if diag.form == "over8000" {
                return Ok(Categories {
                    count: None,
                    values: vec![],
                    error: "値が8000件を超えるため一覧にできません（NAVI_ERROR_OVER8000）".into(),
                    diag,
                });
            }
        }
        let tried_text = diag.tried.join(" / ");
        let (n, err) = self.category_number(cp, locate)?;
        let Some(n) = n else {
            let suffix = if diag.tried.is_empty() { String::new() } else { format!(" / 読み込み: {tried_text}") };
            return Ok(Categories { count: None, values: vec![], error: format!("{err}{suffix}"), diag });
        };
        let mut err = err;
        if n == 0 && !diag.tried.is_empty() {
            err = format!("読み込めませんでした（{tried_text}）");
        }
        if n == 0 {
            return Ok(Categories { count: Some(0), values: vec![], error: err, diag });
        }
        if !self.has("NaviGetCategory") {
            return Ok(Categories { count: Some(n), values: vec![], error: "no_export".into(), diag });
        }
        let sep = self.ansi("\t")?;
        let mut values = Vec::new();
        for i in 0..i64::from(n).min(limit.max(0)) {
            let mut buf = vec![0u8; 1024];
            let mut rc: L = -1;
            call!(self, "NaviGetCategory", FnGetCategory, |f| f(
                cp,
                &mut rc,
                locate,
                i as L,
                NAVI_LABEL,
                sep.as_ptr(),
                buf.as_mut_ptr().cast()
            ));
            let text = if rc != NAVI_OK { String::new() } else { decode_out(&buf, &self.codec, &Process).0 };
            if text.is_empty() {
                continue; // 名前が読めないカテゴリがあっても、そこで止めない
            }
            values.push(text);
        }
        Ok(Categories { count: Some(n), values, error: String::new(), diag })
    }

    /// 先頭一致でカテゴリを絞って読み込めるかを 1 回だけ試す（probe_category_prefix）。
    pub fn probe_category_prefix(&self, cp: L, key: &str) -> R<Prefix> {
        let l = self.reload_categories(cp, key, NAVI_FROMSTART)?;
        if !l.loaded {
            let reason = l.tried.join(" / ");
            return Ok(Prefix::Failed { key: key.into(), reason: if reason.is_empty() { l.form } else { reason } });
        }
        let (n, err) = self.category_number(cp, NAVI_IN_DISP)?;
        Ok(Prefix::Done { key: key.into(), ok: n.is_some(), count: n, error: err, form: l.form })
    }

    /// 全ての管理ポイントを、置かれている場所ごと（表側→表頭→条件）に列挙する（list_control_points）。
    /// with_categories が 0 でなければ、その件数までカテゴリも読む。値まで分かれば、直近の出力ファイルに頼らずに行の区切りを決められる。
    pub fn list_control_points(&self, h: L, read_names: bool, with_categories: i64) -> R<Vec<Point>> {
        if !(self.has("NaviGetControlPointNumber") && self.has("NaviGetControlPoint2")) {
            return other("このDLLは管理ポイント列挙API（NaviGetControlPointNumber/2）を公開していません");
        }
        let mut out = Vec::new();
        for (locate, locname) in [(NAVI_SIDE, "表側"), (NAVI_HEAD, "表頭"), (NAVI_COND, "条件")] {
            let (mut rc, mut num): (L, L) = (0, 0);
            let Ok(()) = (unsafe { self.call_opt::<FnCpNumber>(b"NaviGetControlPointNumber\0", |f| f(h, &mut rc, locate, &mut num)) })
            else {
                continue;
            };
            if rc != NAVI_OK {
                continue;
            }
            for idx in 0..num {
                let mut rc2: L = 0;
                let hcp = call!(self, "NaviGetControlPoint2", FnGetCp2, |f| f(h, &mut rc2, locate, idx));
                if rc2 != NAVI_OK || hcp == 0 {
                    continue;
                }
                let (mut rc3, mut tp): (L, L) = (0, 0);
                let ctype = match unsafe { self.call_opt::<FnCpType>(b"NaviGetControlPointType\0", |f| f(hcp, &mut rc3, &mut tp)) } {
                    Ok(()) if rc3 == NAVI_OK => Some(tp),
                    _ => None,
                };
                let is_time = matches!(ctype, Some(NAVI_CONTROLPOINT_TIME) | Some(NAVI_CONTROLPOINT_TEMPLATE));
                let name = if read_names { self.get_name_cp(hcp) } else { String::new() };
                let mut item = Point {
                    locate,
                    location: locname,
                    index: idx,
                    name: if name.is_empty() { format!("管理ポイント#{}", idx + 1) } else { name },
                    ctype,
                    is_time,
                    category_count: None,
                    categories: vec![],
                    category_error: String::new(),
                    period: None,
                    load_form: String::new(),
                    load_tried: vec![],
                    over8000: false,
                    prefix: None,
                };
                if is_time {
                    item.period = self.get_period(hcp);
                } else if with_categories != 0 {
                    let c = self.list_categories(hcp, with_categories, NAVI_IN_DISP, true, "")?;
                    item.category_count = c.count;
                    item.categories = c.values;
                    item.category_error = c.error;
                    item.load_form = c.diag.form.clone();
                    item.load_tried = c.diag.tried.iter().take(4).cloned().collect();
                    item.over8000 = c.diag.form == "over8000";
                    // 一覧にできない軸でも、先頭一致で分けられるなら道が残る。1 回だけ確かめる
                    if item.over8000 || i64::from(item.category_count.unwrap_or(0)) > with_categories {
                        item.prefix = Some(self.probe_category_prefix(hcp, "0")?);
                    }
                }
                out.push(item);
            }
        }
        Ok(out)
    }

    /// 選んだ軸 1 本だけ、値を全部読む（axis_categories）。→ 辞書（Python と同じ鍵）
    pub fn axis_categories(&self, h: L, spec: &Spec, limit: i64) -> R<Value> {
        let (hcp, how) = self.control_point_handle(h, spec)?;
        let c = self.list_categories(hcp, limit, NAVI_IN_DISP, true, "")?;
        let name = if spec.column.is_empty() { spec.name.clone() } else { spec.column.clone() };
        Ok(json!({
            "name": name, "how": how, "count": c.count, "values": c.values, "error": c.error,
            "load_form": c.diag.form, "load_tried": c.diag.tried.iter().take(4).collect::<Vec<_>>(),
            "complete": c.count.is_some() && c.values.len() as i64 >= i64::from(c.count.unwrap_or(0)),
        }))
    }

    /// パートを実行するプロセス側で、軸の管理ポイントをもう一度つかむ。場所と並び順で引き当て、名前が食い違ったときだけ名前引きへ落とす。
    pub fn control_point_handle(&self, h: L, spec: &Spec) -> R<(L, String)> {
        let (locate, idx, name) = (spec.locate, spec.index, spec.column.as_str());
        if self.has("NaviGetControlPoint2") {
            let mut rc: L = 0;
            let hcp = call!(self, "NaviGetControlPoint2", FnGetCp2, |f| f(h, &mut rc, locate, idx));
            if rc == NAVI_OK && hcp != 0 {
                let got = self.get_name_cp(hcp);
                if name.is_empty() || got.is_empty() || got == name {
                    return Ok((hcp, format!("{}#{}", spec.location, idx + 1)));
                }
            }
        }
        if !name.is_empty() && self.has("NaviGetControlPoint") {
            let encoded = self.ansi(name)?;
            let mut rc: L = 0;
            let hcp = call!(self, "NaviGetControlPoint", FnGetCp, |f| f(h, &mut rc, encoded.as_ptr(), locate, 0));
            if rc == NAVI_OK && hcp != 0 {
                return Ok((hcp, "名前引き".into()));
            }
        }
        Err(failure(
            "行分割:管理ポイントの取得",
            i64::from(NAVI_ERROR),
            format!("管理ポイント「{name}」（{} {}番目）をつかめませんでした", spec.location, idx + 1),
        )
        .into())
    }

    /// 管理ポイントを条件として絞る（change_condition_cp）。
    pub fn change_condition_cp(&self, cp: L, category: &str, target: L) -> R<()> {
        if !self.has("NaviChangeConditionCP") {
            return other("このDLLは NaviChangeConditionCP を公開していません");
        }
        let c = self.ansi(category)?;
        let mut rc: L = 0;
        call!(self, "NaviChangeConditionCP", FnChangeCond, |f| f(cp, &mut rc, c.as_ptr(), NAVI_LABEL, target));
        self.check("NaviChangeConditionCP", rc, &format!("category={} target={target}", pyish::repr_str(&pyish::head(category, 40))))?;
        Ok(())
    }

    fn change_category(&self, cp: L, cat: &str, disp: L, separator: &str) -> R<()> {
        let (c, s) = (self.ansi(cat)?, self.ansi(separator)?);
        let mut rc: L = 0;
        call!(self, "NaviChangeCategory", FnChangeCategory, |f| f(cp, &mut rc, c.as_ptr(), NAVI_LABEL, disp, 0, s.as_ptr()));
        self.check("NaviChangeCategory", rc, &format!("cat={} disp={disp}", pyish::repr_str(&pyish::head(cat, 40))))?;
        Ok(())
    }

    /// 管理ポイントのカテゴリで行を絞る（apply_row_categories）。担当ぶんだけを残し、残りを外す。
    /// どの渡し方が通るかは DLL 任せなので、確からしい順に試して通った形を持ち帰る。1 件も絞れていない場合は、呼び出し側が行数で見破る。
    pub fn apply_row_categories(&self, h: L, spec: &Spec) -> R<Value> {
        if !self.has("NaviChangeCategory") {
            return other("このDLLは NaviChangeCategory を公開していません");
        }
        let (hcp, how) = self.control_point_handle(h, spec)?;
        let (want, skip) = (&spec.values, &spec.others);
        let step = "行分割:カテゴリ";
        if want.is_empty() {
            return Err(failure(step, i64::from(NAVI_ERROR), "この片が担当する値がありません").into());
        }
        // 全値型はカタログを開くたびにカテゴリが空になる。パートは自分でカタログを開くので、ここで読み込ませる
        let loaded = self.reload_categories(hcp, "", NAVI_COMPLETE)?;
        let c = self.list_categories(hcp, 8200, NAVI_IN_DISP, false, "")?;
        let (n, have, err) = (c.count, c.values, c.error);
        if have.is_empty() {
            let load = if loaded.form.is_empty() { "失敗" } else { loaded.form.as_str() };
            let count = n.map_or("None".to_string(), |n| n.to_string());
            let tried = if loaded.tried.is_empty() { String::new() } else { format!("試した形: {}", loaded.tried.join(" / ")) };
            return Err(failure(
                step,
                i64::from(NAVI_ERROR),
                format!(
                    "「{}」の値をこのプロセスへ読み込めませんでした（読み込み={load} / 件数={count} / {}）。{tried}",
                    spec.column,
                    if err.is_empty() { "-" } else { err.as_str() }
                ),
            )
            .into());
        }
        // 実際に DLL が持っている文字列を使う。手元で持ち回った文字列と細部が違うことがある
        let (mine_set, skip_set): (std::collections::HashSet<&String>, std::collections::HashSet<&String>) =
            (want.iter().collect(), skip.iter().collect());
        let mut mine: Vec<String> = have.iter().filter(|v| mine_set.contains(v)).cloned().collect();
        let mut others: Vec<String> = have.iter().filter(|v| !mine_set.contains(v)).cloned().collect();
        // 調べた時点に無かった値。どの片にも入れないと結果から落ちるので、最後の片が引き取る
        let unknown: Vec<String> = have.iter().filter(|v| !mine_set.contains(v) && !skip_set.contains(v)).cloned().collect();
        let last = spec.part > 0 && spec.part >= spec.parts;
        if !unknown.is_empty() && last {
            let unk: std::collections::HashSet<&String> = unknown.iter().collect();
            mine = have.iter().filter(|v| mine_set.contains(v) || unk.contains(v)).cloned().collect();
            let mine_now: std::collections::HashSet<&String> = mine.iter().collect();
            others = have.iter().filter(|v| !mine_now.contains(v)).cloned().collect();
        }
        if mine.is_empty() {
            return Err(failure(
                step,
                i64::from(NAVI_ERROR),
                format!(
                    "「{}」に、この片が担当する値が1つもありません（いまDLLが持っているのは{}種。担当予定は{}種）。調べた時点と実行時で値が入れ替わった可能性があります",
                    spec.column,
                    have.len(),
                    want.len()
                ),
            )
            .into());
        }
        let sep = "\t";
        // 「外すだけ」を「外して出す」より先に試す。分割で作ってよいのは分割なしの部分集合だけで、行を増やしてはいけない
        type Form<'a> = (&'a str, Box<dyn Fn() -> R<()> + 'a>);
        let forms: Vec<Form> = vec![
            (
                "まとめて外して担当ぶんを戻す",
                Box::new(|| {
                    if !others.is_empty() || !mine.is_empty() {
                        self.change_category(hcp, &[others.clone(), mine.clone()].concat().join(sep), NAVI_IN_NONDISP, sep)?;
                    }
                    self.change_category(hcp, &mine.join(sep), NAVI_IN_DISP, sep)
                }),
            ),
            ("担当外を1件ずつ外す", Box::new(|| others.iter().try_for_each(|v| self.change_category(hcp, v, NAVI_IN_NONDISP, "")))),
            (
                "担当外を1件ずつ外し担当ぶんを1件ずつ出す",
                Box::new(|| {
                    others.iter().try_for_each(|v| self.change_category(hcp, v, NAVI_IN_NONDISP, ""))?;
                    mine.iter().try_for_each(|v| self.change_category(hcp, v, NAVI_IN_DISP, ""))
                }),
            ),
            ("担当ぶんを対象に指定する", Box::new(|| mine.iter().try_for_each(|v| self.change_condition_cp(hcp, v, NAVI_IN_TARGET)))),
        ];
        let mut tried: Vec<String> = Vec::new();
        for (label, run) in &forms {
            match run() {
                Ok(()) => {
                    return Ok(json!({
                        "column": spec.column, "handle": hcp, "form": label, "locate": spec.location, "how": how, "tried": tried,
                        "values": mine.len(), "others": others.len(), "loaded": have.len(), "load_form": loaded.form,
                        "unknown": unknown.len(), "took_unknown": !unknown.is_empty() && last,
                    }))
                }
                Err(e) => tried.push(format!("{label}: {e}")),
            }
        }
        Err(failure(
            step,
            i64::from(NAVI_ERROR),
            format!(
                "「{}」のカテゴリを絞れませんでした（読み込み={} / DLLが持っている値={}種 / 担当={}種 / 外す={}種）。試した形: {}",
                spec.column,
                if loaded.form.is_empty() { "失敗" } else { loaded.form.as_str() },
                have.len(),
                mine.len(),
                others.len(),
                tried.join(" / ")
            ),
        )
        .into())
    }

    /// 時間型の管理ポイントを、担当する期間だけに絞る（apply_row_period）。日付は YYYYMMDD。月度指定のときは末尾 2 桁が "00" で、種別に NAVI_MONTH を渡す。
    pub fn apply_row_period(&self, h: L, spec: &Spec) -> R<Value> {
        if !self.has("NaviChangePeriod") {
            return other("このDLLは NaviChangePeriod を公開していません");
        }
        let (hcp, how) = self.control_point_handle(h, spec)?;
        let (f, t) = (spec.from.as_str(), spec.to.as_str());
        if f.is_empty() || t.is_empty() {
            return Err(failure("行分割:期間", i64::from(NAVI_ERROR), "期間の両端がありません").into());
        }
        let kind = if f.ends_with("00") { NAVI_MONTH } else { NAVI_YMD };
        let (ef, et, eb) = (self.ansi(f)?, self.ansi(t)?, self.ansi("")?);
        let mut rc: L = 0;
        call!(self, "NaviChangePeriod", FnChangePeriod, |g| g(hcp, &mut rc, kind, ef.as_ptr(), et.as_ptr(), eb.as_ptr()));
        self.check("NaviChangePeriod", rc, &format!("from={f} to={t} kind={kind}"))?;
        Ok(
            json!({"column": spec.column, "handle": hcp, "form": "期間で区切る", "locate": spec.location, "how": how, "tried": [], "from": f, "to": t, "kind": kind}),
        )
    }
}
