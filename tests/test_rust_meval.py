"""M 言語の評価器（desktop/core/src/mlang/eval.rs。2.50.0・段 6-4）が、Python（lib/navi_m.py の compile_node）と同じか。

式の文字を、Python と Rust で評価して、結果（遅延のフィールドも求めた形）と誤り（文・理由・詳細・どのステップで起きたか）を比べる。
確かめる範囲: let（遅延・循環）・if・関数（引数の数・省略可・閉包・each）・レコード・リスト（範囲）・フィールドと項目の取り出し・
try／otherwise／catch・error・?? ・and／or の三値・not・単項・is／as・型・meta・compile 時の誤り〈同じ名前のフィールドは使わない枝でも出る〉。
標準の関数は、Rust へ移した物だけを比べる（tests/test_rust_mlib.py）。移していない名前は Rust が Unsupported と答える。
Python が落ちる入力と、Rust が扱わない入力は、突き合わせから除く（Python が落ちるのに Rust が答えたら失敗にする）。
実行: python -m unittest tests.test_rust_meval -v

段 9a: Python の答えは、`tests/parity/golden_m/<試験の名前>.json.gz` に写し取った固定の値を読んで比べる（Python は流さない）。
鍵は、頼み（式の並び・now・TZ・row_cap）の SHA-256。作り直す（Python の答えを取り直す）のは、Python が居る PC で
`DATARELAY_GOLDEN=record python -m unittest tests.test_rust_<名前>`（その試験ファイルを丸ごと流す。使った頼みだけを書き直す）。
Rust の答えを意図して変えたときは、作り直さず、写した値を直して理由を PR に書く。
"""
import json,os,random,subprocess,sys,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path.insert(0,str(ROOT/'tests'))
from test_rust_parity import core_exe,EXE  # noqa: E402
from test_rust_paths import ref_python  # noqa: E402
from test_rust_mops import canon  # noqa: E402
import golden  # noqa: E402

PY=r'''
import json,os,struct,sys
from datetime import date,datetime,time,timedelta
sys.path[:0]=[sys.argv[1]+'/lib']
import navi_m,navi_mlib
if os.environ.get('DATARELAY_FIXED_NOW'):   # 段 9g: 写し取るときの「いま」。年のない日付の文字〈navi_mconv の date.today()〉と、Host の時計を決めた日時にする
 import navi_mconv as _mc
 _fd=date.fromisoformat(os.environ['DATARELAY_FIXED_NOW'][:10])
 class _M(type):   # 元の date の値も仲間と見る・作る値は元の date（例外の文に出る型の名前を変えない）
  def __instancecheck__(cls,x):return isinstance(x,date)
  def __subclasscheck__(cls,c):return issubclass(c,date)
 class _D(date,metaclass=_M):
  def __new__(cls,*a):return date(*a)
  @classmethod
  def today(cls):return _fd
 _mc.date=_D
from navi_m import Env,MError,MFunction,MRecord,MTable,MType,MSyntaxError,compile_node,force,parse
LIB=navi_mlib.library()
navi_m._namespaces()
def mt(t):
 return {'kind':t.kind,'nullable':t.nullable,'facet':t.facet,
         'fields':None if t.fields is None else [[n,mt(x)] for n,x in t.fields],
         'item':None if t.item is None else mt(t.item),'open':t.open}
def errj(e):
 return {'message':e.message,'reason':e.reason,'text':str(e),'detail':None if e.detail is None else enc(e.detail)}
def enc(v):
 v=force(v)
 if v is None or isinstance(v,(bool,str)):return v
 if getattr(v,'is_binary',False):return {'binfile':v.path} if v.path else {'bin':v.data().hex()}
 if isinstance(v,int):return {'i':str(v)}
 if isinstance(v,float):return {'f':struct.pack('>d',v).hex()}
 if isinstance(v,list):
  out=[]
  for x in v:
   try:out.append(enc(x))
   except MError as e:out.append({'err':errj(e)})
  return out
 if isinstance(v,MRecord):
  out=[]
  for n in v.names:
   try:out.append([n,enc(v.get(n))])
   except MError as e:out.append([n,{'err':errj(e)}])
  return {'r':out}
 if isinstance(v,MType):return {'type':mt(v)}
 if isinstance(v,MFunction):return {'fn':True}
 if isinstance(v,MTable):
  rows=[]
  for r in v.rows:
   row=[]
   for x in r:
    try:row.append(enc(x))
    except MError as e:row.append({'err':errj(e)})
   rows.append(row)
  return {'tbl':{'cols':list(v.columns),'types':[None if t is None else mt(t) for t in v.types],'rows':rows}}
 if isinstance(v,datetime):return {'dt':v.isoformat()}
 if isinstance(v,date):return {'d':str(v)}
 if isinstance(v,time):return {'t':str(v)}
 if isinstance(v,timedelta):return {'dur':str((v.days*86400+v.seconds)*10**6+v.microseconds)}
 raise TypeError(type(v))
def surrogate(x):
 if isinstance(x,str):return any(0xD800<=ord(c)<0xE000 for c in x)
 if isinstance(x,list):return any(surrogate(i) for i in x)
 if isinstance(x,dict):return any(surrogate(i) for i in x.values())
 return False
out=[]
_NOW=datetime.fromisoformat(os.environ.get('M_NOW') or os.environ.get('DATARELAY_FIXED_NOW') or '') if (os.environ.get('M_NOW') or os.environ.get('DATARELAY_FIXED_NOW')) else None
_CAP=int(os.environ['M_ROW_CAP']) if os.environ.get('M_ROW_CAP') else None
for src in json.loads(sys.stdin.read()):
 host=navi_m.Host(now=_NOW,row_cap=_CAP);navi_m._HOST.set(host)
 try:
  node=parse(src)
  r=enc(compile_node(node)(Env(LIB)))
  out.append({'unsupported':True} if surrogate(r) else {'ok':r})
 except MSyntaxError as e:
  out.append({'syntax':{'message':e.message,'line':e.line,'col':e.col}})
 except MError as e:
  out.append({'error':errj(e)})
 except RecursionError:
  out.append({'unsupported':True})
 except Exception as e:
  out.append({'raises':type(e).__name__})
 if host.notes:out[-1]['notes']=host.notes
 if host.files_read:out[-1]['files']=host.files_read
print(json.dumps(out,ensure_ascii=False))
'''

