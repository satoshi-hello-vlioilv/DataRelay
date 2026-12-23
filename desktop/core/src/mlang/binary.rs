//! M のバイナリ値と、文字との行き来（lib/navi_mlib.py・lib/navi_msource.py の MBinary）。
//!
//! #binary・Binary.FromText・Binary.Length・Text.FromBinary・Text.ToBinary・Lines.FromBinary。
//! 文字コードは Python の codecs と同じ字にする（_codec の表。決まらない番号は utf-8）。
//!
//! Python と同じに決められない場合は Unsupported（Python へ回す）: 読めない・書けない字がある euc_jp・iso2022_jp・utf-32 の
//! 非 ASCII の字、cp932・cp1252 へ書く非 ASCII の字（書き方の対応表が Python の物と同じと言えない）、base64 の崩れた文、
//! Python の例外になる引数（バイトの範囲外・数でない値）。

use super::library::{txt, Reg};
use super::value::{force, EvalErr, MBinary, Value, R};
use crate::textread::{self, Enc};
use std::rc::Rc;

fn unsupported<T>() -> R<T> {
    Err(EvalErr::Unsupported)
}

/// navi_mlib._codec（コードページの番号 → Python の文字コードの名前。無い番号は utf-8）。
/// 番号が並び・辞書以外なら Python は辞書の引き当てで落ちる（並びは hash できない）ので Unsupported。
fn codec(cp: &Value) -> R<&'static str> {
    let n: Option<i128> = match cp {
        Value::Int(i) => Some(*i),
        Value::Float(f) if f.is_finite() && f.fract() == 0.0 => Some(*f as i128),
        // 辞書の引き当てが、並び・レコード・表・関数などでは落ちる（hash できない）か、決められない
        Value::Null | Value::Bool(_) | Value::Float(_) | Value::Text(_) => None,
        Value::Date(_) | Value::DateTime(_) | Value::DateTimeZone(..) | Value::Time(_) | Value::Duration(_) => None,
        _ => return unsupported(),
    };
    Ok(match n {
        Some(1200) => "utf-16-le",
        Some(1201) => "utf-16-be",
        Some(20127) => "ascii",
        Some(1252) => "cp1252",
        Some(932) => "cp932",
        Some(12000) => "utf-32-le",
        Some(20932) | Some(51932) => "euc_jp",
        Some(50220) => "iso2022_jp",
        _ => "utf-8",
    })
}

/// Python の `if cp:`。数・文字・真偽・null・空の並びだけを決める（ほかの型の真偽は Python のクラスの決まりなので Unsupported）。
fn truthy(v: &Value) -> R<bool> {
    Ok(match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Int(i) => *i != 0,
        Value::Float(f) => *f != 0.0,
        Value::Text(s) => !s.is_empty(),
        Value::List(l) => !l.is_empty(),
        _ => return unsupported(),
    })
}

/// bytes.decode(name, errors='replace')。読み替えが Python と同じと言えない物は Unsupported。
fn decode_as(name: &str, data: &[u8]) -> R<String> {
    Ok(match name {
        "utf-8" => textread::decode(Enc::Utf8, data).0,
        "cp932" => textread::decode(Enc::Cp932, data).0,
        "utf-16-le" => encoding_rs::UTF_16LE.decode_without_bom_handling(data).0.into_owned(),
        "utf-16-be" => encoding_rs::UTF_16BE.decode_without_bom_handling(data).0.into_owned(),
        "ascii" => data.iter().map(|&b| if b < 0x80 { b as char } else { '\u{fffd}' }).collect(),
        "cp1252" => {
            // Python の cp1252 は、0x81・0x8d・0x8f・0x90・0x9d が未定義（置き換え）。encoding_rs（WHATWG）は制御文字にする
            let (s, _) = encoding_rs::WINDOWS_1252.decode_without_bom_handling(data);
            s.chars().zip(data).map(|(c, &b)| if matches!(b, 0x81 | 0x8d | 0x8f | 0x90 | 0x9d) { '\u{fffd}' } else { c }).collect()
        }
        "utf-32-le" => {
            if !data.len().is_multiple_of(4) {
                return unsupported();
            }
            let mut out = String::new();
            for c in data.chunks_exact(4) {
                out.push(char::from_u32(u32::from_le_bytes([c[0], c[1], c[2], c[3]])).ok_or(EvalErr::Unsupported)?);
            }
            out
        }
        // 非 ASCII の読み方の細部が Python と同じと言えない。ASCII だけ（iso2022_jp は ESC も無い）なら、そのまま
        "euc_jp" | "iso2022_jp" if data.iter().all(|&b| b < 0x80 && (name == "euc_jp" || b != 0x1b)) => {
            data.iter().map(|&b| b as char).collect()
        }
        _ => return unsupported(),
    })
}

/// navi_mlib._decode（文字コードの指定があればそれで。無ければ BOM を見て、UTF-8 で読めなければ cp932）。
pub(super) fn decode(data: &[u8], cp: &Value) -> R<String> {
    if truthy(cp)? {
        let name = codec(cp)?;
        let data = if name == "utf-8" { data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(data) } else { data };
        return decode_as(name, data);
    }
    if let Some(rest) = data.strip_prefix(b"\xef\xbb\xbf") {
        return decode_as("utf-8", rest);
    }
    if let Some(rest) = data.strip_prefix(b"\xff\xfe") {
        return decode_as("utf-16-le", rest);
    }
    if let Some(rest) = data.strip_prefix(b"\xfe\xff") {
        return decode_as("utf-16-be", rest);
    }
    match std::str::from_utf8(data) {
        Ok(s) => Ok(s.to_string()),
        Err(_) => decode_as("cp932", data),
    }
}

