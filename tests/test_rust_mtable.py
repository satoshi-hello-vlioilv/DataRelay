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

 def row_calls(self):
  """行を選ぶ・数える・読む・並べる・まとめる。誤りのセルの扱いも。"""
  T=['#table({"a","b"},{{3,"x"},{1,"y"},{2,"x"},{1,"z"},{null,"y"}})','#table({"a","b"},{})','#table({"a"},{{1}})','#table({"a","b"},{{1,null},{null,2},{3,null},{null,null}})',
     '#table({"a","b"},{{"b",1},{"a",2},{"B",3},{"a",4}})','#table({"a","b"},{{1,1.0},{1,1},{true,1},{"1",1}})','null','5',
     'Table.AddColumn(#table({"a"},{{1},{2},{3}}), "e", (r)=>if r[a]=2 then error "z" else r[a]*10)','#table({},{})']
  C=['null','0','1','2','3','-1','-2','100','1.5','"2"','true','(r)=>r[a]>1','(r)=>true','(r)=>false','(r)=>null','(r)=>1','each _[a] = 1','5']
  out=[]
  for t in T:
   out.append(f'Table.SelectRows({t}, (r)=>r[a]>1)')
   for c in ('(r)=>true','(r)=>false','(r)=>null','(r)=>1','(r)=>r[b]="x"','(r)=>r[a]=1','5','null','(r)=>r[zzz]','(r)=>error "q"'):out.append(f'Table.SelectRows({t}, {c})')
   for f in ('FirstN','Top','LastN','Skip','RemoveFirstN','RemoveLastN'):
    for c in C:out.append(f'Table.{f}({t}, {c})')
    if f not in ('FirstN','Top','LastN'):out.append(f'Table.{f}({t})')
   for o in ('0','1','2','5','-1','null','1.5'):
    for c in ('null','0','1','2','-1','100'):
     out.append(f'Table.Range({t}, {o}, {c})');out.append(f'Table.RemoveRows({t}, {o}, {c})')
    out.append(f'Table.Range({t}, {o})');out.append(f'Table.RemoveRows({t}, {o})')
   for o,sk,tk in itertools.product(('0','1','2','-1','100'),('0','1','2','-1'),('0','1','2','-1')):
    if int(sk)+int(tk)<=0:continue   # 進まずに繰り返す（Python は止まらない。Rust は Unsupported）
    out.append(f'Table.AlternateRows({t}, {o}, {sk}, {tk})')
   out.append(f'Table.ReverseRows({t})')
   for n in ('0','1','2','-1','null','1.5'):out.append(f'Table.Repeat({t}, {n})')
   for f in ('First','Last','FirstValue'):
    out.append(f'Table.{f}({t})');out.append(f'Table.{f}({t}, "d")')
   out.append(f'Table.SingleRow({t})')
   for o,rs in itertools.product(('0','1','2','100','-1','null'),('{}','{[a=9]}','{[a=9,b="n"],[b="m"]}','{[z=1]}','{1}','null','{null}')):out.append(f'Table.InsertRows({t}, {o}, {rs})')
   for c in ('null','{"a"}','{"b","a"}','{"z"}','"a"','{}'):
    out.append(f'Table.RemoveRowsWithErrors({t}, {c})');out.append(f'Table.SelectRowsWithErrors({t}, {c})')
   out.append(f'Table.RemoveRowsWithErrors({t})');out.append(f'Table.SelectRowsWithErrors({t})')
   for ops in ('{"e",0}','{{"e",0},{"a",9}}','{"z",1}','{}','{"e"}','{{}}','null','{{"a",1}}'):out.append(f'Table.ReplaceErrorValues({t}, {ops})')
   for old,new,cols in itertools.product(('1','null','"x"','(r)=>r[a]'),('9','"n"','(r)=>0'),('{"a"}','{"b"}','{"a","b"}','{"z"}','null','{}')):
    out.append(f'Table.ReplaceValue({t}, {old}, {new}, (v,o,n)=>if v=o then n else v, {cols})')
   out.append(f'Table.ReplaceValue({t}, 1, 2, 5, {{"a"}})')
   for cols in ('{"a"}','{"b"}','{"a","b"}','{"z"}','null','{}','"a"','{"a","b","e"}'):
    out.append(f'Table.FillDown({t}, {cols})');out.append(f'Table.FillUp({t}, {cols})')
   for crit in ('"a"','"b"','{"a",Order.Descending}','{"b",Order.Ascending}','{{"b",Order.Descending},{"a",Order.Ascending}}','{"b","a"}','{{"b",0},"a"}','(r)=>r[a]','(r)=>-r[a]','"z"','5','null','{}','{{"a"}}','{"a",1}','{"a",null}','{(r)=>r[a],1}','(x,y)=>1','{"a",1,2}',
              '{{"a",Order.Descending},{"b",Order.Descending}}','"e"','(r)=>r'):
    out.append(f'Table.Sort({t}, {crit})')
    out.append(f'Table.Max({t}, {crit})');out.append(f'Table.Min({t}, {crit}, "d")')
   for c in ('null','"a"','{"a"}','{"b"}','{"a","b"}','{"z"}','(x,y)=>true','{"a",(x,y)=>true}','5','{}','(r)=>r[a]'):
    out.append(f'Table.Distinct({t}, {c})');out.append(f'Table.IsDistinct({t}, {c})')
   out.append(f'Table.Distinct({t})');out.append(f'Table.IsDistinct({t})')
   for c in ('(r)=>r[a]>0','(r)=>true','(r)=>false','(r)=>null','(r)=>1','(r)=>r[a]=1','5'):out.append(f'Table.MatchesAllRows({t}, {c})');out.append(f'Table.MatchesAnyRows({t}, {c})')
   for x in ('"x"','"y"','""','"1"','null','1','"b"'):out.append(f'Table.FindText({t}, {x})')
   for n in ('1','2','3','5','10','0','-1','null','1.5'):out.append(f'Table.Split({t}, {n})')
  out+=['Table.SelectRows()','Table.Sort(#table({"a"},{{1}}))']
  return out

 def test_row_functions_match_python(self):
  cs=self.row_calls();used=self.check(cs);self.assertGreater(used,len(cs)*0.5,f'{used}/{len(cs)}')

 def test_column_functions_match_python(self):
  cs=self.column_calls();used=self.check(cs);self.assertGreater(used,len(cs)*0.5,f'{used}/{len(cs)}')

 def test_table_values_and_shape_functions_match_python(self):
  cs=self.calls();used=self.check(cs);self.assertGreater(used,len(cs)*0.6,f'{used}/{len(cs)}')

 def test_the_names_are_ported(self):
  rs,_=self.both(['Table.ColumnNames(#table({"a"},{{1}}))','Table.RowCount(#table({"a"},{{1}}))','#table({"a"},{{1}}){0}'])
  self.assertNotIn({'unsupported':True},rs)


if __name__=='__main__':unittest.main()
