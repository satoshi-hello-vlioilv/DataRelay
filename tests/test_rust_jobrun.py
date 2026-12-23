"""対象 1 件の実行（desktop/core/src/jobrun.rs・段 N4-6。ふつうの 1 本の実行）が、Python の _process_api_job_once（app.py）と同じ結果になるか。

実機の Navigator へはつながない。偽の DLL（desktop/fakenavi。`SymNaviA.dll` の名前で置く）へ、同じ対象を流して比べる。
  - Python: 本物の app._process_api_job_once（DLL を読み込む入り口だけ偽の DLL へ差し替える。Python の NavigatorApi は Windows でしか動かないため）
  - Rust : `datarelay-core --navi-worker payload.json`（製品の窓の実行ファイルも同じ入り口を持つ）
結果の辞書（秒数を除く）・公開したファイルの中身・公開先と控えと保留のファイルの並び・進み具合の板の最後・偽の DLL が記録した呼び出しの順序と引数が同じであること。
CSV・TXT・SQLite3・XLSX（偽の DLL は XLSX の中身を書かないので、直接受信は確かめに失敗して CSV 経由へ落ちる）・期間指定（管理ポイント・条件欄）・
前回と同じなら更新しない・保留の適用・控え・RNE が無い・形式の食い違い・同時出力（主の形式の公開のあと、同じ中間データから残りの形式も作って公開する）・後処理（tests/test_rust_postrun.py）・Rust のワーカーで取れない対象（ACCESS）を比べる。
実行: python -m unittest tests.test_rust_jobrun -v
"""
import json,os,subprocess,sys,tempfile,time,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path[:0]=[str(ROOT),str(ROOT/'lib'),str(ROOT/'tests')]
import golden,materials  # noqa: E402
import test_rust_rnelayout as L  # noqa: E402
from test_rust_navi import fake_dll,read_trace  # noqa: E402
from test_rust_parity import core_exe  # noqa: E402
from test_rust_export import dump  # noqa: E402

NOW='2026-12-11T09:05:07'

PY_RUNNER=r"""
import json,os,sys
sys.path[:0]=[sys.argv[1],sys.argv[1]+'/lib',sys.argv[1]+'/tests']
import test_rust_navi as TN
import navigator_api as N
class FakeApi(N.NavigatorApi):
 def __init__(self,logger=None,dll_path=None,base_dir=None,search_roots=None):
  a=TN.py_api(os.environ['FAKE_DLL']);self.__dict__.update(a.__dict__)
N.NavigatorApi=FakeApi
import app,navi_publish as P
from datetime import datetime
from pathlib import Path
class Fixed(datetime):
 @classmethod
 def now(cls,tz=None):return datetime.fromisoformat(os.environ['DATARELAY_FIXED_NOW'])
P.datetime=Fixed;P.MARK_GRACE_SECONDS=0.0
app.datetime=Fixed
if os.environ.get('PAR_SHIM'):   # 値ごとに並列: 値ごとの子のワーカーも、偽の DLL で動かす
 shim=os.environ['PAR_SHIM'];app.split_worker_command=lambda payload,pp:[sys.executable,shim,str(pp)]
 app.run_inspect_worker=lambda job,cfg,user,pw,server,want,timeout=180:app.process_catalog_inspect(job,cfg,user,pw,server,want)   # 行の軸の読み直しも、偽の DLL で（本物の子を起こさない）
case=json.loads(sys.stdin.read())
out=app.process_api_parallel_job(case['job'],case['job_index'],case['total_jobs'],case['cfg'],'ok','pw','',Path(case['dde_work']),Path(case['backup']))
print(json.dumps(out,ensure_ascii=False,default=str))
"""

SHIM=r"""
import os,runpy,sys
R=os.environ['REPO_ROOT']
sys.path[:0]=[R,R+'/lib',R+'/tests']
import test_rust_navi as TN
import navigator_api as N
class FakeApi(N.NavigatorApi):
 def __init__(self,logger=None,dll_path=None,base_dir=None,search_roots=None):
  a=TN.py_api(os.environ['FAKE_DLL']);self.__dict__.update(a.__dict__)
N.NavigatorApi=FakeApi
import app,navi_publish as P
from datetime import datetime
class Fixed(datetime):
 @classmethod
 def now(cls,tz=None):return datetime.fromisoformat(os.environ['DATARELAY_FIXED_NOW'])
P.datetime=Fixed;P.MARK_GRACE_SECONDS=0.0
app.datetime=Fixed
sys.argv=[R+'/lib/api_worker.py']+sys.argv[1:]
runpy.run_path(R+'/lib/api_worker.py',run_name='__main__')
"""

