"""M 言語の値と基本の演算（desktop/core/src/mlang/ops.rs。2.49.0・段 6-3）が、Python（lib/navi_m.py）と同じか。

値の組み合わせ（null・真偽・整数・小数〈NaN・無限・-0.0・2^53 の境目を含む〉・字・リスト・レコード・型）を総当たりにして、
type_name・is_type・equal・compare・四則・& ・not・単項の -・x{…}・x[…]・x[[…]]・並べ替えの順・誤りの文に書く値の形を、
答えと誤りの文（message・reason）まで比べる。整数は 128 ビットまで。Python が落ちる入力（int(nan) など）と、
Rust が扱わない入力（2^53 以上の整数の割り算・リストの repr）は、突き合わせから除く（Rust は Unsupported と答えること）。
実行: python -m unittest tests.test_rust_mops -v
"""
import itertools,json,random,struct,subprocess,sys,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path.insert(0,str(ROOT/'tests'))
import golden  # noqa: E402
from test_rust_parity import core_exe,EXE  # noqa: E402
from test_rust_paths import ref_python  # noqa: E402

PY=r'''
import json,math,struct,sys
sys.path[:0]=[sys.argv[1]+'/lib']
import navi_m
from navi_m import MType,MRecord,MError
def dec(x):
 if isinstance(x,list):return [dec(i) for i in x]
 if isinstance(x,dict):
  if 'i' in x:return int(x['i'])
  if 'f' in x:return struct.unpack('>d',bytes.fromhex(x['f']))[0]
  if 'r' in x:
   names=[p[0] for p in x['r']];return MRecord(names,[dec(p[1]) for p in x['r']])
  t=x['type'];return MType(t['kind'],t['nullable'],t['facet'],None,None,False)
 return x
def enc(v):
 if v is None or isinstance(v,(bool,str)):return v
 if isinstance(v,int):return {'i':str(v)}
 if isinstance(v,float):return {'f':struct.pack('>d',v).hex()}
 if isinstance(v,list):return [enc(i) for i in v]
 if isinstance(v,MRecord):return {'r':[[n,enc(v.raw(n))] for n in v.names]}
 if isinstance(v,MType):return {'type':{'kind':v.kind,'nullable':v.nullable,'facet':v.facet,'fields':None,'item':None,'open':v.open}}
 raise TypeError(type(v))
def run(c):
 a=[dec(x) for x in c['args']];op=c['op'];x=a[0] if a else None;y=a[1] if len(a)>1 else None
 if op=='type_name':return navi_m.type_name(x)
 if op=='is_type':return navi_m.is_type(x,y)
 if op=='equal':return navi_m.equal(x,y)
 if op=='compare':return navi_m.compare(x,y)
 if op=='truthy':return navi_m.truthy(x)
 if op=='arith':return enc(navi_m._arith(c['extra'],x,y))
 if op=='concat':return enc(navi_m.concat(x,y))
 if op=='not':return enc(navi_m._not(x))
 if op=='neg':return enc(navi_m._neg(x))
 if op=='item':return enc(navi_m.item_of(x,y,c.get('flag',False)))
 if op=='field':return enc(navi_m.field_of(x,c['extra'],c.get('flag',False)))
 if op=='project':return enc(navi_m.project(x,c['extra'].split('\x01'),c.get('flag',False)))
 if op=='show':return navi_m._show(x)
 if op=='sort':return sorted(range(len(a)),key=lambda i:navi_m.sort_key(a[i]))
 raise KeyError(op)
out=[]
for c in json.loads(sys.stdin.read()):
 try:
  r=run(c)
  out.append({'ok':enc(r) if op_is_value(r) else r} if False else {'ok':r})
 except MError as e:
  out.append({'error':{'message':e.message,'reason':e.reason,'text':str(e),'detail':None if e.detail is None else enc(e.detail)}})
 except Exception as e:
  out.append({'raises':type(e).__name__})
print(json.dumps(out,ensure_ascii=False))
'''.replace("out.append({'ok':enc(r) if op_is_value(r) else r} if False else {'ok':r})","out.append({'ok':r})")


def canon(x):
 """NaN は、符号ビットなど、演算の機械で決まる違いがある。NaN どうしは同じ物として比べる。"""
 if isinstance(x,list):return [canon(i) for i in x]
 if isinstance(x,dict):
  if 'f' in x and len(x)==1:
   v=struct.unpack('>d',bytes.fromhex(x['f']))[0]
   return {'f':'nan'} if v!=v else x
  return {k:canon(v) for k,v in x.items()}
 return x


def f(x):return {'f':struct.pack('>d',x).hex()}
def i(n):return {'i':str(n)}
def rec(*pairs):return {'r':[[n,v] for n,v in pairs]}
def ty(kind,nullable=False,facet=None):return {'type':{'kind':kind,'nullable':nullable,'facet':facet,'fields':None,'item':None,'open':False}}

