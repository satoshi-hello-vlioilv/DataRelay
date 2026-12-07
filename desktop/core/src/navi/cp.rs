//! 管理ポイント（時間型の期間の変更）。lib/navigator_api.py の get_time_control_point・change_period・apply_period・get_period・
//! list_time_control_points・get_name_cp と、文字列の出力を読む判定（_out_string・_decode_out・_plausible・_readable_span）に当たる。
//!
//! この DLL は `name As String` の出力に、自前バッファのアドレスを書く（ポインタ）ことも、渡したバッファへ直接書く（バッファ）こともある。
//! 形だけでは見分けられないので、「ポインタらしい形で、その番地が実際に読めて、中身が名前として通る」ときだけポインタとして読む。
//! 読めない番地を読むとプロセスごと落ちるので、読む前に読める範囲を確かめる（Windows は VirtualQuery・Linux は /proc/self/maps）。
//! メモリの読み方は差し替えられる（`Mem`）ので、判定だけをバイト列で Python と突き合わせられる。

use super::*;
use crate::pyish;

/// 時間型の管理ポイントを探すときの、置き場の並び（条件→表側→表頭）。
const PLACES: [(L, &str); 3] = [(NAVI_COND, "条件"), (NAVI_SIDE, "表側"), (NAVI_HEAD, "表頭")];

pub(super) type FnGetCp = unsafe extern "system" fn(L, *mut L, *const c_char, L, L) -> L;
pub(super) type FnGetCpSpan = unsafe extern "system" fn(L, *mut L) -> L;
pub(super) type FnChangePeriod = unsafe extern "system" fn(L, *mut L, L, *const c_char, *const c_char, *const c_char);
pub(super) type FnCpNumber = unsafe extern "system" fn(L, *mut L, L, *mut L);
pub(super) type FnGetCp2 = unsafe extern "system" fn(L, *mut L, L, L) -> L;
pub(super) type FnCpType = unsafe extern "system" fn(L, *mut L, *mut L);
pub(super) type FnNameCp = unsafe extern "system" fn(L, *mut L, L, *mut c_char);
pub(super) type FnGetPeriod = unsafe extern "system" fn(L, *mut L, L, *mut L, *mut c_char, *mut c_char, *mut c_char);

/// 管理ポイントの型の名前（CONTROLPOINT_TYPE_NAMES）。
pub fn type_name(t: Option<L>) -> &'static str {
    match t {
        Some(1) => "マスタ型",
        Some(2) => "全値型",
        Some(3) => "カテゴリ型",
        Some(4) => "範囲型",
        Some(5) => "時間型",
        Some(6) => "ユーザ定義の時間型",
        Some(7) => "不明な型",
        Some(8) => "ルール型",
        _ => "不明",
    }
}

/// RNE の中の管理ポイント 1 件（list_time_control_points の 1 件）。
#[derive(Debug, Clone, PartialEq)]
pub struct TimePoint {
    pub location: &'static str,
    pub index: L,
    pub name: String,
    pub ctype: Option<L>,
    pub is_time: bool,
}

/// 時間型の管理ポイントから、期間を当てる 1 つを選ぶ（pick_time_point）。
/// 条件欄を先に、同じ置き場なら名前が単位に合う物（月度は「月」があって「日」が無い・年月日は「日」がある）、それも同じなら並びの先の物。
pub fn pick_time_point(points: &[TimePoint], unit: Option<L>) -> Option<&TimePoint> {
    let fits = |name: &str| match unit {
        Some(0) => name.contains('月') && !name.contains('日'),
        Some(1) => name.contains('日'),
        _ => false,
    };
    let place = |l: &str| match l {
        "条件" => 0,
        "表側" => 1,
        "表頭" => 2,
        _ => 3,
    };
    points.iter().min_by_key(|p| (place(p.location), if fits(&p.name) { 0 } else { 1 }, p.index))
}

