"""M の数学関数・値と型の問い合わせ（desktop/core/src/mlang/mathfn.rs・values.rs・段 6-24）が、Python（lib/navi_mlib.py）と同じか。

Number.Sin・Cos・Tan・Atan・Exp・Ln・Log10・Log（C の libm。Python の math と同じ）、Value.Is・As・Type・Equals・NullableEquals・Compare・ReplaceType・Metadata・FromText、
Type.Is・TableColumn・ListItem・NonNullable、Error.Record、Diagnostics.Trace、Function.Invoke・InvokeAfter を、範囲の端・NaN・無限大・型違いで総当たりに呼び、
答え（値・誤りの文・種類）を Python と比べる。
実行: python -m unittest tests.test_rust_mvalues -v
"""
import itertools,sys,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path.insert(0,str(ROOT/'tests'))
import test_rust_meval as me  # noqa: E402

NUMS=['0','1','-1','2','3','10','100','-100','0.5','-0.5','1.5','2.5','0.1','1e-5','1e-300','5e-324','1e10','1e15','1e16','1e22','1e100','1e300','-1e300','1.7976931348623157e308','-1.7976931348623157e308','709','709.78','709.79','710','-745','-746','-1000',
      '#nan','#infinity','-#infinity','0.0','-0.0','12345678901234567890','-12345678901234567890','1e-310','3.141592653589793','1.5707963267948966','0.7853981633974483','6.283185307179586','2.718281828459045','1000000','123456.789','45','90','180','360','720']
BADNUM=['null','true','"x"','{1}','[a=1]','#date(2026,1,2)','#duration(1,0,0,0)','Text.Upper']
VALS=['null','true','false','0','1','-1','2.5','#nan','#infinity','"a"','""','"Zeta"','{1,2}','{}','[a=1]','[]','#date(2026,1,2)','#datetime(2026,1,2,3,4,5)','#datetimezone(2026,1,2,3,4,5,9,0)','#time(1,2,3)','#duration(1,0,0,0)',
      'type number','type text','Int64.Type','Text.Upper','#table({"a","b"},{{1,"x"}})','#table({"a"},{})','#table({},{})']
TYPES=['type any','type anynonnull','type null','type number','Int64.Type','Currency.Type','type text','type logical','type date','type datetime','type datetimezone','type time','type duration','type list','type record','type table','type function','type type',
       'type nullable number','type nullable text','type nullable any','type nullable null','type {number}','type [a=number]','type table [a=number,b=text]','type table [a=number]','type nullable Int64.Type','type binary','type none','type [a=number, ...]','type [...]','type table [a=number, ...]']
TEXTS=['"123"','"1,234.5"','"12.5"','"-3"','"abc"','""','"true"','"FALSE"','"True "','"2024-01-02"','"1/2/2024"','"3:04"','"10月1日"','"2024年1月2日 3時4分"','"yes"','" 5 "','"1e3"','"５"','"٣"','"12%"','"¥1,000"','null','1','"1.5.2"','"20240102"','"2024"','"2024-01"','"1/2"','"12"','"2024/1/2"']