def fake_source():
 """偽の DLL の元（desktop/fakenavi）の中身の控え。Python の答えは偽の DLL の答えで決まるので、頼みの鍵に入れる（DLL そのものは OS ごとに別の物なので、元で見る）。"""
 d=ROOT/'desktop'/'fakenavi'
 return [[p.relative_to(d).as_posix(),golden.text_sha(p.read_text(encoding='utf-8'))] for p in sorted(d.rglob('*'),key=lambda q:q.relative_to(d).parts) if p.is_file() and p.suffix in ('.rs','.toml')]


SECONDS=('elapsed','execute_seconds','save_seconds','total_seconds','transfer_kbs')


def cond_rne(path,items=('受注日',)):
 extra=[];ids=[]
 for i,name in enumerate(items):
  oid=20+i;ids.append(oid);extra+=L.cond_item(oid,name,'2026/1/1',2,3,['x'])
 Path(path).write_bytes(L.to_bytes(L.build(conds=False,crosstab=False,extra=extra,cond_ids=tuple(ids))))


SEED=r"""
import json,os,sys
sys.path[:0]=[sys.argv[1],sys.argv[1]+'/lib']
import app,navi_split as S
app.init_settings_db()
rp,mode,parts,axis=sys.argv[2],sys.argv[3],int(sys.argv[4]),sys.argv[5]
cols=['受注日','品番','数量','得意先']
app.save_column_cache(rp,cols,10)
if sys.argv[6]=='1':app.save_rne_timing(rp,1.0,2.0,3.0,100,4)   # 全体の行数の控え（行で分けるときの確認に使う）
row={'parts':parts,'axis_name':axis,'axis_location':'表側','axis_index':0,'axis_type':'マスタ型','choice_mode':'name','choice_name':axis} if mode in ('row','grid') else None
S.save_split_plan(rp,cols,parts,[] if mode=='row' else [{'index':i,'keep':[cols[i]],'drop':[c for c in cols if c!=cols[i]]} for i in range(parts)],
                  [] if mode=='row' else ['受注日'],[],speedup=2.0,rows=1000,cols=4,source='影実行',mode=mode,row=row)
"""

SPLIT_ENV={'DATARELAY_SPLIT_WORKER':'rust'}


