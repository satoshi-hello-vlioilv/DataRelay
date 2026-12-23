"""影実行（分け方を試す）の本体（desktop/core/src/splittrialrun.rs）が、Python の _split_trial_run（lib/navi_split.py）と同じ答えを返すか。

実機の Navigator へはつながない。偽の DLL（desktop/fakenavi）へ、同じ依頼を流して比べる。
  - Python: 本物の app._split_trial_run。片のワーカーは、偽の DLL へ差し替えて lib/api_worker.py を動かす小さな入り口（shim）で起こす
  - Rust : datarelay-core call split_trial。片のワーカーは、同じ実行ファイルの --navi-worker
比べるもの: 答えの辞書（秒数と、秒数から決まる値を除く）・記録した影実行（split_trials）・保存した割り当て。
実行: python -m unittest tests.test_rust_splittrialrun -v
"""
import contextlib,json,os,re,sqlite3,subprocess,sys,tempfile,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path[:0]=[str(ROOT),str(ROOT/'lib'),str(ROOT/'tests')]
import golden,materials  # noqa: E402
from test_rust_axisnow import AxisNowParityTest,norm  # noqa: E402
from test_rust_parity import core_exe  # noqa: E402
from test_rust_splitrun import SHIM  # noqa: E402

SEED=r"""
import json,sys
sys.path[:0]=[sys.argv[1],sys.argv[1]+'/lib']
import app
app.init_settings_db()
rp=sys.argv[2];cols=json.loads(sys.argv[3]);rem=json.loads(sys.argv[4])
app.save_column_cache(rp,cols,40,'run',{'id':'j1','name':'見本'})
with app.settings_connection() as c:
 c.execute('UPDATE rne_columns SET classify_json=? WHERE rne_key=?',(json.dumps([{'name':n,'removable':n in rem} for n in cols],ensure_ascii=False),app._rne_key(rp)))
app.save_rne_timing(rp,1.0,2.0,3.0,100,4)
"""

PY_TRIAL=r"""
import json,os,sys
sys.path[:0]=[sys.argv[1],sys.argv[1]+'/lib',sys.argv[1]+'/tests']
import test_rust_navi as TN
import navigator_api as N
class FakeApi(N.NavigatorApi):
 def __init__(self,logger=None,dll_path=None,base_dir=None,search_roots=None):
  a=TN.py_api(os.environ['FAKE_DLL']);self.__dict__.update(a.__dict__)
N.NavigatorApi=FakeApi
import app
app.run_inspect_worker=lambda job,cfg,user,pw,server,want,timeout=180:app.process_catalog_inspect(job,cfg,user,pw,server,want)
shim=sys.argv[2]
app.split_worker_command=lambda payload,pp:[sys.executable,shim,str(pp)]
app.update_parallel_line=lambda *a,**k:None
c=json.loads(sys.stdin.read())
out=app._split_trial_run(c['data'],c['cfg'],c['job'])
print(json.dumps(out,ensure_ascii=False,default=str))
"""

DROP=re.compile(r'(elapsed|seconds|speedup|_at$|^at$|observed|samples|^transfer_seconds|finished|^size$|_size$|bytes|taken_at|^file$|work|^order$)')


def scrub(v):
 """秒数・大きさ・時刻（実測しだいで揺れる値）を落とす。"""
 if isinstance(v,dict):return {k:scrub(x) for k,x in v.items() if not DROP.search(k)}
 if isinstance(v,list):return [scrub(x) for x in v]
 if isinstance(v,str):return re.sub(r'split_trial_\d{8}_\d{6}','split_trial_<D>',re.sub(r'\d+(\.\d+)?s\b','<s>',v))
 return v