class MValuesTest(unittest.TestCase):
 setUpClass=classmethod(me.MEvalTest.setUpClass.__func__)
 both=me.MEvalTest.both
 check=me.MEvalTest.check

 def calls(self):
  out=[]
  fns=['Number.Sin','Number.Cos','Number.Tan','Number.Atan','Number.Exp','Number.Ln','Number.Log10','Number.Log']
  for f,n in itertools.product(fns,NUMS+BADNUM):out.append(f'{f}({n})')
  for n,b in itertools.product(NUMS[:34]+['#nan','#infinity','-#infinity'],['null','2','10','0.5','1','0','-2','2.5','100','#nan','#infinity','1e300','true','"x"','{1}','0.1','1e-300']):out.append(f'Number.Log({n},{b})')
  out+=['Number.Sin()','Number.Sin(1,2)','Number.Log(1,2,3)','Number.Cos(error "x")']
  # 恒等式（丸めで 0 や 1 になる所）
  for k in range(-5,13):out+=[f'Number.Sin(Number.PI*{k}/6)',f'Number.Cos(Number.PI*{k}/6)',f'Number.Tan(Number.PI*{k}/8)']
  for k in range(1,60):out+=[f'Number.Ln({k})',f'Number.Log10({k})',f'Number.Log({k},10)',f'Number.Exp({k}/7)',f'Number.Atan({k}/9)']
  for v,t in itertools.product(VALS,TYPES):out.append(f'Value.Is({v},{t})');out.append(f'Value.As({v},{t})')
  for v in VALS:
   out.append(f'Value.Type({v})');out.append(f'Value.Metadata({v})');out.append(f'Value.Type(Value.Type({v}))')
  out+=['Value.Is(1,1)','Value.Is(1,null)','Value.As(1,"number")','Value.Is(1)','Value.Is(1,type number,3)','Value.Type()']
  for a,b in itertools.product(VALS,VALS):
   out.append(f'Value.Equals({a},{b})');out.append(f'Value.NullableEquals({a},{b})');out.append(f'Value.Compare({a},{b})')
  out+=['Value.Equals(1,1,Precision.Decimal)','Value.Compare(1,2,0)','Value.Equals(1)','Value.Compare(1,2,3,4)']
  tb='#table({"a","b"},{{1,"x"},{2,"y"}})'
  for v,t in itertools.product([tb,'#table({"a"},{{1}})','#table({},{})','{1}','1','null','"x"','[a=1]',tb+'{0}'],TYPES+['1','null','"x"']):out.append(f'Value.ReplaceType({v},{t})')
  out+=[f'Table.ColumnNames(Value.ReplaceType({tb},type table [x=number,y=text]))',f'Value.Type(Value.ReplaceType({tb},type table [x=number,y=text]))',f'Value.Type({tb})',f'Value.Type(Table.TransformColumnTypes({tb},{{{{"a",Int64.Type}}}}))']
  for t,c in itertools.product(['"ta"' if False else 'type table [a=number,b=text]','type table [a=number]','type table []','type table','type number','type [a=number]','type nullable table [a=number]','1','null','"x"'],['"a"','"b"','"A"','"B"','"c"','""','1','null','true','{1}','#nan','1.5','"é"']):out.append(f'Type.TableColumn({t},{c})')
  for a,b in itertools.product(TYPES+['1','null'],TYPES[:12]+['1','null','"x"']):out.append(f'Type.Is({a},{b})')
  for t in TYPES+['1','null','"x"','{1}']:out.append(f'Type.ListItem({t})');out.append(f'Type.NonNullable({t})');out.append(f'Type.ListItem(Type.NonNullable({t}))')
  for t in TEXTS:out.append(f'Value.FromText({t})');out.append(f'Value.FromText({t},"de-DE")');out.append(f'Value.FromText({t},"en-US")');out.append(f'Value.FromText({t},[Culture="fr-FR"])')
  for r,m,d in itertools.product(['"R"','null','1','"a b"'],['null','"msg"','1'],['null','[x=1]','"d"']):out.append(f'Error.Record({r},{m},{d})')
  out+=['Error.Record()','Error.Record("R")','Error.Record("R","m","d",1)','try error Error.Record("Boom","bang",[k=1]) otherwise "ng"','(try error Error.Record("Boom","bang",[k=1]))[Error][Reason]']
  for lv,msg,v,dl in itertools.product(['0','null','"x"'],['"m"','null'],['1','null','"a"','() => 5','() => error "e"','Text.Upper','each _','{1}'],['null','true','false','1','0','"x"','{}']):out.append(f'Diagnostics.Trace({lv},{msg},{v},{dl})')
  out+=['Diagnostics.Trace(0,"m",5)','Diagnostics.Trace(0,"m")','Diagnostics.Trace(0,"m",() => 7,true)']
  for f,a in itertools.product(['Text.Upper','(x) => x+1','() => 9','(x,y) => x+y','Number.Abs','1','null','"x"','each _ * 2','(x,optional y) => y'],['{}','{1}','{1,2}','{"a"}','{1,2,3}','null','1','"x"','{error "e"}','{null}','{{1}}']):out.append(f'Function.Invoke({f},{a})')
  for f,d in itertools.product(['() => 9','(x) => x','Text.Upper','1','null','() => error "e"','Number.Round'],['0','null','1','"x"','#duration(0,0,0,1)']):out.append(f'Function.InvokeAfter({f},{d})')
  return out

 def test_values_and_math_match_python(self):
  cs=self.calls();used=self.check(cs);self.assertGreater(used,len(cs)*0.6,f'{used}/{len(cs)}')

 def test_names_are_ported(self):
  rs,_=self.both(['Number.Sin(1)','Number.Log(8,2)','Value.Type(1)','Value.Is(1,type number)','Type.Is(type number,type any)','Error.Record("a")','Function.Invoke(Text.Upper,{"a"})','Value.FromText("12")'])
  self.assertNotIn({'unsupported':True},rs)

 def test_unreproducible_goes_to_python(self):
  rs,_=self.both(['Number.Log(2,1)','Number.Log(2,"x")','Value.Is(1,1)','Type.Is(1,type number)'])
  self.assertEqual(rs,[{'unsupported':True}]*4)


if __name__=='__main__':unittest.main()
