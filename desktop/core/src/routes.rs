//! Rust が答えるルートの表。ここに無い問い合わせは、窓が Python へ回す。
//!
//! 1本移すたびに、ここへ足し、migration/route_plan.json を "core" にし、tests/parity/cases.json に突き合わせる場合を足す
//! （tests/test_route_plan.py と tests/test_rust_parity.py が、どれかを忘れると止める）。

use crate::fieldshape::Shape;
use crate::http::{Ask, Reply};
use crate::paths::{self, Bases};
use crate::{
    accdb, applog, cleanup, config, diag, edits, folderlist, folderquery, joinplan, joinrun, login, masters, mqueries, period, places,
    post, poststeps, schedule, serve, textread, version, viewer, writer,
};
use crate::{
    bundle, defaults, defaultsapply, defaultswrite, favicon, inspectroutes, inspecttask, instance, mpreview, navidiag, postpreview,
    releasepub, releaseset, releasestatus, releaseupdate, releasewatch, residency, restart, rnelayout, rnemaster, runsplit, shortcut,
    splitbatch, splittrial, usersroot, validate, variantscount, variantsroutes,
};
use chrono::{Datelike, Local, NaiveDateTime};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

type Handler = fn(&Core, &Ask, &[String]) -> Reply;

/// 本文を辞書として読む POST の道（道筋の型, `get_json(force=…)` の force）。Python は本文が辞書でない真の値（並び・数・字・真）だと
/// 受け口の先頭の `.get` で落ちる（Flask の 500）。Rust は受け口の手前で、決めた失敗の答え（`Reply::body_not_dict`）を返す（段 6）。
/// 表に足すのは、Python が同じ入力で 500 になると試験（tests/test_rust_nondict.py）で確かめた道だけ。
pub const DICT_BODY_ROUTES: &[(&str, bool)] = &[
    ("/api/app-cleanup", false),
    ("/api/release/inspect", false),
    ("/api/release/publish", false),
    ("/api/release/set", false),
    ("/api/release/dir", false),
    ("/api/release/remove-version", false),
    ("/api/run-split-state", false),
    ("/api/split-trial-batch", true),
    ("/api/period-control-points", true),
    ("/api/column-plan", true),
    ("/api/row-split-plan", true),
    ("/api/variants/preview", false),
    ("/api/variants/count", false),
    ("/api/rne-master", false),
    ("/api/rne-master/clear-blocks", false),
    ("/api/rne-shape", true),
    ("/api/period-targets", true),
    ("/api/defaults/apply", false),
    ("/api/defaults/remove-items", false),
    ("/api/navigator-api/search-roots", false),
    ("/api/navigator-api/scan", false),
    ("/api/navigator-api/select", false),
    ("/api/log/delete-lines", false),
    ("/api/log/delete-old", false),
    ("/api/settings/columns", false),
    ("/api/schedule/quick-add", true),
    ("/api/schedule-pause", false),
    ("/api/run-history/delete", false),
    ("/api/alerts/ack", false),
    ("/api/execution-queue/<queue_id>/move", false),
    ("/api/m-query/repeat", true),
    ("/api/m-query/folder", true),
    ("/api/m-query/samples", true),
    ("/api/m-query/preview", true),
    ("/api/m-query/add-step", true),
    ("/api/m-query/build", true),
    ("/api/post/preview", true),
    ("/api/post/to-query", true),
    ("/api/preview-filename", true),
    ("/api/text-preview", true),
    ("/api/text-sniff", true),
    ("/api/join-order", true),
    ("/api/join-source", true),
    ("/api/join-keys", true),
    ("/api/join-preview", true),
    ("/api/path-check", true),
    ("/api/apply-path-suggestion", true),
    ("/api/inspect-task/all", true),
];