class SplitTrialRunParityTest(AxisNowParityTest):
 # 親の試験は走らせない（この試験の用意だけを借りる）
 for _n in [n for n in dir(AxisNowParityTest) if n.startswith('test_')]:locals()[_n]=None
 del _n

 COLS=['得意先','区分','支店','備考']
 REM=['区分','支店','備考']

 def seed_cache(self,t,side,rp):
  """列の覚え（外せる列の印つき）と速さの控えを、側 side の置き場へ入れる。"""
  args=[rp,json.dumps(self.COLS,ensure_ascii=False),json.dumps(self.REM,ensure_ascii=False)]
  live=lambda d:subprocess.run([sys.executable,'-c',SEED,str(ROOT),*args],env=dict(self.env(d.parent,d.name),**golden.py_env(__name__)),cwd=str(ROOT),check=True,capture_output=True)
  materials.seeded(__name__,{'args':args},t,t/side,rp,live,SEED)

 def run_trial(self,t,cfg,job,rp,data,seed=True):
  case=dict(job=job,cfg=cfg,data=data);files=golden.fs_state(t,skip=('dll','py','rs','shim.py'))
  def run_side(side):
   (t/side/'local').mkdir(parents=True,exist_ok=True);(t/side/'data'/'Config').mkdir(parents=True,exist_ok=True)
   if seed:self.seed_cache(t,side,rp)
   if side=='py':
    (t/'shim.py').write_text(SHIM,encoding='utf-8')
    r=subprocess.run([sys.executable,'-c',PY_TRIAL,str(ROOT),str(t/'shim.py')],input=json.dumps(case,ensure_ascii=False),capture_output=True,text=True,encoding='utf-8',timeout=900,env=dict(self.env(t,side),SHIM_ROOT=str(ROOT)),cwd=str(ROOT))
    if r.returncode:raise AssertionError(r.stderr[-2500:])
    res=json.loads(r.stdout.strip().splitlines()[-1])
   else:
    q={'fn':'split_trial','args':dict(case,base=str(ROOT),python=sys.executable)}
    r=subprocess.run([str(core_exe()),'call'],input=json.dumps(q,ensure_ascii=False)+'\n',capture_output=True,text=True,encoding='utf-8',timeout=900,env=dict(self.env(t,side),DATARELAY_SPLIT_WORKER='rust'),cwd=str(ROOT))   # 片のワーカーは製品の既定（Rust）
    self.assertEqual(r.returncode,0,r.stderr[-2000:])
    o=json.loads(r.stdout.strip().splitlines()[-1]);self.assertTrue(o['ok'],o);self.assertFalse(o['result'].get('unsure'),o)
    res=o['result']
   rows={}
   with contextlib.closing(sqlite3.connect(str(t/side/'local'/'cache'/'app_settings.sqlite3'))) as c:
    have={n for n, in c.execute("SELECT name FROM sqlite_master WHERE type='table'")}   # 記録する前に止まる場面では、表がまだ無いことがある（無い表は、行が無いのと同じ）
    for tb,sel in (('split_trials','parts,rows,cols,identical,detail'),('split_plans','parts,mode,columns_json,plan_json,keys_json,row_json,rows,cols,source')):
     rows[tb]=scrub([list(x) for x in c.execute(f'SELECT {sel} FROM {tb} ORDER BY 1')]) if tb in have else []
   return {'res':scrub(norm(res,t)),'db':rows}
  # Python の側（答えと、残した記録）は、写しから引く（段 9l）。秒数・大きさなど流すたびに違う値は、比べるときと同じに落としてある
  py=golden.answer(__name__,'trial',{'case':case,'seed':seed,'files':files},t,lambda:run_side('py'),salt=PY_TRIAL+SHIM+SEED,restore=False);rs=run_side('rs')
  self.assertEqual(rs['res'],py['res'],data)
  self.assertEqual(rs['db'],py['db'],'記録した影実行')
  return py['res'],rs['res']

 def test_normal(self):
  with tempfile.TemporaryDirectory() as tmp:
   t=Path(tmp).resolve();cfg,job,rp=self.setup(t)
   py,_=self.run_trial(t,cfg,job,rp,{'mode':'column','measure':'normal'})
   self.assertTrue(py['ok']);self.assertEqual(py['measure'],'normal')

 def test_column(self):
  with tempfile.TemporaryDirectory() as tmp:
   t=Path(tmp).resolve();cfg,job,rp=self.setup(t)
   py,_=self.run_trial(t,cfg,job,rp,{'mode':'column','measure':'both','parts':2})
   self.assertIn('ok',py)   # 偽の DLL は列を外した取得に答えられないので、失敗の答えまで同じになることを確かめる

 def test_row(self):
  with tempfile.TemporaryDirectory() as tmp:
   t=Path(tmp).resolve();cfg,job,rp=self.setup(t)
   py,_=self.run_trial(t,cfg,job,rp,{'mode':'row','measure':'both','row_parts':2})
   self.assertTrue(py['ok'],py);self.assertEqual((py['rows'],py['row_column'],py['how']),(6,'得意先','行2分割'))
   self.assertFalse(py['identical'])      # 偽の DLL は行の条件に答えない（どの片も全件を返す）ので、結合すると 2 倍になって「一致しない」と判定される
   self.assertEqual(py['row_part_rows'],[{'part':'行1/2','rows':3,'expected':50},{'part':'行2/2','rows':3,'expected':50}])

 def test_stops(self):
  with tempfile.TemporaryDirectory() as tmp:
   t=Path(tmp).resolve();cfg,job,rp=self.setup(t)
   self.run_trial(t,cfg,job,rp,{'mode':'column','measure':'both'},seed=False)        # 列定義が無い
  with tempfile.TemporaryDirectory() as tmp:
   t=Path(tmp).resolve();cfg,job,rp=self.setup(t);job=dict(job,rne_path=str(t/'rne'/'nai.RNE'),rne='nai.RNE')
   self.run_trial(t,cfg,job,rp,{'mode':'column'})                                    # RNE が無い

 def test_mutation(self):
  """比べる道具が盲目でないこと: 答えの 1 か所を変えると、必ず「違う」と出る（秒数を落とす scrub が中身まで消していない）。"""
  with tempfile.TemporaryDirectory() as tmp:
   t=Path(tmp).resolve();cfg,job,rp=self.setup(t)
   py,_=self.run_trial(t,cfg,job,rp,{'mode':'row','measure':'both','row_parts':2})
  base=scrub(py)
  for k,v in (('rows',7),('ok',False),('how','x'),('identical',True),('parts',3),('row_column','別'),('plan_saved',not py['plan_saved']),('stale_baseline',True)):
   self.assertIn(k,base,k);self.assertNotEqual(scrub(dict(py,**{k:v})),base,k)


if __name__=='__main__':unittest.main()
