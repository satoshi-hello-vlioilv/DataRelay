"""置き場の「既定の設定」の読み取り（GET /api/defaults・GET /api/defaults/offer。desktop/core/src/defaults.rs・段 R2）が、Python（lib/navi_web.py・lib/navi_defaults.py）と同じ結果になるか。

tests/test_rust_usersroot.py と同じく、試験ごとに小さなアプリの場所と配布の置き場を作り（リポジトリそのものには触れない）、置き場に `defaults\\` を置いて、
同じ問い合わせを Python と Rust に流して答えを比べる。比べる場面:
  置き場の既定が全部ある・無い・壊れている／置き場に届かない／作る途中の木／配布から写したアプリ（ユーザーごとのデータ）で 3 択を聞くか
3 択を出す場面（手元との違いと「開き直してよいか」を添える）は、まだ Python が答えるので、Rust は書かずに回すことも確かめる。
実行: python -m unittest tests.test_rust_defaults -v
"""
import json,os,shutil,sys,unittest
from pathlib import Path

sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import test_rust_usersroot as U  # noqa: E402
import golden  # noqa: E402
from test_rust_config import full_cfg  # noqa: E402

get=U.get

MANIFEST={'kind':'datarelay-defaults','id':'abc123','savedAt':'2026-12-01T10:00:00','savedBy':'u@pc','pc':'PC1','appVersion':'2.1.0','note':'初期','counts':{},'settings':True}
SCHEDULE={'type':'daily','time':'09:00','enabled':True}


def put(path,data):
 Path(path).parent.mkdir(parents=True,exist_ok=True)
 Path(path).write_text(data if isinstance(data,str) else json.dumps(data,ensure_ascii=False),encoding='utf-8')


def write_defaults(place,**over):
 """置き場の defaults\\ を置く。over で部分ごとに差し替える（None は置かない・str はそのまま書く）。"""
 d=Path(place)/'defaults'
 files={'manifest.json':MANIFEST,
        'jobs.json':{'kind':'datarelay-jobs','version':1,'count':2,'jobs':[{'name':'日次','source':'rne'},{'name':'月次'}]},
        'schedules.json':{'kind':'datarelay-schedules','version':1,'count':1,'jobs':[{'job_name':'日次','schedules':[SCHEDULE]}]},
        'text-layouts.json':{'kind':'datarelay-layouts','version':1,'count':1,'layouts':[{'name':'受注'}]},
        'join-recipes.json':{'kind':'datarelay-recipes','version':1,'count':0,'recipes':[]},
        'm-queries.json':{'kind':'datarelay-queries','version':1,'count':1,'queries':[{'name':'Q1'}]},
        'settings.json':{'kind':'datarelay-settings','top':{'rne_folder':'.\\rne','default_output_folder':'D:\\out'},'settings':{'api_parallel_lines':3}}}
 files.update(over)
 for name,data in files.items():
  if data is not None:put(d/name,data)
 for name in ('B.RNE','a.RNE'):put(d/'rne'/name,'x')
 (d/'rne'/'sub').mkdir(parents=True,exist_ok=True)


EXPORT=r'''
import base64,io,json,sys,zipfile
sys.path[:0]=[sys.argv[1],sys.argv[1]+'/lib']
import app,navi_web
r=app.app.test_client().get('/api/bundle/export?parts=all')
z=zipfile.ZipFile(io.BytesIO(r.data))
print(json.dumps({n:z.read(n).decode('utf-8') for n in z.namelist() if n.endswith('.json') and n!='manifest.json'}))
'''


