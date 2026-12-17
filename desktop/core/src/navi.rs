//! Navigator API（SymNaviA.dll）を呼ぶ層（段 N1a）。lib/navigator_api.py の `NavigatorApi` の同じ呼び方・同じエラーの文を、Rust で。
//!
//! 引数の幅は C の `int`（32 ビット）。結果コードは出力のポインタで受ける（`rc`）。文字は ANSI（Windows の ANSI コードページ。
//! 日本語の Windows では cp932）のバイト列。試験では偽の DLL（desktop/fakenavi）を呼び、Python と同じ呼び出しの順序・引数・答えになることを確かめる。
//!
//! まだ移していない物（管理ポイント・期間・データ項目・列分割・行の条件）は、次の段（N1b・N1c）で足す。
//!
//! 実機の確認: この層は、実機の Navigator で動かしていない。「並べて比べる」で、Python の答えと比べてから既定にする。

use libloading::Library;
use std::ffi::{c_char, CStr, CString};
use std::path::{Path, PathBuf};
use std::time::Instant;

type L = i32;

pub const NAVI_OK: L = 0;
pub const NAVI_EOD: L = 2;
pub const NAVI_DOWNLOADNOW: L = 0;
pub const NAVI_DOWNLOADLATER: L = 1;
pub const NAVI_CSV: L = 1;
pub const NAVI_TXT: L = 2;
pub const NAVI_XLSX: L = 5;
pub const NAVI_XLS: L = 9;
pub const NAVI_NOCHANGE: L = 16;
pub const NAVI_REPEAT: L = 4;
pub const NAVI_DBMS_ANYDB: L = 8;
pub const NAVI_SIDE: L = 1;
pub const NAVI_HEAD: L = 2;
pub const NAVI_COND: L = 3;
pub const NAVI_IN_DISP: L = 0;
pub const NAVI_LABEL: L = 0;
pub const NAVI_ERROR: L = 1;
pub const NAVI_DATA: L = 4;
pub const NAVI_RANGE: L = 2;
pub const NAVI_MATCH: L = 1;
pub const NAVI_EXCEPTNULL: L = 8;
pub const NAVI_UNDER: L = 1;
pub const NAVI_BETWEEN: L = 2;
pub const NAVI_OVER: L = 4;
pub const NAVI_INCLUDE: L = 0;
pub const NAVI_MONTH: L = 0;
pub const NAVI_YMD: L = 1;
pub const NAVI_IN_NONDISP: L = 1;
pub const NAVI_IN_TARGET: L = 3;
pub const NAVI_COMPLETE: L = 0;
pub const NAVI_FROMSTART: L = 1;
pub const NAVI_PARTIAL: L = 2;
pub const NAVI_NONMATCH: L = 2;
pub const NAVI_CONTROLPOINT_TIME: L = 5;
pub const NAVI_CONTROLPOINT_TEMPLATE: L = 6;

/// SymNaviApi.bas（Navigator Visual Basic Interface API 9.6.0）の定数定義そのまま（navigator_api.ERROR_NAMES）。
pub fn error_name(code: i64) -> &'static str {
    match code {
        0x3 => "NAVI_ERROR_SYMFOWARE",
        0x4 => "NAVI_ERROR_ORACLE",
        0x5 => "NAVI_ERROR_SERVERENV",
        0x6 => "NAVI_ERROR_LOGON",
        0x7 => "NAVI_ERROR_CONNECT",
        0x8 => "NAVI_ERROR_SERVER",
        0x9 => "NAVI_ERROR_SESSION",
        0xA => "NAVI_ERROR_OPEN",
        0xB => "NAVI_ERROR_CATALOG",
        0xC => "NAVI_ERROR_EXECMD",
        0xD => "NAVI_ERROR_EXECUTE",
        0xE => "NAVI_ERROR_DOWNLOAD",
        0xF => "NAVI_ERROR_READ",
        0x10 => "NAVI_ERROR_SAVEDATA",
        0x11 => "NAVI_ERROR_CONTROLPOINT",
        0x12 => "NAVI_ERROR_DATAITEM",
        0x13 => "NAVI_ERROR_TYPE",
        0x14 => "NAVI_ERROR_CATEGORY",
        0x15 => "NAVI_ERROR_ZERO",
        0x16 => "NAVI_ERROR_OVER8000",
        0x17 => "NAVI_ERROR_NONMATCH",
        0x18 => "NAVI_ERROR_VALUE",
        0x19 => "NAVI_ERROR_RECONNECT",
        0x1A => "NAVI_ERROR_ITEM",
        0x1B => "NAVI_ERROR_EXECUTING",
        0x1C => "NAVI_ERROR_SQLSERVER",
        0x1D => "NAVI_ERROR_INGRES",
        0x1E => "NAVI_ERROR_DBKIND",
        0x1F => "NAVI_ERROR_SAVE",
        0x20 => "NAVI_ERROR_FILENOTFOUND",
        0x21 => "NAVI_ERROR_BADPATH",
        0x22 => "NAVI_ERROR_ACCESSDENIED",
        0x23 => "NAVI_ERROR_DISKFULL",
        0x24 => "NAVI_ERROR_SHARINGVIOLATION",
        0x46 => "NAVI_ERROR_CANNOTUSE",
        0x67 => "NAVI_ERROR_CANNOT_SAVE",
        0x68 => "NAVI_ERROR_USEDDATAITEM",
        0x96 => "NAVI_ERROR_NOSUPPORT",
        _ => "NAVI_ERROR_UNKNOWN",
    }
}

