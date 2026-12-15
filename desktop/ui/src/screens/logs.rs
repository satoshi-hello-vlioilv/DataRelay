//! ログ・診断の面（Web の `#logs`。static/app.js の「ログ・診断」の塊＝`loadLog`・`paintLogRuns`・`paintLogRun`・`paintMonitor`・`paintDiagChip` を写す）。
//!
//! 上の帯（アプリ監視・事前診断）、左に実行の記録（日ごと・失敗だけ）、右に選んだ実行のログ。読み解き（model）は `logmodel.rs`（GPUI なし。Web と同じ答えを試験で確かめる）。
//!
//! 動くもの: 実行の選び・「失敗だけ」・報告用にコピー・全文コピー・読み直し（`/api/log`）・探す言葉と種類・レベルの絞り込み（`Filter`）・
//! 「その他」の一覧（読み直す・コピー・区切る・保存期間・消す）・「消す」と取り消せない操作の前の確かめ（`Confirm`）・アプリ監視の詳細の小窓。
//! 診断を実行: 中身（`POST /api/validate`）を裏の糸で呼び、帯の札と字を替えて `Diagnosed` で窓へ知らせる（診断の小窓は `diagnostic.rs`）。

use super::logmodel::{self as lm, Entry, ReportParts, Run, RunKind};
use crate::backend::Backend;
use crate::parts::{self, checkbox, keep, mono_font, pill, select_box, sh, squeeze, tool_button, Kind, ListBar, Tone, VBar};
use crate::scene::Scene;
use crate::theme::{self, c, size};
use gpui::{
    div, list, prelude::*, px, AnyView, App, ClipboardItem, Context, FontWeight, IntoElement, ListAlignment, ListOffset, ListState, Render,
    Window,
};
use std::sync::Arc;

/// 帯の「アプリ監視」（`paintMonitor` が出す字の元）。`/api/desktop-status` の答えと往復時間から作る（`from_status`）。
#[derive(Clone, Debug, Default)]
pub struct Monitor {
    pub alive: bool,
    pub pid: Option<u64>,
    pub python: Option<String>,
    pub bits: Option<u32>,
    pub version: Option<String>,
    pub latency_ms: Option<u64>,
    pub restarts: u64,
    pub last_restart: String,
    /// exe の置き場（言葉にした物。`MON_PLACE`）
    pub place: String,
    /// 小窓の足元の説明（`mon-detail`）
    pub detail: String,
    /// 最終確認の時刻（`HH:MM:SS`）
    pub checked: String,
}

/// 窓の `desktop-status` の `place` を言葉に（`MON_PLACE`）。
fn place_name(p: &str) -> String {
    match p {
        "local" => "手元（共有の中身を読む）",
        "beside" => "アプリのフォルダー",
        "env" => "指定の場所",
        "installed" => "このPCの写し（配布）",
        _ => "—",
    }
    .to_string()
}

/// `monTime`（`YYYY-MM-DD HH:MM:SS` → `M/D HH:MM:SS`。読めなければそのまま。空は「—」）。
fn mon_time(s: &str) -> String {
    if s.is_empty() {
        return "—".into();
    }
    let n = |r: std::ops::Range<usize>| s.get(r).and_then(|x| x.parse::<u32>().ok());
    match (n(5..7), n(8..10), s.get(11..19)) {
        (Some(m), Some(d), Some(t)) if s.len() >= 19 => format!("{m}/{d} {t}"),
        _ => s.to_string(),
    }
}

impl Monitor {
    /// `/api/desktop-status` の答えと、往復時間（ms。測れなければ None）と、いまの時刻（`HH:MM:SS`）から。
    pub fn from_status(st: &serde_json::Value, latency_ms: Option<u64>, now: &str) -> Monitor {
        let b = &st["backend"];
        let alive = st["alive"].as_bool().unwrap_or(false) && latency_ms.is_some();
        let mut place = place_name(st["place"].as_str().unwrap_or(""));
        if let Some(f) = st["updated_from"].as_str().filter(|x| !x.is_empty()) {
            place += &format!("・{f} から入れ替え済み");
        }
        if let Some(f) = st["release_note"].as_str().filter(|x| !x.is_empty()) {
            place += &format!("・{f} にそろえた");
        }
        let detail = if alive {
            match st["resident_reason"].as_str().filter(|x| !x.is_empty()) {
                Some(r) => format!("通知領域に常駐しています（{r}）。"),
                None => "窓が中身を見張っています。止まったときは自動で起こし直します。".into(),
            }
        } else {
            "中身が答えていません。窓が起こし直しています。".into()
        };
        Monitor {
            alive,
            pid: b["pid"].as_u64(),
            python: b["python"].as_str().filter(|x| !x.is_empty()).map(str::to_string),
            bits: b["bits"].as_u64().map(|x| x as u32),
            version: b["version"].as_str().filter(|x| !x.is_empty()).map(str::to_string),
            latency_ms,
            restarts: st["restarts"].as_u64().unwrap_or(0),
            last_restart: st["last_restart"].as_str().unwrap_or("").to_string(),
            place,
            detail,
            checked: now.to_string(),
        }
    }

    /// (札の色の名前, 札の字)。`alive` なら正常、そうでなければ起こし直し中。
    pub fn status(&self) -> (Tone, &'static str) {
        if self.alive {
            (Tone::Ok, "正常")
        } else {
            (Tone::Warn, "起こし直し中")
        }
    }

    /// 帯の字（`mon-facts`）。
    pub fn facts(&self) -> String {
        if !self.alive {
            return "中身が答えていません。窓が起こし直しています。".into();
        }
        [
            self.pid.map(|p| format!("中身 pid {p}")),
            self.python.as_ref().map(|_| format!("Python {}bit", self.bits.map_or("?".to_string(), |b| b.to_string()))),
            self.latency_ms.map(|l| format!("往復 {l}ms")),
            Some(format!("起こし直し {}回", self.restarts)),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ")
    }

    /// 小窓の 8 つの欄（見出し, 値）。`#mon-more` の `hb-grid` の並びのまま。
    pub fn cells(&self) -> Vec<(&'static str, String)> {
        let python = self.python.as_ref().map_or("—".to_string(), |p| {
            let tail = p.rsplit(['\\', '/']).take(3).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\\");
            format!("{tail}（{} bit）", self.bits.map_or("?".to_string(), |b| b.to_string()))
        });
        vec![
            ("中身の pid", self.pid.map_or("—".to_string(), |p| p.to_string())),
            ("Python", python),
            ("中身の版", self.version.clone().unwrap_or_else(|| "—".into())),
            ("往復時間", self.latency_ms.map_or("—".to_string(), |l| format!("{l}ms"))),
            ("起こし直し", format!("{}回", self.restarts)),
            ("最後の起こし直し", mon_time(&self.last_restart)),
            ("exe の置き場", if self.place.is_empty() { "—".into() } else { self.place.clone() }),
            ("最終確認", if self.checked.is_empty() { "—".into() } else { self.checked.clone() }),
        ]
    }
}

/// 事前診断の札（`paintDiagChip`）。まだ診断していなければ「事前診断 まだ」。
#[derive(Clone, Debug)]
pub struct DiagChip {
    pub label: String,
    pub tone: Tone,
}

impl DiagChip {
    pub fn not_yet() -> Self {
        DiagChip { label: "事前診断 まだ".into(), tone: Tone::Plain }
    }