/// 本文は辞書だが、ある項目が Python の読み方では必ず落ちる形のときの、決めた失敗の答え（`fieldshape`）が要る道（道筋の型, (項目名, 形) の並び）。
/// 道は `DICT_BODY_ROUTES` にもあること（force の別を借りる）。表に足すのは、Python がその項目で必ず 500 になると、
/// 受け口のソースを読み、試験（tests/test_rust_fieldshape.py）で確かめた項目だけ。項目は Python が読む順に並べ、読む前に答える枝が無い物に限る。
pub const FIELD_SHAPE_ROUTES: &[(&str, &[(&str, Shape)])] = &[
    ("/api/defaults/remove-items", &[("names", Shape::Iter)]),
    ("/api/navigator-api/search-roots", &[("roots", Shape::Iter)]),
    ("/api/navigator-api/scan", &[("roots", Shape::Iter)]),
    ("/api/log/delete-lines", &[("lines", Shape::SetOf)]),
    ("/api/log/delete-old", &[("days", Shape::Int)]),
    ("/api/run-history/delete", &[("ids", Shape::Iter)]),
    ("/api/alerts/ack", &[("ids", Shape::SetOf)]),
    ("/api/m-query/repeat", &[("columns", Shape::Iter)]),
    ("/api/post/to-query", &[("post", Shape::HasGet)]),
    ("/api/text-preview", &[("layout", Shape::Dict)]),
    ("/api/text-sniff", &[("layout", Shape::Dict)]),
    ("/api/join-order", &[("recipe", Shape::Dict)]),
    ("/api/join-keys", &[("recipe", Shape::Dict), ("index", Shape::Int)]),
    ("/api/join-preview", &[("recipe", Shape::Dict), ("lines", Shape::Int)]),
    ("/api/apply-path-suggestion", &[("candidate", Shape::Str)]),
];

