//! ZIP（.xlsx の入れ物）を読む最小の部品。Python の zipfile と同じ中身が取れる形だけを読み、それ以外は Unsupported（Python へ回す）。
//!
//! 読める形: 通常の ZIP（保存〈0〉と deflate〈8〉）。暗号・ZIP64・先頭に余計な物が付いた形・名前の重なり・
//! 読めない名前（UTF-8 の印が無い非 ASCII）・CRC や大きさの食い違いは、Python が別の答え（例外）を返すので Unsupported。

use super::value::{EvalErr, R};
use flate2::{Crc, Decompress, FlushDecompress, Status};

fn unsupported<T>() -> R<T> {
    Err(EvalErr::Unsupported)
}

struct Entry {
    name: String,
    flags: u16,
    method: u16,
    crc: u32,
    csize: usize,
    size: usize,
    offset: usize,
    raw_name: Vec<u8>,
}

pub(super) struct Zip<'a> {
    data: &'a [u8],
    entries: Vec<Entry>,
}

fn u16_at(d: &[u8], i: usize) -> R<u16> {
    d.get(i..i + 2).map(|b| u16::from_le_bytes([b[0], b[1]])).ok_or(EvalErr::Unsupported)
}

fn u32_at(d: &[u8], i: usize) -> R<u32> {
    d.get(i..i + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).ok_or(EvalErr::Unsupported)
}

/// 追加の欄（extra）の形が正しいか（Python の ZipInfo._decodeExtra は、長さが合わないと BadZipFile）。ZIP64 の欄があれば Unsupported。
fn check_extra(mut extra: &[u8]) -> R<()> {
    while extra.len() >= 4 {
        let (tp, ln) = (u16::from_le_bytes([extra[0], extra[1]]), usize::from(u16::from_le_bytes([extra[2], extra[3]])));
        if ln + 4 > extra.len() || tp == 0x0001 {
            return unsupported();
        }
        extra = &extra[ln + 4..];
    }
    Ok(())
}

