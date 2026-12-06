"""M の Csv.Document・Json.Document（desktop/core/src/mlang/csvjson.rs・段 6-34）が、Python（lib/navi_msource.py）と同じか。

CSV は、CPython の csv.reader と同じ区切り方か。引用符・二重の引用符・欄の中の改行・\r・\r\n・空の行・最後に改行が無い・引用符が閉じない・
引用符のあとの字・区切りの種類（1 字・複数字・空・null）・QuoteStyle・Columns（数・名前の並び・重なる名前）・Encoding・バイナリと文字の両方で比べる。
JSON は、正しい形（入れ子・エスケープ・サロゲートの組・数の書き方・重なるキー）で同じか。崩れた形・NaN・桁の多い整数などは Rust が Unsupported と答える。
実行: python -m unittest tests.test_rust_mcsvjson -v
"""
import itertools,random,sys,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path.insert(0,str(ROOT/'tests'))
import test_rust_meval as me  # noqa: E402


def mt(s):
 """Python の文字を M の文字の式に（改行・引用符・非 ASCII は #() で書く）。"""
 out=[]
 for c in s:
  if c=='"':out.append('""')
  elif c in '\r\n\t' or ord(c)<0x20 or ord(c)>0x7e:out.append('#(%08x)'%ord(c) if ord(c)>0xffff else '#(%04x)'%ord(c))
  else:out.append(c)
 return '"'+''.join(out)+'"'


CSVS=['','a','a,b','a,b\nc,d','a,b\r\nc,d\r\n','a,b\rc,d','a,b\n\nc,d','\n','\r\n','\n\n\n','a,b\n\n','a,,b','a,b,','\n,','"a","b"','"a,b",c','"a""b",c','"a\nb",c','"a\r\nb",c\n',
      '"a"b,c','a"b"c,d','a"b,c','"a" ,b','"a",','"a"','"a','"a\n','"a\nb','"a""','"a"""','"","",""','""','"" ','"a"\r\n"b"\r\n','a,"b\n','a\r\n\r\nb','a\r\r\nb','a\n\r\nb',
      ' a , b ','a\tb','あ,い\nう,え','"あ,い",う','\ufeffa,b','a,b\x0bc','a,b\x0cc','a,b\x1cc\nd','a,b\u2028c','a,b\u0085c','é,ü','😀,x','a,b\nc','a,b\nc,d,e\nf','a\nb,c\nd,e,f',
      ',,,','""\n""\n','"a\n\nb"','"\n"','"a",b\n"c"\n','a,"b""c""d"\n','a,"b" c\n','"a" "b",c','a,b\n"c','a,b\n"c,d\n','x'*200+',y','"'+'q'*200+'",z',
      'a;b;c','a|b|c','a  b','a,b\n,\n,','1,2\n3,4\n','"1","2"\n']
DELIMS=['null','""','","','";"','"|"','"\\t"','" "','"::"','"ab"','"あ"','""""','"x"','1','true','"#(000a)"','"#(000d)"','"#(0009)"']
OPTS=['','[Delimiter=";"]','[Delimiter=null]','[Delimiter=""]','[Delimiter="::"]','[QuoteStyle=QuoteStyle.None]','[QuoteStyle=QuoteStyle.Csv]','[QuoteStyle=null]','[QuoteStyle=0]','[QuoteStyle=2]','[QuoteStyle=-1]',
      '[Columns=3]','[Columns=1]','[Columns=0]','[Columns=-2]','[Columns={"A","B"}]','[Columns={"A"}]','[Columns={}]','[Columns={"A","A"}]','[Columns={1,2}]','[Columns={null}]','[Columns=null]','[Columns=2.7]','[Columns="x"]',
      '[Columns=true]','[Delimiter=";",Columns=2]','[Delimiter=";",QuoteStyle=QuoteStyle.None]','[Encoding=932]','[Encoding=65001]','[Encoding=1200]','[Encoding=null]','[Encoding=0]','[Encoding=1252]','[Encoding=20127]',
      '[Delimiter=1]','[QuoteStyle="1"]','[QuoteStyle=1.9]','[QuoteStyle=true]','[Columns=error "e"]','[Delimiter=error "e"]','[Other=1]','[delimiter=";"]','[Delimiter=";",Delimiter=","]']
