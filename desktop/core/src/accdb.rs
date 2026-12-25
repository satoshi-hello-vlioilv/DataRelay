//! ACCESS（.accdb）の出力と読み取り、出力の使える・使えないの答え（GET /api/output-capabilities）。
//!
//! 書き方（2.251.0 から）: 空のひな形を複製し、ACCESS のデータベース エンジン（DAO）で表を作り、1 行ずつ、列の型に直した値をそのまま入れる。
//!   ・CSV を作って取り込ませる書き方（`TransferText`）はやめた。取り込みの側が値を見て列の型を決め直すので（schema.ini は読まれない）、
//!     文字の列でも、数字が続いたあとの文字が「データ型の変換エラー」で消え、先頭の 0 も黙って落ちる。本物の Access Runtime で確かめた。
//!   ・値は、書く前に全部を型へ直しておく（`plan`）。その型で読めない値がある列は、値を落とさないよう、列の型の方を広げる（整数 → 小数 → 文字）。
//!
//! 道は 2 つ。書く手順は同じで、DAO の起こし方だけが違う（`Way`）。
//!   ・Engine … `DAO.DBEngine.120` を、このプロセスの中で起こす（Access の画面は起こさないので速い）。
//!   ・Access … `Access.Application` を起こし、その `DBEngine` を使う（Access が 32bit で、このアプリの中からは呼べない PC のため）。
//!     Engine で起こせない・ファイルを開けないときだけ、こちらへ移る。
//!
//! 流れと COM の呼び方の形（名前・flags・引数）は `#[cfg(windows)]` の外に出してあり、書く側の本物の COM は `Dao` という薄い口の裏にだけある。
//! 試験は偽の口で、Linux でも呼ぶ順・引数・後始末を確かめる。本物のエンジンで書いて読み直す確かめは、Windows の CI が毎回する（`ace_roundtrip`）。

use crate::config::{self, Pass};
use crate::http::{Ask, Reply};
use crate::parquetout::{typed_column, Col};
use crate::routes::Core;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

type R<T> = Result<T, Pass>;

/// 決めた型の呼び名（正規化済みの integer・numeric・…）に当たる、表を作るときの型。日付・日時は DATETIME、整数は LONG（-21 億〜21 億）。
fn column_type(kind: &str) -> &'static str {
    match kind {
        "integer" => "LONG",
        "numeric" | "real" => "DOUBLE",
        "date" | "datetime" => "DATETIME",
        _ => "LONGTEXT",
    }
}

/// 名前を [ ] で括るときの書き方（] は ]] にする）。
fn bracket(name: &str) -> String {
    format!("[{}]", name.replace(']', "]]"))
}

/// ACCESS の表に置ける列の数の上限。
const MAX_COLUMNS: usize = 255;

/// 1 列の中身。書く前に、全部の値を型へ直しておく（None は未入力。文字の列は、空が未入力）。
enum Cells {
    Text(Vec<String>),
    Long(Vec<Option<i32>>),
    Double(Vec<Option<f64>>),
    Stamp(Vec<Option<f64>>),
}

impl Cells {
    /// 表を作るときの型。
    fn ddl(&self) -> &'static str {
        match self {
            Cells::Text(_) => "LONGTEXT",
            Cells::Long(_) => "LONG",
            Cells::Double(_) => "DOUBLE",
            Cells::Stamp(_) => "DATETIME",
        }
    }
}

/// f64 が 1 の位まで正しく持てる整数の上限（2 の 53 乗）。
const EXACT_INT: i64 = 1 << 53;

/// 1 日のマイクロ秒。
const DAY_US: i64 = 86_400_000_000;

/// OLE の日付（1899-12-30 からの日数。小数は 0 時からの進みで、負の日付でも同じ向き）。ACCESS が持てる西暦 100 年より前は None。
fn ole_date(days_from_unix: i64, seconds: i64) -> Option<f64> {
    const UNIX_EPOCH: i64 = 25_569; // 1970-01-01
    const YEAR_100: i64 = -657_434;
    let day = days_from_unix + UNIX_EPOCH;
    let part = seconds as f64 / 86400.0;
    (day >= YEAR_100).then_some(day as f64 + if day < 0 { -part } else { part })
}

/// 列 c を、決めた型（kind）で読む。その型で読めない値があれば、値を落とさない型（整数 → 小数 → 文字）へ広げる。
fn cells_of(kind: &str, body: &[Vec<String>], c: usize) -> Cells {
    typed_cells(kind, body, c).unwrap_or_else(|| Cells::Text(body.iter().map(|r| r.get(c).cloned().unwrap_or_default()).collect()))
}

/// 列 c を、数・日付の列として読む（文字の列にするなら None）。
fn typed_cells(kind: &str, body: &[Vec<String>], c: usize) -> Option<Cells> {
    let stamps = |v: Vec<Option<i64>>, at: fn(i64) -> Option<f64>| {
        v.into_iter().map(|x| x.map_or(Some(None), |n| at(n).map(Some))).collect::<Option<Vec<_>>>().map(Cells::Stamp)
    };
    match typed_column(kind, body, c) {
        Some(Col::Int(v)) => {
            let small: Option<Vec<Option<i32>>> = v.iter().map(|x| x.map(i32::try_from).transpose().ok()).collect();
            if small.is_some() {
                return small.map(Cells::Long);
            }
            let exact = v.iter().flatten().all(|n| (-EXACT_INT..=EXACT_INT).contains(n));
            exact.then(|| Cells::Double(v.into_iter().map(|x| x.map(|n| n as f64)).collect()))
        }
        Some(Col::Real(v)) => Some(Cells::Double(v)),
        Some(Col::Date(v)) => stamps(v.into_iter().map(|x| x.map(i64::from)).collect(), |d| ole_date(d, 0)),
        Some(Col::Stamp(v)) => stamps(v, |us| ole_date(us.div_euclid(DAY_US), us.rem_euclid(DAY_US) / 1_000_000)),
        // 整数と決めた列に小数があるときは、小数の列にする
        None if kind == "integer" => typed_cells("numeric", body, c),
        _ => None,
    }
}

/// 書く表の中身。
struct Plan {
    rows: usize,
    columns: Vec<Cells>,
}

impl Plan {
    fn new(body: &[Vec<String>], kinds: &[&str], n: usize) -> Plan {
        Plan { rows: body.len(), columns: (0..n).map(|c| cells_of(kinds.get(c).copied().unwrap_or("text"), body, c)).collect() }
    }

    /// r 行 c 列へ入れる値。未入力なら None（何も入れない＝未入力のまま）。
    #[cfg_attr(not(windows), allow(dead_code))]
    fn value(&self, r: usize, c: usize) -> Option<Arg> {
        match &self.columns[c] {
            Cells::Text(v) => (!v[r].is_empty()).then(|| Arg::Text(v[r].clone())),
            Cells::Long(v) => v[r].map(Arg::Int),
            Cells::Double(v) => v[r].map(Arg::Real),
            Cells::Stamp(v) => v[r].map(Arg::Stamp),
        }
    }

    /// 決めた型から広げた列の知らせ（`ACCDB_WIDEN`。列の番号・型・合わない値の数と、最初の 1 つの行と種類。値と列の名前は出さない）。
    fn widened(&self, kinds: &[&str], body: &[Vec<String>]) -> Vec<String> {
        let mut out = Vec::new();
        for (c, cells) in self.columns.iter().enumerate() {
            let kind = kinds.get(c).copied().unwrap_or("text");
            let want = column_type(kind);
            if want == cells.ddl() {
                continue;
            }
            let misfit = |row: &Vec<String>| cells_of(kind, std::slice::from_ref(row), c).ddl() != want;
            let bad: Vec<usize> = (0..body.len()).filter(|&r| misfit(&body[r])).collect();
            let first = bad.first().map_or(String::new(), |&r| {
                format!(" first_row={} first_class={}", r + 1, value_class(body[r].get(c).map_or("", |v| v.as_str())))
            });
            out.push(format!("ACCDB_WIDEN col={} from={want} to={} cells={}{first}", c + 1, cells.ddl(), bad.len()));
        }
        out
    }
}

/// 表を作る DDL。
fn create_table_sql(table: &str, headers: &[String], columns: &[Cells]) -> String {
    let cols: Vec<String> = headers.iter().zip(columns).map(|(h, k)| format!("{} {}", bracket(h), k.ddl())).collect();
    format!("CREATE TABLE {} ({})", bracket(table), cols.join(", "))
}

/// 件数を数える SQL。
pub fn count_sql(table: &str) -> String {
    format!("SELECT COUNT(*) AS C FROM {}", bracket(table))
}

/// テンプレートの確認。
pub fn check_template(template: &Path) -> Result<(), String> {
    let meta = std::fs::metadata(template);
    if !meta.as_ref().map(|m| m.is_file()).unwrap_or(false) {
        return Err(format!("ACCDB空テンプレートがありません: {}", template.display()));
    }
    let ext_ok = template.extension().is_some_and(|e| e.to_string_lossy().eq_ignore_ascii_case("accdb"));
    if !ext_ok {
        return Err(format!("ACCDBテンプレートの拡張子が不正です: {}", template.display()));
    }
    if meta.map(|m| m.len()).unwrap_or(0) == 0 {
        return Err(format!("ACCDBテンプレートが空ファイルです: {}", template.display()));
    }
    Ok(())
}

/// 経過を app.log へ（Windows だけ。そのほかでは書けないので、何もしない）。
#[cfg(windows)]
fn note(line: String) {
    com::supervisor_log(line);
}

#[cfg(not(windows))]
fn note(_: String) {}

/// ACCESS（.accdb）を書く。→ 書いた行数。失敗したときは出力ファイルを消す。
/// headers・body・kinds は中間データから（export_data と同じ物）。table は対象の「表の名前」（空なら「仕掛」）。
pub fn write(dst: &Path, template: &Path, table: &str, headers: &[String], body: &[Vec<String>], kinds: &[&str]) -> Result<usize, String> {
    check_template(template)?;
    let table = if table.is_empty() { "仕掛" } else { table };
    let r = (|| -> Result<usize, String> {
        if headers.len() > MAX_COLUMNS {
            return Err(format!(
                "ACCESS の表に置ける列は {MAX_COLUMNS} 個までですが、{} 個あります。次にすること: 列を減らすか、ほかの形式で出力してください",
                headers.len()
            ));
        }
        let t = Instant::now();
        std::fs::copy(template, dst).map_err(|e| e.to_string())?;
        note(format!("ACCDB_STEP name=template_copy ms={}", t.elapsed().as_millis()));
        let size = |p: &Path| std::fs::metadata(p).map(|m| m.len()).map_err(|e| e.to_string());
        if size(template)? != size(dst)? {
            return Err("ACCDBテンプレートのコピー検証に失敗しました".into());
        }
        let t = Instant::now();
        let plan = Plan::new(body, kinds, headers.len());
        note(format!("ACCDB_STEP name=plan ms={} rows={} columns={}", t.elapsed().as_millis(), body.len(), headers.len()));
        note(ddl_line(&plan.columns));
        for l in plan.widened(kinds, body) {
            note(l);
        }
        let steps = Steps {
            dst: dst.to_string_lossy().into_owned(),
            table: table.to_string(),
            create: create_table_sql(table, headers, &plan.columns),
            plan,
            progress: Progress::new(),
        };
        run_com(steps).map(|n| n as usize)
    })();
    match r {
        Ok(n) if std::fs::metadata(dst).map(|m| m.len() > 0).unwrap_or(false) => Ok(n),
        Ok(_) => {
            let _ = std::fs::remove_file(dst);
            Err("出力ファイルの作成に失敗しました".into())
        }
        Err(e) => {
            let _ = std::fs::remove_file(dst);
            Err(format!("ACCESS(accdb)出力に失敗しました: {e}"))
        }
    }
}

/// 書くのに要る物。
#[cfg_attr(not(windows), allow(dead_code))]
struct Steps {
    dst: String,
    table: String,
    create: String,
    plan: Plan,
    /// いまどの段か（見張りが読む。止まったとき、どの段で止まったかを言うため）。
    progress: Arc<Progress>,
}

/// 接続の文字列（ACE の新しい順）。
#[cfg_attr(not(windows), allow(dead_code))]
fn providers() -> [&'static str; 2] {
    ["Microsoft.ACE.OLEDB.16.0", "Microsoft.ACE.OLEDB.12.0"]
}

