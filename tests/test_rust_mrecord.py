"""M の標準の関数のうちレコード（Record.*。desktop/core/src/mlang/record.rs・段 6-10）が、Python（lib/navi_mlib.py）と同じか。

移した関数を、レコード（空・入れ子・null・誤りのフィールド）、フィールド名の指定（字・リスト・数・null）、見つからないときの扱い、
並べ方・変え方の指定の総当たりで呼び、結果と誤り（文・理由・詳細）を Python と比べる。評価の枠組みは test_rust_meval のものを借りる。
実行: python -m unittest tests.test_rust_mrecord -v
"""
import itertools,sys,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path.insert(0,str(ROOT/'tests'))
import test_rust_meval as me  # noqa: E402

RECS=['[]','[a=1]','[a=1,b=2]','[a=1,b=2,c=3]','[c=3,b=2,a=1]','[a=[b=1]]','[a=null,b=true]','[a=1/0]','[x=error "boom", y=2]','[a="t",b={1,2}]','[a=1,a=2]','[#"a b"=1]','[日本=1]']
OTHER=['null','1','"abc"','{1}','type number','(x)=>x']
NAMES=['"a"','"b"','"z"','"a b"','"日本"','{"a"}','{"a","b"}','{"b","a"}','{}','null','{"a","a"}','{"z","a"}','{"a","z"}','5','{1}','{"a",1}','{null}','true','[a=1]','{"c","a"}','{"c","a","b"}']
MISS=['null','0','1','2','"x"','1.5']
RENAMES=['{"a","z"}','{{"a","z"},{"b","y"}}','{{"a","b"}}','{"a"}','{{"a"}}','{{"a","b","c"}}','null','{"a",5}','{{"a","z"},{"a","y"}}','{{"a","b"},{"b","a"}}','{{"q","r"}}','{}','"a"','{{"a","z"},5}','{{"b","c"},{"c","d"}}','{{1,2}}']
OPS=['{"a",(x)=>x+1}','{{"a",(x)=>x+1},{"b",(x)=>null}}','{"z",(x)=>x}','{{"z",(x)=>x}}','{"a"}','{}','{{"a",5}}','{"a",(x)=>error "boom"}','{{"a",(x)=>x},{"a",(x)=>x*10}}','{{"b",(x)=>x&"!"}}','{1,(x)=>x}','null','{{"a",(x)=>x+1,3}}','{{"a"}}']


class MRecordTest(unittest.TestCase):
 setUpClass=classmethod(me.MEvalTest.setUpClass.__func__)
 both=me.MEvalTest.both
 check=me.MEvalTest.check

 def calls(self):
  out=[]
  for f in ('FieldNames','FieldValues','ToList','FieldCount'):
   out.append(f'Record.{f}()');out.append(f'Record.{f}([], 1)')
   for x in RECS+OTHER:out.append(f'Record.{f}({x})')
  for x,n in itertools.product(RECS+OTHER,NAMES):
   out.append(f'Record.Field({x}, {n})');out.append(f'Record.HasFields({x}, {n})')
   out.append(f'Record.FieldOrDefault({x}, {n})')
   for d in ('null','0','"d"'):out.append(f'Record.FieldOrDefault({x}, {n}, {d})')
   if n=='[a=1]':continue   # レコードを名前にした結果は、突き合わせの枠が JSON にできない
   for v in ('1','null','[b=1]'):out.append(f'Record.AddField({x}, {n}, {v})')
   out.append(f'Record.AddField({x}, {n}, 9, true)')
   out.append(f'Record.SelectFields({x}, {n})');out.append(f'Record.RemoveFields({x}, {n})');out.append(f'Record.ReorderFields({x}, {n})')
   for m in MISS:
    out.append(f'Record.SelectFields({x}, {n}, {m})');out.append(f'Record.RemoveFields({x}, {n}, {m})')
  out.append('Record.FieldOrDefault(null, "a", 5)');out.append('Record.FieldOrDefault(null, null, 5)')
  for x,r in itertools.product(RECS[:8]+OTHER[:2],RENAMES):
   out.append(f'Record.RenameFields({x}, {r})')
   for m in MISS:out.append(f'Record.RenameFields({x}, {r}, {m})')
  for x,o in itertools.product(RECS[:8]+OTHER[:2],OPS):
   out.append(f'Record.TransformFields({x}, {o})')
   for m in MISS:out.append(f'Record.TransformFields({x}, {o}, {m})')
  for rs in ('{}','{[a=1]}','{[a=1],[b=2]}','{[a=1],[a=2,b=3]}','{[a=1,b=2],[b=9,c=3],[a=0]}','{[a=1],null}','{[a=1],5}','null','[a=1]','{[a=1/0]}','{[x=error "e"],[y=1]}','{[a=1],[]}','{{}}'):
   out.append(f'Record.Combine({rs})')
  for v,f in itertools.product(('{}','{1}','{1,2}','{1,2,3}','null','5','{1/0}','{null,null}'),('{}','{"a"}','{"a","b"}','{"a","a"}','"a"','null','{"a","b","c"}','{1,2}','type [a=number]','5','{"a",5}')):
   out.append(f'Record.FromList({v}, {f})')
  for f in ('Field','FieldOrDefault','HasFields','AddField','SelectFields','RemoveFields','RenameFields','ReorderFields','TransformFields','Combine','FromList'):
   out.append(f'Record.{f}()')
  return out

 def test_record_functions_match_python(self):
  cs=self.calls();used=self.check(cs);self.assertGreater(used,len(cs)*0.7,f'{used}/{len(cs)}')

 def test_the_names_are_ported(self):
  rs,_=self.both(['Record.FieldNames([a=1])','Record.FieldCount([a=1,b=2])','Record.Combine({[a=1]})'])
  self.assertNotIn({'unsupported':True},rs)


if __name__=='__main__':unittest.main()