/// Python の `f'{n:X}'`（負なら `-` を付けて、絶対値を 16 進で）。
fn hex(n: i64) -> String {
    if n < 0 {
        format!("-{:X}", n.unsigned_abs())
    } else {
        format!("{n:X}")
    }
}

/// Navigator API の失敗（navigator_api.NavigatorApiError）。
#[derive(Debug, Clone, PartialEq)]
pub struct NaviError {
    pub operation: String,
    pub rc: i64,
    pub name: &'static str,
    pub detail: String,
}

impl std::fmt::Display for NaviError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // f'{operation}失敗 rc=0x{int(rc):X} name={self.name} {detail}'.strip()
        let s = format!("{}失敗 rc=0x{} name={} {}", self.operation, hex(self.rc), self.name, self.detail);
        f.write_str(crate::pyish::strip(&s))
    }
}

impl std::error::Error for NaviError {}

fn failure(operation: &str, rc: i64, detail: impl Into<String>) -> NaviError {
    NaviError { operation: operation.into(), rc, name: error_name(rc), detail: detail.into() }
}

/// 失敗の理由（呼び出しの失敗以外）。
#[derive(Debug)]
pub enum Fail {
    /// DLL の関数の失敗（NavigatorApiError）
    Api(NaviError),
    /// それ以外（DLL を読み込めない・関数が無い・ファイルが無い・文字を ANSI に直せない など）
    Other(String),
}

impl std::fmt::Display for Fail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Fail::Api(e) => e.fmt(f),
            Fail::Other(s) => f.write_str(s),
        }
    }
}

impl From<NaviError> for Fail {
    fn from(e: NaviError) -> Self {
        Fail::Api(e)
    }
}

pub type R<T> = Result<T, Fail>;

fn other<T>(s: impl Into<String>) -> R<T> {
    Err(Fail::Other(s.into()))
}

/// 文字を ANSI のバイト列へ（`_ansi`。直せない字があれば失敗）。
pub type Encode = fn(&str) -> Result<Vec<u8>, String>;
/// ANSI のバイト列から字へ（`errors='replace'`）。
pub type Decode = fn(&[u8]) -> String;
/// ANSI のバイト列から字へ（`errors='strict'`。読めない並びがあれば None）。
pub type DecodeStrict = fn(&[u8]) -> Option<String>;

/// 文字コードの 3 つの読み書き（試験は cp932 に差し替えて、日本語の Windows と同じ形で確かめる）。
#[derive(Clone, Copy)]
pub struct Codec {
    pub encode: Encode,
    pub decode: Decode,
    pub strict: DecodeStrict,
}

impl Codec {
    /// OS の ANSI コードページ（Windows は Python の mbcs・それ以外は cp932）。
    pub const ANSI: Codec = Codec { encode: ansi_encode, decode: ansi_decode, strict: ansi_decode_strict };
    pub const CP932: Codec = Codec { encode: cp932_encode, decode: cp932_decode, strict: cp932_decode_strict };
}

/// 既定の文字コード。Windows は OS の ANSI コードページ（Python の mbcs）、それ以外は cp932（日本語の Windows と同じ形で確かめる）。
pub fn ansi_encode(s: &str) -> Result<Vec<u8>, String> {
    #[cfg(windows)]
    {
        windows_ansi::encode(s)
    }
    #[cfg(not(windows))]
    {
        cp932_encode(s)
    }
}

/// cp932 へ（`errors='strict'`）。Python の cp932 と同じバイト列にする。encoding_rs（WHATWG の Shift_JIS）が Python と食い違う文字
/// （PUA・IBM 拡張・全角のチルダ・¥ など。表は cp932_diff.rs）は、表のとおりに書く（コード 0 は Python が書けない文字）。
pub fn cp932_encode(s: &str) -> Result<Vec<u8>, String> {
    let fail = || format!("'cp932' codec can't encode characters in {s:?}");
    let mut out: Vec<u8> = Vec::with_capacity(s.len());
    let mut run = String::new();
    let flush = |run: &mut String, out: &mut Vec<u8>| -> Result<(), String> {
        if !run.is_empty() {
            let (bytes, _, had_errors) = encoding_rs::SHIFT_JIS.encode(run);
            if had_errors {
                return Err(format!("'cp932' codec can't encode characters in {s:?}"));
            }
            out.extend_from_slice(&bytes);
            run.clear();
        }
        Ok(())
    };
    for c in s.chars() {
        match crate::cp932_diff::DIFF.binary_search_by_key(&(c as u32), |e| e.0) {
            Ok(i) => {
                flush(&mut run, &mut out)?;
                let code = crate::cp932_diff::DIFF[i].1;
                match code {
                    0 => return Err(fail()),
                    1..=0xff => out.push(code as u8),
                    _ => out.extend_from_slice(&code.to_be_bytes()),
                }
            }
            Err(_) => run.push(c),
        }
    }
    flush(&mut run, &mut out)?;
    Ok(out)
}