impl<'a> Zip<'a> {
    pub(super) fn open(data: &'a [u8]) -> R<Zip<'a>> {
        // 終わりの印（PK\x05\x06）を、後ろから探す（Python の _EndRecData と同じ。コメントは最大 65535 バイト）
        let tail_start = data.len().saturating_sub(22 + 65535);
        let pos = data[tail_start..].windows(4).rposition(|w| w == b"PK\x05\x06").map(|p| p + tail_start).ok_or(EvalErr::Unsupported)?;
        if data.len() < pos + 22 {
            return unsupported();
        }
        // ZIP64 の目印があれば Unsupported
        if pos >= 20 && &data[pos - 20..pos - 16] == b"PK\x06\x07" {
            return unsupported();
        }
        let (disk, cd_disk) = (u16_at(data, pos + 4)?, u16_at(data, pos + 6)?);
        let (n_disk, n_total) = (u16_at(data, pos + 8)?, u16_at(data, pos + 10)?);
        let (cd_size, cd_off) = (u32_at(data, pos + 12)? as usize, u32_at(data, pos + 16)? as usize);
        if disk != 0 || cd_disk != 0 || n_disk != n_total || n_total == 0xffff || cd_size == 0xffff_ffff || cd_off == 0xffff_ffff {
            return unsupported();
        }
        // 先頭に余計な物が付いた形（自己展開など）は、位置の補正が要る。Python に任せる
        if pos != cd_off + cd_size {
            return unsupported();
        }
        let mut entries: Vec<Entry> = Vec::with_capacity(usize::from(n_total));
        let mut p = cd_off;
        while p < cd_off + cd_size {
            if data.get(p..p + 4) != Some(b"PK\x01\x02") {
                return unsupported();
            }
            let flags = u16_at(data, p + 8)?;
            let method = u16_at(data, p + 10)?;
            let crc = u32_at(data, p + 16)?;
            let (csize, size) = (u32_at(data, p + 20)?, u32_at(data, p + 24)?);
            let (nlen, xlen, clen) =
                (usize::from(u16_at(data, p + 28)?), usize::from(u16_at(data, p + 30)?), usize::from(u16_at(data, p + 32)?));
            let offset = u32_at(data, p + 42)?;
            if csize == 0xffff_ffff || size == 0xffff_ffff || offset == 0xffff_ffff {
                return unsupported();
            }
            let raw_name = data.get(p + 46..p + 46 + nlen).ok_or(EvalErr::Unsupported)?.to_vec();
            check_extra(data.get(p + 46 + nlen..p + 46 + nlen + xlen).ok_or(EvalErr::Unsupported)?)?;
            // 名前は、UTF-8 の印（bit 11）があれば UTF-8、無ければ cp437。cp437 の非 ASCII の対応表は持たない
            let name = if flags & 0x800 != 0 {
                String::from_utf8(raw_name.clone()).map_err(|_| EvalErr::Unsupported)?
            } else if raw_name.is_ascii() {
                String::from_utf8(raw_name.clone()).map_err(|_| EvalErr::Unsupported)?
            } else {
                return unsupported();
            };
            // Windows の Python は、名前の「\」を「/」に読み替える。読み替えの有無で答えが変わるので持たない
            if name.contains('\\') || entries.iter().any(|e| e.name == name) {
                return unsupported();
            }
            entries.push(Entry { name, flags, method, crc, csize: csize as usize, size: size as usize, offset: offset as usize, raw_name });
            p += 46 + nlen + xlen + clen;
        }
        if p != cd_off + cd_size || entries.len() != usize::from(n_total) {
            return unsupported();
        }
        Ok(Zip { data, entries })
    }

    pub(super) fn has(&self, name: &str) -> bool {
        self.entries.iter().any(|e| e.name == name)
    }

    /// namelist（中央の名簿の並び）。
    pub(super) fn names(&self) -> Vec<&str> {
        self.entries.iter().map(|e| e.name.as_str()).collect()
    }

    /// 展開したあとの大きさ（ZipInfo.file_size）。無ければ None。
    pub(super) fn size_of(&self, name: &str) -> Option<usize> {
        self.entries.iter().find(|e| e.name == name).map(|e| e.size)
    }

    /// zipfile.ZipFile.read(name)。無ければ None（Python は KeyError）。読めない形は Unsupported。
    pub(super) fn read(&self, name: &str) -> R<Option<Vec<u8>>> {
        let Some(e) = self.entries.iter().find(|e| e.name == name) else { return Ok(None) };
        // 暗号（bit 0）・後から大きさを書く形（bit 3 は中央の記録に大きさがあれば読める）・圧縮の細工（bit 5）・強い暗号（bit 6）
        if e.flags & 0x0001 != 0 || e.flags & 0x0020 != 0 || e.flags & 0x0040 != 0 {
            return unsupported();
        }
        let d = self.data;
        if d.get(e.offset..e.offset + 4) != Some(b"PK\x03\x04") {
            return unsupported();
        }
        let lflags = u16_at(d, e.offset + 6)?;
        let (nlen, xlen) = (usize::from(u16_at(d, e.offset + 26)?), usize::from(u16_at(d, e.offset + 28)?));
        // 中央の名前と、部品の頭の名前が同じこと（Python は食い違うと BadZipFile）
        if d.get(e.offset + 30..e.offset + 30 + nlen) != Some(e.raw_name.as_slice()) || (lflags & 0x800) != (e.flags & 0x800) {
            return unsupported();
        }
        let start = e.offset + 30 + nlen + xlen;
        let body = d.get(start..start + e.csize).ok_or(EvalErr::Unsupported)?;
        let out = match e.method {
            0 => {
                if e.csize != e.size {
                    return unsupported();
                }
                body.to_vec()
            }
            8 => {
                let mut out = Vec::with_capacity(e.size);
                let mut z = Decompress::new(false);
                // 大きさは中央の記録にある。それ以上は出さない（壊れた記録で膨らませない）
                out.resize(e.size, 0);
                let status = z.decompress(body, &mut out, FlushDecompress::Finish).map_err(|_| EvalErr::Unsupported)?;
                if status != Status::StreamEnd || z.total_out() as usize != e.size {
                    return unsupported();
                }
                out
            }
            _ => return unsupported(),
        };
        let mut crc = Crc::new();
        crc.update(&out);
        if crc.sum() != e.crc {
            return unsupported();
        }
        Ok(Some(out))
    }
}

/// ZIP を作る（保存の形ではなく deflate。Python の zipfile.ZIP_DEFLATED の writestr と同じ読み方ができる形）。
/// files は (名前, 中身)。名前は ASCII だけ。dos は（時刻, 日付）の DOS 形式。
pub(crate) fn write(files: &[(&str, Vec<u8>)], dos: (u16, u16)) -> Vec<u8> {
    use flate2::{write::DeflateEncoder, Compression};
    use std::io::Write;
    let mut out: Vec<u8> = Vec::new();
    let mut central: Vec<u8> = Vec::new();
    for (name, data) in files {
        let mut crc = Crc::new();
        crc.update(data);
        let mut enc = DeflateEncoder::new(Vec::new(), Compression::default());
        let _ = enc.write_all(data);
        let packed = enc.finish().unwrap_or_default();
        let offset = out.len() as u32;
        let (t, d) = dos;
        // ローカルヘッダー
        out.extend_from_slice(b"PK\x03\x04");
        for v in [20u16, 0, 8, t, d] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(&crc.sum().to_le_bytes());
        out.extend_from_slice(&(packed.len() as u32).to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(&packed);
        // 中央の名簿
        central.extend_from_slice(b"PK\x01\x02");
        for v in [0x031eu16, 20, 0, 8, t, d] {
            central.extend_from_slice(&v.to_le_bytes());
        }
        central.extend_from_slice(&crc.sum().to_le_bytes());
        central.extend_from_slice(&(packed.len() as u32).to_le_bytes());
        central.extend_from_slice(&(data.len() as u32).to_le_bytes());
        central.extend_from_slice(&(name.len() as u16).to_le_bytes());
        for v in [0u16, 0, 0, 0] {
            central.extend_from_slice(&v.to_le_bytes());
        }
        central.extend_from_slice(&(0o100600u32 << 16).to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name.as_bytes());
    }
    let start = out.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(b"PK\x05\x06");
    for v in [0u16, 0, files.len() as u16, files.len() as u16] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(&(central.len() as u32).to_le_bytes());
    out.extend_from_slice(&start.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}
