"""実行・待機キュー・状態・知らせの受け口（desktop/core の serve.rs。2.44.0・段 5e-2c-2）。

実行役が Rust のとき（DATARELAY_RUNNER=rust）の受け口が、Python の受け口（navi_web の run_all・run_one・cancel_run・
execution-queue・status・alerts・retries）と同じ答えを返すか。
  - 何も走っていないときの答え: 同じ設定の写しへ両方に同じ問い合わせをして比べる
  - 本物の手元の対象を1件流したあとの状態: Python の process と Rust の実行役で流して、画面が読む状態を比べる
  - 走っているあいだの受け答え（合流・待機・並べ替え・消す・中止・取り直しの取り消し・知らせの既読）: 偽のワーカーで流す
窓なしの口（datarelay-core answer）に実行役を載せて、1行ずつ問い合わせる。{"sleep": 秒} の行で、流している実行を進める間を作る。
実行: python -m unittest tests.test_rust_serve -v
"""
import json,os,re,subprocess,sys,unittest

sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import test_rust_save  # noqa: E402
from test_rust_config import MAKE  # noqa: E402
from test_rust_parity import ROOT  # noqa: E402
from test_rust_run import FAKE,CONF,job  # noqa: E402

# Python の受け口を、同じ問い合わせで呼ぶ（Flask の試験用クライアント）
PY_ASK=r'''
import json,sys
sys.path[:0]=[sys.argv[1],sys.argv[1]+'/lib']
import app,navi_web
c=app.app.test_client();out=[]
for q in json.loads(sys.stdin.read()):
 r=c.open(q['path'],method=q['method'],data=q.get('body') or None,content_type='application/json')
 out.append({'status':r.status_code,'body':json.loads(r.get_data(as_text=True) or 'null'),'cache':r.headers.get('Cache-Control')})
print(json.dumps(out,ensure_ascii=False))
'''

# Python の実行役で、同じ設定の対象を流し、締めの状態を出す（実行を流す係を起こして、待機キューから通す）
PY_RUN=r'''
import json,sys,threading,time
sys.path[:0]=[sys.argv[1],sys.argv[1]+'/lib']
import app
threading.Thread(target=app.command_dispatcher,daemon=True).start()
c=app.app.test_client()
spec=json.loads(sys.stdin.read())
r=c.post('/api/run',json=spec['run'])
end=time.time()+90
while time.time()<end:
 time.sleep(0.3)
 if app.pending_queue_count()==0 and not app.status.get('running') and app.status.get('step') in ('complete','error'):break
time.sleep(0.5)
print(json.dumps({'reply':r.get_json(),'status':c.get('/api/status').get_json(),'queue':c.get('/api/execution-queue').get_json(),
                  'alerts':c.get('/api/alerts').get_json()},ensure_ascii=False))
'''

MAKE_LOCAL=r'''
import json,sys,time
sys.path[:0]=[sys.argv[1],sys.argv[1]+'/lib']
import app
spec=json.loads(sys.stdin.read());c=app.app.test_client()
lid=c.post('/api/text-layouts',json={'name':'受注','mode':'delimited','delimiter':'comma','header_row':True,'encoding':'cp932',
           'columns':[{'name':'番号','field':1},{'name':'品名','field':2}]}).get_json()['layout']['id']
cfg=app.load();cfg['jobs']=[dict(j,layout_id=lid) for j in spec['jobs']];cfg['settings'].update(spec.get('settings') or {});app.save(cfg)
deadline=time.time()+60
while app.settings_flush_pending() and time.time()<deadline:time.sleep(0.05)   # 共有への書き戻しを待つ（途中で終わると、写しの中身が決まらない）
print(json.dumps({'ok':True}))
'''

# この受け口が比べるルート（Rust の表にあり、tests/parity/cases.json の covered_elsewhere がここを指す）
SERVED=['POST /api/run','POST /api/run/cancel','POST /api/run/<job_id>','GET /api/execution-queue','DELETE /api/execution-queue/<queue_id>',
        'POST /api/execution-queue/<queue_id>/move','GET /api/status','GET /api/alerts','POST /api/alerts/ack','POST /api/retries/cancel']

# 流したあとで値が毎回変わる物（時刻・経過・id・一時の置き場）
VOLATILE={'started_at','last_finished_at','heartbeat_at','elapsed_seconds','run_id','elapsed','updated_at','at','queue_id','id','enqueued_at','pid','run_pending','run_pending_ids'}   # run_pending 系は 2.219.0 で Rust だけが足した（受け付けたが実行中になる前の印。Python の状態には無い）