/// cp932 で字へ（`errors='strict'`）。Python の cp932 は、単独の 0x80・0xA0・0xFD〜0xFF も読む（U+0080・U+F8F0・U+F8F1〜U+F8F3）。
/// encoding_rs（WHATWG の Shift_JIS）はそこを失敗にするので、1 文字ずつ区切って、その 5 つだけ Python と同じに読む（Python 3.12 で確かめた対応）。
pub fn cp932_decode_strict(bytes: &[u8]) -> Option<String> {
    let mut out = String::new();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        let (chunk, special) = match b {
            0x80 => (&bytes[i..i + 1], Some('\u{80}')),
            0xA0 => (&bytes[i..i + 1], Some('\u{F8F0}')),
            0xFD => (&bytes[i..i + 1], Some('\u{F8F1}')),
            0xFE => (&bytes[i..i + 1], Some('\u{F8F2}')),
            0xFF => (&bytes[i..i + 1], Some('\u{F8F3}')),
            0x81..=0x9F | 0xE0..=0xFC => (bytes.get(i..i + 2)?, None),
            _ => (&bytes[i..i + 1], None),
        };
        match special {
            Some(c) => out.push(c),
            None => out.push_str(&encoding_rs::SHIFT_JIS.decode_without_bom_handling_and_without_replacement(chunk)?),
        }
        i += chunk.len();
    }
    Some(out)
}

/// cp932 で字へ（`errors='replace'`）。
pub fn cp932_decode(bytes: &[u8]) -> String {
    encoding_rs::SHIFT_JIS.decode_without_bom_handling(bytes).0.into_owned()
}

/// OS の ANSI で字へ（`errors='strict'`）。
pub fn ansi_decode_strict(bytes: &[u8]) -> Option<String> {
    #[cfg(windows)]
    {
        windows_ansi::decode_strict(bytes)
    }
    #[cfg(not(windows))]
    {
        cp932_decode_strict(bytes)
    }
}

/// ANSI のバイト列を字へ（`errors='replace'`）。
pub fn ansi_decode(bytes: &[u8]) -> String {
    #[cfg(windows)]
    {
        windows_ansi::decode(bytes)
    }
    #[cfg(not(windows))]
    {
        encoding_rs::SHIFT_JIS.decode_without_bom_handling(bytes).0.into_owned()
    }
}

#[cfg(windows)]
mod windows_ansi {
    //! Python の mbcs と同じ（OS の ANSI コードページ）。字を直せないとき（既定の字に置き換わったとき）は失敗にする（errors='strict'）。
    use windows_sys::Win32::Globalization::{MultiByteToWideChar, WideCharToMultiByte, CP_ACP, MB_ERR_INVALID_CHARS, WC_NO_BEST_FIT_CHARS};

    pub fn encode(s: &str) -> Result<Vec<u8>, String> {
        let wide: Vec<u16> = s.encode_utf16().collect();
        if wide.is_empty() {
            return Ok(Vec::new());
        }
        unsafe {
            let mut used_default: i32 = 0;
            let n = WideCharToMultiByte(
                CP_ACP,
                WC_NO_BEST_FIT_CHARS,
                wide.as_ptr(),
                wide.len() as i32,
                std::ptr::null_mut(),
                0,
                std::ptr::null(),
                &mut used_default,
            );
            if n <= 0 || used_default != 0 {
                return Err(format!("'mbcs' codec can't encode characters in {s:?}"));
            }
            let mut out = vec![0u8; n as usize];
            used_default = 0;
            let m = WideCharToMultiByte(
                CP_ACP,
                WC_NO_BEST_FIT_CHARS,
                wide.as_ptr(),
                wide.len() as i32,
                out.as_mut_ptr(),
                n,
                std::ptr::null(),
                &mut used_default,
            );
            if m <= 0 || used_default != 0 {
                return Err(format!("'mbcs' codec can't encode characters in {s:?}"));
            }
            out.truncate(m as usize);
            Ok(out)
        }
    }

    /// MB_ERR_INVALID_CHARS（Python の mbcs の strict と同じ）。
    pub fn decode_strict(bytes: &[u8]) -> Option<String> {
        if bytes.is_empty() {
            return Some(String::new());
        }
        unsafe {
            let n = MultiByteToWideChar(CP_ACP, MB_ERR_INVALID_CHARS, bytes.as_ptr(), bytes.len() as i32, std::ptr::null_mut(), 0);
            if n <= 0 {
                return None;
            }
            let mut wide = vec![0u16; n as usize];
            let m = MultiByteToWideChar(CP_ACP, MB_ERR_INVALID_CHARS, bytes.as_ptr(), bytes.len() as i32, wide.as_mut_ptr(), n);
            if m <= 0 {
                return None;
            }
            String::from_utf16(&wide[..m as usize]).ok()
        }
    }

    pub fn decode(bytes: &[u8]) -> String {
        if bytes.is_empty() {
            return String::new();
        }
        unsafe {
            let n = MultiByteToWideChar(CP_ACP, 0, bytes.as_ptr(), bytes.len() as i32, std::ptr::null_mut(), 0);
            if n <= 0 {
                return String::from_utf8_lossy(bytes).into_owned();
            }
            let mut wide = vec![0u16; n as usize];
            let m = MultiByteToWideChar(CP_ACP, 0, bytes.as_ptr(), bytes.len() as i32, wide.as_mut_ptr(), n);
            String::from_utf16_lossy(&wide[..m.max(0) as usize])
        }
    }
}