/// 管理ポイントに、いま設定されている期間（get_period）。
#[derive(Debug, Clone, PartialEq)]
pub struct Period {
    pub condition: L,
    pub from: String,
    pub to: String,
}

/// 期間を差し替えた結果（apply_period）。変える前と後を読み戻して返す（読み戻せない DLL では None）。
#[derive(Debug, Clone, PartialEq)]
pub struct Applied {
    pub handle: L,
    pub locate: &'static str,
    pub label: String,
    pub before: Option<Period>,
    pub after: Option<Period>,
}

/// 番地の先を読む手段。本物は自分のプロセスのメモリ・試験は用意した表。
pub trait Mem {
    /// addr から安全に読める最大のバイト数（limit まで）。読めなければ 0。
    fn span(&self, addr: usize, limit: usize) -> usize;
    /// 最初の NUL の手前まで（最大 n バイト）を読む。span で確かめた範囲だけを渡すこと。
    /// 範囲を一括で写さないのは、読む先が自分のヒープのとき、写し先に新しく確保した領域が写し元の範囲と重なりうるため。
    ///
    /// # Safety
    /// addr から n バイトが読めること。
    unsafe fn read(&self, addr: usize, n: usize) -> Vec<u8>;
}

/// 自分のプロセスのメモリ。
pub struct Process;

impl Mem for Process {
    fn span(&self, addr: usize, limit: usize) -> usize {
        readable_span(addr, limit)
    }
    unsafe fn read(&self, addr: usize, n: usize) -> Vec<u8> {
        let mut out = Vec::new();
        for i in 0..n {
            let b = std::ptr::read_volatile((addr + i) as *const u8);
            if b == 0 {
                break;
            }
            out.push(b);
        }
        out
    }
}

#[cfg(windows)]
fn readable_span(addr: usize, limit: usize) -> usize {
    use windows_sys::Win32::System::Memory::{VirtualQuery, MEMORY_BASIC_INFORMATION, MEM_COMMIT};
    const READABLE: u32 = 0x02 | 0x04 | 0x08 | 0x20 | 0x40 | 0x80; // READONLY/READWRITE/WRITECOPY/EXECUTE_READ/…
    const PAGE_GUARD: u32 = 0x100;
    const PAGE_NOACCESS: u32 = 0x01;
    let mut mbi: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
    let got = unsafe { VirtualQuery(addr as *const _, &mut mbi, std::mem::size_of::<MEMORY_BASIC_INFORMATION>()) };
    if got == 0 || mbi.State != MEM_COMMIT {
        return 0;
    }
    let prot = mbi.Protect;
    if prot & (PAGE_GUARD | PAGE_NOACCESS) != 0 || prot & READABLE == 0 {
        return 0;
    }
    let base = mbi.BaseAddress as usize;
    (base + mbi.RegionSize).saturating_sub(addr).min(limit)
}

#[cfg(target_os = "linux")]
fn readable_span(addr: usize, limit: usize) -> usize {
    let Ok(maps) = std::fs::read_to_string("/proc/self/maps") else { return 0 };
    for line in maps.lines() {
        let mut it = line.split_whitespace();
        let (Some(range), Some(perm)) = (it.next(), it.next()) else { continue };
        let Some((a, b)) = range.split_once('-') else { continue };
        let (Ok(a), Ok(b)) = (usize::from_str_radix(a, 16), usize::from_str_radix(b, 16)) else { continue };
        if a <= addr && addr < b {
            return if perm.contains('r') { limit.min(b - addr) } else { 0 };
        }
    }
    0
}

#[cfg(not(any(windows, target_os = "linux")))]
fn readable_span(_addr: usize, _limit: usize) -> usize {
    0
}

/// 名前として通る文字列なら返す。通らなければ空（_plausible）。アドレスの数値をそのまま文字として読むと制御文字が混じる。
/// これで弾いて、ポインタの値を項目名として出す事故を防ぐ。
pub fn plausible(body: &[u8], codec: &Codec) -> String {
    if body.is_empty() {
        return String::new();
    }
    let Some(text) = (codec.strict)(body) else { return String::new() };
    let text = pyish::strip(&text);
    if text.is_empty() || text.chars().any(|c| (c as u32) < 0x20 || c as u32 == 0x7f) {
        return String::new();
    }
    text.to_string()
}

