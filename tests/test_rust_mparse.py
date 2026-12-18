"""M 言語の構文解析（desktop/core/src/mlang/parse.rs。2.48.0・段 6-2）が、Python（lib/navi_m.py の Parser）と同じか。

式の木を、Python の tuple の木と同じ並びの JSON にして比べる（種類ごとの並びは PY_PARSE の conv が持つ）。
手で書いた式（M の書き方の一通り・誤り・端）と、字句の部品を無作為に並べた式（誤りの位置・文も含めて）で比べる。
Python が RecursionError で落ちる入れ子・ValueError で落ちる式は、突き合わせから除く（Rust も Unsupported・ValueError と答えること）。
あわせて、Python の不具合を直したことを確かめる: type nullable Int64.Type が、共有の Int64.Type を書き換えて、あとの式に漏れる。
実行: python -m unittest tests.test_rust_mparse -v
"""
import json,random,subprocess,sys,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path.insert(0,str(ROOT/'tests'))
import golden  # noqa: E402
from test_rust_parity import core_exe,EXE  # noqa: E402
from test_rust_paths import ref_python  # noqa: E402
from test_rust_mlex import CASES as LEX_CASES  # noqa: E402

PY_PARSE=r'''
import json,struct,sys
sys.path[:0]=[sys.argv[1]+'/lib']
import navi_m
from navi_m import MType
def num(v):
 return {'f':struct.pack('>d',v).hex()} if isinstance(v,float) else {'i':str(v)}
def mt(t):
 return {'kind':t.kind,'nullable':t.nullable,'facet':t.facet,
         'fields':None if t.fields is None else [[n,mt(x)] for n,x in t.fields],
         'item':None if t.item is None else mt(t.item),'open':t.open}
def const(v):
 if isinstance(v,MType):return {'type':mt(v)}
 if isinstance(v,bool) or v is None or isinstance(v,str):return v
 return num(v)
def n(x):
 return None if x is None else conv(x)
def conv(x):
 k=x[0]
 if k=='section':return ['section',[[m[0],conv(m[1]),m[2],m[3]] for m in x[1]]]
 if k=='const':return ['const',const(x[1])]
 if k=='id':return ['id',x[1],x[2]]
 if k=='let':return ['let',[[b[0],conv(b[1]),list(b[2])] for b in x[1]],conv(x[2])]
 if k=='if':return ['if',conv(x[1]),conv(x[2]),conv(x[3])]
 if k=='fn':return ['fn',[[p[0],p[1],n(p[2])] for p in x[1]],x[2],conv(x[3]),x[4]]
 if k=='error':return ['error',conv(x[1])]
 if k=='try':return ['try',conv(x[1]),n(x[2]),n(x[3])]
 if k in ('coalesce','or','and','is','as','meta'):return [k,conv(x[1]),conv(x[2])]
 if k=='bin':return ['bin',x[1],conv(x[2]),conv(x[3])]
 if k in ('neg','pos','not','nullable'):return [k,conv(x[1])]
 if k=='item':return ['item',conv(x[1]),conv(x[2]),x[3]]
 if k=='proj':return ['proj',n(x[1]),list(x[2]),x[3]]
 if k=='field':return ['field',n(x[1]),x[2],x[3]]
 if k=='call':return ['call',conv(x[1]),[conv(a) for a in x[2]]]
 if k=='list':return ['list',[['range',conv(i[1]),conv(i[2])] if i[0]=='range' else conv(i) for i in x[1]]]
 if k=='record':return ['record',[[f[0],conv(f[1])] for f in x[1]]]
 raise KeyError(k)
def surrogate(x):
 if isinstance(x,str):return any(0xD800<=ord(c)<0xE000 for c in x)
 if isinstance(x,list):return any(surrogate(i) for i in x)
 if isinstance(x,dict):return any(surrogate(i) for i in x.values())
 return False
out=[]
for src in json.loads(sys.stdin.read()):
 try:
  tree=navi_m.parse(src)
 except navi_m.MSyntaxError as e:
  out.append({'error':{'message':e.message,'line':e.line,'col':e.col}});continue
 except ValueError:
  out.append({'raises':'ValueError'});continue
 except RecursionError:
  out.append({'unsupported':True});continue
 try:
  c=conv(tree)
  out.append({'unsupported':True} if surrogate(c) else {'ast':c})
 except RecursionError:
  out.append({'unsupported':True})
print(json.dumps(out,ensure_ascii=False))
'''

