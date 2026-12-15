//! DLL の診断ワーカー（lib/api_worker.py の `diag` の道。app.process_api_diag と NavigatorApi.info に当たる）。
//!
//! SymNaviA.dll を読み込むこと自体が落ちることがあるので、診断は本体と別のプロセスで行う（親は navidiag の run_worker）。
//! 窓の exe を `--navi-worker payload.json` で起こすと、ここへ来る。既定の担当（2.176.0〜）。環境変数 `DATARELAY_DIAG_WORKER=python` を申し出た PC だけ Python のワーカー（逃げ道）。
use crate::inspectrun::{open_navi_traced, write_atomic};
use crate::naviscan as ns;
use crate::routes::Core;
use crate::{navidiag, paths, pyish};
use serde_json::{json, Map, Value};
use std::path::Path;

/// どの規則で DLL を選んだかの説明（NavigatorApi.info の selection_reason）。比べる道は、大文字小文字と区切りをそろえた形。
pub fn selection_reason(dll: &str, configured: &str, bits: u32) -> String {
    let sep = if cfg!(windows) { "\\" } else { "/" };
    let norm = ns::norm_key(dll);
    let local = ns::norm_key(ns::NAVIAP_LOCAL_ROOT);
    let configured = if configured.is_empty() { String::new() } else { ns::norm_key(configured) };
    if !configured.is_empty() && norm == configured {
        format!("設定画面で手動指定されたDLLが実在し、Pythonと同じ{bits} bitのため、そのまま使用しました。")
    } else if norm == local || norm.starts_with(&format!("{local}{sep}")) {
        format!("ローカルのC:\\NAVIAP配下に、Pythonと同じ{bits} bitの利用可能なDLLがあるため最優先で選択しました。")
    } else if norm.to_lowercase().contains(&format!("config{sep}naviap")) {
        format!(
            "ローカルのC:\\NAVIAP配下に利用可能な{bits} bit DLLがなかったため、アプリ側Config\\NAVIAPのDLLをフォールバック選択しました。"
        )
    } else {
        format!("ローカル標準配置に利用可能なDLLがないため、互換候補の中からPythonと同じ{bits} bitのDLLを選択しました。")
    }
}

/// DLL を読み込んで診断結果だけを返す（app.process_api_diag）。失敗は `{"ok": false, "error": …}`。`elapsed` は秒（小数 3 桁）。
pub fn process_api_diag(core: &Core, cfg: &Map<String, Value>) -> Map<String, Value> {
    let started = std::time::Instant::now();
    let mut info = match diagnose(core, cfg) {
        Ok(mut m) => {
            m.insert("ok".into(), json!(true));
            m
        }
        Err(e) => json!({"ok": false, "error": e}).as_object().cloned().unwrap_or_default(),
    };
    info.insert("elapsed".into(), json!((started.elapsed().as_secs_f64() * 1000.0).round() / 1000.0));
    info
}

fn diagnose(core: &Core, cfg: &Map<String, Value>) -> Result<Map<String, Value>, String> {
    let opened = open_navi_traced(core, cfg).map_err(|e| e.0)?;
    let navi = &opened.navi;
    let program = core.program_root().map(Path::to_path_buf);
    let roots = navidiag::search_roots(core, cfg).map_err(|_| "DLL を探す範囲を決められません".to_string())?;
    let bits = ns::process_bits();
    let dll = ns::path_text(&navi.dll_path);
    let dll_bits = ns::pe_bits(&navi.dll_path);
    let configured = {
        let c = pyish::text_or_empty(cfg.get("navigator_api_dll"));
        match (c.is_empty(), core.bases()) {
            (false, Some(b)) => b.resolve_path(Some(&c), None),
            _ => String::new(),
        }
    };
    let exports = ns::pe_exports(&navi.dll_path);
    let navi_exports: Vec<&String> = exports.iter().filter(|x| x.to_lowercase().starts_with("navi")).collect();
    let shown = |p: &str| paths::py_path(p);
    let out = json!({
        "dll": dll,
        "dll_bits": dll_bits,
        "python_bits": bits,
        "mode": "Navigator API",
        "attempts": opened.attempts,
        "deploy_report": Value::Null,
        "selection_reason": selection_reason(&dll, &configured, bits),
        "exports": navi_exports,
        "exports_total": exports.len(),
        "exports_bound": navi.bound_names(),
        "requirement": ns::dll_requirement(program.as_deref(), Some(&roots)),
        "search_roots": roots.iter().map(|r| shown(r)).collect::<Vec<_>>(),
        "bit_diagnosis": format!(
            "Python {bits} bit / DLL {} bit / {}",
            dll_bits.map_or("不明".to_string(), |b| b.to_string()),
            if dll_bits == Some(bits) { "一致" } else { "不一致" }
        ),
    });
    Ok(out.as_object().cloned().unwrap_or_default())
}

/// ワーカーの入り口（payload の `diag`）。→ 終了コード（成功 0・失敗 2）。
pub fn main(core: &Core, payload: &Value, result_path: &Path) -> i32 {
    let cfg = payload.get("cfg").and_then(Value::as_object).cloned().unwrap_or_default();
    let out = process_api_diag(core, &cfg);
    let ok = out.get("ok").is_some_and(pyish::truthy);
    let _ = write_atomic(result_path, &Value::Object(out));
    if ok {
        0
    } else {
        2
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reason_depends_on_where_the_dll_was_found() {
        let c = "/opt/navi/SymNaviA.dll";
        assert!(selection_reason(c, c, 64).starts_with("設定画面で手動指定されたDLL"));
        assert!(selection_reason(c, "", 64).starts_with("ローカル標準配置に利用可能なDLLがない"));
        assert!(selection_reason("/p/Config/NAVIAP/dllVC14x64/SymNaviA.dll", "", 32).contains("32 bit"));
        assert!(
            selection_reason("/p/Config/NAVIAP/dllVC14x64/SymNaviA.dll", "", 32).starts_with("ローカルのC:\\NAVIAP配下に利用可能な32 bit")
        );
        let local = ns::NAVIAP_LOCAL_ROOT.to_string();
        let sep = if cfg!(windows) { "\\" } else { "/" };
        assert!(selection_reason(&format!("{local}{sep}dllVC14x64{sep}SymNaviA.dll"), "", 64).starts_with("ローカルのC:\\NAVIAP配下に、"));
    }
}
