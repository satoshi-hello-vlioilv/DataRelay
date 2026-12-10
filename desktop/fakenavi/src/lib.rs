//! SymNaviA.dll の代わりの偽の DLL（試験用）。実際の Navigator サーバーへはつながない。
//!
//! 同じ名前の関数を公開し（呼び出し規約は `extern "system"`。Windows の 64 ビットでは SymNaviA.dll と同じ）、
//! 決まった答えを返し、呼ばれた順序と引数を FAKENAVI_TRACE のファイルに 1 行 1 件の JSON で記録する（パスワードは伏せる）。
//! Python（lib/navigator_api.py・ctypes）と Rust（core/src/navi.rs・libloading）が同じ相手を呼び、
//! 記録した呼び出しの順序・引数と、受け取った答えが同じになることを、試験が確かめる。
//!
//! 偽の世界（決まった答え）:
//!   - ログオン: 利用者 `ok`・パスワード `pw` だけが通る。それ以外は NAVI_ERROR_LOGON（0x6）
//!   - RNE を開く: パスのファイルが存在すれば開ける。なければ NAVI_ERROR_OPEN（0xA）。名前に `broken` を含む物は NAVI_ERROR_CATALOG（0xB）、
//!     `silent` を含む物は、サーバーのメッセージが空のまま NAVI_ERROR_CATALOG（0xB）
//!   - 実行: 3 行・2 列（見出し a,b）。NAVI_DOWNLOADLATER なら、結果は作るがまだ転送しない
//!   - 保存: CSV・TXT などを、見出し＋行で書く。パスの先が書けなければ NAVI_ERROR_SAVEDATA（0x10）
//!   - 管理ポイント: 名前に `timespan` を含む RNE は「時間フィールド」を持つ・`notime` は時間型が無い・`twotime` は条件欄に時間型が 2 つ。それ以外は
//!     条件（月度・区分）・表側（得意先・受注年月日）・表頭（支店・月次）。名前の返し方は 4 通り（ポインタ・バッファ・書かない・制御文字入り）。
//!   - カテゴリ: 名前に `cats` を含む RNE は、条件（月度・区分）・表側（得意先・明細番号）・表頭（支店・備考）。全値型（支店・明細番号・備考）は読み込むまで 0 件。
//!     明細番号は「すべて読み込む」が NAVI_ERROR_OVER8000・先頭一致なら読める。備考は「すべて読み込む」2 通りが NAVI_ERROR_ZERO・先頭一致なら読める。
//!     状態はどの形でも読み込めない（件数は 0 のまま）。絞り込みは軸ごとに通る形が違う（支店=まとめて・得意先=区切りなしの 1 件ずつ・備考=条件指定だけ・区分=どれも通らない）
//!   - データ項目: データ欄（売上・数量・単価）と条件欄（受注日・営業所・区分）。数量は項目間演算に使われていて削除できない。名前の返し方は 4 通り
//!     条件の通り方は項目ごとに違う（受注日=範囲の日付が 0 埋めのときだけ・営業所=「一致＋キー」だけ・区分=下限を含める形だけ・単価=どれも通らない）
//!     名前に `baddi` を含む RNE は、条件欄の項目の数が取れず、データ欄の 2 番目の項目が取れない
//!   - 期間: 時間型だけが持ち、変えられる（from が to より後なら NAVI_ERROR_VALUE）。値の返し方は from がポインタ・to がバッファ
//!   - エラー: 直前の失敗の詳細コードとメッセージを、NaviGetErrorCode・NaviGetErrorMessage で返す

#![allow(non_snake_case, clippy::missing_safety_doc)]

use std::ffi::{c_char, CStr};
use std::io::Write;
use std::sync::Mutex;

type L = i32;

const NAVI_OK: L = 0;
const NAVI_ERROR: L = 1;
const NAVI_EOD: L = 2;
const NAVI_DOWNLOADLATER: L = 1;

/// 偽の世界の状態。
struct World {
    session: bool,
    catalog: L,
    rows: L,
    cols: L,
    error_code: L,
    error_message: Vec<u8>,
    downloaded: L,
    deferred: bool,
    /// 開いた RNE の種類（0=通常・1=時間フィールドあり・2=時間型なし・3=条件欄に時間型が 2 つ）
    kind: u8,
    /// 変えた期間（ハンドル, 種類, from, to）
    periods: Vec<(L, L, String, String)>,
    /// 読み込んだ全値型のカテゴリ（ハンドル, 先頭一致の鍵）
    loaded: Vec<(L, String)>,
    /// 削除したデータ項目
    removed: Vec<L>,
    /// 差し替えた集計条件（項目, 条件, 範囲の形, 下限の扱い, 上限の扱い, 下限, 上限）
    conds: Vec<(L, L, L, L, L, String, String)>,
}