    /// `ok`・警告の数・エラーの数から。
    pub fn from_counts(ok: bool, warning: u64, error: u64) -> Self {
        if ok {
            if warning > 0 {
                DiagChip { label: format!("事前診断 注意 {warning}"), tone: Tone::Warn }
            } else {
                DiagChip { label: "事前診断 OK".into(), tone: Tone::Ok }
            }
        } else {
            DiagChip { label: format!("事前診断 要修正 {error}"), tone: Tone::Ng }
        }
    }
}

/// 「エラー・注意へ」を押したときの行き先（エラー・注意の行が `count` 個あるとき、前の位置 `at` の次。無ければ最初。最後の次は最初）。
fn next_issue_index(count: usize, at: Option<usize>) -> Option<usize> {
    (count > 0).then(|| at.map_or(0, |i| (i + 1) % count))
}

const DIAG_FACTS: &str = "接続・API・RNE の置き場をまとめて確かめます";
/// 見えている行の上下に、あらかじめ測って用意しておく高さ（送ったときに行が遅れて出ないように）
const LINES_OVERDRAW: f32 = 400.0;

/// 種類の選び（`#log-filter-kind`）。(値, 字)
pub const KINDS: [(&str, &str); 7] = [
    ("all", "すべての種類"),
    ("execution", "実行処理"),
    ("setting", "設定変更"),
    ("queue", "実行キュー"),
    ("performance", "性能計測"),
    ("publish", "公開処理"),
    ("error", "エラー"),
];
/// レベルの選び（`#log-filter-level`）。
pub const LEVELS: [(&str, &str); 4] = [("all", "すべてのレベル"), ("info", "INFO"), ("warning", "WARNING"), ("error", "ERROR")];
/// 保存期間の選び（`#log-retention-days`）。
pub const RETENTION: [(u32, &str); 4] = [(7, "7日"), (30, "30日"), (90, "90日"), (365, "1年")];

/// ログの絞り込み（`logMatches`）。探す言葉は大小を区別せず、種類・レベルは「すべて」か一致。
#[derive(Clone, Debug, PartialEq)]
pub struct Filter {
    pub text: String,
    pub kind: String,
    pub level: String,
}

impl Default for Filter {
    fn default() -> Self {
        Filter { text: String::new(), kind: "all".into(), level: "all".into() }
    }
}

impl Filter {
    pub fn matches(&self, e: &Entry) -> bool {
        let line = e.raw.join("\n");
        let q = self.text.trim().to_lowercase();
        (q.is_empty() || line.to_lowercase().contains(&q))
            && (self.kind == "all" || lm::line_kind(&line) == self.kind)
            && (self.level == "all" || lm::line_level(&line) == self.level)
    }
}

/// 開いている小窓（同時に 1 つ。外を押すか、もう一度押すと閉じる）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pop {
    Kind,
    Level,
    More,
    Monitor,
    Retention,
}

/// 取り消せない操作（確かめてから行う）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    DeleteRun,
    DeleteShown,
    DeleteOld(u32),
    ClearAll,
    /// いまのログを区切り、新しいログを始める（取り消せない）
    Rotate,
}

/// 取り消せない操作の前の確かめ（Web の `confirm()` と同じ文）。
#[derive(Clone, Debug, PartialEq)]
pub struct Confirm {
    pub text: String,
    pub action: Action,
}

pub struct LogsView {
    runs: Vec<Run>,
    selected: String,
    only_bad: bool,
    monitor: Monitor,
    diag: DiagChip,
    /// 「今日」（`YYYY-MM-DD`）。日の見出しの「今日」に使う
    today: String,
    list_bar: VBar,
    /// 右のログの行（`gpui::list`＝見えている行だけを描く。何十万行でも重くならない）
    lines: ListState,
    lines_bar: ListBar,
    /// 右のログに出している行（選んだ実行の記録の番号）。絞り込み・実行の選び・読み直しで変わったときだけ作り直す
    shown: Vec<usize>,
    shown_key: Option<(u64, String, Filter)>,
    /// `/api/log` を読み直した回数（`shown` の作り直しの目印）
    generation: u64,
    /// 「↓ エラー・注意へ」で、いま光らせている行（`shown` の中の位置）と、押した回数ぶんの位置
    issue_at: Option<usize>,
    focus_line: Option<usize>,
    /// 一覧が送られたら描き直すよう、`ListState` へ結んだか
    lines_hooked: bool,
    /// 帯の事前診断の字（まだ診断していないときは案内）と、診断中か・最後の答え
    diag_facts: String,
    diag_running: bool,
    diag_last: Option<serde_json::Value>,
    /// 診断を終えた時刻の字（`HH:MM`）を返す関数。窓が渡す（無ければ時刻は添えない）
    clock: Option<fn() -> String>,
    /// 環境の欄（報告用にコピーに入る）
    env: Vec<(String, String)>,
    /// 絞り込み（探す言葉・種類・レベル）
    filter: Filter,
    /// 探す言葉の入力欄（日本語入力に対応した入力部品）
    search: Option<gpui::Entity<gpui_component::input::InputState>>,
    pop: Option<Pop>,
    confirm: Option<Confirm>,
    /// 知らせ（Web の toast）。次の操作まで出す
    notice: Option<String>,
    /// 保存期間（日）
    retention: u32,
    /// `/api/log` の答えの全文と大きさの行（`renderLogSize`）
    text: String,
    size_line: String,
    backend: Option<Arc<Backend>>,
}

impl LogsView {
    pub fn new(text: &str, monitor: Monitor, diag: DiagChip, today: &str) -> Self {
        let runs = lm::build_runs(&lm::parse_entries(text));
        let selected = runs.iter().find(|r| r.kind == RunKind::Run).or(runs.first()).map(|r| r.key.clone()).unwrap_or_default();
        LogsView {
            runs,
            selected,
            only_bad: false,
            monitor,
            diag,
            today: today.to_string(),
            list_bar: VBar::new(),
            lines: ListState::new(0, ListAlignment::Top, px(LINES_OVERDRAW)),
            lines_bar: ListBar::new(),
            shown: vec![],
            shown_key: None,
            generation: 0,
            issue_at: None,
            focus_line: None,
            lines_hooked: false,
            diag_facts: DIAG_FACTS.to_string(),
            diag_running: false,
            diag_last: None,
            clock: None,
            env: vec![],
            filter: Filter::default(),
            search: None,
            pop: None,
            confirm: None,
            notice: None,
            retention: 30,
            text: text.to_string(),
            size_line: String::new(),
            backend: None,
        }
    }

    /// 診断を終えた時刻（`HH:MM`）を返す関数を渡す（`paintDiagChip` の「14:05 · 正常 …」の頭）。
    pub fn with_clock(mut self, f: fn() -> String) -> Self {
        self.clock = Some(f);
        self
    }

    /// 中身につなぐ（読み直す・消す・区切る・診断する）。つながなければ、それらは何もしない。
    pub fn with_backend(mut self, b: Arc<Backend>) -> Self {
        self.backend = Some(b);
        self
    }

    /// 中身（`/api/log`）から読み直す（`loadLog`）。選んでいた実行は、あれば残す。
    pub fn reload(&mut self, backend: &Backend) {
        let d = backend.get("/api/log").unwrap_or_default();
        self.text = d["text"].as_str().unwrap_or("").to_string();
        self.size_line = size_line(&d);
        self.runs = lm::build_runs(&lm::parse_entries(&self.text));
        self.generation += 1;
        if !self.runs.iter().any(|r| r.key == self.selected) {
            self.selected =
                self.runs.iter().find(|r| r.kind == RunKind::Run).or(self.runs.first()).map(|r| r.key.clone()).unwrap_or_default();
        }
    }

    fn reload_self(&mut self) {
        if let Some(b) = self.backend.clone() {
            self.reload(&b);
        }
    }

    /// 選んだ実行の、絞り込みに合う記録。
    fn visible(&self) -> Vec<&Entry> {
        self.selected_run().map(|r| r.entries.iter().filter(|e| self.filter.matches(e)).collect()).unwrap_or_default()
    }

    /// 表示中の行（`logVisibleLines`）。
    fn visible_lines(&self) -> Vec<String> {
        self.visible().iter().flat_map(|e| e.raw.iter().cloned()).collect()
    }

    /// 右に出す行（選んだ実行の、絞り込みに合う記録の番号）を、変わっていたときだけ作り直す。作り直したら「エラー・注意へ」の位置も戻す（Web の `logIssueAt=-1`）。
    fn sync_lines(&mut self) {
        let key = (self.generation, self.selected.clone(), self.filter.clone());
        if self.shown_key.as_ref() == Some(&key) {
            return;
        }
        self.shown = self
            .selected_run()
            .map(|r| r.entries.iter().enumerate().filter(|(_, e)| self.filter.matches(e)).map(|(i, _)| i).collect())
            .unwrap_or_default();
        self.shown_key = Some(key);
        self.issue_at = None;
        self.focus_line = None;
        self.lines.reset(self.shown.len());
    }

