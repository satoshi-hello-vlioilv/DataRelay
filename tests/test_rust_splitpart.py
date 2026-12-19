"""分割の 1 パート（desktop/core/src/splitpart.rs・ワーカーの `split_part`）が、Python の process_split_part（app.py）と同じ答え・同じ呼び出しの記録になるか。

実機の Navigator へはつながない。偽の DLL（desktop/fakenavi。`SymNaviA.dll` の名前で置く）へ、同じ置き場の接続情報を読ませて、
  - Python: 本物の app.process_split_part（DLL を読み込む入り口だけ偽の DLL へ差し替える。Python の NavigatorApi は Windows でしか動かないため）
  - Rust : `datarelay-core --navi-worker payload.json`（製品の窓の実行ファイルも同じ入り口を持つ）
で比べる。答えの辞書（秒数を除く）・保存した CSV・偽の DLL が記録した呼び出しの順序と引数が同じであること。
担当外の列・行の軸（カテゴリ・期間）・行の条件・「ほぼ全件が返った」ときの失敗・条件式が長すぎる失敗・工程の様子（NAVI_WORKER_STATUS）を、決めた場面で比べる。
Python の親が、どのパートを Rust のワーカーへ回すか（split_worker_command）の決まりも確かめる。
実行: python -m unittest tests.test_rust_splitpart -v
"""
import json,os,subprocess,sys,tempfile,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path[:0]=[str(ROOT),str(ROOT/'lib'),str(ROOT/'tests')]
import golden  # noqa: E402
from test_rust_parity import core_exe  # noqa: E402
from test_rust_navi import fake_dll,read_trace  # noqa: E402
from test_rust_periodrun import cond_rne  # noqa: E402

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
out=app.process_split_part(case['job'],case['cfg'],'ok','pw','',Path(case['out_csv']) if False else __import__('pathlib').Path(case['out_csv']),
                           case['drop'],case['label'],case.get('row'),case.get('row_axis'))
