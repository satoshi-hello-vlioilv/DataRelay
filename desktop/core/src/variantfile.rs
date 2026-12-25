//! 値 1 つぶんの 変換 → 公開（app.py の _variant_file。段 N4-16）。
//!
//! 失敗しても投げず、結果に書いて返す（残りの値は続ける）。分けた中間 CSV は、終わったら消す。
//! 後処理・同時出力は、仕上げ（finish）が値ごとのファイルに当てる。同時出力の形式を決められない対象だけ `Err(Pass)`。
//! 値ごとに同時に作るとき、変換は番の鍵（TurnGate）で 1 本ずつ、共有を触るところは ShareGate で同時に limit 本までにする。
use crate::finish::{self, Finish, Stage};
use crate::gates::{ShareGate, Turn};
use crate::publish::{self, Roots};
use crate::routes::Core;
use crate::{config, joinplan, naming, paths, pyish};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::time::Instant;

/// 値 1 つぶんの仕事の入力。
pub struct Input<'a> {
    pub core: &'a Core,
    /// 値ごとの 1 回ぶんの対象（variant_jobs の 1 つ。出力名・置き場・_variant_value を決め打ちした写し）
    pub one: &'a Map<String, Value>,
    pub cfg: &'a Map<String, Value>,
    /// 分けた中間 CSV と、その行数
    pub part_path: &'a Path,
    pub part_rows: i64,
    pub backup: &'a Path,
    pub local_export: &'a Path,
    pub stamp: &'a str,
    pub expected_cols: i64,
    pub line: &'a str,
    pub now: chrono::NaiveDateTime,
    pub timing: publish::Timing,
}

fn failed(value: &str, rows: i64, error: String) -> Map<String, Value> {
    let mut m = Map::new();
    for (k, v) in [
        ("value", json!(value)),
        ("ok", json!(false)),
        ("rows", json!(rows)),
        ("target", json!("")),
        ("published", json!(false)),
        ("pending", json!("")),
        ("unchanged", json!(false)),
        ("checked", json!(true)),
        ("error", json!(error)),
    ] {
        m.insert(k.into(), v);
    }
    m
}

/// 値 1 つぶんを仕上げる。`report` へ段（scan・convert_start・convert・unchanged・publish）を知らせる。
pub fn variant_file(
    inp: &Input,
    report: &dyn Fn(&str),
    turn: &Turn,
    share: &ShareGate,
    log: &mut Vec<String>,
) -> Result<Map<String, Value>, config::Pass> {
    let one = inp.one;
    let Some(extra_formats) = naming::job_extra_formats(one) else {
        return Err(config::Pass);
    };
    let value = pyish::text_or_empty(one.get("_variant_value"));
    let name = pyish::text_or_empty(one.get("name"));
    let started = Instant::now();
    let mut db: Option<PathBuf> = None;
    let out = (|| -> Result<Map<String, Value>, String> {
        let b = inp.core.bases().ok_or("基準の場所を決められません")?;
        crate::export::validate_output_contract(one).map_err(finish::fail_text)?;
        let out_file = pyish::text_or_empty(one.get("output_file"));
        let target = PathBuf::from(joinplan::output_folder(&b, one, inp.cfg)).join(&out_file);
        crate::fence::check(&target.to_string_lossy()).map_err(|e| format!("出力できません。{e}"))?;
        let settings = inp.cfg.get("settings").and_then(Value::as_object).cloned().unwrap_or_default();
        let opts = finish::opts_of(&settings, inp.timing.clone());
        let roots = Roots { local_root: paths::local_root(), local_backup: paths::local_root().join("backup") };
        report("scan");
        // 保留が見つかったら、入れる公開は使用中なら粘る。そのあいだ後ろの値の変換を止めないよう、番を先に手放す
        let scan = share.scan();
        publish::apply_pending(&target, inp.backup, &roots, &opts, inp.now, Some(&scan), Some(&|| turn.step_aside()), log)
            .map_err(|_| "保留ファイルを確認できません".to_string())?;
        let d = inp.local_export.join(format!("{}_{}{}", paths::py_stem(&out_file), inp.stamp, paths::py_suffix(&out_file)));
        db = Some(d.clone());
        let fin = Finish {
            job: one,
            settings: &settings,
            layout: None,
            roots: &roots,
            opts: &opts,
            now: inp.now,
            backup: inp.backup,
            intermediate: inp.part_path,
            db: &d,
            target: &target,
            direct: false,
            expected_rows: inp.part_rows,
            expected_cols: inp.expected_cols,
            line: inp.line,
            name: &name,
            started,
            gate: Some(share),
            convert_gate: Some(turn),
            stamp_now: inp.core.now().format("%Y-%m-%dT%H:%M:%S").to_string(),
            extras: if extra_formats.is_empty() {
                None
            } else {
                Some(finish::Extras { formats: &extra_formats, work_dir: inp.local_export, stamp: inp.stamp })
            },
            post: Some(crate::postrun::Ctx { core: inp.core, cfg: inp.cfg }),
        };
        let done = finish::finish(
            &fin,
            &mut |stage, _| {
                report(match stage {
                    Stage::Post => "post",
                    Stage::ConvertStart => "convert_start",
                    Stage::Convert => "convert",
                    Stage::Unchanged => "unchanged",
                    Stage::Publish => "publish",
                    Stage::Extras => "extras",
                })
            },
            log,
        )?;
        let mut m = Map::new();
        for (k, v) in [
            ("value", json!(value)),
            ("ok", json!(true)),
            ("rows", json!(done.rows)),
            ("target", json!(target.to_string_lossy())),
            ("published", json!(done.published)),
            ("pending", json!(done.pending)),
            ("unchanged", json!(done.unchanged)),
            ("checked", json!(true)),
            ("error", json!("")),
        ] {
            m.insert(k.into(), v);
        }
        Ok(m)
    })();
    for x in db.iter().map(PathBuf::as_path).chain([inp.part_path]) {
        let _ = std::fs::remove_file(x);
    }
    Ok(out.unwrap_or_else(|e| {
        crate::applog::write(
            &paths::local_root(),
            "WARNING",
            &format!("VARIANT_FILE_FAILED line={} job={name} value={value} error={e}", inp.line),
        );
        failed(&value, inp.part_rows, e)
    }))
}
