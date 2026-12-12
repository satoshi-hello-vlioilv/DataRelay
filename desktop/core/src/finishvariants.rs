//! まとめて受け取った中間 CSV を値ごとに分け、値ごとに 変換 → 公開 する（app.py の _finish_variants。段 N4-18）。
//!
//! 1 つの値が失敗しても残りは出す。値ごとの仕事は variantfile.rs、同時にいくつ進めるかは `file_lines`。
//! 進み具合は「ファイル k/N 済」で出す（途中の値で「完了」「失敗」を出すと、一覧の行がそこで終わったことになる）。
//! 出てきた値すべて（ov.all）のときは、分けたあとで出てきた値から出し先を決める（それまで値の数は分からない）。
//! 変換は番の鍵（gates.rs の TurnGate）で値の並びの順に 1 本ずつ、共有を触るところは ShareGate で同時に限りまでにする。
use crate::gates::{ShareGate, TurnGate};
use crate::routes::Core;
use crate::variantfile::{self, Input};
use crate::variantsroutes::MAX_FOUND;
use crate::variantsrun::{variant_item, variant_state, variants_result, LineUpdate};
use crate::{pyish, variants, variantsplit};
use serde_json::{json, Map, Value};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Instant;

/// 受け取ったあと、値ごとの 変換 → 公開 を同時にいくつ進めるかの上限（VARIANT_FILE_THREADS）。
pub const FILE_THREADS: usize = 32;

/// 同時にいくつ進めるか（値の数と FILE_THREADS の小さいほう）。
pub fn file_lines(n: usize) -> usize {
    n.clamp(1, FILE_THREADS)
}

/// 値ごとのファイルを作る段の進み具合（_variant_percent）。変換と公開の帯（80〜100%）を値の数で等分する。
pub fn variant_percent(done: f64, n: usize) -> f64 {
    let (lo, hi) = (80.0, 100.0);
    ((lo + (hi - lo) * (done.clamp(0.0, n as f64) / n.max(1) as f64)) * 10.0).round() / 10.0
}

/// 値の公開で、共有を触るところを同時にいくつまでにするか（_variant_share_limit）。この対象に回せるライン数まで。
pub fn share_limit(job: &Map<String, Value>) -> usize {
    job.get("_split_budget").filter(|v| pyish::truthy(v)).and_then(Value::as_i64).unwrap_or(1).max(1) as usize
}

#[derive(Clone)]
enum Slot {
    Wait,
    Frac(f64),
    Done(Map<String, Value>),
}

/// 値ごとの様子（一覧の行と進捗の窓の区切りバーが読む）。
fn items(values: &[String], slots: &[Slot]) -> Vec<Value> {
    values
        .iter()
        .zip(slots)
        .map(|(v, s)| match s {
            Slot::Wait => variant_item(v, "wait", 0.0, None, ""),
            Slot::Frac(x) => variant_item(v, "run", x * 100.0, None, ""),
            Slot::Done(r) => {
                let ok = r.get("ok").is_some_and(pyish::truthy);
                variant_item(
                    &pyish::text_or_empty(r.get("value")),
                    if ok { "ok" } else { "ng" },
                    100.0,
                    r.get("rows").and_then(Value::as_i64),
                    &pyish::text_or_empty(r.get("error")),
                )
            }
        })
        .collect()
}

fn done_count(slots: &[Slot]) -> f64 {
    slots
        .iter()
        .map(|s| match s {
            Slot::Wait => 0.0,
            Slot::Frac(x) => *x,
            Slot::Done(_) => 1.0,
        })
        .sum()
}