GOLDEN_DIR=ROOT/'tests'/'parity'/'golden_m'   # 写しの置き場。読み書きの仕組みは tests/golden.py（段 9b でルート・ワーカーの試験と共通にした）
RECORD=golden.RECORD

def _use_gold(mod):return golden.use_gold(mod,GOLDEN_DIR)   # 写した答えで比べるのは Linux だけ（理由は golden.use_gold）

def _gold(mod):return golden.load(mod,GOLDEN_DIR)

def _gold_key(sources,now,tz,row_cap):return golden.key_of(sources,now,tz,row_cap)

def _gold_put(mod,key,value):
 golden.load(mod,GOLDEN_DIR)[key]=value;golden._DIRTY.add((str(GOLDEN_DIR),mod))


CASES=[
 '1', '1 + 2 * 3', '7 / 2', '6 / 3', '1 / 0', '-1 / 0', '0 / 0', '"a" & "b"', '"a" + "b"', '1 + null', 'null & "a"', '{1,2} & {3}', '[a=1] & [b=2]', '[a=1] & [a=2]',
 '1 = 1.0', '"a" < "b"', '1 < "a"', 'null < 1', 'true < false', '{1} = {1}', '[a=1,b=2] = [b=2,a=1]',
 'not true', 'not null', 'not 1', '-3', '-null', '-"a"', '+5', 'not not true',
 'true and false', 'false and error "x"', 'true or error "x"', 'null and false', 'null and true', 'null or true', 'null or false', '1 and true', 'true and 1', 'false or 1', 'true or 1', 'false and 1',
 'null ?? 1', '1 ?? error "x"', 'null ?? null ?? 3', '(null ?? 1) + 1',
 'if true then 1 else 2', 'if null then 1 else 2', 'if 1 then 1 else 2', 'if false then error "x" else 3', 'if true then 1 else error "x"',
 'let a = 1 in a', 'let a = 1, b = a + 1 in b', 'let a = 1, b = 2 in a + b', 'let a = b, b = 1 in a', 'let a = a in a', 'let a = b, b = a in a', 'let a = 1 in let a = 2 in a', 'let a = 1 in let b = a in let a = 3 in a + b',
 'let a = error "x", b = 1 in b', 'let a = error "x" in a', 'let a = 1 / "x" in a', 'let a = 1, b = a / "x" in b', 'let a = (let b = error "y" in b) in a', 'let a = error "x", b = a in b', 'let a = error "x", b = try a otherwise 5 in b',
 'let f = (x) => x + 1 in f(2)', 'let f = (x, y) => x * y in f(3, 4)', 'let f = (x, optional y) => y ?? x in f(1)', 'let f = (x, optional y) => y ?? x in f(1, 2)', 'let f = (x, optional y) => y ?? x in f()', 'let f = (x, optional y) => y ?? x in f(1,2,3)',
 'let f = (x) => x in f(1, 2)', '(x) => x', 'let f = () => 1 in f()', 'let add = (x) => (y) => x + y in add(1)(2)', 'let f = (x) => (y) => x in f(1)(2)', '(each _ + 1)(2)', '(each [a])([a = 5])', '(each _)(1, 2)',
 'let fact = (n) => if n <= 1 then 1 else n * fact(n - 1) in fact(10)', 'let fib = (n) => if n < 2 then n else fib(n - 1) + fib(n - 2) in fib(10)', 'let f = (n) => f(n) in 1',
 '1(2)', '"a"(1)', 'null()', '[a=1](2)', 'let f = (x) => x in f(1)(2)',
 '{}', '{1, 2, 3}', '{1..5}', '{3..1}', '{"a".."e"}', '{"a".."ab"}', '{1.5..4.2}', '{1..2, 5, 7..8}', '{true..false}', '{{1}, {2}}', '{1,2,3}{0}', '{1,2,3}{5}', '{1,2,3}{5}?', '{1,2,3}{-1}', '{1,2,3}{"a"}', '{1,2,3}{1.9}', 'null{0}?', 'null{0}', '1{0}',
 '[]', '[a = 1]', '[a = 1, b = a + 1]', '[a = 1, b = a + 1][b]', '[a = 1][a]', '[a = 1][b]', '[a = 1][b]?', '[a = error "x", b = 2][b]', '[a = error "x", b = 2][a]', '[a = b, b = a]', '[a = b, b = a][a]', '[a = 1, a = 2]', 'if true then 1 else [a = 1, a = 2]', '1 + [a=1,a=2]',
 '[a = 1, b = 2][[a]]', '[a = 1, b = 2][[a],[b]]', '[a = 1, b = 2][[c]]', '[a = 1, b = 2][[c]]?', '[a = 1, b = 2][[a],[c]]', '[a=1][[a]]?', 'null[a]', 'null[a]?', '1[a]', '1[a]?', '[[a]]',
 '[a = {1,2}, b = a{0}][b]', '[a = [x = 1]][a][x]', '[a = [x = (y) => y + 1]][a][x](2)', '[f = (x) => x + g, g = 10][f](1)',
 'try 1', 'try error "x"', 'try error "x" otherwise 5', 'try 1 otherwise 5', 'try error "x" catch (e) => e[Message]', 'try error "x" catch () => 5', 'try error "x" catch 1', '(try error "x")[Error][Reason]', '(try error "x")[HasError]', '(try 1)[Value]', '(try 1)[HasError]',
 'try 1 / "a"', 'try [a=1][b]', '(try [a=1][b])[Error][Detail]', '(try zzz)[Error][Detail][Name]', 'try zzz', 'zzz', 'a + 1', '_', '_[a]',
 'error "x"', 'error', 'error 1', 'error null', 'error true', 'error [Message = "m", Reason = "r", Detail = 5]', 'error [Message = "m"]', 'error [Reason = "r"]', 'error []', 'error [Message = null]', 'error [Message = 5]', 'error {1}', 'error error "inner"', 'try error [Message = "m", Reason = "r", Detail = [a = 1]]',
 '1 is number', '1 is text', 'null is number', 'null is nullable number', 'null is null', '"a" is text', '{1} is list', '[a=1] is record', 'true is logical', '(x)=>x is function', '1 is nullable text', '1 is any', '1 is anynonnull', 'null is anynonnull', '1 is Int64.Type', 'type number is type',
 '1 as number', '1 as text', 'null as nullable number', 'null as number', '"a" as any',
 'type number', 'type nullable number', 'type {number}', 'type [a = number]', 'type table [a = number, b = text]', '(type number) = (type number)', '(type number) = (type text)', '(type nullable number) = (type number)',
 '1 meta [x = 1]', '1 meta error "x"', '(1 meta [a=1]) + 1', '1 meta [a=1,a=2]',
 'section S; A = 1;', '"x" & 1', '"x" & null', 'let x = {1,2,3} in x{1}', 'let r = [a = 1] in r[a] + 1', 'let r = [a = 1], s = r & [b = 2] in s[b]', 'let l = {1,2} in l & l',
 'let a = 1, b = error "x", c = a + 2 in c', 'let a = 1, b = error "x", c = b in a', '(let a = error "x" in 1)', 'let a = 1 in error "z"', 'let a = (x) => error "in f" in a(1)', 'let a = (x) => error "in f" in try a(1)',
 'let a = [p = error "x"] in a', 'let a = [p = error "x"] in try a[p]', 'let a = {error "x", 2} in a', 'let a = {1, 2} in a{0} + a{1}',
 '[a = 1, b = [c = a]][b][c]', '[a = 1, b = [a = 2, c = a]][b][c]', 'let a = 1 in [a = 2, b = a][b]', 'let a = 1 in [b = a][b]',
 '0.1 + 0.2', '1e3', '1e400 + 1', '0x10 + 1', '9007199254740993', '9007199254740993 + 1', '9007199254740993 / 3', '2 * 0.5', '3 - 3.0', '-0.0', '-0.0 = 0', '1 / 3',
 '', ' ', '(', '1 +', 'let', '#', '"abc',
]