static WORLD: Mutex<World> = Mutex::new(World {
    session: false,
    catalog: 0,
    rows: 0,
    cols: 0,
    error_code: 0,
    error_message: Vec::new(),
    downloaded: 0,
    deferred: false,
    kind: 0,
    periods: Vec::new(),
    loaded: Vec::new(),
    removed: Vec::new(),
    conds: Vec::new(),
});

fn world() -> std::sync::MutexGuard<'static, World> {
    WORLD.lock().unwrap_or_else(|e| e.into_inner())
}

/// 文字（ANSI のバイト列。cp932 として読む。呼び出し側は日本語の Windows と同じ形で渡す）。
unsafe fn text(p: *const c_char) -> String {
    if p.is_null() {
        return String::new();
    }
    encoding_rs::SHIFT_JIS.decode_without_bom_handling(CStr::from_ptr(p).to_bytes()).0.into_owned()
}

/// 返すメッセージを ANSI（cp932）のバイト列へ。
fn ansi(s: &str) -> Vec<u8> {
    encoding_rs::SHIFT_JIS.encode(s).0.into_owned()
}

fn trace(name: &str, args: &str) {
    if let Ok(path) = std::env::var("FAKENAVI_TRACE") {
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(f, "{{\"fn\":\"{name}\",\"args\":{args}}}");
        }
    }
}