fn cut(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// 値ごとの「1回ぶんの対象」（variant_jobs の戻り）。
pub fn one_jobs(j: &Map<String, Value>, made: Vec<variants::OneJob>) -> Vec<Map<String, Value>> {
    made.into_iter()
        .map(|o| {
            let mut one = j.clone();
            for (k, v) in [
                ("naming_mode", json!("fixed")),
                ("output_pattern", json!("")),
                ("output_file", json!(o.file)),
                ("output_folder", json!(o.folder)),
                ("variants", json!({})),
                ("_variant_value", json!(o.value)),
            ] {
                one.insert(k.into(), v);
            }
            one
        })
        .collect()
}

/// 呼ぶ側が渡すもの。
pub struct Env<'a> {
    pub core: &'a Core,
    /// 対象（`_cond_override`・`_variant_parts` を持つ）
    pub job: &'a Map<String, Value>,
    pub cfg: &'a Map<String, Value>,
    pub intermediate: &'a Path,
    pub backup: &'a Path,
    pub local_export: &'a Path,
    pub stamp: &'a str,
    pub fmt: &'a str,
    pub expected_cols: i64,
    pub job_started: Instant,
    pub line_name: &'a str,
    pub rp: &'a str,
    pub metrics: &'a Map<String, Value>,
    pub now: chrono::NaiveDateTime,
    pub timing: crate::publish::Timing,
}

