//! 調べものを裏で走らせる口（2.144.0）。lib/navi_web.py の start_inspect_task・start_inspect_all・get_inspect_task と、
//! app.py の inspect_tasks・inspect_task_seconds・inspect_task_percent・task_target に当たる。
//!
//!   POST /api/inspect-task/<kind>  … 中身を読む（read）・列の分け方（column）・行の分け方（row）・出てきた値を数える（variants）を 1 本、裏で始める
//!   POST /api/inspect-task/all     … read・column・row を続けて走らせ、この RNE の控えを保存する
//!   GET  /api/inspect-task/<kind>  … 進み具合（kind は上の 4 つと all）
//!
//! 調べる中身は、登録済みの口（/api/period-control-points・/api/column-plan・/api/row-split-plan・/api/variants/count）を、
//! この Core の表から呼んで得る。Python と同じで、ふるまいを二重に持たない。その口が「Rust では決められない」と Python へ回す形のときは、
//! 中身（Python）の同じ口へ本文ごと聞き直す（Core の `ask_peer_body`）。
//!
//! 状態（走っているか・進み・結果）は、この Core が持つ（Python のメモリの `inspect_tasks` に当たる）。
//! 裏の糸が Core を借りて動くので、Core が `bind` されていないとき（試験の一部）は、始める受け口を Python へ回す。
//! 始めるのを Python へ回した種類は、Python の状態を読む必要があるので、次に始めるまで読む受け口も Python へ回す。
//! `/api/background-tasks`（別の段で Rust へ移す）が「いま裏で走っている調べもの」を読めるよう、`running_entries` を出す。

use crate::config::{self, Pass};
use crate::http::{Ask, Reply};
use crate::rnemaster;
use crate::routes::Core;
use crate::{paths, pyish};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// (種類, 呼ぶ口の道筋, 見出し, 説明, 見込みの秒)。app.py の INSPECT_TASK_SPECS。並びは辞書の並び（裏の一覧の並び）。
const SPECS: [(&str, &str, &str, &str, f64); 4] = [
    ("read", "/api/period-control-points", "中身を読む", "RNEを開いて、管理ポイントとデータ項目を読んでいます", 22.0),
    ("column", "/api/column-plan", "列の分け方を探す", "列定義を用意して、分割できる列を判定しています", 8.0),
    ("row", "/api/row-split-plan", "行の分け方を探す", "RNEから、行を絞れる軸（管理ポイント）を読んでいます", 24.0),
    ("variants", "/api/variants/count", "出てきた値を数える", "条件の絞り込みを外して1回問い合わせ、値ごとの行数を数えています", 60.0),
];
/// 「RNEを調査」が続けて走らせる種類（INSPECT_ALL_ORDER）。
const ALL_ORDER: [&str; 3] = ["read", "column", "row"];
const ALL_TITLE: &str = "RNEを調査";
const ALL_DETAIL: &str = "中身・列・行をまとめて読み、この RNE の控えとして保存しています";

type Task = Map<String, Value>;

#[derive(Default)]
struct Inner {
    /// 種類ごとの状態（無ければ、まだ始めていない＝空の状態）
    tasks: HashMap<String, Task>,
    /// 種類ごとの直近の所要秒（見込みの分母にだけ使う）
    seconds: HashMap<String, f64>,
    /// 始めるのを Python へ回した種類（その状態は Python が持つ）
    python: HashSet<String>,
}

/// 調べものの状態（Core が持つ）。
#[derive(Default)]
pub struct State(Mutex<Inner>);

