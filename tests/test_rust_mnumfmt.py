"""M の数の書式（desktop/core/src/mlang/numfmt.rs・段 6-20）が、Python（lib/navi_mconv.py の format_number）と同じか。

Number.ToText・Text.From の数を、数（整数・小数・負・ゼロ・大きい・小さい・NaN・無限大）×書式（N2・F0・P1・D3・E3・X・C・0.00・#,##0・%・‰・';' の区切り・引用・逃がし）
×文化圏で総当たりに呼び、答え（文・誤りの文）を Python と比べる。有効桁 28 に収まらない物などは Rust は Unsupported（回す）。
実行: python -m unittest tests.test_rust_mnumfmt -v
"""
import itertools,sys,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path.insert(0,str(ROOT/'tests'))
import test_rust_meval as me  # noqa: E402

NUMS=['0','1','-1','2','12','123','1234','12345','1234567','-1234567','0.5','-0.5','1.5','2.5','-2.5','0.05','0.005','0.0005','0.125','0.375','1.005','2.675','1234.5678','-1234.5678','0.1','0.2','0.30000000000000004',
      '99.995','999.9995','0.999','9.995','1e5','1e15','1e16','1e17','1e21','1e22','1.5e-5','1e-5','1e-7','1e-10','123456789012345678','1e300','-1e300','5e-324','1.7976931348623157e308','0.0','-0.0',
      '#nan','#infinity','-#infinity','12345678901234567890','-12345678901234567890','9007199254740993','100','1000','999999','0.00001','123.456','-0.001','0.9999','45000.5','9.5e15','-9.5e15','9007199254740992.0','9007199254740991.5','4.5e15']
FMTS=['null','""','"N"','"N0"','"N1"','"N2"','"N3"','"n2"','"F"','"F0"','"F1"','"F2"','"F5"','"f2"','"P"','"P0"','"P1"','"p2"','"C"','"C0"','"C2"','"c1"','"D"','"D0"','"D3"','"D8"','"d5"','"E"','"E0"','"E2"','"E3"','"e1"','"X"','"X4"','"x"','"x6"','"G"','"G3"','"R"','"r"',
      '"N99"','"N28"','"F30"','"N123"','"Z2"','"NN"','"N2x"','"E10"','"F10"','"P10"',
      '"0"','"00"','"000"','"0.0"','"0.00"','"0.000"','"#"','"##"','"#.#"','"#.##"','"0.##"','"#.00"','".00"','".#"','"#,##0"','"#,##0.00"','"#,##0.###"','"#,###"','"0,000"','"0,0.0"','"#,"','"#,,"','"0.0,"','"0.0,,"','"#,#,#"','",0"',
      '"0%"','"0.0%"','"#%"','"0%%"','"0.00%"','"%0"','"0‰"','"0.0‰"','"0%‰"','"0;-0"','"0;(0)"','"0.00;(0.00)"','"0.00;(0.00);zero"','"0;;zero"','"#;#;#"','"0;0;0;0"','";"','";;"',
      '"\'abc\'0"','"0 \'units\'"','"\\"q\\"0.0"','"\\\\0"','"\\\\#0"','"0\\\\%"','"0\'%\'"','"\'0\'"','"\'x"','"x\'"','"abc"','"$0.00"','"¥#,##0"','"€ #,##0.00"','"0.0 x"','"-0"','"+0"','"(0)"','"0-0"','"0.0.0"','"00.00.00"','"#,##0.00;[Red]-#,##0.00"','"# ?/?"','"0.00E+00"','"0\\n0"','"日0月"','"0\\\n0"','"\\\n0"','"0\\"','"\\"']
CULTS=['null','"ja-JP"','"en-US"','"en-GB"','"de-DE"','"fr-FR"','"en"','"de"','"fr"','"xx"','""','1','0','true','[Culture="de-DE"]','[Culture=null]','"FR-fr"']


class MNumFmtTest(unittest.TestCase):
 setUpClass=classmethod(me.MEvalTest.setUpClass.__func__)
 both=me.MEvalTest.both
 check=me.MEvalTest.check

 def calls(self):
  out=[]
  for n,f in itertools.product(NUMS,FMTS):out.append(f'Number.ToText({n},{f})')
  for n,c in itertools.product(NUMS,CULTS):out.append(f'Text.From({n},{c})');out.append(f'Number.ToText({n},null,{c})')
  for n,c in itertools.product(NUMS[:30],CULTS):
   for f in ('"N2"','"C2"','"P1"','"E3"','"#,##0.00"','"0.0"'):out.append(f'Number.ToText({n},{f},{c})')
  for n in NUMS:out.append(f'Text.From({n})');out.append(f'Number.ToText({n})')
  for n,r in itertools.product(NUMS[:20],['[Format="N2"]','[Culture="de-DE"]','[Format="#,##0.00",Culture="fr-FR"]','[Format=null,Culture=null]','[]','[Format=1]','[Format="N2",Culture=""]','[Format="N2",Culture=0]']):
   out.append(f'Number.ToText({n},{r})');out.append(f'Number.ToText({n},{r},"en-US")');out.append(f'Number.ToText({n},{r},1)')
  for v in ['null','true','"x"','{1}','[a=1]','#date(2026,1,2)','#duration(1,0,0,0)']:
   out.append(f'Number.ToText({v})');out.append(f'Number.ToText({v},"N2")')
  out+=['Number.ToText()','Number.ToText(1,"N2","en-US",1)','Number.ToText(1,1)','Number.ToText(1,true)','Number.ToText(1,{1})','Number.ToText(error "x")','Number.ToText(1,error "f")','Number.ToText(1,null,error "c")',
        'Number.ToText(1,"N２")','Number.ToText(1,"N\\u0663")','Number.ToText(1,"0\\u0000")']
  # 3 桁区切り・桁の境
  for k in range(0,19):out.append(f'Number.ToText({10**k-1},"#,##0")');out.append(f'Number.ToText({10**k},"N0")');out.append(f'Number.ToText(-{10**k},"C0")')
  for k in range(0,12):out.append(f'Number.ToText({"0."+"0"*k+"5"},"F{k}")');out.append(f'Number.ToText({"0."+"0"*k+"5"},"0.{"0"*k}")')
  return out

 def test_formats_match_python(self):
  cs=self.calls();used=self.check(cs);self.assertGreater(used,len(cs)*0.6,f'{used}/{len(cs)}')

 def test_names_are_ported(self):
  rs,_=self.both(['Number.ToText(1234.5,"N2")','Text.From(0.5)','Text.From(12)','Number.ToText(null)'])
  self.assertNotIn({'unsupported':True},rs)

 def test_out_of_precision_goes_to_python(self):
  rs,_=self.both(['Number.ToText(1.5,"N99")','Number.ToText(1,"N２")','Number.ToText(1e300,"N2")','Number.ToText(1,1)'])
  self.assertEqual(rs,[{'unsupported':True}]*4)


if __name__=='__main__':unittest.main()
