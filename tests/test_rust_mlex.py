"""M 言語の字句解析（desktop/core/src/mlang/lex.rs。2.47.0・段 6-1）が、Python（lib/navi_m.py の tokenize）と同じか。

2つを確かめる:
 ① 字の仕分けの表（pychar）: Python の str.isalpha・isdigit・isdecimal・isnumeric・isalnum・isspace・unicodedata.category（Mn・Mc・Pc・Cf）・
    数字の値（NFKC のあと int() が読む値）を、全コードポイントで比べる。表を作った Unicode の版で割り当てが無い字は除く（新しい版の Python との差）。
 ② 字句の並び: 手で書いた式（M の書き方の一通り・誤り・端）と、字を無作為に並べた式で、字句（種類・値・位置）と誤り（文・行・桁）を比べる。
    Python が ValueError で落ちる式は、Rust も ValueError と答えること。サロゲートの字は JSON で運べないので式から除く。
実行: python -m unittest tests.test_rust_mlex -v
"""
import json,os,random,struct,subprocess,sys,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path.insert(0,str(ROOT/'tests'))
import golden  # noqa: E402
from test_rust_parity import core_exe,EXE  # noqa: E402
from test_rust_paths import ref_python  # noqa: E402

PY_RANGES=r'''
import json,sys,unicodedata
def ranges(pred):
 out,start,prev=[],None,None
 for cp in range(0x110000):
  if 0xD800<=cp<0xE000:continue
  if pred(chr(cp)):
   if start is None:start=cp
   prev=cp
  elif start is not None:out.append([start,prev]);start=None
 if start is not None:out.append([start,prev])
 return out
def dv(c):
 if not c.isdigit():return None
 n=unicodedata.normalize('NFKC',c)
 if len(n)!=1:return None
 try:return int(n)
 except ValueError:return None
x=['Mn','Mc','Pc','Cf']
print(json.dumps({'version':unicodedata.unidata_version,'isalpha':ranges(str.isalpha),'isdigit':ranges(str.isdigit),'isdecimal':ranges(str.isdecimal),
 'isnumeric':ranges(str.isnumeric),'isalnum':ranges(str.isalnum),'isspace':ranges(str.isspace),
 'id_extra':ranges(lambda c:unicodedata.category(c) in x),'unassigned':ranges(lambda c:unicodedata.category(c)=='Cn'),
 'digit_value':[[cp,dv(chr(cp))] for cp in range(0x110000) if not 0xD800<=cp<0xE000 and dv(chr(cp)) is not None]}))
'''

PY_TOKENS=r'''
import json,struct,sys
sys.path[:0]=[sys.argv[1]+'/lib']
import navi_m
def val(k,v):
 if v is None:return None
 if k=='num':
  if isinstance(v,float):return {'f':struct.pack('>d',v).hex()}
  return {'i':str(v)}
 return v
out=[]
for src in json.loads(sys.stdin.read()):
 try:
  toks=navi_m.tokenize(src)
 except navi_m.MSyntaxError as e:
  out.append({'error':{'message':e.message,'line':e.line,'col':e.col}});continue
 except ValueError:
  out.append({'raises':'ValueError'});continue
 if any(isinstance(t.value,str) and any(0xD800<=ord(c)<0xE000 for c in t.value) for t in toks):
  out.append({'unsupported':True});continue
 out.append({'tokens':[[t.kind,val(t.kind,t.value),t.start,t.end] for t in toks]})
print(json.dumps(out,ensure_ascii=False))
'''

CASES=[
 '', ' ', 'let a = 1 in a', 'let 売上 = Table.SelectRows(#"前の手順", each [金額] > 100) in 売上',
 'x // 行の終わりまで\ny', 'x /* 複数\n行 */ y', 'x /* 閉じない', '"abc"', '"a""b"', '"閉じない', '\n\n"閉じない', '#"a b"', '#"a""b"', '#"閉じない',
 '#', '# ', '#(', '#table', '#date(2026,1,2)', '#shared', '#"x" #"y"',
 '"#(cr)#(lf)#(tab)#(#)"', '"#(CR,LF)"', '"#( cr , tab )"', '"#(000D)"', '"#(0041)#(00000042)"', '"#(zzzz)"', '"#()"', '"#(0041"', '"#(110000)"', '"#(00110000)"', '"#(D800)"',
 '1', '007', '1.5', '.5', '1.', '1..2', '1...2', '1e3', '1E+3', '1e-3', '1e', '1e+', '1.5e2', '0x1F', '0XFF', '0x', '0xg', '0x7FFFFFFFFFFFFFFF', '0x8000000000000000', '0xFFFFFFFFFFFFFFFFFFFF',
 '9223372036854775807', '9223372036854775808', '123456789012345678901234567890', '1e400', '1e-400', '9007199254740992.0', '9007199254740991.0', '1.0', '100e-2', '0.1', '3.14159265358979',
 '１２３', '１．５', '１e２', '²', '1²', '²3', '①', '⑴', '1⑴', '٣٤', '١٢٣٫٤',
 'a.b', 'a.b.c', 'a. b', 'a.1', 'Table.SelectRows', '_x', '_1', 'x_y', '名前.列', 'a‿b', 'é', 'é', 'Ⅻ', '𠮷野家', 'a\u200db',
 'and as each else error false if in is let meta not null or otherwise section shared then true try type catch', 'Let LET', 'ifx',
 '=> <= >= <> .. ?? ... = < > + - * / & ( ) [ ] { } , ; ! ? @', '..', '...', '....', '.. .', '1..', '..1', '.5..',
 '[売上$]', '[a#b]', '$', '%', '^', '~', '`', '\\', '|', ':', "'", '‘', '😀', '[😀]',
 '\ufeffx', 'x\u3000y', 'x\u00a0y', 'x\u2028y', 'x\x1cy', 'x\x85y', '\x00', 'x\ty\rz\nw',
 'let\n  Source = Folder.Files("C:\\data"),\n  Filtered = Table.SelectRows(Source, each [Extension] = ".csv")\nin\n  Filtered',
 '// コメントだけ', '/* a */ /* b */', '/**/', '/*/', '//', 'a//b\nc',
]
ALPHABET=list('abAZ_09.#"/*()[],;=<>+-&?@!:$ \n\t')+list('あ売ー１２²①⑴٣Ⅻ')+['\u0301','\u200d','‿','\u3000','\ufeff','😀','é','//','/*','*/','#(','cr','0x','..','...','e+','"#(cr)"','""']