/// `ByRef String` に渡した入れ物の中身を読む（_decode_out）。→ (文字列, 読み方 ptr／buf／unwritten／unreadable)
pub fn decode_out(raw: &[u8], codec: &Codec, mem: &dyn Mem) -> (String, &'static str) {
    let psize = std::mem::size_of::<usize>();
    let upto = |n: usize| &raw[..n.min(raw.len())];
    if upto(psize + 32).iter().all(|&b| b == 0) {
        return (String::new(), "unwritten");
    }
    let head = upto(psize);
    let tail = &raw[psize.min(raw.len())..(psize + 32).min(raw.len())];
    // ポインタらしい形なら、まず参照してみる。読めて名前として通ればそれが答え
    if head.len() == psize && tail.iter().all(|&b| b == 0) && head[psize - 2..] == [0, 0] && head[..psize - 2].iter().any(|&b| b != 0) {
        let addr = usize::from_le_bytes(head.try_into().unwrap_or([0; std::mem::size_of::<usize>()]));
        if 0x10000 < addr && addr < 0x7fff_ffff_ffff {
            let span = mem.span(addr, 4096);
            if span > 0 {
                let bytes = unsafe { mem.read(addr, span) };
                let first = bytes.split(|&b| b == 0).next().unwrap_or(&[]);
                let text = plausible(first, codec);
                if !text.is_empty() {
                    return (text, "ptr");
                }
            }
        }
    }
    // 参照できなかった場合、バッファの中身はアドレスの数値そのものかもしれない。名前として通るときだけ採る
    let first = raw.split(|&b| b == 0).next().unwrap_or(&[]);
    let text = plausible(first, codec);
    if text.is_empty() {
        (String::new(), "unreadable")
    } else {
        (text, "buf")
    }
}

impl Navi {
    /// 相対期間（動的日付）の変更に最低限要る関数が公開されているか。
    pub fn supports_period_change(&self) -> bool {
        self.has("NaviChangePeriod") && (self.has("NaviGetControlPoint") || self.has("NaviGetControlPointForTimeSpan"))
    }

    /// 管理ポイントの名前（get_name_cp）。読めなければ空。
    pub fn get_name_cp(&self, cp: L) -> String {
        let Ok(f) = (unsafe { self.lib.get::<FnNameCp>(b"NaviGetNameCP\0") }) else { return String::new() };
        // 入れ物は必ずゼロ埋めで渡す（番兵で埋めると NUL が無くなり、DLL が長さを測って外まで走査してヒープを壊す）
        let mut buf = vec![0u8; 1024];
        let mut rc: L = -1;
        unsafe { f(cp, &mut rc, NAVI_LABEL, buf.as_mut_ptr().cast()) };
        if rc != NAVI_OK {
            return String::new();
        }
        decode_out(&buf, &self.codec, &Process).0
    }

    /// 時間型管理ポイントに、いま設定されている期間（get_period）。読めなければ None。
    pub fn get_period(&self, cp: L) -> Option<Period> {
        let f = unsafe { self.lib.get::<FnGetPeriod>(b"NaviGetPeriod\0") }.ok()?;
        let (mut rc, mut cond): (L, L) = (0, 0);
        let (mut from, mut to, mut reserve) = (vec![0u8; 64], vec![0u8; 64], vec![0u8; 64]);
        unsafe { f(cp, &mut rc, NAVI_IN_DISP, &mut cond, from.as_mut_ptr().cast(), to.as_mut_ptr().cast(), reserve.as_mut_ptr().cast()) };
        if rc != NAVI_OK {
            return None;
        }
        Some(Period { condition: cond, from: decode_out(&from, &self.codec, &Process).0, to: decode_out(&to, &self.codec, &Process).0 })
    }

