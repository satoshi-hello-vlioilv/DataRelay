"""置き場の既定を、手元の設定へ当てる（POST /api/defaults/apply。desktop/core/src/defaultsapply.rs・段 R5）が、Python（lib/navi_web.py・lib/navi_defaults.py）と同じ結果になるか。

tests/test_rust_defaults.py と同じ試験場（配布から写したアプリ・ユーザーごとのデータ・置き場の defaults）で、既定は手元の持ち出しを元に作り、
一部を変えて（対象の中身・予定・読取マスタ・クエリ・共通設定・RNE）当て方（overwrite・add・keep）ごとに同じ問い合わせを Python と Rust に流す。
比べるのは、答えと、設定の中身（対象・予定・マスタ・共通設定）と、取った控え（data\\backup\\）と、置いた RNE と、手元の印。
新しく振る id と時刻は印にして比べる。共有の設定を手元へ移す場合（migrate）は、Python の答えの写しが無いので、置いた物を直に確かめる。
実行: python -m unittest tests.test_rust_defaultsapply -v
"""
import json,os,sys,unittest
from pathlib import Path

sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import test_rust_defaults as D  # noqa: E402
import test_rust_writes as W  # noqa: E402
from test_rust_config import layout_sql  # noqa: E402

post,get=D.U.post,D.get


