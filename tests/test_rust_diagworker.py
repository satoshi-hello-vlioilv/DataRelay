"""DLL の診断ワーカー（desktop/core/src/diagworker.rs）と、クエリの材料の場所のワーカー（queryinputs.rs）が、Python（lib/api_worker.py の diag・query_inputs）と
同じ答えになるか。どちらも `datarelay-core --navi-worker payload.json`（製品の窓の exe も同じ入り口）で動く。環境変数 DATARELAY_DIAG_WORKER・
DATARELAY_QUERY_WORKER は、未指定なら Rust のワーカー（2.176.0〜）、python と書いた PC だけ Python のワーカー（逃げ道）。

診断: 偽の DLL（desktop/fakenavi。`SymNaviA.dll` の名前で置く）を、Python は本物の app.process_api_diag（Windows 専用の所（WinDLL・os.name）だけ差し替えて、
本物の NavigatorApi.__init__ を Linux で動かす）、Rust は ワーカーで読ませ、答え（elapsed を除く）を比べる。探す候補の記録・選んだ理由の文も、本物の __init__ と突き合わせる。
PE の bit 数・Windows の道の書き方は Windows の CI が実物で確かめる。
材料の場所: 同じ置き場に登録したクエリの式から、Python の navi_mrun.job_inputs と同じ道が出るか。式を読めない・クエリが無い・相対の道・環境変数入りの道も。
親の側（環境変数で Rust の入り口へ切り替えること）は、作り物の実行ファイルで確かめる。
実行: python -m unittest tests.test_rust_diagworker -v
"""
import json,os,subprocess,sys,tempfile,types,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path[:0]=[str(ROOT),str(ROOT/'lib'),str(ROOT/'tests')]
import golden,materials  # noqa: E402
from test_rust_parity import core_exe  # noqa: E402
from test_rust_navi import fake_dll  # noqa: E402

DIAG_PY=r"""
import ctypes,json,os,sys,types
sys.path[:0]=[sys.argv[1],sys.argv[1]+'/lib']
import navigator_api as N
# 本物の NavigatorApi.__init__（候補の並べ方・断り・読み込み・記録）を、そのまま Linux で動かす。Windows 専用の所だけ差し替える（WinDLL→CDLL・os.name・mbcs）
shim=types.SimpleNamespace(**{k:getattr(ctypes,k) for k in dir(ctypes) if not k.startswith('__')});shim.c_long=ctypes.c_int32;shim.WinDLL=ctypes.CDLL
N.ctypes=shim
N.os=types.SimpleNamespace(**{k:getattr(os,k) for k in dir(os) if not k.startswith('__')});N.os.name='nt'
N._ansi=lambda v:str(v).encode('cp932');N.ANSI='cp932'
N.missing_vc_runtime=lambda:[]   # Linux には VC ランタイムの探しようが無い（Rust も Windows 以外は空）
import app
cfg=json.loads(sys.stdin.read())
out=app.process_api_diag(cfg)
out.pop('elapsed',None)
print(json.dumps(out,ensure_ascii=False,default=str))
"""

QUERY_PY=r"""
import json,os,sys
sys.path[:0]=[sys.argv[1],sys.argv[1]+'/lib']
import app,navi_mrun
spec=json.loads(sys.stdin.read())
app.init_settings_db()
ids=[]
for q in spec['queries']:
 if q.get('raw'):
  # 保存では弾かれる壊れた式も、置き場には入りうる（旧版・手で書き換えた物）。直に入れる
  import uuid
  qid=str(uuid.uuid4())
  with navi_mrun.settings_connection() as c:c.execute('INSERT INTO m_queries (id,display_order,name,description,code,output_query,updated_at) VALUES(?,?,?,?,?,?,?)',(qid,99,q['name'],'',q['code'],'','2026-11-01T00:00:00'))
  ids.append(qid);continue
 saved=navi_mrun.save_m_query(q);ids.append(saved['id'] if isinstance(saved,dict) else saved)
app.flush_local_to_master('test')
out=[]
for job in spec['jobs']:
 job=dict(job)
 if isinstance(job.get('query_id'),int):job['query_id']=ids[job['query_id']]
 f,d=navi_mrun.job_inputs(job)
 out.append({'job':job,'files':[str(x) for x in f],'folders':[str(x) for x in d]})
print(json.dumps(out,ensure_ascii=False))
"""