/// (メソッド, 道筋の型, 答える係)。型の `<名前>` は1段ぶんの値に当たる（Flask の書き方と同じ）。
pub const ROUTES: &[(&str, &str, Handler)] = &[
    ("GET", "/api/version", get_version),
    ("POST", "/api/period-preview", post_period_preview),
    ("GET", "/api/docs", version::get_docs),
    ("GET", "/api/docs/<doc_id>", version::get_doc),
    ("POST", "/api/path-convert", places::post_path_convert),
    ("GET", "/api/users-root", places::get_users_root),
    ("GET", "/api/navigator-api-status", navidiag::get_status),
    ("GET", "/api/release/restart-check", restart::get_check),
    ("GET", "/api/residency", residency::get_residency),
    ("POST", "/api/app-cleanup", cleanup::post_cleanup),
    ("GET", "/api/instance", instance::get_instance),
    ("GET", "/api/background-tasks", residency::get_background_tasks),
    ("POST", "/api/release/inspect", releasepub::post_inspect),
    ("POST", "/api/release/publish", releasepub::post_publish),
    ("GET", "/api/release/progress", releasepub::get_progress),
    ("GET", "/favicon.ico", favicon::get_favicon),
    ("POST", "/api/run-split-state", runsplit::post_state),
    ("GET", "/api/split-trial/options", splittrial::get_options),
    ("POST", "/api/split-trial-batch", splittrial::post_batch),
    ("GET", "/api/split-trial-batch/status", splitbatch::get_batch_status),
    ("POST", "/api/split-trial-batch/stop", splitbatch::post_stop),
    ("GET", "/api/column-split-trial/status", splitbatch::get_trial_status),
    ("POST", "/api/period-control-points", inspectroutes::post_period_control_points),
    ("POST", "/api/column-plan", inspectroutes::post_column_plan),
    ("POST", "/api/row-split-plan", inspectroutes::post_row_split_plan),
    ("POST", "/api/variants/preview", variantsroutes::post_variants_preview),
    ("POST", "/api/variants/count", variantscount::post_variants_count),
    ("POST", "/api/rne-master", rnemaster::post_master),
    ("POST", "/api/rne-master/clear-blocks", rnemaster::post_clear_blocks),
    ("GET", "/api/release/status", releasestatus::get_status),
    ("POST", "/api/release/set", releaseset::post_set),
    ("POST", "/api/release/dir", releaseset::post_dir),
    ("GET", "/api/release/brief", releasewatch::get_brief),
    ("POST", "/api/release/check", releasewatch::post_check),
    ("GET", "/api/release/update", releaseupdate::get_update),
    ("GET", "/api/release/titles", releaseupdate::get_titles),
    ("POST", "/api/release/recommend", releaseupdate::post_recommend),
    ("POST", "/api/release/remove-version", releaseset::post_remove),
    ("GET", "/api/shortcut", shortcut::get_state),
    ("POST", "/api/shortcut/make", shortcut::post_make),
    ("POST", "/api/shortcut/decline", shortcut::post_decline),
    ("GET", "/api/defaults", defaults::get_state),
    ("GET", "/api/defaults/offer", defaults::get_offer),
    ("POST", "/api/defaults/save", defaultswrite::post_save),
    ("POST", "/api/defaults/apply", defaultsapply::post_apply),
    ("POST", "/api/defaults/remove-items", defaultswrite::post_remove_items),
    ("POST", "/api/defaults/delete", defaultswrite::post_delete),
    ("POST", "/api/rne-shape", rnelayout::post_shape),
    ("POST", "/api/users-root", usersroot::post_set),
    ("POST", "/api/period-targets", rnelayout::post_period_targets),
    ("GET", "/api/navigator-api/requirement", navidiag::get_requirement),
    ("POST", "/api/navigator-api/search-roots", navidiag::post_search_roots),
    ("POST", "/api/navigator-api/scan", navidiag::post_scan),
    ("POST", "/api/navigator-api/select", navidiag::post_select),
    ("GET", "/api/login", login::get_login),
    ("POST", "/api/login", login::post_login),
    ("POST", "/api/login/import", login::post_import),
    ("POST", "/api/login/delete", login::post_delete),
    ("POST", "/api/login/decline", login::post_decline),
    ("GET", "/api/log", applog::get_log),
    ("POST", "/api/log/clear", applog::post_clear),
    ("POST", "/api/log/rotate", applog::post_rotate),
    ("POST", "/api/log/delete-lines", applog::post_delete_lines),
    ("POST", "/api/log/delete-old", applog::post_delete_old),
    ("GET", "/api/config", config::get_config),
    ("PUT", "/api/config", writer::put_config),
    ("GET", "/api/text-layouts", masters::get_text_layouts),
    ("GET", "/api/text-layouts/export", masters::get_text_layouts_export),
    ("GET", "/api/join-recipes", masters::get_join_recipes),
    ("GET", "/api/join-recipes/export", masters::get_join_recipes_export),
    ("GET", "/api/post/meta", post::get_meta),
    ("GET", "/api/m-queries", mqueries::get_m_queries),
    ("GET", "/api/m-queries/export", masters::get_m_queries_export),
    ("GET", "/api/schedule-preview", schedule::get_schedule_preview),
    ("GET", "/api/calendar", schedule::get_calendar),
    ("GET", "/api/job-trend/<job_id>", schedule::get_job_trend),
    ("POST", "/api/settings/columns", edits::post_columns),
    ("POST", "/api/schedule/quick-add", edits::post_quick_add),
    ("POST", "/api/schedule-pause", edits::post_schedule_pause),
    ("POST", "/api/text-layouts", masters::post_text_layout),
    ("POST", "/api/text-layouts/import", masters::post_text_layouts_import),
    ("DELETE", "/api/text-layouts/<layout_id>", masters::delete_text_layout),
    ("POST", "/api/join-recipes", masters::post_join_recipe),
    ("POST", "/api/join-recipes/import", masters::post_join_recipes_import),
    ("DELETE", "/api/join-recipes/<recipe_id>", masters::delete_join_recipe),
    ("POST", "/api/m-queries", mqueries::post_m_query),
    ("POST", "/api/m-queries/import", mqueries::post_m_queries_import),
    ("POST", "/api/m-query/repeat", post::post_repeat),
    ("POST", "/api/m-query/folder", folderquery::post_folder),
    ("POST", "/api/folder-peek", folderlist::post_peek),
    ("POST", "/api/m-query/samples", folderquery::post_samples),
    ("POST", "/api/m-query/preview", mpreview::post_preview),
    ("POST", "/api/post/preview", postpreview::post_preview),
    ("GET", "/api/bundle/info", bundle::get_info),
    ("GET", "/api/bundle/export", bundle::get_export),
    ("POST", "/api/bundle/import", bundle::post_import),
    ("POST", "/api/m-query/add-step", poststeps::post_add_step),
    ("POST", "/api/m-query/build", folderquery::post_build),
    ("POST", "/api/post/to-query", poststeps::post_to_query),
    ("DELETE", "/api/m-queries/<query_id>", masters::delete_m_query),
    ("POST", "/api/run-history/delete", edits::post_run_history_delete),
    ("POST", "/api/preview-filename", config::post_preview_filename),
    ("POST", "/api/text-preview", textread::post_preview),
    ("POST", "/api/text-sniff", textread::post_sniff),
    ("GET", "/api/join-candidates", joinplan::get_candidates),
    ("POST", "/api/join-order", joinplan::post_order),
    ("POST", "/api/join-cache/clear", joinplan::post_cache_clear),
    ("POST", "/api/join-source", joinplan::post_source),
    ("GET", "/api/freshness", diag::get_freshness),
    ("GET", "/api/machine-paths", diag::get_machine_paths),
    ("GET", "/api/output-capabilities", accdb::get_capabilities),
    ("POST", "/api/path-check", diag::post_path_check),
    ("POST", "/api/validate", validate::post_validate),
    // 調べもの（inspecttask.rs）。all は <kind> より先に（Flask は決まった道を先に当てる）
    ("POST", "/api/inspect-task/all", inspecttask::post_all),
    ("POST", "/api/inspect-task/<kind>", inspecttask::post_kind),
    ("GET", "/api/inspect-task/<kind>", inspecttask::get_kind),
    ("POST", "/api/apply-path-suggestion", diag::post_apply_path_suggestion),
    // 実行・待機キュー・状態・知らせ（serve.rs）。実行役が Rust のときだけ答える（無ければ Python へ回す）。
    // /api/run/cancel は /api/run/<job_id> より先に（Flask は決まった道を先に当てる）
    ("POST", "/api/run", serve::post_run),
    ("POST", "/api/run/cancel", serve::post_cancel),
    ("POST", "/api/run/<job_id>", serve::post_run_one),
    ("GET", "/api/execution-queue", serve::get_queue),
    ("DELETE", "/api/execution-queue/<queue_id>", serve::delete_queue),
    ("POST", "/api/execution-queue/<queue_id>/move", serve::post_queue_move),
    ("GET", "/api/status", serve::get_status),
    ("GET", "/api/alerts", serve::get_alerts),
    ("POST", "/api/alerts/ack", serve::post_alerts_ack),
    ("POST", "/api/retries/cancel", serve::post_retries_cancel),
    ("POST", "/api/join-keys", joinrun::post_keys),
    ("POST", "/api/join-preview", joinrun::post_preview),
    // jobs を先に（Flask は決まった道を <job_id> より先に当てる。こちらは上から順に当てる）
    ("GET", "/api/data-viewer/jobs", viewer::get_jobs),
    ("POST", "/api/data-viewer/export-pivot", viewer::post_export_pivot),
    ("GET", "/api/data-viewer/<job_id>", viewer::get_viewer),
];