class JobRunParityTest(unittest.TestCase):
 maxDiff=None

 def env(self,t,side):
  return dict(os.environ,NAVI_TEST_CODEPAGE='cp932',NAVI_SECRET_FILE=str(t/'vault.json'),NAVI_LOCAL_ROOT=str(t/side/'local'),
              NAVI_DATA_ROOT=str(t/side/'data'),NAVI_CONFIG_DIR=str(t/side/'data'/'Config'),FAKENAVI_TRACE=str(t/f'{side}.trace'),
              FAKE_DLL=str(fake_dll()),PYTHONIOENCODING='utf-8',DATARELAY_FIXED_NOW=NOW,DATARELAY_PUBLISH_GRACE='0',DATARELAY_NO_BOOT='1')

 def job(self,fmt='csv',**kw):
  ext={'csv':'.csv','txt':'.txt','sqlite3':'.sqlite3','xlsx':'.xlsx','accdb':'.accdb'}[fmt]
  return dict({'id':'j1','name':'見本','source':'rne','rne':'cats.RNE','output_format':fmt,'output_file':'out'+ext,'table':'仕掛','sheet':'S',
               'naming_mode':'fixed','type':'詳細データ','split_mode':'off','enabled':True},**kw)

 def run_one(self,job,runs=1,pre=None,make_rne=True,tweak=None,expect_rust_refusal=False,save_csv=None,rne_items=('受注日',),peek=None,rs_env=None,parallel=False,os_native=False):
  """pre(side_dir) で前もってのファイルを置く。runs 回、続けて流す。→ (結果の並び, 公開先の中身)
  段 9j: Python 側の答え（結果・公開先と控えの中身・進み具合の板・偽の DLL の呼び出し）は、写し取った答えを使う（tests/parity/expected/test_rust_jobrun.json.gz。後処理の試験も同じ）。
  os_native: 答えが OS の動きで変わる試験（公開先をフォルダーにして断つ、など）。写しは Linux の答えなので、Linux 以外では生の Python の答えと比べる。"""""
  with tempfile.TemporaryDirectory() as tmp:
   t=Path(tmp).resolve();(t/'dll').mkdir();(t/'rne').mkdir()
   dll=t/'dll'/'SymNaviA.dll';dll.write_bytes(fake_dll().read_bytes())
   (t/'vault.json').write_text(json.dumps({'user':'ok','password':'pw','server':'','profiles':[],'origin':'form'},ensure_ascii=False),encoding='utf-8')
   rp=t/'rne'/'cats.RNE'
   if make_rne:cond_rne(rp,rne_items)
   if save_csv is not None:(t/'save.csv').write_bytes(save_csv)
   def norm_t(v):
    x=json.dumps(v,ensure_ascii=False)
    for side in ('py','rs'):   # 2 つの作業場所の名前の違い（py・rs）を消す
     for form in (str(t/side),str(t/side).replace('\\','\\\\')):x=x.replace(form,'<B>')
    return json.loads(x.replace(str(t),'<T>').replace(str(t).replace('\\','\\\\'),'<T>'))
   def derive(side,b,results):
    """この側の、比べる形（結果・公開先と控えのファイル・進み具合の板・偽の DLL の呼び出し）。パスは <B>・<T> に直してある（写しにもこの形で入る）"""
    s=json.dumps(results,ensure_ascii=False,default=str)
    s=s.replace(str(b),'<B>').replace(str(b).replace('\\','\\\\'),'<B>').replace(str(t),'<T>').replace(str(t).replace('\\','\\\\'),'<T>')
    out=json.loads(s)
    for r in out:
     for k in SECONDS:r.pop(k,None)
     r.pop('result',None) if r.get('ok') is False else None
     if isinstance(r.get('result'),str):
      parts=r['result'].split(' / ')   # 名前・秒数・（更新保留: 場所）・同時出力のまとめ。秒数と場所は比べない
      r['result']=' / '.join([parts[0]]+[x for x in parts[1:] if x.startswith(('同時出力','失敗 ','更新保留 ','後処理 ','行','列','競争'))])+(' / 保留' if any(x.startswith('更新保留: ') for x in parts) else '')
     for x in r.get('extra_formats') or []:x.pop('elapsed',None);x['error']=bool(x.get('error'))   # OS の失敗の文（[Errno 21] …）は、Rust と言い方が違うので、あるかないかだけ比べる
     if r.get('merge_seconds') is not None:r['merge_seconds']=True   # つなぐのが 0.5 ミリ秒より速いと 0 になる（流すたびに変わる）ので、測ったことだけを比べる
     for k in ('hold_waited','hold_attempts','merge_seconds','axis_seconds'):r[k]=bool(r.get(k)) if k in r else None   # 秒そのものは比べず、あるかないかだけ
    tree={};raw={}
    for sub in ('out','backup'):
     for p in sorted((b/sub).rglob('*')):
      if p.is_file():
       rel=f'{sub}/{p.relative_to(b/sub).as_posix()}'
       tree[rel]=dump(p,{'.sqlite3':'sqlite3','.xlsx':'xlsx'}.get(p.suffix,'x'))
       if p.suffix in ('.csv','.txt'):raw[rel]=p.read_bytes()   # 公開したファイルを直に見る試験（peek）のために、読める形の物は中身ごと残す
    sp=b/'status.json'
    board=None
    if sp.is_file():
     d=json.loads(sp.read_text(encoding='utf-8'));board=norm_t({k:v for k,v in d.items() if k not in ('updated_at','pid','elapsed','line')})
    trace=None if parallel else norm_t(read_trace(t/f'{side}.trace'))   # 片は同時に動き、同じ記録ファイルへ書き足すので、行が混ざる。片の呼び出しの突き合わせは tests/test_rust_splitrun.py が受け持つ
    return {'norm':out,'tree':json.loads(json.dumps(tree,default=str).replace('<B>','')),'board':board,'trace':trace,'raw':raw}
   res={}
   for side in ('py','rs'):
    b=t/side;(b/'out').mkdir(parents=True);(b/'work').mkdir();(b/'backup').mkdir();(b/'local').mkdir();(b/'data'/'Config').mkdir(parents=True)
    seed=pre(b) if pre else None   # 設定の写しを置く前もて（seed_split）は、作り方を返す
    j=dict(job,rne_path=str(rp),output_folder=str(b/'out'))
    cfg={'rne_folder':str(t/'rne'),'default_output_folder':str(b/'out'),'navigator_api_dll':str(dll),'accdb_template':str(t/'x.accdb'),
         'settings':{'backup_generations':3,'backup_enabled':True,'backup_retention_days':30,'backup_mode':'generations','reject_zero_rows':False},'jobs':[]}
    if tweak:tweak(j,cfg)
    def execute(b=b,j=j,cfg=cfg,side=side):
     results=[]
     for n in range(runs):
      case={'job':j,'job_index':1,'total_jobs':1,'cfg':cfg,'dde_work':str(b/'work'),'backup':str(b/'backup')}
      e=self.env(t,side);e['NAVI_WORKER_STATUS']=str(b/'status.json')
      (t/'shim.py').write_text(SHIM,encoding='utf-8');e['PAR_SHIM']=str(t/'shim.py');e['REPO_ROOT']=str(ROOT)
      if save_csv is not None:e['FAKENAVI_SAVE_FILE']=str(t/'save.csv')
      if side=='rs' and rs_env:e.update(rs_env)
      if side=='py':
       if golden.RECORD:e['PYTHONHASHSEED']='0'
       r=subprocess.run([sys.executable,'-c',PY_RUNNER,str(ROOT)],input=json.dumps(case,ensure_ascii=False),capture_output=True,text=True,encoding='utf-8',timeout=300,env=e)
       if r.returncode:raise AssertionError(r.stderr[-2500:])
       results.append(json.loads(r.stdout.strip().splitlines()[-1]))
      else:
       payload=b/'payload.json';payload.write_text(json.dumps(dict(case,program=str(ROOT)),ensure_ascii=False),encoding='utf-8')
       rf=b/'result.json';e['NAVI_WORKER_RESULT']=str(rf)
       subprocess.run([str(core_exe()),'--navi-worker',str(payload)],capture_output=True,text=True,encoding='utf-8',timeout=300,env=e)
       results.append(json.loads(rf.read_text(encoding='utf-8')))
     return derive(side,b,results)
    if side=='py' and not (os_native and not golden.same_os(getattr(self,'gold_mod',__name__).split('.')[-1])):
     # Python 側の答えの頼み = 対象・設定・読ませる RNE と保存 CSV の中身・前もての置き場（ファイルの中身・バックアップの古さは「何日前」）・流す回数・偽の DLL の元・流す台本
     ask={'job':j,'cfg':cfg,'runs':runs,'parallel':parallel,'rne':golden.bytes_sha(rp.read_bytes()) if rp.is_file() else None,
          'save':golden.bytes_sha(save_csv) if save_csv is not None else None,'pre':golden.tree_state(b,mtime='age'),'fake':fake_source()}
     if seed:   # 写しのファイルのバイトは流すたびに違い、RNE の鍵は OS で違うので、ファイルの控えの代わりに作り方を鍵に入れる
      ask['seed']=seed;ask['pre']=[x for x in ask['pre'] if '/app_settings.' not in x[0]]
     mod=getattr(self,'gold_mod',__name__)   # 後処理の試験（test_rust_postrun）は、自分の名前の写しを持つ
     v=golden.answer(mod,'run',ask,t,lambda:execute(),salt=PY_RUNNER+SHIM,restore=False,dirs=False)
     # 公開先・控えの読める形の中身は、Python を流さない道では置き直す（peek が直に読む）
     for rel,raw in v['raw'].items():
      if not golden.use_gold(mod.split('.')[-1]):break
      f=b/rel;f.parent.mkdir(parents=True,exist_ok=True);f.write_bytes(raw)
     res[side]=v
    else:
     res[side]=golden.rt(execute())
   py,rs=res['py'],res['rs']
   if expect_rust_refusal:
    self.assertFalse(rs['norm'][0]['ok']);self.assertIn('Rust のワーカーでは取れません',rs['norm'][0]['error']);return py['norm'],rs['norm']
   self.assertEqual(rs['norm'],py['norm'],'結果')
   self.assertEqual(rs['tree'],py['tree'],'公開先と控えのファイル')
   self.assertEqual(rs['board'],py['board'],'進み具合の板の最後')
   if not parallel:self.assertEqual(rs['trace'],py['trace'],'呼び出しの順序と引数')
   if peek:peek(t/'rs',t/'py')   # 後始末の前に、公開したファイルを直に見たい試験（期待する中身を固定する）
   return py['norm'],rs['norm']

 def test_formats(self):
  for fmt in ('csv','txt','sqlite3','xlsx'):
   py,rs=self.run_one(self.job(fmt))
   self.assertTrue(py[0]['ok'] and py[0]['rows']==3 and py[0]['columns']==2,py)
   self.assertTrue(py[0]['published'])
  # 公開名・列名
  py,_=self.run_one(self.job('csv'));self.assertIn('見本: 3件/2列',py[0]['result'])

 def test_backup_and_pending(self):
  def pre(b):
   (b/'out').mkdir(exist_ok=True);(b/'out'/'out.csv').write_text('古い',encoding='utf-8')
  py,_=self.run_one(self.job('csv'),pre=pre)                       # 既存の公開先は控えに残る
  def pre2(b):
   pre(b);(b/'out'/'out.pending_20261201_000000.csv').write_text('保留',encoding='utf-8')
  self.run_one(self.job('csv'),pre=pre2)                           # 保留は、抽出の前に入れる

 def test_backup_settings(self):
  """控えの設定（有無・世代・日数・方式）が、公開先と控えの並びに同じに効く"""
  import os,time
  def pre(b):
   (b/'out').mkdir(exist_ok=True);(b/'out'/'out.csv').write_text('古い',encoding='utf-8')
   d=b/'backup'/'out';d.mkdir(parents=True,exist_ok=True)
   for i,age in enumerate((1,10,40,80)):
    f=d/f'out_2026110{i+1}_000000.csv';f.write_text(f'控え{i}',encoding='utf-8')
    ts=time.time()-age*86400;os.utime(f,(ts,ts))
  for st in ({'backup_enabled':False},{'backup_generations':1},{'backup_generations':2,'backup_mode':'days','backup_retention_days':20},
             {'backup_mode':'both','backup_generations':3,'backup_retention_days':5}):
   def tweak(j,cfg,st=st):cfg['settings'].update(st)
   self.run_one(self.job('csv'),runs=3,pre=pre,tweak=tweak)

 def test_crosstab(self):
  """クロス集計のレイアウトは、XLSX でも直接受信せず CSV 経由にする"""
  import test_rust_navi as TN  # noqa: F401
  for fmt in ('xlsx','csv'):
   def tweak(j,cfg):
    Path(j['rne_path']).write_bytes(L.to_bytes(L.build(conds=False,crosstab=True)))
   self.run_one(self.job(fmt),tweak=tweak)

 def test_unchanged(self):
  py,_=self.run_one(self.job('csv',skip_if_unchanged=True),runs=2)
  self.assertFalse(py[0].get('unchanged') or False);self.assertTrue(py[1]['unchanged'],'同じ中身なら 2 回目は更新しない')
  self.run_one(self.job('csv',skip_if_unchanged=False),runs=2)

 def test_period(self):
  pt={'enabled':True,'target':'point','control_point':'月度','unit':'month','from_offset':-1,'to_offset':0}
  self.run_one(self.job('csv',period=pt))
  self.run_one(self.job('csv',period=dict(pt,control_point='',unit='day',from_offset=-7,to_offset=-1)))
  cd={'enabled':True,'target':'cond','cond_item':'受注日','range':'between','unit':'month','from_offset':-3,'to_offset':-1}
  self.run_one(self.job('csv',period=cd))
  self.run_one(self.job('csv',period=dict(cd,cond_item='無い項目')))                       # 失敗の形まで同じ

 def test_failures(self):
  py,_=self.run_one(self.job('csv'),make_rne=False);self.assertFalse(py[0]['ok'])
  py,_=self.run_one(self.job('csv',output_file='out.txt'));self.assertTrue(py[0]['ok']);self.assertTrue(py[0]['target'].endswith('out.csv'),'拡張子は設定の形式に合わせて直す')
  py,_=self.run_one(self.job('csv',output_format='Excel',output_file='out.csv'));self.assertFalse(py[0]['ok']);self.assertIn('出力形式不一致',py[0]['error'])

 def _parent_call(self,t,ops):
  lines=''.join(json.dumps(q,ensure_ascii=False)+'\n' for q in ops)
  r=subprocess.run([str(core_exe()),'call'],input=lines,env=self.env(t,'rs'),cwd=str(ROOT),capture_output=True,text=True,encoding='utf-8',timeout=300)
  self.assertEqual(r.returncode,0,r.stderr[-2000:])
  return [json.loads(x) for x in r.stdout.split('\n') if x.strip()]

 def test_parent_routing(self):
  """親が、対象を Rust のワーカーへ回すか Python へ回すかを、起こす前に決める。回すときは --navi-worker で動く"""
  with tempfile.TemporaryDirectory() as tmp:
   t=Path(tmp).resolve();(t/'dll').mkdir();(t/'rne').mkdir();(t/'rs'/'out').mkdir(parents=True);(t/'rs'/'work').mkdir();(t/'rs'/'backup').mkdir()
   (t/'rs'/'local').mkdir();(t/'rs'/'data'/'Config').mkdir(parents=True)
   dll=t/'dll'/'SymNaviA.dll';dll.write_bytes(fake_dll().read_bytes())
   (t/'vault.json').write_text(json.dumps({'user':'ok','password':'pw','server':'','profiles':[],'origin':'form'},ensure_ascii=False),encoding='utf-8')
   rp=t/'rne'/'cats.RNE';cond_rne(rp)
   cfg={'rne_folder':str(t/'rne'),'default_output_folder':str(t/'rs'/'out'),'navigator_api_dll':str(dll),'accdb_template':str(t/'x.accdb'),
        'settings':{'backup_generations':3,'backup_enabled':True,'backup_retention_days':30,'backup_mode':'generations'},'jobs':[]}
   base=self.job('csv',rne_path=str(rp),output_folder=str(t/'rs'/'out'))
   var={'enabled':True,'item':'受注日','scope':'listed','values':['A'],'pattern':'{値}','folder':''}
   cases=[(base,True),(self.job('xlsx',rne_path=str(rp)),True),(self.job('accdb',rne_path=str(rp)),False),(dict(base,variants=var),True),(dict(base,variants=dict(var,method='parallel')),True),
          (dict(base,post={'enabled':True,'steps':[{'op':'select','columns':['a']}]}),True),(dict(base,extra_formats=['txt']),True),
          (dict(base,extra_formats=['accdb']),False),(dict(base,variants=var,extra_formats=['txt']),True)]
   out=self._parent_call(t,[{'fn':'job_route','args':{'base':str(ROOT),'cfg':cfg,'job':j}} for j,_ in cases])
   for (j,want),o in zip(cases,out):self.assertEqual(o['ok'] and o['result']['rust'],want,(j.get('output_format'),o))
   # 回すと決めた対象を、親と同じ起こし方（payload に rust_worker）で動かす
   payload={'job':dict(base),'job_index':1,'total_jobs':1,'cfg':cfg,'user':'ok','server':'','dde_work':str(t/'rs'/'work'),'backup':str(t/'rs'/'backup'),
            'program':str(ROOT),'rust_worker':str(core_exe())}
   e=dict(self.env(t,'rs'),DATARELAY_FIXED_NOW=NOW)
   r=subprocess.run([str(core_exe()),'call'],input=json.dumps({'fn':'run_worker','args':{'python':sys.executable,'program_root':str(ROOT),'dir':str(t/'wd'),
        'payload':payload,'line':'ライン 1','limit_seconds':120}},ensure_ascii=False)+'\n',env=e,cwd=str(ROOT),capture_output=True,text=True,encoding='utf-8',timeout=300)
   w=json.loads(r.stdout.strip().splitlines()[-1])['result']
   self.assertEqual((w['code'],w['result']['ok'],w['result']['rows'],w['result']['columns']),(0,True,3,2),w)
   self.assertTrue((t/'rs'/'out'/'out.csv').is_file())

 def test_not_for_rust(self):
  for job in (self.job('accdb'),):
   self.run_one(job,expect_rust_refusal=True)


 def seed_split(self,mode='row',parts=2,axis='得意先',timing=True):
  """分割の裏付け（列定義の控えと、結果の一致を確かめ済みの割り当て）を、Python 側・Rust 側のそれぞれの設定の置き場へ入れる"""
  def pre(b):
   rp=b.parent/'rne'/'cats.RNE'
   materials.settime(rp);args=[str(rp),mode,str(parts),axis,'1' if timing else '0']
   def live(d):
    e=dict(os.environ,NAVI_LOCAL_ROOT=str(d/'local'),NAVI_DATA_ROOT=str(d/'data'),NAVI_CONFIG_DIR=str(d/'data'/'Config'),DATARELAY_NO_BOOT='1',PYTHONIOENCODING='utf-8',**golden.py_env(__name__))
    r=subprocess.run([sys.executable,'-c',SEED,str(ROOT),*args],env=e,cwd=str(ROOT),capture_output=True,text=True,encoding='utf-8',timeout=120)
    if r.returncode:raise AssertionError(r.stderr[-2500:])
   materials.seeded(__name__,{'args':args},b.parent,b,rp,live,SEED);return args
  return pre

 def split_job(self,**kw):
  return self.job('csv',split_mode='force',_split_budget=3,**kw)

 def test_split_run(self):
  """分割で取る対象（DATARELAY_SPLIT_WORKER は明示する）。片を同時に動かして 1 本へ結合し、仕上げへ渡す。結果・出力ファイル・結果の 1 行・偽の DLL の呼び出しの顔ぶれまで Python と同じ"""
  for mode,parts,axis in (('row',2,'得意先'),('row',3,'得意先')):
   py,rs=self.run_one(self.split_job(),pre=self.seed_split(mode,parts,axis),rs_env=SPLIT_ENV,parallel=True)
   r=py[0];self.assertTrue(r['ok'],r)
   how=f'行{parts}分割' if mode=='row' else f'列{parts}分割'
   self.assertEqual((r['split_shape'],r['split_parts'],r['row_axis'],r['split_how']),(mode,parts,axis if mode=='row' else '',how),r)
   self.assertIn(how,r['result']);self.assertEqual(rs[0]['split_how'],how)

 def test_split_fallback(self):
  """分割で転んだら、分割なしで取り直す（公開するファイルを落とさない）。全体の行数の控えが無く、行で分ける前の確認ができない割り当て（OS を問わず必ず転ぶ）で、Python と同じ結果になる"""
  py,rs=self.run_one(self.split_job(),pre=self.seed_split('row',2,timing=False),rs_env=SPLIT_ENV,parallel=True)
  r=py[0];self.assertTrue(r['ok'],r);self.assertEqual((r['split_shape'],r['split_parts'],r['rows']),('',0,3),r);self.assertNotIn('分割',r['result'])

 def test_split_goes_to_python_unless_chosen(self):
  """分割で取る対象は、DATARELAY_SPLIT_WORKER=python の PC では Python のワーカーへ回る（親が先に決める）。それ以外は、期間指定つきも Rust のワーカー（2.179.0〜）"""
  with tempfile.TemporaryDirectory() as tmp:
   t=Path(tmp).resolve();(t/'dll').mkdir();(t/'rne').mkdir();(t/'rs'/'out').mkdir(parents=True);(t/'rs'/'work').mkdir();(t/'rs'/'backup').mkdir()
   (t/'rs'/'local').mkdir();(t/'rs'/'data'/'Config').mkdir(parents=True)
   dll=t/'dll'/'SymNaviA.dll';dll.write_bytes(fake_dll().read_bytes())
   (t/'vault.json').write_text(json.dumps({'user':'ok','password':'pw','server':'','profiles':[],'origin':'form'},ensure_ascii=False),encoding='utf-8')
   rp=t/'rne'/'cats.RNE';cond_rne(rp);self.seed_split('row',2,'得意先')(t/'rs')
   cfg={'rne_folder':str(t/'rne'),'default_output_folder':str(t/'rs'/'out'),'navigator_api_dll':str(dll),'accdb_template':str(t/'x.accdb'),
        'settings':{'backup_generations':3,'backup_enabled':True,'backup_retention_days':30,'backup_mode':'generations'},'jobs':[]}
   plain=self.job('csv',rne_path=str(rp),output_folder=str(t/'rs'/'out'))
   cases=[(self.split_job(rne_path=str(rp)),True),(dict(self.split_job(rne_path=str(rp)),period={'enabled':True}),True),
          (dict(self.split_job(rne_path=str(rp)),split_mode='off'),True),(plain,True)]
   def route(env):
    qs=[{'fn':'job_route','args':{'base':str(ROOT),'cfg':cfg,'job':j}} for j,_ in cases]
    r=subprocess.run([str(core_exe()),'call'],input='\n'.join(json.dumps(q,ensure_ascii=False) for q in qs)+'\n',env=env,cwd=str(ROOT),capture_output=True,text=True,encoding='utf-8',timeout=300)
    return [json.loads(x) for x in r.stdout.split('\n') if x.strip()]
   base=dict(self.env(t,'rs'),DATARELAY_FIXED_NOW=NOW)
   chosen=route(dict(base,**SPLIT_ENV));plain_env=route(dict(base,DATARELAY_SPLIT_WORKER='python'))
   for (j,want),o in zip(cases,chosen):self.assertEqual(o['ok'] and o['result']['rust'],want,(j.get('split_mode'),j.get('period'),o))
   self.assertEqual([o['ok'] and o['result']['rust'] for o in plain_env],[False,False,True,True],'DATARELAY_SPLIT_WORKER=python なら、分割で取る対象は Python（期間指定つきも）')

 def test_extra_formats(self):
  """同時出力: 主の形式を公開したあと、同じ中間データから残りの形式も作って公開する（取り直さない）。
  結果・公開先と控えのファイル・進み具合の板・偽の DLL の呼び出し（問い合わせは 1 回のまま）・結果の 1 行まで Python と同じ"""
  py,_=self.run_one(self.job('csv',extra_formats=['txt','sqlite3']))
  r=py[0];self.assertTrue(r['ok'],r);self.assertEqual([x['format'] for x in r['extra_formats']],['txt','sqlite3'])
  self.assertTrue(all(x['ok'] and x['published'] for x in r['extra_formats']),r['extra_formats'])
  self.assertIn('同時出力 2/2形式（TXT・SQLite3）',r['result'])
  for primary,extras in (('xlsx',['csv']),('sqlite3',['xlsx','txt','csv']),('txt',['xlsx'])):
   py,_=self.run_one(self.job(primary,extra_formats=extras))      # XLSX が主でも、同時出力があれば直接受信せず CSV を通す
   self.assertTrue(py[0]['ok'],py[0]);self.assertEqual(len(py[0]['extra_formats']),len(extras))
  # 主と重なる形式・読めない形式は落とす
  py,_=self.run_one(self.job('csv',extra_formats=['csv','txt','無い']));self.assertEqual([x['format'] for x in py[0]['extra_formats']],['txt'])

 def test_extra_formats_backup_and_pending(self):
  """同時出力の公開先にも、控え・保留の適用が同じに効く。前回と同じなら更新しない（skip_if_unchanged）は、同時出力があれば止めない"""
  def pre(b):
   (b/'out').mkdir(exist_ok=True);(b/'out'/'out.csv').write_text('古い',encoding='utf-8');(b/'out'/'out.txt').write_text('古い',encoding='utf-8')
   (b/'out'/'out.pending_20261201_000000.txt').write_text('保留',encoding='utf-8')
  self.run_one(self.job('csv',extra_formats=['txt']),runs=2,pre=pre)
  py,_=self.run_one(self.job('csv',extra_formats=['txt'],skip_if_unchanged=True),runs=2)
  self.assertFalse(py[1].get('unchanged') or False,'同時出力があるときは、前回と同じでも止めない')
  self.assertEqual(len(py[1]['extra_formats']),1)



 def test_extra_formats_failure(self):
  """同時出力の 1 つが公開できなくても、主の出力と残りは続ける。公開先をフォルダーにして、公開できなくする。
  結果は OS で違う（Linux: 転ぶ〈失敗 TXT・行に error〉。Windows: フォルダーを PermissionError と見て「使用中」として保留にする〈更新保留 TXT・
  行は ok のまま published=False〉）。どちらの OS でも、Python と Rust が同じ答えになること〈突き合わせ〉と、OS ごとの形を確かめる"""
  def pre(b):
   (b/'out').mkdir(exist_ok=True);(b/'out'/'out.txt').mkdir()
  py,_=self.run_one(self.job('csv',extra_formats=['txt','sqlite3']),pre=pre,os_native=True)
  r=py[0];self.assertTrue(r['ok'],r);txt,sql=r['extra_formats']
  self.assertTrue(sql['ok'] and sql['published'],sql)                 # 残りは続く
  if os.name=='nt':
   self.assertTrue(txt['ok'] and not txt['published'],txt);self.assertIn('更新保留 TXT',r['result'])
  else:
   self.assertFalse(txt['ok'],txt);self.assertTrue(txt['error']);self.assertIn('失敗 TXT',r['result'])

 def variants_job(self,fmt='csv',**kw):
  var=dict({'enabled':True,'item':'営業所','scope':'listed','values':['A','B','C'],'pattern':'v_{値}','folder':'','method':'combined'},**kw.pop('var',{}))
  return self.job(fmt,variants=var,**kw)

 @staticmethod
 def CSV(*rows,head='営業所'):
  return (head+',数量\n'+''.join(r+'\n' for r in rows)).encode('cp932')

 def test_variants_combined(self):
  """値ごとに分けて出す回（まとめて 1 回）: 条件を外し・値ごとに分けて・変換して公開する。進み具合の板の最後まで Python と同じ"""
  save=self.CSV('A,1','B,2','C,3','A,4','D,5')
  py,_=self.run_one(self.variants_job(),save_csv=save,rne_items=('営業所',))
  r=py[0];self.assertTrue(r['ok'],r);self.assertEqual(len(r['variant_results']),3);self.assertEqual(r['rows'],4)
  self.run_one(self.variants_job('txt'),save_csv=save,rne_items=('営業所',))
  self.run_one(self.variants_job('sqlite3'),save_csv=save,rne_items=('営業所',))
  self.run_one(self.variants_job('xlsx'),save_csv=save,rne_items=('営業所',))        # 直接受信はしない（CSV を通して値ごとに分ける）

 def test_variants_parallel(self):
  """値ごとに並列: 値ごとに別のワーカーを起こして問い合わせ、まとめる。子のワーカーも Rust（親と同じ実行ファイル）で動く"""
  save=self.CSV('A,1','B,2','C,3','A,4','D,5')
  py,_=self.run_one(self.variants_job(var={'method':'parallel'}),save_csv=save,rne_items=('営業所',))
  r=py[0];self.assertTrue(r['ok'],r);self.assertEqual(len(r['variant_results']),3);self.assertEqual(r['variant_method'] if 'variant_method' in r else 'parallel','parallel')
  py,_=self.run_one(self.variants_job(var={'method':'parallel','values':['A','X']}),save_csv=save,rne_items=('営業所',))   # 値の行が無い値も 1 本
  self.assertEqual(len(py[0]['variant_results']),2)

 def test_variants_everything(self):
  save=self.CSV('A,1','B,2','C,3','A,4')
  py,_=self.run_one(self.variants_job(var={'scope':'all','values':[]}),save_csv=save,rne_items=('営業所',))
  self.assertTrue(py[0]['ok'],py[0]);self.assertEqual(len(py[0]['variant_results']),3)
  # 名前が衝突する（{値} が無い）
  py,_=self.run_one(self.variants_job(var={'scope':'all','values':[],'pattern':'same'}),save_csv=save,rne_items=('営業所',))
  self.assertFalse(py[0]['ok']);self.assertIn('値ごとの出し先を決められません',py[0]['error'])

 def test_variants_failures(self):
  save=self.CSV('A,1','B,2')
  py,_=self.run_one(self.variants_job(var={'item':'無い列'}),save_csv=save,rne_items=('営業所',));self.assertFalse(py[0]['ok'])
  py,_=self.run_one(self.variants_job(),save_csv=self.CSV('x,1'),rne_items=('営業所',));self.assertFalse(py[0]['ok']);self.assertIn('外せず',py[0]['error'])      # RNE のキーの値しか出てこない＝条件を外せなかった
  py,_=self.run_one(self.variants_job(),save_csv=self.CSV('X,1'),rne_items=('営業所',));self.assertTrue(py[0]['ok'])        # 値の行が 1 つも無くても、空のファイルを出す
  py,_=self.run_one(self.variants_job(),save_csv=save,make_rne=False);self.assertFalse(py[0]['ok'])


 def test_variants_side_axis(self):
  """表側に同じ名前の管理ポイントがあれば、サーバー側で絞ろうとする（偽の DLL は絞れず、理由が note に残る）"""
  save=self.CSV('x,1','y,2',head='用途名')
  py,_=self.run_one(self.variants_job(var={'item':'用途名','values':['x']}),save_csv=save,rne_items=('用途名',))
  self.assertTrue(py[0]['ok'],py[0]);self.assertNotIn('表側に',json.dumps(py[0]['variant_note'],ensure_ascii=False))


if __name__=='__main__':
 unittest.main()