fn json(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

unsafe fn set_rc(rc: *mut L, v: L) {
    if !rc.is_null() {
        *rc = v;
    }
}

/// 失敗: 直前のエラーを覚え、rc に NAVI_ERROR を入れる。
unsafe fn fail(rc: *mut L, code: L, message: &str) {
    let mut w = world();
    w.error_code = code;
    w.error_message = ansi(message);
    set_rc(rc, NAVI_ERROR);
}

#[no_mangle]
pub unsafe extern "system" fn NaviOpenSession(rc: *mut L, user: *const c_char, password: *const c_char, server: *const c_char) {
    let (u, p, s) = (text(user), text(password), text(server));
    trace("NaviOpenSession", &format!("[{},\"***\",{}]", json(&u), json(&s)));
    if u == "ok" && p == "pw" {
        world().session = true;
        set_rc(rc, NAVI_OK);
    } else {
        fail(rc, 0x6, "ログオンに失敗しました");
    }
}

/// データソースへの接続（Oracle・SQL Server・RDA・汎用 DBMS）。偽の世界では、利用者 `ok` だけが通る（パスワードは伏せて記録する）。
unsafe fn connect(rc: *mut L, name: &str, user: *const c_char, extra: &str) {
    let u = text(user);
    trace(name, &format!("[{},\"***\",{}]", json(&u), json(extra)));
    if u == "ok" {
        set_rc(rc, NAVI_OK);
    } else {
        fail(rc, 0x7, "データソースへ接続できません");
    }
}

#[no_mangle]
pub unsafe extern "system" fn NaviConnectOracle(rc: *mut L, user: *const c_char, _password: *const c_char) {
    connect(rc, "NaviConnectOracle", user, "");
}

#[no_mangle]
pub unsafe extern "system" fn NaviConnectSQLServer(rc: *mut L, user: *const c_char, _password: *const c_char) {
    connect(rc, "NaviConnectSQLServer", user, "");
}

#[no_mangle]
pub unsafe extern "system" fn NaviConnectRDA(rc: *mut L, user: *const c_char, _password: *const c_char, server: *const c_char) {
    connect(rc, "NaviConnectRDA", user, &text(server));
}

#[no_mangle]
pub unsafe extern "system" fn NaviConnectBaseDBMS(
    rc: *mut L,
    kind: L,
    user: *const c_char,
    _password: *const c_char,
    option: *const c_char,
) {
    connect(rc, "NaviConnectBaseDBMS", user, &format!("{kind}:{}", text(option)));
}

#[no_mangle]
pub unsafe extern "system" fn NaviCloseSession() {
    trace("NaviCloseSession", "[]");
    world().session = false;
}

#[no_mangle]
pub unsafe extern "system" fn NaviIsSessionOpened() -> L {
    trace("NaviIsSessionOpened", "[]");
    L::from(world().session)
}

#[no_mangle]
pub unsafe extern "system" fn NaviOpenCatalog(rc: *mut L, path: *const c_char) -> L {
    let p = text(path);
    trace("NaviOpenCatalog", &format!("[{}]", json(&p)));
    if p.contains("broken") {
        fail(rc, 0xB, "カタログを開けません");
        return 0;
    }
    // サーバーのメッセージが空のまま失敗する場合（Python は「(なし)」と書く）
    if p.contains("silent") {
        fail(rc, 0xB, "");
        return 0;
    }
    if !std::path::Path::new(&p).is_file() {
        fail(rc, 0xA, "ファイルを開けません");
        return 0;
    }
    let mut w = world();
    w.kind = if p.contains("timespan") {
        1
    } else if p.contains("notime") {
        2
    } else if p.contains("twotime") {
        3
    } else if p.contains("cats") {
        4
    } else if p.contains("baddi") {
        5
    } else {
        0
    };
    w.periods.clear();
    w.loaded.clear();
    w.removed.clear();
    w.conds.clear();
    w.catalog = 7;
    w.rows = 0;
    w.cols = 2;
    set_rc(rc, NAVI_OK);
    7
}

#[no_mangle]
pub unsafe extern "system" fn NaviCloseCatalog(h: L) {
    trace("NaviCloseCatalog", &format!("[{h}]"));
    world().catalog = 0;
}

#[no_mangle]
pub unsafe extern "system" fn NaviExecuteCatalog(h: L, rc: *mut L, number: *mut L, mode: L, reserve: L) {
    trace("NaviExecuteCatalog", &format!("[{h},{mode},{reserve}]"));
    let mut w = world();
    w.rows = 3;
    w.cols = 2;
    w.downloaded = 0;
    w.deferred = mode == NAVI_DOWNLOADLATER;
    if !number.is_null() {
        *number = 3;
    }
    set_rc(rc, NAVI_OK);
}

#[no_mangle]
pub unsafe extern "system" fn NaviDownLoadData(h: L, rc: *mut L, rows: L, got: *mut L) {
    trace("NaviDownLoadData", &format!("[{h},{rows}]"));
    let mut w = world();
    let take = rows.clamp(0, w.rows - w.downloaded);
    w.downloaded += take;
    if !got.is_null() {
        *got = take;
    }
    set_rc(rc, if w.downloaded >= w.rows { NAVI_EOD } else { NAVI_OK });
}

#[no_mangle]
pub unsafe extern "system" fn NaviTerminateDL(h: L, rc: *mut L) {
    trace("NaviTerminateDL", &format!("[{h}]"));
    // 受信を打ち切る。保存は、受け取った分（downloaded）だけを書く（マニュアル 5.3.6「NaviSaveData はダウンロード済みの分しか書き出さない」）。
    // deferred はそのまま残す（NAVI_DOWNLOADLATER で実行した結果は、受け取った行数で数える）
    set_rc(rc, NAVI_OK);
}

#[no_mangle]
pub unsafe extern "system" fn NaviGetRecordNumber(h: L, rc: *mut L, n: *mut L) {
    trace("NaviGetRecordNumber", &format!("[{h}]"));
    if !n.is_null() {
        *n = world().rows;
    }
    set_rc(rc, NAVI_OK);
}

#[no_mangle]
pub unsafe extern "system" fn NaviGetFieldNumber(h: L, rc: *mut L, n: *mut L) {
    trace("NaviGetFieldNumber", &format!("[{h}]"));
    if !n.is_null() {
        *n = world().cols;
    }
    set_rc(rc, NAVI_OK);
}

#[no_mangle]
pub unsafe extern "system" fn NaviSaveData(h: L, rc: *mut L, path: *const c_char, ftype: L, repeat: L) {
    let p = text(path);
    trace("NaviSaveData", &format!("[{h},{},{ftype},{repeat}]", json(&p)));
    let (rows, deferred_got) = {
        let w = world();
        (w.rows, if w.deferred { w.downloaded } else { w.rows })
    };
    let mut body = String::from("a,b\n");
    for i in 0..deferred_got.min(rows) {
        body.push_str(&format!("{},{}\n", i + 1, (i + 1) * 10));
    }
    // FAKENAVI_SAVE_FILE: 保存するバイト列を指定する（値ごとの件数など、中身が要る試験用）
    let bytes = match std::env::var("FAKENAVI_SAVE_FILE").ok().and_then(|f| std::fs::read(f).ok()) {
        Some(b) => b,
        None => body.into_bytes(),
    };
    match std::fs::write(&p, bytes) {
        Ok(()) => set_rc(rc, NAVI_OK),
        Err(_) => fail(rc, 0x10, "データを保存できません"),
    }
}

#[no_mangle]
pub unsafe extern "system" fn NaviGetErrorCode(code: *mut L) {
    trace("NaviGetErrorCode", "[]");
    if !code.is_null() {
        *code = world().error_code;
    }
}

/// メッセージの置き場。呼び出し側へ返す char* は、次に呼ばれるまで有効（本物の DLL と同じく、呼び出し側は解放しない）。
static MESSAGE: Mutex<Vec<u8>> = Mutex::new(Vec::new());

#[no_mangle]
pub unsafe extern "system" fn NaviGetErrorMessage(rc: *mut L, message: *mut *const c_char) {
    trace("NaviGetErrorMessage", "[]");
    let mut buf = MESSAGE.lock().unwrap_or_else(|e| e.into_inner());
    *buf = world().error_message.clone();
    buf.push(0);
    if !message.is_null() {
        *message = buf.as_ptr().cast();
    }
    set_rc(rc, NAVI_OK);
}

// ---- 管理ポイントと期間 ----------------------------------------------------------------------------------------------

const SIDE: L = 1;
const HEAD: L = 2;
const COND: L = 3;

/// 名前を呼び出し側へ返す形。
#[derive(Clone, Copy)]
enum Form {
    /// 自前の領域のアドレスを書く
    Ptr,
    /// 渡された入れ物へ直接書く
    Buf,
    /// 何も書かない
    Unwritten,
    /// 制御文字の混じった並びを書く（名前として通らない）
    Garbage,
}

struct Cp {
    hcp: L,
    locate: L,
    name: &'static str,
    ctype: L,
    form: Form,
}

const CPS: &[Cp] = &[
    Cp { hcp: 101, locate: COND, name: "月度", ctype: 5, form: Form::Ptr },
    Cp { hcp: 102, locate: COND, name: "区分", ctype: 1, form: Form::Buf },
    Cp { hcp: 103, locate: SIDE, name: "得意先", ctype: 1, form: Form::Buf },
    Cp { hcp: 104, locate: SIDE, name: "受注年月日", ctype: 6, form: Form::Ptr },
    Cp { hcp: 105, locate: HEAD, name: "支店", ctype: 2, form: Form::Unwritten },
    Cp { hcp: 106, locate: HEAD, name: "月次", ctype: 5, form: Form::Garbage },
    Cp { hcp: 107, locate: COND, name: "受注日", ctype: 5, form: Form::Ptr },
    Cp { hcp: 108, locate: COND, name: "受注月度", ctype: 5, form: Form::Buf },
    Cp { hcp: 109, locate: SIDE, name: "明細番号", ctype: 2, form: Form::Buf },
    Cp { hcp: 110, locate: HEAD, name: "備考", ctype: 2, form: Form::Ptr },
    Cp { hcp: 111, locate: HEAD, name: "状態", ctype: 2, form: Form::Buf },
];

/// 開いている RNE の種類で見える管理ポイント（置き場ごとの並び）。
fn visible(locate: L) -> Vec<&'static Cp> {
    let kind = world().kind;
    CPS.iter()
        .filter(|c| c.locate == locate)
        .filter(|c| match kind {
            2 => c.hcp <= 106 && c.ctype != 5 && c.ctype != 6,
            3 => matches!(c.hcp, 102 | 103 | 107 | 108),
            4 => matches!(c.hcp, 101 | 102 | 103 | 105 | 109 | 110 | 111),
            _ => c.hcp <= 106,
        })
        .collect()
}