print(json.dumps(out,ensure_ascii=False,default=str))
"""

SECONDS=('elapsed','execute_elapsed','save_elapsed')


def sp(locate,index,column,location,**kw):
 return dict({'locate':locate,'index':index,'column':column,'location':location},**kw)


class SplitPartParityTest(unittest.TestCase):
 maxDiff=None

 def env(self,t,trace):
  return dict(os.environ,NAVI_TEST_CODEPAGE='cp932',NAVI_SECRET_FILE=str(t/'vault.json'),NAVI_LOCAL_ROOT=str(t/'local'),FAKENAVI_TRACE=str(trace),
              FAKE_DLL=str(fake_dll()),PYTHONIOENCODING='utf-8')

 def run_both(self,drop=(),row=None,row_axis=None,label='片1',rne='cats.RNE',period=None,cond_items=None):
  with tempfile.TemporaryDirectory() as tmp:
   t=Path(tmp).resolve();(t/'dll').mkdir();(t/'rne').mkdir();(t/'local').mkdir()
   (t/'dll'/'SymNaviA.dll').write_bytes(fake_dll().read_bytes())
   rp=t/'rne'/rne
   if cond_items:cond_rne(rp,cond_items)
   else:rp.write_text('x',encoding='utf-8')
   (t/'vault.json').write_text(json.dumps({'user':'ok','password':'pw','server':'','profiles':[],'origin':'form'},ensure_ascii=False),encoding='utf-8')
   job={'name':'試験','rne_path':str(rp),'rne':rne}
   if period:job['period']=period
   cfg={'navigator_api_dll':str(t/'dll'/'SymNaviA.dll'),'rne_folder':str(t/'rne'),'settings':{},'jobs':[]}
   out={}
   def collect(side,csv,status,res):
    norm=lambda v:json.loads(json.dumps(v,ensure_ascii=False).replace(str(t),'<T>').replace(str(t).replace('\\','\\\\'),'<T>').replace(side+'.csv','X.csv'))
    return dict(res=norm({k:v for k,v in res.items() if k not in SECONDS}),csv=csv.read_bytes() if csv.is_file() else None,
                trace=norm(read_trace(t/f'{side}.trace')),
                status=norm({k:v for k,v in json.loads(status.read_text(encoding='utf-8')).items() if k not in ('elapsed','at')}) if status.is_file() else None)
   def py_side():
    csv=t/'py.csv';status=t/'py.status.json'
    case={'job':job,'cfg':cfg,'out_csv':str(csv),'drop':list(drop),'label':label,'row':row,'row_axis':row_axis}
    e=self.env(t,t/'py.trace');e['NAVI_WORKER_STATUS']=str(status);e.update(golden.py_env(__name__))   # 段 9g: 写し取るときは Python の「いま」を決めた日時にする
    r=subprocess.run([sys.executable,'-c',PY_RUNNER,str(ROOT)],input=json.dumps(case,ensure_ascii=False),capture_output=True,text=True,encoding='utf-8',timeout=180,env=e)
    if r.returncode:raise AssertionError(r.stderr[-2500:])
    return collect('py',csv,status,json.loads(r.stdout.strip().splitlines()[-1]))
   # 段 9b: Python の側（答え・保存した CSV・偽の DLL の呼び出し・工程の様子）は、写し取った答えで比べる（Linux だけ。理由は tests/golden.py）
   out['py']=golden.answer(__name__,'split_part',{'job':job,'cfg':cfg,'drop':list(drop),'label':label,'row':row,'row_axis':row_axis,'cond_items':cond_items},t,py_side,salt=PY_RUNNER,restore=False)
   csv=t/'rs.csv';status=t/'rs.status.json'
   e=self.env(t,t/'rs.trace');e['NAVI_WORKER_STATUS']=str(status);e.update(golden.now_env(__name__))   # 段 9g: 写しと比べる道は Rust の「いま」も同じ日時に
   payload=t/'payload.json'
   payload.write_text(json.dumps({'job':job,'cfg':cfg,'split_part':{'out_csv':str(csv),'drop':list(drop),'label':label,'row':row,'row_axis':row_axis},'program':str(ROOT)},ensure_ascii=False),encoding='utf-8')
   rf=t/'result.json';e['NAVI_WORKER_RESULT']=str(rf)
   p=subprocess.run([str(core_exe()),'--navi-worker',str(payload)],capture_output=True,text=True,encoding='utf-8',timeout=180,env=e)
   res=json.loads(rf.read_text(encoding='utf-8'))
   self.assertEqual(p.returncode,0 if res.get('ok') else 2)
   out['rs']=golden.rt(collect('rs',csv,status,res))
   py,rs=out['py'],out['rs']
   self.assertEqual(rs['res'],py['res'],'答え')
   self.assertEqual(rs['csv'],py['csv'],'保存した CSV')
   self.assertEqual(rs['trace'],py['trace'],'呼び出しの順序と引数')
   self.assertEqual(rs['status'],py['status'],'工程の様子')
   return py['res']

 def test_plain_and_columns(self):
  r=self.run_both();self.assertTrue(r['ok'] and r['rows']==3 and r['cols']==2 and r['dropped']==0)
  r=self.run_both(drop=['単価']);self.assertTrue(r['ok']);self.assertEqual(r['dropped'],1)
  r=self.run_both(drop=['単価','売上']);self.assertEqual(r['dropped'],2)
  r=self.run_both(drop=['無い列']);self.assertFalse(r['ok'])

 def test_row_conditions(self):
  # 行の条件（条件欄の列）。見込み行数が小さければ「ほぼ全件が返った」失敗、十分に大きければ成功
  base={'column':'区分','lvalue':'1','rvalue':'5'}
  r=self.run_both(row=dict(base,rows=100));self.assertTrue(r['ok']);self.assertTrue(r['row_condition'])
  r=self.run_both(row=dict(base,rows=1));self.assertFalse(r['ok']);self.assertTrue(r['row_condition_ineffective'])
  r=self.run_both(row=dict(base,rows=1,total_rows=100));self.assertTrue(r['ok'],'全体の行数に対して絞れていれば通す')
  r=self.run_both(row=dict(base,rows=2,total_rows=3));self.assertFalse(r['ok'],'3 行は見込み 2 の 1.5 倍に届き、全体の 95% 以上')
  r=self.run_both(row=dict(base,rows=3,total_rows=3));self.assertTrue(r['ok'],'見込みの 1.5 倍に届かない')
  r=self.run_both(row={'column':'売上','lvalue':'1','rvalue':'5','rows':100});self.assertTrue(r['ok'] or r['error'])
  r=self.run_both(row={'column':'単価','lvalue':'1','rvalue':'5','rows':100});self.assertFalse(r['ok']);self.assertEqual(r['step'],'失敗','失敗の答えの step は、最後に知らせた工程（失敗）')
  r=self.run_both(row={'column':'無い','rows':5});self.assertFalse(r['ok'])
  r=self.run_both(drop=['単価'],row=dict(base,rows=100));self.assertTrue(r['ok'] and r['dropped']==1,'行も列も分けた 1 片')

 def test_row_axes(self):
  # 行の軸（管理ポイント）。総行数が分からなければ確かめられないので失敗にし、ほぼ全件が返れば失敗にする
  cat=lambda **kw:sp(2,0,'支店','表頭',values=['支店A'],others=['本店'],part=1,parts=2,**kw)
  r=self.run_both(row_axis=cat(total_rows=0));self.assertFalse(r['ok']);self.assertTrue(r['row_condition_ineffective']);self.assertNotIn('elapsed',r)
  r=self.run_both(row_axis=cat(total_rows=3));self.assertFalse(r['ok']);self.assertIn('ほぼ全件',r['error'])
  r=self.run_both(row_axis=cat(total_rows=3,expect_rows=2));self.assertFalse(r['ok'])
  r=self.run_both(row_axis=cat(total_rows=100,expect_rows=50));self.assertTrue(r['ok']);self.assertEqual(r['expected_rows'],50)
  r=self.run_both(row_axis=cat(total_rows=100));self.assertTrue(r['ok'])
  r=self.run_both(row_axis=sp(1,1,'明細番号','表側',values=['0001'],others=[],part=1,parts=2,total_rows=100));self.assertIn('ok',r)   # 8000 件を超える軸は読み込めず、失敗の形まで同じ
  r=self.run_both(row_axis=sp(3,0,'月度','条件',kind='period',total_rows=100,**{'from':'20250401','to':'20250430'}),drop=['単価']);self.assertTrue(r['ok'])
  r=self.run_both(row_axis=sp(3,0,'月度','条件',kind='period',total_rows=100,**{'from':'20250900','to':'20250300'}));self.assertFalse(r['ok'])
  r=self.run_both(row_axis=sp(2,0,'無い','表頭',values=['a'],others=[],part=1,parts=2,total_rows=100));self.assertFalse(r['ok']);self.assertEqual(r['row_axis_name'],'無い')
  r=self.run_both(row_axis=cat(total_rows=100),row=dict({'column':'区分','lvalue':'1','rvalue':'5','rows':100}));self.assertTrue(r['ok'])

 def test_boundaries_and_failure_kinds(self):
  # 「ほぼ全件」の境目: 全体 20 行の 95% はちょうど 19 行。偽の DLL は常に 3 行を返すので、全体を 3 行にして境目を作る（3 >= 3*0.95）、
  # 全体 3.1 行のように整数でない境目は作れないので、全体 3 のときは失敗・全体 4 のときは通る（3 >= 3.8 は偽）ことで ">=" と ">" を分ける
  cat=lambda total:sp(2,0,'支店','表頭',values=['支店A','支店B'],others=['本店'],part=1,parts=2,total_rows=total)
  self.assertFalse(self.run_both(row_axis=cat(3))['ok']);self.assertTrue(self.run_both(row_axis=cat(4))['ok'])
  base={'column':'区分','lvalue':'1','rvalue':'5'}
  # 行の条件: 見込み 2・全体 3 → 3 >= 2*1.5 かつ 3 >= 3*0.95 で失敗。全体 4 → 3 >= 3.8 は偽で通る
  self.assertFalse(self.run_both(row=dict(base,rows=2,total_rows=3))['ok']);self.assertTrue(self.run_both(row=dict(base,rows=2,total_rows=4))['ok'])
  # 行の軸の失敗は、軸の名前と値の数（担当 + 外した）を添える
  r=self.run_both(row_axis=sp(2,0,'無い','表頭',values=['a','b'],others=['c'],part=1,parts=2,total_rows=100))
  self.assertEqual((r['row_axis_name'],r['row_axis_values']),('無い',3))

 def pt(self,**kw):
  return dict({'enabled':True,'target':'point','control_point':'月度','unit':'month','from_offset':-1,'to_offset':0},**kw)

 def test_period(self):
  """期間指定が有効な対象（2.179.0〜）: 片が RNE を開いた直後に、いまの日で相対期間を当てる（管理ポイント・条件欄の日付）。
  列を外す・行の軸で絞る前に当てる順序、実行の直前の確かめ直しをしないこと、当てられないときの失敗の文まで Python と同じ。"""
  r=self.run_both(period=self.pt());self.assertTrue(r['ok'],r)
  self.assertTrue(self.run_both(period=self.pt(unit='day',from_offset=-7,to_offset=-1))['ok'])
  self.assertTrue(self.run_both(period=self.pt(control_point=''))['ok'],'名前を決めない（自動で選ぶ）')
  r=self.run_both(period=self.pt(control_point='無い管理ポイント'));self.assertFalse(r['ok']);self.assertIn('error',r)
  self.assertTrue(self.run_both(period={'enabled':False})['ok'],'無効なら当てない')
  self.assertEqual(self.run_both(period={'enabled':False}),self.run_both(),'無効は、期間指定なしと同じ')
  r=self.run_both(period=self.pt(),drop=['単価'],row_axis=sp(3,0,'月度','条件',kind='period',total_rows=100,**{'from':'20250401','to':'20250430'}))
  self.assertTrue(r['ok'] and r['dropped']==1,'期間を当てたうえで、列も外し、行の軸でも絞る')
  r=self.run_both(period=self.pt(),row={'column':'区分','lvalue':'1','rvalue':'5','rows':100});self.assertTrue(r['ok'])
  # 条件欄の日付（以降・以前・期間）。条件欄を読める RNE と、読めない RNE（Python と同じ答え）
  for rng in ('between','from','to'):
   cond=dict(self.pt(),target='cond',cond_item='受注日',range=rng,unit='month',from_offset=-3,to_offset=-1)
   self.assertTrue(self.run_both(period=cond,cond_items=('受注日',))['ok'],rng)
  cond=dict(self.pt(),target='cond',cond_item='受注日',range='between',unit='month',from_offset=-3,to_offset=-1)
  self.run_both(period=cond)
  self.run_both(period=dict(cond,cond_item='無い項目'),cond_items=('受注日',))

 def test_failures_before_the_query(self):
  # RNE が無い・DLL が無い場合も、失敗の形（step・filter_too_long など）まで同じ
  r=self.run_both(rne='baddi.RNE');self.assertIn('ok',r)
  r=self.run_both(row={'column':'区分','lvalue':'1'*3000,'rvalue':'5','rows':100});self.assertIn('ok',r)


class WorkerCommandTest(unittest.TestCase):
 """Python の親が、どのパートを Rust のワーカーへ回すか（app.split_worker_command）。"""

 def setUp(self):
  import app
  self.app=app
  self.exe=Path(tempfile.mkdtemp())/'DataRelay.exe';self.exe.write_bytes(b'x')
  self.old=dict(os.environ)

 def tearDown(self):
  os.environ.clear();os.environ.update(self.old)

 def cmd(self,payload,**env):
  for k in ('DATARELAY_EXE','DATARELAY_SPLIT_WORKER'):os.environ.pop(k,None)
  os.environ.update(env)
  return self.app.split_worker_command(payload,Path('p.json'))

 def test_choice(self):
  part={'split_part':{'out_csv':'a'},'job':{'name':'x'}}
  rust=[str(self.exe),'--navi-worker','p.json']
  self.assertEqual(self.cmd(part,DATARELAY_EXE=str(self.exe),DATARELAY_SPLIT_WORKER='rust'),rust)
  self.assertEqual(self.cmd(part,DATARELAY_EXE=str(self.exe)),rust,'既定は Rust（2.176.0〜。実機チェックで Python と同じと確かめた）')
  self.assertEqual(self.cmd(part,DATARELAY_EXE=str(self.exe),DATARELAY_SPLIT_WORKER='python')[0],sys.executable,'python と書けば Python（逃げ道）')
  self.assertEqual(self.cmd(part,DATARELAY_EXE=str(self.exe),DATARELAY_SPLIT_WORKER=' Python ')[0],sys.executable,'大小・前後の空白は問わない')
  self.assertEqual(self.cmd(part),self.cmd(part,DATARELAY_SPLIT_WORKER='python'),'窓の実行ファイルが無ければ、既定でも Python（python app.py で動かすとき）')
  self.assertEqual(self.cmd(part,DATARELAY_SPLIT_WORKER='rust')[0],sys.executable,'窓の実行ファイルが分からなければ Python')
  self.assertEqual(self.cmd(part,DATARELAY_EXE=str(self.exe)+'.無い',DATARELAY_SPLIT_WORKER='rust')[0],sys.executable,'実行ファイルが無ければ Python')
  period=dict(part,job={'name':'x','period':{'enabled':True,'target':'point'}})
  self.assertEqual(self.cmd(period,DATARELAY_EXE=str(self.exe),DATARELAY_SPLIT_WORKER='rust'),rust,'期間指定が有効な対象も Rust（2.179.0〜。片が自分で期間を当てる）')
  self.assertEqual(self.cmd(period,DATARELAY_EXE=str(self.exe),DATARELAY_SPLIT_WORKER='python')[0],sys.executable,'ただし python と書いた PC は Python')
  self.assertEqual(self.cmd(dict(part,job={'period':{'enabled':False}}),DATARELAY_EXE=str(self.exe),DATARELAY_SPLIT_WORKER='rust'),rust)
  other={'job':{'name':'x'}}
  self.assertEqual(self.cmd(other,DATARELAY_EXE=str(self.exe),DATARELAY_SPLIT_WORKER='rust')[0],sys.executable,'分割の 1 片以外（本体の実行など）は Python')


if __name__=='__main__':
 unittest.main()