#[cfg_attr(not(windows), allow(dead_code))]
fn connection_string(provider: &str, dst: &str) -> String {
    format!("Provider={provider};Data Source={dst};Persist Security Info=False;")
}

// ---- COM の呼び方の形（Windows の外でも組み立てて試験できる。実際に呼ぶのは com 層だけ） ----

/// IDispatch::Invoke の flags。DISPATCH_METHOD（1）| DISPATCH_PROPERTYGET（2）。戻りのある呼び出しは、どちらでも通る。
#[cfg_attr(not(windows), allow(dead_code))]
const FLAGS_METHOD_OR_GET: u16 = 1 | 2;

/// IDispatch::Invoke の flags。DISPATCH_PROPERTYPUT（4）。プロパティの設定（`obj.名前 = 値`）。名前付き引数 DISPID_PROPERTYPUT（-3）を 1 つ付けて呼ぶ。
#[cfg_attr(not(windows), allow(dead_code))]
const FLAGS_PROPERTY_PUT: u16 = 4;

/// 引数の種類（VARIANT の型ごと）。
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Debug, Clone, PartialEq)]
enum Arg {
    Text(String),
    Int(i32),
    Bool(bool),
    /// 小数（VT_R8）。
    Real(f64),
    /// 日付・日時（VT_DATE。OLE の日付）。
    Stamp(f64),
}

/// 1 回の IDispatch の呼び出し（名前・flags・引数を、先頭から読む順で）。
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Debug, Clone, PartialEq)]
struct Call {
    name: &'static str,
    flags: u16,
    args: Vec<Arg>,
}

#[cfg_attr(not(windows), allow(dead_code))]
fn call(name: &'static str, args: Vec<Arg>) -> Call {
    Call { name, flags: FLAGS_METHOD_OR_GET, args }
}

/// プロパティの設定（`obj.名前 = 値`）。flags は DISPATCH_PROPERTYPUT。
#[cfg_attr(not(windows), allow(dead_code))]
fn put_call(name: &'static str, value: Arg) -> Call {
    Call { name, flags: FLAGS_PROPERTY_PUT, args: vec![value] }
}

/// ADODB.Connection.Open(ConnectionString)。残りの引数（UserID・Password・Options）は渡さない。
#[cfg_attr(not(windows), allow(dead_code))]
fn open_call(connection_string: &str) -> Call {
    call("Open", vec![Arg::Text(connection_string.to_string())])
}

/// ADODB.Connection.Execute(CommandText)。シグネチャは Execute(CommandText, [out] RecordsAffected, Options)。後ろの 2 つは渡さない。
#[cfg_attr(not(windows), allow(dead_code))]
fn execute_call(sql: &str) -> Call {
    call("Execute", vec![Arg::Text(sql.to_string())])
}

/// 戻りの Recordset から件数を読む道（rs.Fields.Item(0).Value）。
#[cfg_attr(not(windows), allow(dead_code))]
fn count_read_chain() -> [Call; 3] {
    [call("Fields", vec![]), call("Item", vec![Arg::Int(0)]), call("Value", vec![])]
}

/// 呼ぶ先の物。
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq)]
enum Node {
    /// Access.Application（道が Access のときだけ）。
    App,
    /// DBEngine。
    Engine,
    /// 開いたデータベース。
    Db,
    /// 開いた表。
    Rs,
    /// 表の列の並び（Fields）。
    Fields,
    /// 件数の読み取りに使う 1 列。
    Field,
}

/// DAO の起こし方。
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq)]
enum Way {
    Engine,
    Access,
}

impl Way {
    fn prog_id(self) -> &'static str {
        match self {
            Way::Engine => "DAO.DBEngine.120",
            Way::Access => "Access.Application",
        }
    }
}

/// msoAutomationSecurityForceDisable（マクロを動かさない）。
#[cfg_attr(not(windows), allow(dead_code))]
const AUTOMATION_SECURITY_FORCE_DISABLE: i32 = 3;
/// acQuitSaveNone（保存を尋ねずに終える）。
#[cfg_attr(not(windows), allow(dead_code))]
const AC_QUIT_SAVE_NONE: i32 = 2;
/// dbFailOnError。
#[cfg_attr(not(windows), allow(dead_code))]
const DB_FAIL_ON_ERROR: i32 = 128;
/// dbOpenTable（表をそのまま開く。行を足すのに一番速い）。
#[cfg_attr(not(windows), allow(dead_code))]
const DB_OPEN_TABLE: i32 = 1;
/// 何行ごとに、ファイルへ書き込んで区切るか。
#[cfg_attr(not(windows), allow(dead_code))]
const ROWS_PER_COMMIT: usize = 20_000;

/// 失敗した段と、その中身。
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Debug)]
struct DaoFail {
    stage: &'static str,
    detail: String,
    /// HRESULT（COM の失敗でなければ 0）。
    hresult: i32,
}

#[cfg_attr(not(windows), allow(dead_code))]
fn dao_fail(stage: &'static str, e: &AdoError) -> DaoFail {
    DaoFail { stage, detail: e.detail(), hresult: e.hresult }
}

/// DAO の薄い口（試験では偽の物を差し込む。本物は com 層）。
#[cfg_attr(not(windows), allow(dead_code))]
trait Dao {
    /// 起こす。Engine なら `Node::Engine`、Access なら `Node::App` に置く。
    fn start(&mut self, way: Way) -> Result<(), AdoError>;
    /// 呼ぶ。`into` があれば、戻りの物をそこに置く。無ければ、戻りを数に読めたときだけ返す。
    fn invoke(&mut self, on: Node, c: &Call, into: Option<Node>) -> Result<Option<i64>, AdoError>;
    /// `Node::Fields` の先頭 n 列を、書き込み先として持っておく（1 つずつ引き直さない）。
    fn bind(&mut self, n: usize) -> Result<(), AdoError>;
    /// 持っている列 c に値を入れる。
    fn put(&mut self, c: usize, v: Arg) -> Result<(), AdoError>;
    /// 参照を手放す（`Node::Fields` は、持っている列も）。
    fn release(&mut self, n: Node);
    /// 参照を手放さずに持ち続ける（本物は、参照の数を減らさない。試験では手放すのと同じ）。
    fn defer(&mut self, n: Node) {
        self.release(n);
    }
}

/// 1 つの道で書く。失敗しても、開いた物を閉じ、起こした Access を終わらせ、参照を手放す。
#[cfg_attr(not(windows), allow(dead_code))]
fn run_dao(dao: &mut dyn Dao, way: Way, s: &Steps, log: &mut dyn FnMut(String)) -> Result<i64, DaoFail> {
    let r = dao_body(dao, way, s, log);
    if !s.progress.aborted() {
        // 開けていなければ、どれも失敗するだけ。成功したときも同じ順で閉じる
        let _ = timed(s, log, "close", || {
            let _ = dao.invoke(Node::Rs, &call("Close", vec![]), None);
            dao.invoke(Node::Db, &call("Close", vec![]), None)
        });
        if way == Way::Access {
            let _ = timed(s, log, "quit", || dao.invoke(Node::App, &call("Quit", vec![Arg::Int(AC_QUIT_SAVE_NONE)]), None));
        }
    }
    if let Ok(n) = &r {
        s.progress.succeed(*n);
    }
    let _ = timed(s, log, "release", || {
        for n in [Node::Field, Node::Fields, Node::Rs, Node::Db, Node::Engine] {
            dao.release(n);
        }
        // 正常に終わったときの Access.Application は、手放さずに持ち続ける（手放しが数秒止まる環境がある。プロセスは Quit で終わっている）
        if r.is_ok() {
            dao.defer(Node::App);
        } else {
            dao.release(Node::App);
        }
        Ok(())
    });
    r
}

/// 起こす → 開く → 表を作る → 行を入れる → 件数を確かめる。
#[cfg_attr(not(windows), allow(dead_code))]
fn dao_body(dao: &mut dyn Dao, way: Way, s: &Steps, log: &mut dyn FnMut(String)) -> Result<i64, DaoFail> {
    timed(s, log, "start", || dao.start(way)).map_err(|e| dao_fail("start", &e))?;
    if way == Way::Access {
        let app = Node::App;
        // 画面は出さない。どちらも、できなくても書き込みには関わらない
        let _ = timed(s, log, "visible", || dao.invoke(app, &put_call("Visible", Arg::Bool(false)), None));
        let security = put_call("AutomationSecurity", Arg::Int(AUTOMATION_SECURITY_FORCE_DISABLE));
        let _ = timed(s, log, "security", || dao.invoke(app, &security, None));
        timed(s, log, "engine", || dao.invoke(app, &call("DBEngine", vec![]), Some(Node::Engine))).map_err(|e| dao_fail("engine", &e))?;
    }
    // 2 つ目の引数の True は「ほかから開かせない」。行の数だけ増えるロックの上限にも当たらない
    let open = call("OpenDatabase", vec![Arg::Text(s.dst.clone()), Arg::Bool(true)]);
    timed(s, log, "open", || dao.invoke(Node::Engine, &open, Some(Node::Db))).map_err(|e| dao_fail("open", &e))?;
    let execute = |sql: String| call("Execute", vec![Arg::Text(sql), Arg::Int(DB_FAIL_ON_ERROR)]);
    if let Err(e) = timed(s, log, "drop", || dao.invoke(Node::Db, &execute(format!("DROP TABLE {}", bracket(&s.table))), None)) {
        // ひな形に同じ名前の表が無ければ失敗する。それは構わない
        log(format!("ACCDB_DROP_IGNORED {}", e.detail()));
    }
    timed(s, log, "create", || dao.invoke(Node::Db, &execute(s.create.clone()), None)).map_err(|e| dao_fail("create", &e))?;
    let table = call("OpenRecordset", vec![Arg::Text(s.table.clone()), Arg::Int(DB_OPEN_TABLE)]);
    timed(s, log, "open_table", || {
        dao.invoke(Node::Db, &table, Some(Node::Rs))?;
        dao.invoke(Node::Rs, &call("Fields", vec![]), Some(Node::Fields))?;
        dao.bind(s.plan.columns.len())
    })
    .map_err(|e| dao_fail("open_table", &e))?;
    let mut at = (0, None);
    timed(s, log, "rows", || dao_rows(dao, s, &mut at)).map_err(|e| {
        let cell = at.1.map_or(String::new(), |c| format!("・{} 列目（{}）", c + 1, s.plan.columns[c].ddl()));
        DaoFail { detail: format!("{} 行目{cell}: {}", at.0 + 1, e.detail()), ..dao_fail("rows", &e) }
    })?;
    let expected = s.plan.rows as i64;
    let actual = timed(s, log, "count", || {
        dao.invoke(Node::Rs, &call("Close", vec![]), None)?;
        dao.release(Node::Fields);
        dao.invoke(Node::Db, &call("OpenRecordset", vec![Arg::Text(count_sql(&s.table))]), Some(Node::Rs))?;
        dao.invoke(Node::Rs, &call("Fields", vec![]), Some(Node::Fields))?;
        dao.invoke(Node::Fields, &call("Item", vec![Arg::Int(0)]), Some(Node::Field))?;
        dao.invoke(Node::Field, &call("Value", vec![]), None)
    })
    .map_err(|e| dao_fail("count", &e))?;
    if actual != Some(expected) {
        let actual = actual.map_or("読めない".to_string(), |n| n.to_string());
        return Err(DaoFail {
            stage: "count", detail: format!("ACCDB件数検査に失敗 expected={expected} actual={actual}"), hresult: 0
        });
    }
    Ok(expected)
}

/// 全部の行を入れる。`at` は、いま書いている行と列（失敗したとき、どこだったかを言うため）。
#[cfg_attr(not(windows), allow(dead_code))]
fn dao_rows(dao: &mut dyn Dao, s: &Steps, at: &mut (usize, Option<usize>)) -> Result<(), AdoError> {
    let (add, update) = (call("AddNew", vec![]), call("Update", vec![]));
    let total = s.plan.rows;
    let mut r = 0;
    while r < total {
        dao.invoke(Node::Engine, &call("BeginTrans", vec![]), None)?;
        let end = total.min(r + ROWS_PER_COMMIT);
        while r < end {
            *at = (r, None);
            dao.invoke(Node::Rs, &add, None)?;
            for c in 0..s.plan.columns.len() {
                if let Some(v) = s.plan.value(r, c) {
                    at.1 = Some(c);
                    dao.put(c, v)?;
                }
            }
            at.1 = None;
            dao.invoke(Node::Rs, &update, None)?;
            s.progress.beat();
            r += 1;
        }
        dao.invoke(Node::Engine, &call("CommitTrans", vec![]), None)?;
    }
    Ok(())
}