    /// 出している行のうち、エラー・注意の行の位置（`.lg-ln.is-issue:not([hidden])`）。
    fn issue_positions(&self) -> Vec<usize> {
        let Some(r) = self.selected_run() else { return vec![] };
        self.shown.iter().enumerate().filter(|(_, &i)| r.entries.get(i).is_some_and(lm::is_issue)).map(|(p, _)| p).collect()
    }

    /// 「↓ エラー・注意へ」（`gotoNextIssue`）。押すたびに次のエラー・注意の行へ移り、その行を光らせる。最後の次は最初へ戻る。
    pub fn next_issue(&mut self) {
        self.sync_lines();
        let issues = self.issue_positions();
        let Some(at) = next_issue_index(issues.len(), self.issue_at) else { return };
        let pos = issues[at];
        self.issue_at = Some(at);
        self.focus_line = Some(pos);
        // 行の真ん中へ（`scrollIntoView({block:'center'})`）。行の高さは折り返しで違うので、行の頭へ送ってから見える高さの半分だけ戻す
        let half = self.lines.viewport_bounds().size.height / 2.0;
        self.lines.scroll_to(ListOffset { item_ix: pos, offset_in_item: px(0.0) });
        self.lines.scroll_by(-(half - px(9.0)));
    }

    /// 「診断を実行」（`#validate`）。中身（`POST /api/validate`）を裏の糸で呼び、終わったら帯の札と字を替え、`Diagnosed` で窓へ知らせる。
    /// 診断中は押せない（二重に走らせない）。中身につながっていなければ何もしない。
    pub fn run_diagnostic(&mut self, cx: &mut Context<Self>) {
        let Some(b) = self.backend.clone() else { return };
        if self.diag_running {
            return;
        }
        self.diag_running = true;
        self.notice = None;
        let task = cx.background_spawn(async move { b.post("/api/validate", &serde_json::json!({})) });
        cx.spawn(async move |this, cx| {
            let answer = task.await;
            this.update(cx, |this, cx| this.finish_diagnostic(answer, cx)).ok();
        })
        .detach();
        cx.notify();
    }

    /// 診断の答えを受ける（`#validate` の `renderDiagnostics` の前半＝`paintDiagChip`）。失敗は知らせ（toast）に出す。
    pub fn finish_diagnostic(&mut self, answer: Result<serde_json::Value, String>, cx: &mut Context<Self>) {
        self.diag_running = false;
        match answer {
            Ok(v) if v["error"].is_null() => {
                self.apply_diagnostic(&v);
                self.diag_last = Some(v);
                cx.emit(LogsEvent::Diagnosed);
            }
            Ok(v) => self.notice = Some(v["error"].as_str().unwrap_or("診断に失敗しました").to_string()),
            Err(e) => self.notice = Some(if e.is_empty() { "診断に失敗しました".into() } else { e }),
        }
        cx.notify();
    }

    /// 診断の答えから、帯の札と字を替える（`paintDiagChip`）。
    pub fn apply_diagnostic(&mut self, v: &serde_json::Value) {
        let n = |k: &str| v["counts"][k].as_u64().unwrap_or(0);
        let (ok, warning, error) = (n("ok"), n("warning"), n("error"));
        self.diag = DiagChip::from_counts(v["ok"].as_bool().unwrap_or(false), warning, error);
        let at = self.clock.map(|f| format!("{} · ", f())).unwrap_or_default();
        self.diag_facts = format!("{at}正常 {ok} · 注意 {warning} · 要修正 {error}");
    }

    /// 最後の診断の答え（`/api/validate` の JSON）。窓が事前診断結果の窓を開くのに使う。
    pub fn last_diagnostic(&self) -> Option<&serde_json::Value> {
        self.diag_last.as_ref()
    }

    /// 光らせている行の位置（試験・撮影用）。
    pub fn focused_line(&self) -> Option<usize> {
        self.focus_line
    }

    /// 取り消せない操作の確かめを出す（`confirm()` の文は Web と同じ）。対象が無ければ知らせだけ。
    pub fn ask(&mut self, action: Action) {
        self.pop = None;
        let text = match action {
            Action::DeleteRun => {
                let Some(r) = self.selected_run() else { return };
                let name = if r.kind == RunKind::Run { format!("実行指令 {}", r.no) } else { "その他の記録".to_string() };
                format!("「{name}」のログ（{}行）を消しますか？", r.entries.len())
            }
            Action::DeleteShown => {
                let n = self.visible_lines().len();
                if n == 0 {
                    self.notice = Some("対象のログがありません".into());
                    return;
                }
                format!("表示中の{n}行を消しますか？")
            }
            Action::DeleteOld(days) => format!("{days}日より古いログを消しますか？"),
            Action::ClearAll => "ログをすべて消しますか？".to_string(),
            Action::Rotate => "いまのログを区切り、新しいログを始めますか？\n（これまでのぶんは app.1.log として残ります）".to_string(),
        };
        self.confirm = Some(Confirm { text, action });
    }

    /// 確かめを通った操作を行う（`deleteLogRows`・`delete-old`・`clear`）。中身が答えなければ失敗の知らせ。
    pub fn run_confirmed(&mut self) {
        let Some(Confirm { action, .. }) = self.confirm.take() else { return };
        if action == Action::Rotate {
            return self.rotate();
        }
        let Some(b) = self.backend.clone() else { return };
        let lines = |v: Vec<String>| serde_json::json!({ "lines": v });
        self.notice = Some(match action {
            Action::DeleteRun => {
                let l = self.selected_run().map(|r| r.entries.iter().flat_map(|e| e.raw.iter().cloned()).collect()).unwrap_or_default();
                match b.post("/api/log/delete-lines", &lines(l)) {
                    Ok(v) if v["error"].is_null() => "この実行のログを消しました".into(),
                    _ => "ログを消せませんでした".into(),
                }
            }
            Action::DeleteShown => match b.post("/api/log/delete-lines", &lines(self.visible_lines())) {
                Ok(v) if v["error"].is_null() => "表示中の行を消しました".into(),
                _ => "ログを消せませんでした".into(),
            },
            Action::DeleteOld(days) => match b.post("/api/log/delete-old", &serde_json::json!({ "days": days })) {
                Ok(v) if v["error"].is_null() => format!("{}行の古いログを消しました", v["removed"].as_u64().unwrap_or(0)),
                Ok(v) => v["error"].as_str().unwrap_or("古いログを消せませんでした").to_string(),
                Err(_) => "古いログを消せませんでした".into(),
            },
            Action::ClearAll => match b.post("/api/log/clear", &serde_json::json!({})) {
                Ok(v) if v["error"].is_null() => "ログを消しました".into(),
                _ => "ログを消せませんでした".into(),
            },
            Action::Rotate => unreachable!("区切りは上で行った"),
        });
        self.reload(&b);
    }

    /// 「いまここで区切る」（`rotate-log`）。確かめを通ったあと。
    pub fn rotate(&mut self) {
        let Some(b) = self.backend.clone() else { return };
        self.notice = Some(match b.post("/api/log/rotate", &serde_json::json!({})) {
            Ok(v) if v["rotated"].as_bool() == Some(true) => format!("ログを区切りました（{}MB）", v["size_mb"]),
            Ok(v) if v["error"].is_null() => "区切るほど溜まっていません".into(),
            Ok(v) => v["error"].as_str().unwrap_or("区切れませんでした").to_string(),
            Err(_) => "区切れませんでした".into(),
        });
        self.reload(&b);
    }

    fn toggle(&mut self, p: Pop) {
        self.notice = None;
        self.pop = if self.pop == Some(p) { None } else { Some(p) };
    }

    pub fn set_filter(&mut self, f: Filter) {
        self.filter = f;
    }

    pub fn select_index(&mut self, i: usize) {
        if let Some(r) = self.runs.get(i) {
            self.selected = r.key.clone();
        }
    }

    pub fn set_env(&mut self, env: Vec<(String, String)>) {
        self.env = env;
    }

    fn selected_run(&self) -> Option<&Run> {
        self.runs.iter().find(|r| r.key == self.selected)
    }

