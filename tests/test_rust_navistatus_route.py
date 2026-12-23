"""Navigator API の状態の診断（GET /api/navigator-api-status。desktop/core/src/navidiag.rs・段 N2b-2）が、Python（lib/navi_web.py）と同じ結果になるか。

DLL を読み込む作業は別プロセスのワーカー（lib/api_worker.py）が行い、Rust は受け口の全体（覚え・失敗の組み立て・問題の一覧・準備状況）を受け持つ。
比べる物:
  1. 失敗の道（Linux には SymNaviA.dll を読み込めないので、本物のワーカーが失敗を返す）: 覚えの読み書き・?full=1・探し方を変えたときの無効化
  2. 成功の道: 決まった結果を返すワーカーに差し替え（Python は run_api_diag_worker を、Rust は偽の lib/api_worker.py を差し替える）、覚えの署名が効くこと
  3. ワーカーが結果を書かずに落ちたときの文面
同じ設定の写しを 2 つ用意して、同じ問い合わせを同じ順で流し、答えと覚えの中身を比べる。
実行: python -m unittest tests.test_rust_navistatus_route -v
"""
import json,os,re,sys,tempfile,unittest
from pathlib import Path

sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import fakeworker  # noqa: E402
import materials  # noqa: E402
import test_rust_save  # noqa: E402
import test_rust_writes as W  # noqa: E402
from test_rust_config import MAKE,full_cfg  # noqa: E402

post,NOW,ASK=W.post,W.NOW,W.ASK
ROOT=Path(__file__).resolve().parent.parent
# Python の側で、ワーカーを決まった結果に差し替える版（CANNED の JSON を返す。CRASH なら結果なしの落ち方）
ASK_CANNED=ASK.replace("t=app.app.test_client()","""import os
def _fake(cfg,timeout=90):
 if os.environ.get('CRASH'):return navi_web_crash()
 return json.loads(open(os.environ['CANNED'],encoding='utf-8').read())
def navi_web_crash():
 return {'ok':False,'crashed':True,'returncode':int(os.environ['CRASH']),'error':'SymNaviA.dllの読み込み中に診断プロセスが異常終了しました（終了コード %s）。DLL本体か、同じフォルダーの依存DLL／Visual C++ ランタイムが壊れている可能性があります。アプリの動作には影響しません。'%os.environ['CRASH']}
if os.environ.get('CANNED') or os.environ.get('CRASH'):navi_web.run_api_diag_worker=_fake
t=app.app.test_client()""")
FAKE_WORKER="""import json,os,sys
if os.environ.get('CRASH'):sys.exit(int(os.environ['CRASH']))
open(os.environ['NAVI_WORKER_RESULT'],'w',encoding='utf-8').write(open(os.environ['CANNED'],encoding='utf-8').read())
"""


def get(path):return {'method':'GET','path':path,'body':''}


def here(b):
 """DLL が決まっていないときの署名は、いまいるフォルダー（.）を見る。その大きさと更新時刻は作業フォルダーの状態なので、比べない。"""
 s=b.get('signature')
 if isinstance(s,dict) and s.get('path')=='.':s.update(size=0,mtime_ns=0)


def old_words(text):
 """診断の文は、答えを写し取ったあとで「Python」を「このアプリ」に言い換えた。頼みの鍵は写し取ったときの字で作ってあるので、鍵を作るときだけ戻す。"""
 return text.replace('このアプリが64bitのため','このアプリを動かしているPythonが64bitのため').replace('このアプリは 64bit','このアプリのPythonは 64bit').replace('bit / アプリ=','bit / Python=')   # 最後の形は、実物の config/NAVIAP を見つける Windows だけに出る


