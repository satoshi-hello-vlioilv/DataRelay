//! 実行する対象の相対期間（抽出期間）を、開いたカタログへ当てる（app.py の apply_dynamic_period・apply_cond_period・_period_readback・
//! _cond_readback・ensure_period_before_execute と、lib/navi_period.py の resolve_cond_item・cond_readback）。
//!
//! 期間の当て方は 2 通り: 管理ポイント（時間型）の期間を NaviChangePeriod で差し替える／条件欄の日付の項目へ範囲を当てる。
//! rc が OK でも期間が変わっていないことがあった（実機 2026-10-13）ので、変える前と後を読み戻して記録し、実行の直前にもう一度確かめる。
//! 読み戻しが頼んだ期間と合わなくても、止めずに注意を記録して続ける（PERIOD_STOP_ON_MISMATCH=False。実機で確かめるまで）。
//! DLL を呼ぶ部品は navi 側（apply_period・apply_cond_period・get_period・get_condition_di ほか）。ここは、その前後の決まり。
use crate::export::ExportErr;
use crate::navi::{Navi, Period as NaviPeriod};
use crate::period::{self, Date};
use crate::pyish;
use crate::rnelayout::Cond;
use serde_json::{json, Map, Value};

type R<T> = Result<T, ExportErr>;

fn text(v: Option<&Value>) -> String {
    pyish::text_or_empty(v)
}

/// 期間の数字だけの形（_period_digits。月度は YYYYMM、年月日は YYYYMMDD）。読めなければ None。
fn period_digits(p: Option<(&str, &str)>, unit: &str) -> Option<(String, String)> {
    let (from, to) = p?;
    let n = if unit == "month" { 6 } else { 8 };
    // Python の re.sub(r'\D', '', …) は、全角など Unicode の十進数字も残す（is_numeric は ² のような数字ではない数も含むが、DLL はそれを返さない）
    let digits = |s: &str| -> String { s.chars().filter(|c| c.is_numeric()).take(n).collect() };
    let (f, t) = (digits(from), digits(to));
    (f.chars().count() == n && t.chars().count() == n).then_some((f, t))
}

fn digits_json(d: &Option<(String, String)>) -> Value {
    match d {
        Some((f, t)) => json!([f, t]),
        None => Value::Null,
    }
}

/// 期間を読み戻して記録し、頼んだ期間と比べる（_period_readback）。
/// → 'match'／'unchanged'（変える前と同じまま）／'differs'／'unknown'（読めない）。before の段は '-'。
pub fn period_readback(
    spec: &mut Map<String, Value>,
    stage: &str,
    got: Option<&NaviPeriod>,
    line: &str,
    log: &mut Vec<String>,
) -> &'static str {
    let unit = text(spec.get("unit"));
    let (from_time, to_time) = (text(spec.get("from_time")), text(spec.get("to_time")));
    let want = period_digits(Some((&from_time, &to_time)), &unit);
    let have = period_digits(got.map(|g| (g.from.as_str(), g.to.as_str())), &unit);
    let verdict = if stage == "before" {
        spec.insert("_before".into(), digits_json(&have));
        "-"
    } else if have.is_none() {
        "unknown"
    } else if have == want {
        "match"
    } else if digits_json(&have) == spec.get("_before").cloned().unwrap_or(Value::Null) {
        "unchanged"
    } else {
        "differs"
    };
    log.push(format!(
        "PERIOD_READBACK line={} stage={stage} condition={} from={} to={} want={} verdict={verdict}",
        if line.is_empty() { "-" } else { line },
        got.map_or("-".to_string(), |g| g.condition.to_string()),
        got.map_or("-".to_string(), |g| g.from.clone()),
        got.map_or("-".to_string(), |g| g.to.clone()),
        want.as_ref().map_or(String::new(), |(f, t)| format!("{f}～{t}"))
    ));
    verdict
}