    /// 左の一覧に出す実行（「失敗だけ」なら、失敗・中断だけ）。
    fn shown_runs(&self) -> Vec<&Run> {
        self.runs
            .iter()
            .filter(|r| !self.only_bad || (r.kind == RunKind::Run && (r.state == "ng" || r.failed > 0 || r.state == "cancelled")))
            .collect()
    }

    fn report(&self, parts: ReportParts) -> Option<String> {
        self.selected_run().map(|r| lm::report_text(r, parts, Some(&self.env), 3))
    }
}

/// 窓へ知らせる押された物（窓が受けて、診断・監視の確かめを始める）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogsEvent {
    /// 小窓の「今すぐ確認」
    CheckMonitor,
    /// 診断が終わった（答えは `LogsView::last_diagnostic`。窓が `diagnostic::parse` で事前診断結果の窓を開く）
    Diagnosed,
}

impl gpui::EventEmitter<LogsEvent> for LogsView {}

impl LogsView {
    /// 探す言葉の入力欄を作る（日本語入力に対応した部品。窓のあるところ＝`Window` が要る）。打つたびに絞り込みが変わる。
    pub fn init_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use gpui_component::input::{InputEvent, InputState};
        let state = cx.new(|cx| InputState::new(window, cx).placeholder(SEARCH_HINT));
        cx.subscribe_in(&state, window, |this: &mut Self, st, ev: &InputEvent, _, cx| {
            if matches!(ev, InputEvent::Change) {
                this.filter.text = st.read(cx).value().to_string();
                cx.notify();
            }
        })
        .detach();
        self.search = Some(state);
    }

    /// 探す言葉を入れる（`showJobLogRun`＝対象の「ログを見る」が、対象の名前で絞るときに使う）。
    pub fn set_search(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.filter.text = text.to_string();
        if let Some(st) = &self.search {
            st.update(cx, |st, cx| st.set_value(text.to_string(), window, cx));
        }
    }
}

const SEARCH_HINT: &str = "対象名・工程・エラーの言葉で探す";

/// 「その他」の中の大きさの行（`renderLogSize`）。
fn size_line(d: &serde_json::Value) -> String {
    let n = d["older"].as_array().map_or(0, Vec::len);
    let clipped = d["clipped"].as_bool().unwrap_or(false);
    let num = |k: &str| match &d[k] {
        serde_json::Value::Null => "0".to_string(),
        v => v.to_string(),
    };
    format!(
        "{}MB{}{}",
        num("size_mb"),
        if clipped { format!("（末尾{}MBを表示）", num("window_mb")) } else { "（全体を表示）".to_string() },
        if n > 0 { format!(" / 前のログ {n}本") } else { String::new() }
    )
}

/// `YYYY-MM-DD` → 「MM/DD」（日の見出し）。
fn day_label(ts: &str) -> String {
    let d = ts.get(..10).unwrap_or("");
    if d.is_empty() {
        "時刻なし".into()
    } else {
        d.get(5..).unwrap_or("").replace('-', "/")
    }
}

fn run_item(r: &Run, on: bool) -> gpui::Stateful<gpui::Div> {
    let (tone_name, label) = lm::run_state(r);
    let ng = tone_name == "ng";
    let other = tone_name == "n";
    let time = r.ts.get(11..16).unwrap_or("");
    let sub = if r.kind == RunKind::Run {
        format!(
            "{}{}{}",
            r.seconds.map_or(String::new(), |s| format!("{s}秒")),
            if r.rows > 0.0 { format!(" · {}行", lm::thousands(r.rows)) } else { String::new() },
            if r.issues > 0 { format!(" · エラー・注意 {}", r.issues) } else { String::new() },
        )
    } else {
        format!("{}行", r.entries.len())
    };
    let bg = if on {
        if ng {
            0xfdf1ef
        } else {
            0xe8f4f6
        }
    } else if other {
        0xfafcfc
    } else {
        theme::SURFACE
    };
    let line = if on {
        0x9fcbd6
    } else if ng {
        0xf0d3ce
    } else {
        0xe6edf0
    };
    div()
        .id(sh(format!("run-{}", r.key)))
        .relative()
        .flex_none()
        .flex()
        .flex_col()
        .gap(px(2.0))
        .px(px(10.0))
        .py(px(8.0))
        .rounded(px(8.0))
        .border_1()
        .border_color(c(line))
        .bg(c(bg))
        .overflow_hidden()
        .cursor_pointer()
        .when(on, |d| d.child(div().absolute().left_0().top_0().bottom_0().w(px(3.0)).bg(c(if ng { theme::BAD } else { theme::BLUE }))))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(keep(div()).font_family(mono_font()).text_size(px(12.5)).text_color(c(0x33505c)).child(sh(time)))
                .child(keep(div()).text_size(px(10.5)).text_color(c(theme::MUTED)).child(if r.kind == RunKind::Run {
                    sh(lm::trigger_name(&r.trigger))
                } else {
                    sh("記録")
                }))
                .child(div().flex_1())
                .child(pill(&label, Tone::from_name(tone_name), true)),
        )
        .child(
            parts::ellipsis(div()).text_size(px(12.5)).font_weight(FontWeight::BOLD).text_color(c(theme::NAVY)).child(sh(lm::run_title(r))),
        )
        .child(div().text_size(px(size::SMALL)).text_color(c(theme::MUTED)).child(sh(sub)))
}

fn job_chip(j: &lm::Job) -> gpui::Div {
    let (tone, label) = match j.state.as_str() {
        "ok" => (Tone::Ok, "成功"),
        "ng" => (Tone::Ng, "失敗"),
        _ => (Tone::Run, "途中"),
    };
    let tail = if j.state == "ng" { Some(j.error.clone()) } else { j.rows.map(|v| format!("{}行", lm::thousands(v))) };
    let ng = j.state == "ng";
    keep(div())
        .flex()
        .items_center()
        .gap(px(6.0))
        .max_w_full()
        .pl(px(4.0))
        .pr(px(8.0))
        .py(px(3.0))
        .rounded(px(7.0))
        .border_1()
        .border_color(c(if ng { 0xf0d3ce } else { 0xe6edf0 }))
        .bg(c(if ng { 0xfdf6f5 } else { theme::SURFACE }))
        .text_size(px(12.0))
        .child(pill(label, tone, true).px(px(7.0)).py(px(2.0)))
        .child(div().font_weight(FontWeight::BOLD).text_color(c(theme::NAVY)).child(sh(j.name.clone())))
        .children(tail.map(|t| {
            parts::ellipsis(div()).text_size(px(size::SMALL)).text_color(c(if ng { 0xa5372c } else { theme::MUTED })).child(sh(t))
        }))
}

fn log_line(e: &Entry, focus: bool) -> gpui::Div {
    let (bg, fg, lv) = match e.level.as_str() {
        "ERROR" => (Some(0x4a1f1f), 0xffd9d4, 0xff9b8f),
        "WARNING" => (Some(0x3f3418), 0xfde9b8, 0xf3c55b),
        _ => (None, 0xd7e6ec, 0xd7e6ec),
    };
    let ts = format!("{}{}", e.ts.get(11..).unwrap_or(""), if e.ms.is_empty() { String::new() } else { format!(",{}", e.ms) });
    div()
        .relative()
        .flex()
        .w_full()
        .gap(px(8.0))
        .px(px(12.0))
        .py(px(1.0))
        .text_color(c(fg))
        .when_some(bg, |d, b| d.bg(c(b)))
        // 光らせた行（`.is-focus` の内側の輪。行の大きさは変えない）
        .children(focus.then(|| div().absolute().top_0().left_0().size_full().border_2().border_color(c(0x66d1dd))))
        .child(keep(div()).w(px(100.0)).text_color(c(0x7fa3b3)).child(sh(ts)))
        .child(keep(div()).w(px(66.0)).font_weight(FontWeight::BLACK).text_color(c(lv)).child(sh(if e.level == "INFO" {
            String::new()
        } else {
            e.level.clone()
        })))
        .child(squeeze(div()).flex_1().child(sh(e.msg.clone())))
}

