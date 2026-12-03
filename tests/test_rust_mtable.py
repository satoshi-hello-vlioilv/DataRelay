"""M のテーブルの値と、作る・形を知る・取り出す関数（desktop/core/src/mlang/table.rs・段 6-12）が、Python（lib/navi_mlib.py）と同じか。

テーブルを、いろいろな作り方（行・レコード・列・値）と列の指定（名前・数・型）で作り、形・取り出し・行の読み（番号・キーのレコード）・
列の読み（t[列]）・等しさ・型の判定を、総当たりで Python と比べる。評価の枠組みは test_rust_meval のものを借りる。
実行: python -m unittest tests.test_rust_mtable -v
"""
import itertools,sys,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path.insert(0,str(ROOT/'tests'))
import test_rust_meval as me  # noqa: E402

ROWS=['{}','{{1,2}}','{{1,2},{3,4}}','{{1,"a"},{null,"b"},{3,null}}','{{1}}','{{1,2},{3}}','{{1,2,3}}','{{1/0,2}}','{{error "x",2}}','null','{1}','5']
COLS=['{"a","b"}','{"a"}','{"a","a"}','{}','2','0','3','-1','"a"','null','type table [a=number, b=text]','type table [a=nullable text]','{"a",1}','{1}','1.5','5','type number','[a=1]']
RECS=['{}','{[a=1,b=2]}','{[a=1],[b=2]}','{[a=1,b=2],[a=3,b=4]}','{[a=1],[a=2,b=3]}','{[a=1/0]}','{[a=1,a=2]}','{1}','null','{[a=1],null}','{[]}']
TABLES=['#table({"a","b"},{{1,2},{3,4}})','#table({"a","b"},{})','#table({},{})','#table(2,{{1,2}})','#table({"a","b"},{{1,"x"},{null,"y"},{3,null},{3,"z"}})',
        '#table(type table [a=nullable number, b=text],{{1,"x"},{null,"y"}})','Table.FromRecords({[a=1,b=2],[a=3,b=4]})','#table({"a"},{{1/0},{2}})',
        '#table({"a","b"},{{1,error "boom"}})']


