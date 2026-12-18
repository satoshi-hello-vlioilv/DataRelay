"""保存済みの割り当てで分割抽出し 1 本へ結合する道（desktop/core/src/splitrun.rs・段 N4-13）が、Python の run_split_extraction（app.py）と
同じ結果になるか。

実機の Navigator へはつながない。偽の DLL（desktop/fakenavi。`SymNaviA.dll` の名前で置く）へ、同じ割り当てを流して比べる。
  - Python: 本物の app.run_split_extraction。片のワーカーは、偽の DLL へ差し替えて lib/api_worker.py を動かす小さな入り口（shim）で起こす
  - Rust : datarelay-core call split_run。片のワーカーは、同じ実行ファイルの --navi-worker
比べるもの: 返り値（行数・列数）・実績の内訳（秒数を除く）・結合した CSV・失敗の文（どの片がなぜ）。
行で分ける場面（2 分割・3 分割・時間型の軸・見込み行数が無くて片が失敗する場面）を確かめる。
実行: python -m unittest tests.test_rust_splitrun -v
"""
import json,os,subprocess,sys,tempfile,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path[:0]=[str(ROOT),str(ROOT/'lib'),str(ROOT/'tests')]
from test_rust_axisnow import AxisNowParityTest,norm  # noqa: E402
from test_rust_parity import core_exe  # noqa: E402
import golden  # noqa: E402

SHIM=r"""
import os,runpy,sys
R=os.environ['SHIM_ROOT']
sys.path[:0]=[R,R+'/lib',R+'/tests']
import test_rust_navi as TN
import navigator_api as N
class FakeApi(N.NavigatorApi):
 def __init__(self,logger=None,dll_path=None,base_dir=None,search_roots=None):
  a=TN.py_api(os.environ['FAKE_DLL']);self.__dict__.update(a.__dict__)
N.NavigatorApi=FakeApi
sys.argv=[R+'/lib/api_worker.py']+sys.argv[1:]
runpy.run_path(R+'/lib/api_worker.py',run_name='__main__')
"""

PY_RUN=r"""
import json,os,sys
sys.path[:0]=[sys.argv[1],sys.argv[1]+'/lib',sys.argv[1]+'/tests']
from pathlib import Path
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
stats={}
try:
 rows,cols=app.run_split_extraction(c['job'],c['cfg'],'ok','pw','',Path(c['work']),c['chosen'],Path(c['dest']),c.get('line') or '',stats)
 print(json.dumps({'rows':rows,'cols':cols,'stats':stats},ensure_ascii=False,default=str))
except Exception as e:
 print(json.dumps({'error':str(e)},ensure_ascii=False))
"""

PY_RACE=PY_RUN.replace("rows,cols=app.run_split_extraction(c['job'],c['cfg'],'ok','pw','',Path(c['work']),c['chosen'],Path(c['dest']),c.get('line') or '',stats)",
                       "rows,cols,win,rec=app.run_race_extraction(c['job'],c['cfg'],'ok','pw','',Path(c['work']),c['chosen'],Path(c['dest']),c.get('line') or '',stats)").replace(
 "'rows':rows,'cols':cols,'stats':stats}","'rows':rows,'cols':cols,'winner':win,'stats':stats}")

SECS=('transfer_seconds','execute_seconds','merge_seconds','axis_seconds')