class DiagWorkerTest(unittest.TestCase):
 maxDiff=None

 def run_rust(self,t,payload,extra_env=None):
  p=t/'payload.json';p.write_text(json.dumps(payload,ensure_ascii=False),encoding='utf-8');res=t/'result.json'
  e=dict(os.environ,NAVI_TEST_CODEPAGE='cp932',NAVI_LOCAL_ROOT=str(t/'local'),NAVI_DATA_ROOT=str(t/'data'),NAVI_CONFIG_DIR=str(t/'data'/'Config'),NAVI_WORKER_RESULT=str(res),**(extra_env or {}))
  r=subprocess.run([str(core_exe()),'--navi-worker',str(p)],capture_output=True,text=True,encoding='utf-8',timeout=180,env=e)
  return r.returncode,json.loads(res.read_text(encoding='utf-8'))

 def test_diag_matches_python(self):
  with tempfile.TemporaryDirectory() as tmp:
   t=Path(tmp).resolve();(t/'dll').mkdir();(t/'local').mkdir();(t/'data').mkdir()
   dll=t/'dll'/'SymNaviA.dll';dll.write_bytes(fake_dll().read_bytes())
   for roots in (None,[str(t/'dll')]):
    cfg={'navigator_api_dll':str(dll),'settings':{},'jobs':[]}
    if roots:cfg['navigator_api_search_roots']=roots
    e=dict(os.environ,NAVI_TEST_CODEPAGE='cp932',NAVI_LOCAL_ROOT=str(t/'local'),NAVI_DATA_ROOT=str(t/'data'),NAVI_CONFIG_DIR=str(t/'data'/'Config'),FAKE_DLL=str(dll),PYTHONIOENCODING='utf-8')
    def live(e=e,cfg=cfg):
     r=subprocess.run([sys.executable,'-c',DIAG_PY,str(ROOT)],input=json.dumps(cfg,ensure_ascii=False),capture_output=True,text=True,encoding='utf-8',timeout=180,env=e)
     if r.returncode:raise AssertionError(r.stderr[-2500:])
     return json.loads(r.stdout.strip().splitlines()[-1])
    # 段 9d: Python の答えは、写し取った固定の値（tests/parity/expected）で比べる（Windows・取り直しのときだけ生の Python。偽の DLL の中身は頼みに入れない）
    py=golden.answer(__name__,'diag',{'cfg':cfg},t,live,salt=DIAG_PY)
    code,rs=self.run_rust(t,{'diag':True,'cfg':cfg,'program':str(ROOT)})
    self.assertEqual(code,0);self.assertIsInstance(rs.pop('elapsed'),float)
    self.assertTrue(py['ok'],py)
    norm=lambda v:json.loads(json.dumps(v,ensure_ascii=False).replace(str(t),'<T>'))
    self.assertEqual(norm(rs),norm(py),f'roots={roots}')

 def test_diag_failure_when_no_dll(self):
  with tempfile.TemporaryDirectory() as tmp:
   t=Path(tmp).resolve();(t/'local').mkdir();(t/'dll').mkdir();(t/'data').mkdir()
   code,rs=self.run_rust(t,{'diag':True,'cfg':{'navigator_api_dll':str(t/'dll'/'SymNaviA.dll'),'navigator_api_search_roots':[str(t/'dll')],'settings':{},'jobs':[]},'program':str(ROOT)})
   self.assertEqual(code,2);self.assertFalse(rs['ok']);self.assertIn('SymNaviA.dllを読み込めません',rs['error']);self.assertIn('elapsed',rs)