// ---- 列の型と値の診断（値そのものは出さない。列の番号・型・値の種類と長さだけ） ----

/// 1 つの値の種類（個人情報を出さないため、値は書かず、種類と長さと文字の種類だけ）。
pub(crate) fn value_class(v: &str) -> String {
    if v.is_empty() {
        return "empty".into();
    }
    let digits = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
    let body = v.strip_prefix('-').unwrap_or(v);
    if digits(body) {
        return if body.len() > 1 && body.starts_with('0') {
            format!("digits0:len{}", v.chars().count())
        } else {
            format!("int:len{}", v.chars().count())
        };
    }
    if let Some((a, b)) = body.split_once('.') {
        if digits(a) && digits(b) {
            return format!("dec:len{}", v.chars().count());
        }
    }
    if is_stamp(v, false) {
        return "date".into();
    }
    if is_stamp(v, true) {
        return "datetime".into();
    }
    let mut flags = String::new();
    if v.is_ascii() {
        flags.push('a');
    }
    if v.chars().any(|c| !c.is_ascii() && (c as u32) <= 0xFFFF) {
        flags.push('w');
    }
    if v.chars().any(|c| (c as u32) > 0xFFFF) {
        flags.push('x');
    }
    if v.chars().any(|c| matches!(c, ',' | '"' | '\r' | '\n')) {
        flags.push('s');
    }
    if v.chars().any(|c| c.is_ascii_digit()) && !v.chars().any(|c| c.is_alphabetic()) {
        flags.push('n');
    }
    format!("text:len{}:{flags}", v.chars().count())
}

/// `yyyy-mm-dd`（time なし）または `yyyy-mm-dd hh:nn:ss`（time あり）の形か。
fn is_stamp(v: &str, with_time: bool) -> bool {
    let b = v.as_bytes();
    let want = if with_time { 19 } else { 10 };
    if b.len() != want {
        return false;
    }
    let pat = |i: usize, c: u8| b[i] == c;
    let dg = |r: std::ops::Range<usize>| b[r].iter().all(u8::is_ascii_digit);
    dg(0..4)
        && pat(4, b'-')
        && dg(5..7)
        && pat(7, b'-')
        && dg(8..10)
        && (!with_time || (pat(10, b' ') && dg(11..13) && pat(13, b':') && dg(14..16) && pat(16, b':') && dg(17..19)))
}

/// 列の型の一覧（`ACCDB_DDL` の行。列の名前は出さず、番号と型だけ）。
fn ddl_line(columns: &[Cells]) -> String {
    let cols: Vec<String> = columns.iter().enumerate().map(|(i, k)| format!("{}:{}", i + 1, k.ddl())).collect();
    format!("ACCDB_DDL columns={} types=[{}]", columns.len(), cols.join(","))
}

/// 段の経過。流す側が `enter` で段を替え、見張りが読む。
#[cfg_attr(not(windows), allow(dead_code))]
struct Progress {
    started: Instant,
    state: Mutex<(&'static str, Instant)>,
    aborted: AtomicBool,
    /// 件数検査まで通り、Quit も返ったときの行数（以後の手放し・COM の片付けで止まっても、成功として返すため）。
    done: Mutex<Option<i64>>,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl Progress {
    fn new() -> Arc<Progress> {
        let now = Instant::now();
        Arc::new(Progress { started: now, state: Mutex::new(("prepare", now)), aborted: AtomicBool::new(false), done: Mutex::new(None) })
    }

    fn enter(&self, stage: &'static str) {
        if let Ok(mut g) = self.state.lock() {
            *g = (stage, Instant::now());
        }
    }

    /// 段は同じまま、進んだことだけを知らせる（行を 1 つ入れるごと）。
    fn beat(&self) {
        if let Ok(mut g) = self.state.lock() {
            g.1 = Instant::now();
        }
    }

    /// (いまの段, 最後に進んでからの時間, 始めからの時間)。
    fn now(&self) -> (&'static str, Duration, Duration) {
        let (stage, since) = self.state.lock().map(|g| *g).unwrap_or(("unknown", self.started));
        (stage, since.elapsed(), self.started.elapsed())
    }

    fn succeed(&self, rows: i64) {
        if let Ok(mut g) = self.done.lock() {
            *g = Some(rows);
        }
    }

    fn succeeded(&self) -> Option<i64> {
        self.done.lock().ok().and_then(|g| *g)
    }

    fn abort(&self) {
        self.aborted.store(true, Ordering::SeqCst);
    }

    /// 見張りが打ち切った後か（そうなら、ほかの道は試さず、すぐ終える）。
    fn aborted(&self) -> bool {
        self.aborted.load(Ordering::SeqCst)
    }
}

/// 時間の上限。全体の長さは決めない（行が多ければ、そのぶん掛かる。進んでいるあいだは待つ）。
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Debug, Clone, Copy)]
struct Limits {
    /// 進まないまま待つ上限（1 回の COM 呼び出しが戻らない、など）。
    stall: Duration,
    /// 打ち切ったあと、糸が戻るのを待つ時間。戻らなければ糸を置いて返す。
    grace: Duration,
    /// 見張りが見に来る間隔。
    tick: Duration,
    /// 終わったあと、Access が自分で終わるのを待つ時間（過ぎたら終わらせる）。
    settle: Duration,
    /// 書き終えたあとの手放し・COM の片付けを待つ上限（過ぎたら、成功として返す）。
    post: Duration,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl Limits {
    fn standard() -> Limits {
        Limits {
            stall: Duration::from_secs(120),
            grace: Duration::from_secs(20),
            tick: Duration::from_millis(100),
            settle: Duration::from_secs(10),
            post: Duration::from_secs(30),
        }
    }

    /// 上限を超えていれば、利用者向けの文（どの段で止まったか）。
    fn breach(&self, p: &Progress) -> Option<String> {
        let (stage, still, _) = p.now();
        (still >= self.stall).then(|| {
            format!(
                "ACCESS の出力が止まりました（「{}」のまま {} 進みませんでした）。\
                 次にすること: 同じ操作をもう一度試し、同じなら app.log の「ACCDB_」で始まる行を報告してください",
                stage_label(stage),
                span_text(self.stall)
            )
        })
    }
}

/// 段の、利用者へ見せる名前。
#[cfg_attr(not(windows), allow(dead_code))]
fn stage_label(stage: &str) -> &str {
    match stage {
        "start" | "engine" => "ACCESS の部品を起こす",
        "open" => "ファイルを開く",
        "create" => "表を作る",
        "open_table" => "表を開く",
        "rows" => "行を入れる",
        "count" => "件数を確かめる",
        "close" | "quit" => "ファイルを閉じる",
        other => other,
    }
}

/// 「10 分」「90 秒」のような言い方。
#[cfg_attr(not(windows), allow(dead_code))]
fn span_text(d: Duration) -> String {
    let s = d.as_secs();
    if s >= 60 && s.is_multiple_of(60) {
        format!("{} 分", s / 60)
    } else {
        format!("{s} 秒")
    }
}

/// MSACCESS.EXE を数え、終わらせる口（試験では偽の物。本物は com 層）。
#[cfg_attr(not(windows), allow(dead_code))]
trait Procs: Send + Sync {
    /// 動いている MSACCESS.EXE の番号。数えられなければ None。
    fn access_pids(&self) -> Option<Vec<u32>>;
    /// 終わらせる。終わらせられたか。
    fn terminate(&self, pid: u32) -> bool;
}

/// いま動いている MSACCESS.EXE のうち、始める前に無かった物（自分が起こした物。利用者が元から開いていた Access には触らない）。
/// 前の様子が分からなければ、何も終わらせない。
#[cfg_attr(not(windows), allow(dead_code))]
fn started_since(before: Option<&[u32]>, now: Option<Vec<u32>>) -> Vec<u32> {
    match (before, now) {
        (Some(b), Some(n)) => n.into_iter().filter(|p| !b.contains(p)).collect(),
        _ => Vec::new(),
    }
}

/// 自分が起こした Access を終わらせる。→ 終わらせた番号。
#[cfg_attr(not(windows), allow(dead_code))]
fn terminate_started(procs: &dyn Procs, before: Option<&[u32]>, log: &dyn Fn(String)) -> Vec<u32> {
    if before.is_none() {
        log("ACCDB_ACCESS_LEFTOVER skipped=始める前の MSACCESS.EXE を数えられなかったため、終わらせません".to_string());
        return Vec::new();
    }
    let mut done = Vec::new();
    for pid in started_since(before, procs.access_pids()) {
        let ok = procs.terminate(pid);
        log(format!("ACCDB_ACCESS_LEFTOVER pid={pid} terminated={ok}"));
        if ok {
            done.push(pid);
        }
    }
    done
}

/// 失敗のあと、自分が起こした Access が自分で終わるのを待ち、残っていれば終わらせる（残ると次の出力・出力ファイルの操作を邪魔する）。
#[cfg_attr(not(windows), allow(dead_code))]
fn settle(procs: &dyn Procs, before: Option<&[u32]>, wait: Duration, log: &dyn Fn(String)) {
    let end = Instant::now() + wait;
    while Instant::now() < end {
        if started_since(before, procs.access_pids()).is_empty() {
            return;
        }
        std::thread::sleep(Duration::from_millis(100).min(wait));
    }
    terminate_started(procs, before, log);
}

/// COM の仕事を別の糸で動かし、上限（段・全体）を見張る。超えたら、自分が起こした Access を終わらせ、止まった段を言うエラーを返す。
/// Access を終わらせると、止まっていた COM の呼び出しがエラーで戻る。それでも戻らなければ、`grace` のあと糸を置いて返す（出力は失敗として扱う）。
/// 正常に終わったときは、残った Access を記録するだけで終わらせない。失敗して戻ったときは、残った Access を終わらせる。
#[cfg_attr(not(windows), allow(dead_code))]
fn supervise<F>(
    progress: &Arc<Progress>,
    limits: &Limits,
    procs: &Arc<dyn Procs>,
    before: Option<&[u32]>,
    log: &dyn Fn(String),
    work: F,
) -> Result<i64, String>
where
    F: FnOnce(mpsc::Sender<Result<i64, String>>) + Send + 'static,
{
    let (tx, rx) = mpsc::channel();
    // 仕事は、結果が出た時点で自分で送る（そのあとの COM の片付けが止まっても、結果は返せる）
    std::thread::spawn(move || work(tx));
    let mut verdict: Option<String> = None;
    let mut cut_at: Option<Instant> = None;
    loop {
        match rx.recv_timeout(limits.tick) {
            Ok(r) => {
                return match (verdict, r) {
                    (Some(m), _) => Err(m),
                    (None, Ok(n)) => {
                        // Quit のあとも自分が起こした Access が残っていれば、少し待って終わらせる
                        settle(procs.as_ref(), before, limits.settle, log);
                        Ok(n)
                    }
                    (None, Err(e)) => {
                        settle(procs.as_ref(), before, limits.settle, log);
                        Err(e)
                    }
                };
            }
            Err(RecvTimeoutError::Disconnected) => {
                settle(procs.as_ref(), before, limits.settle, log);
                return Err(verdict.unwrap_or_else(|| "COM の糸が落ちました".into()));
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
        match (&verdict, cut_at) {
            (Some(m), Some(t)) if t.elapsed() >= limits.grace => {
                log(format!("ACCDB_ABANDON stage={} grace={}", progress.now().0, span_text(limits.grace)));
                return Err(m.clone());
            }
            (None, _) => {
                if let Some(n) = progress.succeeded().filter(|_| progress.now().1 >= limits.post) {
                    // 件数検査も Quit も済んでいる。そのあとの手放し・片付けが止まっただけなので、成功として返す
                    let (stage, in_stage, _) = progress.now();
                    log(format!("ACCDB_POST_QUIT_TIMEOUT stage={stage} stage_ms={} rows={n}", in_stage.as_millis()));
                    terminate_started(procs.as_ref(), before, log);
                    return Ok(n);
                }
                if progress.succeeded().is_none() {
                    if let Some(m) = limits.breach(progress) {
                        let (stage, in_stage, total) = progress.now();
                        progress.abort();
                        log(format!("ACCDB_TIMEOUT stage={stage} stage_ms={} total_ms={}", in_stage.as_millis(), total.as_millis()));
                        terminate_started(procs.as_ref(), before, log);
                        verdict = Some(m);
                        cut_at = Some(Instant::now());
                    }
                }
            }
            _ => {}
        }
    }
}

/// 1 つの段を流し、`ACCDB_STEP name=… ms=… ok=…`（終わり）を app.log に残す。始まりも `ACCDB_STEP_BEGIN` で残す（止まったとき、最後の始まりが止まった段）。
#[cfg_attr(not(windows), allow(dead_code))]
fn timed<T>(s: &Steps, log: &mut dyn FnMut(String), name: &'static str, f: impl FnOnce() -> Result<T, AdoError>) -> Result<T, AdoError> {
    s.progress.enter(name);
    log(format!("ACCDB_STEP_BEGIN name={name}"));
    let t = Instant::now();
    let r = f();
    log(format!("ACCDB_STEP name={name} ms={} ok={}", t.elapsed().as_millis(), r.is_ok()));
    r
}

/// ACCESS の部品がこの PC に無いときの HRESULT（ProgID が無い・クラスが登録されていない）。
#[cfg_attr(not(windows), allow(dead_code))]
const NOT_INSTALLED: [u32; 2] = [0x8004_01F3, 0x8004_0154];

/// 道を順に試す。次の道へ移るのは、起こせない・開けないときだけ（書き始めてからの失敗は、道を替えても同じことが起きる）。
#[cfg_attr(not(windows), allow(dead_code))]
fn run_ways(s: &Steps, env: &Env, dao: &mut dyn Dao, log: &mut dyn FnMut(String)) -> Result<i64, String> {
    let mut reasons: Vec<String> = Vec::new();
    let mut missing = true;
    for way in [Way::Engine, Way::Access] {
        match run_dao(dao, way, s, log) {
            Ok(n) => {
                log(format!("ACCDB_WAY way={} rows={n}", way.prog_id()));
                return Ok(n);
            }
            Err(f) => {
                log(format!("ACCDB_FAILED way={} stage={} {} {}", way.prog_id(), f.stage, f.detail, env.summary()));
                missing &= f.stage == "start" && NOT_INSTALLED.contains(&(f.hresult as u32));
                reasons.push(format!("{}: 「{}」で失敗。{}", way.prog_id(), stage_label(f.stage), f.detail));
                if s.progress.aborted() || !matches!(f.stage, "start" | "engine" | "open") {
                    break;
                }
            }
        }
    }
    let next = if missing {
        "この PC に ACCESS の部品がありません。次にすること: Access 本体か、Microsoft が無料で配っている Access Runtime（64bit）を入れてください"
    } else {
        "次にすること: 同じ操作をもう一度試し、同じならこの文を報告してください"
    };
    Err(format!("{next}。詳しい内容: {}。{}", reasons.join(" ／ "), env.summary()))
}

/// COM が返した失敗（HRESULT と、例外の全フィールド）。
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Debug, Clone, Default, PartialEq)]
struct AdoError {
    /// 呼び出しの戻りの HRESULT。
    hresult: i32,
    /// 呼んだメソッド名。
    method: String,
    /// HRESULT の文言（OS が付ける。例外の説明が空のときの頼り）。
    hresult_text: String,
    /// EXCEPINFO.bstrDescription / bstrSource / wCode / scode。
    description: String,
    source: String,
    code: u16,
    scode: i32,
}

impl AdoError {
    /// 診断の 1 行（HRESULT は 16 進。空の欄は「なし」と書く）。
    fn detail(&self) -> String {
        let blank = |s: &str| if s.is_empty() { "なし".to_string() } else { format!("「{s}」") };
        format!(
            "呼び出し {}・HRESULT 0x{:08X}（{}）・説明 {}・ソース {}・コード {}・SCODE 0x{:08X}",
            self.method,
            self.hresult as u32,
            self.hresult_text,
            blank(&self.description),
            blank(&self.source),
            self.code,
            self.scode as u32
        )
    }
}

/// 実行した PC の様子（診断に出す）。
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Debug, Clone, Default, PartialEq)]
struct Env {
    /// このプロセスのビット数。ACCESS の部品のビット数がこれと違うと、中からは起こせない。
    process_bits: u32,
    /// ProgID ごとの、登録の有無。
    registered: Vec<(String, bool)>,
}