impl LogsView {
    /// 探す言葉の入力欄（`#log-filter-text`）。入力部品が無い（まだ作っていない）ときは、見た目だけ。
    fn search_box(&self) -> gpui::Div {
        let frame = keep(div())
            .w(px(420.0))
            .h(px(30.0))
            .flex()
            .items_center()
            .px(px(8.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(c(theme::FIELD_LINE))
            .bg(c(theme::SURFACE))
            .text_size(px(12.0));
        match &self.search {
            Some(st) => frame.child(
                gpui_component::input::Input::new(st)
                    .appearance(false)
                    .bordered(false)
                    .focus_bordered(false)
                    .font_family(theme::font_family()),
            ),
            None => frame.text_color(c(0x9aa9b2)).child(SEARCH_HINT),
        }
    }

    /// 種類・レベルの選び（押すと一覧が開き、選ぶと絞り込みが変わる）。
    fn select_popover(&self, cx: &mut Context<Self>, which: Pop, width: f32) -> gpui::Div {
        let (list, now): (Vec<(&'static str, &'static str)>, &str) = match which {
            Pop::Kind => (KINDS.to_vec(), &self.filter.kind),
            _ => (LEVELS.to_vec(), &self.filter.level),
        };
        let current = list.iter().find(|(k, _)| k == &now).map_or("", |(_, l)| l);
        let id = if which == Pop::Kind { "sel-kind" } else { "sel-level" };
        let anchor =
            div().id(id).cursor_pointer().child(select_box(current, Some(width), 30.0)).on_click(cx.listener(move |this, _, _, cx| {
                this.toggle(which);
                cx.notify();
            }));
        let card = (self.pop == Some(which)).then(|| {
            parts::menu_card(width.max(150.0)).children(list.into_iter().map(|(value, label)| {
                let on = value == now;
                div()
                    .id(sh(format!("{id}-{value}")))
                    .child(parts::menu_item(label, false, on).child(div().flex_1()).children(on.then(|| div().child("✓"))))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if which == Pop::Kind {
                            this.filter.kind = value.to_string();
                        } else {
                            this.filter.level = value.to_string();
                        }
                        this.pop = None;
                        cx.notify();
                    }))
            }))
        });
        parts::popover(anchor, card.map_or_else(|| div().into_any_element(), |c| c.into_any_element()))
    }

    /// 「その他 ▾」の一覧（`#log-more-pop`）。
    fn more_popover(&self, cx: &mut Context<Self>) -> gpui::Div {
        let anchor = div().id("log-more").cursor_pointer().child(tool_button("その他 ▾", Kind::Secondary)).on_click(cx.listener(
            |this, _, _, cx| {
                this.toggle(Pop::More);
                cx.notify();
            },
        ));
        let item = |id: &'static str, label: &'static str, danger: bool, f: fn(&mut LogsView, &mut Context<LogsView>)| {
            div().id(id).child(parts::menu_item(label, danger, false)).on_click(cx.listener(move |this, _, _, cx| {
                this.pop = None;
                f(this, cx);
                cx.notify();
            }))
        };
        let days = self.retention;
        let retention = div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .px(px(10.0))
            .h(px(32.0))
            .text_color(c(theme::NAVY))
            .child(div().text_size(px(12.0)).child("保存期間"))
            .children(RETENTION.iter().map(|(d, label)| {
                let (d, on) = (*d, *d == days);
                div()
                    .id(sh(format!("ret-{d}")))
                    .cursor_pointer()
                    .px(px(8.0))
                    .py(px(3.0))
                    .rounded(px(6.0))
                    .border_1()
                    .border_color(c(if on { theme::BLUE } else { theme::SECONDARY_LINE }))
                    .bg(c(if on { 0xe8f4f6 } else { theme::SECONDARY_BG }))
                    .text_size(px(12.0))
                    .text_color(c(if on { theme::BLUE_DARK } else { theme::SECONDARY_TEXT }))
                    .child(*label)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.retention = d;
                        cx.notify();
                    }))
            }));
        let card = (self.pop == Some(Pop::More)).then(|| {
            parts::menu_card(300.0)
                .child(item("m-reload", "読み直す", false, |t, _| t.reload_self()))
                .child(item("m-copy-all", "ログ全体をコピー", false, |t, cx| {
                    t.reload_self();
                    cx.write_to_clipboard(ClipboardItem::new_string(t.text.clone()));
                    t.notice = Some("ログ全体を写しました".into());
                }))
                .child(item("m-copy-shown", "表示中の行をコピー", false, |t, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(t.visible_lines().join("\n")));
                    t.notice = Some("表示中の行を写しました".into());
                }))
                .child(parts::menu_rule())
                .child(
                    div()
                        .px(px(10.0))
                        .py(px(4.0))
                        .font_family(mono_font())
                        .text_size(px(11.0))
                        .text_color(c(theme::MUTED))
                        .child(sh(if self.size_line.is_empty() { "—".to_string() } else { self.size_line.clone() })),
                )
                .child(item("m-rotate", "いまここで区切る", false, |t, _| t.ask(Action::Rotate)))
                .child(parts::menu_rule())
                .child(retention)
                .child(item("m-del-old", "保存期間より古いログを消す", true, |t, _| t.ask(Action::DeleteOld(t.retention))))
                .child(item("m-del-shown", "表示中の行を消す", true, |t, _| t.ask(Action::DeleteShown)))
                .child(item("m-clear", "ログをすべて消す", true, |t, _| t.ask(Action::ClearAll)))
        });
        parts::popover(anchor, card.map_or_else(|| div().into_any_element(), |c| c.into_any_element()))
    }

    /// 「アプリ監視の詳細 ▾」と、その小窓（`#mon-more`）。
    fn monitor_popover(&self, cx: &mut Context<Self>) -> gpui::Div {
        let anchor = div()
            .id("mon-open")
            .cursor_pointer()
            .child(keep(div()).text_size(px(12.0)).font_weight(FontWeight::BOLD).text_color(c(theme::BLUE)).child("アプリ監視の詳細 ▾"))
            .on_click(cx.listener(|this, _, _, cx| {
                this.toggle(Pop::Monitor);
                cx.notify();
            }));
        let card = (self.pop == Some(Pop::Monitor)).then(|| {
            let cell = |(label, value): (&'static str, String)| {
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .w(px(177.0))
                    .px(px(9.0))
                    .py(px(7.0))
                    .rounded(px(8.0))
                    .border_1()
                    .border_color(c(0xdce6ea))
                    .bg(c(0xf6f9fa))
                    .child(div().text_size(px(9.5)).font_weight(FontWeight::BLACK).text_color(c(0x71858e)).child(label))
                    .child(parts::ellipsis(div()).font_family(mono_font()).text_size(px(12.0)).text_color(c(0x244653)).child(sh(value)))
            };
            parts::popover_card(Some(760.0))
                .child(div().text_size(px(14.0)).font_weight(FontWeight::BOLD).text_color(c(theme::NAVY)).child("アプリ監視"))
                .child(
                    div()
                        .text_size(px(11.5))
                        .line_height(px(17.8))
                        .text_color(c(0x647581))
                        .child("窓（DataRelay.exe）と中身（Python）のつながり。中身が止まったときは、窓が自動で起こし直します。"),
                )
                .child(div().flex().flex_wrap().gap(px(8.0)).mt(px(3.0)).children(self.monitor.cells().into_iter().map(cell)))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .mt(px(3.0))
                        .child(squeeze(div()).flex_1().text_size(px(11.0)).text_color(c(0x607780)).child(sh(self.monitor.detail.clone())))
                        .child(
                            div()
                                .id("mon-check")
                                .cursor_pointer()
                                .child(tool_button("今すぐ確認", Kind::Secondary))
                                .on_click(cx.listener(|_, _, _, cx| cx.emit(LogsEvent::CheckMonitor))),
                        ),
                )
        });
        parts::popover(anchor, card.map_or_else(|| div().into_any_element(), |c| c.into_any_element()))
    }

    /// 取り消せない操作の前の確かめ。「消す」を押すまで何も起きない。
    fn confirm_dialog(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let conf = self.confirm.as_ref()?;
        let rotate = conf.action == Action::Rotate;
        Some(parts::confirm_layer(
            &conf.text,
            if rotate { "区切る" } else { "消す" },
            if rotate { Kind::Primary } else { Kind::Danger },
            !rotate,
            cx.listener(|this, _, _, cx| {
                this.confirm = None;
                cx.notify();
            }),
            Box::new(cx.listener(|this, _, _, cx| {
                this.run_confirmed();
                cx.notify();
            })),
        ))
    }

    /// 知らせ（Web の toast）。押すと消える。
    fn notice_toast(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let text = self.notice.clone()?;
        Some(parts::toast_layer(
            &text,
            Box::new(cx.listener(|this, _, _, cx| {
                this.notice = None;
                cx.notify();
            })),
        ))
    }
}