type FnSession = unsafe extern "system" fn(*mut L, *const c_char, *const c_char, *const c_char);
type FnConnect = unsafe extern "system" fn(*mut L, *const c_char, *const c_char);
type FnConnectRda = unsafe extern "system" fn(*mut L, *const c_char, *const c_char, *const c_char);
type FnConnectBase = unsafe extern "system" fn(*mut L, L, *const c_char, *const c_char, *const c_char);
type FnConnectResource = unsafe extern "system" fn(*mut L, *const c_char, L, *const c_char, *const c_char, *const c_char);
type FnConnectNoAuth = unsafe extern "system" fn(*mut L);
type FnVoid = unsafe extern "system" fn();
type FnInt = unsafe extern "system" fn() -> L;
type FnOpenCatalog = unsafe extern "system" fn(*mut L, *const c_char) -> L;
type FnClose = unsafe extern "system" fn(L);
type FnExecute = unsafe extern "system" fn(L, *mut L, *mut L, L, L);
type FnDownload = unsafe extern "system" fn(L, *mut L, L, *mut L);
type FnRc = unsafe extern "system" fn(L, *mut L);
type FnCount = unsafe extern "system" fn(L, *mut L, *mut L);
type FnSave = unsafe extern "system" fn(L, *mut L, *const c_char, L, L);
type FnErrorCode = unsafe extern "system" fn(*mut L);
type FnErrorMessage = unsafe extern "system" fn(*mut L, *mut *const c_char);

/// いつも結ぶ関数（lib/navigator_api.py の `_bind` の `d.NaviX.argtypes=` のうち、`hasattr` で囲まれていない物。試験が Python の `bound` と突き合わせる）。
const ALWAYS_BOUND: [&str; 15] = [
    "NaviOpenSession",
    "NaviCloseSession",
    "NaviIsSessionOpened",
    "NaviOpenCatalog",
    "NaviCloseCatalog",
    "NaviExecuteCatalog",
    "NaviSaveData",
    "NaviGetFieldNumber",
    "NaviGetRecordNumber",
    "NaviGetErrorCode",
    "NaviGetErrorMessage",
    "NaviConnectOracle",
    "NaviConnectSQLServer",
    "NaviConnectRDA",
    "NaviConnectBaseDBMS",
];

/// DLL が公開しているときだけ結ぶ関数（`_bind` の `if hasattr(d, …)` の中）。
const BOUND_IF_EXPORTED: [&str; 24] = [
    "NaviChangeConditionDI",
    "NaviChangeConditionCP",
    "NaviDownLoadData",
    "NaviTerminateDL",
    "NaviConnectResource",
    "NaviConnectResourceNoAuth",
    "NaviGetControlPoint",
    "NaviGetControlPointForTimeSpan",
    "NaviChangePeriod",
    "NaviChangePeriodKind",
    "NaviGetControlPointNumber",
    "NaviGetControlPoint2",
    "NaviGetControlPointType",
    "NaviGetNameCP",
    "NaviGetCategoryNumber",
    "NaviGetCategory",
    "NaviReloadCategory",
    "NaviChangeCategory",
    "NaviGetPeriod",
    "NaviGetDataItemNumber",
    "NaviGetDataItem2",
    "NaviGetNameDI",
    "NaviGetDataItem",
    "NaviRemoveDataItem",
];

/// 読み込みの失敗の文。libloading の Display は Windows で「LoadLibraryExW failed」とだけ言い、
/// 肝心の OS の答え（126 モジュールが見つからない／193 不正な形式／5 アクセス拒否 など）を source に隠す。
/// source があればそれも並べて、実機の記録だけで失敗の種類が分かるようにする。
pub(crate) fn load_error_text(e: &libloading::Error) -> String {
    use std::error::Error as _;
    match e.source() {
        Some(src) => format!("{e} ({src})"),
        None => e.to_string(),
    }
}

/// DLL を開く。Windows では、Python の `ctypes.WinDLL(絶対パス)` と同じ探し方（DLL のあるフォルダーと既定の場所から依存 DLL を探す）を先に試し、
/// だめなら以前の標準の探し方（フラグ 0）で試す。以前の標準の探し方は、DLL のあるフォルダーを依存 DLL の探索に含めない。
/// Python 版（2.172.0 まで）は読めて Rust 版（2.176.0 から）が読めなかった実機の差の、コード上の違いがここだった。
/// 先の試しが失敗しても以前の動きは残るので、読めていた環境は読めたままになる。両方だめなら、両方の OS の答えを並べる。
fn open_library(path: &Path) -> Result<Library, String> {
    #[cfg(windows)]
    {
        use libloading::os::windows::{Library as Win, LOAD_LIBRARY_SEARCH_DEFAULT_DIRS, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR};
        // 絶対パスのときだけ（相対パスに DLL_LOAD_DIR を付けると、読み込み自体が失敗する）
        if path.is_absolute() {
            match unsafe { Win::load_with_flags(path, LOAD_LIBRARY_SEARCH_DEFAULT_DIRS | LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR) } {
                Ok(l) => return Ok(l.into()),
                Err(first) => {
                    return unsafe { Library::new(path) }.map_err(|second| {
                        format!("{} / DLL のあるフォルダーを含む探し方でも失敗: {}", load_error_text(&second), load_error_text(&first))
                    });
                }
            }
        }
    }
    unsafe { Library::new(path) }.map_err(|e| load_error_text(&e))
}

/// 読み込みに失敗したときの、探し方に効く周りの状態（記録用）。
/// 標準の探し方（フラグ 0）では、依存 DLL は DLL のあるフォルダーではなく、
/// 実行ファイルのフォルダー・システム・作業フォルダー・PATH から探される。どれが効いたかを後から読めるようにする。
pub fn load_context() -> String {
    let cwd = std::env::current_dir().map(|p| p.display().to_string()).unwrap_or_else(|e| format!("取れません: {e}"));
    let path_head: Vec<String> =
        std::env::var_os("PATH").map(|v| std::env::split_paths(&v).take(3).map(|p| p.display().to_string()).collect()).unwrap_or_default();
    format!(
        "pid={} 読み込み=DLLのあるフォルダーを含む探し方→標準の探し方（フラグ0）の順 作業フォルダー={cwd} PATH先頭={}",
        std::process::id(),
        path_head.join(";")
    )
}

