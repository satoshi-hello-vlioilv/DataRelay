"""既定の設定の巡回（desktop/core/src/defaultsapply.rs の tick・段 7d）が、Python（lib/navi_web.py の defaults_tick）と同じ結果になるか。

窓は、起動の少しあとと、配る版を読み直すたびにこの巡回を回す。Python が居ない形（既定）では Python の巡回が走らないので、Rust が受け持つ。
tests/test_rust_defaultsapply.py と同じ試験場（配布から写したアプリ・ユーザーごとのデータ・置き場の defaults）を使い、
手元の印（data.json）と手元の設定の状態を作って、巡回を 1 回流す（Python は navi_web.defaults_tick()・Rust は datarelay-core answer の TICK 行）。
比べるのは、答え（知らせの一覧を含む）と、設定の中身・取った控え・置いた RNE・手元の印。
  手元が空 → 聞かずに既定を上書きで当てる（控えの名前は first・知らせを 1 件出す）
  開き直す前に選んだ当て方（pending）→ その当て方で当てる（控えの名前は pending）
  手元と違いが無い → 当てずに「答えた」と印を付ける（lastMode=same）
  すでに答えた版・配布から写したアプリではない・実行中 → 何もしない
実行: python -m unittest tests.test_rust_defaultstick -v
"""
import json,os,subprocess,sys,unittest

sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import test_rust_defaults as D  # noqa: E402
import test_rust_defaultsapply as A  # noqa: E402
from test_rust_config import full_cfg,layout_sql  # noqa: E402
from test_rust_paths import ref_python  # noqa: E402
from test_rust_usersroot import ASK,NOW  # noqa: E402

get=D.get
TICK={'method':'TICK','path':'/defaults','body':''}
# Python の側は、問い合わせの代わりに巡回を 1 回流す（試験用の行）
ASK_TICK=ASK.replace("for q in json.loads(sys.stdin.read()):\n r=t.open(","for q in json.loads(sys.stdin.read()):\n if q['method']=='TICK':\n  navi_web.defaults_tick();out.append({'status':200,'body':'{}'});continue\n r=t.open(")
assert ASK_TICK!=ASK,'ASK の形が変わった。巡回の行を差し込む場所を見直す'
EMPTY_CFG=dict(full_cfg(''),jobs=[])   # 手元に何も登録していない


