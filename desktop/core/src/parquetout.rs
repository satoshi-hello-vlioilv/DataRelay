//! Parquet で書き出す（export.rs の形式の 1 つ。Python は pyarrow を持たないので、書けるのは Rust だけ）。
//!
//! 列の型は他の形式（SQLite3・EXCEL）と同じ決め方に従う（読取マスタで決めた型）。
//!   text → 文字（UTF8）／ integer → 64 ビット整数／ numeric・real → 倍精度小数
//!   date → 日付（DATE）／ datetime → 日時（マイクロ秒・時刻帯なし）
//! 空欄は、型を決めた列では未入力（NULL）、文字の列では空文字（SQLite3 と同じ）。
//! 型を決めた列に、その型で読めない値が 1 つでもあれば、その列だけ文字のまま書く
//! （SQLite3 の列親和性・EXCEL の「読めなければ文字のセル」と同じ向き。値を黙って落とさない）。
//! Parquet は 1 ファイル 1 表なので、表の名前（table）は使わない。作成日時・RNE・件数は、ファイルの付帯情報に入れる
//! （SQLite3 の `_更新情報` に当たる）。
use crate::export::{parse_stamp, py_float_ok, ExportErr};
use crate::pyish;
use chrono::{NaiveDate, NaiveDateTime};
use parquet::basic::{Compression, ConvertedType, LogicalType, Repetition, TimeUnit, TimestampType, Type as Phys};
use parquet::data_type::{ByteArray, ByteArrayType, DoubleType, Int32Type, Int64Type};
use parquet::file::metadata::KeyValue;
use parquet::file::properties::WriterProperties;
use parquet::file::reader::{FileReader, SerializedFileReader};
use parquet::file::writer::SerializedFileWriter;
use parquet::schema::types::Type;
use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

/// 1 つの行グループに入れる行の数（読み手が少しずつ読めるように区切る）
const ROW_GROUP: usize = 100_000;

/// 列の中身（None は未入力）。
enum Col {
    Text(Vec<Vec<u8>>),
    Int(Vec<Option<i64>>),
    Real(Vec<Option<f64>>),
    Date(Vec<Option<i32>>),
    Stamp(Vec<Option<i64>>),
}

fn pq(e: parquet::errors::ParquetError) -> ExportErr {
    ExportErr::Fail(format!("Parquet出力失敗: {e}"))
}

fn unix_epoch() -> NaiveDate {
    NaiveDate::from_ymd_opt(1970, 1, 1).unwrap_or_default()
}

/// 日付（YYYY-MM-DD）。EXCEL と同じく、読めなければ先頭の 10 文字で読み直す。
fn parse_date(s: &str) -> Option<NaiveDateTime> {
    if let Ok(Some(d)) = parse_stamp(s, false) {
        return Some(d);
    }
    let head: String = s.chars().take(10).collect();
    parse_stamp(&head, false).ok().flatten()
}

fn parse_datetime(s: &str) -> Option<NaiveDateTime> {
    if let Ok(Some(d)) = parse_stamp(s, true) {
        return Some(d);
    }
    parse_date(s)
}

/// 型を決めた列を、その型で読む。読めない値があれば None（呼ぶ側が文字の列にする）。
fn typed_column(kind: &str, body: &[Vec<String>], c: usize) -> Option<Col> {
    let cells = || body.iter().map(|r| pyish::strip(r.get(c).map_or("", |s| s.as_str())));
    match kind {
        "integer" => cells()
            .map(|s| if s.is_empty() { Some(None) } else { s.parse::<i64>().ok().map(Some) })
            .collect::<Option<Vec<_>>>()
            .map(Col::Int),
        "numeric" | "real" => cells()
            .map(|s| {
                if s.is_empty() {
                    return Some(None);
                }
                // inf・nan は数として持たない（読み手によって扱いが分かれる）
                if !py_float_ok(s).unwrap_or(false) {
                    return None;
                }
                s.parse::<f64>().ok().filter(|v| v.is_finite()).map(Some)
            })
            .collect::<Option<Vec<_>>>()
            .map(Col::Real),
        "date" => cells()
            .map(|s| if s.is_empty() { Some(None) } else { parse_date(s).map(|d| Some((d.date() - unix_epoch()).num_days() as i32)) })
            .collect::<Option<Vec<_>>>()
            .map(Col::Date),
        "datetime" => cells()
            .map(|s| if s.is_empty() { Some(None) } else { parse_datetime(s).map(|d| Some(d.and_utc().timestamp_micros())) })
            .collect::<Option<Vec<_>>>()
            .map(Col::Stamp),
        _ => None,
    }
}

fn build_columns(body: &[Vec<String>], kinds: &[&str], n: usize) -> Vec<Col> {
    (0..n)
        .map(|c| {
            let kind = kinds.get(c).copied().unwrap_or("text");
            typed_column(kind, body, c)
                .unwrap_or_else(|| Col::Text(body.iter().map(|r| r.get(c).map_or(Vec::new(), |s| s.clone().into_bytes())).collect()))
        })
        .collect()
}

