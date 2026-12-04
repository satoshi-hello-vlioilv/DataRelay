"""Table.TransformColumnTypes（desktop/core/src/mlang/table.rs・convert.rs・段 6-22）が、Python（lib/navi_mlib.py・lib/navi_mconv.py の converter）と同じか。

列の型（text・number・Int64・Currency・date・datetime・time・duration・logical・any・record など）と、いろいろな値の列（文・数・真偽・日付・期間・null・誤りのセル・
リスト・レコード）、文化圏の指定（名前・[Culture=…, MissingField=…]）、列の指定の形（1 組・複数・無い列）を総当たりに呼び、表（型・セル・セルの誤り）を Python と比べる。
実行: python -m unittest tests.test_rust_mtypes -v
"""
import itertools,sys,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path.insert(0,str(ROOT/'tests'))
import test_rust_meval as me  # noqa: E402

TYPES=['type text','type number','Int64.Type','Int32.Type','Int16.Type','Int8.Type','Byte.Type','Currency.Type','Percentage.Type','Number.Type','type date','type datetime','type datetimezone','type time','type duration',
       'type logical','type any','type anynonnull','type null','type nullable text','type nullable number','type nullable date','type record','type list','type table','type function','type binary','type type','Text.Type','Date.Type','Logical.Type','Duration.Type','Time.Type','DateTime.Type','Any.Type','Double.Type','Single.Type','Decimal.Type']
# 値の列（1 つでも Rust が再現できない値があれば、表ごと Unsupported になるので、安全な物と危ない物を分ける）
SAFE=['"123"','"1,234.5"','"1.234,5"','"12.5"','"-3"','"+4"','"1e3"','"  7 "','"abc"','""','" "','"0"','"1.5e-3"','"٣"','"１２３"','"12%"','"5‰"','"¥1,000"','"$1,000.50"','"(5)"','"1 000"',
      '"2024-01-02"','"1/2/2024"','"2024年1月2日"','"3:04"','"午後3時4分"','"2024-01-02 03:04:05"','"10月1日"','"1.02:03:04"','"-1:02"','"1:02:03.5"','"99:99"',
      '"true"','"TRUE"','"Yes"','"no"','"False"','"y"','"1"','1','0','-1','2','12345','1234567890123','100','true','false','null','#date(2026,1,2)','#datetime(2026,1,2,3,4,5)','#datetimezone(2026,1,2,3,4,5,9,0)','#time(3,4,5)',
      '#duration(1,2,3,4)','#duration(0,0,0,0)','error "boom"','{1,2}','[a=1]','{}','[]','type number','Text.Upper']
RISKY=['1.5','0.5','-2.5','1e300','45000','45000.5','-1e10','#nan','#infinity','12345678901234567890','1e15','0.1','2.675','99999.99995','1e-7','1.00005','-0.00005']
CULTS=['null','"de-DE"','"en-US"','"fr-FR"','"ja-JP"','"xx"','""','[Culture="de-DE"]','[Culture="en-US"]','[Culture=null]','[]','1']