class DefaultsParityTest(U.UsersRootParityTest):
 # 継いだ試験は、この群では流さない
 test_users_root=test_in_use_and_restart=test_python_only_bodies=test_non_dict_body_is_a_decided_failure=None

 def env(self,name):
  """実行役を載せる（開き直してよいかの判定は、実行役の状態を見る）。"""
  e=super().env(name)
  e.update(DATARELAY_RUNNER='rust',DATARELAY_PYTHON=sys.executable,DATARELAY_WORKER_ROOT=str(U.ROOT))
  return e

 def local_export(self,name,cfg=None,sql=()):
  """この設定を持ち出しの形にしたもの（部分ごとの JSON の字）。既定を「手元と同じ」にするための材料。
  段 9i: Python（app の /api/bundle/export）の答えは、写し取った答え（tests/parity/expected/<試験ファイル名>.json.gz の 'export'）を使う。
  写しが使えない（Windows で DATARELAY_GOLDEN_USE=live・写し取るとき・写しが無いとき）だけ、生の Python を流す。"""
  import subprocess
  (self.t/name).mkdir(exist_ok=True)
  def live():
   self.py_make(name,cfg,sql)
   r=subprocess.run([U.ref_python(),'-c',EXPORT,str(U.ROOT)],env=dict(self.env(name),**golden.py_env(type(self).__module__)),cwd=str(U.ROOT),capture_output=True,text=True,encoding='utf-8',timeout=300)
   if r.returncode:raise AssertionError(r.stderr[-3000:])
   return json.loads(r.stdout.strip().split('\n')[-1])
  return golden.answer(type(self).__module__,'export',{'cfg':cfg or full_cfg(''),'sql':list(sql)},self.t,live,salt=EXPORT)

 def both(self,name,reqs,setup=None,installed=False,me='tester',cfg=None,expect_pass=(),local=True,git=False,sql=()):
  for s in ('py','rs'):(self.t/(name+s)).mkdir()
  apps={}
  for s in ('py','rs'):
   app,place=self.app_tree(name+s,installed=installed)
   if not local:(app/'config'/'local.json').unlink()
   if git:(app/'.git').mkdir()
   if setup:setup(app,place,name+s)
   apps[s]=(app,place)
  self.me=me
  try:
   self.gold_case(name,reqs,cfg=cfg,sql=list(sql),installed=installed,me=me,local=local,git=git)
   for s in (('rs',) if self.gold_on() else ('py','rs')):self.py_make(name+s,cfg,sql)   # 材料の設定の写し。Python 側の答えを写しで読むときは、Python 側の分は要らない
   pm=self.gold_answers(name,reqs,lambda:self.py(name+'py',reqs,apps['py'][0]));rs=self.rust(name+'rs',reqs,apps['rs'][0])
  finally:del self.me
  for i,(q,m,x) in enumerate(zip(reqs,pm,rs)):
   what=f'{i}: {q["method"]} {q["path"]}'
   if i in expect_pass:self.assertEqual(x['status'],0,what);continue
   self.assertNotEqual(x['status'],0,f'Rust が答えなかった: {what}'+('' if x['status'] else self.why_passed(apps['rs'],name+'rs',{'body':m['b']})))
   self.assertEqual(golden.rt(self.mask((x['status'],json.loads(x['body'])),name,'rs')),m['m'],what)
  return [m['b'] for m in pm]

 def why_passed(self,app,name,py_answer):
  """Rust が答えなかった（Python へ回した）ときの手がかり。置き場の既定の中身（名前・大きさ）と Python の答えの頭を添える（Windows の CI だけで出る揺れの原因をつかむため）。"""
  place=app[1]
  try:files=sorted(f'{f.relative_to(place).as_posix()}:{f.stat().st_size}' for f in (place/'defaults').rglob('*') if f.is_file())
  except OSError as e:files=[f'一覧できません: {e}']
  # Rust が Python へ回した理由（CONFIG_READ_PASSED・DEFAULTS_PASSED など。applog に残る）
  try:why=[x for x in (self.t/name/'local'/'logs'/'app.log').read_text(encoding='utf-8',errors='replace').splitlines() if 'PASSED' in x][-8:]
  except OSError as e:why=[f'記録を読めません: {e}']
  return f' / 置き場の defaults: {files} / Python の答え: {str(py_answer.get("body"))[:300]} / rust stderr: {getattr(self,"rust_stderr","")[-500:]} / 回った理由: {why} / 呼び出し: {getattr(self,"rust_trace","")}'

 def test_full_defaults(self):
  r=self.both('df',[get('/api/defaults'),get('/api/defaults/offer')],setup=lambda a,p,n:write_defaults(p))
  d=r[0]
  self.assertEqual((d['ok'],d['reachable'],d['writeBlock'],d['mark']),(True,True,'',{}))
  s=d['defaults'];self.assertEqual((s['exists'],s['id'],s['pc'],s['note']),(True,'abc123','PC1','初期'))
  self.assertEqual(s['parts']['jobs'],['日次','月次']);self.assertEqual(s['parts']['schedules'],['日次']);self.assertEqual(s['parts']['rne'],['B.RNE','a.RNE'],'RNE は名前の並び（大文字が先）')
  self.assertEqual(s['counts']['jobs'],2);self.assertEqual(s['settingsKeys'],['default_output_folder','rne_folder']);self.assertTrue(s['settings'])
  self.assertTrue(d['local']['jobs'],'このPCの登録も名前で出る');self.assertEqual(d['commonKeys'][0],'default_output_folder');self.assertEqual(d['labels']['rne'],'RNE')
  self.assertEqual(r[1],{'ok':True,'show':False,'kind':''})

 def test_missing_and_broken_defaults(self):
  # 置き場に既定が無い
  r=self.both('dm',[get('/api/defaults')]);self.assertEqual(r[0]['defaults'],{'exists':False});self.assertTrue(r[0]['reachable'])
  # 壊れた物: 種類が違う manifest・読めない JSON・BOM つき・種類の違う settings・件数が合わない
  def broken(app,place,n):
   write_defaults(place,**{'jobs.json':'{not json','settings.json':{'kind':'other','top':{'a':1}},
                           'text-layouts.json':'\ufeff'+json.dumps({'layouts':[{'name':'BOM'},{'name':None}]},ensure_ascii=False),
                           'm-queries.json':None,'schedules.json':{'jobs':[{'job_name':'あ'},{'job_name':''}]}})
  r=self.both('db',[get('/api/defaults')],setup=broken);s=r[0]['defaults']
  self.assertEqual((s['parts']['jobs'],s['parts']['layouts'],s['parts']['queries'],s['settings']),([],['BOM',''],[],False))
  self.assertEqual(s['parts']['schedules'],['あ',''])
  self.both('dk',[get('/api/defaults')],setup=lambda a,p,n:write_defaults(p,**{'manifest.json':dict(MANIFEST,kind='x')}))
  self.both('dz',[get('/api/defaults')],setup=lambda a,p,n:write_defaults(p,**{'manifest.json':'[1]'}))

 def test_odd_shapes_go_to_python(self):
  """項目が辞書でない・並びでない部分は、Python の数え方が決まらない（落ちる・別の数え方）ので、Rust は回す。"""
  for k,(part,body) in enumerate((('jobs.json',{'kind':'datarelay-jobs','jobs':['x']}),('text-layouts.json',{'layouts':'abc'}),
                                  ('schedules.json',{'jobs':[{'job_name':['a']}]}),('settings.json',{'kind':'datarelay-settings','top':[1]}),
                                  ('jobs.json','{"kind":"datarelay-jobs","jobs":[{"name":"a"}],"x":NaN}'))):
   self.both('do%d'%k,[get('/api/defaults')],setup=lambda a,p,n,part=part,body=body:write_defaults(p,**{part:body}),expect_pass=(0,))

 def test_unreachable_and_dev_tree(self):
  def gone(app,place,n):(app/'config'/'local.json').write_text(json.dumps({'update_dir':str(self.t/n/'nowhere')}),encoding='utf-8')
  r=self.both('du',[get('/api/defaults')],setup=gone);self.assertFalse(r[0]['reachable']);self.assertIn('置き場',r[0]['writeBlock']);self.assertTrue(r[0]['why'])
  # 作る途中の木（.git がある）で置き場を決めていない: 置き場＝アプリそのもの。書いてはいけない
  r=self.both('dd',[get('/api/defaults'),get('/api/defaults/offer')],local=False,git=True)
  self.assertIn('作る途中の木',r[0]['writeBlock'])
  # 作る途中の木でも、置き場を決めてあれば（出どころが app でない）書ける
  r=self.both('de',[get('/api/defaults')],git=True,setup=lambda a,p,n:write_defaults(p))
  self.assertEqual(r[0]['writeBlock'],'')

 def hand_setup(self,**kw):
  def f(app,place,n):
   write_defaults(place,**kw.get('defaults',{}))
   if 'mark' in kw:put(place/'users'/'alice'/'data.json',kw['mark'])
  return f

 def test_offer_in_installed_app(self):
  # 配布から写したアプリ＋ユーザーごとのデータ（出どころ user）。既定の id に答えてある → 聞かない
  r=self.both('di1',[get('/api/defaults/offer'),get('/api/defaults')],installed=True,me='alice',setup=self.hand_setup(mark={'ack':'abc123','note':'x'}))
  self.assertEqual(r[0],{'ok':True,'show':False,'kind':'update'});self.assertEqual((r[1]['dataRootSource'],r[1]['mark']['ack']),('user','abc123'),'手元の形の印は画面へ返す')
  # 答えていない＋手元に登録がある → 3 択を出す（Python が答える）
  r=self.both('di2',[get('/api/defaults/offer')],installed=True,me='alice',setup=self.hand_setup(mark={}))
  self.assertTrue(r[0]['show']);self.assertEqual(r[0]['kind'],'update');self.assertEqual(r[0]['restartBlock'],'')
  self.assertEqual(r[0]['diff']['jobs']['add'],['日次','月次']);self.assertEqual(len(r[0]['diff']['jobs']['local']),5,'手元だけの対象');self.assertEqual(r[0]['diff']['settings']['change'],['共通設定'])
  self.assertEqual(r[0]['diff']['rne']['add'],['B.RNE','a.RNE']);self.assertEqual(r[0]['localCounts']['jobs'],5)
  # 手元が空 → 聞かずに入れる（auto）
  empty=full_cfg('');empty['jobs']=[]
  r=self.both('di3',[get('/api/defaults/offer')],installed=True,me='alice',setup=self.hand_setup(mark={}),cfg=empty)
  self.assertEqual(r[0],{'ok':True,'show':False,'kind':'update','auto':True})
  # 置き場に既定が無い → 聞かない
  r=self.both('di4',[get('/api/defaults/offer')],installed=True,me='alice',setup=lambda a,p,n:None)
  self.assertEqual(r[0],{'ok':True,'show':False,'kind':'update'})
  # 写しの data に印がある（出どころ pc）。ログオン名が空だとユーザーのフォルダーが決まらないので、Python の起動時の引っ越し（adopt_user_data）も起きない
  def pc(app,place,n):
   write_defaults(place);put(app/'data'/'data.json',{'ack':'abc123'})
  r=self.both('di6',[get('/api/defaults/offer'),get('/api/defaults')],installed=True,me='',setup=pc)
  self.assertEqual((r[0],r[1]['dataRootSource']),({'ok':True,'show':False,'kind':'update'},'pc'))
  # 登録がクエリだけでも、手元に登録があるとみなす（Python が答える 3 択へ回る）
  only_q=full_cfg('');only_q['jobs']=[]
  q_sql=[['INSERT INTO m_queries (id,display_order,name,description,code,output_query,updated_at) VALUES(?,?,?,?,?,?,?)',['Q1',0,'クエリ','','let a=1 in a','','2026-11-01T00:00:00']]]
  r=self.both('di7',[get('/api/defaults/offer')],installed=True,me='alice',setup=self.hand_setup(mark={}),cfg=only_q,sql=q_sql)
  self.assertTrue(r[0]['show']);self.assertEqual(r[0]['localCounts']['queries'],1)
  # 答えの印が無く、既定にも id が無い（None どうしは同じ）→ 聞かない
  r=self.both('di5',[get('/api/defaults/offer')],installed=True,me='alice',setup=self.hand_setup(mark={},defaults={'manifest.json':{'kind':'datarelay-defaults'}}))
  self.assertEqual(r[0],{'ok':True,'show':False,'kind':'update'})

 def test_offer_diff_buckets(self):
  """手元と同じ・違う・既定だけ・手元だけ、の仕分け（対象・予定・マスタ・RNE）。既定は、手元の持ち出しを元に作る。"""
  ex=self.local_export('dxx')
  jobs=json.loads(ex['jobs.json']);items=jobs['jobs']
  names=[x['name'] for x in items]
  changed=next(x for x in items if x['name']=='固定名');changed['comment']='違うメモ'
  # 中身は同じで、id と古い書き方の抽出期間だけが違う対象は「同じ」（比べる前に保存の形へそろえる）
  first=next(x for x in items if x['name']=='日次 仕掛');first['id']='別の番号'
  for k in ('control_point','to_offset'):first['period'].pop(k,None)
  # 同じ名前が 2 つあれば、あとの物で比べる（先の物は手元と同じでも、あとの物が違えば「違う」）
  twin=next(x for x in items if x['name']=='型だけ')
  jobs['jobs']=[x for x in items if x['name']!='値ごと']+[dict(items[0],name='既定だけの対象'),dict(twin,comment='あとの物')]
  sch=json.loads(ex['schedules.json']);sch['jobs'].append({'job_name':'既定だけの対象','schedules':[SCHEDULE]})
  def setup(app,place,n):
   write_defaults(place,**{'jobs.json':jobs,'schedules.json':sch,'text-layouts.json':ex['text-layouts.json'],'join-recipes.json':ex['join-recipes.json'],'m-queries.json':ex['m-queries.json'],'settings.json':None})
   mine=place/'users'/'alice'
   put(mine/'data.json',{});put(mine/'rne'/'a.RNE','x');put(mine/'rne'/'B.RNE','違う中身')
  r=self.both('dxd',[get('/api/defaults/offer')],installed=True,me='alice',setup=setup)
  d=r[0]['diff']
  self.assertEqual(d['jobs']['add'],['既定だけの対象']);self.assertEqual(d['jobs']['change'],['固定名','型だけ']);self.assertEqual(d['jobs']['local'],['値ごと'])
  self.assertEqual(sorted(d['jobs']['same']),sorted(n for n in names if n not in ('固定名','値ごと','型だけ')),'手元と同じ（id・書き出した時刻・古い書き方の抽出期間の違いは見ない）')
  self.assertEqual(d['settings']['change'],[],'共通設定が既定に無ければ、変えない')
  self.assertEqual(d['schedules']['add'],['既定だけの対象']);self.assertEqual(d['schedules']['same'],['日次 仕掛'])
  self.assertEqual((d['rne']['same'],d['rne']['change'],d['rne']['add']),(['a.RNE'],['B.RNE'],[]))

 def test_restart_check_when_idle(self):
  r=self.both('rc',[get('/api/release/restart-check')])
  self.assertEqual(r[0],{'ok':True,'reason':''})


if __name__=='__main__':
 unittest.main()
