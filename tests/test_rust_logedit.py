"""ログの付け替え・空にする・行の削除（desktop/core の applog.rs。2.46.0・段 5f-1）が、Python（navi_web の /api/log/*）と同じか。

同じ記録の置き場（見本）の写しを2つ作り、Python と Rust に同じ問い合わせを順に当てて、答えと、そのあとの置き場の中身（app.log と
世代の app.N.log）を比べる。付け替えの記録（LOG_ROTATED・LOG_RETENTION_DELETE）は時刻と pid だけ伏せて比べる。
実行役が Rust のときだけ Rust が答える（載せていなければ Python へ回す）。実行中は断る（409）ことは、偽のワーカーで走らせて確かめる。
読めない入力（days が文字・行が文字でない）は、Python へ回して Python が答える（status 0）。
実行: python -m unittest tests.test_rust_logedit -v
"""
import json,os,re,subprocess,sys,unittest
from datetime import datetime,timedelta
from pathlib import Path

sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import golden  # noqa: E402
import test_rust_save  # noqa: E402
from test_rust_config import MAKE  # noqa: E402
from test_rust_parity import ROOT  # noqa: E402
from test_rust_run import FAKE,CONF,job  # noqa: E402
import test_rust_serve as srv  # noqa: E402
ask=srv.ask

# Python の受け口を呼ぶ。最初の問い合わせで Python が自分の行（APP_FIRST_REQUEST）を書くので、先に1度呼んで、見本の記録へ戻してから比べる
PY=r'''
import json,sys
from pathlib import Path
sys.path[:0]=[sys.argv[1],sys.argv[1]+'/lib']
import app,navi_log
spec=json.loads(sys.stdin.read());c=app.app.test_client();c.get('/api/instance')
navi_log.flush_log()
if spec['text'] is None:Path(app.LOG_PATH).unlink()
else:Path(app.LOG_PATH).write_text(spec['text'],encoding='utf-8')
out=[]
for q in spec['qs']:
 r=c.open(q['path'],method=q['method'],data=q.get('body') or None,content_type='application/json')
 out.append({'status':r.status_code,'body':json.loads(r.get_data(as_text=True) or 'null')})
print(json.dumps(out,ensure_ascii=False))
'''
STAMP=re.compile(r'^\d{4}-\d\d-\d\d \d\d:\d\d:\d\d,\d{3} (\[\w+\]) \[pid \d+\] ')
SIZE=re.compile(r'size=\d+')
MARK=re.compile(r'LOG_ROTATED|LOG_RETENTION_DELETE|LOG_ROTATE_MOVE_FAILED')
NOISE=re.compile(r'APP_EXIT_PREPARE|APP_ATEXIT|SETTINGS_PULL|APP_FIRST_REQUEST')   # 窓なしの口・Python が動くときの自分の記録


_FIX=[]
def fixture_lines():
 if _FIX:return list(_FIX)
 now=datetime.fromisoformat(golden.FIXED_NOW) if golden.now_on('test_rust_logedit') else datetime.now()   # 写しを使うときは、Python を流した日時（Rust・Python にも同じ「いま」を渡す）
 def at(delta,level,msg):return f"{(now-delta).strftime('%Y-%m-%d %H:%M:%S')},123 [{level}] [pid 10] {msg}"
 _FIX.extend([at(timedelta(days=900),'INFO','古い1'),at(timedelta(days=400),'INFO','古い2'),'続きの行（時刻なし）',
         at(timedelta(days=40),'WARNING','四十日前'),at(timedelta(days=2),'INFO','二日前'),
         at(timedelta(hours=1),'INFO','同じ行'),at(timedelta(hours=1),'INFO','同じ行'),at(timedelta(minutes=1),'ERROR','いま')])
 return list(_FIX)


def snapshot(logs):
 """置き場の中身。付け替えの記録は時刻と pid を伏せる。"""
 out={}
 for p in sorted(logs.glob('app*.log')):
  lines=[x for x in p.read_text(encoding='utf-8').splitlines() if not NOISE.search(x)]
  out[p.name]=[SIZE.sub('size=N',STAMP.sub(r'<時刻> \1 ',x)) if MARK.search(x) else x for x in lines]
 return out