/// 読み込んだ DLL と、その上の操作。
pub struct Navi {
    lib: Library,
    pub dll_path: PathBuf,
    codec: Codec,
    log: std::cell::RefCell<Vec<String>>,
    /// 直近の list_data_items の記録（Python の di_diag）
    di_diag: std::cell::RefCell<String>,
    pub opened: bool,
    pub catalog: L,
}

/// DLL の関数を名前で引いて呼ぶ（無ければ Other）。
macro_rules! call {
    ($self:expr, $name:literal, $ty:ty, |$f:ident| $body:expr) => {{
        let sym = unsafe { $self.lib.get::<$ty>(concat!($name, "\0").as_bytes()) }
            .map_err(|e| Fail::Other(format!("{}を呼べません: {e}", $name)))?;
        let $f = *sym;
        unsafe { $body }
    }};
}

impl Navi {
    /// DLL を読み込む（`ctypes.WinDLL(path)`）。道の選び方（候補・bit 数・共有上の拒否）は、呼ぶ側（診断の層）が決める。
    pub fn load(path: &Path) -> R<Navi> {
        let lib = open_library(path).map_err(|e| Fail::Other(format!("{}: {e}", path.display())))?;
        Ok(Navi {
            lib,
            dll_path: path.to_path_buf(),
            codec: Codec::ANSI,
            log: Default::default(),
            di_diag: Default::default(),
            opened: false,
            catalog: 0,
        })
    }

    /// 文字コードを差し替える（試験は cp932 にして、日本語の Windows と同じ形で確かめる）。
    pub fn with_encoding(mut self, codec: Codec) -> Navi {
        self.codec = codec;
        self
    }

    /// 直近のデータ項目の列挙の記録。
    pub fn di_diag(&self) -> String {
        self.di_diag.borrow().clone()
    }

    /// 溜めた記録の行（Python の logger.info に当たる。取り出すと空になる）。
    pub fn take_log(&self) -> Vec<String> {
        std::mem::take(&mut self.log.borrow_mut())
    }

    pub(crate) fn ansi(&self, s: &str) -> R<CString> {
        let bytes = (self.codec.encode)(s).map_err(Fail::Other)?;
        CString::new(bytes).map_err(|_| Fail::Other(format!("文字列に NUL が含まれています: {s:?}")))
    }

    /// 公開している関数か（`hasattr(dll, name)`）。
    pub fn has(&self, name: &str) -> bool {
        unsafe { self.lib.get::<unsafe extern "system" fn()>(format!("{name}\0").as_bytes()) }.is_ok()
    }

    /// アプリが実際に使う関数として結んだ名前の並び（NavigatorApi._bind の `bound`。名前順）。いつも結ぶ物と、DLL が公開しているときだけ結ぶ物。
    pub fn bound_names(&self) -> Vec<String> {
        let mut out: Vec<String> = ALWAYS_BOUND.iter().map(|n| n.to_string()).collect();
        out.extend(BOUND_IF_EXPORTED.iter().filter(|n| self.has(n)).map(|n| n.to_string()));
        out.sort();
        out.dedup();
        out
    }

    pub fn error_code(&self) -> i64 {
        let mut code: L = 0;
        match unsafe { self.lib.get::<FnErrorCode>(b"NaviGetErrorCode\0") } {
            Ok(f) => {
                unsafe { f(&mut code) };
                i64::from(code)
            }
            Err(_) => 0,
        }
    }

    /// Navigator Server のメッセージ（詳細コードより先に取る）。→ (rc, メッセージ)
    pub fn error_message(&self) -> (i64, String) {
        let mut rc: L = 0;
        let mut ptr: *const c_char = std::ptr::null();
        match unsafe { self.lib.get::<FnErrorMessage>(b"NaviGetErrorMessage\0") } {
            Ok(f) => {
                unsafe { f(&mut rc, &mut ptr) };
                let raw = if ptr.is_null() { &[][..] } else { unsafe { CStr::from_ptr(ptr) }.to_bytes() };
                let message = if raw.is_empty() { String::new() } else { crate::pyish::strip(&(self.codec.decode)(raw)).to_string() };
                (i64::from(rc), message)
            }
            Err(e) => (-1, format!("NaviGetErrorMessage取得失敗: {e}")),
        }
    }

    /// 結果コード rc が成功でなければ、Navigator の側のエラーを集めて失敗にする（`_check`）。
    pub fn check(&self, op: &str, rc: L, detail: &str) -> Result<(), NaviError> {
        if rc == NAVI_OK {
            return Ok(());
        }
        let (message_rc, message) = self.error_message();
        let detail_code = self.error_code();
        let mapped = error_name(detail_code);
        let server = if message.is_empty() {
            format!(" server_message_rc=0x{} server_message=(なし)", hex(message_rc))
        } else {
            format!(" server_message_rc=0x{} server_message={message}", hex(message_rc))
        };
        let text = format!("api_rc=0x{} detail_code=0x{} detail_name={mapped}{server} {detail}", hex(i64::from(rc)), hex(detail_code));
        Err(failure(op, if detail_code != 0 { detail_code } else { i64::from(rc) }, text))
    }