impl Env {
    fn summary(&self) -> String {
        let reg: Vec<String> = self.registered.iter().map(|(p, ok)| format!("{p}={}", if *ok { "あり" } else { "なし" })).collect();
        format!("アプリは{}bit・ACCESS の部品の登録 {}", self.process_bits, reg.join(" "))
    }
}

/// 接続が開けなかったときの文言（どの ACE がなぜ開けなかったかを並べる）。
#[cfg_attr(not(windows), allow(dead_code))]
fn open_failure_message(tried: &[(String, AdoError)], env: &Env) -> String {
    let list: Vec<String> = tried.iter().map(|(p, e)| format!("{p}: {}", e.detail())).collect();
    format!(
        "ADO 接続に失敗: {}。{}。\
         次にすること: Microsoft Access Database Engine（ACE）が入っているか、ビット数がこのアプリ（{}bit）と同じか確かめてください。",
        list.join(" | "),
        env.summary(),
        env.process_bits
    )
}

#[cfg(not(windows))]
fn run_com(_: Steps) -> Result<i64, String> {
    Err("Windows 以外では Access の COM を使えません".into())
}

#[cfg(windows)]
fn run_com(s: Steps) -> Result<i64, String> {
    // 糸は見張りの下で動かす（止まったら、はっきりしたエラーを返す）。起こす前の MSACCESS.EXE を覚えておき、自分が起こした分だけを後始末する
    let procs: Arc<dyn Procs> = Arc::new(com::RealProcs);
    let before = procs.access_pids();
    let progress = Arc::clone(&s.progress);
    supervise(&progress, &Limits::standard(), &procs, before.as_deref(), &com::supervisor_log, move |tx| com::run(&s, &tx))
}