class MTableTest(unittest.TestCase):
 setUpClass=classmethod(me.MEvalTest.setUpClass.__func__)
 both=me.MEvalTest.both
 check=me.MEvalTest.check

 def calls(self):
  out=[]
  for r,c in itertools.product(ROWS,COLS):
   out.append(f'#table({c}, {r})');out.append(f'Table.FromRows({r}, {c})')
   out.append(f'#table({r}, {c})');out.append(f'Table.FromRows({c}, {r})')
  for x in ROWS+COLS:out.append(f'#table({x})');out.append(f'Table.FromRows({x})')
  out+=['#table()','#table(1,2,3)','Table.FromRows()']
  for r,c in itertools.product(RECS,COLS+['{"a","b","c"}']):
   out.append(f'Table.FromRecords({r}, {c})')
   for m in ('null','0','1','2','"x"'):out.append(f'Table.FromRecords({r}, {c}, {m})')
  for r in RECS:
   out.append(f'Table.FromRecords({r})')
   for m in ('0','1','2','null'):out.append(f'Table.FromRecords({r}, null, {m})')
  for l,c in itertools.product(['{}','{{1,2},{3,4}}','{{1},{2,3}}','{{1,2},{3}}','{1,2}','null','{{}}'],COLS):
   out.append(f'Table.FromColumns({l}, {c})')
  for l in ['{}','{{1,2},{3,4}}','{{1},{2,3}}','null','5']:out.append(f'Table.FromColumns({l})')
  for v in ['[a=1,b=2]','[]','{1,2}','{}','1','null','"x"','{{1}}','[a=1/0]']:out.append(f'Table.FromValue({v})');out.append(f'Table.FromValue({v}, null)')
  for t in TABLES+['null','1','{1}','"x"','[a=1]']:
   for f in ('ColumnNames','ColumnCount','RowCount','ApproximateRowCount','IsEmpty','ToRows','ToRecords','ToColumns','Schema'):
    out.append(f'Table.{f}({t})')
   out.append(t)
   out.append(f'Table.ColumnsOfType({t}, {{type number}})');out.append(f'Table.ColumnsOfType({t}, {{type nullable text, type text}})')
   out.append(f'Table.ColumnsOfType({t}, {{}})');out.append(f'Table.ColumnsOfType({t}, {{1}})')
   for c in ('"a"','"b"','"z"','{"a","b"}','{"a","z"}','{}','null','1','"a b"'):
    out.append(f'Table.HasColumns({t}, {c})');out.append(f'Table.Column({t}, {c})')
   for i in ('0','1','2','5','-1','1.5','null','"0"','true'):
    out.append(f'({t}){{{i}}}');out.append(f'({t}){{{i}}}?')
   for k in ('[a=1]','[a=3]','[a=1,b=2]','[a=9]','[b="x"]','[z=1]','[]','[a=null]','[a=1/0]'):
    out.append(f'({t}){{{k}}}');out.append(f'({t}){{{k}}}?')
   for c in ('a','b','z','#"a b"'):
    out.append(f'({t})[{c}]');out.append(f'({t})[{c}]?')
   out.append(f'Table.TransformRows({t}, each _)');out.append(f'Table.TransformRows({t}, (r)=>r[a])');out.append(f'Table.TransformRows({t}, 5)')
   out.append(f'{t} = {t}');out.append(f'{t} <> {t}');out.append(f'{t} is table');out.append(f'{t} is list');out.append(f'{t} as table')
  for a,b in itertools.product(TABLES[:6],TABLES[:6]):out.append(f'{a} = {b}')
  out+=['Table.ColumnNames()','Table.Schema()','Table.FromRecords()']
  return out

 def column_calls(self):
  """列を選ぶ・消す・名前を変える・並べ替える・足す・変える・まとめる・分ける。誤りのセルの扱いも。"""
  T=['#table({"a","b","c"},{{1,"x",3},{2,"y",null},{3,null,5}})','#table({"a","b"},{})','#table({"a"},{{1},{2/1},{error "e"}})','#table({"a","b"},{{1,2},{3,error "boom"}})',
     '#table(type table [a=number, b=nullable text],{{1,"x"}})','#table({},{})','null','5',
     'Table.AddColumn(#table({"a"},{{1},{2},{3}}), "e", (r)=>if r[a]=2 then error "z" else r[a]*10)','Table.AddColumn(#table({"a","b"},{{"p q",1},{"r s",2}}), "e", (r)=>if r[b]=1 then error "bad" else r[a])']
  N=['"a"','{"a"}','{"b","a"}','{"c","a"}','{"z"}','{"a","z"}','{}','null','1','{"a","a"}','"b"','{"a","b","c"}','{"c","b","a"}','{1}']
  M=['null','0','1','2','"x"']
  out=[]
  for t,n in itertools.product(T,N):
   for f in ('SelectColumns','RemoveColumns','ReorderColumns'):
    out.append(f'Table.{f}({t}, {n})')
    for m in M:out.append(f'Table.{f}({t}, {n}, {m})')
  R=['{"a","z"}','{{"a","z"}}','{{"a","z"},{"b","y"}}','{{"a","b"}}','{{"a","b"},{"b","a"}}','{{"q","r"}}','{}','null','{{"a"}}','{{"a","b","c"}}','{{"a","a2"},{"a","a3"}}','{{1,2}}','"a"','{"a",5}']
  for t,rn in itertools.product(T,R):
   out.append(f'Table.RenameColumns({t}, {rn})')
   for m in M:out.append(f'Table.RenameColumns({t}, {rn}, {m})')
  for t in T:
   out.append(f'Table.TransformColumnNames({t}, Text.Upper)');out.append(f'Table.TransformColumnNames({t}, (c)=>c&"_")');out.append(f'Table.TransformColumnNames({t}, (c)=>"k")');out.append(f'Table.TransformColumnNames({t}, (c)=>1)')
   for p in ('"p"','""','null','1'):out.append(f'Table.PrefixColumns({t}, {p})')
   for c,nw in itertools.product(('"a"','"b"','"z"','1','null'),('"d"','"a"','1','null')):out.append(f'Table.DuplicateColumn({t}, {c}, {nw})')
   out.append(f'Table.DuplicateColumn({t}, "a", "d", type text)')
   for nm,fn in itertools.product(('"d"','"a"','1'),('(r)=>r[a]','(r)=>r[a]+1','each 1','(r)=>error "bad"','(r)=>r[zzz]','5','null','(r)=>r')):out.append(f'Table.AddColumn({t}, {nm}, {fn})')
   out.append(f'Table.AddColumn({t}, "d", (r)=>1, type number)');out.append(f'Table.AddColumn({t}, "d", (r)=>1, 5)')
   for nm,st,sp,ty in itertools.product(('"i"','"a"','1'),('null','0','1','10','-1','0.5','"x"'),('null','1','2','0.5','-1','3','"y"'),('null','type number','5')):out.append(f'Table.AddIndexColumn({t}, {nm}, {st}, {sp}, {ty})')
   for ops in ('{"a",(x)=>x}','{"a",(x)=>x+1}','{{"a",(x)=>x+1},{"b",(x)=>x&"!"}}','{"z",(x)=>x}','{{"z",(x)=>x},{"a",(x)=>x}}','{"a",(x)=>x,type number}','{"a",(x)=>1/0}','{"a",5}','{"a"}','{}','null','5','{{"a",(x)=>x,null}}','{"a",(x)=>x,5}','{{"a"}}',
               '{"b",(x)=>error "q"}','{{"a",(x)=>x},{"a",(x)=>x*10}}','{1,(x)=>x}','{"e",(x)=>x+1}','{"e",(x)=>"r"}'):
    out.append(f'Table.TransformColumns({t}, {ops})')
    for d in ('null','(x)=>x','(x)=>"d"','5'):out.append(f'Table.TransformColumns({t}, {ops}, {d})')
    for m in M:out.append(f'Table.TransformColumns({t}, {ops}, null, {m})')
   for cols,cb,nw in itertools.product(('{"a","b"}','{"b","a"}','{"a"}','{}','{"a","z"}','null','"a"','{"c","a"}'),('(x)=>x','(x)=>Text.Combine(List.Transform(x, Text.From)) ','(x)=>error "z"','5','null'),('"n"','"a"','1')):
    out.append(f'Table.CombineColumns({t}, {cols}, {cb}, {nw})')
   for c,sp,nc,d,e in itertools.product(('"a"','"b"','"e"','"z"','1'),('(x)=>{x,x}','(x)=>{}','(x)=>Text.ToList(x)','(x)=>1','null','(x)=>error "s"'),('null','1','3','0','{"p","q"}','"p"','1.5'),('null','"d"'),('null',)):
    out.append(f'Table.SplitColumn({t}, {c}, {sp}, {nc}, {d})')
  out.append('Table.SelectColumns()');out.append('Table.AddColumn(#table({"a"},{{1}}))')
  return out

 def test_column_functions_match_python(self):
  cs=self.column_calls();used=self.check(cs);self.assertGreater(used,len(cs)*0.5,f'{used}/{len(cs)}')

 def test_table_values_and_shape_functions_match_python(self):
  cs=self.calls();used=self.check(cs);self.assertGreater(used,len(cs)*0.6,f'{used}/{len(cs)}')

 def test_the_names_are_ported(self):
  rs,_=self.both(['Table.ColumnNames(#table({"a"},{{1}}))','Table.RowCount(#table({"a"},{{1}}))','#table({"a"},{{1}}){0}'])
  self.assertNotIn({'unsupported':True},rs)


if __name__=='__main__':unittest.main()