/// 条件欄の日付を読み戻した値を、頼んだ期間と比べる（navi_period.cond_readback）。→ 'match'／'differs'／'unknown'。
/// 日付として比べる（書き方の違い 2026/7/1 と 2026/07/01 は同じ）。
pub fn cond_readback_verdict(spec: &Map<String, Value>, got: Option<&Value>) -> &'static str {
    let Some(got) = got.filter(|g| !g.is_null()) else { return "unknown" };
    let date = |v: Option<&Value>| period::parse_date(&text(v));
    let want = (date(spec.get("lvalue")), date(spec.get("rvalue")));
    let have = (date(got.get("lvalue")), date(got.get("rvalue")));
    match text(spec.get("range")).as_str() {
        "from" => {
            if have.0.is_some() && have.0 == want.0 {
                "match"
            } else if text(got.get("lvalue")).is_empty() {
                "unknown"
            } else {
                "differs"
            }
        }
        "to" => {
            if have.1.is_some() && have.1 == want.1 {
                "match"
            } else if text(got.get("rvalue")).is_empty() {
                "unknown"
            } else {
                "differs"
            }
        }
        _ => {
            if have.0.is_none() && have.1.is_none() {
                "unknown"
            } else if have == want {
                "match"
            } else {
                "differs"
            }
        }
    }
}

/// 条件欄の日付を読み戻して記録し、頼んだ期間と比べる（_cond_readback）。
fn cond_readback(spec: &Map<String, Value>, stage: &str, got: Option<&Value>, line: &str, log: &mut Vec<String>) -> &'static str {
    let verdict = if stage == "before" { "-" } else { cond_readback_verdict(spec, got) };
    let field = |k: &str| got.and_then(|g| g.get(k)).map_or("-".to_string(), pyish::py_str);
    log.push(format!(
        "PERIOD_READBACK line={} stage={stage} target=cond condition={} range={} l={} r={} want={} verdict={verdict}",
        if line.is_empty() { "-" } else { line },
        field("condition"),
        field("range"),
        field("lvalue"),
        field("rvalue"),
        text(spec.get("summary"))
    ));
    verdict
}

/// 読み戻した期間が頼んだ期間と合わない（_period_not_confirmed）。止めずに、注意を記録して続ける。
fn period_not_confirmed(spec: &Map<String, Value>, line: &str, log: &mut Vec<String>) {
    log.push(format!(
        "PERIOD_NOT_CONFIRMED line={} 抽出期間を {} に変えられませんでした（止めずに続けます。出力の期間を確かめてください）",
        if line.is_empty() { "-" } else { line },
        text(spec.get("summary"))
    ));
}

/// 当てる先の条件欄の項目を、実行する RNE の条件欄から決める（navi_period.resolve_cond_item）。→ (項目名, 理由)。
/// 保存した名前は「前回選んだ物」として扱い、RNE を正とする。RNE を読めない（conds が None）ときだけ保存した名前をそのまま使う。
pub fn resolve_cond_item(saved: &str, conds: Option<&[Cond]>) -> (Option<String>, &'static str) {
    let saved = pyish::strip(saved);
    let Some(conds) = conds else {
        return (if saved.is_empty() { None } else { Some(saved.to_string()) }, if saved.is_empty() { "none" } else { "saved" });
    };
    if !saved.is_empty() && conds.iter().any(|c| c.name == saved) {
        return (Some(saved.to_string()), "saved");
    }
    let mut dates: Vec<&Cond> = conds.iter().filter(|c| c.date).collect();
    if dates.len() > 1 {
        let filled: Vec<&Cond> = dates.iter().copied().filter(|c| !pyish::strip(&c.value).is_empty() || c.range != 0).collect();
        if !filled.is_empty() {
            dates = filled;
        }
    }
    if dates.len() != 1 {
        return (None, if dates.is_empty() { "none" } else { "ambiguous" });
    }
    (Some(dates[0].name.clone()), if saved.is_empty() { "auto" } else { "replaced" })
}

fn today_of(now: chrono::NaiveDateTime) -> R<Date> {
    use chrono::Datelike;
    Date::new(i64::from(now.year()), now.month(), now.day()).ok_or(ExportErr::Unsure)
}