class LogEditParityTest(unittest.TestCase):
 gold_now=True
 gold_files=('local/logs/',)   # 消した・付け替えたあとの記録も、Python の答え
 gold_py=True   # 段 9l: 材料の設定の写し・Python の答えを、写し取った答えで比べる（tests/materials.py）
 setUpClass=classmethod(test_rust_save.SaveParityTest.setUpClass.__func__)
 tearDownClass=classmethod(test_rust_save.SaveParityTest.tearDownClass.__func__)
 paths,py,twin=(getattr(test_rust_save.SaveParityTest,k) for k in ('paths','py','twin'))

 def env(self,name):
  return dict(test_rust_save.SaveParityTest.env(self,name),**golden.now_env('test_rust_logedit'))

 @staticmethod
 def gold_calm_file(rel,text):
  """Python が自分で書いた行の、時刻・pid・大きさ（比べるときも伏せる物）を決めた値にする。"""
  if not re.fullmatch(r'local/logs/app(\.\d+)?\.log',rel):return text
  out=[]
  for x in text.splitlines(keepends=True):
   if NOISE.search(x):continue
   out.append(SIZE.sub('size=0',STAMP.sub(r'2026-01-01 00:00:00,000 \1 [pid 0] ',x)) if MARK.search(x) else x)
  return ''.join(out)
 serve=srv.ServeTest.serve
 session=srv.ServeTest.session

 def base(self,name,settings=None,old_generations=0):
  self.py(MAKE,name,json.dumps({'cfg':{'jobs':[],'settings':settings or {}}}))
  logs=self.t/name/'local'/'logs';logs.mkdir(parents=True,exist_ok=True)
  for p in logs.glob('app*.log'):p.unlink()
  (logs/'app.log').write_text('\n'.join(fixture_lines())+'\n',encoding='utf-8')
  for n in range(1,old_generations+1):(logs/f'app.{n}.log').write_text(f'世代{n}\n',encoding='utf-8')

 def pyask(self,name,qs):
  text=(self.t/name/'local'/'logs'/'app.log').read_text(encoding='utf-8') if (self.t/name/'local'/'logs'/'app.log').exists() else None
  return self.py(PY,name,json.dumps({'qs':qs,'text':text},ensure_ascii=False))

 def both(self,name,qs,**kw):
  self.base(name,**kw);self.twin(name,name+'py',name+'rs')
  py=self.pyask(name+'py',qs)
  rs=self.serve(name+'rs',qs)
  return py,rs,snapshot(self.t/(name+'py')/'local'/'logs'),snapshot(self.t/(name+'rs')/'local'/'logs')

 def same(self,name,qs,**kw):
  py,rs,sp,sr=self.both(name,qs,**kw)
  for i,(q,p,x) in enumerate(zip(qs,py,rs)):
   what=f'{i}: {q["method"]} {q["path"]} {q["body"]}'
   self.assertNotEqual(x['status'],0,f'Rust が答えなかった: {what}')
   self.assertEqual((x['status'],x['body']),(p['status'],p['body']),what)
  self.assertEqual(sr,sp,'そのあとの記録の置き場の中身')
  return sr

 def test_delete_lines(self):
  lines=fixture_lines()
  qs=[ask('POST','/api/log/delete-lines',{'lines':[lines[5],'無い行']}),ask('POST','/api/log/delete-lines',{'lines':[]}),
      ask('POST','/api/log/delete-lines',{}),ask('POST','/api/log/delete-lines',{'lines':[lines[0],'続きの行（時刻なし）']})]
  snap=self.same('lgl',qs)
  self.assertEqual(len(snap['app.log']),4,'8行から、同じ内容の2行と、古い1・続きの行を消した')

 def test_delete_old(self):
  qs=[ask('POST','/api/log/delete-old',{}),ask('POST','/api/log/delete-old',{'days':1}),ask('POST','/api/log/delete-old',{'days':0}),
      ask('POST','/api/log/delete-old',{'days':'7'}),ask('POST','/api/log/delete-old',{'days':99999}),ask('POST','/api/log/delete-old',{'days':-5})]
  snap=self.same('lgo',qs)
  self.assertTrue(any('LOG_RETENTION_DELETE' in x for x in snap['app.log']),'削除の記録が残る')

 def test_delete_old_missing_log(self):
  self.base('lgm');(self.t/'lgm'/'local'/'logs'/'app.log').unlink()
  qs=[ask('POST','/api/log/delete-old',{'days':3}),ask('POST','/api/log/delete-lines',{'lines':['a']})]
  self.twin('lgm','lgmpy','lgmrs');py=self.pyask('lgmpy',qs);rs=self.serve('lgmrs',qs)
  for p,x in zip(py,rs):self.assertEqual((x['status'],x['body']),(p['status'],p['body']))
  # 付け替えは、記録が無ければ何もしない（Python は設定を読むときに自分の記録を書くので、ここでは比べない）
  (self.t/'lgmrs'/'local'/'logs'/'app.log').unlink(missing_ok=True)
  x=self.serve('lgmrs',[ask('POST','/api/log/rotate',{})])[0]
  self.assertEqual((x['status'],x['body']),(200,{'ok':True,'rotated':False,'size_mb':0.0}))
  self.assertEqual(snapshot(self.t/'lgmrs'/'local'/'logs'),{'app.log':[]},'世代を作らない（終わるときの記録だけが残る）')

 def test_rotate(self):
  qs=[ask('POST','/api/log/rotate',{}),ask('POST','/api/log/rotate',{}),ask('POST','/api/log/rotate',{})]
  snap=self.same('lgr',qs,settings={'log_keep':2},old_generations=4)
  self.assertEqual(sorted(snap),['app.1.log','app.2.log','app.log'],'2世代だけ残る')

 def test_rotate_keep_zero_and_default(self):
  self.same('lgz',[ask('POST','/api/log/rotate',{})],settings={'log_keep':0},old_generations=3)
  snap=self.same('lgd',[ask('POST','/api/log/rotate',{})],old_generations=7)   # 既定は5世代
  self.assertEqual(sorted(snap),['app.1.log','app.2.log','app.3.log','app.4.log','app.5.log','app.log'])

 def test_clear(self):
  snap=self.same('lgc',[ask('POST','/api/log/clear',{})],old_generations=1)
  self.assertEqual(snap['app.log'],[]);self.assertEqual(snap['app.1.log'],['世代1'],'世代は触らない')

 def test_unreadable_input_goes_to_python(self):
  """読めない入力のうち、Python が必ず落ちる値（整数に読めない days）は決めた失敗の答え（500。tests/test_rust_fieldshape.py）。
  lines は並びの要素が数・字なら Python は落ちない（集合にするだけ）ので、Rust は答えず（status 0）、Python が答える。"""
  qs=[ask('POST','/api/log/delete-old',{'days':'abc'}),ask('POST','/api/log/delete-old',{'days':[1]}),
      ask('POST','/api/log/delete-lines',{'lines':[1,2]}),ask('POST','/api/log/delete-lines',{'lines':'x'})]
  self.base('lgu');self.twin('lgu','lgupy','lgurs')
  rs=self.serve('lgurs',qs)
  self.assertEqual([x['status'] for x in rs],[500,500,0,0])
  self.assertEqual(snapshot(self.t/'lgurs'/'local'/'logs')['app.log'],[*fixture_lines()],'回した・断っただけで、置き場は変えない')

 def test_without_runner_everything_goes_to_python(self):
  self.base('lgn')
  qs=[ask('POST','/api/log/clear',{}),ask('POST','/api/log/rotate',{}),ask('POST','/api/log/delete-old',{}),ask('POST','/api/log/delete-lines',{})]
  env=dict(self.env('lgn'));env.pop('DATARELAY_RUNNER',None)
  r=subprocess.run([str(self.exe),'answer','--base',str(ROOT)],input=''.join(json.dumps(q)+'\n' for q in qs),env=env,cwd=str(ROOT),
                   capture_output=True,text=True,encoding='utf-8',timeout=60)
  self.assertEqual([json.loads(x)['status'] for x in r.stdout.splitlines() if x.strip()],[0,0,0,0])
  self.assertEqual(snapshot(self.t/'lgn'/'local'/'logs')['app.log'],fixture_lines())

 def test_refused_while_running(self):
  """実行中は、付け替え・削除を断る（409）。ワーカーが同じファイルへ書いているため。空にするのは Python も断らない。"""
  d=self.t/'lgrun';d.mkdir(exist_ok=True)
  root=self.t/'fake';(root/'lib').mkdir(parents=True,exist_ok=True);(root/'lib'/'api_worker.py').write_text(FAKE,encoding='utf-8')
  (d/'symnavim.conf').write_text(CONF,encoding='utf-8')
  cfg={'jobs':[job('A',sleep=6.0)],'default_output_folder':str(d/'out'),'symnavim_conf':str(d/'symnavim.conf'),
       'settings':{'api_parallel_lines':2,'api_worker_stagger_ms':0}}
  self.py(MAKE,'lgrun',json.dumps({'cfg':cfg},ensure_ascii=False))
  logs=self.t/'lgrun'/'local'/'logs';logs.mkdir(parents=True,exist_ok=True);log=logs/'app.log'
  log.write_text('\n'.join(fixture_lines())+'\n',encoding='utf-8');before=log.read_text(encoding='utf-8')
  p,one=self.session('lgrun',root)
  try:
   self.assertEqual(one(ask('POST','/api/run/A'))['status'],200)
   one({'sleep':1.5})
   self.assertTrue(one(ask('GET','/api/status'))['body']['running'])
   for path,body,what in (('/api/log/rotate',{},'付け替え'),('/api/log/delete-lines',{'lines':['x']},'削除'),('/api/log/delete-old',{'days':1},'削除')):
    r=one(ask('POST',path,body))
    self.assertEqual((r['status'],r['body']),(409,{'ok':False,'error':f'実行中は{what}できません（ワーカーが同じファイルへ書いています）'}),path)
   self.assertTrue(log.read_text(encoding='utf-8').startswith(before),'断ったときは、元の行を何も変えない（実行役の書き足しだけが後ろに付く）')
   self.assertEqual(sorted(x.name for x in logs.glob('app.*.log')),[],'世代も作らない')
   one(ask('POST','/api/run/cancel',{}));one({'sleep':2.5})
   self.assertEqual(one(ask('POST','/api/log/rotate',{}))['status'],200,'止まれば付け替えられる')
  finally:
   p.stdin.close();p.wait(timeout=60)
  self.assertEqual(p.returncode,0,p.stderr.read()[-1500:])

 def test_routes_are_in_the_rust_table(self):
  r=subprocess.run([str(self.exe),'routes'],capture_output=True,text=True,encoding='utf-8',timeout=30)
  table=json.loads(r.stdout)
  for x in ('POST /api/log/clear','POST /api/log/rotate','POST /api/log/delete-lines','POST /api/log/delete-old'):self.assertIn(x,table)


if __name__=='__main__':unittest.main()