/// 中身（Python）へ聞く口（窓が、中身を起こしたあとに 1 度だけ渡す）。Rust へ移していない状態（分け方を試している最中・版を置いている最中）を、
/// 開き直してよいかの判定が知るために使う。→ 答えの JSON（200 でなければ None）。
/// 引数は（メソッド, 道筋, 本文）。答えは（状態の番号, 答えの JSON）。JSON に読めない答えは None。
pub type Peer = Box<dyn Fn(&str, &str, &[u8]) -> Option<(u16, Value)> + Send + Sync>;

/// 中身（Rust の側）。アプリの場所から、置き場・データの基準を Python と同じ決まりで知る。
#[derive(Default)]
pub struct Core {
    /// 中身（Python）へ聞く口。窓が渡す。無ければ（試験・中身なし）、Python だけが持つ状態は「無い」とみなす
    peer: OnceLock<Peer>,
    /// 中身（Python）がいま生きているか（窓が渡す。止まった中身を問い合わせで起こし直さないために使う）。渡されなければ、口があれば生きているとみなす
    peer_alive: OnceLock<Box<dyn Fn() -> bool + Send + Sync>>,
    /// いまの日時を決め打ちにする（試験用）。None なら PC の時刻
    pub fixed_now: Option<NaiveDateTime>,
    /// アプリの場所（Python の BASE。app.py のあるフォルダー）。None なら場所を使うルートは答えない（Python へ回す）
    program_root: Option<PathBuf>,
    /// データの基準と出どころ。Python と同じく、はじめて要ったとき（中身の起動のあと）に1度だけ決める
    data: OnceLock<(String, String)>,
    /// 設定のマスターの版の控え（道・更新時刻・大きさが同じなら読み直さない。マスターは共有の置き場にあり、開くのが遅いため）
    master_seen: Mutex<Option<(PathBuf, std::time::SystemTime, u64, i64)>>,
    /// 設定の保存のあとの、裏の書き戻し（終わるときに settle_writes で待つ）
    pub(crate) writes: writer::Writes,
    /// 実行役（実行役が Rust のとき、窓が起動のときに1度だけ載せる）。無ければ、実行まわりの受け口は Python へ回す
    runner: OnceLock<std::sync::Arc<crate::runner::Runner>>,
    /// Python へ回した問い合わせの数（行き先ごと。片付けの根拠にするための記録）
    fallbacks: Mutex<std::collections::HashMap<String, u64>>,
    /// 並べて比べた結果の数（shadow.rs）
    pub(crate) shadow: crate::shadow::Tally,
    /// 調べものの状態（inspecttask.rs。裏の糸が使うので、自分への弱い参照 `me` も要る）
    pub(crate) inspect: crate::inspecttask::State,
    /// 分け方を試す状態（splitbatch.rs）
    pub(crate) splits: crate::splitbatch::State,
    me: OnceLock<std::sync::Weak<Core>>,
    /// 配る版を読み直す係の状態（最後に読んだ結果・知らせた版。releasewatch.rs）
    pub(crate) watch: Arc<Mutex<releasewatch::Watch>>,
}

