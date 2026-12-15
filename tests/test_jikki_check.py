"""実機チェック（desktop/core/src/jikki.rs・jikkicmp.rs。`DataRelay.exe --jikki-check`）。

登録した対象を Python のワーカーと Rust のワーカーで 1 件ずつ流し、出力の中身を比べて、日本語の一覧にする道具が、
  - 同じ答えなら「全部 OK」と言い、
  - わざと違いを作ると「違う（どの行・どの列）」と言い、
  - Rust が受け持たない対象は「Rust 未対応」（違いではない）に分け、
  - 流すたびに出力が変わる対象は「チェックしない」にし、
  - 本番の出力・設定を書き換えない
ことを、手元の窓なしの口（`datarelay-core jikki-check`）で確かめる。実機の Navigator・共有フォルダーでの動きは確かめていない。
Navigator は偽の DLL（desktop/fakenavi）。Python 側のワーカーは、偽の DLL へ差し替える薄い起動役（FAKEPY）を通して流す。
実行: python -m unittest tests.test_jikki_check -v
"""
import json,os,stat,subprocess,sys,tempfile,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path[:0]=[str(ROOT),str(ROOT/'lib'),str(ROOT/'tests')]
from test_rust_parity import core_exe  # noqa: E402
from test_rust_navi import fake_dll  # noqa: E402
import test_rust_rnelayout as L  # noqa: E402

SEED=r"""
import json,sys
sys.path[:0]=[sys.argv[1],sys.argv[1]+'/lib']
import app
spec=json.loads(sys.stdin.read());c=app.app.test_client()
cols=[{'name':'番号','field':1},{'name':'数量','field':2}]
lid=c.post('/api/text-layouts',json={'name':'受注','mode':'delimited','delimiter':'comma','header_row':True,'encoding':'cp932','columns':cols}).get_json()['layout']['id']
# 正規表現の区切りは Python の re でしか確かめられないので、Rust のワーカーは受け持たない（実機チェックでは「Rust 未対応」）
rid=c.post('/api/text-layouts',json={'name':'正規表現','mode':'delimited','delimiter':'regex','delimiter_text':'[,]+','header_row':True,'encoding':'cp932','columns':cols}).get_json()['layout']['id']
cfg=app.load();cfg['jobs']=[dict(j,layout_id=(rid if j.get('_regex') else lid)) for j in spec['jobs']];cfg['settings'].update(spec.get('settings') or {})
cfg.update(spec.get('cfg') or {})
app.save(cfg);app.flush_local_to_master('test')
print(json.dumps({'ok':True}))
"""