    /// RNE に含まれる管理ポイントを、条件→表側→表頭の順に列挙する（list_time_control_points）。時間型かどうかも付く。
    pub fn list_time_control_points(&self, h: L, read_names: bool) -> R<Vec<TimePoint>> {
        if !(self.has("NaviGetControlPointNumber") && self.has("NaviGetControlPoint2") && self.has("NaviGetControlPointType")) {
            return other(
                "このDLLは管理ポイント列挙API（NaviGetControlPointNumber/2/Type）を公開していません。管理ポイント名を手入力してください",
            );
        }
        let mut out = Vec::new();
        for (locate, locname) in PLACES {
            let (mut rc, mut num): (L, L) = (0, 0);
            let Ok(()) = (unsafe { self.call_opt::<FnCpNumber>(b"NaviGetControlPointNumber\0", |f| f(h, &mut rc, locate, &mut num)) })
            else {
                continue;
            };
            if rc != NAVI_OK {
                continue;
            }
            for idx in 0..num {
                let mut rc2: L = 0;
                let hcp = call!(self, "NaviGetControlPoint2", FnGetCp2, |f| f(h, &mut rc2, locate, idx));
                if rc2 != NAVI_OK || hcp == 0 {
                    continue;
                }
                let (mut rc3, mut tp): (L, L) = (0, 0);
                let ctype = match unsafe { self.call_opt::<FnCpType>(b"NaviGetControlPointType\0", |f| f(hcp, &mut rc3, &mut tp)) } {
                    Ok(()) if rc3 == NAVI_OK => Some(tp),
                    _ => None,
                };
                let name = if read_names { self.get_name_cp(hcp) } else { String::new() };
                let is_time = matches!(ctype, Some(NAVI_CONTROLPOINT_TIME) | Some(NAVI_CONTROLPOINT_TEMPLATE));
                out.push(TimePoint {
                    location: locname,
                    index: idx,
                    name: if name.is_empty() { format!("管理ポイント#{}", idx + 1) } else { name },
                    ctype,
                    is_time,
                });
            }
        }
        Ok(out)
    }

    /// 関数を名前で引いて呼ぶ。無ければ Err（呼ばない）。
    pub(super) unsafe fn call_opt<T: Copy>(&self, name: &[u8], body: impl FnOnce(T)) -> Result<(), ()> {
        match self.lib.get::<T>(name) {
            Ok(f) => {
                body(*f);
                Ok(())
            }
            Err(_) => Err(()),
        }
    }

    /// list_time_control_points の 1 件（置き場と並び順）から、管理ポイントのハンドルをつかみ直す。
    pub fn control_point_by_place(&self, h: L, point: &TimePoint) -> R<L> {
        let locate = match point.location {
            "条件" => NAVI_COND,
            "表側" => NAVI_SIDE,
            _ => NAVI_HEAD,
        };
        let mut rc: L = 0;
        let hcp = call!(self, "NaviGetControlPoint2", FnGetCp2, |f| f(h, &mut rc, locate, point.index));
        self.check("NaviGetControlPoint2", rc, &format!("{} {}番目（{}）", point.location, point.index + 1, point.name))?;
        Ok(hcp)
    }

