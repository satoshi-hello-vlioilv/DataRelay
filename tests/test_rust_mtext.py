"""M の標準の関数のうち文字（Text.*。desktop/core/src/mlang/text.rs・段 6-7）が、Python（lib/navi_mlib.py）と同じか。

移した関数を、字（空・日本語・全角・大文字小文字の特殊な字・改行・タブ）と、字でない値（null・数・真偽・リスト・レコード・型・関数）の総当たりで呼び、
結果と誤り（文・理由）を Python と比べる。引数の数が合わない呼び方も含める。Rust が扱わない入力（比べ方が関数の物・読めない字の int()）は、
突き合わせから除く（Rust は Unsupported を返し、Python へ回る）。評価の枠組みは test_rust_meval のものを借りる。
実行: python -m unittest tests.test_rust_mtext -v
"""
import itertools,sys,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path.insert(0,str(ROOT/'tests'))
import test_rust_meval as me  # noqa: E402

TEXTS=['""','"a"','"abc"','"Hello World"','"  pad  "','"ÀÉ ß ǆ ΑΣ"','"a,b,,c"','"x-y_z"','"日本語テキスト"','"line1#(lf)line2"','"tab#(tab)x"','"ǅ ǈ"','"İstanbul"',
       '"１２３ abc"','"a b  c"','"ΑΣ ΑΣΑ"','"aaa"','"ab1ab2"','"#(cr)#(lf)x#(0007)y"','"😀a😀"']
OTHER=['null','true','0','1','-1','2','3','1.5','-2.5','#nan','#infinity','100000000000000000000','{1}','{"a","b"}','{"a",1}','[a=1]','type number','(x)=>x']
INTS=['null','0','1','2','3','-1','-2','5','100','1.5','2.9','-1.5','"2"','true','#nan','#infinity','100000000000000000000']
CHARS=['null','""','"a"','"ab "','"aeiou"','{"a","b"}','{"a",1}','{"1","2"}','{1,2}','{null,true}','5','{}']
SUBS=['null','""','"a"','"b"','"ab"','"l"','"o w"',' "ΑΣ"','"日本"','"x"','"-"','","','1']