NAMES=['a','b','x','_']
def gen(rnd,d):
 if d<=0:
  return rnd.choice(['1','2','0','1.5','"s"','""','null','true','false','a','b','x','_','{1,2}','[a=1]','(x)=>x','error "e"','zz'])
 k=rnd.randint(0,21);g=lambda:gen(rnd,d-1)
 if k==0:return f'({g()} {rnd.choice(["+","-","*","/","&","=","<>","<","<=",">",">="])} {g()})'
 if k==1:return f'(not {g()})' if rnd.random()<.5 else f'(-{g()})'
 if k==2:return f'(if {g()} then {g()} else {g()})'
 if k==3:return f'(let a = {g()}, b = {g()} in {g()})'
 if k==4:return f'((each {g()})({g()}))'
 if k==5:return f'(((x) => {g()})({g()}))'
 if k==6:return '{'+', '.join(g() for _ in range(rnd.randint(0,3)))+'}'
 if k==7:return '['+', '.join(f'{rnd.choice(["a","b","c"])} = {g()}' for _ in range(rnd.randint(0,3)))+']'
 if k==8:return f'({g()}[{rnd.choice(["a","b","c"])}]{rnd.choice(["","?"])})'
 if k==9:return f'({g()}{{{g()}}}{rnd.choice(["","?"])})'
 if k==10:return f'(try {g()})'
 if k==11:return f'(try {g()} otherwise {g()})'
 if k==12:return f'(error {g()})'
 if k==13:return f'({g()} ?? {g()})'
 if k==14:return f'({g()} {rnd.choice(["and","or"])} {g()})'
 if k==15:return f'({g()} {rnd.choice(["is","as"])} {rnd.choice(["number","text","nullable number","list","record","logical","any","null"])})'
 if k==16:return f'({g()}[[{rnd.choice(["a","b"])}]]{rnd.choice(["","?"])})'
 if k==17:return f'(try {g()} catch (e) => {g()})'
 if k==18:return f'({{{g()}..{g()}}})'
 if k==19:return f'({g()} meta {g()})'
 if k==20:return f'(let f = (n) => {g()} in f({g()}))'
 return f'({g()})({g()})'