/// 期間を当てるときの周りの状況。
pub struct Ctx<'a> {
    /// 基準の日
    pub today: Date,
    /// 実行する RNE の条件欄（読めなければ None）
    pub conds: Option<&'a [Cond]>,
    /// ログに添える、どのラインか
    pub line: &'a str,
}

/// 条件欄の日付の項目へ、相対の期間を当てる（apply_cond_period。app.py 側）。
fn apply_cond_period(
    api: &Navi,
    h: i32,
    job: &Map<String, Value>,
    p: &period::Period,
    cx: &Ctx,
    log: &mut Vec<String>,
) -> R<Map<String, Value>> {
    let Ctx { today, conds, line } = *cx;
    let (item, why) = resolve_cond_item(&p.cond_item, conds);
    let Some(item) = item else {
        let rne = {
            let r = text(job.get("rne"));
            if pyish::truthy(job.get("rne").unwrap_or(&Value::Null)) {
                r
            } else {
                crate::paths::py_name(&text(job.get("rne_path")))
            }
        };
        let have = {
            let h: Vec<String> =
                conds.unwrap_or(&[]).iter().map(|x| format!("{}{}", x.name, if x.date { "（日付）" } else { "" })).collect();
            if h.is_empty() {
                "（項目なし）".to_string()
            } else {
                h.join("・")
            }
        };
        let head = format!(
            "{}{}",
            if p.cond_item.is_empty() { String::new() } else { format!("条件欄に「{}」がなく、", p.cond_item) },
            if why == "ambiguous" { "日付の項目を1つに絞れません" } else { "日付の項目がありません" }
        );
        return Err(ExportErr::Fail(format!(
            "抽出期間: この RNE（{rne}）の{head}。条件欄にある項目: {have}。対象の設定の「2 抽出期間」で当てる先を選んでください"
        )));
    };
    if why != "saved" {
        log.push(format!(
            "COND_PERIOD_ITEM line={} saved={} used={item} reason={why}",
            if line.is_empty() { "-" } else { line },
            if p.cond_item.is_empty() { "-" } else { &p.cond_item }
        ));
    }
    // DLL が今の条件を読めないときは、RNE に入っている日付の書き方を使う
    let fallback = conds.unwrap_or(&[]).iter().find(|x| x.name == item).map(|x| x.value.clone()).unwrap_or_default();
    let mut with_item = p.clone();
    with_item.cond_item = item.clone();
    let compute = |sample: &str| -> Map<String, Value> {
        let sample = if sample.is_empty() { fallback.as_str() } else { sample };
        period::compute(&with_item, today, sample).ok().flatten().unwrap_or_default()
    };
    let info = api.apply_cond_period(h, &item, &compute).map_err(|e| ExportErr::Fail(e.to_string()))?;
    let mut spec = info["spec"].as_object().cloned().unwrap_or_default();
    log.push(format!(
        "DYNAMIC_PERIOD line={} enabled=1 target=cond item={item} summary={}",
        if line.is_empty() { "-" } else { line },
        text(spec.get("summary"))
    ));
    spec.insert("target".into(), json!(item));
    spec.insert("h_item".into(), info["handle"].clone());
    spec.insert("label".into(), json!(item));
    cond_readback(&spec, "before", info.get("before").filter(|v| !v.is_null()), line, log);
    if cond_readback(&spec, "after", info.get("after").filter(|v| !v.is_null()), line, log) == "differs" {
        period_not_confirmed(&spec, line, log);
    }
    Ok(spec)
}

/// 期間を当てる・確かめ直す失敗を、ワーカーの失敗の文にする。
pub(crate) fn error_text(e: ExportErr) -> String {
    match e {
        ExportErr::Fail(m) => m,
        ExportErr::Unsure => "期間を当てられません".to_string(),
    }
}