class SplitRunParityTest(AxisNowParityTest):
 # 親の試験は走らせない（この試験の用意だけを借りる）
 for _n in [n for n in dir(AxisNowParityTest) if n.startswith('test_')]:locals()[_n]=None
 del _n

 SAVE_TIMING=['-c','import sys;sys.path[:0]=[sys.argv[1],sys.argv[1]+"/lib"];import app;app.save_rne_timing(sys.argv[2],1.0,2.0,3.0,int(sys.argv[3]),4)']

 def secs(self,res):
  st=res.get('stats')
  if st:
   st['axis_seconds']=st['axis_seconds'] is not None        # 秒そのものは比べず、読み直したかだけ
   for k in SECS[:3]:st.pop(k,None)
  return res

 def run_both(self,t,cfg,job,rp,chosen,timing_rows=100):
  case=dict(job=job,cfg=cfg,chosen=chosen,line='ライン 1')
  shim=t/'shim.py';shim.write_text(SHIM,encoding='utf-8')
  def py_side():
   side='py'
   (t/side/'local').mkdir(parents=True,exist_ok=True);(t/side/'data'/'Config').mkdir(parents=True,exist_ok=True);(t/side/'work').mkdir(exist_ok=True)
   e=dict(self.env(t,side),SHIM_ROOT=str(ROOT))
   if timing_rows is not None:
    subprocess.run([sys.executable,*self.SAVE_TIMING,str(ROOT),rp,str(timing_rows)],env=e,cwd=str(ROOT),check=True,capture_output=True)
   c=dict(case,work=str(t/side/'work'),dest=str(t/side/'out.csv'))
   r=subprocess.run([sys.executable,'-c',PY_RUN,str(ROOT),str(shim)],input=json.dumps(c,ensure_ascii=False),capture_output=True,text=True,encoding='utf-8',timeout=600,env=e,cwd=str(ROOT))
   if r.returncode:raise AssertionError(r.stderr[-2500:])
   p=t/side/'out.csv'
   return {'res':norm(self.secs(json.loads(r.stdout.strip().splitlines()[-1])),t),'dest':p.read_bytes() if p.is_file() else None}
  # 段 9b: Python の側（結果と、結合した CSV）は、写し取った答えで比べる（Linux だけ。理由は tests/golden.py）
  pyv=golden.answer(__name__,'split_run',{'case':case,'timing_rows':timing_rows,'files':golden.fs_state(t,skip=('dll','py','rs'))},t,py_side,salt=PY_RUN+SHIM,restore=False)
  side='rs'
  (t/side/'local').mkdir(parents=True,exist_ok=True);(t/side/'data'/'Config').mkdir(parents=True,exist_ok=True);(t/side/'work').mkdir(exist_ok=True)
  e=dict(self.env(t,side),SHIM_ROOT=str(ROOT))
  if timing_rows is not None:
   subprocess.run([sys.executable,*self.SAVE_TIMING,str(ROOT),rp,str(timing_rows)],env=e,cwd=str(ROOT),check=True,capture_output=True)
  c=dict(case,work=str(t/side/'work'),dest=str(t/side/'out.csv'))
  q={'fn':'split_run','args':dict(c,base=str(ROOT),python=sys.executable,user='ok',server='')}
  r=subprocess.run([str(core_exe()),'call'],input=json.dumps(q,ensure_ascii=False)+'\n',capture_output=True,text=True,encoding='utf-8',timeout=600,env=e,cwd=str(ROOT))
  self.assertEqual(r.returncode,0,r.stderr[-2000:])
  o=json.loads(r.stdout.strip().splitlines()[-1]);self.assertTrue(o['ok'],o);self.assertFalse(o['result'].get('unsure'),o)
  p=t/side/'out.csv';dest=p.read_bytes() if p.is_file() else None
  py=pyv['res'];rs=norm(self.secs(o['result']),t)
  self.assertEqual(rs,py,chosen);self.assertEqual(dest,pyv['dest'],'結合した CSV')
  return py

 def race(self,t,cfg,job,rp,chosen,timing_rows=100):
  """競争。先に取れた方は実測の速さで決まるので、どちらが勝つかは揃えられない。勝った側ごとに、結果が決まった形かを確かめる"""
  out={}
  for side in ('py','rs'):
   (t/side/'local').mkdir(parents=True,exist_ok=True);(t/side/'data'/'Config').mkdir(parents=True,exist_ok=True);(t/side/'work').mkdir(exist_ok=True)
   e=dict(self.env(t,side),SHIM_ROOT=str(ROOT))
   subprocess.run([sys.executable,'-c','import sys;sys.path[:0]=[sys.argv[1],sys.argv[1]+"/lib"];import app;app.save_rne_timing(sys.argv[2],1.0,2.0,3.0,int(sys.argv[3]),4)',str(ROOT),rp,str(timing_rows)],
                  env=e,cwd=str(ROOT),check=True,capture_output=True)
   c=dict(job=job,cfg=cfg,chosen=chosen,line='ライン 1',work=str(t/side/'work'),dest=str(t/side/'out.csv'))
   if side=='py':
    r=subprocess.run([sys.executable,'-c',PY_RACE,str(ROOT),str(t/'shim.py')],input=json.dumps(c,ensure_ascii=False),capture_output=True,text=True,encoding='utf-8',timeout=600,env=e,cwd=str(ROOT))
    if r.returncode:raise AssertionError(r.stderr[-2500:])
    res=json.loads(r.stdout.strip().splitlines()[-1])
   else:
    q={'fn':'split_run','args':dict(c,race=True,base=str(ROOT),python=sys.executable,user='ok',server='')}
    r=subprocess.run([str(core_exe()),'call'],input=json.dumps(q,ensure_ascii=False)+'\n',capture_output=True,text=True,encoding='utf-8',timeout=600,env=e,cwd=str(ROOT))
    self.assertEqual(r.returncode,0,r.stderr[-2000:])
    o=json.loads(r.stdout.strip().splitlines()[-1]);self.assertTrue(o['ok'],o);self.assertFalse(o['result'].get('unsure'),o)
    res=o['result']
   p=t/side/'out.csv';res['csv']=p.read_bytes() if p.is_file() else None;out[side]=res
  return out

 def row_chosen(self,**row):
  base=dict(parts=2,axis_name='得意先',axis_location='表側',axis_index=0,axis_type='マスタ型',choice_mode='name',choice_name='得意先')
  return {'mode':'row','parts':2,'plan':[],'keys':[],'columns':[],'row':dict(base,**row)}

 def test_row_split(self):
  with tempfile.TemporaryDirectory() as tmp:
   t=Path(tmp).resolve();cfg,job,rp=self.setup(t)
   r=self.run_both(t,cfg,job,rp,self.row_chosen());self.assertEqual(r['stats']['parts'],2);self.assertEqual(r['stats']['split_shape'],'row');self.assertEqual(r['stats']['row_axis'],'得意先')
   r=self.run_both(t,cfg,job,rp,self.row_chosen(parts=3));self.assertEqual(r['stats']['parts'],3)

 def test_race(self):
  with tempfile.TemporaryDirectory() as tmp:
   t=Path(tmp).resolve();cfg,job,rp=self.setup(t);(t/'shim.py').write_text(SHIM,encoding='utf-8')
   split=self.run_both(t,cfg,job,rp,self.row_chosen())
   split_csv=(t/'rs'/'out.csv').read_bytes()
   out=self.race(t,cfg,job,rp,self.row_chosen())
   for side,r in out.items():
    self.assertIn(r['winner'],('normal','split'),side)
    if r['winner']=='split':
     self.assertEqual((r['rows'],r['cols'],r['csv']),(split['rows'],split['cols'],split_csv),side)
     self.assertEqual(r['stats']['row_axis'],'得意先')
    else:
     self.assertEqual((r['rows'],r['cols']),(3,2),side);self.assertEqual(len(r['csv'].splitlines()),4,side)    # 見出し + 3 行（分割なしの全体）
     self.assertEqual(r['stats']['merge_seconds'],0)
    self.assertEqual(r['stats']['parts'],2);self.assertEqual(r['stats']['winner'],r['winner'])

 def test_failures(self):
  # 軸が読めない・片が失敗する対象でも、失敗の文まで同じ（どの失敗かは対象しだい。ここでは同じになることを確かめる）
  seen=[]
  for name,timing in (('plain.RNE',100),('broken.RNE',100),('cats.RNE',0),('cats.RNE',1)):   # 速さの控えの行数が 0・1 の見本
   with tempfile.TemporaryDirectory() as tmp:
    t=Path(tmp).resolve();cfg,job,rp=self.setup(t,rne_name=name)
    seen.append(self.run_both(t,cfg,job,rp,self.row_chosen(),timing_rows=timing))
  with tempfile.TemporaryDirectory() as tmp:
   t=Path(tmp).resolve();cfg,job,rp=self.setup(t)
   (t/'vault.json').write_text('{}',encoding='utf-8')            # 置き場に接続情報が無い → 片のワーカーが失敗する
   seen.append(self.run_both(t,cfg,job,rp,self.row_chosen()))
  self.assertIn('行の軸を読み直せませんでした',seen[1]['error'])


if __name__=='__main__':unittest.main()
