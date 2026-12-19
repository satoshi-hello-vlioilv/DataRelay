"""Rust へ移したルートが、Python と同じ答えを返すか（Rust を主にする移行の評価・2.15.0〜。migration/FEASIBILITY.md §14）。

移したルートの Python の受け口は、最後の段まで「振る舞いの基準」として残す。ここで同じ問い合わせを
Python（Flask の受け口をプロセスの中で呼ぶ）と Rust（desktop/core の datarelay-core answer）の両方へ送り、
番号と本文の JSON を比べる。場合は tests/parity/cases.json と、抽出期間の組み合わせ（ここで作る）。

Rust の答え口は `cd desktop && cargo build --locked` で desktop/target/debug/datarelay-core にできる
（CI は release）。見つからなければ止める（黙って飛ばすと、比べていないのに通ってしまう）。
実行: python -m unittest tests.test_rust_parity -v
"""
import itertools,json,os,re,subprocess,sys,tempfile,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path.insert(0,str(ROOT/'tests'))
import golden  # noqa: E402
import golden_cmp  # noqa: E402
CASES=ROOT/'tests'/'parity'/'cases.json'
EXE='datarelay-core'+('.exe' if os.name=='nt' else '')

def core_exe():
 if os.environ.get('DATARELAY_CORE'):return Path(os.environ['DATARELAY_CORE'])
 found=[p for p in (ROOT/'desktop'/'target'/k/EXE for k in ('debug','release')) if p.is_file()]
 return max(found,key=lambda p:p.stat().st_mtime) if found else None

def core_routes():
 """Rust が答えるルート（desktop/core/src/routes.rs の ROUTES）。"""
 src=(ROOT/'desktop'/'core'/'src'/'routes.rs').read_text(encoding='utf-8')
 table=src[src.index('pub const ROUTES'):]
 table=table[:table.index('];')]
 return [f'{m} {p}' for m,p in re.findall(r'\("(GET|POST|PUT|DELETE)", "(/[^"]*)", ',table)]

def matches(route,method,path):
 m,pat=route.split(' ',1)
 if m!=method:return False
 return re.fullmatch(re.sub(r'<[^>]+>','[^/]+',re.escape(pat).replace(r'\<','<').replace(r'\>','>')),path) is not None

def period_sweep():
 """抽出期間の組み合わせ（当てる先×範囲の形×単位×ずらし×日付の書き方）。月の末日・年をまたぐ・前後が逆を含む。"""
 out=[]
 samples=['2026/1/1','2026/01/01','20260101','2026-1-1','2026.01.01',' 2026/1/1 00:00:00','x','','2026/11','２０２６/１/１']
 for target,rng,unit in itertools.product(('cond','point'),('between','from','to'),('month','day')):
  for fo,to in ((-3,-1),(0,0),(-14,2),(5,-5),(-120,0),(-1000,13)):
   for s in samples[:3] if target=='point' else samples:
    out.append({'name':f'期間 {target}/{rng}/{unit} {fo}..{to} {s!r}','method':'POST','path':'/api/period-preview',
                'body':{'target':target,'range':rng,'unit':unit,'from_offset':fo,'to_offset':to,'sample':s,'control_point':'CP','cond_item':'日付'},'ignore':['now']})
 return out

PY=r"""
import json,sys
sys.path[:0]=[sys.argv[1],sys.argv[1]+'/lib']
import app
t=app.app.test_client();out=[]
for c in json.loads(sys.stdin.read()):
 kw={'data':c['raw'].encode('utf-8'),'content_type':'application/json'} if 'raw' in c else ({'json':c['body']} if 'body' in c else {})
 if 'body' in c and c['body'] is None:kw={'data':b'null','content_type':'application/json'}
 r=t.open(c['path'],method=c['method'],**kw)
 out.append({'status':r.status_code,'body':r.get_data(as_text=True)})
print(json.dumps(out,ensure_ascii=False))
"""

def test_env(d):
 """Python と Rust に渡す同じ環境（確かめる用の置き場。本物の設定には触らない）。"""
 env=dict(os.environ,NAVI_LOCAL_ROOT=str(d/'local'),NAVI_DATA_ROOT=str(d/'data'),NAVI_CONFIG_DIR=str(d/'data'/'Config'),
          NAVI_SECRET_FILE=str(d/'local'/'s.json'),DATARELAY_NO_BOOT='1',PYTHONIOENCODING='utf-8',USERNAME='parity')
 env.pop('USER',None)
 return env

def ask_python(cases,env):
 r=subprocess.run([sys.executable,'-c',PY,str(ROOT)],input=json.dumps(cases,ensure_ascii=False),env=dict(env,**golden.py_env(__name__)),cwd=str(ROOT),capture_output=True,text=True,encoding='utf-8',timeout=300)
 if r.returncode:raise AssertionError(r.stderr[-3000:])
 return json.loads(r.stdout.strip().splitlines()[-1])