/// Rust が答えなかった理由。
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Reason {
    /// 表に無いルート（まだ Rust へ移していない）
    Unported,
    /// 表にあるルートが、Rust では決められないと判断して回した（中身の形・環境による）
    Passed(&'static str),
}

/// 数える行き先の上限（変わりやすい道が増え続けても、数える物が膨らまないように）。
const FALLBACK_KEYS_MAX: usize = 500;

impl Core {
    pub fn new() -> Self {
        Self::default()
    }

    /// 中身（Python）へ聞く口を渡す（1度だけ）。
    pub fn set_peer(&self, p: Peer) {
        let _ = self.peer.set(p);
    }

    /// 中身（Python）が生きているかを知る口を渡す（1度だけ）。
    pub fn set_peer_alive(&self, f: Box<dyn Fn() -> bool + Send + Sync>) {
        let _ = self.peer_alive.set(f);
    }

    /// 中身（Python）が居るか。居なければ、Python のメモリにある状態を使わずに Rust だけで答えてよい。
    pub fn peer_alive(&self) -> bool {
        match self.peer_alive.get() {
            Some(f) => f(),
            None => self.peer.get().is_some(),
        }
    }

    /// 中身（Python）へ聞く。口が無い・答えが読めない・200 でなければ None。
    pub(crate) fn ask_peer(&self, method: &str, path: &str) -> Option<Value> {
        self.peer.get().and_then(|f| f(method, path, b"")).filter(|(status, _)| *status == 200).map(|(_, v)| v)
    }

    /// 中身（Python）へ、本文つきで聞く（状態の番号がどれでも、読めた答えを返す）。口が無ければ None。
    pub(crate) fn ask_peer_body(&self, method: &str, path: &str, body: &[u8]) -> Option<Value> {
        self.peer.get().and_then(|f| f(method, path, body)).map(|(_, v)| v)
    }

    /// 自分への弱い参照を持たせる（1度だけ。裏の糸が、自分を借りて動くため）。窓・試験の入口が、Arc に入れたあとに呼ぶ。
    pub fn bind(self: &std::sync::Arc<Self>) {
        let _ = self.me.set(std::sync::Arc::downgrade(self));
    }

    pub(crate) fn me(&self) -> Option<std::sync::Arc<Core>> {
        self.me.get().and_then(std::sync::Weak::upgrade)
    }

    /// 実行役を載せる（1度だけ）。載せたあと、実行・待機キュー・状態・知らせの受け口を Rust が答える。
    pub fn set_runner(&self, r: std::sync::Arc<crate::runner::Runner>) {
        let _ = self.runner.set(r);
    }

    pub fn runner(&self) -> Option<&std::sync::Arc<crate::runner::Runner>> {
        self.runner.get()
    }

    /// アプリの場所を知っている中身。
    /// 現在時刻を決め打ちにした中身（試験用。窓の側の試験が、時刻の入る答えを毎回同じにするため）。
    pub fn with_fixed_now(year: i32, month: u32, day: u32) -> Self {
        Core { fixed_now: chrono::NaiveDate::from_ymd_opt(year, month, day).and_then(|d| d.and_hms_opt(9, 0, 0)), ..Self::default() }
    }

    pub fn with_program(program_root: &Path) -> Self {
        Core { program_root: Some(PathBuf::from(paths::resolve(&program_root.to_string_lossy()))), ..Self::default() }
    }

    /// 記録へ1行（このPCの app.log。Python が残していた行と同じ字・同じ形。画面の「ログ」に出る）。
    pub(crate) fn log(&self, line: &str) {
        applog::write(&paths::local_root(), "INFO", line);
    }

    pub fn program_root(&self) -> Option<&Path> {
        self.program_root.as_deref()
    }

    /// 基準になる場所（navi_paths の DATA_ROOT・LOCAL_ROOT・PROGRAM_ROOT・DATA_SOURCE・PLACE_ROOT）。
    /// 置き場は毎回、控え（config\update.json）から読む（Python は置き場を変えると控えを書き直してから決め直す）。
    pub fn bases(&self) -> Option<Bases> {
        let prog = self.program_root.as_deref()?;
        let (place, _) = paths::update_dir(prog);
        let (data_root, source) = self
            .data
            .get_or_init(|| {
                let (d, s) = paths::data_root(prog, &paths::real_env, Some(&place));
                (d.to_string_lossy().into_owned(), s.to_string())
            })
            .clone();
        Some(Bases {
            data_root,
            data_source: source,
            local_root: paths::py_path(&paths::local_root().to_string_lossy()),
            program_root: paths::py_path(&prog.to_string_lossy()),
            place: Some(paths::py_path(&place.to_string_lossy())),
        })
    }

    /// 設定のマスターの置き場（NAVI_CONFIG_DIR、無ければ <データの基準>\Config）。
    pub fn config_dir(&self) -> Option<String> {
        if let Ok(v) = std::env::var("NAVI_CONFIG_DIR") {
            if !v.is_empty() {
                return Some(paths::py_path(&v));
            }
        }
        Some(paths::join(&self.bases()?.data_root, "Config"))
    }

    /// 答えられる問い合わせなら答える。None は Python へ回す。HEAD は GET と同じ係が答える。
    /// アプリの場所を知らない中身（試験）は、場所を使うルートを答えない。
    pub fn handle(&self, ask: &Ask) -> Option<Reply> {
        self.route(ask).ok()
    }

    /// この問い合わせに当たる表のルート（`/api/docs/<doc_id>` の形）。無ければ None。
    pub fn pattern_of(&self, ask: &Ask) -> Option<&'static str> {
        let method = if ask.method == "HEAD" { "GET" } else { ask.method };
        ROUTES.iter().filter(|(m, _, _)| *m == method).find_map(|(_, pattern, _)| match_path(pattern, ask.path).map(|_| *pattern))
    }

    /// handle に、Python へ回した理由をつけたもの。
    pub fn route(&self, ask: &Ask) -> Result<Reply, Reason> {
        let method = if ask.method == "HEAD" { "GET" } else { ask.method };
        // 最初に当たったルートだけが答える（Flask と同じ）。そのルートが Python へ回すと決めたら、表の残りは見ない
        // （/api/data-viewer/jobs を回したあとに /api/data-viewer/<job_id> が「jobs」という対象として受けないように）
        let (pattern, f, params) = ROUTES
            .iter()
            .filter(|(m, _, _)| *m == method)
            .find_map(|(_, pattern, f)| Some((*pattern, f, match_path(pattern, ask.path)?)))
            .ok_or(Reason::Unported)?;
        if self.program_root.is_none() && !matches!(pattern, "/api/version" | "/api/period-preview") {
            return Err(Reason::Passed(pattern));
        }
        if let Some((_, force)) = DICT_BODY_ROUTES.iter().find(|(p, _)| *p == pattern) {
            if let Some(reply) = crate::writer::non_dict_reply(ask, *force) {
                return Ok(reply);
            }
            if let Some((_, rules)) = FIELD_SHAPE_ROUTES.iter().find(|(p, _)| *p == pattern) {
                if let Some(reply) = crate::fieldshape::check(ask, *force, rules) {
                    return Ok(reply);
                }
            }
        }
        Some(f(self, ask, &params)).filter(|r| r.status != 0).ok_or(Reason::Passed(pattern))
    }

    /// handle と同じ。Python へ回すときは、その行き先を数えて記録に残す（どのルートが実際に Python へ回っているかを、あとで見るため）。
    pub fn handle_noted(&self, ask: &Ask) -> Option<Reply> {
        match self.route(ask) {
            Ok(reply) => Some(reply),
            Err(why) => {
                if let Some((key, n)) = self.count_fallback(ask, why) {
                    self.log(&format!("FALLBACK_TO_PYTHON {key} count={n}"));
                }
                None
            }
        }
    }

    /// 行き先を数え、記録に残す回なら（最初の 1 回と、その後は 100 回ごと）その行き先と数を返す。画面の部品・窓の中の問い合わせは数えない。
    pub(crate) fn count_fallback(&self, ask: &Ask, why: Reason) -> Option<(String, u64)> {
        if !ask.path.starts_with("/api/") {
            return None;
        }
        let route = match why {
            Reason::Unported => format!("method={} route={} kind=unported", ask.method, ask.path),
            Reason::Passed(pattern) => format!("method={} route={pattern} kind=passed", ask.method),
        };
        let mut seen = self.fallbacks.lock().unwrap_or_else(|e| e.into_inner());
        let key =
            if seen.contains_key(&route) || seen.len() < FALLBACK_KEYS_MAX { route } else { "method=* route=(他) kind=other".to_string() };
        let n = seen.entry(key.clone()).or_insert(0);
        *n += 1;
        (*n == 1 || n.is_multiple_of(100)).then_some((key, *n))
    }

    /// 設定のマスターの版。前に読んだときから更新時刻も大きさも変わっていなければ、控えを返す。
    pub(crate) fn master_revision(&self, path: &Path, meta: &std::fs::Metadata, read: fn(&Path) -> i64) -> i64 {
        let Ok(mtime) = meta.modified() else { return read(path) };
        let mut seen = self.master_seen.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((p, t, len, rev)) = seen.as_ref() {
            if p == path && *t == mtime && *len == meta.len() {
                return *rev;
            }
        }
        let rev = read(path);
        *seen = Some((path.to_path_buf(), mtime, meta.len(), rev));
        rev
    }

    pub(crate) fn now(&self) -> NaiveDateTime {
        self.fixed_now.unwrap_or_else(|| Local::now().naive_local())
    }
}

