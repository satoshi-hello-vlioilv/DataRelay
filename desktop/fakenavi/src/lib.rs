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
    match std::fs::write(&p, body.into_bytes()) {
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
