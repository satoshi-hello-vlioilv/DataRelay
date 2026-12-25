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
pub(crate) enum Col {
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
pub(crate) fn typed_column(kind: &str, body: &[Vec<String>], c: usize) -> Option<Col> {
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

// ==== 読み手（データビューワー・viewer.rs が使う） ============================
// 書き手と同じ crate・同じ機能（snappy のみ・Arrow なし）の行の読み手だけを使う。依存は増やさない。
// 先頭から数行だけ読む（行グループを順に開き、足りたら止める）。大きなファイルを丸ごとは読まない。
// 読めない型（桁固定の小数・入れ子・バイト列など）は、列ごと壊さず、その値を文字で示す。

/// 読んだ表（値はすべて文字。未入力は空）。
pub struct Table {
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
    /// ファイルの付帯情報にある全体の行数
    pub total: usize,
}

fn epoch_days_text(days: i64) -> String {
    i32::try_from(days)
        .ok()
        .and_then(|d| unix_epoch().checked_add_signed(chrono::Duration::days(i64::from(d))))
        .map_or_else(|| days.to_string(), |d| d.format("%Y-%m-%d").to_string())
}

fn micros_text(us: i64) -> String {
    match chrono::DateTime::from_timestamp_micros(us) {
        Some(t) => {
            let t = t.naive_utc();
            if us.rem_euclid(1_000_000) == 0 {
                t.format("%Y-%m-%d %H:%M:%S").to_string()
            } else {
                t.format("%Y-%m-%d %H:%M:%S%.6f").to_string()
            }
        }
        None => us.to_string(),
    }
}

fn clock_text(micros_of_day: i64) -> String {
    let s = micros_of_day.div_euclid(1_000_000);
    let us = micros_of_day.rem_euclid(1_000_000);
    let base = format!("{:02}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60);
    if us == 0 {
        base
    } else {
        format!("{base}.{us:06}")
    }
}

fn float_text(v: f64) -> String {
    match serde_json::Number::from_f64(v) {
        Some(n) => pyish::py_str(&serde_json::Value::Number(n)),
        None if v.is_nan() => "nan".into(),
        None if v > 0.0 => "inf".into(),
        None => "-inf".into(),
    }
}

/// 1 つの値を、画面に出す文字にする。
fn field_text(f: &parquet::record::Field) -> String {
    use parquet::record::Field as F;
    match f {
        F::Null => String::new(),
        F::Str(s) => s.clone(),
        F::Bool(b) => b.to_string(),
        F::Byte(v) => v.to_string(),
        F::Short(v) => v.to_string(),
        F::Int(v) => v.to_string(),
        F::Long(v) => v.to_string(),
        F::UByte(v) => v.to_string(),
        F::UShort(v) => v.to_string(),
        F::UInt(v) => v.to_string(),
        F::ULong(v) => v.to_string(),
        F::Float(v) => float_text(v.to_string().parse::<f64>().unwrap_or(f64::from(*v))),
        F::Double(v) => float_text(*v),
        F::Date(d) => epoch_days_text(i64::from(*d)),
        F::TimestampMicros(us) => micros_text(*us),
        F::TimestampMillis(ms) => micros_text(ms.saturating_mul(1000)),
        F::TimeMicros(us) => clock_text(*us),
        F::TimeMillis(ms) => clock_text(i64::from(*ms) * 1000),
        F::Bytes(b) => match std::str::from_utf8(b.data()) {
            Ok(s) => s.to_string(),
            Err(_) => b.data().iter().fold(String::from("0x"), |a, x| a + &format!("{x:02x}")),
        },
        // 小数（桁固定）・入れ子（構造・配列・対応表）は、crate の文字の形で示す
        other => other.to_string(),
    }
}

/// 読めなかった理由を、画面に出す文にする。snappy 以外で圧縮された物（他のツールが書いた物）は、読み手が持っていない機能なので、その旨を言う。
fn read_fail(e: &parquet::errors::ParquetError) -> String {
    let m = e.to_string();
    if m.contains("Disabled feature") {
        return "この Parquet は snappy 以外（gzip・zstd など）で圧縮されているため、このアプリでは読めません。snappy か圧縮なしで書き直してください".into();
    }
    format!("Parquet を読めません: {m}")
}

/// 先頭から読む。`rows_for(列数)` は、その列数のとき何行まで読むか（呼ぶ側の上限）。
pub fn read_table(path: &Path, rows_for: &dyn Fn(usize) -> usize) -> Result<Table, String> {
    let f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let r = SerializedFileReader::new(f).map_err(|e| format!("Parquet を開けません: {e}"))?;
    let meta = r.metadata().file_metadata();
    let headers: Vec<String> = meta.schema().get_fields().iter().map(|c| c.name().to_string()).collect();
    let total = usize::try_from(meta.num_rows()).unwrap_or(0);
    let take = rows_for(headers.len());
    let mut rows = Vec::new();
    if take > 0 && total > 0 {
        let it = r.get_row_iter(None).map_err(|e| read_fail(&e))?;
        for row in it.take(take) {
            let row = row.map_err(|e| read_fail(&e))?;
            rows.push(row.get_column_iter().map(|(_, v)| field_text(v)).collect());
        }
    }
    Ok(Table { headers, rows, total })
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

    // ==== 読み手（read_table）。実際に write_parquet で書いた物を読み戻す ====

    fn read(p: &Path, n: usize) -> Table {
        read_table(p, &|_| n).unwrap()
    }

    #[test]
    fn reader_round_trips_each_type() {
        let p = tmp("rt-types");
        let headers = s(&["品番", "数量", "単価", "日付", "日時", "混在"]);
        let body = vec![
            s(&["A001", "12", "1.5", "2026-08-14", "2026-08-14 09:30:00", "7"]),
            s(&["", "", "", "", "", "x"]),
            s(&["日本語", "-3", "1e2", "2026-08-15", "2026-08-15", "8"]),
            s(&["", "9007199254740993", "0.1", "1969-12-31", "1969-12-31 23:59:59", ""]),
        ];
        let kinds = ["text", "integer", "numeric", "date", "datetime", "integer"];
        write_parquet(&p, "A.RNE", "2026-12-16T00:00:00", &headers, &body, &kinds).unwrap();
        let t = read(&p, 100);
        assert_eq!(t.headers, headers);
        assert_eq!(t.total, 4);
        assert_eq!(
            t.rows,
            vec![
                s(&["A001", "12", "1.5", "2026-08-14", "2026-08-14 09:30:00", "7"]),
                // 未入力（NULL）は空。文字の列の空文字も空
                s(&["", "", "", "", "", "x"]),
                s(&["日本語", "-3", "100.0", "2026-08-15", "2026-08-15 00:00:00", "8"]),
                // 2^53 を超える整数を丸めない／1970 年より前も読める
                s(&["", "9007199254740993", "0.1", "1969-12-31", "1969-12-31 23:59:59", ""]),
            ]
        );
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn reader_empty_file_and_limit_and_row_groups() {
        let p = tmp("rt-empty");
        write_parquet(&p, "A", "t", &s(&["a", "b"]), &[], &["text", "integer"]).unwrap();
        let t = read(&p, 10);
        assert_eq!((t.headers, t.rows.len(), t.total), (s(&["a", "b"]), 0, 0));
        // 行グループをまたぐ（ROW_GROUP + 5 行）。先頭だけ読んでも、全体の行数は付帯情報から分かる
        let body: Vec<Vec<String>> = (0..ROW_GROUP + 5).map(|i| vec![i.to_string()]).collect();
        write_parquet(&p, "A", "t", &s(&["n"]), &body, &["integer"]).unwrap();
        let all = read(&p, usize::MAX);
        assert_eq!((all.rows.len(), all.total), (ROW_GROUP + 5, ROW_GROUP + 5));
        assert_eq!(all.rows[ROW_GROUP], s(&[&ROW_GROUP.to_string()]));
        assert_eq!(all.rows[ROW_GROUP + 4], s(&[&(ROW_GROUP + 4).to_string()]));
        let head = read(&p, 3);
        assert_eq!((head.rows, head.total), (vec![s(&["0"]), s(&["1"]), s(&["2"])], ROW_GROUP + 5));
        // 上限は列数から決まる（呼ぶ側の closure）
        let by_cols = read_table(&p, &|cols| cols * 2).unwrap();
        assert_eq!(by_cols.rows.len(), 2);
        assert_eq!(read(&p, 0).rows.len(), 0);
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn reader_shows_unreadable_types_as_text() {
        // 桁固定の小数・バイト列（UTF-8 でない物）・真偽・実数 32 ビットは、列ごと壊さず文字で示す
        let p = tmp("rt-odd");
        let schema = Arc::new(
            Type::group_type_builder("schema")
                .with_fields(vec![
                    Arc::new(
                        Type::primitive_type_builder("金額", Phys::INT32)
                            .with_repetition(Repetition::OPTIONAL)
                            .with_converted_type(ConvertedType::DECIMAL)
                            .with_precision(9)
                            .with_scale(2)
                            .build()
                            .unwrap(),
                    ),
                    Arc::new(Type::primitive_type_builder("生", Phys::BYTE_ARRAY).with_repetition(Repetition::OPTIONAL).build().unwrap()),
                    Arc::new(Type::primitive_type_builder("可", Phys::BOOLEAN).with_repetition(Repetition::OPTIONAL).build().unwrap()),
                    Arc::new(Type::primitive_type_builder("小", Phys::FLOAT).with_repetition(Repetition::OPTIONAL).build().unwrap()),
                ])
                .build()
                .unwrap(),
        );
        let mut w =
            SerializedFileWriter::new(std::fs::File::create(&p).unwrap(), schema, Arc::new(WriterProperties::builder().build())).unwrap();
        let mut rg = w.next_row_group().unwrap();
        let mut c = rg.next_column().unwrap().unwrap();
        c.typed::<Int32Type>().write_batch(&[12345, -5], Some(&[1, 0, 1]), None).unwrap();
        c.close().unwrap();
        let mut c = rg.next_column().unwrap().unwrap();
        c.typed::<ByteArrayType>()
            .write_batch(&[ByteArray::from(vec![0xffu8, 0x00, 0x7f]), ByteArray::from("abc".as_bytes().to_vec())], Some(&[1, 1, 0]), None)
            .unwrap();
        c.close().unwrap();
        let mut c = rg.next_column().unwrap().unwrap();
        c.typed::<parquet::data_type::BoolType>().write_batch(&[true, false], Some(&[1, 1, 0]), None).unwrap();
        c.close().unwrap();
        let mut c = rg.next_column().unwrap().unwrap();
        c.typed::<parquet::data_type::FloatType>().write_batch(&[0.1f32, 3.0], Some(&[1, 0, 1]), None).unwrap();
        c.close().unwrap();
        rg.close().unwrap();
        w.close().unwrap();
        let t = read(&p, 10);
        assert_eq!(t.headers, s(&["金額", "生", "可", "小"]));
        assert_eq!(t.rows[0], s(&["123.45", "0xff007f", "true", "0.1"]));
        assert_eq!(t.rows[1], s(&["", "abc", "false", ""]));
        assert_eq!(t.rows[2], s(&["-0.05", "", "", "3.0"]));
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn reader_refuses_non_parquet_with_a_reason() {
        let p = tmp("rt-bad");
        std::fs::write(&p, b"a,b\n1,2\n").unwrap();
        let e = read_table(&p, &|_| 10).err().unwrap();
        assert!(e.contains("Parquet を開けません"), "{e}");
        let e = read_table(&tmp("rt-missing"), &|_| 10).err().unwrap();
        assert!(!e.is_empty());
        let _ = std::fs::remove_file(&p);
    }

    // ==== 他のツール（pyarrow）が書いた Parquet を読む。tests/fixtures/parquet/ は pyarrow 26 で書いた物 ====

    fn fixture(name: &str) -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/parquet").join(name)
    }

    #[test]
    fn reads_a_file_written_by_pyarrow() {
        // 行グループ 2 つ（2 行と 1 行）・snappy。小数・日時・時刻・配列・構造・符号なし 64 ビットを含む
        let t = read_table(&fixture("pyarrow_types.parquet"), &|_| 10).unwrap();
        assert_eq!(t.total, 3);
        assert_eq!(t.headers.len(), 15);
        assert_eq!(t.rows[0][5], "日本語");
        assert_eq!(t.rows[0][6], "0xff00"); // UTF-8 でないバイト列は 16 進
        assert_eq!(t.rows[1][6], "abc");
        assert_eq!(t.rows[0][7], "2026-08-14");
        assert_eq!(t.rows[2][7], "1969-12-31");
        assert_eq!(t.rows[0][8], "2026-08-14 09:30:00.123000"); // ミリ秒の日時
        assert_eq!(t.rows[0][9], "2026-08-14 09:30:00"); // 時刻帯つきは UTC の時刻
        assert_eq!(t.rows[0][10], "09:30:05");
        assert_eq!(t.rows[0][11], "123.45"); // 桁固定の小数
        assert_eq!(t.rows[2][11], "-0.05");
        assert_eq!(t.rows[0][12], "[1, 2]"); // 入れ子は crate の文字の形
        assert_eq!(t.rows[0][14], "9223372036854775813"); // 2^63 を超える符号なし整数
        assert_eq!(t.rows[1][0..1], ["".to_string()]); // 未入力は空
        assert_eq!(read_table(&fixture("pyarrow_types.parquet"), &|_| 2).unwrap().rows.len(), 2);
    }

    #[test]
    fn other_compressions_say_why_they_cannot_be_read() {
        for n in ["pyarrow_gzip.parquet", "pyarrow_zstd.parquet"] {
            let e = read_table(&fixture(n), &|_| 10).err().unwrap();
            assert!(e.contains("snappy 以外"), "{n}: {e}");
        }
    }
}