fn find(hcp: L) -> Option<&'static Cp> {
    CPS.iter().find(|c| c.hcp == hcp)
}

fn is_time(c: &Cp) -> bool {
    c.ctype == 5 || c.ctype == 6
}

/// 入れ物の先頭へ、leak した領域のアドレスを書く（本物の DLL が自前の領域のアドレスを書く形）。
unsafe fn write_ptr(buf: *mut c_char, bytes: &[u8]) {
    let leaked: &'static [u8] = Box::leak([bytes, &[0]].concat().into_boxed_slice());
    let addr = (leaked.as_ptr() as usize).to_le_bytes();
    std::ptr::copy_nonoverlapping(addr.as_ptr(), buf.cast::<u8>(), addr.len());
}

/// 入れ物へ直接書く。
unsafe fn write_buf(buf: *mut c_char, bytes: &[u8], cap: usize) {
    let n = bytes.len().min(cap - 1);
    std::ptr::copy_nonoverlapping(bytes.as_ptr(), buf.cast::<u8>(), n);
}

unsafe fn write_form(buf: *mut c_char, form: Form, bytes: &[u8], cap: usize) {
    match form {
        Form::Ptr => write_ptr(buf, bytes),
        Form::Buf => write_buf(buf, bytes, cap),
        Form::Unwritten => {}
        Form::Garbage => write_buf(buf, b"\x01\x02ab", cap),
    }
}