fn field(name: &str, col: &Col) -> Result<Arc<Type>, ExportErr> {
    let b = match col {
        Col::Text(_) => Type::primitive_type_builder(name, Phys::BYTE_ARRAY)
            .with_repetition(Repetition::OPTIONAL)
            .with_converted_type(ConvertedType::UTF8)
            .with_logical_type(Some(LogicalType::String)),
        Col::Int(_) => Type::primitive_type_builder(name, Phys::INT64).with_repetition(Repetition::OPTIONAL),
        Col::Real(_) => Type::primitive_type_builder(name, Phys::DOUBLE).with_repetition(Repetition::OPTIONAL),
        Col::Date(_) => Type::primitive_type_builder(name, Phys::INT32)
            .with_repetition(Repetition::OPTIONAL)
            .with_converted_type(ConvertedType::DATE)
            .with_logical_type(Some(LogicalType::Date)),
        Col::Stamp(_) => Type::primitive_type_builder(name, Phys::INT64)
            .with_repetition(Repetition::OPTIONAL)
            .with_converted_type(ConvertedType::TIMESTAMP_MICROS)
            .with_logical_type(Some(LogicalType::Timestamp(TimestampType { is_adjusted_to_u_t_c: false, unit: TimeUnit::MICROS }))),
    };
    b.build().map(Arc::new).map_err(pq)
}

/// 値の列と、未入力でない印（定義レベル）に分ける。
fn present<T: Clone>(v: &[Option<T>]) -> (Vec<T>, Vec<i16>) {
    (v.iter().flatten().cloned().collect(), v.iter().map(|x| i16::from(x.is_some())).collect())
}

/// 見出しと本体を、Parquet のファイルにする。→ 書いた本体の行数
pub fn write_parquet(
    dst: &Path,
    rne: &str,
    created_at: &str,
    headers: &[String],
    body: &[Vec<String>],
    kinds: &[&str],
) -> Result<usize, ExportErr> {
    let mut seen = HashSet::new();
    for h in headers {
        if h.is_empty() {
            return Err(ExportErr::Fail("Parquetは、見出しが空の列を持てません。見出しを付けてください".into()));
        }
        if !seen.insert(h.as_str()) {
            return Err(ExportErr::Fail(format!("Parquetは、同じ名前の列を持てません: {h}")));
        }
    }
    let cols = build_columns(body, kinds, headers.len());
    let fields = headers.iter().zip(&cols).map(|(h, c)| field(h, c)).collect::<Result<Vec<_>, _>>()?;
    let schema = Arc::new(Type::group_type_builder("schema").with_fields(fields).build().map_err(pq)?);
    let meta = vec![
        KeyValue::new("datarelay.created_at".to_string(), created_at.to_string()),
        KeyValue::new("datarelay.rne".to_string(), rne.to_string()),
        KeyValue::new("datarelay.rows".to_string(), body.len().to_string()),
    ];
    let props = Arc::new(
        WriterProperties::builder()
            .set_compression(Compression::SNAPPY)
            .set_created_by("DataRelay".to_string())
            .set_key_value_metadata(Some(meta))
            .build(),
    );
    let file = std::fs::File::create(dst).map_err(|e| ExportErr::Fail(e.to_string()))?;
    let mut w = SerializedFileWriter::new(file, schema, props).map_err(pq)?;
    let mut start = 0;
    while start < body.len() {
        let end = (start + ROW_GROUP).min(body.len());
        let mut rg = w.next_row_group().map_err(pq)?;
        for col in &cols {
            let mut cw = rg.next_column().map_err(pq)?.ok_or_else(|| ExportErr::Fail("Parquet出力失敗: 列の数が合いません".into()))?;
            match col {
                Col::Text(v) => {
                    let vals: Vec<ByteArray> = v[start..end].iter().map(|b| ByteArray::from(b.clone())).collect();
                    cw.typed::<ByteArrayType>().write_batch(&vals, Some(&vec![1i16; vals.len()]), None).map_err(pq)?;
                }
                Col::Int(v) => {
                    let (vals, def) = present(&v[start..end]);
                    cw.typed::<Int64Type>().write_batch(&vals, Some(&def), None).map_err(pq)?;
                }
                Col::Real(v) => {
                    let (vals, def) = present(&v[start..end]);
                    cw.typed::<DoubleType>().write_batch(&vals, Some(&def), None).map_err(pq)?;
                }
                Col::Date(v) => {
                    let (vals, def) = present(&v[start..end]);
                    cw.typed::<Int32Type>().write_batch(&vals, Some(&def), None).map_err(pq)?;
                }
                Col::Stamp(v) => {
                    let (vals, def) = present(&v[start..end]);
                    cw.typed::<Int64Type>().write_batch(&vals, Some(&def), None).map_err(pq)?;
                }
            }
            cw.close().map_err(pq)?;
        }
        rg.close().map_err(pq)?;
        start = end;
    }
    w.close().map_err(pq)?;
    Ok(body.len())
}