class MLexTest(unittest.TestCase):
 @classmethod
 def setUpClass(cls):
  cls.exe=core_exe()
  if not cls.exe:raise AssertionError(f'Rust の答え口（desktop/target/debug/{EXE}）がありません。先に `cd desktop && cargo build --locked` を流してください')
  cls.py=ref_python()

 def rust(self,fn,args):
  r=subprocess.run([str(self.exe),'call'],input=json.dumps({'fn':fn,'args':args},ensure_ascii=False)+'\n',capture_output=True,text=True,encoding='utf-8',timeout=600)
  self.assertEqual(r.returncode,0,r.stderr[-2000:])
  a=json.loads(r.stdout.strip().splitlines()[-1])
  self.assertTrue(a['ok'],a)
  return a['result']

 def python(self,code,stdin='',*args):
  def live():
   r=subprocess.run([self.py,'-c',code,str(ROOT),*args],input=stdin,capture_output=True,text=True,encoding='utf-8',timeout=600)
   self.assertEqual(r.returncode,0,r.stderr[-2000:])
   return json.loads(r.stdout.strip().splitlines()[-1])
  # 段 9d: Python の答えは、写し取った固定の値（tests/parity/expected）で比べる（Windows・取り直しのときだけ生の Python）。台本の文字は鍵に入る
  return golden.answer(__name__,'python',{'stdin':stdin,'args':list(args)},None,live,salt=code)

 def test_char_tables_match_python(self):
  rs=self.rust('pychar_ranges',{});py=self.python(PY_RANGES)
  un=rs['unassigned']
  def assigned(cp):
   lo,hi=0,len(un)
   while lo<hi:
    mid=(lo+hi)//2
    if un[mid][1]<cp:lo=mid+1
    else:hi=mid
   return not(lo<len(un) and un[lo][0]<=cp)
  def members(rngs):
   s=set()
   for a,b in rngs:s.update(range(a,b+1))
   return s
  for key in ('isalpha','isdigit','isdecimal','isnumeric','isalnum','isspace','id_extra'):
   a,b=members(rs[key]),members(py[key])
   diff=sorted(cp for cp in a^b if assigned(cp))
   self.assertEqual(diff,[],f'{key}: Rust の表（Unicode {rs["version"]}）と Python（{py["version"]}）で違う字 {[hex(c) for c in diff[:10]]}')
  rv={cp:v for cp,v in rs['digit_value']};pv={cp:v for cp,v in py['digit_value']}
  self.assertEqual({cp:v for cp,v in rv.items() if assigned(cp)},{cp:v for cp,v in pv.items() if assigned(cp)},'数字の値')

 def tokens(self,sources):
  return self.rust('m_tokenize',{'sources':sources}),self.python(PY_TOKENS,json.dumps(sources,ensure_ascii=False))

 def check(self,sources):
  rs,py=self.tokens(sources)
  self.assertEqual(len(rs),len(py))
  for src,r,p in zip(sources,rs,py):
   if r.get('unsupported') or p.get('unsupported'):continue
   self.assertEqual(r,p,f'式 {src!r}')

 def test_handwritten_sources(self):
  self.check(CASES)

 def test_random_sources(self):
  rnd=random.Random(20261202)
  sources=[''.join(rnd.choice(ALPHABET) for _ in range(rnd.randint(1,14))) for _ in range(6000)]
  self.check(sources)

 def test_numbers_are_python_numbers(self):
  rs,_=self.tokens(['9007199254740991.0','9007199254740992.0','1e3','0.1','12345678901234567890'])
  vals=[r['tokens'][0][1] for r in rs]
  self.assertEqual(vals[0],{'i':'9007199254740991'},'整数で表せる小数は整数にそろえる')
  self.assertEqual(vals[1],{'f':struct.pack('>d',9007199254740992.0).hex()},'2^53 以上は小数のまま')
  self.assertEqual(vals[2],{'i':'1000'});self.assertEqual(vals[3],{'f':struct.pack('>d',0.1).hex()});self.assertEqual(vals[4],{'i':'12345678901234567890'})

 def test_syntax_error_messages(self):
  rs,_=self.tokens(['a /* b','\n"abc','# '])
  self.assertEqual([r['error']['message'] for r in rs],['1行3文字目: コメント /* が閉じていません','2行1文字目: 文字列 " が閉じていません','1行1文字目: # の後ろが読めません'])
  self.assertEqual([(r['error']['line'],r['error']['col']) for r in rs],[(1,3),(2,1),(1,1)])


if __name__=='__main__':unittest.main()