LET='let\n  Source = Folder.Files("C:\\\\data"),\n  Filtered = Table.SelectRows(Source, each [Extension] = ".csv" and [Size] > 0),\n  Added = Table.AddColumn(Filtered, "合計", each [a] + [b] * 2, type number)\nin\n  Added'
CASES=[
 '1', '"a"', 'true', 'false', 'null', 'x', '#"a b"', '@x', '@shared', '...', '(1)', '((1))', '()', '(',  ')', '1 +', '+', '1 2', '1,', ',',
 '-1', '+1', '- -1', 'not true', 'not not x', '1 + 2 * 3', '1 * 2 + 3', '(1 + 2) * 3', '1 - 2 - 3', '1 & 2 & 3', 'a = b', 'a <> b', 'a < b', 'a >= b', 'a = b = c',
 'a and b or c', 'a or b and c', 'a ?? b ?? c', 'a ?? b or c', 'a is number', 'a is nullable number', 'a as text', 'a as nullable text', 'a is Int64.Type', 'a as list', 'a is table', 'a is function', 'a is type',
 'a meta [x = 1]', 'a meta b meta c', 'x{0}', 'x{0}?', 'x{a + 1}', 'x{}', 'x{0', 'x[a]', 'x[a]?', 'x[a b]', 'x[Date accessed]', 'x[Source.Name]', 'x[#"a b"]', 'x[]', 'x[[a]]', 'x[[a],[b]]', 'x[[a]]?', 'x[[a],[b]', 'x[[a][b]]',
 '[a]', '[a b]?', '[[a]]', '[[a],[b]]', '[]', '[a = 1]', '[a = 1, b = 2]', '[a = 1,]', '[a = 1, b]', '[#"x y" = 1]', '[a.b = 1]', '[a = [b = 2]]', '[a = 1', '[ = 1]',
 '{}', '{1}', '{1, 2, 3}', '{1..3}', '{1..3, 5}', '{"a", "b"}', '{{1}, {2}}', '{1,}', '{1', '{..}',
 'f()', 'f(1)', 'f(1, 2)', 'f(1,)', 'f(1', 'f()()', 'f(x)(y)', 'Table.SelectRows(t, each _ > 1)', 'a.b(1)', 'f(g(h(1)))', 'x{0}[a](1)',
 'each _', 'each [a]', 'each each _', '(x) => x', '(x, y) => x + y', '(optional x) => x', '(x as number) => x', '(x as nullable number, y as text) as number => x', '() => 1', '(x) as number => x', '(x => 1', 'x => 1',
 '(optional x as text) => x', '(optional) => 1', '(optional optional) => 1', '(shared) => 1', '(catch, section) => 1', '(1) => 1', '(x as) => 1',
 'if a then b else c', 'if a then b', 'if a then b else', 'if a then if b then c else d else e', 'if a = 1 then "x" else "y"', 'if then else',
 'error "x"', 'error', 'error error "x"', 'try x', 'try x otherwise y', 'try x catch (e) => e', 'try x catch e', 'try x catch', 'try try x', 'try x otherwise try y otherwise z',
 'let a = 1 in a', 'let a = 1, b = a + 1 in b', 'let a = 1, in a', 'let a = 1 a', 'let a = in a', 'let in 1', 'let #"a b" = 1 in #"a b"', 'let a = 1 in', 'let shared = 1 in shared', 'let catch = 1 in catch', 'let a = let b = 1 in b in a', 'let a = (x) => x in a(1)',
 'type number', 'type nullable number', 'type nullable nullable number', 'type text', 'type {number}', 'type {nullable text}', 'type [a = number]', 'type [a = number, b = text]', 'type [a = number, ...]', 'type [...]', 'type [optional a = number]', 'type []', 'type table', 'type table [a = number]', 'type table [a = number, b = nullable text]',
 'type function', 'type function (x as number) as text', 'type function (x as (y)) as number', 'type any', 'type null', 'type Int64.Type', 'type nullable Int64.Type', 'type Foo.Type', 'type #"Int64.Type"', 'type (number)', 'type {', 'type', 'type 1', 'type [a b = number]', 'type [a = ]', 'type function (x',
 'type [optional = number]', 'type [optional a = number, optional b]', 'type [optional]', '(optional = 1) => 1', '[optional = 1]',
 'type nullable Int64.Type', 'type Int64.Type', 'type {Int64.Type}', 'type [a = Int64.Type]', 'type Percentage.Type', 'type Number.Type', 'type Password.Type', 'type Character.Type',
 '#table({"a","b"}, {{1,2}})', '#table(type table [a = number], {})', '#date(2026,1,2)', '#shared', '#sections',
 'section Section1; shared A = 1; B = A + 1;', 'section; A = 1;', 'section Section1; [x = 1] shared A = 1;', 'section Section1; A = 1', 'section Section1; shared A = let x = 1 in x;', 'section Section1; #"a b" = 1; catch = 2;', 'section Section1; [a = [b = 1]] A = 1;', 'section Section1; [a = 1', 'section', 'section 1',
 'section Section1;  \n  A =   1 + 2  ;\nB = "x" ;', 'section S; A = (x) => x;',
 LET, '(\n  x\n)', 'a\n+\nb', '1 +\n\n  )', 'x /* c */ + // d\n 1', 'let\n a = 1\nin\n b +', '[\n  a = 1,\n  b = "x"\n]', '{\n 1,\n 2\n}', '\n\n  @',
 'let a = 1 in a b', 'let a = 1 in a)', '1)', '1]', '1}', '[a = 1]]', 'x[a', 'x{a}b', 'x ? y', '?', 'x?', '1..2', '{1...2}', 'a => b', '$', '%1', '(a, b)', '[a, b]', '{a b}',
 'Table.FromRows(Json.Document(Binary.Decompress(Binary.FromText("i45WMjQwNtA1AhK=", BinaryEncoding.Base64), Compression.Deflate)), let _t = ((type nullable text) meta [Serialized.Text = true]) in type table [Name = _t])',
]
PARTS=['let','in','if','then','else','each','try','otherwise','catch','error','type','nullable','number','text','table','list','function','as','is','meta','and','or','not','true','false','null','section','shared',
       'a','b','x','売上','#"a b"','Int64.Type','1','2.5','"s"','0x1F',
       '(',')','[',']','{','}',',',';','=','=>','<','>','<=','>=','<>','+','-','*','/','&','??','?','@','..','...','$',
       ' ',' ','\n','optional','_','f(','[a]','[[a]]','{1}','x{0}']