impl Render for LogsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.list_bar.settle(cx);
        self.sync_lines();
        if !self.lines_hooked {
            // 送ったら、棒の位置を描き直す
            self.lines_hooked = true;
            let me = cx.entity();
            self.lines.set_scroll_handler(move |_, _, cx| me.update(cx, |_, cx| cx.notify()));
        }
        self.lines_bar.settle(&self.lines, cx);
        let (mon_tone, mon_label) = self.monitor.status();
        let band = keep(div())
            .flex()
            .items_center()
            .gap(px(10.0))
            .px(px(12.0))
            .py(px(7.0))
            .bg(c(theme::SURFACE))
            .border_1()
            .border_color(c(theme::LINE))
            .rounded(px(10.0))
            .child({
                let (bg, fg) = mon_tone.colors();
                keep(div())
                    .px(px(11.0))
                    .py(px(5.0))
                    .rounded(px(999.0))
                    .bg(c(bg))
                    .text_color(c(fg))
                    .text_size(px(size::SMALL))
                    .font_weight(FontWeight::BLACK)
                    .child(mon_label)
            })
            .child(parts::ellipsis(div()).text_size(px(12.0)).text_color(c(0x4d6670)).child(sh(self.monitor.facts())))
            .child(keep(div()).w(px(1.0)).h(px(18.0)).bg(c(0xd7e0e5)))
            .child(pill(&self.diag.label, self.diag.tone, false))
            .child(parts::ellipsis(div()).text_size(px(12.0)).text_color(c(0x4d6670)).child(sh(self.diag_facts.clone())))
            .child(div().flex_1())
            .child(
                div()
                    .id("diag-run")
                    .cursor_pointer()
                    .child(tool_button(if self.diag_running { "診断中…" } else { "診断を実行" }, Kind::Secondary))
                    .on_click(cx.listener(|this, _, _, cx| this.run_diagnostic(cx))),
            )
            .child(self.monitor_popover(cx));

        // ---- 左: 実行の記録 ----
        let shown = self.shown_runs();
        let run_count = self.runs.iter().filter(|r| r.kind == RunKind::Run).count();
        let mut items: Vec<gpui::AnyElement> = Vec::new();
        let mut day = String::new();
        for r in &shown {
            let d = r.ts.get(..10).unwrap_or("").to_string();
            if d != day {
                day = d.clone();
                let today = if d == self.today { "今日 " } else { "" };
                items.push(
                    div()
                        .flex_none()
                        .px(px(6.0))
                        .pt(px(6.0))
                        .pb(px(2.0))
                        .text_size(px(size::SMALL))
                        .font_weight(FontWeight::BLACK)
                        .text_color(c(theme::MUTED))
                        .child(sh(format!("{today}{}", day_label(&d))))
                        .into_any_element(),
                );
            }
            let key = r.key.clone();
            items.push(
                run_item(r, r.key == self.selected)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.selected = key.clone();
                        cx.notify();
                    }))
                    .into_any_element(),
            );
        }
        let run_list: gpui::AnyElement = if items.is_empty() {
            div()
                .p(px(24.0))
                .text_center()
                .text_color(c(theme::MUTED))
                .child(if self.only_bad { "失敗した実行はありません" } else { "ログはまだありません" })
                .into_any_element()
        } else {
            div().flex().flex_col().gap(px(4.0)).p(px(6.0)).children(items).into_any_element()
        };
        let runs_panel = keep(div())
            .flex()
            .flex_col()
            .w(px(340.0))
            .min_h(px(0.0))
            .bg(c(theme::SURFACE))
            .border_1()
            .border_color(c(theme::LINE))
            .rounded(px(10.0))
            .overflow_hidden()
            .child(
                keep(div())
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .px(px(12.0))
                    .pt(px(10.0))
                    .pb(px(8.0))
                    .border_b_1()
                    .border_color(c(0xeef3f5))
                    .child(div().text_size(px(14.0)).font_weight(FontWeight::BOLD).text_color(c(theme::NAVY)).child("実行の記録"))
                    .child(div().text_size(px(size::SMALL)).text_color(c(theme::MUTED)).child(sh(format!("{run_count}件・新しい順"))))
                    .child(div().flex_1())
                    .child(
                        div()
                            .id("only-bad")
                            .cursor_pointer()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(0x33505c))
                            .child(checkbox("失敗だけ", self.only_bad))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.only_bad = !this.only_bad;
                                cx.notify();
                            })),
                    ),
            )
            .child(self.list_bar.wrap("lg-runs", run_list));

        // ---- 右: 選んだ実行のログ ----
        let detail: gpui::AnyElement = match self.selected_run() {
            None => div().flex_1().p(px(24.0)).text_color(c(theme::MUTED)).child("ログはまだありません").into_any_element(),
            Some(r) => {
                let (tone_name, label) = lm::run_state(r);
                let title = if r.kind == RunKind::Run { format!("実行指令 {}", r.no) } else { "その他の記録".into() };
                let sub = [
                    r.ts.clone(),
                    if r.kind == RunKind::Run { lm::trigger_name(&r.trigger) } else { String::new() },
                    lm::run_title(r),
                    if r.kind == RunKind::Run { r.seconds.map_or(String::new(), |s| format!("{s}秒")) } else { String::new() },
                ]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" · ");
                let full_text = r.entries.iter().flat_map(|e| e.raw.iter().cloned()).collect::<Vec<_>>().join("\n");
                let dh =
                    keep(div())
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .px(px(12.0))
                        .py(px(8.0))
                        .border_b_1()
                        .border_color(c(0xe6edf0))
                        .child(
                            squeeze(div())
                                .flex()
                                .flex_col()
                                .gap(px(1.0))
                                .child(div().text_size(px(14.0)).font_weight(FontWeight::BOLD).text_color(c(theme::NAVY)).child(sh(title)))
                                .child(parts::ellipsis(div()).text_size(px(11.5)).text_color(c(0x4d6670)).child(sh(sub))),
                        )
                        .child(pill(&label, Tone::from_name(tone_name), false))
                        .child(div().flex_1())
                        .child(div().id("report-copy").cursor_pointer().child(tool_button("報告用にコピー", Kind::Primary)).on_click(
                            cx.listener(|this, _, _, cx| {
                                if let Some(t) = this.report(ReportParts { summary: true, env: true, issues: true, full: false }) {
                                    cx.write_to_clipboard(ClipboardItem::new_string(t));
                                }
                            }),
                        ))
                        .child(
                            div().id("copy-run").cursor_pointer().child(tool_button("全文コピー", Kind::Secondary)).on_click(
                                cx.listener(move |_, _, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(full_text.clone()))),
                            ),
                        )
                        .child(div().id("delete-run").cursor_pointer().child(tool_button("消す", Kind::Danger)).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.ask(Action::DeleteRun);
                                cx.notify();
                            },
                        )));
                let jobs = (!r.jobs.is_empty()).then(|| {
                    keep(div())
                        .flex()
                        .flex_wrap()
                        .gap(px(6.0))
                        .px(px(12.0))
                        .py(px(7.0))
                        .max_h(px(96.0))
                        .overflow_hidden()
                        .border_b_1()
                        .border_color(c(0xe6edf0))
                        .children(r.jobs.iter().map(job_chip))
                });
                let issues = r.issues;
                let total = r.entries.len();
                let shown_count = self.shown.len();
                let tools = keep(div())
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .px(px(12.0))
                    .py(px(7.0))
                    .border_b_1()
                    .border_color(c(0xe6edf0))
                    .child(self.search_box())
                    .child(self.select_popover(cx, Pop::Kind, 135.0))
                    .child(self.select_popover(cx, Pop::Level, 150.0))
                    .child(div().text_size(px(size::SMALL)).text_color(c(theme::MUTED)).child(sh(format!(
                        "{} / {}行",
                        lm::thousands(shown_count as f64),
                        lm::thousands(total as f64)
                    ))))
                    .child(div().flex_1())
                    .children((issues > 0).then(|| {
                        div()
                            .id("log-next-issue")
                            .cursor_pointer()
                            .child(tool_button(&format!("↓ エラー・注意へ（{issues}）"), Kind::Secondary))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.next_issue();
                                cx.notify();
                            }))
                    }))
                    .child(self.more_popover(cx));
                // 見えている行だけを描く（何十万行でも重くならない）
                let lines = list(
                    self.lines.clone(),
                    cx.processor(|this: &mut Self, p: usize, _, _| {
                        let entry = this.selected_run().and_then(|r| this.shown.get(p).and_then(|&i| r.entries.get(i)));
                        match entry {
                            Some(e) => log_line(e, this.focus_line == Some(p)).into_any_element(),
                            None => div().into_any_element(),
                        }
                    }),
                )
                .size_full()
                .py(px(6.0));
                let body = div()
                    .flex_1()
                    .min_h(px(0.0))
                    .flex()
                    .flex_col()
                    .bg(c(0x0f2430))
                    .font_family(mono_font())
                    .text_size(px(12.0))
                    .line_height(px(18.6))
                    .child(self.lines_bar.wrap(&self.lines, lines));
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .min_h(px(0.0))
                    .flex()
                    .flex_col()
                    .child(dh)
                    .children(jobs)
                    .child(tools)
                    .child(body)
                    .into_any_element()
            }
        };
        let detail_panel = squeeze(div())
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.0))
            .bg(c(theme::SURFACE))
            .border_1()
            .border_color(c(theme::LINE))
            .rounded(px(10.0))
            .overflow_hidden()
            .child(detail);

        div()
            .relative()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .size_full()
            .pb(px(0.0))
            .child(band)
            .child(squeeze(div()).flex().flex_1().min_h(px(0.0)).gap(px(8.0)).child(runs_panel).child(detail_panel))
            .children(self.pop.map(|_| {
                parts::popover_backdrop({
                    let this = cx.entity();
                    move |_, cx| {
                        this.update(cx, |t, cx| {
                            t.pop = None;
                            cx.notify();
                        })
                    }
                })
            }))
            .children(self.confirm_dialog(cx))
            .children(self.notice_toast(cx))
    }
}