NAN=float('nan')
POOL=[None,True,False,i(0),i(1),i(-1),i(2),i(3),i(7),i(2**53-1),i(2**53),i(2**53+1),i(-2**53),i(10**20),
      f(0.0),f(-0.0),f(0.5),f(1.0),f(2.5),f(-2.5),f(1e300),f(1e-320),f(float('inf')),f(float('-inf')),f(NAN),f(9007199254740992.0),f(1.0e16),f(3.0),
      '','a','b','あ','ab','A','1',
      [],[i(1)],[i(1),i(2)],[[i(1)]],[None],
      rec(('a',i(1)),('b',i(2))),rec(),rec(('b',i(1)),('a',i(2))),rec(('a',i(1)),('a',i(2))),rec(('x',[i(1)])),
      ty('number'),ty('number',True),ty('text'),ty('number',False,'Int64'),ty('any'),ty('null'),ty('anynonnull'),ty('list'),ty('record'),ty('logical')]
TYPES=[x for x in POOL if isinstance(x,dict) and 'type' in x]


class MOpsTest(unittest.TestCase):
 @classmethod
 def setUpClass(cls):
  cls.exe=core_exe()
  if not cls.exe:raise AssertionError(f'Rust の答え口（desktop/target/debug/{EXE}）がありません。先に `cd desktop && cargo build --locked` を流してください')
  cls.py=ref_python()

 def both(self,cases):
  r=subprocess.run([str(self.exe),'call'],input=json.dumps({'fn':'m_ops','args':{'cases':cases}},ensure_ascii=False)+'\n',capture_output=True,text=True,encoding='utf-8',timeout=600)
  self.assertEqual(r.returncode,0,r.stderr[-2000:])
  a=json.loads(r.stdout.strip().splitlines()[-1]);self.assertTrue(a['ok'],a);rs=a['result']
  def live():
   p=subprocess.run([self.py,'-c',PY,str(ROOT)],input=json.dumps(cases,ensure_ascii=False),capture_output=True,text=True,encoding='utf-8',timeout=600)
   self.assertEqual(p.returncode,0,p.stderr[-2000:])
   return json.loads(p.stdout.strip().splitlines()[-1])
  return rs,golden.answer(__name__,'m_ops',cases,None,live,salt=PY)   # 段 9c: 写し取った Python の答えで比べる（Linux だけ。理由は tests/golden.py）

 def check(self,cases):
  rs,py=self.both(cases);self.assertEqual(len(rs),len(py));used=0
  for c,r,p in zip(cases,rs,py):
   if r.get('unsupported'):continue
   if 'raises' in p:self.fail(f'Python が落ちるのに Rust は答えた: {c} → {r} / {p}')
   self.assertEqual(canon(r),canon(p),f'{c}');used+=1
  return used

 def test_binary_operations_over_the_pool(self):
  cases=[]
  for a,b in itertools.product(POOL,POOL):
   for op in ('equal','compare'):cases.append({'op':op,'args':[a,b]})
   for sym in ('+','-','*','/'):cases.append({'op':'arith','extra':sym,'args':[a,b]})
   cases.append({'op':'concat','args':[a,b]})
  used=self.check(cases);self.assertGreater(used,len(cases)*0.97)

 def test_unary_and_type_operations(self):
  cases=[]
  for a in POOL:
   for op in ('type_name','truthy','not','neg','show'):cases.append({'op':op,'args':[a]})
   for t in TYPES:cases.append({'op':'is_type','args':[a,t]})
  self.check(cases)

 def test_item_field_project(self):
  keys=[i(0),i(1),i(2),i(-1),i(5),f(1.0),f(1.9),f(-0.5),f(float('inf')),f(NAN),'a',None,True]
  cases=[]
  for t in POOL:
   for k in keys:
    for flag in (False,True):cases.append({'op':'item','args':[t,k],'flag':flag})
   for name in ('a','b','x','無い'):
    for flag in (False,True):
     cases.append({'op':'field','args':[t],'extra':name,'flag':flag})
     cases.append({'op':'project','args':[t],'extra':name,'flag':flag})
     cases.append({'op':'project','args':[t],'extra':'a\x01b','flag':flag})
     cases.append({'op':'project','args':[t],'extra':'b\x01無い','flag':flag})
  used=self.check(cases);self.assertGreater(used,len(cases)*0.95)

 def test_sort_order(self):
  scalars=[x for x in POOL if x is None or isinstance(x,(bool,str)) or (isinstance(x,dict) and ('i' in x or 'f' in x))]
  rnd=random.Random(20261203)
  cases=[{'op':'sort','args':[rnd.choice(scalars) for _ in range(rnd.randint(2,9))]} for _ in range(3000)]
  self.assertEqual(self.check(cases),len(cases))

 def test_integer_and_float_are_compared_exactly(self):
  """Python は整数と小数を丸めずに比べる（2^53+1 は 2^53.0 と等しくない）。"""
  cases=[{'op':'equal','args':[i(2**53+1),f(9007199254740992.0)]},{'op':'compare','args':[i(2**53+1),f(9007199254740992.0)]},
         {'op':'compare','args':[f(9007199254740992.0),i(2**53+1)]},{'op':'equal','args':[i(2**53),f(9007199254740992.0)]}]
  rs,py=self.both(cases);self.assertEqual(rs,py)
  self.assertEqual([x['ok'] for x in rs],[False,1,-1,True])


if __name__=='__main__':unittest.main()