class NaviStatusRouteTest(unittest.TestCase):
 gold_files=('local/runtime/','local/logs/')   # 覚えの中身と記録の行も、Python の答え
 gold_py=True   # 段 9l: 材料の設定の写し・Python の答えを、写し取った答えで比べる（tests/materials.py）
 setUpClass=classmethod(test_rust_save.SaveParityTest.setUpClass.__func__)
 tearDownClass=classmethod(test_rust_save.SaveParityTest.tearDownClass.__func__)
 paths,py,rust,twin=(getattr(test_rust_save.SaveParityTest,k) for k in ('paths','py','rust','twin'))
 extra={}

 @staticmethod
 def gold_calm(out):
  def f(b):
   if isinstance(b,dict):b.update({k:0 for k in ('elapsed','cache_age_seconds','cached_at') if k in b});here(b)
  return materials.calm_bodies(out,f)

 @staticmethod
 def gold_calm_file(rel,text):
  """覚えの日時・秒と、記録の比べない行・時刻を落とす。"""
  if rel.startswith('local/logs/'):return ''.join(re.sub(r'(elapsed|age)=[0-9.]+s','\\1=0s',x[x.index('API_DIAG'):]) for x in text.splitlines(keepends=True) if 'API_DIAG' in x and 'API_DIAG_WORKER' not in x)
  if rel.endswith('api_diagnostic_cache.json'):d=json.loads(text);d.update({k:0 for k in ('elapsed','cached_at') if k in d});here(d);return old_words(json.dumps(d,ensure_ascii=False))
  return text

 def env(self,name):
  e=test_rust_save.SaveParityTest.env(self,name)
  e.update(DATARELAY_RUNNER='rust',**self.extra)
  if self.worker:e['DATARELAY_WORKER']=str(self.worker)
  return e

 worker=None   # 偽のワーカー（無ければ本物）

 def make(self,name):
  self.py(MAKE,name,json.dumps({'cfg':full_cfg(''),'sql':[]},ensure_ascii=False))

 def mask(self,v,name,side):
  text=json.dumps(v,ensure_ascii=False)
  # 道は JSON の中で \\ が 2 重になる。覚えの search_key は JSON を文字として持つので、もう 1 段（4 重）になる
  for form in {str(self.t/(name+side)),str((self.t/(name+side)).resolve())}:
   for n in (2,4):text=text.replace(form.replace('\\','\\'*n),'<E>')
  return json.loads(text)

 def norm(self,x,name,side):
  b=json.loads(x['body'])
  if isinstance(b,dict):
   for k in ('elapsed','cache_age_seconds','cached_at'):b.pop(k,None)
   here(b)
  return self.mask((x['status'],b),name,side)

 def cache(self,name,side):
  f=self.t/(name+side)/'local'/'runtime'/'api_diagnostic_cache.json'
  if not f.exists():return None
  d=json.loads(f.read_text(encoding='utf-8'));d.pop('elapsed',None);d.pop('cached_at',None);here(d)
  return self.mask(d,name,side)

 def diag_log(self,name,side):
  """記録（logs 下の全ファイル）のうち API_DIAG の行。時刻・水準・数値の揺れ（所要時間・経過）は印にする。"""
  import re
  out=[]
  for f in sorted((self.t/(name+side)/'local'/'logs').glob('*')):
   for line in f.read_text(encoding='utf-8',errors='replace').splitlines():
    if 'API_DIAG' in line and 'API_DIAG_WORKER' not in line:
     m=line[line.index('API_DIAG'):];m=re.sub(r'(elapsed|age)=[0-9.]+s','\\1=<t>s',m);out.append(self.mask(m,name,side))
  return out

 def run_both(self,reqs,name,canned=None,ask=ASK):
  self.make(name);self.twin(name,name+'py',name+'rs')
  self.extra={'CANNED':str(canned)} if canned else {}
  if canned:os.environ['CANNED']=str(canned)
  try:
   py=self.py(ask,name+'py',json.dumps(reqs,ensure_ascii=False),NOW)
   rs=self.rust(name+'rs',reqs)
  finally:os.environ.pop('CANNED',None);self.extra={}
  return py,rs

 @staticmethod
 def keydiff(a,b):
  """違った項目だけを（Rust・Python の順で、長い物は切って）返す。失敗の知らせで、どこが違うかをすぐ読めるように。"""
  if not (isinstance(a,dict) and isinstance(b,dict)):return {} if a==b else {'<値>':(str(a)[:300],str(b)[:300])}
  return {k:(json.dumps(a.get(k,'<無し>'),ensure_ascii=False)[:400],json.dumps(b.get(k,'<無し>'),ensure_ascii=False)[:400]) for k in sorted(set(a)|set(b)) if a.get(k,'<無し>')!=b.get(k,'<無し>')}

 def more(self,reqs,name,canned,ask):
  """同じ写しで続きの問い合わせを流す（途中で DLL を書き換えたあとなど）。"""
  self.extra={'CANNED':str(canned)};os.environ['CANNED']=str(canned)
  try:return self.py(ask,name+'py',json.dumps(reqs,ensure_ascii=False),NOW),self.rust(name+'rs',reqs)
  finally:os.environ.pop('CANNED',None);self.extra={}

 def compare(self,reqs,py,rs,name,skip=()):
  for q,p,x in zip(reqs,py,rs):
   what=f'{q["method"]} {q["path"]} {q.get("body","")[:100]}'
   self.assertNotEqual(x['status'],0,f'Rust が答えなかった: {what}')
   a,b=self.norm(x,name,'rs'),self.norm(p,name,'py')
   self.assertEqual(a[0],b[0],what)
   for k in skip:self.assertEqual((bool(a[1].get(k)),bool(b[1].get(k))),(True,True) if k in b[1] else (False,False),f'{what}: {k}')
   self.assertEqual(self.keydiff(*({k:v for k,v in x.items() if k not in skip} for x in (a[1],b[1]))),{},what)
  self.assertEqual({k:v for k,v in self.keydiff(self.cache(name,'rs'),self.cache(name,'py')).items() if k not in skip},{},'覚えの中身が違う')
  logs=[self.diag_log(name,s) for s in ('rs','py')]
  if 'error' in skip:logs=[[re.sub(r'(error=).*','\\1<失敗の文>',x) for x in g] for g in logs]
  self.assertEqual(logs[0],logs[1],'記録の API_DIAG の行が違う')
  self.assertTrue(self.diag_log(name,'py'),'見本が記録を持っていること')

 def test_failure_path_with_real_worker(self):
  t=self.t/'fdlls';t.mkdir()
  reqs=[get('/api/navigator-api-status'),get('/api/navigator-api-status'),get('/api/navigator-api-status?full=1'),get('/api/navigator-api-status?full=0'),
        post('/api/navigator-api/search-roots',{'roots':[str(t)],'depth':2}),get('/api/navigator-api-status'),get('/api/navigator-api-status'),
        post('/api/navigator-api/select',{'path':str(t/'x'/'SymNaviA.dll')}),get('/api/navigator-api-status')]
  py,rs=self.run_both(reqs,'sf')
  # 失敗の文は、Linux では Python と Rust のワーカーで違う（Python は Windows でだけ使えると断る）。文そのものは tests/test_rust_diagworker.py が比べる
  self.compare(reqs,py,rs,'sf',skip=('error',))
  r=[json.loads(x['body']) for x in py]
  # 見本が中身を持っていること
  self.assertFalse(r[0]['ok']);self.assertFalse(r[0]['cached']);self.assertTrue(r[0]['error']);self.assertEqual(r[0]['mode'],'Navigator API')
  self.assertTrue(r[1]['cached'],'30 秒以内の失敗は覚えを使う');self.assertFalse(r[2]['cached'],'?full=1 は探し直す')
  self.assertEqual(r[5]['search_roots'][0],str(t),'探し方を変えたら覚えは無効')
  self.assertIn('issues',r[1]);self.assertIn('readiness',r[1])

 def prepare_worker(self,canned):
  self.worker=fakeworker.make(tempfile.mkdtemp(dir=self.t),FAKE_WORKER)
  c=self.t/'canned.json';c.write_text(json.dumps(canned,ensure_ascii=False),encoding='utf-8');return c

 def test_success_path_and_signature(self):
  dll=self.t/'real'/'SymNaviA.dll';dll.parent.mkdir();dll.write_bytes(b'MZ'+b'\0'*100);materials.settime(dll)
  bits=64 if sys.maxsize>2**32 else 32
  canned={'ok':True,'dll':str(dll),'dll_bits':bits,'python_bits':bits,'mode':'Navigator API','attempts':[{'path':str(dll),'exists':True,'dll_bits':bits,'python_bits':bits,'result':'loaded'}],
          'selection_reason':'手動指定','exports':['NaviOpenCatalog','NaviA','NaviB'],'exports_total':5,'exports_bound':['NaviA'],'requirement':{'required_bits':bits,'preferred_folders':['dllVC14x64'],'search_roots':['C:\\\\NAVIAP'],'reason':'試験'},
          'search_roots':['C:\\\\NAVIAP'],'elapsed':0.123}
  c=self.prepare_worker(canned)
  reqs=[get('/api/navigator-api-status'),get('/api/navigator-api-status'),get('/api/navigator-api-status?full=1')]
  py,rs=self.run_both(reqs,'ss',canned=c,ask=ASK_CANNED)
  self.compare(reqs,py,rs,'ss')
  r=[json.loads(x['body']) for x in py]
  self.assertTrue(r[0]['ok']);self.assertFalse(r[0]['cached']);self.assertTrue(r[1]['cached'],'成功した結果は DLL の署名が同じなら覚えを使う');self.assertFalse(r[2]['cached'])
  self.assertEqual(r[1]['search_roots'],r[1]['requirement'].get('search_roots') or r[1]['search_roots']);self.assertEqual(r[0]['search_roots'],['C:\\\\NAVIAP'],'成功の直後はワーカーが返した探し範囲、覚えからは今の設定の探し範囲')
  # DLL を書き換えたら（署名が変わる）覚えは無効
  dll.write_bytes(b'MZ'+b'\0'*200);materials.settime(dll)
  reqs=[get('/api/navigator-api-status'),get('/api/navigator-api-status')]
  py,rs=self.more(reqs,'ss',c,ASK_CANNED);self.compare(reqs,py,rs,'ss')
  r=[json.loads(x['body']) for x in py];self.assertFalse(r[0]['cached'],'DLL が変わったので探し直す');self.assertTrue(r[1]['cached'])

 def test_crash_without_result(self):
  c=self.prepare_worker({'ok':True});os.environ['CRASH']='3'
  try:
   self.extra={'CRASH':'3'}
   reqs=[get('/api/navigator-api-status')]
   self.make('sc');self.twin('sc','scpy','scrs')
   py=self.py(ASK_CANNED,'scpy',json.dumps(reqs),NOW);rs=self.rust('scrs',reqs)
  finally:os.environ.pop('CRASH',None);self.extra={}
  self.compare(reqs,py,rs,'sc')
  b=json.loads(py[0]['body']);self.assertFalse(b['ok']);self.assertIn('異常終了',b['error'])


if __name__=='__main__':
 unittest.main()