#[no_mangle]
pub unsafe extern "system" fn NaviGetControlPoint(h: L, rc: *mut L, label: *const c_char, locate: L, order: L) -> L {
    let name = text(label);
    trace("NaviGetControlPoint", &format!("[{h},{},{locate},{order}]", json(&name)));
    // 成功なのにハンドルが 0（見つからなかったのに rc が OK のまま返す DLL がありうる）
    if name == "ゼロ" {
        set_rc(rc, NAVI_OK);
        return 0;
    }
    let found = visible(locate).into_iter().filter(|c| c.name == name).nth(order.max(0) as usize);
    match found {
        Some(c) => {
            set_rc(rc, NAVI_OK);
            c.hcp
        }
        None => {
            fail(rc, 0x11, "管理ポイントが見つかりません");
            0
        }
    }
}

#[no_mangle]
pub unsafe extern "system" fn NaviGetControlPointForTimeSpan(h: L, rc: *mut L) -> L {
    trace("NaviGetControlPointForTimeSpan", &format!("[{h}]"));
    if world().kind == 1 {
        set_rc(rc, NAVI_OK);
        104
    } else {
        fail(rc, 0x11, "時間フィールドがありません");
        0
    }
}

#[no_mangle]
pub unsafe extern "system" fn NaviGetControlPointNumber(h: L, rc: *mut L, locate: L, num: *mut L) {
    trace("NaviGetControlPointNumber", &format!("[{h},{locate}]"));
    if !num.is_null() {
        *num = visible(locate).len() as L;
    }
    set_rc(rc, NAVI_OK);
}

#[no_mangle]
pub unsafe extern "system" fn NaviGetControlPoint2(h: L, rc: *mut L, locate: L, idx: L) -> L {
    trace("NaviGetControlPoint2", &format!("[{h},{locate},{idx}]"));
    match visible(locate).get(idx.max(0) as usize) {
        Some(c) if idx >= 0 => {
            set_rc(rc, NAVI_OK);
            c.hcp
        }
        _ => {
            fail(rc, 0x11, "管理ポイントがありません");
            0
        }
    }
}

#[no_mangle]
pub unsafe extern "system" fn NaviGetControlPointType(hcp: L, rc: *mut L, tp: *mut L) {
    trace("NaviGetControlPointType", &format!("[{hcp}]"));
    match find(hcp) {
        Some(c) => {
            if !tp.is_null() {
                *tp = c.ctype;
            }
            set_rc(rc, NAVI_OK);
        }
        None => fail(rc, 0x11, "管理ポイントがありません"),
    }
}

#[no_mangle]
pub unsafe extern "system" fn NaviGetNameCP(hcp: L, rc: *mut L, locate: L, buf: *mut c_char) {
    trace("NaviGetNameCP", &format!("[{hcp},{locate}]"));
    match find(hcp) {
        Some(c) => {
            write_form(buf, c.form, &ansi(c.name), 1024);
            set_rc(rc, NAVI_OK);
        }
        None => fail(rc, 0x11, "管理ポイントがありません"),
    }
}

/// 時間型の初めの期間（種類, from, to）。
fn default_period(hcp: L) -> (L, &'static str, &'static str) {
    match hcp {
        104 | 107 => (1, "20250401", "20250630"),
        106 => (0, "20240100", "20241200"),
        108 => (0, "20250100", "20250300"),
        _ => (0, "20250400", "20250600"),
    }
}

#[no_mangle]
pub unsafe extern "system" fn NaviGetPeriod(
    hcp: L,
    rc: *mut L,
    locate: L,
    cond: *mut L,
    from: *mut c_char,
    to: *mut c_char,
    _reserve: *mut c_char,
) {
    trace("NaviGetPeriod", &format!("[{hcp},{locate}]"));
    match find(hcp) {
        Some(c) if is_time(c) => {
            let (kind, f, t) = match world().periods.iter().find(|p| p.0 == hcp) {
                Some((_, k, f, t)) => (*k, f.clone(), t.clone()),
                None => {
                    let d = default_period(hcp);
                    (d.0, d.1.to_string(), d.2.to_string())
                }
            };
            if !cond.is_null() {
                *cond = kind;
            }
            // from はアドレス・to は入れ物へ直接（両方の形を 1 回の呼び出しで通す）
            write_ptr(from, f.as_bytes());
            write_buf(to, t.as_bytes(), 64);
            set_rc(rc, NAVI_OK);
        }
        Some(_) => fail(rc, 0x13, "時間型ではありません"),
        None => fail(rc, 0x11, "管理ポイントがありません"),
    }
}