/// 書いたファイルを開き直して、行の数と列の数を確かめる（verify_xlsx_direct に当たる）。
pub fn verify_parquet(dst: &Path, rows: usize, columns: usize) -> Result<(), ExportErr> {
    let f = std::fs::File::open(dst).map_err(|e| ExportErr::Fail(e.to_string()))?;
    let r = SerializedFileReader::new(f).map_err(pq)?;
    let m = r.metadata().file_metadata();
    if m.num_rows() != rows as i64 {
        return Err(ExportErr::Fail(format!("Parquet書込み件数不一致 expected={rows} actual={}", m.num_rows())));
    }
    if m.schema_descr().num_columns() != columns {
        return Err(ExportErr::Fail(format!("Parquet列数検査失敗 expected={columns} actual={}", m.schema_descr().num_columns())));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use parquet::record::Field;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    fn read_all(p: &Path) -> Vec<Vec<(String, Field)>> {
        let r = SerializedFileReader::new(std::fs::File::open(p).unwrap()).unwrap();
        r.get_row_iter(None).unwrap().map(|row| row.unwrap().into_columns()).collect()
    }

    fn tmp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("dr-pq-{}-{name}", std::process::id()));
        let _ = std::fs::remove_file(&d);
        d
    }

    #[test]
    fn types_nulls_and_fallback() {
        let p = tmp("types");
        let headers = s(&["品番", "数量", "単価", "日付", "日時", "混在"]);
        let body = vec![
            s(&["A001", "12", "1.5", "2026-08-14", "2026-08-14 09:30:00", "7"]),
            s(&["", "", "", "", "", "x"]),
            s(&["日本語", "-3", "1e2", "2026-08-15", "2026-08-15", "8"]),
        ];
        let kinds = ["text", "integer", "numeric", "date", "datetime", "integer"];
        assert_eq!(write_parquet(&p, "A.RNE", "2026-12-16T00:00:00", &headers, &body, &kinds).unwrap(), 3);
        verify_parquet(&p, 3, 6).unwrap();
        let rows = read_all(&p);
        assert_eq!(rows.len(), 3);
        let get = |r: usize, c: usize| rows[r][c].1.clone();
        assert_eq!(get(0, 0), Field::Str("A001".into()));
        assert_eq!(get(1, 0), Field::Str(String::new()));
        assert_eq!(get(2, 0), Field::Str("日本語".into()));
        assert_eq!(get(0, 1), Field::Long(12));
        assert_eq!(get(1, 1), Field::Null);
        assert_eq!(get(2, 1), Field::Long(-3));
        assert_eq!(get(0, 2), Field::Double(1.5));
        assert_eq!(get(2, 2), Field::Double(100.0));
        // 2026-08-14 = 1970-01-01 から 20679 日
        assert_eq!(get(0, 3), Field::Date(20679));
        assert_eq!(get(1, 3), Field::Null);
        assert_eq!(get(0, 4), Field::TimestampMicros((20679 * 86400 + 9 * 3600 + 30 * 60) * 1_000_000));
        assert_eq!(get(2, 4), Field::TimestampMicros(20680 * 86400 * 1_000_000));
        // 「x」を含む整数の列は、列ごと文字（値を落とさない）
        assert_eq!(get(0, 5), Field::Str("7".into()));
        assert_eq!(get(1, 5), Field::Str("x".into()));
        let r = SerializedFileReader::new(std::fs::File::open(&p).unwrap()).unwrap();
        let kv = r.metadata().file_metadata().key_value_metadata().unwrap();
        assert!(kv.iter().any(|k| k.key == "datarelay.rne" && k.value.as_deref() == Some("A.RNE")));
        assert!(kv.iter().any(|k| k.key == "datarelay.rows" && k.value.as_deref() == Some("3")));
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn empty_body_and_row_groups() {
        let p = tmp("empty");
        write_parquet(&p, "A", "t", &s(&["a"]), &[], &["text"]).unwrap();
        verify_parquet(&p, 0, 1).unwrap();
        assert!(std::fs::metadata(&p).unwrap().len() > 0);
        let body: Vec<Vec<String>> = (0..ROW_GROUP + 5).map(|i| vec![i.to_string()]).collect();
        write_parquet(&p, "A", "t", &s(&["n"]), &body, &["integer"]).unwrap();
        verify_parquet(&p, ROW_GROUP + 5, 1).unwrap();
        let r = SerializedFileReader::new(std::fs::File::open(&p).unwrap()).unwrap();
        assert_eq!(r.metadata().num_row_groups(), 2);
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn rejects_bad_headers() {
        let p = tmp("bad");
        let e = write_parquet(&p, "A", "t", &s(&["a", "a"]), &[], &["text", "text"]).unwrap_err();
        assert!(matches!(e, ExportErr::Fail(m) if m.contains("同じ名前")));
        let e = write_parquet(&p, "A", "t", &s(&[""]), &[], &["text"]).unwrap_err();
        assert!(matches!(e, ExportErr::Fail(m) if m.contains("空")));
    }
}
