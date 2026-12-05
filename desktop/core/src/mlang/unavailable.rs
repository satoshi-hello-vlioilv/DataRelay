//! このアプリでは使えない口（lib/navi_msource.py の `_unsupported`）。ネットワーク・データベース・BI の口は持たないので、
//! 呼ぶと名前を挙げて断る。ファイルの場所から読む Folder.Files・File.Contents・Excel.Workbook・Csv.Document だけに対応している。

use super::library::Reg;
use super::value::{merr, R};

const NAMES: [&str; 29] = [
    "Web.Contents",
    "Web.Page",
    "Web.BrowserContents",
    "OData.Feed",
    "SharePoint.Files",
    "SharePoint.Contents",
    "SharePoint.Tables",
    "Sql.Database",
    "Sql.Databases",
    "Oracle.Database",
    "Odbc.DataSource",
    "Odbc.Query",
    "OleDb.DataSource",
    "OleDb.Query",
    "Access.Database",
    "AnalysisServices.Database",
    "PowerBI.Dataflows",
    "Exchange.Contents",
    "ActiveDirectory.Domains",
    "Salesforce.Data",
    "Pdf.Tables",
    "Xml.Tables",
    "Xml.Document",
    "Hdfs.Files",
    "AzureStorage.Blobs",
    "Python.Execute",
    "R.Execute",
    "Html.Table",
    "Parquet.Document",
];

const WHY: &str = "ファイルの場所から読む Folder.Files・File.Contents・Excel.Workbook・Csv.Document だけに対応しています";

pub(super) fn register(r: &mut Reg) {
    for name in NAMES {
        // 引数は求めない（Python の f(*args) と同じ。引数の誤りより先に、使えないことを言う）
        r.add(&[name], 0, 12, move |_| -> R<super::value::Value> {
            merr(format!("{name} はこのアプリでは使えません（{WHY}）。"))
        });
    }
}