JSONS=['\r[1]\r','[1,\r\n2]','\r\n{"a":\r1}\r\n','null','true','false','0','-0','1','-1','123456789','1.5','-1.5','1e3','1E3','1e-3','1.5e+3','0.0','-0.0','1e400','12345678901234567890','123456789012345678','1234567890123456789','""','"a"','"あ"','"\\u3042"',
       '"\\ud83d\\ude00"','"\\ud83d"','"\\ude00"','"\\ud83dx"','"\\u00e9"','"\\n\\t\\r\\b\\f\\/\\\\\\""','"\\x"','"\\u12"','"\\uXYZW"','"a\nb"','"a\tb"','[]','[1]','[1,2,3]','[1,[2,[3]]]','[ 1 , 2 ]','[1,]','[,1]','[1 2]',
       '{}','{"a":1}','{"a":1,"b":2}','{"a":1,"a":2}','{"a":1,"b":2,"a":3}','{"a":{"b":{"c":[1,2,{"d":null}]}}}','{"a" : 1 }','{a:1}','{"a":1,}','{"a"}','{"a":}','{"":1}','{"a b":1}','{"あ":"い"}','{"a":"\\u3042"}',
       ' [1] ','\n[1]\n','\t1\t','[1]x','[1] [2]','','  ','NaN','Infinity','-Infinity','[NaN]','tru','nul','True','01','-','1.','.5','1e','+1','0x10','"abc','[1','{"a":1','[[[[[[[[[[1]]]]]]]]]]','\ufeff[1]','{"a":[{"b":1},{"c":2}]}',
       '[true,false,null]','[1.0,2.50,-3e2]','["a","b"]','[[],{}]','{"a":[]}','[{"a":1},{"a":2}]','["\\u0000"]','["\u0001"]','[""]','{"k":"v","k2":["x",1,true,null]}','[1e2,1E2,1e+2,1e-2]','[0.1,0.2,0.30000000000000004]',
       '[9007199254740993]','[1.7976931348623157e308]','[5e-324]','[4.9e-324]','[2.2250738585072014e-308]']


