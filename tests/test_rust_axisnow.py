"""実行の直前に軸と値を読み直す処理（desktop/core/src/axisnow.rs・段 N4-10）が、Python の resolve_axis_now（app.py）と同じ答えになるか。

実機の Navigator へはつながない。偽の DLL（desktop/fakenavi。`SymNaviA.dll` の名前で置く）へ、同じ問い合わせを流して比べる。
  - Python: 本物の app.resolve_axis_now（読み取りのワーカーは、同じプロセスの中で process_catalog_inspect を呼ぶ形へ差し替え、
    DLL を読み込む入り口だけ偽の DLL へ差し替える。Python の NavigatorApi は Windows でしか動かないため）
  - Rust : datarelay-core call axis_now（読み取りは別のプロセス --navi-worker）
軸の決め方（既定・散らばり・名前・表側の番号）、名前で決まっていて事前の情報があるとき（読み直さずその軸だけ使う）、
事前の情報と顔ぶれが違うときの変化の記録、出力に空の値がある軸、軸が 1 本も使えないとき、を比べる。
実行: python -m unittest tests.test_rust_axisnow -v
"""
import csv,io,json,os,subprocess,sys,tempfile,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path[:0]=[str(ROOT),str(ROOT/'lib'),str(ROOT/'tests')]
import test_rust_rnelayout as L  # noqa: E402
from test_rust_navi import fake_dll  # noqa: E402
from test_rust_parity import core_exe  # noqa: E402
import golden,materials  # noqa: E402

PY_RUNNER=r"""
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
c=json.loads(sys.stdin.read())
out=app.resolve_axis_now(c['job'],c['cfg'],c['rne'],c['parts'],c.get('prefer') or '',c.get('hint'),c.get('line') or '',c.get('choice'))
print(json.dumps(out,ensure_ascii=False,default=str))
"""

PY_PREP=PY_RUNNER.split("c=json.loads")[0]+r"""
app.update_parallel_line=lambda *a,**k:None
c=json.loads(sys.stdin.read())
try:
 axis,ap,el=app._prepare_row_parts(c['job'],c['cfg'],c['rne'],c['chosen'],c.get('line') or '')
 print(json.dumps({'axis':axis,'ap':ap},ensure_ascii=False,default=str))
except RuntimeError as e:
 print(json.dumps({'error':str(e)},ensure_ascii=False))
"""


def norm(v,t):
 s=json.dumps(v,ensure_ascii=False,sort_keys=True)
 return json.loads(s.replace(str(t),'<T>').replace(str(t).replace('\\','\\\\'),'<T>'))