    pub fn open_session(&mut self, user: &str, password: &str, server: &str) -> R<f64> {
        let (u, p, s) = (self.ansi(user)?, self.ansi(password)?, self.ansi(server)?);
        let t = Instant::now();
        let mut rc: L = 0;
        call!(self, "NaviOpenSession", FnSession, |f| f(&mut rc, u.as_ptr(), p.as_ptr(), s.as_ptr()));
        self.check("NaviOpenSession", rc, "")?;
        let state = call!(self, "NaviIsSessionOpened", FnInt, |f| f());
        if state != 1 {
            return Err(failure("NaviIsSessionOpened", i64::from(state), "NaviOpenSession後もセッション未接続").into());
        }
        self.opened = true;
        Ok(t.elapsed().as_secs_f64())
    }

    /// 追加のデータソースへつなぐ（connect_data_source）。種類は oracle・sqlserver・rda・postgres 系・resource・noauth。つなぐ前にセッションが要る。
    /// 秒を返す。種類が分からない・公開していない関数は失敗（Python と同じ文）。
    pub fn connect_data_source(&self, profile: &serde_json::Value) -> R<f64> {
        let text = |k: &str| match profile.get(k) {
            Some(v) if crate::pyish::truthy(v) => crate::pyish::py_str(v),
            _ => String::new(),
        };
        let kind = text("kind").trim().to_lowercase();
        let (user, password, server, option, resource) = (text("user"), text("password"), text("server"), text("option"), text("resource"));
        let t = Instant::now();
        let mut rc: L = 0;
        match kind.as_str() {
            "oracle" => {
                let (u, p) = (self.ansi(&user)?, self.ansi(&password)?);
                call!(self, "NaviConnectOracle", FnConnect, |f| f(&mut rc, u.as_ptr(), p.as_ptr()));
            }
            "sqlserver" | "sql_server" => {
                let (u, p) = (self.ansi(&user)?, self.ansi(&password)?);
                call!(self, "NaviConnectSQLServer", FnConnect, |f| f(&mut rc, u.as_ptr(), p.as_ptr()));
            }
            "rda" => {
                let (u, p, s) = (self.ansi(&user)?, self.ansi(&password)?, self.ansi(&server)?);
                call!(self, "NaviConnectRDA", FnConnectRda, |f| f(&mut rc, u.as_ptr(), p.as_ptr(), s.as_ptr()));
            }
            "postgres" | "postgresql" | "anydb" | "basedbms" => {
                let (u, p, o) = (self.ansi(&user)?, self.ansi(&password)?, self.ansi(&option)?);
                call!(self, "NaviConnectBaseDBMS", FnConnectBase, |f| f(&mut rc, NAVI_DBMS_ANYDB, u.as_ptr(), p.as_ptr(), o.as_ptr()));
            }
            "resource" => {
                if !self.has("NaviConnectResource") {
                    return other("このDLLはNaviConnectResourceを公開していません");
                }
                let raw = text("resource_kind");
                let resource_kind: L = if raw.is_empty() {
                    0
                } else {
                    raw.trim().parse().map_err(|_| {
                        Fail::Other(format!(
                            "invalid literal for int() with base 10: {}",
                            crate::pyish::py_repr(&serde_json::Value::String(raw.clone()))
                        ))
                    })?
                };
                let (r, u, p, o) = (self.ansi(&resource)?, self.ansi(&user)?, self.ansi(&password)?, self.ansi(&option)?);
                call!(self, "NaviConnectResource", FnConnectResource, |f| f(
                    &mut rc,
                    r.as_ptr(),
                    resource_kind,
                    u.as_ptr(),
                    p.as_ptr(),
                    o.as_ptr()
                ));
            }
            "noauth" | "resource_noauth" => {
                if !self.has("NaviConnectResourceNoAuth") {
                    return other("このDLLはNaviConnectResourceNoAuthを公開していません");
                }
                call!(self, "NaviConnectResourceNoAuth", FnConnectNoAuth, |f| f(&mut rc));
            }
            _ => return other(format!("未対応のAPIデータソース種別: {kind}")),
        }
        self.check(&format!("NaviConnect{kind}"), rc, &format!("kind={kind} server={server} resource={resource}"))?;
        Ok(t.elapsed().as_secs_f64())
    }

    pub fn close_session(&mut self) {
        let _ = call_quiet(&self.lib, b"NaviCloseSession\0");
        self.opened = false;
    }

    /// RNE を開く。道は絶対にして（相対なら作業フォルダーから）、実在を確かめる。
    pub fn open_catalog(&mut self, path: &Path) -> R<(L, f64)> {
        let catalog = resolve(path);
        if !catalog.is_file() {
            return other(format!("RNEカタログがありません: {}", catalog.display()));
        }
        let encoded = self.ansi(&catalog.to_string_lossy())?;
        let t = Instant::now();
        let mut rc: L = 0;
        let h = call!(self, "NaviOpenCatalog", FnOpenCatalog, |f| f(&mut rc, encoded.as_ptr()));
        self.check("NaviOpenCatalog", rc, &catalog.to_string_lossy())?;
        self.catalog = h;
        Ok((h, t.elapsed().as_secs_f64()))
    }

    pub fn close_catalog(&mut self) {
        if self.catalog != 0 {
            let h = self.catalog;
            let _ = call_close(&self.lib, h);
            self.catalog = 0;
        }
    }