impl State {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

/// `round(x, n)`（n 桁へ、2 進の値そのものを丸める。Python と同じ）。
fn round(x: f64, digits: usize) -> f64 {
    format!("{x:.digits$}").parse().unwrap_or(x)
}

fn num(v: Option<&Value>) -> f64 {
    v.and_then(Value::as_f64).unwrap_or(0.0)
}

fn blank(kind: &str) -> Task {
    let mut m = Task::new();
    for (k, v) in [
        ("running", json!(false)),
        ("kind", json!(kind)),
        ("stage", json!("")),
        ("title", json!("")),
        ("job", json!("")),
        ("job_id", json!("")),
        ("rne", json!("")),
        ("started", json!(0.0)),
        ("elapsed", json!(0.0)),
        ("percent", json!(0.0)),
        ("result", Value::Null),
        ("error", json!("")),
        ("expected", json!(0.0)),
        ("measured", json!(false)),
    ] {
        m.insert(k.into(), v);
    }
    m
}

/// inspect_task_percent。実測できないので、経過時間と見込みから見当をつける。満杯にはしない（9 割で止める）。
fn percent(st: &Task) -> f64 {
    if !st.get("running").is_some_and(pyish::truthy) {
        return num(st.get("percent"));
    }
    let exp = num(st.get("expected"));
    let el = (now() - started_or_now(st)).max(0.0);
    round((if exp <= 0.0 { el / 30.0 * 90.0 } else { el / exp * 90.0 }).min(90.0), 1)
}

/// 始めた時刻（Python の `started or time.time()`）。
fn started_or_now(st: &Task) -> f64 {
    let s = num(st.get("started"));
    if s == 0.0 {
        now()
    } else {
        s
    }
}

fn text(v: Option<&Value>) -> String {
    pyish::text_or_empty(v)
}

fn is_task(kind: &str) -> bool {
    kind == "all" || SPECS.iter().any(|s| s.0 == kind)
}

/// いま裏で走っている調べもの（`/api/background-tasks` の `type: "inspect"` の要素。種類の並びは Python の辞書の並び）。
pub fn running_entries(core: &Core) -> Vec<Value> {
    let g = core.inspect.lock();
    SPECS
        .iter()
        .map(|s| s.0)
        .chain(std::iter::once("all"))
        .filter_map(|kind| g.tasks.get(kind))
        .filter(|st| st.get("running").is_some_and(pyish::truthy))
        .map(|st| {
            let title = text(st.get("title"));
            json!({"type": "inspect", "kind": text(st.get("kind")), "title": if title.is_empty() { "調べもの".to_string() } else { title },
                   "stage": text(st.get("stage")), "job": text(st.get("job")), "job_id": text(st.get("job_id")),
                   "rne": text(st.get("rne")), "percent": percent(st), "elapsed": round(now() - started_or_now(st), 1)})
        })
        .collect()
}

/// task_target。どの対象・どの RNE を調べているのかを、状態と一緒に持ち回る。→ (対象の id, 対象の名前, RNE の名前)
fn target(core: &Core, data: &Map<String, Value>) -> Result<(String, String, String), Pass> {
    let jid = text(data.get("job_id"));
    let mut name = text(data.get("job_name"));
    let mut rne = paths::py_name(&text(data.get("rne_path")));
    if !jid.is_empty() && (rne.is_empty() || name.is_empty()) {
        let cfg = config::read(core)?;
        let job = cfg.get("jobs").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_object).find(|j| {
            // Python の == は、字でない id は等しくならない
            j.get("id").and_then(Value::as_str) == Some(jid.as_str())
        });
        if let Some(job) = job {
            if rne.is_empty() {
                let r = text(job.get("rne"));
                rne = if r.is_empty() { paths::py_name(&text(job.get("rne_path"))) } else { r };
            }
            if name.is_empty() {
                name = text(job.get("name"));
            }
        }
    }
    Ok((jid, name, rne))
}

/// 調べもの 1 件を、登録済みの口で走らせる。口が Python へ回すと決めたら、中身（Python）の同じ口へ聞く。→ 答えの辞書
fn run_inner(core: &Core, path: &str, body: &[u8]) -> Task {
    let ask = Ask { method: "POST", path, query: "", headers: vec![("Content-Type".into(), "application/json".into())], body };
    let out = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| core.route(&ask))) {
        Ok(Ok(r)) => serde_json::from_slice::<Value>(&r.body).ok(),
        Ok(Err(_)) => core.ask_peer_body("POST", path, body),
        Err(_) => return err_task("内部のエラーで調べられませんでした"),
    };
    match out {
        Some(Value::Object(m)) => m,
        Some(_) => Task::new(),
        None => err_task("応答がありませんでした"),
    }
}

fn err_task(msg: &str) -> Task {
    let mut m = Task::new();
    m.insert("ok".into(), json!(false));
    m.insert("error".into(), json!(msg));
    m
}

fn ok_of(out: &Task) -> bool {
    out.get("ok").is_some_and(pyish::truthy)
}