    /// RNE に定義済みの時間型管理ポイントのハンドルを取る（get_time_control_point）。→ (ハンドル, 見つかった置き場)
    /// 名前（label）があれば 条件→表側→表頭 の順に探す。無ければ時間フィールドの時間型、それも無ければ RNE の時間型から選ぶ
    /// （unit: 0=月度・1=年月日。時間型が何本もあるときの手がかり）。
    pub fn get_time_control_point(&self, h: L, label: &str, order: L, unit: Option<L>) -> R<(L, &'static str)> {
        let label = pyish::strip(label);
        if !label.is_empty() {
            if !self.has("NaviGetControlPoint") {
                return other("このDLLはNaviGetControlPointを公開していません。管理ポイント名指定は使用できません");
            }
            let encoded = self.ansi(label)?;
            let mut last: L = 0;
            for (locate, locname) in PLACES {
                let mut rc: L = 0;
                let hcp = call!(self, "NaviGetControlPoint", FnGetCp, |f| f(h, &mut rc, encoded.as_ptr(), locate, order));
                last = rc;
                if rc == NAVI_OK && hcp != 0 {
                    return Ok((hcp, locname));
                }
            }
            // 全部で見つからない。rc が OK のまま（ハンドルが 0）でも、失敗として扱う（Python の `last or c_long(1)`）
            self.check("NaviGetControlPoint", if last == 0 { 1 } else { last }, &format!("label={label} が見つかりません"))?;
        }
        if self.has("NaviGetControlPointForTimeSpan") {
            let mut rc: L = 0;
            let hcp = call!(self, "NaviGetControlPointForTimeSpan", FnGetCpSpan, |f| f(h, &mut rc));
            if rc == NAVI_OK && hcp != 0 {
                return Ok((hcp, "時間フィールド"));
            }
        }
        // 時間フィールドが決まっていない RNE（期間を条件欄の「月度」などに置いた RNE）では、RNE の時間型の管理ポイントから選ぶ
        let points: Vec<TimePoint> = self
            .list_time_control_points(h, true)
            .map_err(|e| Fail::Other(format!("時間型管理ポイントを特定できません（{e}）。管理ポイント名を指定してください")))?
            .into_iter()
            .filter(|p| p.is_time)
            .collect();
        let Some(pick) = pick_time_point(&points, unit) else {
            return other(
                "この RNE には時間型の管理ポイントがありません（条件・表側・表頭を探しました）。抽出期間を使うには、RNE に期間の管理ポイント（例: 月度）を置くか、管理ポイント名を指定してください",
            );
        };
        let hcp = self.control_point_by_place(h, pick)?;
        self.log.borrow_mut().push(format!(
            "PERIOD_POINT_AUTO picked={} location={} candidates={}",
            pick.name,
            pick.location,
            points.iter().map(|p| format!("{}:{}", p.location, p.name)).collect::<Vec<_>>().join(" | ")
        ));
        Ok((hcp, pick.location))
    }

    /// 期間を変える（change_period）。→ 秒
    pub fn change_period(&self, cp: L, condition: L, from: &str, to: &str, beginning: &str) -> R<f64> {
        if !self.has("NaviChangePeriod") {
            return other("このDLLはNaviChangePeriodを公開していません。相対期間の変更は使用できません");
        }
        let (f, t, b) = (self.ansi(from)?, self.ansi(to)?, self.ansi(beginning)?);
        let (mut rc, started): (L, Instant) = (0, Instant::now());
        call!(self, "NaviChangePeriod", FnChangePeriod, |g| g(cp, &mut rc, condition, f.as_ptr(), t.as_ptr(), b.as_ptr()));
        self.check("NaviChangePeriod", rc, &format!("condition={condition} from={from} to={to}"))?;
        Ok(started.elapsed().as_secs_f64())
    }

    /// RNE を開いたカタログのハンドル h に対し、時間型管理ポイントの期間を差し替える（apply_period）。
    /// rc が OK でも期間が変わっていないことがあったので、変える前と後の期間を読み戻して返す。
    pub fn apply_period(&self, h: L, label: &str, condition: L, from: &str, to: &str) -> R<Applied> {
        let (cp, locate) = self.get_time_control_point(h, label, 0, Some(condition))?;
        let before = self.get_period(cp);
        self.change_period(cp, condition, from, to, "")?;
        let name = if !label.is_empty() {
            label.to_string()
        } else if locate == "時間フィールド" {
            "(時間フィールド)".to_string()
        } else {
            let n = self.get_name_cp(cp);
            if n.is_empty() {
                "(自動で選んだ時間型)".to_string()
            } else {
                n
            }
        };
        Ok(Applied { handle: cp, locate, label: name, before, after: self.get_period(cp) })
    }
}