class AxisNowParityTest(unittest.TestCase):
 maxDiff=None

 def setup(self,t,rne_name='cats.RNE',blank=False):
  (t/'dll').mkdir();(t/'rne').mkdir();(t/'out').mkdir()
  dll=t/'dll'/'SymNaviA.dll';dll.write_bytes(fake_dll().read_bytes())
  (t/'vault.json').write_text(json.dumps({'user':'ok','password':'pw','server':'','profiles':[],'origin':'form'},ensure_ascii=False),encoding='utf-8')
  rp=t/'rne'/rne_name;rp.write_bytes(L.to_bytes(L.build(conds=False,crosstab=False)));materials.settime(rp)
  rows=[['得意先','区分','支店','備考']]+[[f'客{i%4}',('' if blank and i%5==0 else f'区{i%2}'),f'店{i%3}','メモ'] for i in range(40)]
  buf=io.StringIO();csv.writer(buf,lineterminator='\r\n').writerows(rows);(t/'out'/'o.csv').write_bytes(buf.getvalue().encode('cp932'))
  cfg={'rne_folder':str(t/'rne'),'default_output_folder':str(t/'out'),'navigator_api_dll':str(dll),'accdb_template':str(t/'x.accdb'),
       'settings':{'split_trial_timeout_seconds':120},'jobs':[]}
  job={'id':'j1','name':'見本','source':'rne','rne':rne_name,'rne_path':str(rp),'output_format':'csv','output_file':'o.csv','output_folder':str(t/'out'),
       'type':'詳細データ','enabled':True}
  return cfg,job,str(rp)

 def env(self,t,side):
  return dict(os.environ,NAVI_TEST_CODEPAGE='cp932',NAVI_SECRET_FILE=str(t/'vault.json'),NAVI_LOCAL_ROOT=str(t/side/'local'),
              NAVI_DATA_ROOT=str(t/side/'data'),NAVI_CONFIG_DIR=str(t/side/'data'/'Config'),FAKE_DLL=str(fake_dll()),PYTHONIOENCODING='utf-8',DATARELAY_NO_BOOT='1')

 def both(self,t,cfg,job,rp,**kw):
  case=dict(job=job,cfg=cfg,rne=rp,**kw)
  def py_side():
   (t/'py'/'local').mkdir(parents=True,exist_ok=True);(t/'py'/'data'/'Config').mkdir(parents=True,exist_ok=True)
   r=subprocess.run([sys.executable,'-c',PY_RUNNER,str(ROOT)],input=json.dumps(case,ensure_ascii=False),capture_output=True,text=True,encoding='utf-8',timeout=300,env=self.env(t,'py'),cwd=str(ROOT))
   if r.returncode:raise AssertionError(r.stderr[-2500:])
   return norm(json.loads(r.stdout.strip().splitlines()[-1]),t)
  # 段 9b: Python の側は、写し取った答えで比べる（Linux だけ。理由は tests/golden.py）。頼みに、置いたファイルの中身（出力の CSV・接続情報）を入れる
  py=golden.answer(__name__,'axis_now',{'case':case,'files':golden.fs_state(t,skip=('dll','py','rs'))},t,py_side,salt=PY_RUNNER,restore=False)
  (t/'rs'/'local').mkdir(parents=True,exist_ok=True);(t/'rs'/'data'/'Config').mkdir(parents=True,exist_ok=True)
  q={'fn':'axis_now','args':dict(base=str(ROOT),rne=rp,**{k:v for k,v in case.items() if k!='rne'})}
  r=subprocess.run([str(core_exe()),'call'],input=json.dumps(q,ensure_ascii=False)+'\n',capture_output=True,text=True,encoding='utf-8',timeout=300,env=self.env(t,'rs'),cwd=str(ROOT))
  self.assertEqual(r.returncode,0,r.stderr[-2000:])
  o=json.loads(r.stdout.strip().splitlines()[-1]);self.assertTrue(o['ok'],o)
  self.assertFalse(o['result'].get('unsure'),o)
  return py,norm(o['result']['out'],t)

 def same(self,t,cfg,job,rp,**kw):
  py,rs=self.both(t,cfg,job,rp,**kw);self.assertEqual(rs,py,kw);return py

 def test_choices(self):
  with tempfile.TemporaryDirectory() as tmp:
   t=Path(tmp).resolve();cfg,job,rp=self.setup(t)
   r=self.same(t,cfg,job,rp,parts=2);self.assertTrue(r['axis'] or r['error'],r)
   self.same(t,cfg,job,rp,parts=3)
   self.same(t,cfg,job,rp,parts=8)
   self.same(t,cfg,job,rp,parts=2,choice={'mode':'balanced'})
   self.same(t,cfg,job,rp,parts=2,choice={'mode':'index','index':2})
   self.same(t,cfg,job,rp,parts=2,choice={'mode':'name','name':'支店'})
   self.same(t,cfg,job,rp,parts=2,prefer='得意先')
   self.same(t,cfg,job,rp,parts=2,prefer='無い軸')
   self.same(t,cfg,job,rp,parts=2,line='ライン 3')

 def test_hint(self):
  """名前で決まっていて事前の情報があれば、その軸だけを使う。顔ぶれの変化を記録する"""
  with tempfile.TemporaryDirectory() as tmp:
   t=Path(tmp).resolve();cfg,job,rp=self.setup(t)
   base=self.same(t,cfg,job,rp,parts=2,prefer='得意先')
   ax=base['axis'];self.assertTrue(ax,base)
   hint={k:ax[k] for k in ('name','location','locate','index','type_name') if k in ax}
   self.same(t,cfg,job,rp,parts=2,prefer=ax['name'],hint=hint)                                    # 読み直さない
   self.same(t,cfg,job,rp,parts=2,prefer=ax['name'],hint=dict(hint,category_count=ax['category_count']-1,categories=ax['categories'][:-1]))
   self.same(t,cfg,job,rp,parts=2,prefer=ax['name'],hint=dict(hint,category_count=len(ax['categories']),categories=['別1']+ax['categories'][1:]))
   self.same(t,cfg,job,rp,parts=2,prefer=ax['name'],hint=dict(hint,category_count=99))
   self.same(t,cfg,job,rp,parts=2,prefer=ax['name'],hint=dict(hint,name='別名'))                   # 名前が合わない
   self.same(t,cfg,job,rp,parts=2,hint=hint)                                                         # 名前の指定なし
   self.same(t,cfg,job,rp,parts=2,prefer=ax['name'],hint={})                                         # 空の事前の情報は無いのと同じ
   old=[f'旧{i}' for i in range(10)]+ax['categories'][2:]
   self.same(t,cfg,job,rp,parts=2,prefer=ax['name'],hint=dict(hint,category_count=len(old),categories=old))   # 増減が 8 を超える（見本は 8 件まで）
   self.same(t,cfg,job,rp,parts=1,prefer=ax['name'])                                                  # 1 分割は 2 分割として選ぶ

 def test_blank_and_errors(self):
  with tempfile.TemporaryDirectory() as tmp:
   t=Path(tmp).resolve();cfg,job,rp=self.setup(t,blank=True)
   self.same(t,cfg,job,rp,parts=2)
   self.same(t,cfg,job,rp,parts=2,prefer='区分')
  with tempfile.TemporaryDirectory() as tmp:
   t=Path(tmp).resolve();cfg,job,rp=self.setup(t)
   rows=[['得意先','区分','支店','備考']]+[[('' if i%5==0 else f'客{i%4}'),('' if i%5==0 else f'区{i%2}'),('' if i%5==0 else f'店{i%3}'),('' if i%5==0 else 'メモ')] for i in range(40)]
   buf=io.StringIO();csv.writer(buf,lineterminator='\r\n').writerows(rows);(t/'out'/'o.csv').write_bytes(buf.getvalue().encode('cp932'))
   self.same(t,cfg,job,rp,parts=2)     # どの列にも空の行がある出力
  with tempfile.TemporaryDirectory() as tmp:
   t=Path(tmp).resolve();cfg,job,rp=self.setup(t,rne_name='plain.RNE')
   self.same(t,cfg,job,rp,parts=2)
  with tempfile.TemporaryDirectory() as tmp:
   t=Path(tmp).resolve();cfg,job,rp=self.setup(t,rne_name='broken.RNE')
   self.same(t,cfg,job,rp,parts=2)
  with tempfile.TemporaryDirectory() as tmp:
   t=Path(tmp).resolve();cfg,job,rp=self.setup(t)
   (t/'vault.json').write_text('{}',encoding='utf-8')
   self.same(t,cfg,job,rp,parts=2)

 SAVE_TIMING='import sys;sys.path[:0]=[sys.argv[1],sys.argv[1]+"/lib"];import app;app.init_settings_db();app.save_rne_timing(sys.argv[2],1.0,2.0,3.0,int(sys.argv[3]),4);app.flush_local_to_master("test")'

 def seed_timing(self,t,side,rp,rows):
  """この RNE の速さの控え（行数）を、側 side の置き場へ入れる。rows が None なら何もしない。"""
  if rows is None:return
  live=lambda d:subprocess.run([sys.executable,'-c',self.SAVE_TIMING,str(ROOT),rp,str(rows)],env=dict(self.env(d.parent,d.name),**golden.py_env(type(self).__module__)),cwd=str(ROOT),check=True,capture_output=True)
  materials.seeded(type(self).__module__,{'rows':rows,'rne':rp},t,t/side,rp,live,self.SAVE_TIMING)

 def prep(self,t,cfg,job,rp,chosen,line='',timing_rows=None):
  case=dict(job=job,cfg=cfg,rne=rp,chosen=chosen,line=line)
  def py_side():
   (t/'py'/'local').mkdir(parents=True,exist_ok=True);(t/'py'/'data'/'Config').mkdir(parents=True,exist_ok=True)
   e=self.env(t,'py')
   self.seed_timing(t,'py',rp,timing_rows)
   r=subprocess.run([sys.executable,'-c',PY_PREP,str(ROOT)],input=json.dumps(case,ensure_ascii=False),capture_output=True,text=True,encoding='utf-8',timeout=300,env=e,cwd=str(ROOT))
   if r.returncode:raise AssertionError(r.stderr[-2500:])
   return norm(json.loads(r.stdout.strip().splitlines()[-1]),t)
  # 段 9b: Python の側は、写し取った答えで比べる（Linux だけ。理由は tests/golden.py）
  py=golden.answer(__name__,'prepare_row',{'case':case,'timing_rows':timing_rows,'files':golden.fs_state(t,skip=('dll','py','rs'))},t,py_side,salt=PY_PREP,restore=False)
  (t/'rs'/'local').mkdir(parents=True,exist_ok=True);(t/'rs'/'data'/'Config').mkdir(parents=True,exist_ok=True)
  e=self.env(t,'rs')
  self.seed_timing(t,'rs',rp,timing_rows)
  q={'fn':'prepare_row','args':dict(base=str(ROOT),**case)}
  r=subprocess.run([str(core_exe()),'call'],input=json.dumps(q,ensure_ascii=False)+'\n',capture_output=True,text=True,encoding='utf-8',timeout=300,env=e,cwd=str(ROOT))
  self.assertEqual(r.returncode,0,r.stderr[-2000:])
  o=json.loads(r.stdout.strip().splitlines()[-1]);self.assertTrue(o['ok'],o);self.assertFalse(o['result'].get('unsure'),o)
  rs=norm(o['result'],t);self.assertEqual(rs,py,chosen);return py

 def test_prepare_row_parts(self):
  """保存済みの割り当てから、実行の直前に軸を読み直して片へ配る"""
  with tempfile.TemporaryDirectory() as tmp:
   t=Path(tmp).resolve();cfg,job,rp=self.setup(t)
   row=dict(parts=2,axis_name='得意先',axis_location='表側',axis_index=0,axis_type='マスタ型',choice_mode='name',choice_name='得意先')
   r=self.prep(t,cfg,job,rp,{'row':row});self.assertEqual(len(r['ap']),2,r)
   self.prep(t,cfg,job,rp,{'row':dict(row,parts=3)})
   self.prep(t,cfg,job,rp,{'row':dict(row,parts=8)})                                    # 値の数まで落ちる
   self.prep(t,cfg,job,rp,{'row':dict(row,axis_name='無い軸',choice_name='無い軸')})      # 名指しした軸が無い
   self.prep(t,cfg,job,rp,{'row':dict(row,axis_name='月度',choice_name='月度',axis_location='条件',axis_type='')})   # 時間型は期間で割る
   self.prep(t,cfg,job,rp,{'row':{'parts':2}})                                           # 軸を名指ししない
   self.prep(t,cfg,job,rp,{'row':{}})
   self.prep(t,cfg,job,rp,{})
   self.prep(t,cfg,job,rp,{'row':dict(row,choice_mode='balanced',choice_index=2)},line='ライン 2')
   free=dict(parts=2,choice_mode='first')                                              # 軸を名指ししない決め方
   for extra in ({},{'choice_mode':'balanced'},{'choice_mode':'index','choice_index':2},{'choice_mode':'name','choice_name':'備考'},{'parts':1},{'parts':0},
                 {'axis_index':1,'axis_name':'備考','axis_location':'表頭','axis_type':'マスタ型'}):
    self.prep(t,cfg,job,rp,{'row':dict(free,**extra)})
   self.prep(t,cfg,job,rp,{'row':row},timing_rows=1000)                                 # 速さの控えの行数が、見込みの元になる
   self.prep(t,cfg,job,rp,{'row':dict(row,axis_name='月度',choice_name='月度',axis_location='条件',axis_type='')},timing_rows=1000)
  with tempfile.TemporaryDirectory() as tmp:
   t=Path(tmp).resolve();cfg,job,rp=self.setup(t)
   (t/'out'/'o.csv').unlink()                                                             # 直近の出力が無い（重みなし）
   self.prep(t,cfg,job,rp,{'row':dict(parts=2,axis_name='得意先',choice_mode='name',choice_name='得意先')})
  with tempfile.TemporaryDirectory() as tmp:
   t=Path(tmp).resolve();cfg,job,rp=self.setup(t,rne_name='plain.RNE')
   self.prep(t,cfg,job,rp,{'row':dict(parts=2,axis_name='得意先')})
  with tempfile.TemporaryDirectory() as tmp:
   t=Path(tmp).resolve();cfg,job,rp=self.setup(t)
   (t/'vault.json').write_text('{}',encoding='utf-8')
   r=self.prep(t,cfg,job,rp,{'row':dict(parts=2,axis_name='得意先')});self.assertIn('error',r)


if __name__=='__main__':
 unittest.main()