#[no_mangle]
pub unsafe extern "system" fn NaviChangePeriod(
    hcp: L,
    rc: *mut L,
    condition: L,
    from: *const c_char,
    to: *const c_char,
    beginning: *const c_char,
) {
    let (f, t, b) = (text(from), text(to), text(beginning));
    trace("NaviChangePeriod", &format!("[{hcp},{condition},{},{},{}]", json(&f), json(&t), json(&b)));
    match find(hcp) {
        Some(c) if is_time(c) => {
            if condition != 0 && condition != 1 {
                fail(rc, 0x18, "期間の種類が不正です");
            } else if f > t {
                fail(rc, 0x18, "期間の始まりが終わりより後です");
            } else {
                let mut w = world();
                w.periods.retain(|p| p.0 != hcp);
                w.periods.push((hcp, condition, f, t));
                set_rc(rc, NAVI_OK);
            }
        }
        Some(_) => fail(rc, 0x13, "時間型ではありません"),
        None => fail(rc, 0x11, "管理ポイントがありません"),
    }
}

// ---- カテゴリ ------------------------------------------------------------------------------------------------------

/// 管理ポイントの値（カテゴリ）。
fn values(hcp: L) -> &'static [&'static str] {
    match hcp {
        102 => &["A", "B", "C"],
        103 => &["東京", "大阪", "名古屋", "福岡"],
        105 => &["本店", "支店A", "支店B", "支店C", "支店D"],
        109 => &["0001", "0002", "0003", "1001", "1002"],
        110 => &["晴", "曇", "雨", "雪"],
        _ => &[],
    }
}

/// いま見える値（全値型は、読み込むまで 0 件。先頭一致で読んだなら、その鍵で始まる値だけ）。
fn shown(hcp: L) -> Vec<&'static str> {
    let all = values(hcp);
    match find(hcp) {
        Some(c) if c.ctype == 2 => match world().loaded.iter().find(|l| l.0 == hcp) {
            Some((_, key)) => all.iter().copied().filter(|v| v.starts_with(key.as_str())).collect(),
            None => Vec::new(),
        },
        _ => all.to_vec(),
    }
}

#[no_mangle]
pub unsafe extern "system" fn NaviReloadCategory(
    hcp: L,
    rc: *mut L,
    master: L,
    key: *const c_char,
    search: L,
    nonmatch: L,
    separator: *const c_char,
) {
    let (k, sep) = (text(key), text(separator));
    trace("NaviReloadCategory", &format!("[{hcp},{master},{},{search},{nonmatch},{}]", json(&k), json(&sep)));
    let Some(c) = find(hcp) else { return fail(rc, 0x11, "管理ポイントがありません") };
    if c.ctype != 2 {
        return set_rc(rc, NAVI_OK);
    }
    let load = |key: &str| {
        let mut w = world();
        w.loaded.retain(|l| l.0 != hcp);
        w.loaded.push((hcp, key.to_string()));
    };
    match hcp {
        111 => fail(rc, 0x15, "読み込めません"),
        109 => match search {
            0 => fail(rc, 0x16, "値が8000件を超えます"),
            1 => {
                load(&k);
                set_rc(rc, NAVI_OK)
            }
            _ => fail(rc, 0x15, "読み込めません"),
        },
        110 => {
            if (search == 1 || search == 2) && nonmatch == 0 {
                load("");
                set_rc(rc, NAVI_OK)
            } else {
                fail(rc, 0x15, "読み込めません")
            }
        }
        _ => {
            load("");
            set_rc(rc, NAVI_OK)
        }
    }
}

#[no_mangle]
pub unsafe extern "system" fn NaviGetCategoryNumber(hcp: L, rc: *mut L, locate: L, num: *mut L) {
    trace("NaviGetCategoryNumber", &format!("[{hcp},{locate}]"));
    if find(hcp).is_none() {
        return fail(rc, 0x11, "管理ポイントがありません");
    }
    if !num.is_null() {
        *num = shown(hcp).len() as L;
    }
    set_rc(rc, NAVI_OK);
}

#[no_mangle]
pub unsafe extern "system" fn NaviGetCategory(
    hcp: L,
    rc: *mut L,
    locate: L,
    order: L,
    master: L,
    separator: *const c_char,
    category: *mut c_char,
) {
    trace("NaviGetCategory", &format!("[{hcp},{locate},{order},{master},{}]", json(&text(separator))));
    let list = shown(hcp);
    match list.get(order.max(0) as usize) {
        Some(v) if order >= 0 => {
            // 偶数番はアドレス・奇数番は入れ物へ直接。区分の 3 番目は名前として通らない並び
            let form = if hcp == 102 && order == 2 {
                Form::Garbage
            } else if order % 2 == 0 {
                Form::Ptr
            } else {
                Form::Buf
            };
            write_form(category, form, &ansi(v), 1024);
            set_rc(rc, NAVI_OK);
        }
        _ => fail(rc, 0x14, "カテゴリがありません"),
    }
}