    /// 実行する（全件を受け取る）。→ (行数, 秒)
    pub fn execute(&self, h: L) -> R<(L, f64)> {
        let (mut rc, mut number): (L, L) = (0, 0);
        let t = Instant::now();
        call!(self, "NaviExecuteCatalog", FnExecute, |f| f(h, &mut rc, &mut number, NAVI_DOWNLOADNOW, 0));
        self.check("NaviExecuteCatalog", rc, "")?;
        Ok((number, t.elapsed().as_secs_f64()))
    }

    /// 1 行だけ受け取って見出しを得る方式が使える DLL か。
    pub fn supports_header_probe(&self) -> bool {
        self.has("NaviDownLoadData") && self.has("NaviTerminateDL")
    }

    /// 列名だけを取りに行く（全件は転送しない）。→ (秒, ダウンロードした行数, 問い合わせ結果の総行数)
    pub fn execute_header_only(&self, h: L, path: &Path, sample_rows: L) -> R<(f64, L, L)> {
        if !self.supports_header_probe() {
            return other("このDLLは NaviDownLoadData / NaviTerminateDL を公開していません");
        }
        let (mut rc, mut number): (L, L) = (0, 0);
        let t = Instant::now();
        call!(self, "NaviExecuteCatalog", FnExecute, |f| f(h, &mut rc, &mut number, NAVI_DOWNLOADLATER, 0));
        self.check("NaviExecuteCatalog(DOWNLOADLATER)", rc, "")?;
        let execute_elapsed = t.elapsed().as_secs_f64();
        let (mut rc2, mut got): (L, L) = (0, 0);
        call!(self, "NaviDownLoadData", FnDownload, |f| f(h, &mut rc2, sample_rows, &mut got));
        // 全件ダウンロード済みなら NAVI_EOD が返る。少数行の想定なので、そのどちらも正常扱いにする
        if rc2 != NAVI_OK && rc2 != NAVI_EOD {
            self.check("NaviDownLoadData", rc2, "")?;
        }
        let mut rc3: L = 0;
        let _ = self.lib_call_rc(b"NaviTerminateDL\0", h, &mut rc3);
        let save = self.save_csv(h, path, false)?;
        Ok((execute_elapsed + save, got, number))
    }

    /// 転送せずに問い合わせだけを実行する。→ (行数, 秒)。呼んだあとは terminate_download で降りる
    pub fn execute_deferred(&self, h: L) -> R<(L, f64)> {
        if !self.supports_header_probe() {
            return other("このDLLは NaviDownLoadData / NaviTerminateDL を公開していません");
        }
        let (mut rc, mut number): (L, L) = (0, 0);
        let t = Instant::now();
        call!(self, "NaviExecuteCatalog", FnExecute, |f| f(h, &mut rc, &mut number, NAVI_DOWNLOADLATER, 0));
        self.check("NaviExecuteCatalog(DOWNLOADLATER)", rc, "")?;
        Ok((number, t.elapsed().as_secs_f64()))
    }

    /// 受信を始めずに降りる。
    pub fn terminate_download(&self, h: L) -> bool {
        let mut rc: L = 0;
        self.lib_call_rc(b"NaviTerminateDL\0", h, &mut rc)
    }

    fn lib_call_rc(&self, name: &[u8], h: L, rc: &mut L) -> bool {
        match unsafe { self.lib.get::<FnRc>(name) } {
            Ok(f) => {
                unsafe { f(h, rc) };
                true
            }
            Err(_) => false,
        }
    }

    /// (行数, 列数)
    pub fn dimensions(&self, h: L) -> R<(L, L)> {
        let (mut rc, mut rows, mut cols): (L, L, L) = (0, 0, 0);
        call!(self, "NaviGetRecordNumber", FnCount, |f| f(h, &mut rc, &mut rows));
        self.check("NaviGetRecordNumber", rc, "")?;
        call!(self, "NaviGetFieldNumber", FnCount, |f| f(h, &mut rc, &mut cols));
        self.check("NaviGetFieldNumber", rc, "")?;
        Ok((rows, cols))
    }

    pub fn save_data(&self, h: L, path: &Path, ftype: L, repeat: L) -> R<f64> {
        let p = self.ansi(&path.to_string_lossy())?;
        let (mut rc, t) = (0, Instant::now());
        call!(self, "NaviSaveData", FnSave, |f| f(h, &mut rc, p.as_ptr(), ftype, repeat));
        self.check("NaviSaveData", rc, &path.to_string_lossy())?;
        Ok(t.elapsed().as_secs_f64())
    }

    /// CSV に保存する。repeat_labels … 表側・表頭の同じ値を省かず、毎行・毎列に書く（NAVI_REPEAT）。それ以外は RNE に保存した設定のまま。
    pub fn save_csv(&self, h: L, path: &Path, repeat_labels: bool) -> R<f64> {
        self.save_data(h, path, NAVI_CSV, if repeat_labels { NAVI_REPEAT } else { NAVI_NOCHANGE })
    }

    pub fn save_txt(&self, h: L, path: &Path) -> R<f64> {
        self.save_data(h, path, NAVI_TXT, NAVI_NOCHANGE)
    }

    pub fn save_xlsx(&self, h: L, path: &Path) -> R<f64> {
        self.save_data(h, path, NAVI_XLSX, NAVI_NOCHANGE)
    }

    pub fn save_xls(&self, h: L, path: &Path) -> R<f64> {
        self.save_data(h, path, NAVI_XLS, NAVI_NOCHANGE)
    }
}