class MParseTest(unittest.TestCase):
 @classmethod
 def setUpClass(cls):
  cls.exe=core_exe()
  if not cls.exe:raise AssertionError(f'Rust の答え口（desktop/target/debug/{EXE}）がありません。先に `cd desktop && cargo build --locked` を流してください')
  cls.py=ref_python()

 def rust(self,sources):
  r=subprocess.run([str(self.exe),'call'],input=json.dumps({'fn':'m_parse','args':{'sources':sources}},ensure_ascii=False)+'\n',capture_output=True,text=True,encoding='utf-8',timeout=600)
  self.assertEqual(r.returncode,0,r.stderr[-2000:])
  a=json.loads(r.stdout.strip().splitlines()[-1]);self.assertTrue(a['ok'],a);return a['result']

 def python(self,sources):
  def live():
   r=subprocess.run([self.py,'-c',PY_PARSE,str(ROOT)],input=json.dumps(sources,ensure_ascii=False),capture_output=True,text=True,encoding='utf-8',timeout=600)
   self.assertEqual(r.returncode,0,r.stderr[-2000:])
   return json.loads(r.stdout.strip().splitlines()[-1])
  return golden.answer(__name__,'m_parse',sources,None,live,salt=PY_PARSE)   # 段 9c: 写し取った Python の答えで比べる（Linux だけ。理由は tests/golden.py）

 def check(self,sources):
  rs,py=self.rust(sources),self.python(sources)
  self.assertEqual(len(rs),len(py));same=0
  for src,r,p in zip(sources,rs,py):
   if r.get('unsupported') or p.get('unsupported'):continue
   self.assertEqual(r,p,f'式 {src!r}');same+=1
  return same

 def test_handwritten_sources(self):
  self.assertGreater(self.check(CASES),len(CASES)*0.95)

 def test_lexer_cases_too(self):
  """字句の試験の式も、構文解析に通す（字句の誤りが、そのまま構文解析の誤りとして出ること）。"""
  self.check(LEX_CASES)

 def test_random_token_sequences(self):
  rnd=random.Random(20261203)
  sources=[' '.join(rnd.choice(PARTS) for _ in range(rnd.randint(1,12))) for _ in range(8000)]
  ok=self.check(sources)
  self.assertGreater(ok,7500)

 def test_deep_nesting_is_not_a_crash(self):
  """深すぎる入れ子は、Rust は落ちずに Unsupported を返す（Python は RecursionError）。浅ければ同じ。"""
  deep='('*5000+'1'+')'*5000
  self.assertEqual(self.rust([deep])[0],{'unsupported':True})
  self.check(['('*20+'1'+')'*20,'-'*30+'1','{'*20+'}'*20])

 def test_named_type_is_not_shared(self):
  """Python の不具合の修正（2.48.0）: type nullable Int64.Type が、共有の Int64.Type を書き換えて、あとの式へ漏れていた。"""
  rs=self.rust(['type nullable Int64.Type','type Int64.Type'])
  self.assertTrue(rs[0]['ast'][1]['type']['nullable']);self.assertFalse(rs[1]['ast'][1]['type']['nullable'])
  py=self.python(['type nullable Int64.Type','type Int64.Type'])
  self.assertEqual(py,rs)


if __name__=='__main__':unittest.main()