/// 値ごとに分けて、変換 → 公開 する。失敗は理由の文（Python が投げる例外の文）。Err(None) は Python へ回す。
pub fn finish_variants(
    env: &Env,
    note: &mut Map<String, Value>,
    line: &(dyn Fn(&LineUpdate) + Sync),
    log: &mut Vec<String>,
) -> Result<Map<String, Value>, Option<String>> {
    let j = env.job;
    if j.get("post").is_some_and(|p| p.as_object().is_some_and(|m| !m.is_empty()))
        || crate::naming::job_extra_formats(j).is_none_or(|e| !e.is_empty())
    {
        return Err(None);
    }
    let ov = j.get("_cond_override").and_then(Value::as_object).cloned().unwrap_or_default();
    let mut parts: Vec<Map<String, Value>> = j
        .get("_variant_parts")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|x| x.as_object().cloned()).collect())
        .unwrap_or_default();
    let every = ov.get("all").is_some_and(pyish::truthy);
    let item = pyish::text_or_empty(ov.get("item"));
    let strings = |v: Option<&Value>| -> Vec<String> {
        v.and_then(Value::as_array).map(|a| a.iter().map(pyish::py_str).collect()).unwrap_or_default()
    };
    let mut values = strings(ov.get("values"));
    let rne_keys = strings(ov.get("rne_keys"));
    let name = pyish::text_or_empty(j.get("name"));
    let jid = pyish::text_or_empty(j.get("id"));
    let share = ShareGate::new(share_limit(j));
    let turns = TurnGate::new();
    let slots: Mutex<Vec<Slot>> = Mutex::new(vec![Slot::Wait; parts.len()]);
    let names =
        |parts: &[Map<String, Value>]| -> Vec<String> { parts.iter().map(|p| pyish::text_or_empty(p.get("_variant_value"))).collect() };
    let push = |detail: String, state: Option<String>, pct: f64, vs: Vec<Value>, phase: &str| {
        let st = state.unwrap_or_else(|| variant_state(&vs));
        line(&LineUpdate { state: &st, percent: pct, phase: Some(phase), detail: &detail, elapsed: None, variants: vs });
    };
    let _ = (&name, &jid);
    push(
        if every {
            format!("{item} の出てきた値ごとに分けています")
        } else {
            format!("{item} で {}ファイルに分けています", parts.len())
        },
        Some("値ごとに分ける".into()),
        variant_percent(0.0, parts.len()),
        items(&names(&parts), &slots.lock().unwrap()),
        "convert",
    );
    let split_dir = env.local_export.join(format!("split_{}", env.stamp));
    let result = (|| -> Result<Vec<Map<String, Value>>, Option<String>> {
        let sp = variantsplit::split_csv(env.intermediate, &item, if every { None } else { Some(&values) }, &split_dir, MAX_FOUND)
            .map_err(Some)?;
        if sp.missing_column {
            return Err(Some(format!(
                "出力に「{item}」の列が無いため、値ごとに分けられません。RNE の表側かデータに「{item}」を置いてください"
            )));
        }
        if !variantsplit::relaxed(&sp.found, &rne_keys, &values, every) {
            if !every {
                let tried = pyish::text_or_empty(note.get("relax"));
                return Err(Some(format!(
                    "RNE の条件（{item} = {}）を外せず、ほかの値の行を受け取れませんでした（試した形: {}）。0件のファイルは出していません",
                    rne_keys.join("・"),
                    if tried.is_empty() { "-" } else { &tried }
                )));
            }
            // 出てきた値すべてでは、本当にキーの値しか無いのかもしれない。0 件のファイルは作らないので止めず、知らせる
            note.insert(
                "relax_unsure".into(),
                json!(format!("RNE の条件のキー（{}）の値しか出てきませんでした。条件を外せていないかもしれません", rne_keys.join("・"))),
            );
        }
        if sp.blank != 0 {
            note.insert("blank".into(), json!(sp.blank));
        }
        let mut cols_ov = ov.clone();
        if every {
            if sp.found.is_empty() {
                return Err(Some(format!(
                    "「{item}」の値が1つも出てきませんでした（{}行）。ファイルは作っていません",
                    crate::variantsplit::group3(sp.rows)
                )));
            }
            let made =
                variants::variant_jobs(env.core, j, env.cfg, env.now, &sp.found).map_err(|_| None)?.map_err(|e| Some(format!("{e:?}")))?;
            parts = one_jobs(j, made);
            values = sp.found.clone();
            cols_ov.insert("values".into(), json!(values));
            *slots.lock().unwrap() = vec![Slot::Wait; parts.len()];
        }
        let n = parts.len();
        let width = file_lines(n);
        let outside: Vec<&String> = sp.found.iter().filter(|x| !strings(cols_ov.get("values")).contains(x)).take(10).collect();
        log.push(format!(
            "VARIANT_SPLIT line={} job={name} rows={} found={} per_value={} outside={} lines={width} share_limit={}",
            env.line_name,
            sp.rows,
            pyish::py_str(&json!(sp.found.iter().take(20).collect::<Vec<_>>())),
            pyish::py_str(&Value::Object(sp.parts.iter().map(|p| (p.value.clone(), json!(p.rows))).collect())),
            pyish::py_str(&json!(outside)),
            share.limit
        ));
        let vnames = names(&parts);
        let stages: Mutex<Vec<String>> = Mutex::new(vec![String::new(); n]);
        let logs: Mutex<Vec<String>> = Mutex::new(Vec::new());
        let breakdown = |last: &str, slots: &[Slot], stages: &[String]| -> String {
            let count = |set: &[&str]| stages.iter().filter(|x| set.contains(&x.as_str())).count();
            let waiting = slots.iter().zip(stages).filter(|(x, st)| matches!(x, Slot::Wait) && ["", "scan"].contains(&st.as_str())).count();
            let scanning = share.scanning();
            let mut parts_: Vec<String> = Vec::new();
            for (k, v) in [
                ("保留の確認", scanning),
                ("後処理中", count(&["post"])),
                ("変換中", count(&["convert"])),
                ("変換待ち", count(&["convert_start"])),
                ("公開中", count(&["publish", "extras"])),
                ("待ち", waiting.saturating_sub(scanning)),
            ] {
                if v > 0 {
                    parts_.push(format!("{k} {v}"));
                }
            }
            let publishing = count(&["publish", "extras"]) > 0;
            if publishing || share.inside() > 0 {
                parts_.push(format!("共有 {}/{}", share.inside(), share.limit));
            }
            parts_.push(last.to_string());
            parts_.join(" · ")
        };
        let one_file = |k: usize| {
            let one = &parts[k];
            let value = vnames[k].clone();
            let part = sp.parts.iter().find(|p| p.value == value);
            let (prow, ppath) = part.map_or((0, std::path::PathBuf::new()), |p| (p.rows, p.path.clone()));
            let turn = turns.turn(k);
            let report = |stage: &str| {
                let label = match stage {
                    "scan" => "保留の確認",
                    "post" => "後処理",
                    "convert_start" => {
                        if width > 1 {
                            "変換待ち"
                        } else {
                            "変換・検証"
                        }
                    }
                    "convert" => "変換",
                    "unchanged" => "前回と同じ",
                    "publish" => "公開",
                    "extras" => "同時出力",
                    s => s,
                };
                let frac = match stage {
                    "scan" => 0.05,
                    "post" => 0.08,
                    "convert_start" => 0.1,
                    "convert" => 0.3,
                    "unchanged" => 0.9,
                    "publish" => 0.6,
                    "extras" => 0.8,
                    _ => 0.5,
                };
                let mut sl = slots.lock().unwrap();
                let mut st = stages.lock().unwrap();
                // 同時に作るとき、変換の順番を待っている値（保留の確認・変換待ち）は区切りバーでは待ちのまま。変換に入ってから作成中
                if width <= 1 || !["scan", "convert_start"].contains(&stage) {
                    sl[k] = Slot::Frac(frac);
                }
                st[k] = stage.to_string();
                let now = items(&vnames, &sl);
                let detail = if width <= 1 {
                    format!("{value} · {label} · {}件", variantsplit::group3(prow))
                } else {
                    breakdown(&format!("{value} {label}"), &sl, &st)
                };
                push(
                    cut(&detail, 160),
                    None,
                    variant_percent(done_count(&sl), n),
                    now,
                    if ["publish", "extras"].contains(&stage) { "publish" } else { "convert" },
                );
            };
            let inp = Input {
                core: env.core,
                one,
                cfg: env.cfg,
                part_path: &ppath,
                part_rows: prow,
                backup: env.backup,
                local_export: env.local_export,
                stamp: env.stamp,
                expected_cols: env.expected_cols,
                line: env.line_name,
                now: env.now,
                timing: env.timing.clone(),
            };
            let mut mine = Vec::new();
            let r = variantfile::variant_file(&inp, &report, &turn, &share, &mut mine).unwrap_or_default();
            turns.done(k); // 変換に入らずに済んだ値も、番を返す
            let ok = r.get("ok").is_some_and(pyish::truthy);
            let rows = r.get("rows").and_then(Value::as_i64).unwrap_or(0);
            {
                let mut sl = slots.lock().unwrap();
                let mut st = stages.lock().unwrap();
                sl[k] = Slot::Done(r.clone());
                st[k] = String::new();
                let now = items(&vnames, &sl);
                let word = if ok { "済" } else { "失敗" };
                let detail = if width <= 1 {
                    format!("{value} · {word} · {}件", variantsplit::group3(rows))
                } else {
                    breakdown(&format!("{value} {word}"), &sl, &st)
                };
                push(cut(&detail, 160), None, variant_percent(done_count(&sl), n), now, "publish");
            }
            mine.push(format!(
                "VARIANT_RESULT line={} job={name} value={value} ok={} rows={rows} error={}",
                env.line_name,
                if ok { "True" } else { "False" },
                pyish::text_or_empty(r.get("error"))
            ));
            logs.lock().unwrap().extend(mine);
        };
        if width <= 1 {
            for k in 0..n {
                one_file(k);
            }
        } else {
            // 公開の待ち（目印のあとの猶予・共有への複写）は CPU を使わないので、スレッドで重ねる。ファイル名・置き場・控えは値ごとに別
            let next = AtomicUsize::new(0);
            std::thread::scope(|s| {
                for _ in 0..width {
                    s.spawn(|| loop {
                        let k = next.fetch_add(1, Ordering::SeqCst);
                        if k >= n {
                            break;
                        }
                        one_file(k);
                    });
                }
            });
        }
        log.extend(logs.into_inner().unwrap_or_default());
        let done: Vec<Map<String, Value>> = slots
            .lock()
            .unwrap()
            .iter()
            .map(|s| match s {
                Slot::Done(r) => r.clone(),
                _ => Map::new(),
            })
            .collect();
        Ok(done)
    })();
    let _ = std::fs::remove_dir_all(&split_dir);
    let results = result?;
    let width = file_lines(results.len());
    let mut metrics = env.metrics.clone();
    metrics.insert("variant_method".into(), json!("combined"));
    metrics.insert("variant_lines".into(), json!(width));
    metrics.insert("variant_share_limit".into(), json!(share.limit));
    let rs: Vec<Value> = results.into_iter().map(Value::Object).collect();
    Ok(variants_result(j, &rs, note, env.rp, env.fmt, env.expected_cols, env.job_started.elapsed().as_secs_f64(), line, &metrics))
}
