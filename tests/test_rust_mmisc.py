"""M の小さな関数（desktop/core/src/mlang/misc.rs・段 6-23）が、Python（lib/navi_mlib.py）と同じか。

Record.ToTable・Record.FromTable・Lines.FromText・Lines.ToText・Character.FromNumber・ToNumber・Logical.From・List.Dates 系・Text.Format・
そのまま返す物（Table.Buffer など）を、いろいろな値（範囲の端・型違い・誤りのセル・文化圏）で総当たりに呼び、答え（値・誤りの文）を Python と比べる。
実行: python -m unittest tests.test_rust_mmisc -v
"""
import itertools,sys,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path.insert(0,str(ROOT/'tests'))
import test_rust_meval as me  # noqa: E402

VALS=['null','true','false','0','1','-1','2.5','"a"','""','"Yes"','"no"','"TRUE"','" true "','#nan','#infinity','{1,2}','{}','[a=1]','[]','#date(2026,1,2)','#duration(1,0,0,0)','#time(1,2,3)','type number','Text.Upper','error "x"']
RECS=['[]','[a=1]','[a=1,b="x",c=null]','[a=1/0]','[a=error "e"]','[b=2,a=1]','[#"a b"=1]','[a={1,2},b=[c=1]]','[a=#date(2026,1,2)]','[a=1,a=2]']
TBLS=['#table({"Name","Value"},{{"a",1},{"b",2}})','#table({"Name","Value"},{})','#table({"Value","Name"},{{1,"a"}})','#table({"Name"},{{"a"}})','#table({"Name","Value"},{{"a",1},{"a",2}})','#table({"Name","Value"},{{1,2}})',
      '#table({"Name","Value"},{{"a",error "e"}})','#table({"Name","Value","X"},{{"x",{1},3}})','#table({"Name","Value"},{{null,1}})','#table({"Name","Value"},{{"a",1/0}})','#table({"name","value"},{{"a",1}})']
LINES=['""','"a"','"a\\nb"','"a\\r\\nb\\r\\n"','"a\\rb"','"a\\n\\nb"','"\\n"','"a\\u000bb\\u000cc"','"a\\u0085b"','"a\\u2028b\\u2029c"','"a\\u001cb\\u001d\\u001e"','" a "','null','1','true','{"a"}']