fn sample() -> String {
    std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/ui-compare/gpui-stage3/fixtures/log.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v["text"].as_str().map(str::to_string))
        .unwrap_or_default()
}

fn healthy() -> Monitor {
    Monitor {
        alive: true,
        pid: Some(5124),
        python: Some("C:\\Users\\user\\AppData\\Local\\DataRelay\\python\\python.exe".into()),
        bits: Some(64),
        version: Some("2.176.0".into()),
        latency_ms: Some(8),
        restarts: 0,
        last_restart: String::new(),
        place: "このPCの写し（配布）".into(),
        detail: "窓が中身を見張っています。止まったときは自動で起こし直します。".into(),
        checked: "06:12:40".into(),
    }
}

struct Framed(gpui::Entity<LogsView>);

impl Render for Framed {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        framed_entity(&self.0)
    }
}

fn framed_entity(v: &gpui::Entity<LogsView>) -> impl IntoElement {
    parts::app_frame(
        crate::screens::appbar::bar(&crate::screens::appbar::Appbar::idle("2.165.0", "logs"), None),
        "設定を読み込みました／変更はすべて自動で保存されます",
        v.clone(),
    )
}

/// 場面を作る共通の入口。`tweak` で、場面ごとの状態（開いた小窓・絞り込み）に変える。
fn make(
    window: &mut Window,
    cx: &mut App,
    monitor: Monitor,
    diag: DiagChip,
    pick: usize,
    tweak: impl FnOnce(&mut LogsView, &mut Window, &mut Context<LogsView>),
) -> AnyView {
    let e = cx.new(|cx| {
        let mut v = LogsView::new(&sample(), monitor, diag, "2026-12-13");
        v.init_search(window, cx);
        v.select_index(pick);
        v.size_line = "3.2MB（全体を表示） / 前のログ 2本".into();
        tweak(&mut v, window, cx);
        v
    });
    cx.new(|_| Framed(e)).into()
}

/// 見本の記録で作った「実行の記録」の面と、それをアプリの枠に載せた画面（窓の外枠 `shell` の撮影・試験の土台）。
pub fn sample_framed(window: &mut Window, cx: &mut App) -> (gpui::Entity<LogsView>, AnyView) {
    let e = cx.new(|cx| {
        let mut v = LogsView::new(&sample(), healthy(), DiagChip::not_yet(), "2026-12-13");
        v.init_search(window, cx);
        v.select_index(3);
        v.size_line = "3.2MB（全体を表示） / 前のログ 2本".into();
        v
    });
    let view = cx.new(|_| Framed(e.clone())).into();
    (e, view)
}

fn build(window: &mut Window, cx: &mut App) -> AnyView {
    // 6 時の実行（失敗あり）を選んだ姿（Web の撮影と同じ）
    make(window, cx, healthy(), DiagChip::not_yet(), 3, |_, _, _| {})
}

fn build_bad(window: &mut Window, cx: &mut App) -> AnyView {
    make(window, cx, Monitor { alive: false, ..healthy() }, DiagChip::from_counts(false, 1, 2), 0, |v, _, _| v.only_bad = true)
}

/// 探す言葉・種類を指した姿（絞り込みの結果の数が変わる）。
fn build_filtered(window: &mut Window, cx: &mut App) -> AnyView {
    make(window, cx, healthy(), DiagChip::not_yet(), 3, |v, window, cx| {
        v.set_search("在庫", window, cx);
    })
}

fn build_kind_open(window: &mut Window, cx: &mut App) -> AnyView {
    make(window, cx, healthy(), DiagChip::not_yet(), 3, |v, _, _| v.pop = Some(Pop::Kind))
}

fn build_more_open(window: &mut Window, cx: &mut App) -> AnyView {
    make(window, cx, healthy(), DiagChip::not_yet(), 3, |v, _, _| v.pop = Some(Pop::More))
}

fn build_monitor_open(window: &mut Window, cx: &mut App) -> AnyView {
    make(window, cx, healthy(), DiagChip::from_counts(true, 0, 0), 3, |v, _, _| v.pop = Some(Pop::Monitor))
}

fn build_confirm(window: &mut Window, cx: &mut App) -> AnyView {
    make(window, cx, healthy(), DiagChip::not_yet(), 3, |v, _, _| v.ask(Action::DeleteRun))
}

/// 「↓ エラー・注意へ」を 2 回押した姿（2 つ目のエラー・注意の行が光る）。
fn build_jump(window: &mut Window, cx: &mut App) -> AnyView {
    make(window, cx, healthy(), DiagChip::not_yet(), 3, |v, _, _| {
        v.next_issue();
        v.next_issue();
    })
}

/// 診断を終えた姿（札と字が替わる）。
fn build_diagnosed(window: &mut Window, cx: &mut App) -> AnyView {
    make(window, cx, healthy(), DiagChip::not_yet(), 3, |v, _, _| {
        v.apply_diagnostic(&serde_json::json!({"ok": true, "counts": {"ok": 13, "warning": 2, "error": 0}}))
    })
}