class MTypesTest(unittest.TestCase):
 setUpClass=classmethod(me.MEvalTest.setUpClass.__func__)
 both=me.MEvalTest.both
 check=me.MEvalTest.check

 @staticmethod
 def tb(vals,cols='{"a"}'):return '#table('+cols+',{'+','.join('{'+v+'}' for v in vals)+'})'

 def calls(self):
  out=[]
  safe=self.tb(SAFE)
  for ty in TYPES:out.append(f'Table.TransformColumnTypes({safe},{{{{"a",{ty}}}}})')
  for ty,c in itertools.product(TYPES[:20],CULTS):out.append(f'Table.TransformColumnTypes({safe},{{{{"a",{ty}}}}},{c})')
  for ty,v in itertools.product(TYPES[:27],SAFE+RISKY):out.append(f'Table.TransformColumnTypes({self.tb([v])},{{{{"a",{ty}}}}})')
  for ty,v,c in itertools.product(['type number','Int64.Type','Currency.Type','type date','type text','type logical'],SAFE[:50]+RISKY,['"de-DE"','[Culture="fr-FR"]']):out.append(f'Table.TransformColumnTypes({self.tb([v])},{{{{"a",{ty}}}}},{c})')
  # 列の指定の形・無い列・複数の列
  t2='#table({"a","b","c"},{{"1","2024-01-02","x"},{"2","bad",null},{null,"2024-02-03","z"}})'
  out+=[f'Table.TransformColumnTypes({t2},{{"a",Int64.Type}})',f'Table.TransformColumnTypes({t2},{{{{"a",Int64.Type}},{{"b",type date}},{{"c",type text}}}})',
        f'Table.TransformColumnTypes({t2},{{{{"a",Int64.Type}},{{"z",type date}}}})',f'Table.TransformColumnTypes({t2},{{{{"a",Int64.Type}},{{"z",type date}}}},[MissingField=MissingField.Ignore])',
        f'Table.TransformColumnTypes({t2},{{{{"a",Int64.Type}},{{"z",type date}}}},[MissingField=MissingField.UseNull])',f'Table.TransformColumnTypes({t2},{{{{"z",type date}}}},[MissingField=MissingField.Error])',
        f'Table.TransformColumnTypes({t2},{{{{"a",Int64.Type}},{{"z",type date}}}},[MissingField=null,Culture="de-DE"])',f'Table.TransformColumnTypes({t2},{{{{"a",Int64.Type}},{{"z",type date}}}},[MissingField="x"])',
        f'Table.TransformColumnTypes({t2},{{{{"b",type date}}}},[Culture="en-GB"])',f'Table.TransformColumnTypes({t2},{{{{"a",1}}}})',f'Table.TransformColumnTypes({t2},{{{{"a"}}}})',f'Table.TransformColumnTypes({t2},{{"a"}})',
        f'Table.TransformColumnTypes({t2},{{}})',f'Table.TransformColumnTypes({t2},{{{{"a",null}}}})',f'Table.TransformColumnTypes({t2},{{{{1,type text}}}})',f'Table.TransformColumnTypes({t2},{{{{null,type text}}}})',
        f'Table.TransformColumnTypes({t2},{{{{{{1}},type text}}}})',f'Table.TransformColumnTypes({t2},null)',f'Table.TransformColumnTypes({t2},1)',f'Table.TransformColumnTypes(1,{{{{"a",type text}}}})',f'Table.TransformColumnTypes({t2})',
        f'Table.TransformColumnTypes({t2},{{{{"a",type text}}}},null,1)',f'Table.TransformColumnTypes({t2},{{{{"a",type number}},{{"a",type text}}}})',f'Table.TransformColumnTypes({t2},{{{{"a",type number}}}},[Culture=error "c"])',
        f'Table.TransformColumnTypes(#table({{"a"}},{{}}),{{{{"a",type number}}}})',f'Table.TransformColumnTypes(#table({{"a"}},{{}}),{{{{"a",1}}}})',f'Table.TransformColumnTypes(#table({{}},{{}}),{{{{"a",type number}}}})',
        f'Table.TransformColumnTypes(#table({{"a"}},{{{{"1"}},{{error "e"}}}}),{{{{"a",type number}}}})',f'Table.TransformColumnTypes(Table.TransformColumnTypes({t2},{{{{"a",Int64.Type}}}}),{{{{"a",type text}}}})',
        f'Table.RemoveRowsWithErrors(Table.TransformColumnTypes({t2},{{{{"b",type date}}}}))',f'Table.RowCount(Table.TransformColumnTypes({t2},{{{{"b",type date}}}}))',
        f'Table.TransformColumnTypes({t2},{{{{"a",type number}},{{"b",type date}},{{"c",type logical}}}},"fr-FR")']
  return out

 def test_transform_column_types_match_python(self):
  cs=self.calls();used=self.check(cs);self.assertGreater(used,len(cs)*0.55,f'{used}/{len(cs)}')

 def test_names_are_ported(self):
  rs,_=self.both(['Table.TransformColumnTypes(#table({"a"},{{"1"}}),{{"a",Int64.Type}})','Table.TransformColumnTypes(#table({"a"},{{"2024-01-02"}}),{{"a",type date}})'])
  self.assertNotIn({'unsupported':True},rs)

 def test_unreproducible_cells_go_to_python(self):
  rs,_=self.both(['Table.TransformColumnTypes(#table({"a"},{{45000.5}}),{{"a",type date}})','Table.TransformColumnTypes(#table({"a"},{{"٣"}}),{{"a",type date}})',
                  'Table.TransformColumnTypes(#table({"a"},{{{1}}}),{{{"a",{1}}}})'])
  self.assertEqual(rs[0],{'unsupported':True});self.assertEqual(rs[1],{'unsupported':True})


if __name__=='__main__':unittest.main()