/// 本文を辞書で読む。辞書でない真の値（Python は落ちる形）は Err(Pass)、読めない本文は 400。
fn data_of(ask: &Ask) -> Result<Map<String, Value>, Reply> {
    match ask.json_or_empty()? {
        Value::Object(m) => Ok(m),
        _ => Err(Reply::pass()),
    }
}

/// 同じ種類が走っていれば、断りの答え。
fn busy(core: &Core, kind: &str, title: &str) -> Option<Reply> {
    core.inspect.lock().tasks.get(kind).is_some_and(|st| st.get("running").is_some_and(pyish::truthy)).then(|| {
        Reply::json(200, &json!({"ok": false, "error": format!("「{title}」はすでに実行中です。終わるまでお待ちください"), "busy": true}))
    })
}

fn started_reply(title: &str, detail: &str) -> Reply {
    Reply::json(200, &json!({"ok": true, "started": true, "title": title, "stage": detail}))
}

/// 始める。状態を「走っている」にして返す。→ 見込みと、実測があるか
fn begin(core: &Core, kind: &str, title: &str, detail: &str, default_secs: f64, who: (String, String, String), steps: bool) -> (f64, bool) {
    let mut g = core.inspect.lock();
    let known = g.seconds.get(kind).copied().filter(|s| *s != 0.0);
    let expected = known.unwrap_or(default_secs);
    let measured = g.seconds.contains_key(kind);
    let mut st = blank(kind);
    for (k, v) in [
        ("running", json!(true)),
        ("title", json!(title)),
        ("stage", json!(detail)),
        ("started", json!(now())),
        ("job", json!(who.1)),
        ("job_id", json!(who.0)),
        ("rne", json!(who.2)),
        ("expected", json!(expected)),
        ("measured", json!(measured)),
    ] {
        st.insert(k.into(), v);
    }
    if steps {
        st.insert("steps".into(), json!([]));
    }
    g.tasks.insert(kind.into(), st);
    g.python.remove(kind);
    (expected, measured)
}

fn update(core: &Core, kind: &str, kv: Vec<(&str, Value)>) {
    let mut g = core.inspect.lock();
    if let Some(st) = g.tasks.get_mut(kind) {
        for (k, v) in kv {
            st.insert(k.into(), v);
        }
    }
}

fn estimate_note(measured: bool) -> &'static str {
    if measured {
        ""
    } else {
        "（まだ実測がないので目安）"
    }
}

/// 始める受け口に共通の前置き。→ 本文の辞書。Err は、そのまま返す答え（Pass は Python へ回す）
fn prelude(core: &Core, ask: &Ask, kind: &str, title: &str) -> Result<Map<String, Value>, Reply> {
    // 裏の糸が Core を借りるので、借りられないとき（試験の一部）は Python へ回し、その種類は Python の状態を読む
    if core.me().is_none() {
        core.inspect.lock().python.insert(kind.into());
        return Err(Reply::pass());
    }
    let data = data_of(ask).inspect_err(|r| {
        if r.status == 0 {
            core.inspect.lock().python.insert(kind.into());
        }
    })?;
    if let Some(r) = busy(core, kind, title) {
        return Err(r);
    }
    Ok(data)
}

/// 走っているあいだに割り込めない種類を Python へ回すとき、その種類の状態は Python が持つ。
fn to_python(core: &Core, kind: &str) -> Reply {
    core.inspect.lock().python.insert(kind.into());
    Reply::pass()
}

