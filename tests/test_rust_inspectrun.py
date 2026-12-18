"""RNE の読み取りを別のプロセスで行う作業（desktop/core/src/inspectrun.rs・段 N3b-2）が、Python の process_catalog_inspect（app.py。ログオン・データソースへの接続・RNE を開く
ところまで含む）と同じ答え・同じ呼び出しの記録になるか。

実機の Navigator へはつながない。偽の DLL（desktop/fakenavi。`SymNaviA.dll` の名前で置く）へ、同じ置き場の接続情報（NAVI_SECRET_FILE）を読ませて、
  - Python: 本物の app.process_catalog_inspect（DLL を読み込む入り口だけ偽の DLL へ差し替える。Python の NavigatorApi は Windows でしか動かないため）
  - Rust : `datarelay-core --navi-worker payload.json`（製品の窓の実行ファイルも同じ入り口を持つ）
で比べる。答えの辞書（elapsed を除く）と、偽の DLL が記録した呼び出しの順序と引数（ログオン・つなぐ先・RNE を開く・読む）が同じであること。
親の側（run_inspect_worker。落ちたら名前なしでやり直す・時間切れ・子を起こせない）は、作り物の実行ファイル（Linux のシェルスクリプト）で確かめる。
DLL の探し方〈NavigatorApi.__init__ の候補・断り・bit 数〉の突き合わせは、Python が Windows でしか動かないので Windows の CI だけが確かめる。
実行: python -m unittest tests.test_rust_inspectrun -v
"""
import json,os,stat,subprocess,sys,tempfile,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path[:0]=[str(ROOT),str(ROOT/'lib'),str(ROOT/'tests')]
import golden  # noqa: E402
from test_rust_parity import core_exe  # noqa: E402
from test_rust_navi import fake_dll,read_trace  # noqa: E402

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
case=json.loads(sys.stdin.read())
out=app.process_catalog_inspect(case['job'],case['cfg'],'','','',case['want'])
out.pop('elapsed',None)
print(json.dumps(out,ensure_ascii=False,default=str))
"""


def vault(profiles=None,user='ok',pw='pw'):
 return {'user':user,'password':pw,'server':'','profiles':profiles or [],'origin':'form'}


class InspectRunTest(unittest.TestCase):
 maxDiff=None

 def setup(self,tmp,rne='cats.RNE',vault_data=None,want=('points','items'),read_names=True,known=(),conf=None,axis=None,settings=None):
  t=Path(tmp).resolve();(t/'dll').mkdir();(t/'rne').mkdir();(t/'local').mkdir()
  dll=t/'dll'/'SymNaviA.dll';dll.write_bytes(fake_dll().read_bytes())
  rp=t/'rne'/rne;rp.write_text('x',encoding='utf-8')
  if vault_data is not None:(t/'vault.json').write_text(json.dumps(vault_data,ensure_ascii=False),encoding='utf-8')
  job={'name':'試験','rne_path':str(rp),'rne':rne,'_read_names':read_names,'_known_columns':list(known)}
  cfg={'navigator_api_dll':str(dll),'rne_folder':str(t/'rne'),'settings':{},'jobs':[]}
  if axis is not None:job['_axis']=axis
  if settings is not None:cfg['settings']=settings
  if conf is not None:
   (t/'symnavim.conf').write_text(conf,encoding='utf-8');cfg['symnavim_conf']=str(t/'symnavim.conf')
  return t,job,cfg,list(want)

 def env(self,t,trace):
  e=dict(os.environ,NAVI_TEST_CODEPAGE='cp932',NAVI_SECRET_FILE=str(t/'vault.json'),NAVI_LOCAL_ROOT=str(t/'local'),FAKENAVI_TRACE=str(trace),FAKE_DLL=str(fake_dll()),PYTHONIOENCODING='utf-8')
  return e

 def run_both(self,**kw):
  with tempfile.TemporaryDirectory() as tmp:
   t,job,cfg,want=self.setup(tmp,**kw)
   pt=t/'py.trace';rt=t/'rs.trace'
   norm=lambda v:json.loads(json.dumps(v,ensure_ascii=False).replace(str(t),'<T>').replace(str(t).replace('\\','\\\\'),'<T>'))
   def py_side():
    r=subprocess.run([sys.executable,'-c',PY_RUNNER,str(ROOT)],input=json.dumps({'job':job,'cfg':cfg,'want':want},ensure_ascii=False),capture_output=True,text=True,
                     encoding='utf-8',timeout=180,env=self.env(t,pt))
    if r.returncode:raise AssertionError(r.stderr[-2500:])
    return {'res':norm(json.loads(r.stdout.strip().splitlines()[-1])),'trace':norm(read_trace(pt))}
   # 段 9b: Python の側（答えと、偽の DLL が記録した呼び出し）は、写し取った答えで比べる（Linux だけ。理由は tests/golden.py）
   pyv=golden.answer(__name__,'inspect_run',{'job':job,'cfg':cfg,'want':want,'kw':kw},t,py_side,salt=PY_RUNNER,restore=False)
   py=pyv['res']
   payload=t/'payload.json';payload.write_text(json.dumps({'job':job,'cfg':cfg,'inspect':{'want':want},'program':str(ROOT)},ensure_ascii=False),encoding='utf-8')
   res=t/'result.json'
   e=self.env(t,rt);e['NAVI_WORKER_RESULT']=str(res)
   p=subprocess.run([str(core_exe()),'--navi-worker',str(payload)],capture_output=True,text=True,encoding='utf-8',timeout=180,env=e)
   rs=json.loads(res.read_text(encoding='utf-8'));rs.pop('elapsed',None)
   self.assertEqual(norm(rs),py,'答え')
   self.assertEqual(norm(read_trace(rt)),pyv['trace'],'呼び出しの順序と引数')
   self.assertEqual(p.returncode,0 if py.get('ok') else 2)
   return py,pyv['trace']

 def test_inspect_through_login_and_connections(self):
  prof=[{'section':'ApiRda','kind':'rda','user':'ok','password':'x','server':'srv','option':'','resource':'','resource_kind':'0'}]
  for rne in ('cats.RNE','受注.RNE','notime.RNE','baddi.RNE'):
   for want in (('points','items'),('axes',),('points','items','axes')):
    for names in (True,False):
     py,tr=self.run_both(rne=rne,vault_data=vault(prof),want=want,read_names=names)
     self.assertTrue(py.get('ok'),py)
  self.assertTrue(any(x.get('fn')=='NaviConnectRDA' or 'RDA' in json.dumps(x) for x in tr),'RDA へもつないだ記録がある')
  self.assertTrue(any('Oracle' in json.dumps(x) for x in tr),'Oracle の流用もした記録がある')

 def test_axis_values_and_known_columns(self):
  ax=lambda locate,index,column,location:{'locate':locate,'index':index,'column':column,'location':location}
  for axis in (ax(2,0,'支店','表頭'),ax(1,1,'明細番号','表側'),ax(3,0,'区分','条件')):
   for settings in (None,{'row_axis_category_limit':2},{'row_axis_category_limit':0},{'row_axis_category_limit':'3'}):
    py,_=self.run_both(rne='cats.RNE',vault_data=vault(),want=('axis_values',),axis=axis,settings=settings)
    self.assertTrue(py.get('ok') and py.get('axis_values'),py)
  self.run_both(rne='cats.RNE',vault_data=vault(),want=())   # 何も頼まないときは 点と項目
  for bad in ('x','3.5',' 4 ',2.9,True):
   self.run_both(rne='cats.RNE',vault_data=vault(),want=('axis_values',),axis=ax(2,0,'支店','表頭'),settings={'row_axis_category_limit':bad})
  self.run_both(rne='cats.RNE',vault_data=vault(),want=('points',),settings={'row_axis_category_limit':'x'})   # 軸の値を頼まないなら読まない
  self.run_both(rne='受注.RNE',vault_data=vault(),want=('items',),known=['売上','得意先','無い'])

 def test_falls_back_to_symnavim_conf_when_the_vault_is_empty(self):
  conf='[Default]\nSymNaviServer = srv:2001\nSymNaviUSERID = ok\nSymNaviPASSWD = pw\n\n[ApiOracle]\nuser = ok\npasswd = orapw\nserver = oradb\n'
  py,tr=self.run_both(vault_data=None,conf=conf);self.assertTrue(py.get('ok'),py)
  self.assertTrue(any('Oracle' in json.dumps(x) for x in tr))
  py,_=self.run_both(vault_data=vault(user='bad'),conf=conf);self.assertFalse(py['ok'],'置き場に在れば conf は見ない')

 def test_failures_have_the_same_text(self):
  py,_=self.run_both(vault_data=None);self.assertFalse(py['ok']);self.assertIn('接続情報が登録されていません',py['error'])
  py,_=self.run_both(vault_data=vault(user='bad'));self.assertFalse(py['ok'])
  py,_=self.run_both(rne='broken.RNE',vault_data=vault());self.assertFalse(py['ok'])
  py,_=self.run_both(rne='silent.RNE',vault_data=vault());self.assertFalse(py['ok'])
  py,_=self.run_both(vault_data=vault(profiles=[{'kind':'unknown'}]));self.assertFalse(py['ok']);self.assertIn('未対応',py['error'])


@unittest.skipIf(os.name=='nt','親の側の試験は作り物の実行ファイル（シェルスクリプト）を使うので Linux だけ')
class ParentTest(unittest.TestCase):
 def fake_exe(self,tmp,body):
  p=Path(tmp)/'worker.sh';p.write_text('#!/bin/sh\n'+body+'\n',encoding='utf-8');p.chmod(p.stat().st_mode|stat.S_IEXEC);return p

 def call(self,exe,job=None,timeout=20,env_local=None):
  q=json.dumps({'fn':'inspect_worker','args':{'exe':str(exe),'program':str(ROOT),'job':job or {'name':'試験','rne':'a.RNE'},'cfg':{},'want':['points'],'timeout':timeout}},ensure_ascii=False)+'\n'
  r=subprocess.run([str(core_exe()),'call'],input=q,capture_output=True,text=True,encoding='utf-8',timeout=120,env=dict(os.environ,NAVI_LOCAL_ROOT=env_local or tempfile.gettempdir()))
  self.assertEqual(r.returncode,0,r.stderr[-1500:]);a=json.loads(r.stdout.strip().splitlines()[-1]);self.assertTrue(a['ok'],a);return a['result']

 def test_result_is_returned(self):
  with tempfile.TemporaryDirectory() as tmp:
   exe=self.fake_exe(tmp,'echo \'{"ok":true,"points":[1]}\' > "$NAVI_WORKER_RESULT"')
   self.assertEqual(self.call(exe,env_local=tmp),{'ok':True,'points':[1]})
   left=[p.name for p in (Path(tmp)/'runtime').glob('inspect_*')] if (Path(tmp)/'runtime').is_dir() else []
   self.assertEqual(left,[],'作業フォルダーは片付ける')

 def test_crash_retries_once_without_names(self):
  with tempfile.TemporaryDirectory() as tmp:
   # 1 回目（名前あり）は結果を書かずに落ちる。payload の _read_names が false のときだけ成功する
   exe=self.fake_exe(tmp,'if grep -q \'"_read_names":false\' "$2"; then echo \'{"ok":true,"points":[]}\' > "$NAVI_WORKER_RESULT"; else exit 139; fi')
   r=self.call(exe,env_local=tmp)
   self.assertEqual(r,{'ok':True,'points':[],'names_skipped':True})

 def test_crash_twice_is_reported_as_crashed(self):
  with tempfile.TemporaryDirectory() as tmp:
   r=self.call(self.fake_exe(tmp,'exit 3'),env_local=tmp)
   self.assertFalse(r['ok']);self.assertTrue(r['crashed']);self.assertEqual(r['returncode'],3)
   self.assertEqual(r['error'],'RNEの読み取り中に読み取りプロセスが異常終了しました（終了コード 3）。このRNEでは読み取りを行えません。通常の実行には影響しません。')

 def test_timeout_and_unstartable_exe(self):
  with tempfile.TemporaryDirectory() as tmp:
   r=self.call(self.fake_exe(tmp,'sleep 30'),timeout=1,env_local=tmp)
   self.assertEqual(r,{'ok':False,'error':'読み取りが1秒を超えたため中止しました'})
   r=self.call(Path(tmp)/'無い',env_local=tmp)
   self.assertFalse(r['ok']);self.assertIn('読み取りのプロセスを起こせません',r['error'])


if __name__=='__main__':
 unittest.main()
