//! 窓口（sidecar.py）との枠。両方向とも同じ形:
//!   ヘッダー: JSON 1行（UTF-8・改行で終わる）。"len" が本文のバイト数
//!   本文    : len バイトそのまま（base64 にしない。大きな一覧でも膨らませない）
//! Defect-Pitch-Analyzer の desktop/src/frame.rs（版 2.0.0）と同じもの。Python 側の read_frame / Writer.send と対になる。

use serde_json::Value;
use std::io::{self, BufRead, Read, Write};

pub struct Frame {
    pub head: Value,
    pub body: Vec<u8>,
}

/// 枠を1つ書く（head の "len" は本文から付け直す）。
pub fn write_frame<W: Write>(w: &mut W, head: &Value, body: &[u8]) -> io::Result<()> {
    let mut head = head.clone();
    if let Value::Object(m) = &mut head {
        m.insert("len".into(), Value::from(body.len()));
    }
    let mut line = serde_json::to_vec(&head)?;
    line.push(b'\n');
    w.write_all(&line)?;
    w.write_all(body)?;
    w.flush()
}

/// 枠のヘッダーの行の上限（sidecar.py の MAX_HEAD と同じ）。
pub const MAX_HEAD: u64 = 1 << 20;
/// 本文の上限（2 GiB。壊れた長さでメモリを食い尽くして窓ごと落ちない）。
pub const MAX_BODY: u64 = 2 << 30;