/// 値の名前（区切りがあれば分ける）がすべて実在するか。
fn all_exist(hcp: L, names: &str, sep: &str) -> bool {
    let list = values(hcp);
    let parts: Vec<&str> = if sep.is_empty() { vec![names] } else { names.split(sep).collect() };
    parts.iter().all(|p| list.contains(p))
}

#[no_mangle]
pub unsafe extern "system" fn NaviChangeCategory(
    hcp: L,
    rc: *mut L,
    category: *const c_char,
    master: L,
    disp: L,
    order: L,
    separator: *const c_char,
) {
    let (cat, sep) = (text(category), text(separator));
    trace("NaviChangeCategory", &format!("[{hcp},{},{master},{disp},{order},{}]", json(&cat), json(&sep)));
    match hcp {
        105 if all_exist(hcp, &cat, &sep) => set_rc(rc, NAVI_OK),
        103 if sep.is_empty() && all_exist(hcp, &cat, "") => set_rc(rc, NAVI_OK),
        103 if !sep.is_empty() => fail(rc, 0x18, "区切りは使えません"),
        105 | 103 => fail(rc, 0x17, "カテゴリがありません"),
        _ => fail(rc, 0x18, "変更できません"),
    }
}

#[no_mangle]
pub unsafe extern "system" fn NaviChangeConditionCP(hcp: L, rc: *mut L, category: *const c_char, master: L, target: L) {
    let cat = text(category);
    trace("NaviChangeConditionCP", &format!("[{hcp},{},{master},{target}]", json(&cat)));
    match hcp {
        103 | 105 | 110 if all_exist(hcp, &cat, "") => set_rc(rc, NAVI_OK),
        103 | 105 | 110 => fail(rc, 0x17, "カテゴリがありません"),
        _ => fail(rc, 0x15, "指定できません"),
    }
}

// ---- データ項目と集計条件 ------------------------------------------------------------------------------------------

const DATA: L = 4;

struct Di {
    hdi: L,
    locate: L,
    name: &'static str,
    form: Form,
}

const DIS: &[Di] = &[
    Di { hdi: 201, locate: DATA, name: "売上", form: Form::Ptr },
    Di { hdi: 202, locate: DATA, name: "数量", form: Form::Buf },
    Di { hdi: 203, locate: DATA, name: "単価", form: Form::Unwritten },
    Di { hdi: 301, locate: COND, name: "受注日", form: Form::Ptr },
    Di { hdi: 302, locate: COND, name: "営業所", form: Form::Buf },
    Di { hdi: 303, locate: COND, name: "区分", form: Form::Garbage },
];

fn dis(locate: L) -> Vec<&'static Di> {
    let removed = world().removed.clone();
    DIS.iter().filter(|d| d.locate == locate && !removed.contains(&d.hdi)).collect()
}

fn di(hdi: L) -> Option<&'static Di> {
    let removed = world().removed.clone();
    DIS.iter().find(|d| d.hdi == hdi && !removed.contains(&d.hdi))
}

#[no_mangle]
pub unsafe extern "system" fn NaviGetDataItemNumber(h: L, rc: *mut L, locate: L, num: *mut L) {
    trace("NaviGetDataItemNumber", &format!("[{h},{locate}]"));
    if world().kind == 5 && locate == COND {
        return fail(rc, 0x12, "項目の数を取れません");
    }
    if !num.is_null() {
        *num = dis(locate).len() as L;
    }
    set_rc(rc, NAVI_OK);
}

#[no_mangle]
pub unsafe extern "system" fn NaviGetDataItem2(h: L, rc: *mut L, locate: L, idx: L) -> L {
    trace("NaviGetDataItem2", &format!("[{h},{locate},{idx}]"));
    if world().kind == 5 && locate == DATA && idx == 1 {
        fail(rc, 0x12, "項目を取れません");
        return 0;
    }
    match dis(locate).get(idx.max(0) as usize) {
        Some(d) if idx >= 0 => {
            set_rc(rc, NAVI_OK);
            d.hdi
        }
        _ => {
            fail(rc, 0x12, "データ項目がありません");
            0
        }
    }
}

#[no_mangle]
pub unsafe extern "system" fn NaviGetNameDI(hdi: L, rc: *mut L, buf: *mut c_char) {
    trace("NaviGetNameDI", &format!("[{hdi}]"));
    match di(hdi) {
        Some(d) => {
            write_form(buf, d.form, &ansi(d.name), 1024);
            set_rc(rc, NAVI_OK);
        }
        None => fail(rc, 0x12, "データ項目がありません"),
    }
}