class DefaultsTickParityTest(A.DefaultsApplyParityTest):
 maxDiff=None
 # 継いだ試験は、この群では流さない
 test_overwrite=test_add_only=test_keep=test_refused_and_passed=test_migrate_carries_the_shared_settings=test_migrate_keep_and_overwrite=test_not_installed_and_no_defaults=None

 def gold_salt(self):return ASK_TICK

 def py(self,name,reqs,app):
  r=subprocess.run([ref_python(),'-c',ASK_TICK,str(app),NOW],input=json.dumps(reqs,ensure_ascii=False),env=self.env(name),cwd=str(app),capture_output=True,text=True,encoding='utf-8',timeout=300)
  if r.returncode:raise AssertionError(r.stderr[-3000:])
  return json.loads(r.stdout.strip().split('\n')[-1])

 def mask(self,v,name,side):
  """知らせの id は乱数なので、印にする。"""
  v=super().mask(v,name,side)
  if isinstance(v,list) and len(v)==2 and isinstance(v[1],dict):
   for x in v[1].get('alerts') or []:
    if isinstance(x,dict) and 'id' in x:x['id']='<id>'
  return v

 def setup_mark(self,files,mark=None,rne=None):
  """既定を置き、手元の印と RNE を決める。"""
  base=self.setup_for(files)
  def f(app,place,n):
   base(app,place,n)
   mine=place/'users'/'alice'
   D.put(mine/'data.json',mark if mark is not None else {})
   for k,v in (rne or {}).items():D.put(mine/'rne'/k,v)
  return f

 def tick_case(self,name,files,mark=None,rne=None,cfg=None,sql=None,installed=True,tick=1):
  reqs=[*([TICK]*tick),get('/api/alerts')]
  r=self.both(name,reqs,installed=installed,me='alice',setup=self.setup_mark(files,mark,rne),cfg=cfg,sql=sql if sql is not None else layout_sql())
  a,b=self.state(name,'rs'),self.state(name,'py')
  self.assertEqual(a[1],b[1],'置き場に残った物（控え・RNE・印）が違う')
  for t in a[0]:
   if t in ('app_settings','jobs','schedules','text_layouts','join_recipes','m_queries'):
    self.assertEqual(a[0][t],b[0][t],t)
  return r[-1],a,b

 def calm(self,dump):
  """新しく振られた id と並びが乱数で決まる予定は、対象の名前に直して並べ直す。そのうえで更新時刻を印にする。"""
  return super().calm({t:(self.by_name(dump,t) if t in ('app_settings','jobs','schedules','text_layouts','join_recipes','m_queries') else rows) for t,rows in dump.items()})

 @staticmethod
 def by_name(dump,table):
  """新しく振られた id は乱数で、予定の並び（job_id 順）も乱数で決まる。予定は、対象の名前に直して並べ直して比べる。"""
  rows=dump[table]
  if table!='schedules':return rows
  names={j['id']:j['name'] for j in dump['jobs']}
  fixed=[dict({k:v for k,v in x.items() if k not in ('id','job_id')},job=names.get(x['job_id'],x['job_id'])) for x in rows]
  return sorted(fixed,key=lambda x:(x['job'],x['display_order'],json.dumps(x,ensure_ascii=False,sort_keys=True)))

 def titles(self,alerts):
  return [x.get('title') for x in alerts.get('alerts',[])]

 def test_empty_local_gets_defaults_first(self):
  files=self.made('tfx')
  r,a,b=self.tick_case('tf',files,cfg=EMPTY_CFG,sql=[])
  self.assertEqual(self.titles(r),['既定の設定から始めました'])
  m=a[1]['data.json'];self.assertEqual(m['lastMode'],'first');self.assertTrue(m['ack'])
  self.assertTrue([k for k in a[1] if k.startswith('backup/<時刻>-first/')],'控えの名前は first')
  self.assertIn('既定だけの対象',json.dumps(a[0],ensure_ascii=False),'上書きで既定の中身が入る')

 def test_ticking_twice_is_idempotent(self):
  r,a,b=self.tick_case('t2',self.made('t2x'),cfg=EMPTY_CFG,sql=[],tick=2)
  self.assertEqual(self.titles(r),['既定の設定から始めました'],'答えた版には、もう知らせない')

 def test_pending_choice_is_applied(self):
  r,a,b=self.tick_case('tp',self.made('tpx'),mark={'note':'前の印','pending':{'id':'abc123','mode':'add'}})
  m=a[1]['data.json'];self.assertEqual((m['lastMode'],m['note']),('add','前の印'));self.assertIsNone(m['pending']);self.assertTrue(m['ack'])
  self.assertTrue([k for k in a[1] if k.startswith('backup/<時刻>-pending/')],'控えの名前は pending')
  self.assertEqual(self.titles(r),[],'選んだ当て方を当てたときは、知らせない')

 def test_pending_for_another_defaults_is_left(self):
  # 別の版の既定を指す pending は当てない（手元には登録があるので、違いがあれば聞く側に残す）
  r,a,b=self.tick_case('tl',self.made('tlx'),mark={'pending':{'id':'old','mode':'add'},'ack':'abc123'})
  self.assertEqual([k for k in a[1] if k.startswith('backup')],[])
  self.assertEqual(a[1]['data.json']['pending'],{'id':'old','mode':'add'})

 def test_no_difference_is_answered_without_asking(self):
  ex=self.local_export('tsx',sql=layout_sql())
  files={k:json.loads(v) for k,v in ex.items() if k in ('jobs.json','schedules.json','text-layouts.json','join-recipes.json','m-queries.json')}
  r,a,b=self.tick_case('ts',files,rne={'B.RNE':'x','a.RNE':'x'})
  m=a[1]['data.json'];self.assertEqual(m['lastMode'],'same');self.assertTrue(m['ack'])
  self.assertEqual([k for k in a[1] if k.startswith('backup')],[],'当てないので控えも取らない')

 def test_differences_are_left_for_the_question(self):
  # 手元に登録があって違いもあるなら、巡回は聞かずに当てない（画面が 3 択を出す）
  r,a,b=self.tick_case('td',self.made('tdx'))
  self.assertNotIn('lastMode',a[1]['data.json']);self.assertEqual(self.titles(r),[])
  self.assertEqual([k for k in a[1] if k.startswith('backup')],[])

 def test_already_answered_and_not_installed(self):
  r,a,b=self.tick_case('ta',self.made('tax'),cfg=EMPTY_CFG,sql=[],mark={'ack':'abc123'})
  self.assertEqual(self.titles(r),[],'答えた版には何もしない');self.assertNotIn('lastMode',a[1]['data.json'])
  r,a,b=self.tick_case('tn',self.made('tnx'),cfg=EMPTY_CFG,sql=[],installed=False)
  self.assertEqual(self.titles(r),[],'配布から写したアプリではないときは何もしない')

 def test_bad_pending_mode_fails_quietly(self):
  # 当て方の名前が読めないときは、Python と同じく何もせず記録に残す（次の巡回でまた試す）
  r,a,b=self.tick_case('tb',self.made('tbx'),mark={'pending':{'id':'abc123','mode':'zzz'}})
  self.assertEqual(a[1]['data.json']['pending'],{'id':'abc123','mode':'zzz'})
  self.assertEqual([k for k in a[1] if k.startswith('backup')],[])


if __name__=='__main__':unittest.main()