/// POST /api/inspect-task/<kind>
pub(crate) fn post_kind(core: &Core, ask: &Ask, params: &[String]) -> Reply {
    let kind = params.first().map(String::as_str).unwrap_or("");
    let Some(&(_, path, title, detail, default_secs)) = SPECS.iter().find(|s| s.0 == kind) else {
        return Reply::json(200, &json!({"ok": false, "error": format!("知らない調べもの: {kind}")}));
    };
    let data = match prelude(core, ask, kind, title) {
        Ok(d) => d,
        Err(r) => return r,
    };
    let Ok(who) = target(core, &data) else { return to_python(core, kind) };
    // 目印を調べてから始めるまでのあいだに、別の問い合わせが始めていたら断る
    if let Some(r) = busy(core, kind, title) {
        return r;
    }
    let (expected, measured) = begin(core, kind, title, detail, default_secs, who, false);
    let body = serde_json::to_vec(&Value::Object(data)).unwrap_or_default();
    let Some(me) = core.me() else { return to_python(core, kind) };
    let kind_s = kind.to_string();
    std::thread::spawn(move || {
        let t = Instant::now();
        let out = run_inner(&me, path, &body);
        let el = t.elapsed().as_secs_f64();
        let ok = ok_of(&out);
        let error = if ok { String::new() } else { text(out.get("error")) };
        let ok_text = out.get("ok").map_or("None".to_string(), pyish::py_str);
        {
            let mut g = me.inspect.lock();
            g.seconds.insert(kind_s.clone(), round(el, 2));
        }
        update(
            &me,
            &kind_s,
            vec![
                ("running", json!(false)),
                ("stage", json!("完了")),
                ("percent", json!(100.0)),
                ("result", Value::Object(out)),
                ("elapsed", json!(round(el, 1))),
                ("error", json!(error)),
            ],
        );
        me.log(&format!("INSPECT_TASK kind={kind_s} title={title} ok={ok_text} elapsed={el:.2}s"));
    });
    core.log(&format!("INSPECT_TASK_START kind={kind} title={title} 見込み={expected:.0}秒{}", estimate_note(measured)));
    started_reply(title, detail)
}

/// POST /api/inspect-task/all
pub(crate) fn post_all(core: &Core, ask: &Ask, _: &[String]) -> Reply {
    let kind = "all";
    let expected_default: f64 = ALL_ORDER.iter().filter_map(|k| SPECS.iter().find(|s| s.0 == *k)).map(|s| s.4).sum();
    let data = match prelude(core, ask, kind, ALL_TITLE) {
        Ok(d) => d,
        Err(r) => return r,
    };
    let Ok(who) = target(core, &data) else { return to_python(core, kind) };
    if let Some(r) = busy(core, kind, ALL_TITLE) {
        return r;
    }
    let (expected, measured) = begin(core, kind, ALL_TITLE, ALL_DETAIL, expected_default, who, true);
    let Some(me) = core.me() else { return to_python(core, kind) };
    let job_name = data.get("job_name").map_or("None".to_string(), pyish::py_str);
    std::thread::spawn(move || all_worker(&me, data));
    core.log(&format!("INSPECT_ALL_START job={job_name} 見込み={expected:.0}秒{}", estimate_note(measured)));
    started_reply(ALL_TITLE, ALL_DETAIL)
}

/// 「RNEを調査」の本体（start_inspect_all の worker）。途中で 1 つ落ちても、残りは続ける。
fn all_worker(me: &Core, data: Map<String, Value>) {
    let t = Instant::now();
    let body = serde_json::to_vec(&Value::Object(data.clone())).unwrap_or_default();
    let (mut steps, mut parts, mut err): (Vec<Value>, HashMap<&str, Task>, String) = (vec![], HashMap::new(), String::new());
    for (i, kind) in ALL_ORDER.iter().enumerate() {
        let n = i + 1;
        let Some(&(_, path, ktitle, kdetail, _)) = SPECS.iter().find(|s| s.0 == *kind) else { continue };
        update(me, "all", vec![("stage", json!(format!("{n}/{} {ktitle}: {kdetail}", ALL_ORDER.len()))), ("steps", json!(steps))]);
        let kt = Instant::now();
        let out = run_inner(me, path, &body);
        let el = kt.elapsed().as_secs_f64();
        me.inspect.lock().seconds.insert((*kind).to_string(), round(el, 2));
        let ok = ok_of(&out);
        steps.push(json!({"kind": kind, "title": ktitle, "ok": ok,
                          "error": if ok { String::new() } else { text(out.get("error")) }, "elapsed": round(el, 1)}));
        me.log(&format!(
            "INSPECT_ALL_STEP {n}/{} kind={kind} title={ktitle} ok={} elapsed={el:.2}s",
            ALL_ORDER.len(),
            out.get("ok").map_or("None".to_string(), pyish::py_str)
        ));
        if !ok && err.is_empty() {
            let e = text(out.get("error"));
            err = format!("{ktitle}: {}", if e.is_empty() { "失敗しました".to_string() } else { e });
        }
        parts.insert(kind, out);
        update(me, "all", vec![("steps", json!(steps))]);
    }
    let el = t.elapsed().as_secs_f64();
    me.inspect.lock().seconds.insert("all".into(), round(el, 2));
    let ok_all = steps.iter().all(|s| s["ok"].as_bool() == Some(true));
    let part = |k: &str| parts.get(k).map_or(Value::Null, |m| Value::Object(m.clone()));
    let mut out = json!({"ok": ok_all, "error": if ok_all { String::new() } else { err.clone() }, "steps": steps,
                         "read": part("read"), "column": part("column"), "row": part("row")});
    // 何が控えとして残ったかを、そのまま画面へ返せる形にする
    if let Some(master) = master_of(me, &data) {
        out["master"] = master;
    }
    let error = out["error"].clone();
    update(
        me,
        "all",
        vec![
            ("running", json!(false)),
            ("stage", json!("完了")),
            ("percent", json!(100.0)),
            ("result", out),
            ("elapsed", json!(round(el, 1))),
            ("error", error),
            ("steps", json!(steps)),
        ],
    );
    let list: Vec<String> = steps
        .iter()
        .map(|s| {
            format!(
                "{}={}({}s)",
                text(s.get("title")),
                if s["ok"].as_bool() == Some(true) { "OK" } else { "NG" },
                py_float(s.get("elapsed"))
            )
        })
        .collect();
    me.log(&format!(
        "INSPECT_ALL job={} ok={} elapsed={el:.2}s 内訳={}",
        data.get("job_name").map_or("None".to_string(), pyish::py_str),
        if ok_all { "True" } else { "False" },
        list.join(" / ")
    ));
}