/// str.encode(name)（書けない字がある場合は Python が落ちる）。決まらない物は Unsupported。
fn encode_as(name: &str, text: &str) -> R<Vec<u8>> {
    Ok(match name {
        "utf-8" => text.as_bytes().to_vec(),
        "utf-16-le" => text.encode_utf16().flat_map(u16::to_le_bytes).collect(),
        "utf-16-be" => text.encode_utf16().flat_map(u16::to_be_bytes).collect(),
        "utf-32-le" => text.chars().flat_map(|c| (c as u32).to_le_bytes()).collect(),
        // ASCII だけなら、どの文字コードでも同じバイト。それ以外は、書き方の対応が Python の物と同じと言えない
        "ascii" | "cp932" | "cp1252" | "euc_jp" | "iso2022_jp" if text.is_ascii() => text.as_bytes().to_vec(),
        _ => return unsupported(),
    })
}

/// base64.b64decode(s)（崩れていない文だけ。崩れた文は Python が文字を読み飛ばしたり落ちたりするので Unsupported）。
pub(super) fn b64decode(s: &str) -> R<Vec<u8>> {
    if !s.is_ascii() || !s.len().is_multiple_of(4) {
        return unsupported();
    }
    let pad = s.bytes().rev().take_while(|&b| b == b'=').count();
    if pad > 2 || s[..s.len() - pad].contains('=') {
        return unsupported();
    }
    let val = |b: u8| -> R<u32> {
        Ok(match b {
            b'A'..=b'Z' => u32::from(b - b'A'),
            b'a'..=b'z' => u32::from(b - b'a') + 26,
            b'0'..=b'9' => u32::from(b - b'0') + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return unsupported(),
        })
    };
    let body = &s.as_bytes()[..s.len() - pad];
    let mut out = Vec::with_capacity(body.len() / 4 * 3);
    for chunk in body.chunks(4) {
        let mut acc = 0u32;
        for &b in chunk {
            acc = (acc << 6) | val(b)?;
        }
        acc <<= 6 * (4 - chunk.len() as u32);
        let bytes = acc.to_be_bytes();
        out.extend_from_slice(&bytes[1..chunk.len()]);
    }
    Ok(out)
}

/// base64.b64encode(data).decode('ascii')（Text.From・Json など、バイナリを文字にするとき）。
pub(super) fn b64encode(data: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let n = chunk.iter().enumerate().fold(0u32, |acc, (i, &b)| acc | (u32::from(b) << (16 - 8 * i)));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ALPHABET[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// 呼ばれた値がバイナリならそのバイト列（null は None）。ほかの型は、Python では .data() が無くて落ちる。
fn binary_arg(v: &Value) -> R<Option<Rc<Vec<u8>>>> {
    match v {
        Value::Null => Ok(None),
        Value::Binary(b) => Ok(Some(b.data()?)),
        _ => unsupported(),
    }
}

fn binary(data: Vec<u8>) -> Value {
    Value::Binary(Rc::new(MBinary::from_data(data)))
}

pub(super) fn register(r: &mut Reg) {
    r.add(&["#binary"], 1, 1, |a| match force(&a[0])? {
        Value::Text(s) => Ok(binary(b64decode(&s)?)),
        Value::List(items) => {
            let mut out = Vec::with_capacity(items.len());
            for x in &items {
                // int(force(x))。数以外・範囲の外・小数の無限や NaN は Python が落ちる
                let n = match force(x)? {
                    Value::Int(i) => i,
                    Value::Float(f) if f.is_finite() => f.trunc() as i128,
                    Value::Bool(b) => i128::from(b),
                    _ => return unsupported(),
                };
                out.push(u8::try_from(n).map_err(|_| EvalErr::Unsupported)?);
            }
            Ok(binary(out))
        }
        _ => unsupported(),
    });
    r.add(&["Binary.FromText"], 1, 2, |a| match force(&a[0])? {
        Value::Null => Ok(Value::Null),
        Value::Text(s) => Ok(binary(b64decode(&s)?)),
        _ => unsupported(),
    });
    r.add(&["Binary.Length"], 1, 1, |a| Ok(binary_arg(&force(&a[0])?)?.map_or(Value::Null, |b| Value::Int(b.len() as i128))));
    r.add(&["Text.FromBinary"], 1, 2, |a| {
        let Some(b) = binary_arg(&force(&a[0])?)? else { return Ok(Value::Null) };
        Ok(Value::Text(decode(&b, &force(&a[1])?)?))
    });
    r.add(&["Text.ToBinary"], 1, 3, |a| {
        let text = txt(&force(&a[0])?, "")?.unwrap_or_default();
        Ok(binary(encode_as(codec(&force(&a[1])?)?, &text)?))
    });
    r.add(&["Lines.FromBinary"], 1, 4, |a| {
        let Some(b) = binary_arg(&force(&a[0])?)? else { return unsupported() }; // null.data() で Python が落ちる
        let text = decode(&b, &force(&a[3])?)?;
        Ok(Value::List(crate::applog::splitlines(&text).into_iter().map(|s| Value::Text(s.to_string())).collect()))
    });
}