fn call_quiet(lib: &Library, name: &[u8]) -> bool {
    match unsafe { lib.get::<FnVoid>(name) } {
        Ok(f) => {
            unsafe { f() };
            true
        }
        Err(_) => false,
    }
}

fn call_close(lib: &Library, h: L) -> bool {
    match unsafe { lib.get::<FnClose>(b"NaviCloseCatalog\0") } {
        Ok(f) => {
            unsafe { f(h) };
            true
        }
        Err(_) => false,
    }
}

/// Path.expanduser().resolve()（相対なら作業フォルダーから。Windows の `\\?\` は外す）。
fn resolve(p: &Path) -> PathBuf {
    let s = p.to_string_lossy();
    let expanded = match s.strip_prefix("~") {
        Some(rest) if rest.is_empty() || rest.starts_with(['/', '\\']) => {
            let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
            home.map(|h| h.join(rest.trim_start_matches(['/', '\\']))).unwrap_or_else(|| p.to_path_buf())
        }
        _ => p.to_path_buf(),
    };
    let absolute = if expanded.is_absolute() { expanded } else { std::env::current_dir().unwrap_or_default().join(expanded) };
    let resolved = std::fs::canonicalize(&absolute).unwrap_or(absolute);
    let text = resolved.to_string_lossy();
    match text.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC\\") => PathBuf::from(rest),
        _ => resolved,
    }
}

mod cat;
mod cp;
mod di;
pub use cat::*;
pub use cp::*;
pub use di::*;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_like_python() {
        assert_eq!(hex(0), "0");
        assert_eq!(hex(255), "FF");
        assert_eq!(hex(-1), "-1");
        assert_eq!(hex(-255), "-FF");
    }

    /// 読み込めないときの文に、パスと OS の答えが入る（Windows では source に隠れる 126/193/5 を拾う）。
    #[test]
    fn load_failure_text_names_path_and_cause() {
        let missing = std::env::temp_dir().join("datarelay-no-such-dir-xyz").join("SymNaviA.dll");
        let msg = match Navi::load(&missing) {
            Ok(_) => panic!("無い DLL が読み込めてしまった"),
            Err(e) => e.to_string(),
        };
        assert!(msg.starts_with(&missing.display().to_string()), "先頭は DLL のパス: {msg}");
        let tail = &msg[missing.display().to_string().len()..];
        assert!(tail.trim_start_matches(':').trim().len() > 5, "OS の答えが付く: {msg}");
        // Windows の libloading は Display を「LoadLibraryExW failed」だけにする。OS の番号付きの文が source から並ぶこと
        let e = unsafe { Library::new(&missing) }.expect_err("失敗するはず");
        assert!(load_error_text(&e).len() >= e.to_string().len());
        #[cfg(windows)]
        assert!(load_error_text(&e).contains("os error"), "{}", load_error_text(&e));
    }

    #[test]
    fn load_context_lists_what_decides_the_search() {
        let c = load_context();
        assert!(c.contains(&format!("pid={}", std::process::id())), "{c}");
        assert!(c.contains("標準の探し方（フラグ0）"), "{c}");
        assert!(c.contains("作業フォルダー="), "{c}");
        assert!(c.contains("PATH先頭="), "{c}");
    }

    #[test]
    fn error_text_like_python() {
        let e = failure("NaviOpenSession", 6, "api_rc=0x1 detail_code=0x6");
        assert_eq!(e.to_string(), "NaviOpenSession失敗 rc=0x6 name=NAVI_ERROR_LOGON api_rc=0x1 detail_code=0x6");
        assert_eq!(failure("X", 0x999, "").to_string(), "X失敗 rc=0x999 name=NAVI_ERROR_UNKNOWN", "後ろの空白は落とす");
        assert_eq!(failure("X", -1, "d").to_string(), "X失敗 rc=0x-1 name=NAVI_ERROR_UNKNOWN d");
    }

    /// 既定の文字コード（Windows は OS の ANSI コードページ・それ以外は cp932）。どの環境でも、ASCII は同じバイトで往復する。
    /// 日本語は、日本語の Windows（cp932）でだけ決まった形になる（英語版の Windows の CI は cp1252 で、日本語を直せず、失敗になる）。
    #[test]
    fn default_encoding_round_trips_ascii() {
        assert_eq!(ansi_encode("abc 123").unwrap(), b"abc 123");
        assert_eq!(ansi_encode("").unwrap(), Vec::<u8>::new());
        assert_eq!(ansi_decode(b"abc 123"), "abc 123");
        assert_eq!(ansi_decode(b""), "");
        // 直せない字（絵文字）は、どのコードページでも失敗（errors='strict'）
        assert!(ansi_encode("😀").is_err());
        // 日本語は、直せれば cp932 と同じバイト（日本語の Windows）、直せなければ失敗（英語版の Windows）。字化けのまま通ることは無い
        match ansi_encode("日本語") {
            Ok(b) => assert_eq!(b, vec![0x93, 0xFA, 0x96, 0x7B, 0x8C, 0xEA]),
            Err(e) => assert!(e.contains("codec can't encode"), "{e}"),
        }
    }

    #[test]
    fn cp932_round_trip_and_strict() {
        assert_eq!(cp932_encode("ok").unwrap(), b"ok");
        assert_eq!(cp932_encode("日本語").unwrap(), vec![0x93, 0xFA, 0x96, 0x7B, 0x8C, 0xEA]);
        assert!(cp932_encode("😀").is_err(), "直せない字は失敗（errors='strict'）");
    }
}