pub fn scenes() -> Vec<Scene> {
    vec![
        Scene { name: "logs", build },
        Scene { name: "logs-jump", build: build_jump },
        Scene { name: "logs-diagnosed", build: build_diagnosed },
        Scene { name: "logs-bad", build: build_bad },
        Scene { name: "logs-filtered", build: build_filtered },
        Scene { name: "logs-kind", build: build_kind_open },
        Scene { name: "logs-more", build: build_more_open },
        Scene { name: "logs-monitor", build: build_monitor_open },
        Scene { name: "logs-confirm", build: build_confirm },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monitor_and_diag_texts_follow_the_web() {
        let m = healthy();
        assert_eq!(m.status().1, "正常");
        assert_eq!(m.facts(), "中身 pid 5124 · Python 64bit · 往復 8ms · 起こし直し 0回");
        let down = Monitor { alive: false, ..m };
        assert_eq!(down.status().1, "起こし直し中");
        assert_eq!(DiagChip::from_counts(true, 0, 0).label, "事前診断 OK");
        assert_eq!(DiagChip::from_counts(true, 2, 0).label, "事前診断 注意 2");
        assert_eq!(DiagChip::from_counts(false, 0, 3).label, "事前診断 要修正 3");
    }

    #[test]
    fn only_bad_keeps_failed_and_cancelled_runs() {
        let mut v = LogsView::new(&sample(), healthy(), DiagChip::not_yet(), "2026-12-13");
        let all = v.shown_runs().len();
        v.only_bad = true;
        let bad = v.shown_runs();
        assert!(bad.len() < all && !bad.is_empty());
        assert!(bad.iter().all(|r| r.kind == RunKind::Run && (r.state == "ng" || r.failed > 0 || r.state == "cancelled")));
    }

    #[test]
    fn filter_follows_the_web_log_matches() {
        let v = LogsView::new(&sample(), healthy(), DiagChip::not_yet(), "2026-12-13");
        let run = v.runs.iter().find(|r| r.kind == RunKind::Run && r.issues > 0).expect("エラーのある実行");
        let all = run.entries.len();
        let count = |f: &Filter| run.entries.iter().filter(|e| f.matches(e)).count();
        assert_eq!(count(&Filter::default()), all, "既定は全部");
        let err = Filter { level: "error".into(), ..Filter::default() };
        assert!(count(&err) > 0 && count(&err) < all);
        let kind = Filter { kind: "error".into(), ..Filter::default() };
        assert!(count(&kind) >= count(&err), "種類 error は [ERROR] に失敗・異常終了の言葉も含む");
        // 探す言葉は大小を区別せず、前後の空白は無視する
        let first = run.entries[0].msg.to_lowercase();
        let word = first.split_whitespace().next().unwrap_or("").to_uppercase();
        let q = Filter { text: format!("  {word}  "), ..Filter::default() };
        assert!(count(&q) >= 1);
        assert_eq!(count(&Filter { text: "このログに無い言葉zzzz".into(), ..Filter::default() }), 0);
    }

    #[test]
    fn next_issue_cycles_through_the_issue_lines_and_wraps() {
        assert_eq!(next_issue_index(0, None), None, "エラー・注意の行が無ければ動かない");
        assert_eq!(next_issue_index(3, None), Some(0), "最初に押すと 1 つ目");
        assert_eq!(next_issue_index(3, Some(0)), Some(1));
        assert_eq!(next_issue_index(3, Some(2)), Some(0), "最後の次は最初へ戻る（`(i+1)%n`）");
        assert_eq!(next_issue_index(1, Some(0)), Some(0));
    }

    #[test]
    fn the_jump_lands_on_issue_lines_only_and_a_filter_change_starts_over() {
        let mut v = LogsView::new(&sample(), healthy(), DiagChip::not_yet(), "2026-12-13");
        let pick = v.runs.iter().position(|r| r.kind == RunKind::Run && r.issues > 0).expect("エラーのある実行");
        v.select_index(pick);
        v.sync_lines();
        let total = v.selected_run().unwrap().entries.len();
        assert_eq!(v.shown.len(), total, "絞り込まなければ全部の行を出す（2000 行で切らない）");
        let issues = v.issue_positions();
        assert_eq!(issues.len(), v.selected_run().unwrap().issues);
        // 押すたびに、エラー・注意の行へ順に移る
        for &want in issues.iter().chain(issues.iter().take(1)) {
            v.next_issue();
            assert_eq!(v.focused_line(), Some(want));
            let e = &v.selected_run().unwrap().entries[v.shown[want]];
            assert!(lm::is_issue(e), "光らせる行はエラー・注意の行");
        }
        // 絞り込みを変えたら、位置は最初に戻り、光りも消える（`logIssueAt=-1`）
        v.set_filter(Filter { level: "error".into(), ..Filter::default() });
        v.sync_lines();
        assert_eq!(v.focused_line(), None);
        assert!(v.shown.len() < total);
        let errors = v.issue_positions();
        assert!(errors.iter().all(|&p| lm::is_issue(&v.selected_run().unwrap().entries[v.shown[p]])));
        v.next_issue();
        assert_eq!(v.focused_line(), errors.first().copied(), "戻ったあとは、出ている行の最初のエラー・注意から");
        // 読み直しても、同じ行の並びなら位置は保つ必要は無いが、作り直しの目印は進む
        let before = v.generation;
        v.reload(&Backend::new());
        assert_eq!(v.generation, before + 1);
    }

    #[test]
    fn diagnostic_answer_changes_the_chip_and_the_facts_line() {
        let mut v = LogsView::new(&sample(), healthy(), DiagChip::not_yet(), "2026-12-13").with_clock(|| "14:05".to_string());
        v.apply_diagnostic(&serde_json::json!({"ok": true, "counts": {"ok": 14, "warning": 2, "error": 0}}));
        assert_eq!(v.diag.label, "事前診断 注意 2");
        assert_eq!(v.diag_facts, "14:05 · 正常 14 · 注意 2 · 要修正 0");
        v.apply_diagnostic(&serde_json::json!({"ok": false, "counts": {"ok": 3, "warning": 0, "error": 4}}));
        assert_eq!(v.diag.label, "事前診断 要修正 4");
        v.apply_diagnostic(&serde_json::json!({"ok": true, "counts": {"ok": 9}}));
        assert_eq!(v.diag.label, "事前診断 OK");
    }

    #[test]
    fn destructive_actions_ask_first_with_the_web_wording() {
        let mut v = LogsView::new(&sample(), healthy(), DiagChip::not_yet(), "2026-12-13");
        v.select_index(3);
        v.ask(Action::DeleteRun);
        let c = v.confirm.clone().expect("確かめが出る");
        assert!(c.text.starts_with("「実行指令 ") && c.text.ends_with("行）を消しますか？"), "{}", c.text);
        v.confirm = None;
        v.ask(Action::DeleteOld(30));
        assert_eq!(v.confirm.as_ref().map(|c| c.text.as_str()), Some("30日より古いログを消しますか？"));
        v.ask(Action::ClearAll);
        assert_eq!(v.confirm.as_ref().map(|c| c.text.as_str()), Some("ログをすべて消しますか？"));
        // 表示中の行が無ければ、確かめは出さず知らせだけ
        v.confirm = None;
        v.filter.text = "このログに無い言葉zzzz".into();
        v.ask(Action::DeleteShown);
        assert!(v.confirm.is_none());
        assert_eq!(v.notice.as_deref(), Some("対象のログがありません"));
        // 確かめが出ただけでは、中身へ何も送らない（backend が無くても落ちない）
        v.confirm = None;
        v.ask(Action::ClearAll);
        v.run_confirmed();
        assert!(v.confirm.is_none());
    }

    #[test]
    fn monitor_cells_follow_the_web_pop() {
        let st = serde_json::json!({
            "alive": true, "restarts": 2, "last_restart": "2026-12-13 06:05:09", "place": "installed",
            "updated_from": "2.175.0",
            "backend": {"pid": 77, "python": "C:\\a\\b\\c\\python.exe", "bits": 64, "version": "2.176.0"}
        });
        let m = Monitor::from_status(&st, Some(12), "06:12:40");
        let cells = m.cells();
        assert_eq!(cells.len(), 8);
        assert_eq!(cells[0], ("中身の pid", "77".to_string()));
        assert_eq!(cells[1].1, "b\\c\\python.exe（64 bit）", "{:?}", cells[1]);
        assert_eq!(cells[3].1, "12ms");
        assert_eq!(cells[5].1, "12/13 06:05:09");
        assert_eq!(cells[6].1, "このPCの写し（配布）・2.175.0 から入れ替え済み");
        // 往復が測れなければ、生きているとはみなさない（paintMonitor の alive）
        let down = Monitor::from_status(&st, None, "06:12:41");
        assert!(!down.alive && down.status().1 == "起こし直し中");
    }

    #[test]
    fn day_labels_follow_the_web() {
        assert_eq!(day_label("2026-10-11 07:50:00"), "10/11");
        assert_eq!(day_label(""), "時刻なし");
    }
}