SECONDS=re.compile(r'\d+(\.\d+)?秒')


def drop(v):
 """時刻・経過・id を落とし、文の中の「3.0秒」も揃えて、形と固定の値だけを比べる。"""
 if isinstance(v,dict):return {k:drop(x) for k,x in v.items() if k not in VOLATILE}
 if isinstance(v,list):return [drop(x) for x in v]
 if isinstance(v,str):return SECONDS.sub('N秒',v)
 return v


def ask(method,path,body=None):
 return {'method':method,'path':path,'query':'','body':json.dumps(body) if body is not None else '','headers':{'Content-Type':'application/json'}}


class ServeTest(unittest.TestCase):
 gold_now=True   # 設定を作る台本の日時を決める
 gold_py=True   # 段 9l: 材料の設定の写し・Python の答えを、写し取った答えで比べる（tests/materials.py）
 setUpClass=classmethod(test_rust_save.SaveParityTest.setUpClass.__func__)
 tearDownClass=classmethod(test_rust_save.SaveParityTest.tearDownClass.__func__)
 env,paths,py,twin=(getattr(test_rust_save.SaveParityTest,k) for k in ('env','paths','py','twin'))

 def serve(self,name,reqs,worker_root=None,base=None,extra=None):
  """実行役を載せた窓なしの口へ、1行ずつ問い合わせる。答えの並び（status・body・headers）。"""
  lines=''.join(json.dumps(q,ensure_ascii=False)+'\n' for q in reqs)
  env=dict(self.env(name),DATARELAY_RUNNER='rust',DATARELAY_PYTHON=sys.executable,NAVI_REAL_ROOT=str(ROOT),**(extra or {}))
  if worker_root:env['DATARELAY_WORKER_ROOT']=str(worker_root)
  r=subprocess.run([str(self.exe),'answer','--base',str(base or ROOT)],input=lines,env=env,cwd=str(ROOT),capture_output=True,text=True,encoding='utf-8',timeout=300)
  if r.returncode:raise AssertionError(r.stderr[-3000:])
  out=[]
  for x in r.stdout.splitlines():
   if not x.strip():continue
   a=json.loads(x)
   out.append(dict(a,body=json.loads(a['body']) if a.get('body') else None,hd={k.lower():v for k,v in a['headers']}))
  return out

 def make(self,name,jobs,settings=None,login=False):
  cfg={'jobs':[],'settings':dict({'api_parallel_lines':4,'api_worker_stagger_ms':0},**(settings or {}))}
  self.py(MAKE,name,json.dumps({'cfg':cfg},ensure_ascii=False))

 def test_idle_answers_match_python(self):
  """何も走っていないときの答えは、Python の受け口と同じ。"""
  self.py(MAKE,'idle',json.dumps({'cfg':{'jobs':[],'settings':{}}}));self.twin('idle','idlepy','idlers')
  qs=[ask('GET','/api/status'),ask('GET','/api/execution-queue'),ask('GET','/api/alerts'),ask('POST','/api/run/cancel',{}),
      ask('POST','/api/alerts/ack',{}),ask('POST','/api/alerts/ack',{'ids':['無い']}),ask('POST','/api/retries/cancel',{}),
      ask('DELETE','/api/execution-queue/無い'),ask('POST','/api/execution-queue/無い/move',{'direction':'up'}),
      ask('POST','/api/run',{}),ask('POST','/api/run',{'job_ids':['無い']}),ask('POST','/api/run/無い')]
  py=self.py(PY_ASK,'idlepy',json.dumps(qs))
  rs=self.serve('idlers',qs)
  for i,(q,p,x) in enumerate(zip(qs,py,rs)):
   what=f'{i}: {q["method"]} {q["path"]}'
   self.assertNotEqual(x['status'],0,f'Rust が答えなかった: {what}')
   body=x['body']
   if q['path']=='/api/status':   # 2.219.0: Rust だけが足した「受け付けたが実行中になる前」の印（Python の状態には無い）
    self.assertEqual((body.pop('run_pending'),body.pop('run_pending_ids')),(False,[]),'何も受けていなければ、受付済みの印は無い')
   self.assertEqual((x['status'],body),(p['status'],p['body']),what)
  # 状態・待機キューの読み出しは、キャッシュさせない
  self.assertIn('no-store',rs[0]['hd']['cache-control']);self.assertIn('no-store',rs[1]['hd']['cache-control'])

 def test_served_routes_are_in_the_rust_table(self):
  """比べているルートは、Rust の表にある（表から外れて Python だけになっても、気づける）。表の並びは、決まった道を <…> より先に。"""
  r=subprocess.run([str(self.exe),'routes'],capture_output=True,text=True,encoding='utf-8',timeout=30)
  table=json.loads(r.stdout)
  self.assertEqual([x for x in SERVED if x not in table],[])
  self.assertLess(table.index('POST /api/run/cancel'),table.index('POST /api/run/<job_id>'),'/api/run/cancel は /api/run/<job_id> より先（Flask と同じ）')

 def test_without_runner_everything_goes_to_python(self):
  """実行役を載せていなければ（既定）、受け口は Python へ回す（status 0）。"""
  self.py(MAKE,'norun',json.dumps({'cfg':{'jobs':[]}}))
  qs=[ask('GET','/api/status'),ask('POST','/api/run',{}),ask('GET','/api/execution-queue'),ask('GET','/api/alerts')]
  lines=''.join(json.dumps(q)+'\n' for q in qs)
  env=dict(self.env('norun'));env.pop('DATARELAY_RUNNER',None)
  r=subprocess.run([str(self.exe),'answer','--base',str(ROOT)],input=lines,env=env,cwd=str(ROOT),capture_output=True,text=True,encoding='utf-8',timeout=60)
  self.assertEqual([json.loads(x)['status'] for x in r.stdout.splitlines()],[0,0,0,0])

 def test_python_refuses_to_queue_in_rust_mode(self):
  """実行役が Rust のとき、Python へ回ってきた実行は、黙って積まず理由を返す（流す係がいないので消えてしまう）。"""
  self.py(MAKE,'refuse',json.dumps({'cfg':{'jobs':[{'id':'A','name':'A','enabled':True}]}}))
  code=r"""
import json,sys
sys.path[:0]=[sys.argv[1],sys.argv[1]+'/lib']
import app
r=app.app.test_client().post('/api/run',json={});print(json.dumps({'status':r.status_code,'body':r.get_json(),'queue':len(app.command_queue)},ensure_ascii=False))
"""
  os.environ['DATARELAY_RUNNER']='rust'
  try:o=test_rust_save.py_live(self)(code,'refuse','')   # Python 自身の動き（Rust との突き合わせではない。段 8 で app.py と一緒に消す）
  finally:os.environ.pop('DATARELAY_RUNNER',None)
  self.assertEqual((o['status'],o['queue']),(400,0));self.assertIn('Python の待機キューには積めません',o['body']['error'])

 def test_real_local_run_leaves_the_same_state(self):
  """本物の手元の対象を1件流す。Python の実行役と Rust の実行役で、画面が読む状態（status・待機キュー・知らせ）が同じ。"""
  d=self.t/'realrun';d.mkdir(exist_ok=True);src=d/'受注.csv';src.write_bytes('番号,品名\r\nA1,ボルト\r\nA2,ナット\r\n'.encode('cp932'))
  j={'id':'L1','name':'受注','enabled':True,'source':'text','text_path':str(src),'rne':'','rne_path':'','output_folder':str(d/'out'),
     'output_format':'csv','output_file':'受注.csv','naming_mode':'fixed','schedules':[]}
  self.py(MAKE,'rr',json.dumps({'cfg':{'jobs':[]}}));self.py(MAKE_LOCAL,'rr',json.dumps({'jobs':[j],'settings':{'api_parallel_lines':4}},ensure_ascii=False))
  self.twin('rr','rrpy','rrrs')
  spec={'job_ids':['L1'],'parallel_lines':2}
  py=self.py(PY_RUN,'rrpy',json.dumps({'run':spec}),)
  rs=self.serve('rrrs',[ask('POST','/api/run',spec),{'sleep':9},ask('GET','/api/status'),ask('GET','/api/execution-queue'),ask('GET','/api/alerts')],
                extra={'DATARELAY_LOCAL_WORKER':'rust'})   # 製品の既定（Rust のワーカー）
  self.assertEqual((rs[0]['status'],rs[0]['body']['ok'],rs[0]['body']['job_names']),(200,True,['受注']))
  self.assertEqual({k:v for k,v in rs[0]['body'].items() if k not in ('queue_id',)},{k:v for k,v in py['reply'].items() if k not in ('queue_id',)})
  self.assertEqual((d/'out'/'受注.csv').read_text(encoding='utf-8-sig').splitlines(),['番号,品名','A1,ボルト','A2,ナット'])
  a,b=drop(py['status']),drop(rs[2]['body'])
  # 状態の鍵は両者で同じ（欠けも余りも無い）。値も、時刻・経過・id を除いて同じ
  self.assertEqual(sorted(set(a)-set(b)),[],'Python にあって Rust に無い鍵（画面が読むかもしれない）')
  self.assertEqual(sorted(set(b)-set(a)),[],'Rust だけが持つ鍵')
  for k in sorted(a):
   self.assertEqual(b[k],a[k],f'status[{k}]')
  self.assertTrue(b['last_result'].startswith('正常終了 | '),b['last_result'])
  self.assertEqual((drop(rs[3]['body'])['items'],drop(rs[4]['body'])['alerts']),(drop(py['queue'])['items'],drop(py['alerts'])['alerts']))

 def session(self,name,worker_root=None):
  """窓なしの口を起こして、1行ずつ問い合わせる（答えを読んでから次を決められる）。"""
  env=dict(self.env(name),DATARELAY_RUNNER='rust',DATARELAY_PYTHON=sys.executable,NAVI_REAL_ROOT=str(ROOT))
  if worker_root:env['DATARELAY_WORKER_ROOT']=str(worker_root)
  p=subprocess.Popen([str(self.exe),'answer','--base',str(ROOT)],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,env=env,
                     cwd=str(ROOT),text=True,encoding='utf-8')
  def one(q):
   p.stdin.write(json.dumps(q,ensure_ascii=False)+'\n');p.stdin.flush()
   a=json.loads(p.stdout.readline())
   return dict(a,body=json.loads(a['body']) if a.get('body') else None,hd={k.lower():v for k,v in a['headers']})
  return p,one

 def starts(self,tag,stagger,n=4,extra=None):
  """偽のワーカーが動き出した時刻（押してからの秒）を、起動の早い順に。ずらし（api_worker_stagger_ms）を変えて流す。"""
  import time
  d=self.t/tag;d.mkdir(exist_ok=True);root=self.t/'fake';(root/'lib').mkdir(parents=True,exist_ok=True);(root/'lib'/'api_worker.py').write_text(FAKE,encoding='utf-8')
  (d/'symnavim.conf').write_text(CONF,encoding='utf-8');tr=d/'trace';ids=[chr(65+i) for i in range(n)]
  st=dict({'api_parallel_lines':n,'api_worker_stagger_ms':stagger},**(extra or {}))
  cfg={'jobs':[job(i,sleep=2.0,trace=str(tr)) for i in ids],'default_output_folder':str(d/'out'),'symnavim_conf':str(d/'symnavim.conf'),'settings':st}
  self.py(MAKE,tag,json.dumps({'cfg':cfg},ensure_ascii=False))
  p,one=self.session(tag,root)
  try:
   t0=time.time();one(ask('POST','/api/run',{'job_ids':ids,'parallel_lines':n}))
   end=time.time()+25
   while time.time()<end and len(list(tr.glob('start.*.json')))<n:time.sleep(0.02)
   return sorted(json.loads(f.read_text(encoding='utf-8'))-t0 for f in tr.glob('start.*.json'))
  finally:
   one(ask('POST','/api/run/cancel',{}));p.stdin.close();p.wait(timeout=30)

 def test_stagger_setting_is_followed_including_zero(self):
  """ラインを起こす間隔（api_worker_stagger_ms）は設定のとおり。0 は「ずらさない」（Python と同じ。以前は 0 が 700 ミリ秒に戻っていた）。
  時間の試験なので、遅い PC でも崩れないよう、間隔は大きく離す（0 と 1000 ミリ秒）。"""
  zero=self.starts('stg0',0);slow=self.starts('stg1000',1000)
  self.assertEqual((len(zero),len(slow)),(4,4))
  self.assertLess(zero[-1]-zero[0],1.5,f'0 ならほぼ同時に起こす: {zero}')
  self.assertGreater(slow[-1]-slow[0],2.5,f'1000 ミリ秒なら、3 回ぶん（3 秒前後）ずらす: {slow}')
  gaps=[b-a for a,b in zip(slow,slow[1:])]
  self.assertTrue(all(0.8<g<2.0 for g in gaps),f'1 本ずつ約 1 秒あけて起こす: {gaps}')

 def test_while_running(self):
  """走っているあいだの受け答え: 合流・待機・並べ替え・消す・中止・知らせの既読・取り直しの取り消し。"""
  d=self.t/'srv';d.mkdir(exist_ok=True)
  root=self.t/'fake';(root/'lib').mkdir(parents=True,exist_ok=True);(root/'lib'/'api_worker.py').write_text(FAKE,encoding='utf-8')
  (d/'symnavim.conf').write_text(CONF,encoding='utf-8')
  cfg={'jobs':[job('A',sleep=6.0),job('B',sleep=6.0),job('C'),job('D')],'default_output_folder':str(d/'out'),'symnavim_conf':str(d/'symnavim.conf'),
       'settings':{'api_parallel_lines':2,'api_worker_stagger_ms':0}}
  self.py(MAKE,'srv',json.dumps({'cfg':cfg},ensure_ascii=False))
  p,one=self.session('srv',root)
  try:
   a=one(ask('POST','/api/run/A'))
   self.assertEqual((a['status'],a['body']['position'],a['body']['joined'],a['body']['queued']),(200,1,False,True))
   one({'sleep':1.5})                                      # A が流れ始める
   b=one(ask('POST','/api/run/B'))
   self.assertEqual((b['body']['joined'],b['body']['position'],b['body']['queued']),(True,0,False),'空きがあれば合流（待たない）')
   c=one(ask('POST','/api/run',{'job_ids':['C'],'parallel_lines':2}))
   self.assertEqual((c['body']['joined'],c['body']['position'],c['body']['parallel_lines']),(False,2,2),'上限（2）に届いていれば待つ（順番は、流している指令も数える）')
   dd=one(ask('POST','/api/run/D'))
   self.assertEqual(dd['body']['position'],3)
   q=one(ask('GET','/api/execution-queue'))['body']
   self.assertEqual([x['state'] for x in q['items']],['running','waiting','waiting'])
   self.assertEqual(q['items'][0]['job_ids'],['A','B'],'合流した対象も、流している行に並べる')
   self.assertEqual((q['waiting_count'],q['total_count'],q['active_id']==q['items'][0]['id']),(2,3,True))
   cid,did=q['items'][1]['id'],q['items'][2]['id']
   self.assertEqual((q['items'][1]['job_ids'],q['items'][2]['job_ids']),(['C'],['D']))
   # 並べ替え: C を後ろへ（D が先になる）。端は何もしない。無い指令は 404
   self.assertEqual(one(ask('POST',f'/api/execution-queue/{cid}/move',{'direction':'down'}))['body'],{'ok':True})
   self.assertEqual(one(ask('POST',f'/api/execution-queue/{cid}/move',{'direction':'down'}))['body'],{'ok':True},'端は何もしない')
   q2=one(ask('GET','/api/execution-queue'))['body']
   self.assertEqual([x['job_ids'] for x in q2['items'][1:]],[['D'],['C']])
   gone=one(ask('POST','/api/execution-queue/無い/move',{'direction':'up'}))
   self.assertEqual((gone['status'],gone['body']),(404,{'error':'待機キューにありません'}))
   # 流している指令（A・B）は消せない。待っている D は消せる
   running=one(ask('DELETE',f'/api/execution-queue/{q["active_id"]}'))
   self.assertEqual((running['status'],running['body']),(409,{'error':'実行中または対象が見つかりません'}))
   self.assertEqual(one(ask('DELETE',f'/api/execution-queue/{did}'))['body'],{'ok':True})
   one({'sleep':0.6})                                      # 合流した B のワーカーが起きる（次の輪で拾う）
   st=one(ask('GET','/api/status'))['body']
   self.assertEqual((st['running'],st['queue_total'],st['queue_active']),(True,2,2),'A と B が流れている')
   self.assertEqual(sorted(st['queue_running_ids']),['A','B'])
   # 中止: 待っている C も消え、走っているワーカーを止める
   x=one(ask('POST','/api/run/cancel',{}))['body']
   self.assertEqual((x['ok'],x['was_running'],x['queue_cleared']),(True,True,1))
   self.assertEqual(x['workers_terminated'],2)
   one({'sleep':2.5})
   st=one(ask('GET','/api/status'))['body']
   self.assertEqual((st['running'],st['step']),(False,'cancelled'))
   self.assertEqual(one(ask('GET','/api/execution-queue'))['body']['total_count'],0)
   al=one(ask('GET','/api/alerts'))['body']
   self.assertEqual((al['count'],al['alerts']),(0,[]),'中止は失敗として知らせない')
  finally:
   p.stdin.close();p.wait(timeout=60)
  self.assertEqual(p.returncode,0,p.stderr.read()[-1500:])
  self.check_queue_log_format(d.parent/'srv'/'local'/'logs'/'app.log')

 def check_queue_log_format(self,path):
  """実行の記録の行が、Python（app.py）と同じ書式であること（jobs は ['A', 'B'] の形・id に引用符を付けない・lines と into を持つ）。
  Rust の内部の書式（Array [String("A")]）や引用符つきの id が、画面の「ログ」や診断に出ないように。"""
  text=path.read_text(encoding='utf-8')
  self.assertNotIn('Array [',text);self.assertNotIn('String(',text);self.assertNotIn('id="',text)
  ID=r'[0-9a-f]{32}';JOBS=r"\['名[A-D]'(?:, '名[A-D]')*\]"
  lines=[x for x in text.splitlines() if 'COMMAND_QUEUE_' in x]
  def has(pattern):return [x for x in lines if re.search(pattern,x)]
  self.assertTrue(has(rf'COMMAND_QUEUE_ENQUEUE id={ID} position=\d+ jobs={JOBS} lines=\d+ trigger=manual(?:-single)?$'),lines)
  self.assertTrue(has(rf'COMMAND_QUEUE_START id={ID} remaining=\d+ jobs={JOBS} lines=\d+$'),lines)
  self.assertTrue(has(rf'COMMAND_QUEUE_JOIN id={ID} into={ID} jobs=\[\'名[A-D]\'\] trigger=manual(?:-single)?$'),lines)
  self.assertTrue(has(rf'COMMAND_QUEUE_END id={ID} remaining=\d+$'),lines)
  # START の remaining は、取り出したあとの待機キューの数（A と B を流す時点で C・D が待っている）
  start=has(rf'COMMAND_QUEUE_START ')[0]
  self.assertRegex(start,r'remaining=0 ')

 def test_exit_while_running_stops_the_run(self):
  """実行中にアプリを終わらせたとき（入力の終わり）、実行を中断してワーカーごと止める。20 秒かかる対象でも、すぐ終わる。"""
  import sqlite3,time
  from contextlib import closing
  d=self.t/'srvexit';d.mkdir(exist_ok=True)
  root=self.t/'fake';(root/'lib').mkdir(parents=True,exist_ok=True);(root/'lib'/'api_worker.py').write_text(FAKE,encoding='utf-8')
  (d/'symnavim.conf').write_text(CONF,encoding='utf-8')
  trace=str(d/'trace')
  cfg={'jobs':[job('A',sleep=20.0,trace=trace),job('B')],'default_output_folder':str(d/'out'),'symnavim_conf':str(d/'symnavim.conf'),
       'settings':{'api_parallel_lines':2,'api_worker_stagger_ms':0}}
  self.py(MAKE,'srvexit',json.dumps(cfg and {'cfg':cfg},ensure_ascii=False))
  p,one=self.session('srvexit',root)
  try:
   one(ask('POST','/api/run/A'));one({'sleep':1.5})
   one(ask('POST','/api/run/B'))     # 合流（まだ起こしていない RNE も、中断として残る）
   st=one(ask('GET','/api/status'))['body']
   self.assertTrue(st['running'])
  finally:
   t=time.time();p.stdin.close();p.wait(timeout=60);took=time.time()-t
  self.assertEqual(p.returncode,0,p.stderr.read()[-1500:])
  self.assertLess(took,12,'実行中でも、終わるときは中断して止める（20 秒の対象を待たない）')
  self.assertFalse(os.path.exists(os.path.join(trace,'end.A.json')),'ワーカーは最後まで動かず、止められた')
  with closing(sqlite3.connect(str(self.paths('srvexit')[0]))) as c:
   runs={r[0]:r[1] for r in c.execute('SELECT job_id,status FROM job_runs')}
  self.assertEqual(runs.get('A'),'cancelled')


if __name__=='__main__':unittest.main()