/// 枠を1つ読む。入力が閉じたら None。途中で切れた枠・長さのおかしい枠は誤り。
pub fn read_frame<R: BufRead>(r: &mut R) -> io::Result<Option<Frame>> {
    let mut line = Vec::new();
    if r.by_ref().take(MAX_HEAD + 1).read_until(b'\n', &mut line)? == 0 {
        return Ok(None);
    }
    if line.len() as u64 > MAX_HEAD {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "枠のヘッダーが長すぎます"));
    }
    let head: Value =
        serde_json::from_slice(&line).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("枠のヘッダーが読めません: {e}")))?;
    let n = head.get("len").and_then(Value::as_u64).unwrap_or(0);
    if n > MAX_BODY {
        return Err(io::Error::new(io::ErrorKind::InvalidData, format!("枠の本文の長さがおかしいです（{n}）")));
    }
    let n = n as usize;
    let mut body = vec![0; n];
    r.read_exact(&mut body)?;
    Ok(Some(Frame { head, body }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::Cursor;

    #[test]
    fn round_trip_with_binary_and_japanese() {
        let mut buf = Vec::new();
        let body = "集計表\n列\0".as_bytes();
        write_frame(&mut buf, &json!({"id": 3, "path": "/api/x"}), body).unwrap();
        write_frame(&mut buf, &json!({"id": 4}), b"").unwrap();
        let mut r = Cursor::new(buf);
        let a = read_frame(&mut r).unwrap().unwrap();
        assert_eq!(a.head["id"], 3);
        assert_eq!(a.head["len"], body.len());
        assert_eq!(a.body, body, "本文の改行・NUL でも枠がずれない");
        let b = read_frame(&mut r).unwrap().unwrap();
        assert_eq!((b.head["id"].as_u64(), b.body.len()), (Some(4), 0));
        assert!(read_frame(&mut r).unwrap().is_none(), "閉じたら None");
    }

    #[test]
    fn oversized_frames_are_errors() {
        let kind = |bytes: Vec<u8>| read_frame(&mut Cursor::new(bytes)).err().map(|e| e.kind());
        let huge = format!("{{\"len\":{}}}\n", MAX_BODY + 1);
        assert_eq!(kind(huge.into_bytes()), Some(io::ErrorKind::InvalidData), "壊れた長さで巨大な領域を取らない");
        assert_eq!(kind(vec![b'x'; MAX_HEAD as usize + 10]), Some(io::ErrorKind::InvalidData), "改行の無い長いヘッダー");
    }

    #[test]
    fn cut_body_is_an_error() {
        let mut r = Cursor::new(b"{\"id\":1,\"len\":10}\nabc".to_vec());
        assert!(read_frame(&mut r).is_err());
    }

    /// 読み手が 1 バイトずつしか返さなくても（パイプは細切れに届く）、枠は壊れない。
    /// 本文に改行・NUL・「枠のヘッダーに見える行」が入っていても、len どおりにだけ読む。
    #[test]
    fn frames_survive_one_byte_reads_and_header_lookalikes() {
        struct OneByte<R: Read>(R);
        impl<R: Read> Read for OneByte<R> {
            fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
                let n = buf.len().min(1);
                self.0.read(&mut buf[..n])
            }
        }
        let mut buf = Vec::new();
        let tricky = b"{\"id\":99,\"len\":3}\nabc\n\0\r\n".to_vec();
        write_frame(&mut buf, &json!({"id": 1}), &tricky).unwrap();
        write_frame(&mut buf, &json!({"id": 2}), b"z").unwrap();
        let mut r = io::BufReader::with_capacity(1, OneByte(Cursor::new(buf)));
        let a = read_frame(&mut r).unwrap().unwrap();
        assert_eq!((a.head["id"].as_u64(), a.body), (Some(1), tricky), "本文の中のヘッダーに見える行を、次の枠と取り違えない");
        let b = read_frame(&mut r).unwrap().unwrap();
        assert_eq!((b.head["id"].as_u64(), b.body.as_slice()), (Some(2), &b"z"[..]));
    }

    /// 約 1 MB の本文（ZIP・XLSX の書き出しや、大きな一覧）と、日本語のファイル名を含む multipart の本文が、1 バイトも変わらず往復する。
    #[test]
    fn large_and_binary_bodies_round_trip_unchanged() {
        let zip_like: Vec<u8> = (0..1_048_576u32).map(|i| (i.wrapping_mul(2654435761) >> 24) as u8).collect();
        let multipart =
            "------b\r\nContent-Disposition: form-data; name=\"file\"; filename=\"集計表.xlsx\"\r\n\r\nPK\u{3}\u{4}\r\n------b--\r\n"
                .as_bytes()
                .to_vec();
        let mut buf = Vec::new();
        write_frame(&mut buf, &json!({"id": 7, "path": "/api/import", "query": "名前=日本語"}), &zip_like).unwrap();
        write_frame(&mut buf, &json!({"id": 8, "headers": {"Content-Type": "multipart/form-data; boundary=----b"}}), &multipart).unwrap();
        let mut r = Cursor::new(buf);
        let a = read_frame(&mut r).unwrap().unwrap();
        assert_eq!((a.head["query"].as_str(), a.body == zip_like), (Some("名前=日本語"), true));
        let b = read_frame(&mut r).unwrap().unwrap();
        assert_eq!(b.body, multipart);
    }

    /// 40 本の枠が混ざって届いても、id ごとに取り違えない（呼び出し側は id で答えを引く）。
    #[test]
    fn forty_interleaved_frames_keep_their_ids_and_bodies() {
        let mut buf = Vec::new();
        for i in 0..40u64 {
            write_frame(&mut buf, &json!({"id": i}), format!("本文{i}").repeat(i as usize + 1).as_bytes()).unwrap();
        }
        let mut r = Cursor::new(buf);
        for i in 0..40u64 {
            let f = read_frame(&mut r).unwrap().unwrap();
            assert_eq!(f.head["id"].as_u64(), Some(i));
            assert_eq!(f.body, format!("本文{i}").repeat(i as usize + 1).into_bytes());
        }
        assert!(read_frame(&mut r).unwrap().is_none());
    }

    /// JSON でない行（壊れた枠）は、止まらずに誤り（InvalidData）として返る。続きの枠は、読み手が呼び直せば読める位置に残る
    /// （窓口は誤りを知らせて次の枠へ進む。進み方は sidecar.rs の read_loop が決める）。
    #[test]
    fn a_non_json_header_is_an_error_not_a_panic() {
        let mut buf = b"this is not json\n".to_vec();
        write_frame(&mut buf, &json!({"id": 5}), b"ok").unwrap();
        let mut r = Cursor::new(buf);
        assert_eq!(read_frame(&mut r).err().map(|e| e.kind()), Some(io::ErrorKind::InvalidData));
        let next = read_frame(&mut r).unwrap().unwrap();
        assert_eq!((next.head["id"].as_u64(), next.body), (Some(5), b"ok".to_vec()), "壊れた行の次の枠は読める");
    }
}