class MMiscTest(unittest.TestCase):
 setUpClass=classmethod(me.MEvalTest.setUpClass.__func__)
 both=me.MEvalTest.both
 check=me.MEvalTest.check

 def calls(self):
  out=[]
  for r in RECS+VALS:out.append(f'Record.ToTable({r})')
  for t in TBLS+VALS:out.append(f'Record.FromTable({t})')
  for r in RECS:out.append(f'Record.FromTable(Record.ToTable({r}))=Record.FromTable(Record.ToTable({r}))');out.append(f'Table.RowCount(Record.ToTable({r}))')
  for l in LINES:
   out.append(f'Lines.FromText({l})');out.append(f'Lines.FromText({l},QuoteStyle.None,true)')
  for l in LINES:out.append(f'Lines.ToText(Lines.FromText({l}))')
  for l,s in itertools.product(['{}','{"a","b"}','{1,2.5,true,null}','{"a"}','{{1}}','{[a=1]}','{#date(2026,1,2)}','{"a",error "e"}','null','"a"','1'],['null','","','""','"\\r\\n"','1','true','{1}']):out.append(f'Lines.ToText({l},{s})')
  for n in ['null','65','0','1','127','128','255','0x41' if False else '66','12354','65535','65536','128512','1114111','1114112','-1','55296','57343','55295','57344','2147483647','2147483648','-2147483649','65.9','"65"','"x"','true','false','#nan','#infinity','1e30','{1}','[a=1]','""']:out.append(f'Character.FromNumber({n})')
  for c in ['null','"a"','"あ"','"😀"','""','"ab"','"abc"','"\\n"','1','true','{1}','#nan']:out.append(f'Character.ToNumber({c})')
  for v in VALS+['"  YES "','"No"','"false "','"0"','0.0','1e-300','-0.0']:out.append(f'Logical.From({v})');out.append(f'Logical.From({v},"ja-JP")')
  starts=['#date(2026,1,31)','#date(9999,12,31)','#date(1,1,1)','#datetime(2026,1,2,3,4,5)','#datetimezone(2026,1,2,3,4,5,9,0)','#time(23,0,0)','#time(0,0,0)','#duration(1,0,0,0)','null','1','"a"','true','{1}']
  steps=['#duration(1,0,0,0)','#duration(0,1,0,0)','#duration(0,0,0,1)','#duration(-1,0,0,0)','#duration(0,0,0,0)','#duration(30,12,0,0)','#duration(400000,0,0,0)','1','null','"x"','#time(1,0,0)']
  for f,s,st,c in itertools.product(['List.Dates','List.DateTimes','List.Durations','List.Times'][:2],starts,steps,['0','1','3','-1','5']):out.append(f'{f}({s},{c},{st})')
  for s,st in itertools.product(starts,steps[:7]):
   for c in ['2.5','"3"','null','true','#nan']:out.append(f'List.Dates({s},{c},{st})')
  out+=['List.Times(#time(23,0,0),30,#duration(0,0,30,0))','List.Durations(#duration(0,1,0,0),4,#duration(0,0,15,0))','List.Dates(#date(2026,1,1),3,#duration(1,0,0,0))=List.Dates(#date(2026,1,1),3,#duration(1,0,0,0))',
        'List.Dates(#date(2026,1,1),3)','List.Dates(#date(2026,1,1),3,#duration(1,0,0,0),1)','List.Count(List.Dates(#date(2026,1,1),400,#duration(1,0,0,0)))','List.Last(List.Dates(#date(2026,1,1),400,#duration(1,0,0,0)))']
  fmts=['""','"a"','"#{0}"','"#{1}"','"#{0}-#{1}"','"#{0}#{0}"','"#{2}"','"#{-1}"','"##{0}"','"#{"','"#{}"','"#{a}"','"#[a]"','"#[a]-#[b]"','"#[]"','"#[ a ]"','"#[0]"','"#[-1]"','"#[ 1 ]"','"#[1_0]"','"#[+1]"','"#[x]"','"#[a"','"#[a]]"','"#{0}#[a]"','"# {0}"','"#(0)"','"#{00}"','"#{99999999999999999999}"','"#[a b]"','"#[9223372036854775807]"','"#[9223372036854775808]"','"#[-9223372036854775808]"','"#[-9223372036854775809]"','"#[é]"','"日本#{0}語"','null','1','true','{"a"}']
  argss=['{"x","y"}','{1,2.5,true}','{null}','{}','{#date(2026,1,2),#duration(1,0,0,0)}','[a="A",b=2]','[a=null]','[]','[0="z"]','{{1}}','{[a=1]}','{error "e"}','"abc"','1','null','[a=1/0]']
  for f,a in itertools.product(fmts,argss):out.append(f'Text.Format({f},{a})')
  for f,c in itertools.product(['"#{0}"','"#[a]"'],['null','"de-DE"','"en-US"','[Culture="fr-FR"]','1','{}']):out.append(f'Text.Format({f},{{1234.5}},{c})');out.append(f'Text.Format({f},[a=1234.5],{c})');out.append(f'Text.Format({f},{{#date(2026,1,2)}},{c})')
  out+=['Text.Format("x")','Text.Format("x",{},"ja-JP",1)','Text.Format("#{0}",{error "e"},error "c")','Text.Format("x",{},error "c")']
  for v in VALS+TBLS[:3]+RECS[:3]:
   for f in ['Table.Buffer','List.Buffer','Value.RemoveMetadata','Binary.Buffer','Table.StopFolding','Table.ConformToPageReader']:out.append(f'{f}({v})')
  out+=['Table.Buffer(#table({"a"},{{1}}),1)','Table.Buffer()','Value.RemoveMetadata(1,2,3)']
  return out

 def test_misc_functions_match_python(self):
  cs=self.calls();used=self.check(cs);self.assertGreater(used,len(cs)*0.55,f'{used}/{len(cs)}')

 def test_names_are_ported(self):
  rs,_=self.both(['Record.ToTable([a=1])','Lines.FromText("a#(lf)b")','Character.ToNumber("a")','List.Dates(#date(2026,1,1),2,#duration(1,0,0,0))','Text.Format("#{0}",{1})','Table.Buffer(#table({"a"},{{1}}))','Logical.From("yes")','List.Dates(null,0,"x")','List.Dates(1,0,1)','List.Dates(#date(2026,1,1),-3,null)'])
  self.assertNotIn({'unsupported':True},rs)

 def test_unreproducible_goes_to_python(self):
  rs,_=self.both(['List.Dates(#date(9999,12,31),2,#duration(1,0,0,0))','Character.FromNumber(55296)','Text.Format(null,{})','List.Dates(#date(2026,1,1),2,1)'])
  self.assertEqual(rs,[{'unsupported':True}]*4)


if __name__=='__main__':unittest.main()