#[cfg(windows)]
mod com {
    //! DAO・Access.Application・ADODB を、名前で呼ぶ（IDispatch）薄い層。
    //! 呼び方の形（名前・flags・引数）は、Windows の外でも試験できる `Call` で組み、ここは流すだけ。
    use super::{
        call, connection_string, count_read_chain, execute_call, open_call, providers, AdoError, Arg, Call, Dao, Env, Node, Procs, Steps,
        Way, FLAGS_PROPERTY_PUT,
    };
    use std::cell::RefCell;
    use std::ffi::c_void;
    use windows::core::{Interface, BSTR, GUID, PCWSTR};
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Com::{
        CLSIDFromProgID, CoCreateInstance, CoInitializeEx, CoUninitialize, IDispatch, IDispatch_Vtbl, CLSCTX_INPROC_SERVER,
        CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED, DISPATCH_FLAGS, DISPPARAMS, EXCEPINFO,
    };
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
    };
    use windows::Win32::System::Ole::{
        SafeArrayAccessData, SafeArrayGetDim, SafeArrayGetLBound, SafeArrayGetUBound, SafeArrayUnaccessData,
    };
    use windows::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};
    use windows::Win32::System::Variant::{
        VariantChangeTypeEx, VARIANT, VARIANT_ALPHABOOL, VT_ARRAY, VT_BSTR, VT_DATE, VT_DISPATCH, VT_EMPTY, VT_NULL, VT_VARIANT,
    };

    /// DISPID_PROPERTYPUT。プロパティの設定は、この名前付き引数 1 つに値を載せて呼ぶ。
    const DISPID_PROPERTYPUT: i32 = -3;

    /// 既定の言語（LOCALE_USER_DEFAULT）。
    const LOCALE_USER: u32 = 0x0400;

    /// どの PC でも同じ書き方の言語（LOCALE_INVARIANT。小数点は「.」）。
    const LOCALE_FIXED: u32 = 0x007F;

    /// COM の物と、一度引いた名前の番号（同じ物を何万回も呼ぶので、毎回引き直さない）。
    ///
    /// 番地は、8 の倍数に揃っているとは限らない（DAO は、揃っていない番地の物を返すことがある。COM の決まりでは正しい）。
    /// `IDispatch` のまま呼ぶと、揃っている前提で読むので、生の番地で持ち、表は `vtable` で読む。
    struct Obj(*mut c_void, RefCell<Vec<(&'static str, i32)>>);

    /// 揃っていない番地の物を受け取った数（試験が、上の決まりを通ったことを確かめる）。
    #[cfg(test)]
    pub(super) static UNALIGNED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    impl Drop for Obj {
        fn drop(&mut self) {
            // SAFETY: own で受け取った 1 つ分を手放す
            unsafe { (self.vtable().base__.Release)(self.0) };
        }
    }

    impl Obj {
        /// 持ち主として受け取る（手放すとき Release する）。raw は、生きている IDispatch。
        fn own(raw: *mut c_void) -> Obj {
            #[cfg(test)]
            if !(raw as usize).is_multiple_of(std::mem::align_of::<usize>()) {
                UNALIGNED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
            Obj(raw, RefCell::default())
        }

        /// 呼び出しの表。物の先頭に、表の番地が置いてある。どちらも、揃っていない番地として読む。
        fn vtable(&self) -> IDispatch_Vtbl {
            // SAFETY: self.0 は生きている IDispatch で、先頭の番地の先に IDispatch の表がある
            unsafe { (self.0 as *const *const IDispatch_Vtbl).read_unaligned().read_unaligned() }
        }

        /// `ctx` は、DLL の中の物（ADODB）なら CLSCTX_INPROC_SERVER、別のプロセスで動く物（Access.Application）なら CLSCTX_LOCAL_SERVER。
        fn create(prog_id: &str, ctx: windows::Win32::System::Com::CLSCTX) -> Result<Obj, AdoError> {
            let w = wide(prog_id);
            let err = |e: windows::core::Error| AdoError {
                hresult: e.code().0,
                method: format!("CoCreateInstance({prog_id})"),
                hresult_text: e.message(),
                ..AdoError::default()
            };
            // SAFETY: w は NUL で終わる。結果は IDispatch として受ける
            unsafe {
                let clsid = CLSIDFromProgID(PCWSTR(w.as_ptr())).map_err(err)?;
                CoCreateInstance::<_, IDispatch>(&clsid, None, ctx).map(|d| Obj::own(d.into_raw())).map_err(err)
            }
        }

        /// 名前の番号（DISPID）。
        fn id(&self, name: &'static str) -> Result<i32, AdoError> {
            if let Some((_, id)) = self.1.borrow().iter().find(|(n, _)| *n == name) {
                return Ok(*id);
            }
            let w = wide(name);
            let mut id = 0i32;
            // SAFETY: 名前の配列は 1 つ、結果の番号も 1 つ
            unsafe {
                (self.vtable().GetIDsOfNames)(self.0, &GUID::zeroed(), &PCWSTR(w.as_ptr()), 1, LOCALE_USER, &mut id).ok().map_err(|e| {
                    AdoError {
                        hresult: e.code().0,
                        method: format!("GetIDsOfNames({name})"),
                        hresult_text: e.message(),
                        ..AdoError::default()
                    }
                })?;
            }
            self.1.borrow_mut().push((name, id));
            Ok(id)
        }

        /// 1 回呼ぶ。失敗したら、HRESULT と例外の全フィールドを取り出す。
        fn invoke(&self, c: &Call) -> Result<VARIANT, AdoError> {
            let id = self.id(c.name)?;
            // 引数は後ろから並べる（IDispatch の決まり）
            let mut rev: Vec<VARIANT> = c
                .args
                .iter()
                .rev()
                .map(|a| match a {
                    Arg::Text(t) => VARIANT::from(BSTR::from(t.as_str())),
                    Arg::Int(n) => VARIANT::from(*n),
                    Arg::Bool(b) => VARIANT::from(*b),
                    Arg::Real(x) => VARIANT::from(*x),
                    Arg::Stamp(x) => {
                        let mut v = VARIANT::from(*x);
                        // SAFETY: 日付（DATE）の中身は小数と同じ形（f64）。型の欄だけを VT_DATE に替える（持ち物は無い）
                        unsafe { (*v.Anonymous.Anonymous).vt = VT_DATE };
                        v
                    }
                })
                .collect();
            let put = c.flags == FLAGS_PROPERTY_PUT;
            let mut named = [DISPID_PROPERTYPUT];
            let params = DISPPARAMS {
                rgvarg: if rev.is_empty() { std::ptr::null_mut() } else { rev.as_mut_ptr() },
                rgdispidNamedArgs: if put { named.as_mut_ptr() } else { std::ptr::null_mut() },
                cArgs: rev.len() as u32,
                cNamedArgs: u32::from(put),
            };
            let mut result = VARIANT::default();
            let mut excep = EXCEPINFO::default();
            // SAFETY: params の指す配列は rev（この関数の間は生きる）。結果と例外の置き場は自分の物
            let r = unsafe {
                (self.vtable().Invoke)(
                    self.0,
                    id,
                    &GUID::zeroed(),
                    LOCALE_USER,
                    DISPATCH_FLAGS(c.flags),
                    &params,
                    if put { std::ptr::null_mut() } else { &mut result },
                    &mut excep,
                    std::ptr::null_mut(),
                )
                .ok()
            };
            match r {
                Ok(()) => Ok(result),
                Err(e) => {
                    // 例外の BSTR はこちらが持ち主（取り出して手放す）
                    let description = std::mem::ManuallyDrop::into_inner(excep.bstrDescription).to_string();
                    let source = std::mem::ManuallyDrop::into_inner(excep.bstrSource).to_string();
                    let _ = std::mem::ManuallyDrop::into_inner(excep.bstrHelpFile);
                    Err(AdoError {
                        hresult: e.code().0,
                        method: c.name.to_string(),
                        hresult_text: e.message(),
                        description,
                        source,
                        code: excep.wCode,
                        scode: excep.scode,
                    })
                }
            }
        }

        fn child(&self, c: &Call) -> Result<Obj, AdoError> {
            let v = self.invoke(c)?;
            // SAFETY: 型の欄を読み、IDispatch のときだけ、その番地を読む。v が 1 つ分を持っているので、こちらの分を増やしてから受け取る
            unsafe {
                let inner = &v.Anonymous.Anonymous;
                let raw = std::ptr::read(std::ptr::addr_of!(inner.Anonymous.pdispVal) as *const *mut c_void);
                if inner.vt != VT_DISPATCH || raw.is_null() {
                    return Err(AdoError { method: format!("{}（戻りが IDispatch ではない）", c.name), ..AdoError::default() });
                }
                let o = Obj::own(raw);
                (o.vtable().base__.AddRef)(raw);
                Ok(o)
            }
        }
    }

    struct ComAdo {
        conn: Obj,
    }

    impl ComAdo {
        fn open(&mut self, cs: &str) -> Result<(), AdoError> {
            self.conn.invoke(&open_call(cs)).map(|_| ())
        }

        fn count(&mut self, sql: &str) -> Result<i64, AdoError> {
            let rs = self.conn.child(&execute_call(sql))?;
            let [fields, item, value] = count_read_chain();
            let v = rs.child(&fields)?.child(&item)?.invoke(&value)?;
            let n = i32::try_from(&v).map(i64::from).or_else(|_| f64::try_from(&v).map(|f| f as i64)).map_err(|e| AdoError {
                hresult: e.code().0,
                method: "Value（件数を数値に読めない）".into(),
                hresult_text: e.message(),
                ..AdoError::default()
            })?;
            let _ = rs.invoke(&call("Close", vec![]));
            Ok(n)
        }

        fn close(&mut self) {
            let _ = self.conn.invoke(&call("Close", vec![]));
        }
    }

    /// 数の戻りを i64 に読む（整数でも小数でも）。数でなければ None。
    fn number(v: &VARIANT) -> Option<i64> {
        i32::try_from(v).map(i64::from).or_else(|_| f64::try_from(v).map(|f| f as i64)).ok()
    }

    /// DAO の物（番号は `Node`）と、書き込み先として持っている列。
    #[derive(Default)]
    struct ComDao {
        slots: [Option<Obj>; 6],
        columns: Vec<Obj>,
    }

    impl ComDao {
        fn at(&self, n: Node, what: &str) -> Result<&Obj, AdoError> {
            self.slots[n as usize]
                .as_ref()
                .ok_or_else(|| AdoError { method: format!("{what}（呼ぶ先の物がありません）"), ..AdoError::default() })
        }
    }

    impl Dao for ComDao {
        fn start(&mut self, way: Way) -> Result<(), AdoError> {
            let (node, ctx) = match way {
                Way::Engine => (Node::Engine, CLSCTX_INPROC_SERVER),
                Way::Access => (Node::App, CLSCTX_LOCAL_SERVER),
            };
            self.slots[node as usize] = Some(Obj::create(way.prog_id(), ctx)?);
            Ok(())
        }

        fn invoke(&mut self, on: Node, c: &Call, into: Option<Node>) -> Result<Option<i64>, AdoError> {
            let obj = self.at(on, c.name)?;
            match into {
                Some(n) => {
                    let child = obj.child(c)?;
                    self.slots[n as usize] = Some(child);
                    Ok(None)
                }
                None => Ok(number(&obj.invoke(c)?)),
            }
        }

        fn bind(&mut self, n: usize) -> Result<(), AdoError> {
            let fields = self.at(Node::Fields, "Item")?;
            self.columns = (0..n as i32).map(|i| fields.child(&call("Item", vec![Arg::Int(i)]))).collect::<Result<_, _>>()?;
            Ok(())
        }

        fn put(&mut self, c: usize, v: Arg) -> Result<(), AdoError> {
            self.columns[c].invoke(&super::put_call("Value", v)).map(|_| ())
        }

        fn release(&mut self, n: Node) {
            if n == Node::Fields {
                self.columns.clear();
            }
            self.slots[n as usize] = None;
        }

        fn defer(&mut self, n: Node) {
            if let Some(o) = self.slots[n as usize].take() {
                std::mem::forget(o);
            }
        }
    }

    /// この PC の様子（このアプリのビット数・ACCESS の部品の登録）。
    fn environment() -> Env {
        let names = [Way::Engine.prog_id(), Way::Access.prog_id()].into_iter().chain(providers());
        Env { process_bits: usize::BITS, registered: names.map(|p| (p.to_string(), registered(p))).collect() }
    }

    pub fn registered(prog_id: &str) -> bool {
        let w = wide(prog_id);
        // SAFETY: w は NUL で終わる
        unsafe { CLSIDFromProgID(PCWSTR(w.as_ptr())) }.is_ok()
    }

    fn log_line(line: String) {
        crate::applog::write(&crate::paths::local_root(), "WARNING", &line);
    }

    /// 診断の行の行き先。失敗・打ち切り・後始末の行は WARNING、そのほかは INFO。
    pub fn supervisor_log(l: String) {
        const WARN: [&str; 6] =
            ["ACCDB_WIDEN", "ACCDB_FAILED", "ACCDB_READ_FAILED", "ACCDB_TIMEOUT", "ACCDB_ABANDON", "ACCDB_ACCESS_LEFTOVER"];
        if WARN.iter().any(|w| l.starts_with(w)) {
            log_line(l)
        } else {
            crate::applog::write(&crate::paths::local_root(), "INFO", &l)
        }
    }

    /// 本物の MSACCESS.EXE の数え方・終わらせ方。
    pub struct RealProcs;

    impl Procs for RealProcs {
        fn access_pids(&self) -> Option<Vec<u32>> {
            // SAFETY: スナップショットの取り扱いは、作って・読んで・閉じるだけ。entry は自分の置き場で、dwSize を入れてから渡す
            unsafe {
                let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
                let mut entry = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
                let mut pids = Vec::new();
                let mut more = Process32FirstW(snap, &mut entry).is_ok();
                while more {
                    let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
                    if String::from_utf16_lossy(&entry.szExeFile[..len]).eq_ignore_ascii_case("MSACCESS.EXE") {
                        pids.push(entry.th32ProcessID);
                    }
                    more = Process32NextW(snap, &mut entry).is_ok();
                }
                let _ = CloseHandle(snap);
                Some(pids)
            }
        }

        fn terminate(&self, pid: u32) -> bool {
            // SAFETY: 開いた持ち手は、この中で閉じる
            unsafe {
                match OpenProcess(PROCESS_TERMINATE, false, pid) {
                    Ok(h) => {
                        let ok = TerminateProcess(h, 1).is_ok();
                        let _ = CloseHandle(h);
                        ok
                    }
                    Err(_) => false,
                }
            }
        }
    }

    fn run_in_com(s: &Steps) -> Result<i64, String> {
        super::run_ways(s, &environment(), &mut ComDao::default(), &mut supervisor_log)
    }

    pub fn run(s: &Steps, report: &std::sync::mpsc::Sender<Result<i64, String>>) {
        // SAFETY: この糸で COM を初期化し、COM の物（run_in_com の中で作って手放す）をすべて手放してから片付ける
        unsafe {
            let inited = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
            let r = run_in_com(s);
            // 結果は、COM の片付け（止まることがある）の前に渡す
            let _ = report.send(r);
            if inited {
                s.progress.enter("couninit");
                let t = std::time::Instant::now();
                supervisor_log("ACCDB_STEP_BEGIN name=couninit".to_string());
                CoUninitialize();
                supervisor_log(format!("ACCDB_STEP name=couninit ms={} ok=true", t.elapsed().as_millis()));
            }
        }
    }

    /// ACE の接続を開く（新しい順に試す）。
    fn open_ace(dst: &str, env: &Env) -> Result<ComAdo, String> {
        let conn = Obj::create("ADODB.Connection", CLSCTX_INPROC_SERVER)
            .map_err(|e| format!("ADODB.Connection を起こせません: {}", e.detail()))?;
        let mut ado = ComAdo { conn };
        let mut last: Vec<(String, AdoError)> = Vec::new();
        for p in providers() {
            match ado.open(&connection_string(p, dst)) {
                Ok(()) => return Ok(ado),
                Err(e) => last.push((p.to_string(), e)),
            }
        }
        Err(super::open_failure_message(&last, env))
    }

    /// GetRows の 1 つの値を、この PC の表示の設定（日付の並び・小数点の字）によらない字にする。
    /// 字にできない値（添付・画像など）があっても、その値だけを断り書きにして、ほかの値は出す。
    fn value_text(v: &VARIANT) -> String {
        // SAFETY: 型の欄を読み、日付のときだけ日付の欄を読む
        let vt = unsafe { v.Anonymous.Anonymous.vt };
        if vt == VT_NULL || vt == VT_EMPTY {
            return String::new();
        }
        if vt == VT_DATE {
            return super::date_text(unsafe { v.Anonymous.Anonymous.Anonymous.date });
        }
        let mut out = VARIANT::default();
        // SAFETY: out は自分の置き場。v は読むだけ
        unsafe { VariantChangeTypeEx(&mut out, v, LOCALE_FIXED, VARIANT_ALPHABOOL, VT_BSTR) }
            .and_then(|()| BSTR::try_from(&out))
            .map_or_else(|_| "（表示できない値）".into(), |t| t.to_string())
    }

    /// GetRows の戻り（[列, 行] の 2 次元の配列。列の側が先に進む）を、行の並びにする。
    fn rows_of(v: &VARIANT) -> Result<Vec<Vec<String>>, AdoError> {
        let bad = || AdoError { method: "GetRows（表に読めない）".into(), ..AdoError::default() };
        let os = |e: windows::core::Error| AdoError {
            hresult: e.code().0,
            method: "GetRows（配列を読めない）".into(),
            hresult_text: e.message(),
            ..AdoError::default()
        };
        // SAFETY: 型が「VARIANT の配列」のときだけ配列の欄を読む。配列は v が持ち主で、この関数の間は生きる。
        // 読む数は配列の両方の次元の大きさの積で、読み終えたら必ず UnaccessData を呼ぶ
        unsafe {
            let inner = &v.Anonymous.Anonymous;
            let array = inner.Anonymous.parray;
            if inner.vt.0 != VT_ARRAY.0 | VT_VARIANT.0 || array.is_null() || SafeArrayGetDim(array) != 2 {
                return Err(bad());
            }
            let size = |d: u32| -> Result<usize, AdoError> {
                let n = SafeArrayGetUBound(array, d).map_err(os)? - SafeArrayGetLBound(array, d).map_err(os)? + 1;
                usize::try_from(n).map_err(|_| bad())
            };
            let (cols, rows) = (size(1)?, size(2)?);
            if cols == 0 || rows == 0 {
                return Ok(Vec::new());
            }
            let mut data = std::ptr::null_mut();
            SafeArrayAccessData(array, &mut data).map_err(os)?;
            let cells = std::slice::from_raw_parts(data as *const VARIANT, cols * rows);
            let got = cells.chunks(cols).map(|row| row.iter().map(value_text).collect()).collect();
            let _ = SafeArrayUnaccessData(array);
            Ok(got)
        }
    }

    /// Recordset の見出しと、残りの行の全部を読む。
    fn recordset(rs: &Obj) -> Result<(Vec<String>, Vec<Vec<String>>), AdoError> {
        let bad = |what: &str| AdoError { method: what.to_string(), ..AdoError::default() };
        let fields = rs.child(&call("Fields", vec![]))?;
        let count = number(&fields.invoke(&call("Count", vec![]))?).ok_or_else(|| bad("Fields.Count（数に読めない）"))?;
        let mut headers = Vec::new();
        for i in 0..count as i32 {
            headers.push(fields.child(&call("Item", vec![Arg::Int(i)]))?.invoke(&call("Name", vec![]))?.to_string());
        }
        // 行が無いと、GetRows は失敗する
        let end = rs.invoke(&call("EOF", vec![]))?;
        if bool::try_from(&end).unwrap_or(false) {
            return Ok((headers, Vec::new()));
        }
        Ok((headers, rows_of(&rs.invoke(&call("GetRows", vec![]))?)?))
    }

    fn read_in_com(dst: &str, table: &str, limit: usize) -> Result<super::Read, String> {
        let env = environment();
        let mut ado = open_ace(dst, &env)?;
        let r = (|| {
            let rs = ado.conn.child(&execute_call(&super::select_top_sql(table, limit)))?;
            let (headers, rows) = recordset(&rs)?;
            let _ = rs.invoke(&call("Close", vec![]));
            drop(rs);
            // 先頭だけ読んだときだけ、全体の件数を数える
            let total = if rows.len() < limit { rows.len() } else { ado.count(&super::count_sql(table))?.max(0) as usize };
            Ok((headers, rows, total))
        })();
        ado.close();
        r.map_err(|e: AdoError| {
            log_line(format!("ACCDB_READ_FAILED {} {}", e.detail(), env.summary()));
            format!("ACCESS の表「{table}」を読めませんでした: {}", e.detail())
        })
    }

    /// COM を初期化した糸で f を流す。f の中で作った COM の物は、f の中で手放すこと。
    fn with_com<T>(f: impl FnOnce() -> T) -> T {
        // SAFETY: この糸で初期化した分だけを、f が終わってから片付ける
        unsafe {
            let inited = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
            let r = f();
            if inited {
                CoUninitialize();
            }
            r
        }
    }

    pub fn read(dst: &str, table: &str, limit: usize) -> Result<super::Read, String> {
        with_com(|| read_in_com(dst, table, limit))
    }

    /// 作りたての Recordset（ACE は要らない）で、読み方（見出し・型・GetRows）を確かめる。
    #[cfg(test)]
    pub(super) fn recordset_round_trip(rows: &[[&str; 3]]) -> Result<(Vec<String>, Vec<Vec<String>>), String> {
        use super::put_call;
        with_com(|| {
            (|| {
                let rs = Obj::create("ADODB.Recordset", CLSCTX_INPROC_SERVER)?;
                rs.invoke(&put_call("CursorLocation", Arg::Int(3)))?; // adUseClient（接続なしで持つ）
                let fields = rs.child(&call("Fields", vec![]))?;
                // adVarWChar=202・adDate=7・adDouble=5。最後の 32 は adFldIsNullable
                for (n, t, size) in [("品番", 202, 50), ("日付", 7, 0), ("数", 5, 0)] {
                    fields.invoke(&call("Append", vec![Arg::Text(n.into()), Arg::Int(t), Arg::Int(size), Arg::Int(32)]))?;
                }
                rs.invoke(&call("Open", vec![]))?;
                for r in rows {
                    rs.invoke(&call("AddNew", vec![]))?;
                    for (i, v) in r.iter().enumerate().filter(|(_, v)| !v.is_empty()) {
                        fields.child(&call("Item", vec![Arg::Int(i as i32)]))?.invoke(&put_call("Value", Arg::Text(v.to_string())))?;
                    }
                    rs.invoke(&call("Update", vec![]))?;
                }
                if !rows.is_empty() {
                    rs.invoke(&call("MoveFirst", vec![]))?;
                }
                recordset(&rs)
            })()
            .map_err(|e: AdoError| e.detail())
        })
    }
}

/// ACCESS の部品（書き出しに使うどちらか）が、この PC に入っているか。無ければ理由。
#[cfg(windows)]
pub fn com_probe() -> Result<(), String> {
    if [Way::Engine, Way::Access].iter().any(|w| com::registered(w.prog_id())) {
        return Ok(());
    }
    Err("この PC に ACCESS の部品がありません（Access 本体か、無料の Access Runtime を入れると使えます）".into())
}

/// 読み出した表（見出し・行・件数）。
pub type Read = (Vec<String>, Vec<Vec<String>>, usize);

/// OLE の日付（1899-12-30 からの日数。小数は時刻）を、2026-01-02 09:05:07 の形にする。
/// 0 時ちょうどは日付だけ、日付の無い値（0 日目）は時刻だけ（Windows の見せ方と同じ）。
#[cfg_attr(not(windows), allow(dead_code))]
fn date_text(v: f64) -> String {
    let day = v.trunc();
    let seconds = ((v - day).abs() * 86400.0).round() as i64; // 負の日付でも、小数は 0 時からの進み
    let base = chrono::NaiveDate::from_ymd_opt(1899, 12, 30).and_then(|d| d.and_hms_opt(0, 0, 0));
    let at = base
        .filter(|_| day.abs() < 4_000_000.0)
        .and_then(|b| b.checked_add_signed(chrono::Duration::days(day as i64) + chrono::Duration::seconds(seconds)));
    match at {
        Some(t) if day == 0.0 => t.format("%H:%M:%S").to_string(),
        Some(t) if seconds % 86400 == 0 => t.format("%Y-%m-%d").to_string(),
        Some(t) => t.format("%Y-%m-%d %H:%M:%S").to_string(),
        None => v.to_string(),
    }
}

/// 表の先頭の行を選ぶ SQL。
#[cfg_attr(not(windows), allow(dead_code))]
fn select_top_sql(table: &str, limit: usize) -> String {
    format!("SELECT TOP {limit} * FROM {}", bracket(table))
}

/// ACCESS（.accdb）の表を、先頭の limit 行まで読む（データビュワー・結合の材料・後処理の見本）。ACE（ADO）を使い、Access は起こさない。
#[cfg(windows)]
pub fn read_table(src: &Path, table: &str, limit: usize) -> Result<Read, String> {
    let (dst, table) = (src.to_string_lossy().into_owned(), table.to_string());
    std::thread::spawn(move || com::read(&dst, &table, limit)).join().unwrap_or_else(|_| Err("COM の糸が落ちました".into()))
}

#[cfg(not(windows))]
pub fn read_table(_: &Path, _: &str, _: usize) -> Result<Read, String> {
    Err("ACCESS は Windows でのみ表示できます".into())
}

/// Windows 以外には Access も COM も無い。
#[cfg(not(windows))]
pub fn com_probe() -> Result<(), String> {
    Err("Windows 以外では Access の COM を使えません".into())
}

/// `accdb` の答え。COM が起こせて、空のテンプレートが置いてあれば使える（テンプレートを複製して書く方式）。
pub fn capability(com: Result<(), String>, template: &str, template_is_file: bool) -> Value {
    match com {
        Err(e) => json!({"ok": false, "detail": format!("ACCESS は使えません: {e}")}),
        Ok(()) if template_is_file => json!({"ok": true, "detail": format!("テンプレート方式: {template}")}),
        Ok(()) => json!({"ok": false, "detail": format!("ACCDBテンプレート未配置: {template}")}),
    }
}

/// 出力の形式ごとの使える・使えない（`GET /api/output-capabilities` の本文）。SQLite・CSV・TXT・XLSX は exe が内蔵で書くので常に使える。
pub fn capabilities(accdb: Value) -> Value {
    // 並びは Flask の jsonify と同じ（キーの名前順）
    json!({
        "accdb": accdb,
        "csv": {"ok": true, "detail": "内蔵"},
        "parquet": {"ok": true, "detail": "内蔵（Parquet を直接書く）"},
        "sqlite3": {"ok": true, "detail": "内蔵（SQLite）"},
        "txt": {"ok": true, "detail": "内蔵"},
        "xlsx": {"ok": true, "detail": "内蔵（ZIP/XML を直接書く）"},
    })
}

/// GET /api/output-capabilities
pub(crate) fn get_capabilities(core: &Core, _: &Ask, _: &[String]) -> Reply {
    answer(core).unwrap_or_else(|_| Reply::pass())
}

fn answer(core: &Core) -> R<Reply> {
    let c = config::read(core)?;
    let b = core.bases().ok_or(Pass)?;
    // 設定の値が文字でなければ、ひな形の場所が決まらないので答えない
    let raw = match c.get("accdb_template") {
        None => r".\assets\empty.accdb".to_string(),
        Some(Value::String(s)) => s.clone(),
        Some(_) => return Err(Pass),
    };
    let com = com_probe();
    let (template, is_file) = if com.is_ok() {
        let t = b.resolve_path(Some(&raw), None);
        let f = std::fs::metadata(Path::new(&t)).map(|m| m.is_file()).unwrap_or(false);
        (t, f)
    } else {
        (String::new(), false)
    };
    Ok(Reply::json(200, &capabilities(capability(com, &template, is_file))))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    /// 1 列だけの表の中身。
    fn one(v: &[&str]) -> Vec<Vec<String>> {
        v.iter().map(|s| vec![s.to_string()]).collect()
    }

    // ---- 列の型と値 ----

    /// 値の無い列も、決めた型のままの列になる。
    #[test]
    fn empty_columns_keep_the_decided_type() {
        for kind in ["text", "integer", "numeric", "real", "date", "datetime"] {
            assert_eq!(cells_of(kind, &one(&["", ""]), 0).ddl(), column_type(kind), "{kind}");
        }
    }

    /// 決めた型で読めない値が 1 つでもあれば、その列は値を落とさない型になる。
    #[test]
    fn a_column_widens_instead_of_losing_values() {
        for (kind, cells, want) in [
            ("text", vec!["1", "001", "A1"], "LONGTEXT"),
            ("integer", vec!["1", "", "-2147483648", "2147483647"], "LONG"),
            ("integer", vec!["2147483648"], "DOUBLE"),
            ("integer", vec!["9007199254740993"], "LONGTEXT"),
            ("integer", vec!["1", "2.5"], "DOUBLE"),
            ("integer", vec!["1", "A1"], "LONGTEXT"),
            ("numeric", vec!["1.5", "-2", "1e3"], "DOUBLE"),
            ("numeric", vec!["1,234"], "LONGTEXT"),
            ("numeric", vec!["nan"], "LONGTEXT"),
            ("date", vec!["2026-01-02", ""], "DATETIME"),
            ("datetime", vec!["2026-01-02", "2026-01-02 03:04:05"], "DATETIME"),
            ("date", vec!["2026-01-02", "未定"], "LONGTEXT"),
            ("date", vec!["0099-12-31"], "LONGTEXT"),
        ] {
            assert_eq!(cells_of(kind, &one(&cells), 0).ddl(), want, "{kind} {cells:?}");
        }
    }

    #[test]
    fn values_keep_their_type_and_blanks_stay_empty() {
        let body = vec![texts(&["001", "7", "1.5", "2026-01-02 09:05:07"]), texts(&["", " ", "", ""]), texts(&["A1"])];
        let p = Plan::new(&body, &["text", "integer", "numeric", "datetime"], 4);
        let row = |r| (0..4).map(|c| p.value(r, c)).collect::<Vec<_>>();
        let when = 46024.0 + 32707.0 / 86400.0;
        assert_eq!(row(0), [Some(Arg::Text("001".into())), Some(Arg::Int(7)), Some(Arg::Real(1.5)), Some(Arg::Stamp(when))]);
        assert_eq!(row(1), [None, None, None, None]);
        assert_eq!(row(2), [Some(Arg::Text("A1".into())), None, None, None], "短い行の残りは未入力");
    }

    /// 書く日付と、読んで字にする日付が、行って戻って同じになる。
    #[test]
    fn dates_go_there_and_back() {
        let days = |y, m, d| (chrono::NaiveDate::from_ymd_opt(y, m, d).unwrap() - chrono::NaiveDate::default()).num_days();
        for (day, sec, want) in [
            (days(2026, 1, 2), 0, "2026-01-02"),
            (days(2026, 1, 2), 32707, "2026-01-02 09:05:07"),
            (days(1899, 12, 29), 21600, "1899-12-29 06:00:00"),
            (days(1850, 5, 6), 86399, "1850-05-06 23:59:59"),
            (days(9999, 12, 31), 86399, "9999-12-31 23:59:59"),
        ] {
            assert_eq!(date_text(ole_date(day, sec).unwrap()), want);
        }
        assert_eq!((ole_date(days(100, 1, 1), 0), ole_date(days(99, 12, 31), 0)), (Some(-657_434.0), None));
    }

    #[test]
    fn widened_columns_are_reported_without_names_or_values() {
        let body = vec![texts(&["1", "ひみつ"]), texts(&["A-9", "x"]), texts(&["2", ""])];
        let p = Plan::new(&body, &["integer", "text"], 2);
        assert_eq!(
            p.widened(&["integer", "text"], &body),
            ["ACCDB_WIDEN col=1 from=LONG to=LONGTEXT cells=1 first_row=2 first_class=text:len3:a"]
        );
        assert_eq!(ddl_line(&p.columns), "ACCDB_DDL columns=2 types=[1:LONGTEXT,2:LONGTEXT]");
    }

    #[test]
    fn value_classes_never_show_the_value() {
        for (v, want) in [
            ("", "empty"),
            ("12", "int:len2"),
            ("-12", "int:len3"),
            ("007", "digits0:len3"),
            ("1.50", "dec:len4"),
            ("2026-12-10", "date"),
            ("2026-12-10 09:05:07", "datetime"),
            ("1,234", "text:len5:asn"),
            ("東京", "text:len2:w"),
            ("😀", "text:len1:x"),
        ] {
            assert_eq!(value_class(v), want, "{v}");
        }
    }

    #[test]
    fn sql_pieces_quote_the_names() {
        let columns = Plan::new(&[], &["integer", "datetime", "numeric", "text"], 4).columns;
        assert_eq!(
            create_table_sql("表]1", &texts(&["件数", "日時", "x]y", "名前"]), &columns),
            "CREATE TABLE [表]]1] ([件数] LONG, [日時] DATETIME, [x]]y] DOUBLE, [名前] LONGTEXT)"
        );
        assert_eq!(count_sql("表]1"), "SELECT COUNT(*) AS C FROM [表]]1]");
        assert_eq!(select_top_sql("在庫]表", 5), "SELECT TOP 5 * FROM [在庫]]表]");
    }

    #[test]
    fn capability_follows_com_and_template() {
        assert_eq!(capability(Ok(()), "C:\\t.accdb", true), json!({"ok": true, "detail": "テンプレート方式: C:\\t.accdb"}));
        assert!(capability(Ok(()), "C:\\t.accdb", false)["detail"].as_str().unwrap().starts_with("ACCDBテンプレート未配置"));
        assert_eq!(capability(Err("x".into()), "", true)["ok"], json!(false));
        let all = capabilities(json!({"ok": false}));
        assert_eq!(all.as_object().unwrap().keys().cloned().collect::<Vec<_>>(), ["accdb", "csv", "parquet", "sqlite3", "txt", "xlsx"]);
    }

    fn folder(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("accdb-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_template_is_checked_first() {
        let dir = folder("tpl");
        for (name, bytes, want) in [
            ("no.accdb", None, "ACCDB空テンプレートがありません: "),
            ("t.txt", Some("x"), "ACCDBテンプレートの拡張子が不正です: "),
            ("e.accdb", Some(""), "ACCDBテンプレートが空ファイルです: "),
        ] {
            let p = dir.join(name);
            if let Some(b) = bytes {
                std::fs::write(&p, b).unwrap();
            }
            assert!(check_template(&p).unwrap_err().starts_with(want), "{name}");
        }
        std::fs::write(dir.join("ok.accdb"), b"x").unwrap();
        assert!(check_template(&dir.join("ok.accdb")).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_output_leaves_no_file() {
        let dir = folder("w");
        let (tpl, dst) = (dir.join("t.accdb"), dir.join("o.accdb"));
        std::fs::write(&tpl, b"x").unwrap();
        let many: Vec<String> = (0..256).map(|i| format!("c{i}")).collect();
        let e = write(&dst, &tpl, "", &many, &[], &[]).unwrap_err();
        assert!(e.starts_with("ACCESS(accdb)出力に失敗しました: ") && e.contains("255 個まで"), "{e}");
        // ひな形が ACCESS のファイルではない（Windows の外では、書く道が無い）
        assert!(write(&dst, &tpl, "", &texts(&["a"]), &one(&["1"]), &["text"]).is_err());
        assert!(!dst.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ---- 書く手順（偽の DAO で、Linux でも確かめる） ----

    fn err(method: &str, hresult: u32) -> AdoError {
        AdoError { hresult: hresult as i32, method: method.into(), description: "だめ".into(), ..AdoError::default() }
    }

    /// 呼ばれた順を残す偽の DAO。`fail` は、失敗させる呼び出し（道・名前・HRESULT）。`hang_on` の呼び出しでは、合図が来るまで戻らない。
    #[derive(Default)]
    struct Fake {
        way: Option<Way>,
        seen: Vec<String>,
        fail: Vec<(Option<Way>, &'static str, u32)>,
        rows: i64,
        /// 件数の答えを、入れた行からずらす数。
        lose: i64,
        held: Vec<Node>,
        hang_on: &'static str,
        unblock: Option<mpsc::Receiver<()>>,
    }

    impl Fake {
        fn step(&mut self, name: &str) -> Result<(), AdoError> {
            if self.hang_on == name {
                let _ = self.unblock.as_ref().map(|u| u.recv());
                return Err(err(name, 0x8007_06BA));
            }
            match self.fail.iter().find(|(w, n, _)| *n == name && (w.is_none() || *w == self.way)) {
                Some((_, _, h)) => Err(err(name, *h)),
                None => Ok(()),
            }
        }
    }

    impl Dao for Fake {
        fn start(&mut self, way: Way) -> Result<(), AdoError> {
            self.way = Some(way);
            self.seen.push(format!("start {}", way.prog_id()));
            self.step("start")?;
            self.held.push(if way == Way::Engine { Node::Engine } else { Node::App });
            Ok(())
        }

        fn invoke(&mut self, on: Node, c: &Call, into: Option<Node>) -> Result<Option<i64>, AdoError> {
            if !self.held.contains(&on) {
                return Err(err("（呼ぶ先の物がありません）", 0));
            }
            let args: Vec<String> = c.args.iter().map(|a| format!("{a:?}")).collect();
            self.seen.push(format!("{on:?}.{}({})", c.name, args.join(", ")));
            self.step(c.name)?;
            self.rows += i64::from(c.name == "Update");
            self.held.extend(into);
            Ok((c.name == "Value").then_some(self.rows - self.lose))
        }

        fn bind(&mut self, n: usize) -> Result<(), AdoError> {
            self.seen.push(format!("bind {n}"));
            Ok(())
        }

        fn put(&mut self, c: usize, v: Arg) -> Result<(), AdoError> {
            self.seen.push(format!("{c} = {v:?}"));
            self.step("put")
        }

        fn release(&mut self, n: Node) {
            if n == Node::Engine {
                let _ = self.step("release");
            }
            self.held.retain(|x| *x != n);
        }
    }

    fn steps(body: &[Vec<String>], kinds: &[&str]) -> Steps {
        let plan = Plan::new(body, kinds, kinds.len());
        let headers: Vec<String> = (0..kinds.len()).map(|i| format!("c{i}")).collect();
        Steps {
            dst: "o.accdb".into(),
            table: "表".into(),
            create: create_table_sql("表", &headers, &plan.columns),
            plan,
            progress: Progress::new(),
        }
    }

    fn env() -> Env {
        Env { process_bits: 64, registered: vec![("DAO.DBEngine.120".into(), true)] }
    }

    fn run(dao: &mut Fake, body: &[Vec<String>], kinds: &[&str]) -> (Result<i64, String>, Vec<String>) {
        let mut log = Vec::new();
        let r = run_ways(&steps(body, kinds), &env(), dao, &mut |l| log.push(l));
        assert!(dao.held.is_empty(), "手放していない物: {:?}", dao.held);
        (r, log)
    }

    #[test]
    fn rows_are_written_with_their_types() {
        let mut dao = Fake::default();
        let (r, log) = run(&mut dao, &[texts(&["001", "5"]), texts(&["A1", ""])], &["text", "integer"]);
        assert_eq!(r, Ok(2));
        let want = r#"start DAO.DBEngine.120
Engine.OpenDatabase(Text("o.accdb"), Bool(true))
Db.Execute(Text("DROP TABLE [表]"), Int(128))
Db.Execute(Text("CREATE TABLE [表] ([c0] LONGTEXT, [c1] LONG)"), Int(128))
Db.OpenRecordset(Text("表"), Int(1))
Rs.Fields()
bind 2
Engine.BeginTrans()
Rs.AddNew()
0 = Text("001")
1 = Int(5)
Rs.Update()
Rs.AddNew()
0 = Text("A1")
Rs.Update()
Engine.CommitTrans()
Rs.Close()
Db.OpenRecordset(Text("SELECT COUNT(*) AS C FROM [表]"))
Rs.Fields()
Fields.Item(Int(0))
Field.Value()
Rs.Close()
Db.Close()"#;
        assert_eq!(dao.seen.join("\n"), want);
        assert!(log.iter().any(|l| l == "ACCDB_WAY way=DAO.DBEngine.120 rows=2"), "{log:?}");
        for name in ["start", "open", "create", "rows", "count", "close", "release"] {
            assert!(log.iter().any(|l| l.starts_with(&format!("ACCDB_STEP name={name} ms=")) && l.ends_with("ok=true")), "{name}: {log:?}");
        }
    }

    #[test]
    fn long_tables_are_committed_in_pieces() {
        let mut dao = Fake::default();
        let body = one(&vec!["1"; ROWS_PER_COMMIT + 1]);
        assert_eq!(run(&mut dao, &body, &["integer"]).0, Ok(ROWS_PER_COMMIT as i64 + 1));
        let count = |n: &str| dao.seen.iter().filter(|s| *s == n).count();
        assert_eq!((count("Engine.BeginTrans()"), count("Engine.CommitTrans()")), (2, 2));
        assert_eq!(run(&mut Fake::default(), &[], &["integer"]).0, Ok(0), "0 行でも表はできる");
    }

    /// 部品を起こせない・ファイルを開けないときだけ、Access の側の DAO へ移る。
    #[test]
    fn access_is_used_only_when_the_engine_cannot_start_or_open() {
        for stage in ["start", "OpenDatabase"] {
            let mut dao = Fake { fail: vec![(Some(Way::Engine), stage, 0x8004_0154)], ..Fake::default() };
            let (r, log) = run(&mut dao, &one(&["1"]), &["text"]);
            assert_eq!(r, Ok(1), "{log:?}");
            let at = dao.seen.iter().position(|s| s == "start Access.Application").unwrap();
            assert_eq!(
                dao.seen[at + 1..at + 4],
                ["App.Visible(Bool(false))", "App.AutomationSecurity(Int(3))", "App.DBEngine()"],
                "{stage}"
            );
            assert_eq!(dao.seen.last().unwrap(), "App.Quit(Int(2))");
            assert!(log.iter().any(|l| l.starts_with("ACCDB_FAILED way=DAO.DBEngine.120 ")), "{log:?}");
        }
        for stage in ["Execute", "put", "Update"] {
            let mut dao = Fake { fail: vec![(None, stage, 1)], ..Fake::default() };
            assert!(run(&mut dao, &one(&["1"]), &["text"]).0.is_err());
            assert!(!dao.seen.iter().any(|s| s.contains("Access.Application")), "{stage}: 書き始めてからの失敗では道を替えない");
            assert_eq!(dao.seen.last().unwrap(), "Db.Close()", "{stage}: 失敗しても閉じる");
        }
    }

    #[test]
    fn failures_say_where_and_what_to_do() {
        let mut dao = Fake { fail: vec![(None, "start", 0x8004_0154)], ..Fake::default() };
        let e = run(&mut dao, &one(&["1"]), &["text"]).0.unwrap_err();
        assert!(e.starts_with("この PC に ACCESS の部品がありません。次にすること: ") && e.contains("Access.Application: "), "{e}");
        let mut dao = Fake { fail: vec![(None, "put", 1)], ..Fake::default() };
        let e = run(&mut dao, &one(&["", "1"]), &["integer"]).0.unwrap_err();
        assert!(e.contains("「行を入れる」で失敗。2 行目・1 列目（LONG）: ") && e.contains("0x00000001") && e.contains("「だめ」"), "{e}");
        let mut dao = Fake { lose: 1, ..Fake::default() };
        let e = run(&mut dao, &one(&["1", "2"]), &["text"]).0.unwrap_err();
        assert!(e.contains("ACCDB件数検査に失敗 expected=2 actual=1"), "{e}");
    }

    // ---- 止まったときの守り ----

    /// 偽の MSACCESS.EXE の一覧。`terminate` が来たら（`unblock` があれば）止まっている呼び出しを戻す。
    struct FakeProcs {
        listed: Option<Vec<u32>>,
        killed: Mutex<Vec<u32>>,
        unblock: Mutex<Option<mpsc::Sender<()>>>,
    }

    impl Procs for FakeProcs {
        fn access_pids(&self) -> Option<Vec<u32>> {
            self.listed.clone()
        }

        fn terminate(&self, pid: u32) -> bool {
            self.killed.lock().unwrap().push(pid);
            if let Some(tx) = self.unblock.lock().unwrap().as_ref() {
                let _ = tx.send(());
            }
            true
        }
    }

    fn quick() -> Limits {
        let ms = Duration::from_millis;
        Limits { stall: ms(60), grace: ms(80), tick: ms(5), settle: ms(30), post: ms(40) }
    }

    type Hung = (Result<i64, String>, Vec<u32>, Vec<String>, mpsc::Sender<()>);

    /// 止まる DAO を見張りの下で流す。→ (結果, 終わらせた番号, ログ, 送り手〈放すまで止まったままにする〉)。
    fn hang_run(hang_on: &'static str, listed: Option<Vec<u32>>, before: Option<Vec<u32>>, kill_unblocks: bool) -> Hung {
        let (tx, rx) = mpsc::channel();
        let unblock = Mutex::new(kill_unblocks.then(|| tx.clone()));
        let procs = Arc::new(FakeProcs { listed, killed: Mutex::default(), unblock });
        let s = steps(&one(&["1", "2", "3"]), &["integer"]);
        let progress = Arc::clone(&s.progress);
        let log = Mutex::new(Vec::<String>::new());
        let as_procs: Arc<dyn Procs> = procs.clone();
        let r = supervise(&progress, &quick(), &as_procs, before.as_deref(), &|l| log.lock().unwrap().push(l), move |out| {
            let mut dao = Fake { hang_on, unblock: Some(rx), ..Fake::default() };
            let _ = out.send(run_ways(&s, &env(), &mut dao, &mut |_| {}));
        });
        let killed = procs.killed.lock().unwrap().clone();
        let log = log.lock().unwrap().clone();
        (r, killed, log, tx)
    }

    #[test]
    fn a_stuck_call_is_cut_and_names_the_stage() {
        let (r, killed, log, _tx) = hang_run("OpenDatabase", Some(vec![100, 200]), Some(vec![100]), true);
        let e = r.unwrap_err();
        assert!(e.contains("「ファイルを開く」のまま") && e.contains("次にすること"), "{e}");
        assert_eq!(killed, [200], "自分が起こした分（前に無かった物）だけ終わらせる");
        assert!(log.iter().any(|l| l.starts_with("ACCDB_TIMEOUT stage=open ")), "{log:?}");
        assert_eq!((Limits::standard().stall.as_secs(), span_text(Limits::standard().stall)), (120, "2 分".to_string()));
    }

    #[test]
    fn a_thread_that_does_not_return_is_left_behind() {
        let (r, _, log, tx) = hang_run("Update", Some(vec![]), Some(vec![]), false);
        assert!(r.unwrap_err().contains("「行を入れる」のまま"));
        assert!(log.iter().any(|l| l.starts_with("ACCDB_ABANDON stage=rows")), "{log:?}");
        drop(tx);
    }

    #[test]
    fn nothing_is_killed_when_the_earlier_list_is_unknown() {
        let (r, killed, log, _tx) = hang_run("OpenDatabase", Some(vec![1, 2]), None, true);
        assert!(r.is_err() && killed.is_empty(), "前の様子が分からなければ、利用者の Access かもしれない");
        assert!(log.iter().any(|l| l.starts_with("ACCDB_ACCESS_LEFTOVER skipped=")), "{log:?}");
    }

    #[test]
    fn a_hang_after_the_rows_are_checked_is_still_a_success() {
        let (r, _, log, _tx) = hang_run("release", Some(vec![]), Some(vec![]), false);
        assert_eq!(r, Ok(3), "{log:?}");
        assert!(log.iter().any(|l| l.starts_with("ACCDB_POST_QUIT_TIMEOUT stage=release")), "{log:?}");
    }

    /// 長い表でも、進んでいるあいだは切らない（上限は「進まない時間」だけ）。
    #[test]
    fn a_long_job_that_keeps_moving_is_not_cut() {
        let procs: Arc<dyn Procs> = Arc::new(FakeProcs { listed: Some(vec![]), killed: Mutex::default(), unblock: Mutex::default() });
        let progress = Progress::new();
        let (p, t) = (Arc::clone(&progress), Instant::now());
        let r = supervise(&progress, &quick(), &procs, Some(&[]), &|_| {}, move |tx| {
            while t.elapsed() < Duration::from_millis(300) {
                p.beat();
                std::thread::sleep(Duration::from_millis(2));
            }
            let _ = tx.send(Ok(9));
        });
        assert_eq!(r, Ok(9));
    }

    #[test]
    fn our_access_that_stayed_behind_is_ended_but_not_the_users() {
        for result in [Ok(3), Err("失敗".to_string())] {
            let procs = Arc::new(FakeProcs { listed: Some(vec![50, 300]), killed: Mutex::default(), unblock: Mutex::default() });
            let as_procs: Arc<dyn Procs> = procs.clone();
            let sent = result.clone();
            let r = supervise(&Progress::new(), &quick(), &as_procs, Some(&[50]), &|_| {}, move |tx| {
                let _ = tx.send(sent);
            });
            assert_eq!((r, procs.killed.lock().unwrap().clone()), (result, vec![300]));
        }
    }

    #[test]
    fn a_result_sent_before_a_stuck_cleanup_is_returned_at_once() {
        let procs: Arc<dyn Procs> = Arc::new(FakeProcs { listed: Some(vec![]), killed: Mutex::default(), unblock: Mutex::default() });
        let (hold_tx, hold_rx) = mpsc::channel::<()>();
        let t = Instant::now();
        let r = supervise(&Progress::new(), &quick(), &procs, Some(&[]), &|_| {}, move |tx| {
            let _ = tx.send(Ok(5));
            let _ = hold_rx.recv(); // CoUninitialize が戻らない
        });
        assert_eq!(r, Ok(5));
        assert!(t.elapsed() < Duration::from_millis(300));
        drop(hold_tx);
    }

    // ---- 読む側 ----

    #[test]
    fn ole_dates_become_plain_text() {
        for (v, want) in [
            (46024.0, "2026-01-02"),
            (46024.0 + 32707.0 / 86400.0, "2026-01-02 09:05:07"),
            (46_024.999_999, "2026-01-03"),
            (0.0, "00:00:00"),
            (0.5, "12:00:00"),
            (-1.25, "1899-12-29 06:00:00"),
            (2_958_465.0, "9999-12-31"),
        ] {
            assert_eq!(date_text(v), want, "{v}");
        }
    }

    #[test]
    fn open_failure_lists_every_provider() {
        let tried: Vec<(String, AdoError)> = providers().iter().map(|p| (p.to_string(), err("Open", 0x800A_0E7A))).collect();
        let m = open_failure_message(&tried, &env());
        assert!(m.contains("Microsoft.ACE.OLEDB.16.0: ") && m.contains("Microsoft.ACE.OLEDB.12.0: ") && m.contains("0x800A0E7A"), "{m}");
        assert!(m.contains("（64bit）と同じか"), "{m}");
    }

    #[cfg(windows)]
    #[test]
    fn recordset_is_read_through_com() {
        let rows = [["A001", "2026/01/02 09:05:07", "1.5"], ["日本語", "2026/01/03", "-3"], ["空", "", ""]];
        let (headers, got) = com::recordset_round_trip(&rows).unwrap();
        assert_eq!(headers, ["品番", "日付", "数"]);
        assert_eq!(got, [["A001", "2026-01-02 09:05:07", "1.5"], ["日本語", "2026-01-03", "-3"], ["空", "", ""]]);
        assert_eq!(com::recordset_round_trip(&[]).unwrap().1, Vec::<Vec<String>>::new());
    }

    /// 本物の ACCESS のデータベース エンジンで書き、読み直して、1 字も変わらないこと。
    /// エンジンの無い PC では飛ばす。Windows の CI は先にエンジンを入れ、`DATARELAY_ACE_REQUIRED=1` で飛ばすことを許さない。
    #[cfg(windows)]
    #[test]
    fn ace_roundtrip() {
        use std::io::Write;
        if !com::registered(Way::Engine.prog_id()) {
            assert!(std::env::var_os("DATARELAY_ACE_REQUIRED").is_none(), "ACCESS のデータベース エンジンが入っていない");
            let _ = writeln!(std::io::stderr(), "ACE_ROUNDTRIP skipped");
            return;
        }
        let tpl = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/empty.accdb");
        let dir = folder("ace");
        let dst = dir.join("out.accdb");
        let headers = texts(&["数字のあとに文字", "先頭の0", "文", "整数", "大きい整数", "小数", "日付", "日時", "日付と決めた文字"]);
        let kinds = ["text", "text", "text", "integer", "integer", "numeric", "date", "datetime", "date"];
        let long = "長い文".repeat(30_000);
        let odd = ["", "東京, \"A\"", "1 行目\r\n2 行目", "😀髙①～", " 前後の空白 ", "2026-01-02", "1E5", long.as_str()];
        // 数字が続いたあとの文字・先頭の 0（取り込ませていたときに消えた物）と、区切りをまたぐ行の数
        let body: Vec<Vec<String>> = (0..ROWS_PER_COMMIT + 500)
            .map(|i| {
                let blank = i % 7 == 3;
                let or = |v: String| if blank { String::new() } else { v };
                vec![
                    if i < 15_000 { i.to_string() } else { format!("A{i}") },
                    format!("{i:06}"),
                    odd[if i < 80 { i % 8 } else { i % 7 }].to_string(),
                    or((i as i64 - 9_000).to_string()),
                    or((i as i64 * 10_000_000_007).to_string()),
                    or(format!("{}.5", i)),
                    or("2026-01-02".into()),
                    or(format!("1899-12-29 06:{:02}:{:02}", i / 60 % 60, i % 60)),
                    if i == 12_345 { "未定".into() } else { "2026-01-02".into() },
                ]
            })
            .collect();
        // 同じアプリの中で、続けて何度でも書けること
        for name in ["表 1", "仕掛"] {
            let t = Instant::now();
            assert_eq!(write(&dst, &tpl, name, &headers, &body, &kinds), Ok(body.len()));
            let unaligned = com::UNALIGNED.load(std::sync::atomic::Ordering::Relaxed);
            // eprintln! は、合格した試験では表示されない。CI の記録に残すため、直接書く
            let _ = writeln!(
                std::io::stderr(),
                "ACE_ROUNDTRIP rows={} columns={} ms={} unaligned={unaligned}",
                body.len(),
                headers.len(),
                t.elapsed().as_millis()
            );
            let (h, rows, total) = read_table(&dst, name, body.len()).unwrap();
            assert_eq!((h, total), (headers.clone(), body.len()));
            for (i, (got, want)) in rows.iter().zip(&body).enumerate() {
                assert_eq!(got, want, "{} 行目", i + 1);
            }
        }
        let e = write(&dst, &tpl, "t", &texts(&["同じ名前", "同じ名前"]), &[], &["text", "text"]).unwrap_err();
        assert!(e.contains("「表を作る」で失敗") && !dst.exists(), "{e}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