class MCsvJsonTest(unittest.TestCase):
 setUpClass=classmethod(me.MEvalTest.setUpClass.__func__)
 both=me.MEvalTest.both
 check=me.MEvalTest.check

 def calls(self):
  out=[]
  for s in CSVS:
   t=mt(s)
   out+=[f'Csv.Document({t})',f'Csv.Document(Text.ToBinary({t}))',f'Csv.Document(Text.ToBinary({t},1200),null,null,null,1200)',f'Table.ColumnNames(Csv.Document({t}))',f'Table.RowCount(Csv.Document({t}))']
   for d in DELIMS:out.append(f'Csv.Document({t},null,{d})')
   for o in OPTS[:30]:out.append(f'Csv.Document({t},{o})' if o else f'Csv.Document({t},null)')
  for o in OPTS:
   for s in ['a,b\nc,d','a;b;c\n"d;e";f','a::b\nc::d','あ,い\nう,え','"a\nb",c']:
    out.append(f'Csv.Document({mt(s)},{o})' if o else f'Csv.Document({mt(s)})')
    out.append(f'Csv.Document(Text.ToBinary({mt(s)}),{o})' if o else f'Csv.Document(Text.ToBinary({mt(s)}))')
  out+=['Csv.Document(null)','Csv.Document(1)','Csv.Document({1})','Csv.Document([a=1])','Csv.Document()','Csv.Document("a",null,null,null,null,1)','Csv.Document(error "e")','Csv.Document("a",error "e")',
        'Csv.Document("a",null,error "e")','Csv.Document("a",null,null,error "e")','Csv.Document("a",null,null,null,error "e")','Csv.Document(#binary({0xe3,0x81,0x82}))' if False else 'Csv.Document(#binary({227,129,130}))',
        'Csv.Document(#binary({130,160,44,130,162}),null,null,null,932)','Csv.Document(#binary({130,160,44,130,162}))','Csv.Document(#binary({239,187,191,97,44,98}))','Csv.Document(#binary({255,254,97,0,44,0,98,0}))',
        'Csv.Document(#binary({255,254,97,0,44,0,98,0}),null,null,null,1200)','Csv.Document(#binary({97,44,255,98}),null,null,null,65001)','Csv.Document(#binary({97,44,255,98}))','Csv.Document(#binary({}))',
        'Csv.Document("a,b",[Columns={"A","B"}])[A]{0}','Table.Column(Csv.Document("a,b\nc,d"),"Column2")','Value.Is(Csv.Document("a"),type table)','Table.Schema(Csv.Document("a,b"))[TypeName]']
  # 長い欄・たくさんの行
  out+=[f'Table.RowCount(Csv.Document(Text.Repeat("a,b#(lf)",{n})))' for n in (1,100,1000)]
  out+=['Text.Length(Csv.Document(Text.Repeat("a",131072)){0}[Column1])','Csv.Document(Text.Repeat("a",131073))','Csv.Document("""" & Text.Repeat("a",131073) & """")']
  for s in JSONS:
   t=mt(s)
   out+=[f'Json.Document({t})',f'Json.Document(Text.ToBinary({t}))',f'Json.Document(Text.ToBinary({t},1200),1200)',f'Json.Document(Text.ToBinary({t},65001))']
  # 入れ子の深さ（Python は 1000 近くで RecursionError。Rust は深すぎる前に Python へ回す）
  for n in (1,10,100,149,150,151,152,200,500,900,1100,5000,100000):
   out+=[f'Json.Document(Text.Repeat("[",{n}) & Text.Repeat("]",{n}))',f'Json.Document(Text.Repeat("{{""a"":",{n}) & "1" & Text.Repeat("}}",{n}))']
  out+=['Json.Document(null)','Json.Document(1)','Json.Document({1})','Json.Document()','Json.Document("1",65001,2)','Json.Document(error "e")','Json.Document("1",error "e")','Json.Document(#binary({49}),error "e")',
        'Json.Document(#binary({91,49,93}))','Json.Document(#binary({239,187,191,91,49,93}))','Json.Document(#binary({255,254,91,0,49,0,93,0}))','Json.Document(#binary({123,34,97,34,58,34,227,129,130,34,125}))',
        'Json.Document(#binary({123,34,97,34,58,34,130,160,34,125}),932)','Json.Document(#binary({123,34,97,34,58,34,130,160,34,125}))',
        'Json.Document("{""a"":[1,2]}")[a]{1}','Json.Document("{""a"":1}")[a]','Json.Document("[1,2]"){0}','Record.FieldNames(Json.Document("{""b"":1,""a"":2,""b"":3}"))','Json.Document("1")=1','Json.Document("1.0")=1',
        'Value.Is(Json.Document("[1]"),type list)','Value.Is(Json.Document("{}"),type record)','Json.Document("1.0")+1','Text.From(Json.Document("1.0"))','Text.From(Json.Document("1e2"))','Number.IntegerDivide(Json.Document("7"),2)',
        'Table.FromRecords(Json.Document("[{""a"":1,""b"":2},{""a"":3,""b"":4}]"))','Table.RowCount(Table.FromRecords(Json.Document("[{""a"":1},{""a"":2}]")))']
  return out

 def test_csv_json_match_python(self):
  cs=self.calls();used=self.check(cs);self.assertGreater(used,len(cs)*0.55,f'{used}/{len(cs)}')

 def test_names_are_ported(self):
  rs,_=self.both(['Csv.Document("a,b")','Json.Document("[1]")'])
  self.assertNotIn({'unsupported':True},rs)

 def test_common_inputs_are_answered_by_rust(self):
  """よくある形は Rust が自分で答える（Unsupported に逃げて Python と比べていないことを防ぐ）。
  突き合わせの試験は「Rust が答えた物」だけを比べるので、答えるべき入力で逃げる退行は、ここで見つける。"""
  must=[mt(s) for s in ['a,b\nc,d','a,b\r\nc,d\r\n','"a,b","c""d"\n','a,b\n\nc','a\rb','"a\nb",c','あ,い\nう,え','a;b']]
  rs,_=self.both([f'Csv.Document({t})' for t in must]+[f'Csv.Document({t},[Delimiter=";"])' for t in must]+[f'Csv.Document({t},[QuoteStyle=QuoteStyle.None])' for t in must]
                 +[f'Csv.Document({t},[Columns={{"A","B"}}])' for t in must]+[f'Csv.Document({t},[Columns=3])' for t in must])
  self.assertEqual([i for i,r in enumerate(rs) if r.get('unsupported')],[],'CSV で逃げた物がある')
  js=[mt(s) for s in ['[1,2]','{"a":1,"b":[true,null,"x"]}','\r\n[1]\r\n','\t{"a":1}\n','"\\u3042"','1.5','-0','[1e3]','{"a":{"b":{"c":[]}}}','{"a":1,"a":2}']]
  rs,_=self.both([f'Json.Document({t})' for t in js]+[f'Json.Document(Text.ToBinary({t}))' for t in js])
  self.assertEqual([i for i,r in enumerate(rs) if r.get('unsupported')],[],'JSON で逃げた物がある')

 def test_random_csv_matches_python(self):
  """欄・引用符・区切り・改行を乱数で並べた文を、Python の csv.reader と比べる（どの並びでも同じ区切り方になるか）。"""
  rng=random.Random(20261206);pieces=['a','b','"','""',',',',',';','\n','\r','\r\n',' ','あ','x"y','\t','"a,b"','"a\nb"','#','\n\n','1','2.5','\\']
  cs=[]
  for _ in range(500):
   s=''.join(rng.choice(pieces) for _ in range(rng.randint(0,14)))
   d=rng.choice(['null','";"','"\\t"','"::"'])
   cs.append(f'Csv.Document({mt(s)},null,{d})');cs.append(f'Csv.Document({mt(s)},[QuoteStyle=QuoteStyle.None])')
  used=self.check(cs);self.assertGreater(used,len(cs)*0.7,f'{used}/{len(cs)}')

 def test_random_json_matches_python(self):
  rng=random.Random(20261207)

  def val(d):
   k=rng.random()
   if d>3 or k<0.3:return rng.choice(['null','true','false',str(rng.randint(-5,10**6)),repr(rng.uniform(-1e3,1e3)),'"%s"'%rng.choice(['','a','あ','\\n','\\u00e9','x y']),'1e%d'%rng.randint(-5,5),'0.5'])
   if k<0.65:return '['+','.join(val(d+1) for _ in range(rng.randint(0,3)))+']'
   return '{'+','.join('"%s":%s'%(rng.choice(['a','b','c','あ','a b']),val(d+1)) for _ in range(rng.randint(0,3)))+'}'
  cs=[f'Json.Document({mt(val(0))})' for _ in range(400)]
  used=self.check(cs);self.assertGreater(used,len(cs)*0.9,f'{used}/{len(cs)}')

 def test_preview_row_cap(self):
  """下読みの行数の上限（Host.row_cap）と、書き留める注意。"""
  text='a,b\n'+'\n'.join(f'{i},"x{i}"' for i in range(30))+'\n\n\n'
  srcs=[f'Csv.Document({mt(text)})',f'Csv.Document({mt(text)},[Delimiter=","])',f'Csv.Document({mt(text)},[Delimiter=";;"])',f'Csv.Document({mt(text)},[QuoteStyle=QuoteStyle.None])',
        f'Csv.Document({mt(text)},2)',f'Table.PromoteHeaders(Csv.Document({mt(text)}))',f'Csv.Document({mt("a,b")})',f'Csv.Document({mt("")})',f'Csv.Document({mt(chr(10)*5)})']
  for cap in (1,2,3,5,31,32,33,100):
   used=self.check(srcs,row_cap=cap);self.assertEqual(used,len(srcs),cap)
  rs,_=self.both(srcs[:1],row_cap=5)
  self.assertTrue(rs[0].get('notes'))


if __name__=='__main__':
 unittest.main()
