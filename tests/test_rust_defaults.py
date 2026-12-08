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


class DefaultsParityTest(U.UsersRootParityTest):
 # 継いだ試験は、この群では流さない
 test_users_root=test_in_use_and_restart=test_python_only_bodies=None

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
   for s in ('py','rs'):self.py_make(name+s,cfg,sql)
   py=self.py(name+'py',reqs,apps['py'][0]);rs=self.rust(name+'rs',reqs,apps['rs'][0])
  finally:del self.me
  for i,(q,p,x) in enumerate(zip(reqs,py,rs)):
   what=f'{i}: {q["method"]} {q["path"]}'
   if i in expect_pass:self.assertEqual(x['status'],0,what);continue
   self.assertNotEqual(x['status'],0,f'Rust が答えなかった: {what}')
   self.assertEqual(self.mask((x['status'],json.loads(x['body'])),name,'rs'),self.mask((p['status'],json.loads(p['body'])),name,'py'),what)
  def body(x):
   try:return json.loads(x['body'])
   except ValueError:return {'_status':x['status']}   # Python が落ちた（HTML の 500）
  return [body(x) for x in py]

 def py_make(self,name,cfg=None,sql=()):
  import subprocess
  r=subprocess.run([U.ref_python(),'-c',U.MAKE,str(U.ROOT)],input=json.dumps({'cfg':cfg or full_cfg(''),'sql':list(sql)},ensure_ascii=False),env=self.env(name),cwd=str(U.ROOT),capture_output=True,text=True,encoding='utf-8',timeout=300)
  if r.returncode:raise AssertionError(r.stderr[-3000:])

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
  r=self.both('di2',[get('/api/defaults/offer')],installed=True,me='alice',setup=self.hand_setup(mark={}),expect_pass=(0,))
  self.assertTrue(r[0]['show']);self.assertEqual(r[0]['kind'],'update')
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
  r=self.both('di7',[get('/api/defaults/offer')],installed=True,me='alice',setup=self.hand_setup(mark={}),cfg=only_q,sql=q_sql,expect_pass=(0,))
  self.assertTrue(r[0]['show'])
  # 答えの印が無く、既定にも id が無い（None どうしは同じ）→ 聞かない
  r=self.both('di5',[get('/api/defaults/offer')],installed=True,me='alice',setup=self.hand_setup(mark={},defaults={'manifest.json':{'kind':'datarelay-defaults'}}))
  self.assertEqual(r[0],{'ok':True,'show':False,'kind':'update'})


if __name__=='__main__':
 unittest.main()