def compare(tc,sources,rs,py):
 """1 式ずつ比べる。比べた数を返す（どちらかが受け持たない式は数えない）。"""
 tc.assertEqual((len(rs),len(py)),(len(sources),)*2);used=0
 for src,r,p in zip(sources,rs,py):
  if r.get('unsupported') or p.get('unsupported'):continue
  if 'raises' in p:tc.fail(f'Python が落ちるのに Rust は答えた: {src!r} → {r} / {p}')
  tc.assertEqual(canon(r),canon(p),f'式 {src!r}');used+=1
 return used


class MEvalTest(unittest.TestCase):
 @classmethod
 def setUpClass(cls):
  cls.exe=core_exe()
  if not cls.exe:raise AssertionError(f'Rust の答え口（desktop/target/debug/{EXE}）がありません。先に `cd desktop && cargo build --locked` を流してください')
  cls.py=ref_python() if not _use_gold(cls.__module__.split('.')[-1]) else None   # 段 9a: 写した答えを使えない（取り直す・Linux 以外・写しが無い）ときだけ Python が要る

 def both(self,sources,now=None,tz=None,row_cap=None):
  """now: 「いま」を固定する時刻（'2026-03-15T10:20:30'。Python は Host(now=…)、Rust は m_eval の now）。tz: TZ の名前（現地時刻の時差の試験）。"""
  import os
  env=dict(os.environ)
  if tz:env['TZ']=tz
  if now:env['M_NOW']=now
  if row_cap:env['M_ROW_CAP']=str(row_cap)
  args={'sources':sources}
  if row_cap:args['row_cap']=row_cap
  if now:args['now']=now
  r=subprocess.run([str(self.exe),'call'],input=json.dumps({'fn':'m_eval','args':args},ensure_ascii=False)+'\n',capture_output=True,text=True,encoding='utf-8',timeout=900,env=env)
  self.assertEqual(r.returncode,0,r.stderr[-2000:])
  a=json.loads(r.stdout.strip().split('\n')[-1]);self.assertTrue(a['ok'],a)
  mod=type(self).__module__.split('.')[-1];g=_gold(mod)
  roots=getattr(self,'gold_roots',())   # 段 9i: 試験が一時フォルダーに作った入力（実ファイル）を読む式。鍵に入力の木の控えを入れ、場所は <T> に直す
  key=_gold_key(sources,now,tz,row_cap) if not roots else golden.key_of(golden.key_sources(sources,*roots),now,tz,row_cap,golden.tree_state(roots[0],**getattr(self,'gold_tree',{})))
  def calm(v):   # 作った・読んだ時刻は決められず流すたびに変わる。「いま」の前後の時刻は印にそろえる（写す物と比べる物の両方）
   if not roots:return v
   if not tz:return golden.calm_now(v)
   from datetime import datetime
   from zoneinfo import ZoneInfo
   return golden.calm_now(v,now=datetime.now(ZoneInfo(tz)).replace(tzinfo=None))
  if not _use_gold(mod):   # 取り直すとき・Linux 以外・写し取った答えが無い試験（実ファイル・EXCEL に依る物）は、Python を流す
   self.assertTrue(self.py,'この試験は写し取った答えが無い。Python が要る（ref_python）')
   p=subprocess.run([self.py,'-c',PY,str(ROOT)],input=json.dumps(sources,ensure_ascii=False),capture_output=True,text=True,encoding='utf-8',timeout=900,env=dict(env,**golden.py_env(mod,GOLDEN_DIR,patch_clock=False)))   # 段 9g: 写し取るときは Python の「いま」・hash の種を決める（時計は下の PY が決める）
   self.assertEqual(p.returncode,0,p.stderr[-2000:])
   if RECORD:
    v=json.loads(p.stdout.strip().split('\n')[-1])
    if roots:v=golden.tok(calm(v),*roots)
    _gold_put(mod,key,v)
    if roots:return calm(a['result']),golden.untok(v,roots[0])
   else:return calm(a['result']),calm(json.loads(p.stdout.strip().split('\n')[-1]))   # 生の Python と比べる道も、「いま」の前後の時刻は印にそろえる（同時に動く 2 つの間で 1 秒ずれうる）
  elif key not in g:
   self.fail(f'写し取った Python の答えがありません（{mod}。式 {len(sources)} 件・now={now}・tz={tz}）。Python が居る PC で DATARELAY_GOLDEN=record を付けて、その試験ファイルを丸ごと流して作り直してください'
             f'。鍵の材料（はじめだけ。OS で変わる物が混ざっていないかを見る）: {str(golden.key_sources(sources[:1],*roots))[:300]}'+(f' / {str(golden.tree_state(roots[0],**getattr(self,"gold_tree",{})))[:1500]}' if roots else ''))
  if roots:return calm(a['result']),golden.untok(g[key],roots[0])
  return a['result'],g[key]

 def check(self,sources,now=None,tz=None,row_cap=None):
  return compare(self,sources,*self.both(sources,now,tz,row_cap))

 def test_handwritten_sources(self):
  self.assertGreater(self.check(CASES),len(CASES)*0.93)

 def test_random_programs(self):
  rnd=random.Random(20261203)
  sources=[gen(rnd,rnd.randint(1,4)) for _ in range(5000)]
  self.assertGreater(self.check(sources),len(sources)*0.9)

 def test_deep_recursion_is_not_a_crash(self):
  """深すぎる再帰は、Rust は落ちずに Unsupported を返す（Python は誤りか RecursionError）。"""
  rs,_=self.both(['let f = (n) => if n = 0 then 0 else 1 + f(n - 1) in f(100000)'])
  self.assertEqual(rs[0],{'unsupported':True})

 def test_step_is_named_in_the_error_text(self):
  rs,py=self.both(['let a = 1, b = a / "x" in b'])
  self.assertEqual(rs,py);self.assertTrue(rs[0]['error']['text'].startswith('ステップ「b」: '),rs[0])


if __name__=='__main__':unittest.main()