class DefaultsApplyParityTest(D.DefaultsParityTest):
 test_full_defaults=test_missing_and_broken_defaults=test_odd_shapes_go_to_python=test_unreachable_and_dev_tree=test_offer_in_installed_app=None
 test_offer_diff_buckets=test_restart_check_when_idle=None

 def mask(self,v,name,side):
  """控えの名前の時刻（Python は実時刻・Rust は決めた時刻）も印にする。"""
  import re
  # Windows では道の区切りが \\（JSON の中では \\\\）。区切りはそのまま残して、時刻だけ印にする
  return json.loads(re.sub(r'(backup(?:/|\\+))\d{8}-\d{6}-',r'\1<時刻>-',json.dumps(super().mask(v,name,side),ensure_ascii=False)))

 def made(self,name):
  """手元の持ち出しを元に、一部を変えた既定。"""
  ex=self.local_export(name,sql=layout_sql())
  jobs=json.loads(ex['jobs.json']);items=jobs['jobs']
  next(x for x in items if x['name']=='固定名')['comment']='既定のメモ'
  items[0]['rne']='日次.RNE'   # RNE の指定が無い対象は取り込めない（Python も断る）
  jobs['jobs']=[x for x in items if x['name']!='値ごと']+[dict(items[0],name='既定だけの対象'),dict(items[0],name='予定の無い既定の対象')]
  sch=json.loads(ex['schedules.json'])
  sch['jobs'][0]['schedules']=sch['jobs'][0]['schedules']+[{'type':'daily','time':'05:00','enabled':True,'name':'既定の追加'}]
  sch['jobs'].append({'job_name':'既定だけの対象','schedules':[D.SCHEDULE]})
  lay=json.loads(ex['text-layouts.json']);lay['layouts'][0]['description']='既定の説明';lay['layouts'].append(dict(lay['layouts'][0],name='既定だけの読取'))
  qs=json.loads(ex['m-queries.json']);qs['queries'].append({'name':'既定のクエリ','code':'let a=2 in a','output_query':'','description':''})
  files={'jobs.json':jobs,'schedules.json':sch,'text-layouts.json':lay,'join-recipes.json':ex['join-recipes.json'],'m-queries.json':qs,
         'settings.json':{'kind':'datarelay-settings','top':{'rne_folder':'.\\\\rne2','default_output_folder':'D:\\\\既定','unknown_key':'x'},'settings':{'api_parallel_lines':7,'new_setting':1}}}
  return files

 def setup_for(self,files):
  def f(app,place,n):
   D.write_defaults(place,**files)
   mine=place/'users'/'alice'
   D.put(mine/'data.json',{'note':'前の印'});D.put(mine/'rne'/'a.RNE','x');D.put(mine/'rne'/'B.RNE','違う中身')
  return f

 def calm(self,dump):
  """比べる前の、設定の中身の整え方（更新時刻は流すたびに変わるので印にする）。写しにも、整えたあとの形を残す。"""
  return {t:(self.strip_stamps(rows) if t in ('app_settings','jobs','schedules','text_layouts','join_recipes','m_queries') else rows) for t,rows in dump.items()}

 def state(self,name,side):
  """設定の中身と、置き場に残った物（控え・RNE・印）。Python 側（py）は、写しが使えるときは写しを返す。"""
  if side=='py':return self.gold_side(name,'state',lambda:self.state_live(name,'py'))
  return self.state_live(name,side)

 def state_live(self,name,side):
  m=W.Masker()
  db=self.paths(name+side)[0]
  out=self.calm(m(W.dump(db)))
  mine=self.t/(name+side)/'place'/'users'/'alice'
  tree={}
  for f in sorted(mine.rglob('*')):
   if f.is_file():
    rel=f.relative_to(mine).as_posix()
    import re
    rel=re.sub(r'^backup/\d{8}-\d{6}-','backup/<時刻>-',rel)
    if f.suffix=='.sqlite3':tree[rel]=f.stat().st_size>0
    elif f.name=='data.json':
     v=json.loads(f.read_text(encoding='utf-8'))
     for k in ('createdAt','updatedAt','ack'):
      if k in v:v[k]='<v>'
     tree[rel]=v
    else:tree[rel]=f.read_text(encoding='utf-8')
  return out,tree

 def apply_case(self,name,mode,files=None,extra_reqs=(),cfg=None,sql=None):
  files=files or self.made(name+'x')
  reqs=[post('/api/defaults/apply',{'mode':mode}),*extra_reqs]
  r=self.both(name,reqs,installed=True,me='alice',setup=self.setup_for(files),cfg=cfg,sql=sql if sql is not None else layout_sql())
  # 設定の中身・取った控え・置いた RNE・印も同じか
  a,b=self.state(name,'rs'),self.state(name,'py')
  self.assertEqual(a[1],b[1],'置き場に残った物（控え・RNE・印）が違う')
  for t in a[0]:
   if t in ('app_settings','jobs','schedules','text_layouts','join_recipes','m_queries'):
    self.assertEqual(a[0][t],b[0][t],t)
  return r,a,b

 @staticmethod
 def strip_stamps(rows):
  def f(x):
   if isinstance(x,dict):return {k:('<t>' if k in ('updated_at',) else f(v)) for k,v in x.items()}
   if isinstance(x,(list,tuple)):return [f(v) for v in x]
   return x
  return f(rows)

 def test_overwrite(self):
  r,a,b=self.apply_case('ao','overwrite')
  self.assertTrue(r[0]['ok']);self.assertFalse(r[0]['restart']);self.assertEqual(r[0]['mode'],'overwrite')
  d=r[0]['done']
  self.assertEqual(d['jobs'],['予定の無い既定の対象','既定だけの対象','固定名','日次 仕掛'],'足す物が先、違う物があと（名前の並び）');self.assertEqual(d['settings'],['共通設定'])
  self.assertEqual(d['rne'],['B.RNE']);self.assertIn('backup/<時刻>-overwrite/app_settings.sqlite3',a[1]);self.assertEqual(a[1]['backup/<時刻>-overwrite/rne/B.RNE'],'違う中身','当てる前の RNE も控える')
  self.assertEqual(a[1]['rne/B.RNE'],'x','違う RNE は既定の物になる')
  self.assertEqual(a[1]['data.json']['note'],'前の印');self.assertTrue(a[1]['data.json']['ack']);self.assertEqual(a[1]['data.json']['lastMode'],'overwrite');self.assertIsNone(a[1]['data.json']['pending'])
  # 設定へ当たったこと（対象・マスタ・共通設定）
  texts=json.dumps(a[0],ensure_ascii=False);self.assertIn('既定だけの対象',texts);self.assertIn('既定のメモ',texts);self.assertIn('既定だけの読取',texts);self.assertIn('既定のクエリ',texts);self.assertTrue([x['value'] for x in a[0]['app_settings'] if x['key']=='default_output_folder'][0].endswith('既定'),'共通設定が当たる');self.assertNotIn('unknown_key',texts,'共通設定の知らない項目は入れない')

 def test_add_only(self):
  r,a,b=self.apply_case('aa','add')
  d=r[0]['done'];self.assertEqual(d['jobs'],['予定の無い既定の対象','既定だけの対象']);self.assertEqual(d['settings'],[]);self.assertEqual(d['schedules'],['既定だけの対象'],'足した対象の予定だけ（予定を持たない対象は入れない）')
  self.assertIn('backup/<時刻>-add/app_settings.sqlite3',a[1])

 def test_keep(self):
  r,a,b=self.apply_case('ak','keep')
  self.assertEqual(r[0]['mode'],'keep');self.assertNotIn('backup',r[0]);self.assertEqual([k for k in a[1] if k.startswith('backup')],[],'今のままなら控えも取らない')
  self.assertEqual(a[1]['data.json']['note'],'前の印')

 def test_refused_and_passed(self):
  files=self.made('arx')
  reqs=[post('/api/defaults/apply',{'mode':'zzz'}),post('/api/defaults/apply',{}),post('/api/defaults/apply',{'mode':['x']})]
  r=self.both('ar',reqs,installed=True,me='alice',setup=self.setup_for(files),sql=layout_sql(),expect_pass=(2,))
  self.assertEqual((r[0]['ok'],r[1]['ok']),(False,False));self.assertIn('当て方が分かりません',r[0]['error'])

 def test_not_installed_and_no_defaults(self):
  r=self.both('an',[post('/api/defaults/apply',{'mode':'add'})],installed=False,setup=lambda a,p,n:D.write_defaults(p))
  self.assertIn('配布から写したアプリではない',r[0]['error'])
  r=self.both('ad',[post('/api/defaults/apply',{'mode':'add'})],installed=True,me='alice',setup=lambda a,p,n:D.put(p/'users'/'alice'/'data.json',{}))
  self.assertEqual(r[0]['error'],'既定の設定がありません')

 def migrate(self,name,*reqs,defaults=True):
  """共有の設定（data）を使ってきた PC（install.json の dataRoot）で、手元のフォルダーがまだ無い人（carol）が選ぶ。→ 答え・移した先・共有の側。"""
  self.py_make(name)
  app,place=self.app_tree(name,installed=True);shared=self.t/name/'data'
  if defaults:D.write_defaults(place)
  D.put(app/'config'/'install.json',{'from':str(place),'data_root':str(shared)})
  D.put(shared/'rne'/'日次.RNE','rne');D.put(shared/'rne'/'使わない.RNE','x')
  self.me='carol'
  try:
   cfg=json.loads(self.rust(name,[get('/api/config')],app)[0]['body'])
   cfg['jobs']=[dict(cfg['jobs'][0],source='rne',rne_path='.\\rne\\日次.RNE')]
   got=self.rust(name,[{'method':'PUT','path':'/api/config','body':json.dumps(cfg,ensure_ascii=False)},get('/api/defaults/offer'),*reqs],app)
  finally:del self.me
  self.assertEqual(got[0]['status'],200,got[0])
  return [json.loads(x['body']) for x in got[1:]],place/'users'/'carol',shared

 def test_migrate_carries_the_shared_settings(self):
  """差分追加: いまの共有の設定と、対象が使う RNE を手元へ写し、既定は開き直したあとで当てる（印の pending）。共有の側は変えない。2 回目は断る。"""
  add=post('/api/defaults/apply',{'mode':'add'})
  (offer,r,again),dest,shared=self.migrate('mg1',add,add)
  self.assertEqual((offer['show'],offer['kind']),(True,'migrate'))
  self.assertEqual((r['ok'],r['restart'],r['copied'],Path(r['to']).resolve()),(True,True,['rne/日次.RNE'],dest.resolve()))
  self.assertEqual((dest/'Config'/'app_settings.sqlite3').read_bytes(),(shared/'Config'/'app_settings.sqlite3').read_bytes())
  self.assertEqual(sorted(p.name for p in (dest/'rne').iterdir()),['日次.RNE'])
  m=json.loads((dest/'data.json').read_text(encoding='utf-8'))
  self.assertEqual((m['origin'],m['pending'],m['ack']),('shared',{'mode':'add','id':'abc123'},'abc123'))
  self.assertEqual(Path(m['movedFrom']).resolve(),shared.resolve())
  self.assertEqual((again['ok'],'もう移してあります' in again['error']),(False,True))

 def test_migrate_keep_and_overwrite(self):
  """今のまま: 設定だけを写し、既定は当てない。上書き: 空から始める（設定を写さない）。既定が置き場に無くても、今のままで移せる。"""
  (_,r),dest,_=self.migrate('mg2',post('/api/defaults/apply',{'mode':'keep'}),defaults=False)
  m=json.loads((dest/'data.json').read_text(encoding='utf-8'))
  self.assertEqual((r['ok'],m['origin'],m['pending'],m['ack']),(True,'shared',None,''))
  (_,r),dest,_=self.migrate('mg3',post('/api/defaults/apply',{'mode':'overwrite'}))
  m=json.loads((dest/'data.json').read_text(encoding='utf-8'))
  self.assertEqual((r['ok'],r['copied'],m['origin'],m['pending']),(True,[],'defaults',{'mode':'overwrite','id':'abc123'}))
  self.assertFalse((dest/'Config'/'app_settings.sqlite3').exists() or (dest/'rne').exists())


if __name__=='__main__':
 unittest.main()