/// 対象に相対期間が設定されていれば、開いたカタログへ当てる（apply_dynamic_period）。→ 当てた期間（実行の直前の確かめに使う）。無効なら None。
/// 期間が有効なのに当てられなかったとき（管理ポイントが無い・変更が断られた）は、誤った期間での公開を避けるため失敗にする。
/// conds は、実行する RNE の条件欄（読めなければ None）。today は、基準の日。
pub fn apply_dynamic_period(
    api: &Navi,
    h: i32,
    job: &Map<String, Value>,
    today: chrono::NaiveDateTime,
    conds: Option<&[Cond]>,
    line: &str,
    log: &mut Vec<String>,
) -> R<Option<Map<String, Value>>> {
    let raw = job.get("period").and_then(Value::as_object).cloned().unwrap_or_default();
    let p = period::normalize(&raw).map_err(|_| ExportErr::Unsure)?;
    if !p.enabled {
        return Ok(None);
    }
    let today = today_of(today)?;
    if p.target == "cond" {
        return apply_cond_period(api, h, job, &p, &Ctx { today, conds, line }, log).map(Some);
    }
    let Some(mut spec) = period::compute(&p, today, "").map_err(|_| ExportErr::Unsure)? else { return Ok(None) };
    let label = pyish::strip(&p.control_point).to_string();
    let condition = spec.get("condition").and_then(Value::as_i64).unwrap_or(0) as i32;
    let (from_time, to_time) = (text(spec.get("from_time")), text(spec.get("to_time")));
    let applied = api.apply_period(h, &label, condition, &from_time, &to_time).map_err(|e| ExportErr::Fail(e.to_string()))?;
    log.push(format!(
        "DYNAMIC_PERIOD line={} enabled=1 unit={} condition={condition} from={from_time} to={to_time} target={} summary={}",
        if line.is_empty() { "-" } else { line },
        text(spec.get("unit")),
        applied.label,
        text(spec.get("summary"))
    ));
    spec.insert("target".into(), json!(applied.label));
    spec.insert("h_cp".into(), json!(applied.handle));
    spec.insert("label".into(), json!(label));
    period_readback(&mut spec, "before", applied.before.as_ref(), line, log);
    if period_readback(&mut spec, "after", applied.after.as_ref(), line, log) == "unchanged" {
        period_not_confirmed(&spec, line, log);
    }
    Ok(Some(spec))
}

/// 実行の直前に、期間がまだ頼んだとおりかを読み戻して確かめる（ensure_period_before_execute）。
/// 値ごとの条件の付け替え（条件欄のキーを外す・表側のカテゴリを読み直す）のあとで期間が元に戻っていたら、もう一度当てて読み直す。
pub fn ensure_period_before_execute(api: &Navi, spec: Option<&mut Map<String, Value>>, line: &str, log: &mut Vec<String>) -> R<()> {
    let Some(spec) = spec else { return Ok(()) };
    let handle = |k: &str| spec.get(k).and_then(Value::as_i64).filter(|h| *h != 0).map(|h| h as i32);
    if text(spec.get("kind")) == "cond" {
        if let Some(h_item) = handle("h_item") {
            let got = api.get_condition_di(h_item).map(|c| c.to_json());
            if cond_readback(spec, "pre_execute", got.as_ref(), line, log) != "differs" {
                return Ok(());
            }
            api.change_cond_period(h_item, spec).map_err(|e| ExportErr::Fail(e.to_string()))?;
            let got = api.get_condition_di(h_item).map(|c| c.to_json());
            if cond_readback(spec, "reapplied", got.as_ref(), line, log) == "differs" {
                period_not_confirmed(spec, line, log);
            }
            return Ok(());
        }
    }
    let Some(h_cp) = handle("h_cp") else { return Ok(()) };
    let got = api.get_period(h_cp);
    let v = period_readback(spec, "pre_execute", got.as_ref(), line, log);
    if v == "match" || v == "unknown" {
        return Ok(());
    }
    let condition = spec.get("condition").and_then(Value::as_i64).unwrap_or(0) as i32;
    let (from_time, to_time) = (text(spec.get("from_time")), text(spec.get("to_time")));
    api.change_period(h_cp, condition, &from_time, &to_time, "").map_err(|e| ExportErr::Fail(e.to_string()))?;
    let got = api.get_period(h_cp);
    let v = period_readback(spec, "reapplied", got.as_ref(), line, log);
    if v != "match" && v != "unknown" {
        period_not_confirmed(spec, line, log);
    }
    Ok(())
}
