"""M の標準の関数のうちリスト（List.*。desktop/core/src/mlang/list.rs・段 6-8）が、Python（lib/navi_mlib.py）と同じか。

この回に移した物（鍵・並べ替え・合計・日付を使わない 34 個）を、リスト（空・数・字・入れ子・null 入り）と、そうでない値・関数・数の総当たりで呼び、
結果と誤り（文・理由）を Python と比べる。評価の枠組みは test_rust_meval のものを借りる。
実行: python -m unittest tests.test_rust_mlist -v
"""
import itertools,sys,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path.insert(0,str(ROOT/'tests'))
import test_rust_meval as me  # noqa: E402

LISTS=['{}','{1}','{1,2,3}','{1,null,3}','{"a","b","c"}','{1,{2,3}}','{true,false,null}','{3,1,2,1}','{1,2,3,4,5,6,7}','{true,true}','{false,true,1}','{[a=1],[a=2]}','{null}','{{1},{2,3},{}}']
OTHER=['null','1','"abc"','true','[a=1]','type number','(x)=>x','1.5']
INTS=['null','0','1','2','3','-1','-2','10','1.5','"2"','true','#nan','#infinity','100000000000000000000']
FUNCS=['(x)=>x','(x)=>x>1','(x)=>x=null','each _ > 1','(x)=>null','(x)=>"s"','(x)=>true','(x)=>false','(a,b)=>a+b','() => 1','(x,y,z)=>1','null','1','(x)=>x+1','(x)=>error "boom"']


class MListTest(unittest.TestCase):
 setUpClass=classmethod(me.MEvalTest.setUpClass.__func__)
 both=me.MEvalTest.both
 check=me.MEvalTest.check

 def calls(self):
  out=[]
  for f in ('Count','NonNullCount','IsEmpty','Reverse','Positions','RemoveNulls','Combine','Zip','Single','AnyTrue','AllTrue'):
   out.append(f'List.{f}()');out.append(f'List.{f}({{1}}, 2)')
   for x in LISTS+OTHER:out.append(f'List.{f}({x})')
  for f in ('First','Last','SingleOrDefault'):
   for x in LISTS+OTHER:
    out.append(f'List.{f}({x})')
    for d in ('null','0','"d"'):out.append(f'List.{f}({x}, {d})')
  for f in ('FirstN','LastN','Skip','RemoveFirstN','RemoveLastN'):
   for x in LISTS+OTHER[:3]:
    for n in INTS+FUNCS:out.append(f'List.{f}({x}, {n})')
    if f!='FirstN':out.append(f'List.{f}({x})')
  for x,o in itertools.product(LISTS+OTHER[:2],INTS):
   out.append(f'List.Range({x}, {o})')
   for c in ('null','0','1','2','-1','100'):out.append(f'List.Range({x}, {o}, {c})')
  for f in ('Select','Transform','MatchesAll','MatchesAny'):
   for x,g in itertools.product(LISTS+OTHER[:2],FUNCS):out.append(f'List.{f}({x}, {g})')
  for x,g in itertools.product(LISTS[:8],FUNCS):
   out.append(f'List.TransformMany({x}, (y)=>{{y, y}}, {g})');out.append(f'List.TransformMany({x}, {g}, (a,b)=>a)')
   out.append(f'List.Accumulate({x}, 0, {g})');out.append(f'List.ReplaceValue({x}, 1, 9, {g})')
  out.append('List.Accumulate({1,2,3}, 0, (a,b)=>a+b)');out.append('List.Accumulate({1,2,3}, "", (a,b)=>a&Text.From(b))')
  out.append('List.ReplaceValue({1,2,1}, 1, 9, (v,o,n)=>if v=o then n else v)')
  for init,cond,nxt,sel in (('()=>1','(x)=>x<5','(x)=>x+1','null'),('()=>1','(x)=>x<5','(x)=>x+1','(x)=>x*2'),('()=>0','(x)=>false','(x)=>x','null'),('()=>1','(x)=>1','(x)=>x','null'),
                            ('()=>1','(x)=>null','(x)=>x','null'),('1','(x)=>x<3','(x)=>x+1','null'),('()=>1','(x)=>x<3','(x)=>x+"a"','null')):
   out.append(f'List.Generate({init}, {cond}, {nxt}, {sel})')
  out.append('List.Generate()')
  for x,y in itertools.product(LISTS[:6]+['{{1},{2}}','{{1,2},{3}}','{{1},null}','{{1},5}']+OTHER[:3],('null','1')):
   out.append(f'List.Combine({x})')
  for s,c,i in itertools.product(('0','1','-3','1.5','2.5','null','"1"','"a"','true','100000000000000000000'),('0','1','3','5','-1','null','1.5','"2"','10000001','100000000000000000000'),('null','1','2','0.5','-1','0.1','"x"','#nan')):
   out.append(f'List.Numbers({s}, {c}, {i})')
  for x,i,c in itertools.product(LISTS[:9],('0','1','2','-1','100','null','1.5'),('null','0','1','2','-1','5')):
   out.append(f'List.RemoveRange({x}, {i}, {c})')
   for v in ('{}','{9}','{8,9}','null','5'):out.append(f'List.ReplaceRange({x}, {i}, {c}, {v})')
  for x,i,v in itertools.product(LISTS[:9],('0','1','2','-1','100','null'),('{}','{9}','{8,9}','null','5')):out.append(f'List.InsertRange({x}, {i}, {v})')
  for x,n in itertools.product(LISTS[:8]+OTHER[:2],('0','1','2','3','-1','null','1.5','100000000000000000000','10000001')):out.append(f'List.Repeat({x}, {n})')
  for x,n in itertools.product(LISTS[:9]+OTHER[:2],('0','1','2','3','5','-1','-3','null','1.5','"2"','#nan','100000000000000000000')):out.append(f'List.Split({x}, {n})')
  ints={'0':0,'1':1,'2':2,'3':3,'-1':-1,'1.5':1,'null':None}
  for x,c,r,o in itertools.product(LISTS[:9],('0','1','2','-1','null','1.5'),('null','0','1','2','-1','3'),('null','0','1','2','-1','1.5')):
   if ints[c] is not None and ints[r] is not None and ints[c]+ints[r]<=0:continue   # 進まずに繰り返す（Python は止まらない。Rust は Unsupported）
   out.append(f'List.Alternate({x}, {c}, {r}, {o})')
  out.append('List.Alternate({1,2,3}, 1)');out.append('List.Alternate({1,2,3,4,5}, 1, 1)')
  return out

 def test_list_functions_match_python(self):
  cs=self.calls();used=self.check(cs);self.assertGreater(used,len(cs)*0.8,f'{used}/{len(cs)}')

 def test_the_names_are_ported(self):
  rs,_=self.both(['List.Count({1,2})','List.Reverse({1,2})','List.Single({1})'])
  self.assertNotIn({'unsupported':True},rs)


if __name__=='__main__':unittest.main()