/// 道筋が型に当たれば、`<名前>` に当たった値を順に返す（%XX は戻す。Flask と同じ）。
pub fn match_path(pattern: &str, path: &str) -> Option<Vec<String>> {
    let (mut p, mut q) = (pattern.split('/'), path.split('/'));
    let mut params = Vec::new();
    loop {
        match (p.next(), q.next()) {
            (None, None) => return Some(params),
            (Some(a), Some(b)) if a.starts_with('<') && a.ends_with('>') && !b.is_empty() => params.push(percent_decode(b)),
            (Some(a), Some(b)) if a == b => {}
            _ => return None,
        }
    }
}

/// %XX を戻す（UTF-8 として読めなければ元の字のまま）。
fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() && b[i + 1].is_ascii_hexdigit() && b[i + 2].is_ascii_hexdigit() {
            let hex = |c: u8| (c as char).to_digit(16).unwrap_or(0) as u8;
            out.push(hex(b[i + 1]) * 16 + hex(b[i + 2]));
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_string())
}

fn get_version(_: &Core, _: &Ask, _: &[String]) -> Reply {
    Reply::json(200, &version::info())
}

/// 相対期間の設定から、処理日時を基準に、実際に抽出される期間を試算して返す。条件欄の日付は sample（RNE に入っている日付）の書き方で並べる。
fn post_period_preview(core: &Core, ask: &Ask, _: &[String]) -> Reply {
    let d = match ask.json_or_empty() {
        Ok(d) => d,
        Err(r) => return r,
    };
    // Python は {**d, 'enabled': True} で辞書を広げる。辞書でない本文（並び・数）はそこで失敗する
    let Value::Object(mut m) = d else { return Reply::body_not_dict() };
    let sample = crate::pyish::text_or_empty(m.get("sample"));
    m.insert("enabled".into(), json!(true));
    let now = core.now();
    let Some(today) = period::Date::new(i64::from(now.year()), now.month(), now.day()) else {
        return Reply::error(500, "PC の日付を読めません");
    };
    let spec = match period::normalize(&m).and_then(|p| Ok((period::compute(&p, today, &sample)?, p))) {
        Ok((Some(spec), p)) => (spec, p),
        Ok((None, _)) => return Reply::error(400, "期間を計算できません"),
        Err(_) => return Reply::error(500, "期間を計算できません（日付が 1〜9999 年を出ます）"),
    };
    let (mut out, p) = spec;
    out.insert("ok".into(), json!(true));
    out.insert("now".into(), json!(now.format("%Y-%m-%d %H:%M:%S").to_string()));
    out.insert("control_point".into(), json!(p.control_point));
    Reply::json(200, &Value::Object(out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn ask<'a>(method: &'a str, path: &'a str, body: &'a [u8]) -> Ask<'a> {
        Ask { method, path, query: "", headers: vec![], body }
    }
    fn json_of(r: &Reply) -> Value {
        serde_json::from_slice(&r.body).unwrap()
    }

    #[test]
    fn paths_match_like_flask() {
        assert_eq!(match_path("/api/docs/<doc_id>", "/api/docs/abc"), Some(vec!["abc".to_string()]));
        assert_eq!(match_path("/api/docs/<doc_id>", "/api/docs/%E4%BB%95%2F"), Some(vec!["仕/".to_string()]));
        assert_eq!(match_path("/api/docs/<doc_id>", "/api/docs/"), None);
        assert_eq!(match_path("/api/docs/<doc_id>", "/api/docs/a/b"), None);
        assert_eq!(match_path("/api/version", "/api/version"), Some(Vec::<String>::new()));
        assert_eq!(match_path("/api/version", "/api/version/"), None);
    }

    #[test]
    fn unknown_routes_go_to_python() {
        let c = Core::new();
        assert!(c.handle(&ask("GET", "/api/jobs", b"")).is_none());
        assert!(c.handle(&ask("GET", "/api/config", b"")).is_none(), "アプリの場所を知らない中身は設定を答えない");
        assert!(c.handle(&ask("POST", "/api/version", b"")).is_none(), "メソッドが違えば答えない");
        assert!(c.handle(&ask("HEAD", "/api/version", b"")).is_some());
    }

    #[test]
    fn first_matching_route_decides() {
        // 決まった道（jobs）が Python へ回しても、<job_id> の道が受け直さない（表の順が決める。道ごとの答えは突き合わせの試験が見る。
        // 設定を読む道は、写しが無ければ作る〈settings_init〉ので、ここでは呼ばない＝試験が利用者の置き場へ書かない）
        let first = ROUTES.iter().position(|(m, p, _)| *m == "GET" && match_path(p, "/api/data-viewer/jobs").is_some());
        assert_eq!(first.map(|i| ROUTES[i].1), Some("/api/data-viewer/jobs"));
    }

    #[test]
    fn period_preview() {
        let c = Core { fixed_now: NaiveDate::from_ymd_opt(2026, 10, 27).and_then(|d| d.and_hms_opt(9, 5, 0)), ..Core::default() };
        let r = c
            .handle(&ask(
                "POST",
                "/api/period-preview",
                br#"{"target":"cond","range":"from","unit":"day","from_offset":-90,"sample":"2026/1/1","control_point":" x "}"#,
            ))
            .unwrap();
        let v = json_of(&r);
        assert_eq!(r.status, 200);
        assert_eq!(
            (v["ok"].clone(), v["kind"].clone(), v["lvalue"].clone(), v["now"].clone(), v["control_point"].clone()),
            (json!(true), json!("cond"), json!("2026/7/29"), json!("2026-10-27 09:05:00"), json!("x"))
        );
        assert_eq!(c.handle(&ask("POST", "/api/period-preview", b"")).unwrap().status, 400, "本文が JSON でない");
        assert_eq!(c.handle(&ask("POST", "/api/period-preview", b"null")).unwrap().status, 200, "偽の値は空の辞書");
        assert_eq!(c.handle(&ask("POST", "/api/period-preview", b"[1]")).unwrap().status, 500);
        assert_eq!(c.handle(&ask("POST", "/api/period-preview", br#"{"target":"cond","from_offset":-200000}"#)).unwrap().status, 500);
    }
    #[test]
    fn python_fallbacks_are_told_apart_and_counted() {
        let c = Core::new();
        // 表に無いルート → 未移植。場所を知らない中身（試験）は、場所を使うルートを答えず、表にあるルートが回したことになる
        assert_eq!(c.route(&ask("GET", "/api/no-such-route", b"")).unwrap_err(), Reason::Unported);
        assert_eq!(c.route(&ask("GET", "/api/text-layouts", b"")).unwrap_err(), Reason::Passed("/api/text-layouts"));
        assert!(c.route(&ask("GET", "/api/version", b"")).is_ok());
        assert!(c.handle(&ask("GET", "/api/no-such-route", b"")).is_none());
        // 数える: 最初の 1 回と、その後は 100 回ごとだけ記録に残す。画面の部品・/api/ でない問い合わせは数えない
        let a = ask("GET", "/api/no-such-route", b"");
        let first = c.count_fallback(&a, Reason::Unported).unwrap();
        assert_eq!(first, ("method=GET route=/api/no-such-route kind=unported".to_string(), 1));
        for _ in 2..100 {
            assert!(c.count_fallback(&a, Reason::Unported).is_none());
        }
        assert_eq!(c.count_fallback(&a, Reason::Unported).unwrap().1, 100);
        assert!(c.count_fallback(&a, Reason::Unported).is_none());
        // 行き先ごと・理由ごとに別に数える
        let p = c.count_fallback(&ask("POST", "/api/x/7", b""), Reason::Passed("/api/x/<id>")).unwrap();
        assert_eq!(p, ("method=POST route=/api/x/<id> kind=passed".to_string(), 1));
        assert!(c.count_fallback(&ask("GET", "/static/app.js", b""), Reason::Unported).is_none());
        assert!(c.count_fallback(&ask("GET", "/", b""), Reason::Unported).is_none());
    }

    #[test]
    fn fallback_keys_are_bounded() {
        let c = Core::new();
        for i in 0..FALLBACK_KEYS_MAX {
            assert!(c.count_fallback(&ask("GET", &format!("/api/p{i}"), b""), Reason::Unported).is_some());
        }
        // 上限を超えた新しい道は、1 つの「他」へまとめる
        let over = c.count_fallback(&ask("GET", "/api/new-one", b""), Reason::Unported).unwrap();
        assert_eq!(over, ("method=* route=(他) kind=other".to_string(), 1));
        assert_eq!(
            c.count_fallback(&ask("GET", "/api/p0", b""), Reason::Unported),
            None,
            "すでに数えている道は、そのまま数える（2 回目は記録に残さない）"
        );
    }
}