def ask_rust(exe,cases,env):
 lines=[]
 for c in cases:
  body=c['raw'] if 'raw' in c else (json.dumps(c['body'],ensure_ascii=False) if 'body' in c else '')
  lines.append(json.dumps({'method':c['method'],'path':c['path'],'query':'','body':body},ensure_ascii=False))
 r=subprocess.run([str(exe),'answer','--base',str(ROOT)],input='\n'.join(lines)+'\n',env=dict(env,**golden.now_env(__name__)),cwd=str(ROOT),capture_output=True,text=True,encoding='utf-8',timeout=120)   # 段 9g: 写しと比べる道は Rust の「いま」を写した日に決める
 if r.returncode:raise AssertionError(r.stderr[-3000:])
 return [json.loads(x) for x in r.stdout.splitlines() if x.strip()]

def comparable(body,ignore,resolve=False):
 v=json.loads(body)
 if resolve and sys.platform.startswith('linux') and isinstance(v,dict) and isinstance(v.get('value'),str) and isinstance(v.get('base'),str):
  # 相対にした書き方（..\\..\\ の数）は、基準と置き場の共通の親の深さで変わる（写した場所と流す場所が違うと変わる）。基準から辿った先の場所で比べる
  import posixpath
  v['value']=posixpath.normpath(v['base'].replace('\\','/')+'/'+v['value'].replace('\\','/'))
 if isinstance(v,dict):
  for k in ignore:v.pop(k,None)
 return v


# 写し（Linux）の答えが、Windows の置き場の並び（作業フォルダーが D:、一時フォルダーが C:）では成り立たない場合。
# 実測（PR #255 の Windows CI 4 回目）: 別のドライブへは相対の道を作れず、Rust は 400（写しは 200）。生の Python との並走（DATARELAY_GOLDEN_USE=live）で、この場合も確かめている
OS_CASES={'パス（絶対→相対）'}


class RustParityTest(unittest.TestCase):
 @classmethod
 def setUpClass(cls):
  exe=core_exe()
  if not exe:raise AssertionError(f'Rust の答え口（desktop/target/debug/{EXE}）がありません。先に `cd desktop && cargo build --locked` を流してください')
  cls.cases=json.loads(CASES.read_text(encoding='utf-8'))['cases']+period_sweep()
  cls.tmp=tempfile.TemporaryDirectory();t=Path(cls.tmp.name).resolve();env=test_env(t)
  # 段 9b: Python の答えは、写し取った固定の値（tests/parity/expected/test_rust_parity.json.gz）で比べる（Linux だけ。写しが無い・Windows では生の Python）
  cls.py=golden.answer(__name__,'routes',cls.cases,t,lambda:ask_python(cls.cases,env),salt=PY,dirs=True);cls.rs=ask_rust(exe,cls.cases,env)

 @classmethod
 def tearDownClass(cls):cls.tmp.cleanup()

 def test_same_answers(self):
  self.assertEqual(len(self.py),len(self.cases));self.assertEqual(len(self.rs),len(self.cases))
  golden.use_gold('test_rust_parity')   # 写しを使うなら、以後の比べ方は許し付き（setUpClass で使った印は、試験が始まるときに消える）
  bad=[]
  gold_os=golden.use_gold('test_rust_parity') and not sys.platform.startswith('linux')
  for c,p,r in zip(self.cases,self.py,self.rs):
   if gold_os and c['name'] in OS_CASES:continue
   if r['status']==0:bad.append(f"{c['name']}: Rust が答えない（ROUTES に無い）");continue
   if p['status']!=r['status']:bad.append(f"{c['name']}: 番号 Python={p['status']} Rust={r['status']}");continue
   if c.get('compare','json')=='json':
    a,b=comparable(p['body'],c.get('ignore',[]),c.get('resolve_value',False)),comparable(r['body'],c.get('ignore',[]),c.get('resolve_value',False))
    if not golden_cmp.loose_equal(a,b):
     diff={k:(a.get(k),b.get(k)) for k in set(a)|set(b) if a.get(k)!=b.get(k)} if isinstance(a,dict) and isinstance(b,dict) else (a,b)
     bad.append(f"{c['name']}: {json.dumps(diff,ensure_ascii=False)[:400]}")
  self.assertEqual(bad,[],f'{len(bad)}件で Python と Rust の答えが違う')

 def test_every_core_route_is_compared(self):
  """Rust へ移したルートは、どれも1件以上の場合で比べている（移したのに比べ忘れることを防ぐ）。"""
  elsewhere=json.loads(CASES.read_text(encoding='utf-8')).get('covered_elsewhere',{})
  for route,where in elsewhere.items():
   f=ROOT/where.split('（')[0]
   self.assertTrue(f.is_file() and route.split(' ',1)[1] in f.read_text(encoding='utf-8'),f'{route} を比べているはずの {f} に、そのルートが無い')
  missing=[x for x in core_routes() if x not in elsewhere and not any(matches(x,c['method'],c['path']) for c in self.cases)]
  self.assertEqual(missing,[])

 def test_sweep_is_wide(self):
  self.assertGreater(len(self.cases),300)

 def test_rust_lists_the_same_routes(self):
  """答え口が名乗るルートと、ROUTES の表（この試験と route_plan の試験が読む物）が同じ。"""
  r=subprocess.run([str(core_exe()),'routes'],capture_output=True,text=True,encoding='utf-8',timeout=60)
  self.assertEqual(json.loads(r.stdout),core_routes())