#[no_mangle]
pub unsafe extern "system" fn NaviGetDataItem(h: L, rc: *mut L, locate: L, label: *const c_char, order: L, reserve: L) -> L {
    let name = text(label);
    trace("NaviGetDataItem", &format!("[{h},{locate},{},{order},{reserve}]", json(&name)));
    // 成功なのにハンドルが 0（見つからなかったのに rc が OK のまま返す DLL がありうる）
    if name == "ゼロ" {
        set_rc(rc, NAVI_OK);
        return 0;
    }
    match dis(locate).into_iter().filter(|d| d.name == name).nth(order.max(0) as usize) {
        Some(d) => {
            set_rc(rc, NAVI_OK);
            d.hdi
        }
        None => {
            fail(rc, 0x12, "データ項目がありません");
            0
        }
    }
}

#[no_mangle]
pub unsafe extern "system" fn NaviRemoveDataItem(h: L, hdi: L, rc: *mut L) {
    trace("NaviRemoveDataItem", &format!("[{h},{hdi}]"));
    match di(hdi) {
        Some(_) if hdi == 202 => fail(rc, 0x68, "項目間演算に使われています"),
        Some(_) => {
            world().removed.push(hdi);
            set_rc(rc, NAVI_OK);
        }
        None => fail(rc, 0x12, "データ項目がありません"),
    }
}

/// 日付が 0 埋めの形か（`YYYY/MM/DD`・`YYYY-MM-DD`・`YYYYMMDD`）。0 埋めでない `2026/7/1` は断る（実機で断られた形）。
fn padded_date(s: &str) -> bool {
    let b = s.as_bytes();
    let digits = |r: std::ops::Range<usize>| b[r].iter().all(|c| c.is_ascii_digit());
    match b.len() {
        8 => digits(0..8),
        10 => matches!(b[4], b'/' | b'-') && b[4] == b[7] && digits(0..4) && digits(5..7) && digits(8..10),
        _ => false,
    }
}

#[no_mangle]
pub unsafe extern "system" fn NaviChangeConditionDI(
    hdi: L,
    rc: *mut L,
    condition: L,
    key: *const c_char,
    search: L,
    nonmatch: L,
    range: L,
    lcheck: L,
    lvalue: *const c_char,
    rcheck: L,
    rvalue: *const c_char,
    reserve: *const c_char,
) {
    let (k, lv, rv, res) = (text(key), text(lvalue), text(rvalue), text(reserve));
    trace(
        "NaviChangeConditionDI",
        &format!(
            "[{hdi},{condition},{},{search},{nonmatch},{range},{lcheck},{},{rcheck},{},{}]",
            json(&k),
            json(&lv),
            json(&rv),
            json(&res)
        ),
    );
    let ok = match hdi {
        301 => condition != 2 || ((lv.is_empty() || padded_date(&lv)) && (rv.is_empty() || padded_date(&rv))),
        302 => condition == 1,
        303 => condition == 2 && range == 2 && lcheck == 0,
        201 | 202 => true,
        203 => false,
        _ => return fail(rc, 0x12, "データ項目がありません"),
    };
    if !ok {
        return fail(rc, 0x18, "条件の値が正しくありません");
    }
    let mut w = world();
    w.conds.retain(|c| c.0 != hdi);
    w.conds.push((hdi, condition, range, lcheck, rcheck, lv, rv));
    set_rc(rc, NAVI_OK);
}

#[no_mangle]
pub unsafe extern "system" fn NaviGetConditionDI(
    hdi: L,
    rc: *mut L,
    cond: *mut L,
    key: *mut c_char,
    search: *mut L,
    nonmatch: *mut L,
    range: *mut L,
    lcheck: *mut L,
    lvalue: *mut c_char,
    rcheck: *mut L,
    rvalue: *mut c_char,
    _reserve: *mut c_char,
) {
    trace("NaviGetConditionDI", &format!("[{hdi}]"));
    if !matches!(hdi, 301..=303) {
        return fail(rc, 0x12, "条件欄の項目ではありません");
    }
    let (c, r, lc, rcn, lv, rv) = match world().conds.iter().find(|c| c.0 == hdi) {
        Some((_, c, r, lc, rc2, lv, rv)) => (*c, *r, *lc, *rc2, lv.clone(), rv.clone()),
        None if hdi == 301 => (2, 2, 0, 0, "2026/7/1".to_string(), "2026/7/31".to_string()),
        None => (1, 0, 0, 0, String::new(), String::new()),
    };
    *cond = c;
    *search = 0;
    *nonmatch = 0;
    *range = r;
    *lcheck = lc;
    *rcheck = rcn;
    write_buf(key, b"", 256);
    // 下限はアドレス・上限は入れ物へ直接（両方の形を 1 回の呼び出しで通す）
    if !lv.is_empty() {
        write_ptr(lvalue, lv.as_bytes());
    }
    write_buf(rvalue, rv.as_bytes(), 64);
    set_rc(rc, NAVI_OK);
}