/// Python の float の字（1.0 は "1.0"）。
fn py_float(v: Option<&Value>) -> String {
    v.map_or("None".to_string(), pyish::py_str)
}

/// この RNE の控えの一式（rne_master_view）。対象が決まらない・読めないときは None（Python は例外を記録して master を付けない）。
fn master_of(me: &Core, data: &Map<String, Value>) -> Option<Value> {
    let read = config::read_with(me, |cfg, conn| {
        let Some(job) = rnemaster::pick_job(cfg, data)? else { return Ok(None) };
        Ok(Some(rnemaster::master_view(me, conn, &job, cfg)?))
    });
    match read {
        Ok((_, view)) => view,
        // Rust では決められない形は、中身（Python）の同じ答えから取る
        Err(Pass) => {
            let body = serde_json::to_vec(&json!({"job_id": data.get("job_id").cloned().unwrap_or(Value::Null)})).ok()?;
            me.ask_peer_body("POST", "/api/rne-master", &body)?.get("master").cloned()
        }
    }
}

/// GET /api/inspect-task/<kind>
pub(crate) fn get_kind(core: &Core, _: &Ask, params: &[String]) -> Reply {
    let kind = params.first().map(String::as_str).unwrap_or("");
    if !is_task(kind) {
        return Reply::json(200, &json!({"ok": false, "error": format!("知らない調べもの: {kind}")}));
    }
    let g = core.inspect.lock();
    let running = g.tasks.get(kind).is_some_and(|st| st.get("running").is_some_and(pyish::truthy));
    // 始めるのを Python へ回した種類は、Python が状態を持つ
    if g.python.contains(kind) && !running {
        return Reply::pass();
    }
    let mut st = g.tasks.get(kind).cloned().unwrap_or_else(|| blank(kind));
    drop(g);
    if st.get("running").is_some_and(pyish::truthy) {
        st.insert("elapsed".into(), json!(round(now() - started_or_now(&st), 1)));
        let p = percent(&st);
        st.insert("percent".into(), json!(p));
    }
    st.insert("ok".into(), json!(true));
    Reply::json(200, &Value::Object(st))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask<'a>(method: &'a str, path: &'a str, body: &'a [u8]) -> Ask<'a> {
        Ask { method, path, query: "", headers: vec![("Content-Type".into(), "application/json".into())], body }
    }

    #[test]
    fn python_rounding() {
        assert_eq!(round(0.25, 1), 0.2, "2 進の値そのものを丸める（Python と同じ）");
        assert_eq!(round(1.25, 1), 1.2);
        assert_eq!(round(0.35, 1), 0.3);
        assert_eq!(round(12.3456, 2), 12.35);
    }

    #[test]
    fn percent_stops_at_ninety() {
        let mut st = blank("read");
        assert_eq!(percent(&st), 0.0);
        st.insert("running".into(), json!(true));
        st.insert("started".into(), json!(now() - 1000.0));
        st.insert("expected".into(), json!(10.0));
        assert_eq!(percent(&st), 90.0);
        st.insert("expected".into(), json!(0.0));
        assert_eq!(percent(&st), 90.0, "見込みが無くても 30 秒で 9 割");
        st.insert("started".into(), json!(now()));
        assert!(percent(&st) < 1.0);
        st.insert("running".into(), json!(false));
        st.insert("percent".into(), json!(100.0));
        assert_eq!(percent(&st), 100.0);
    }

    fn core() -> Core {
        Core::with_program(std::path::Path::new("."))
    }

    fn body(r: &Reply) -> Value {
        serde_json::from_slice(&r.body).unwrap()
    }

    #[test]
    fn unknown_kind_and_idle_state() {
        let c = core();
        let v = body(&get_kind(&c, &ask("GET", "/", b""), &["zzz".into()]));
        assert_eq!(v, json!({"ok": false, "error": "知らない調べもの: zzz"}));
        let v = body(&post_kind(&c, &ask("POST", "/", b"{}"), &["zzz".into()]));
        assert_eq!(v["error"], "知らない調べもの: zzz");
        let v = body(&get_kind(&c, &ask("GET", "/", b""), &["all".into()]));
        assert_eq!(
            (v["ok"].clone(), v["running"].clone(), v["kind"].clone(), v["percent"].clone()),
            (json!(true), json!(false), json!("all"), json!(0.0))
        );
    }

    #[test]
    fn running_entries_follow_python_order() {
        let c = Core::new();
        for (k, running) in [("all", true), ("row", true), ("read", false), ("variants", true)] {
            let mut st = blank(k);
            st.insert("running".into(), json!(running));
            st.insert("title".into(), json!(format!("t-{k}")));
            st.insert("started".into(), json!(now()));
            c.inspect.lock().tasks.insert(k.into(), st);
        }
        let kinds: Vec<String> = running_entries(&c).iter().map(|e| e["kind"].as_str().unwrap().to_string()).collect();
        assert_eq!(kinds, ["row", "variants", "all"]);
        assert_eq!(running_entries(&c)[0]["type"], "inspect");
    }

    #[test]
    fn unbound_core_passes_the_start_to_python_and_then_reads_from_python() {
        let c = core();
        assert_eq!(post_kind(&c, &ask("POST", "/", b"{}"), &["read".into()]).status, 0, "自分を借りられない Core は始めない");
        assert_eq!(
            get_kind(&c, &ask("GET", "/", b""), &["read".into()]).status,
            0,
            "Python が始めたかもしれない種類は、Python の状態を読む"
        );
        assert_eq!(get_kind(&c, &ask("GET", "/", b""), &["column".into()]).status, 200, "始めていない種類は、空の状態を Rust が答える");
    }

    #[test]
    fn a_running_task_refuses_a_second_start() {
        let c = std::sync::Arc::new(core());
        c.bind();
        for (kind, title, post) in [("read", "中身を読む", post_kind as fn(&Core, &Ask, &[String]) -> Reply), ("all", ALL_TITLE, post_all)]
        {
            let mut st = blank(kind);
            st.insert("running".into(), json!(true));
            c.inspect.lock().tasks.insert(kind.into(), st);
            let r = post(&c, &ask("POST", "/", b"{}"), &[kind.to_string()]);
            let v = body(&r);
            assert_eq!(v, json!({"ok": false, "busy": true, "error": format!("「{title}」はすでに実行中です。終わるまでお待ちください")}));
            let g = body(&get_kind(&c, &ask("GET", "/", b""), &[kind.to_string()]));
            assert_eq!((g["running"].clone(), g["ok"].clone()), (json!(true), json!(true)));
            assert!(g["percent"].as_f64().unwrap() < 1.0);
        }
        assert_eq!(post_kind(&c, &ask("POST", "/", b"not json"), &["read".into()]).status, 400);
        assert_eq!(post_kind(&c, &ask("POST", "/", b"[1]"), &["column".into()]).status, 0, "辞書でない本文は Python が答える");
    }
}
