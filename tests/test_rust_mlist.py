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

 def keyed_calls(self):
  """鍵（同じかどうか）を使う関数。1 と 1.0・true と 1・"1"・null・入れ子・レコード（並びの違い）を混ぜる。"""
  L=['{}','{1}','{1,1.0,true,"1",null}','{1,2,2,3,3,3}','{"a","A","b","a"}','{{1},{1},{2}}','{[a=1,b=2],[b=2,a=1],[a=1]}','{null,null}','{1.5,1.5,2}','{true,1,false,0}',
     '{100000000000000000000,1e20}','{0,-0.0,0.0}','{"",null,""}','{{1,{2}},{1,{2}},{1,{3}}}','{1,2,3,4,5}']
  V=['null','1','1.0','true','"1"','"a"','"A"','{1}','[a=1,b=2]','[b=2,a=1]','0','-0.0','2','100000000000000000000','1e20','{}','1.5','"",','#nan']
  V=[v.rstrip(',') for v in V]
  C=['null','0','"x"','(x)=>x','Comparer.OrdinalIgnoreCase']
  out=[]
  for f in ('Distinct','IsDistinct'):
   out.append(f'List.{f}()')
   for x in L+['null','1','"abc"','{#nan}','{type number}','{(x)=>x}']:
    out.append(f'List.{f}({x})')
    for c in C:out.append(f'List.{f}({x}, {c})')
  for x,v in itertools.product(L+['null','"abc"'],V):
   out.append(f'List.Contains({x}, {v})')
   for f in ('PositionOf',):
    out.append(f'List.{f}({x}, {v})')
    for o in ('null','0','1','2','true','1.0','"x"'):out.append(f'List.{f}({x}, {v}, {o})')
  for x,y in itertools.product(L+['null','1'],L+['null','"a"']):
   for f in ('ContainsAny','ContainsAll','RemoveItems','RemoveMatchingItems','Difference','PositionOfAny'):out.append(f'List.{f}({x}, {y})')
   for o in ('null','1','2'):out.append(f'List.PositionOfAny({x}, {y}, {o})')
   out.append(f'List.Union({{{x},{y}}})');out.append(f'List.Intersect({{{x},{y}}})')
  for x,y,z in itertools.product(L[:8],L[:8],L[:8]):out.append(f'List.Union({{{x},{y},{z}}})');out.append(f'List.Intersect({{{x},{y},{z}}})')
  for f in ('Union','Intersect'):
   for x in ('{}','null','{1}','{{1,2},5}','{{1,2},null}','{{#nan}}'):out.append(f'List.{f}({x})')
   for c in C:out.append(f'List.{f}({{{{1,2}},{{2}}}}, {c})')
  for x,r in itertools.product(L,('{}','{{1,9}}','{{1,9},{2,8}}','{{"a","z"}}','{{1}}','{{}}','{1}','null','{{1,9},5}','{{null,0},{true,7}}','{{1.0,"one"}}','{{{1},"L"}}')):
   out.append(f'List.ReplaceMatchingItems({x}, {r})')
  for f in ('Contains','ContainsAny','ContainsAll','PositionOf','PositionOfAny','RemoveItems','Difference','Union','Intersect','Distinct'):
   out.append(f'List.{f}()')
  return out

 def test_keyed_functions_match_python(self):
  cs=self.keyed_calls();used=self.check(cs);self.assertGreater(used,len(cs)*0.7,f'{used}/{len(cs)}')

 def stats_calls(self):
  """合計・並べ替え・最大最小。数の並び（小数・大きな整数・無限大・NaN・負の 0）・字・真偽・混ぜた並びを総当たり。"""
  N=['{}','{1}','{1,2,3}','{1,null,3}','{1.5,2.5}','{0.1,0.2,0.3}','{1e16,1,-1e16}','{1e308,1e308}','{1e308,1e308,-1e308}','{#infinity,1}','{#infinity,-#infinity}','{#nan,1}','{-0.0,0}','{0.1,0.1,0.1,0.1,0.1,0.1,0.1,0.1,0.1,0.1}',
     '{100000000000000000000,1}','{100000000000000000000,1.5}','{9007199254740993,1.0}','{3,1,2}','{2,2,1,1}','{5,4,3,2,1}','{1,1.0,2}','{1e-300,1e-300,1e300}','{null}','{1,2,3,4}','{1.5,2.5,3.5,4.5}',
     '{#nan,-#infinity}','{-#infinity,#nan}','{#nan,-#infinity,#nan}','{1,1.0}','{1.0,1}','{0,-0.0}','{-0.0,0}','{2,2.0,1,1.0}','{1.5,1.5,1}','{-1,-2,-3}','{1e22,1e22,1}','{0.5,0.5,1e17,-1e17}','{7,7,7}']
  T=['{"b","a","c"}','{"a","a"}','{"éa","ea","Ea"}','{"b","a","B"}','{"日本","日"}','{true,false,true}','{true,true}','{1,"a"}','{1,true}','{"a",null,"b"}','{{1},{2}}','{[a=1],[a=2]}','{type number}','{{}}']
  out=[]
  for f in ('Sum','Product','Average','Median','Mode','StandardDeviation','Max','Min'):
   out.append(f'List.{f}()')
   for x in N+T+['null','1','"abc"']:
    out.append(f'List.{f}({x})')
    if f in ('Sum','Product','Average','Median','Mode'):out.append(f'List.{f}({x}, 0)')
  for f in ('Max','Min'):
   for x in N[:12]+T[:6]+['{}']:
    for d in ('null','0','"d"'):out.append(f'List.{f}({x}, {d})')
    for c in ('null','0','(x)=>x','(a,b)=>a-b','Comparer.OrdinalIgnoreCase'):out.append(f'List.{f}({x}, null, {c})')
  for f in ('MaxN','MinN'):
   for x in N+T[:6]:
    for c in ('null','0','1','2','3','-1','10','(x)=>x>1','(x)=>true','(x)=>false','"2"','1.5'):out.append(f'List.{f}({x}, {c})')
    out.append(f'List.{f}({x}, 2, (a,b)=>a-b)')
  for x in N+T:
   out.append(f'List.Sort({x})')
   for c in ('null','0','1','2','-1','1.0','true','"x"','Order.Ascending','Order.Descending','(x)=>-x','(x)=>x','(x)=>null','(x)=>"k"','{(x)=>-x}','{(x)=>-x, 1}','{(x)=>-x, Order.Descending}','{(x)=>x, 0}','{(x)=>x,1.5}','{}','{1}','{(x)=>x,"a"}','5'):
    out.append(f'List.Sort({x}, {c})')
  out.append('List.Sort()');out.append('List.Sort({1}, 2, 3)')
  return out

 def test_stats_and_sort_functions_match_python(self):
  cs=[c for c in self.stats_calls() if '(a,b)' not in c];used=self.check(cs);self.assertGreater(used,len(cs)*0.6,f'{used}/{len(cs)}')

 def test_fsum_random_matches_python(self):
  """正確な和（math.fsum）の手順が、半端を何段もまたぐ丸めでも Python と同じ。桁の大きく違う数を混ぜた並びを乱数で作る（種は固定）。"""
  import random
  r=random.Random(20261203);out=[]
  for _ in range(600):
   n=r.randint(2,12)
   xs=[r.choice([1,-1])*r.random()*10**r.randint(-20,20) for _ in range(n)]
   if r.random()<0.3:xs+= [-x for x in xs[:n//2]]   # 打ち消し合う並び
   r.shuffle(xs)
   lit='{'+','.join(repr(x) for x in xs)+'}'
   out+=[f'List.Sum({lit})',f'List.Average({lit})',f'List.StandardDeviation({lit})',f'List.Product({lit})']
  used=self.check(out);self.assertGreater(used,len(out)*0.9,f'{used}/{len(out)}')

 def test_comparers_with_two_params_go_to_python(self):
  rs,_=self.both(['List.Sort({3,1,2}, (a,b)=>a-b)','List.Max({3,1,2}, null, (a,b)=>a-b)','List.Min({3,1,2}, null, (x)=>-x)','List.Max({3,1,2}, null, Comparer.Ordinal)'])
  self.assertEqual(rs,[{'unsupported':True}]*4)

 def test_the_names_are_ported(self):
  rs,_=self.both(['List.Count({1,2})','List.Reverse({1,2})','List.Single({1})'])
  self.assertNotIn({'unsupported':True},rs)


if __name__=='__main__':unittest.main()