class MTextTest(unittest.TestCase):
 setUpClass=classmethod(me.MEvalTest.setUpClass.__func__)
 both=me.MEvalTest.both
 check=me.MEvalTest.check

 def calls(self):
  out=[]
  one=['Length','Upper','Lower','Proper','Trim','TrimStart','TrimEnd','Clean','Reverse','ToList']
  for f in one:
   out.append(f'Text.{f}()');out.append(f'Text.{f}("a", "b", "c")')
   for x in TEXTS+OTHER:out.append(f'Text.{f}({x})')
  for f in ('Upper','Lower','Proper'):
   for x in TEXTS[:6]:out.append(f'Text.{f}({x}, "de-DE")')
  for f in ('Trim','TrimStart','TrimEnd'):
   for x in TEXTS:
    for c in CHARS:out.append(f'Text.{f}({x}, {c})')
  for f in ('Contains','StartsWith','EndsWith'):
   for x,s in itertools.product(TEXTS[:14]+['null','1'],SUBS):
    out.append(f'Text.{f}({x}, {s})')
   for c in ('null','0','"x"','(x)=>x'):out.append(f'Text.{f}("Hello", "he", {c})')
  for f in ('Start','End'):
   for x,n in itertools.product(TEXTS[:12]+['null','5'],INTS):out.append(f'Text.{f}({x}, {n})')
  for x,s in itertools.product(TEXTS[:10]+['null'],INTS):
   out.append(f'Text.Middle({x}, {s})');out.append(f'Text.Range({x}, {s})');out.append(f'Text.At({x}, {s})')
   for c in ('null','0','1','2','-1','100','"x"'):out.append(f'Text.Middle({x}, {s}, {c})');out.append(f'Text.Range({x}, {s}, {c})')
  for x in TEXTS[:8]+['null','1']:
   for o,n in itertools.product(SUBS[:10]+['"x"'],SUBS[:10]):
    out.append(f'Text.Replace({x}, {o}, {n})')
  for x,o,c in itertools.product(TEXTS[:8]+['null'],('0','1','2','-1','100','null','"x"'),('0','1','2','-1','3','null')):
   out.append(f'Text.RemoveRange({x}, {o}, {c})')
   for n in ('""','"ZZ"','null','5','0','false'):out.append(f'Text.ReplaceRange({x}, {o}, {c}, {n})')
  for x,o in itertools.product(TEXTS[:8]+['null'],('0','1','2','-1','100','null')):
   for n in ('""','"ZZ"','null','5','0'):out.append(f'Text.Insert({x}, {o}, {n})')
  for f in ('Remove','Select'):
   for x,c in itertools.product(TEXTS[:12]+['null','5'],CHARS):out.append(f'Text.{f}({x}, {c})')
  for x,s in itertools.product(TEXTS+['null','5'],SUBS+['{","}']):out.append(f'Text.Split({x}, {s})')
  for x,s in itertools.product(TEXTS+['null','5'],SUBS+['0','false','{}','{","}']):out.append(f'Text.SplitAny({x}, {s})')
  for x in ('{"a","b"}','{"a",null,"b"}','{}','{"a",1}','{1}','null','"ab"','{{"a"}}','{"a","b"}'):
   for s in ('null','""','", "','"-"','0','5','true'):out.append(f'Text.Combine({x}, {s})')
  out.append('Text.Combine()')
  for f in ('PadStart','PadEnd'):
   for x,n in itertools.product(TEXTS[:8]+['null','5'],INTS):
    out.append(f'Text.{f}({x}, {n})')
    for c in ('null','"0"','"ab"','""','5','0','"日"'):out.append(f'Text.{f}({x}, 6, {c})')
  out.append('Text.PadStart("a", 100000001)');out.append('Text.PadEnd("a", 100000000000)')
  for x,n in itertools.product(TEXTS[:8]+['null','5'],('0','1','2','3','-1','null','1.5','"2"','100','100000000000000000000')):out.append(f'Text.Repeat({x}, {n})')
  for x,s in itertools.product(TEXTS[:14]+['null','1'],SUBS):
   out.append(f'Text.PositionOf({x}, {s})')
   for o in ('null','0','1','2','3','true','1.0','"x"'):out.append(f'Text.PositionOf({x}, {s}, {o})')
  out.append('Text.PositionOf("abc", "b", 0, (x)=>x)');out.append('Text.PositionOf("abc", "b", 0, null)')
  for x,c in itertools.product(TEXTS[:12]+['null','5'],CHARS):
   out.append(f'Text.PositionOfAny({x}, {c})')
   for o in ('null','1','2'):out.append(f'Text.PositionOfAny({x}, {c}, {o})')
  idx=['null','0','1','2','3','-1','-5','{0}','{1}','{0,1}','{1,1}','{2,1}','{0,0}','{}','{0,true}','"x"','1.5','{1.5}']
  dels=['"a"','"ab"','""','"l"','","','"x"','null','5']
  for f in ('BeforeDelimiter','AfterDelimiter'):
   for x,d in itertools.product(TEXTS[:15]+['null','5'],dels):
    out.append(f'Text.{f}({x}, {d})')
    for i in idx:out.append(f'Text.{f}({x}, {d}, {i})')
  for x,s,e in itertools.product(TEXTS[:10]+['null'],dels[:5],dels[:5]):
   out.append(f'Text.BetweenDelimiters({x}, {s}, {e})')
   for i in ('0','1','{0,1}','-1','{}'):
    for j in ('null','0','1','{1,1}'):out.append(f'Text.BetweenDelimiters({x}, {s}, {e}, {i}, {j})')
  return out

 def test_text_functions_match_python(self):
  cs=self.calls();used=self.check(cs);self.assertGreater(used,len(cs)*0.8,f'{used}/{len(cs)}')

 def test_the_names_are_ported(self):
  rs,_=self.both(['Text.Upper("a")','Text.Length("日本")','Text.PositionOf("abc","c")'])
  self.assertNotIn({'unsupported':True},rs)


if __name__=='__main__':unittest.main()
