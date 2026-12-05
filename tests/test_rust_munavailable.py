"""M の「このアプリでは使えない口」（desktop/core/src/mlang/unavailable.rs・段 6-32）が、Python（lib/navi_msource.py の _unsupported）と同じか。

Web.Contents・Sql.Database・Oracle.Database・Pdf.Tables など 29 の名前を、いろいろな呼び方（引数なし・1〜12 個・13 個以上・誤りの引数・関数として渡す・
try で受ける・名前だけを書く）で呼び、答え（誤りの文・理由・詳細）が Python と一字ずつ同じか。引数は求めない（引数の誤りより先に使えないことを言う）。
実行: python -m unittest tests.test_rust_munavailable -v
"""
import sys,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path.insert(0,str(ROOT/'tests'))
import test_rust_meval as me  # noqa: E402

NAMES=['Web.Contents','Web.Page','Web.BrowserContents','OData.Feed','SharePoint.Files','SharePoint.Contents','SharePoint.Tables','Sql.Database','Sql.Databases',
       'Oracle.Database','Odbc.DataSource','Odbc.Query','OleDb.DataSource','OleDb.Query','Access.Database','AnalysisServices.Database','PowerBI.Dataflows',
       'Exchange.Contents','ActiveDirectory.Domains','Salesforce.Data','Pdf.Tables','Xml.Tables','Xml.Document','Hdfs.Files','AzureStorage.Blobs',
       'Python.Execute','R.Execute','Html.Table','Parquet.Document']
ARGS=['','1','"x"','null','1/0','error "e"','#table({"a"},{{1}})','{1,2}','[a=1]','each _','(x) => x']


class MUnavailableTest(unittest.TestCase):
 setUpClass=classmethod(me.MEvalTest.setUpClass.__func__)
 both=me.MEvalTest.both
 check=me.MEvalTest.check

 def calls(self):
  out=[]
  for n in NAMES:
   out.append(n)                                                      # 名前だけ（関数の値）
   out.append(f'try {n}() otherwise "x"');out.append(f'try {n}("a") catch (e) => e[Message]')
   out.append(f'{n}()');out.append(f'{n}(error "e", error "f")')
   for a in ARGS[1:]:out.append(f'{n}({a})')
   for k in (2,3,5,12):out.append(f'{n}({",".join(["1"]*k)})')       # 12 個まで受ける
   out.append(f'{n}({",".join(["1"]*13)})')                           # 13 個は多すぎる
   out.append(f'List.Transform({{1,2}}, each {n}(_))');out.append(f'Function.Invoke({n}, {{1}})')
   out.append(f'Value.Is({n}, type function)');out.append(f'Record.Field([f={n}], "f")')
   out.append(f'let f = {n} in try f(1) otherwise "no"')
  return out

 def test_unavailable_calls_match_python(self):
  cs=self.calls();used=self.check(cs);self.assertGreater(used,len(cs)*0.9,f'{used}/{len(cs)}')

 def test_names_are_ported(self):
  rs,_=self.both([f'{n}()' for n in NAMES])
  self.assertNotIn({'unsupported':True},rs)
  self.assertEqual(len(rs),29)


if __name__=='__main__':
 unittest.main()