# Python のワーカーを動かす役。偽の DLL へ差し替え、MUTATE=1 なら出力の CSV をわざと壊す（COUNT なら毎回違う壊し方）
FAKEPY=r'''#!{py}
import json,os,runpy,subprocess,sys
from pathlib import Path
R=os.environ['REPO_ROOT']
payload=json.loads(Path(sys.argv[2]).read_text(encoding='utf-8'))
code=subprocess.run([sys.executable,os.environ['SHIM'],sys.argv[2]]).returncode
mode=os.environ.get('MUTATE','')
out=Path(payload['job'].get('output_folder') or '')
if mode and out.is_dir():
 n=Path(os.environ['COUNTER']);k=int(n.read_text()) if n.exists() else 0;n.write_text(str(k+1))
 for f in out.glob('*.csv'):
  f.write_bytes(f.read_bytes().replace(b'B,2',b'B,%d'%(9+(k if mode=='COUNT' else 0))))
sys.exit(code)
'''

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
sys.argv=[R+'/lib/api_worker.py']+sys.argv[1:]
runpy.run_path(R+'/lib/api_worker.py',run_name='__main__')
"""


class JikkiCheckTest(unittest.TestCase):
 maxDiff=None

 def setUp(self):
  self.tmp=tempfile.TemporaryDirectory();self.t=Path(self.tmp.name).resolve()
  t=self.t
  (t/'in').mkdir();(t/'dll').mkdir();(t/'rne').mkdir();(t/'prod_out').mkdir()
  (t/'in'/'a.txt').write_bytes('A,1\r\nB,2\r\nC,3\r\n'.encode('cp932'))
  self.dll=t/'dll'/'SymNaviA.dll';self.dll.write_bytes(fake_dll().read_bytes())
  (t/'vault.json').write_text(json.dumps({'user':'ok','password':'pw','server':'','profiles':[],'origin':'form'},ensure_ascii=False),encoding='utf-8')
  (t/'shim.py').write_text(SHIM,encoding='utf-8')
  # Python のワーカーを動かす役。POSIX は #! 付きのスクリプトをそのまま、Windows は実行形式でないものを直接起こせない
  # （os error 193）ので、.cmd から python で呼ぶ（本番は実在の python.exe を起こすので、この問題は試験の用意だけ）
  body=t/'fakepy.py';body.write_text(FAKEPY.replace('{py}',sys.executable),encoding='utf-8')
  if os.name=='nt':
   fp=t/'fakepy.cmd';fp.write_text('@"%s" "%s" %%*\r\n'%(sys.executable,body),encoding='utf-8')
  else:
   fp=body;fp.chmod(fp.stat().st_mode|stat.S_IEXEC)
  self.env=dict(os.environ,DATARELAY_NO_BOOT='1',PYTHONIOENCODING='utf-8',NAVI_LOCAL_ROOT=str(t/'local'),NAVI_DATA_ROOT=str(t/'data'),
                NAVI_CONFIG_DIR=str(t/'data'/'Config'),NAVI_SECRET_FILE=str(t/'vault.json'),NAVI_TEST_CODEPAGE='cp932',
                FAKE_DLL=str(fake_dll()),REPO_ROOT=str(ROOT),SHIM=str(t/'shim.py'),COUNTER=str(t/'counter'),DATARELAY_PYTHON=str(fp),
                DATARELAY_PUBLISH_GRACE='0')
  for k in ('MUTATE',):self.env.pop(k,None)

 def tearDown(self):self.tmp.cleanup()

 def job(self,name,**kw):
  return dict({'id':name,'name':name,'source':'text','text_path':str(self.t/'in'/'a.txt'),'output_format':'csv','output_file':name+'.csv',
               'output_folder':str(self.t/'prod_out'),'naming_mode':'fixed','enabled':True,'rne':''},**kw)

 def seed(self,jobs,cfg=None):
  r=subprocess.run([sys.executable,'-c',SEED,str(ROOT)],input=json.dumps({'jobs':jobs,'cfg':cfg or {}},ensure_ascii=False),env=self.env,
                   capture_output=True,text=True,encoding='utf-8',timeout=300)
  if r.returncode:raise AssertionError(r.stderr[-3000:])

 def check(self,**env):
  e=dict(self.env,**env)
  r=subprocess.run([str(core_exe()),'jikki-check','--base',str(ROOT),'--root',str(self.t/'res')],env=e,cwd=str(ROOT),capture_output=True,text=True,
                   encoding='utf-8',timeout=900)
  return r

 def prod_files(self):return sorted(p.name for p in (self.t/'prod_out').rglob('*') if p.is_file())

 def test_all_ok_and_it_does_not_touch_production(self):
  """同じ答えなら全部 OK。未対応（正規表現の区切りの読取マスタ。結合・クエリは 2.166.0 から、後処理は 2.170.0 から、同時出力は 2.186.0 から Rust が受け持つ）と無効の対象は一覧の別の欄へ。本番の出し先には何も書かない。"""
  self.seed([self.job('受注CSV'),self.job('受注DB',output_format='sqlite3',output_file='o.sqlite3',table='仕掛'),
             self.job('正規表現の区切り',_regex=True),self.job('止めている',enabled=False)])
  r=self.check()
  self.assertEqual(r.returncode,0,r.stdout+r.stderr)
  self.assertIn('OK 2 件 ／ 違う 0 件 ／ Rust 未対応 1 件 ／ チェックしない 1 件',r.stdout)
  self.assertIn('既定で Rust のままで構いません',r.stdout)
  self.assertIn('・正規表現の区切り（',r.stdout)
  self.assertEqual(self.prod_files(),[],'本番の出し先に書いていない')
  html=next((self.t/'res').glob('*/report.html')).read_text(encoding='utf-8')
  self.assertIn('banner warn',html)  # 未対応・チェックしないがあるので、全部 OK の緑ではなく注意の色
  self.assertTrue((self.t/'res'/'last.txt').is_file())
  # OK の対象の一時の出力は残さない（流した 1 件めと 2 件めは OK）
  self.assertEqual(list((self.t/'res').glob('*/job_00[12]')),[])

 def test_all_ok_headline(self):
  self.seed([self.job('受注CSV')])
  r=self.check()
  self.assertEqual(r.returncode,0,r.stdout+r.stderr)
  self.assertIn('■ 全部 OK です',r.stdout)
  self.assertIn('全部で 1 件: OK 1 件',r.stdout)

 def test_a_difference_is_found_with_row_and_column(self):
  """Python 側の出力をわざと壊す（変異）と、「違う」と言い、何行目・何列目（列の名前）かを出す。"""
  self.seed([self.job('受注CSV'),self.job('受注CSV2',output_file='b.csv')])
  r=self.check(MUTATE='1')
  self.assertEqual(r.returncode,1,r.stdout+r.stderr)
  self.assertIn('違う 2 件',r.stdout)
  self.assertIn('この件を直します',r.stdout)
  self.assertRegex(r.stdout,r'2行目 2列目（数量）: Python「9」 / Rust「2」')
  self.assertEqual(self.prod_files(),[])

 def test_output_that_changes_every_run_is_not_checked(self):
  """Python どうしでも違う（データが動いている）なら、Rust のせいにせず「チェックしない」。"""
  self.seed([self.job('受注CSV')])
  r=self.check(MUTATE='COUNT')
  self.assertEqual(r.returncode,0,r.stdout+r.stderr)
  self.assertIn('チェックしない 1 件',r.stdout)
  self.assertIn('流すたびに出力が変わる',r.stdout)

 def test_rne_job_through_the_fake_dll(self):
  """Navigator（偽の DLL）から取る対象も、Python と Rust で同じなら OK。"""
  t=self.t
  rp=t/'rne'/'cats.RNE'
  extra=L.cond_item(20,'受注日','2026/1/1',2,3,['x'])
  rp.write_bytes(L.to_bytes(L.build(conds=False,crosstab=False,extra=extra,cond_ids=(20,))))
  job=dict(self.job('取得'),source='rne',rne='cats.RNE',rne_path=str(rp),text_path='',type='詳細データ',split_mode='off',sheet='S',table='仕掛')
  self.seed([job],{'rne_folder':str(t/'rne'),'navigator_api_dll':str(self.dll),'default_output_folder':str(t/'prod_out')})
  r=self.check(DATARELAY_FIXED_NOW='2026-12-11T09:05:07')
  self.assertEqual(r.returncode,0,r.stdout+r.stderr)
  self.assertIn('OK 1 件',r.stdout)
  self.assertEqual(self.prod_files(),[])

 def test_cmd_is_well_formed(self):
  """desktop/tools/jikki_check.cmd の形（Windows でしか動かないので、静的に確かめる）: CRLF・UTF-8・goto 先のラベルがある・終わりを待つ。"""
  raw=(ROOT/'desktop'/'tools'/'jikki_check.cmd').read_bytes()
  self.assertNotIn(b'\n',raw.replace(b'\r\n',b''),'改行は CRLF')
  text=raw.decode('utf-8')
  import re
  labels=set(re.findall(r'^:(\w+)',text,re.M))
  for g in re.findall(r'goto (\w+)',text):self.assertIn(g,labels,f'goto {g} の行き先がない')
  self.assertIn('start "" /wait "%EXE%" --jikki-check',text)
  self.assertIn('last.txt',text)


if __name__=='__main__':
 unittest.main()