class QueryInputsTest(unittest.TestCase):
 maxDiff=None
 CASES={
  'file':'let s = File.Contents("C:\\\\data\\\\a.csv") in s',
  'rel':'let s = File.Contents("sub\\\\b.csv"), f = Folder.Files("..\\\\up") in s',
  'many':'let a = Csv.Document(File.Contents("D:\\\\x.csv")), b = Folder.Contents("D:\\\\dir"), c = Folder.Files("\\\\\\\\srv\\\\share\\\\f") in a',
  'dyn':'let p = "C:\\\\a.csv", s = File.Contents(p) in s',
  'env':'let s = File.Contents("%TEMP%\\\\e.csv") in s',
  'none':'let a = 1 in a',
  'broken':'let a = (1 in a',
 }

 def test_matches_python(self):
  with tempfile.TemporaryDirectory() as tmp:
   t=Path(tmp).resolve();(t/'local').mkdir()
   names=list(self.CASES)
   queries=[{'name':n,'code':self.CASES[n],'raw':n=='broken'} for n in names]
   jobs=[{'name':n,'query_id':i} for i,n in enumerate(names)]+[{'name':'無し','query_id':''},{'name':'迷子','query_id':'nope'},{'name':'空白','query_id':'  '}]
   (t/'data').mkdir()
   e=dict(os.environ,DATARELAY_NO_BOOT='1',NAVI_LOCAL_ROOT=str(t/'local'),NAVI_DATA_ROOT=str(t/'data'),NAVI_CONFIG_DIR=str(t/'data'/'Config'),PYTHONIOENCODING='utf-8',TEMP=str(t/'tmpdir'),TMP=str(t/'tmpdir'))
   stdin=json.dumps({'queries':queries,'jobs':jobs},ensure_ascii=False);tc=types.SimpleNamespace(paths=lambda n:(t/'local'/'cache'/'app_settings.sqlite3',t/'data'/'Config'/'app_settings.sqlite3'))
   def live():
    r=subprocess.run([sys.executable,'-c',materials.frozen(QUERY_PY,False,'query'),str(ROOT)],input=stdin,capture_output=True,text=True,encoding='utf-8',timeout=180,env=dict(e,**golden.py_env(__name__)),cwd=str(ROOT))
    if r.returncode:raise AssertionError(r.stderr[-2500:])
    return {'out':json.loads(r.stdout.strip().splitlines()[-1]),'pair':materials.pair_of(tc,'')}
   # Python の答えと、Python が作ったクエリ入りの設定の写し（Rust が読む）は、どちらも写しから置く（段 9l）
   v=golden.answer(__name__,'query',{'stdin':stdin},t,live,salt=QUERY_PY);py=v['out'];materials.restore_pair(tc,'',v['pair'])
   for case in py:
    p=t/'payload.json';p.write_text(json.dumps({'query_inputs':True,'job':case['job'],'program':str(ROOT)},ensure_ascii=False),encoding='utf-8');res=t/'result.json'
    if res.exists():res.unlink()
    r2=subprocess.run([str(core_exe()),'--navi-worker',str(p)],capture_output=True,text=True,encoding='utf-8',timeout=180,env=dict(e,NAVI_WORKER_RESULT=str(res)))
    rs=json.loads(res.read_text(encoding='utf-8'))
    self.assertEqual(r2.returncode,0,(case['job'],rs));self.assertTrue(rs['ok'],rs)
    self.assertEqual({'files':rs['files'],'folders':rs['folders']},{'files':case['files'],'folders':case['folders']},case['job'])
   self.assertTrue(any(c['files'] for c in py) and any(c['folders'] for c in py),'材料の場所が 1 つも出ない試験は意味が無い')


class ParentSwitchTest(unittest.TestCase):
 """親が環境変数で Rust の入り口へ切り替える。作り物の窓の実行ファイルを置くことはせず、payload の組み立てだけ別の試験（test_rust_navidiag・test_rust_runner）が見る。"""
 def test_default_is_rust_and_python_is_the_way_back(self):
  src=(ROOT/'desktop'/'core'/'src'/'worker.rs').read_text(encoding='utf-8')
  self.assertIn('pub fn rust_worker_exe',src)
  self.assertIn('pub fn rust_chosen',src,'種類ごとの選び方は 1 つの関数だけが持つ（既定は Rust、python と書いた時だけ Python）')
  for name,f in (('DATARELAY_DIAG_WORKER','navidiag.rs'),('DATARELAY_QUERY_WORKER','runner.rs')):
   self.assertIn(f'rust_worker_exe("{name}")',(ROOT/'desktop'/'core'/'src'/f).read_text(encoding='utf-8'))


if __name__=='__main__':unittest.main()
