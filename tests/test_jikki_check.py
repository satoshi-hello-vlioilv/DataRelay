"""実機チェック（desktop/core/src/jikki.rs。`DataRelay.exe --jikki-check`）が、失敗を見落とさず「問題あり」と出すか。

背景: 以前の実機チェックは、ジョブが失敗しても「問題無し」と出し、64bit 版 SymNaviA.dll を読めない失敗（Rust のワーカーの DLL の探し方）を見落とした。
今の実機チェックは Python を使わず、同梱の確認用の対象（テキスト → CSV・Parquet・SQLite3）と DLL の読み込みを Rust のワーカーで流し、
出力と記録（app.log）の失敗の行を見て、合格か問題ありかを出す。この試験は、窓なしの口（`datarelay-core jikki-check`）で、次を確かめる。
  - 失敗する状況（読めない DLL・失敗を返すワーカー・結果を書かずに終わるワーカー・出力を作らないワーカー・行が欠けた出力・記録に失敗の行）で、
    「問題あり」と言い、どの確認が・なぜ・次に何をするかを出し、終了コードを 1 にする（評価関数）
  - 何も壊れていなければ「合格」と言い、終了コード 0
  - 本番の出力・設定を書き換えない
失敗する状況は、偽の DLL（desktop/fakenavi）・読めない DLL・ワーカーの代役（`--exe`。窓なしの口にだけある）で作る。
実機の Navigator・Windows の DLL の探し方は確かめていない（Windows でしか動かない）。
実行: python -m unittest tests.test_jikki_check -v
"""
import json,os,re,stat,subprocess,sys,tempfile,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path[:0]=[str(ROOT),str(ROOT/'lib'),str(ROOT/'tests')]
from test_rust_parity import core_exe  # noqa: E402
from test_rust_navi import fake_dll  # noqa: E402

# ワーカーの代役。診断（diag）は本物へ回し、テキストの対象（local）だけ MODE で振る舞いを変える
FAKE_WORKER=r'''#!{py}
import json,os,subprocess,sys
from pathlib import Path
core=os.environ['REAL_CORE']
payload=json.loads(Path(sys.argv[2]).read_text(encoding='utf-8'))
mode=os.environ.get('MODE','')
if payload.get('diag') or not mode:
 sys.exit(subprocess.run([core]+sys.argv[1:]).returncode)
result=Path(os.environ['NAVI_WORKER_RESULT'])
if mode=='fail':
 result.write_text(json.dumps({'ok':False,'error':'偽の失敗: 出力先を作れません'},ensure_ascii=False),encoding='utf-8');sys.exit(2)
if mode=='crash':  # 結果を書かずに終わる（0 で）
 sys.exit(0)
if mode=='noout':  # 成功と言うが、出力を作らない
 result.write_text(json.dumps({'ok':True},ensure_ascii=False),encoding='utf-8');sys.exit(0)
code=subprocess.run([core]+sys.argv[1:]).returncode
out=Path(payload['job']['output_folder'])
if mode=='short':  # 本物で作ったあと、CSV を見出しだけにする（行が欠けた出力）
 for f in out.glob('*.csv'):
  f.write_bytes(f.read_bytes().split(b'\n')[0]+b'\n')
if mode=='logerr':  # 本物で作ったあと、記録へ失敗の行を足す
 log=Path(os.environ['NAVI_LOCAL_ROOT'])/'logs'/'app.log';log.parent.mkdir(parents=True,exist_ok=True)
 import datetime
 with log.open('a',encoding='utf-8') as fh:
  fh.write(datetime.datetime.now().strftime('%Y-%m-%d %H:%M:%S,000')+' ['+os.environ.get('LEVEL','ERROR')+'] [pid 1] '+os.environ.get('LOGLINE','PARALLEL_JOB_ERROR line=1 job=x error=boom')+'\n')
sys.exit(code)
'''


class JikkiCheckTest(unittest.TestCase):
 maxDiff=None

 def setUp(self):
  self.tmp=tempfile.TemporaryDirectory();self.t=Path(self.tmp.name).resolve()
  t=self.t
  (t/'dll').mkdir();(t/'prod_out').mkdir()
  self.dll=t/'dll'/'SymNaviA.dll';self.dll.write_bytes(fake_dll().read_bytes())
  (t/'vault.json').write_text(json.dumps({'user':'ok','password':'pw','server':'','profiles':[],'origin':'form'},ensure_ascii=False),encoding='utf-8')
  self.env=dict(os.environ,DATARELAY_NO_BOOT='1',PYTHONIOENCODING='utf-8',NAVI_LOCAL_ROOT=str(t/'local'),NAVI_DATA_ROOT=str(t/'data'),
                NAVI_CONFIG_DIR=str(t/'data'/'Config'),NAVI_SECRET_FILE=str(t/'vault.json'),NAVI_TEST_CODEPAGE='cp932',
                DATARELAY_PUBLISH_GRACE='0',REAL_CORE=str(core_exe()))
  for k in ('MODE','LOGLINE','LEVEL'):self.env.pop(k,None)
  self.seed({'navigator_api_dll':str(self.dll),'default_output_folder':str(t/'prod_out')})

 def tearDown(self):self.tmp.cleanup()

 def seed(self,cfg):
  """設定へ DLL の置き場などを書く（画面の保存と同じ受け口）。"""
  def ask(*reqs):
   r=subprocess.run([str(core_exe()),'answer','--base',str(ROOT)],input=''.join(json.dumps(q,ensure_ascii=False)+'\n' for q in reqs),env=self.env,
                    capture_output=True,text=True,encoding='utf-8',timeout=300)
   if r.returncode:raise AssertionError(r.stderr[-3000:])
   return [json.loads(x) for x in r.stdout.splitlines()]
  now=json.loads(ask({'method':'GET','path':'/api/config'})[0]['body'])
  a,=ask({'method':'PUT','path':'/api/config','body':json.dumps(dict(now,**cfg),ensure_ascii=False)});self.assertEqual(a['status'],200,a)

 def fake_worker(self):
  p=self.t/'fakeworker.py';p.write_text(FAKE_WORKER.replace('{py}',sys.executable),encoding='utf-8');p.chmod(p.stat().st_mode|stat.S_IEXEC)
  return p

 def check(self,worker=None,**env):
  cmd=[str(core_exe()),'jikki-check','--base',str(ROOT),'--root',str(self.t/'res')]
  if worker:cmd+=['--exe',str(worker)]
  return subprocess.run(cmd,env=dict(self.env,**env),cwd=str(ROOT),capture_output=True,text=True,encoding='utf-8',timeout=900)

 def prod_files(self):return sorted(p.name for p in (self.t/'prod_out').rglob('*') if p.is_file())

 # ---- 合格 ----------------------------------------------------------------------------------

 def test_all_pass(self):
  """何も壊れていなければ「合格」。確認 5 件（CSV・Parquet・SQLite3・DLL・記録）が全部合格で、終了コード 0。本番の出し先には何も書かない。"""
  r=self.check()
  self.assertEqual(r.returncode,0,r.stdout+r.stderr)
  self.assertIn('■ 合格です',r.stdout)
  self.assertIn('合格 5 件 ／ 問題あり 0 件 ／ 注意 0 件',r.stdout)
  for name in ('テキスト変換 → CSV','テキスト変換 → Parquet','テキスト変換 → SQLite3','Navigator の DLL を読む','記録に失敗の行が無い'):
   self.assertIn('・'+name,r.stdout)
  self.assertEqual(self.prod_files(),[],'本番の出し先に書いていない')
  html=next((self.t/'res').glob('*/report.html')).read_text(encoding='utf-8')
  self.assertIn('banner ok',html)
  self.assertTrue((self.t/'res'/'last.txt').is_file() and (self.t/'res'/'last.html').is_file())

 # ---- 問題あり（評価関数）-----------------------------------------------------------------------

 def test_unreadable_dll_is_a_problem(self):
  """DLL を読めない（64bit 版を読めなかった失敗と同じ種類）なら、「問題あり」。どの確認が・なぜ・次に何をするかを出す。"""
  self.dll.write_bytes(b'this is not a dll')
  r=self.check()
  self.assertEqual(r.returncode,1,r.stdout+r.stderr)
  self.assertIn('■ 問題あり',r.stdout)
  self.assertNotIn('合格です',r.stdout)
  block=r.stdout[r.stdout.index('【問題あり】'):]
  self.assertIn('・Navigator の DLL を読む',block)
  self.assertIn('なぜ:',block)
  self.assertIn('次に:',block)
  self.assertIn('app.log',r.stdout)  # 送るファイルの場所が出ている
  self.assertIn('banner bad',next((self.t/'res').glob('*/report.html')).read_text(encoding='utf-8'))
  # DLL が壊れていても、DLL を使わない確認（テキスト変換）は合格のまま。原因の切り分けが画面で分かる
  self.assertIn('合格 4 件 ／ 問題あり 1 件',r.stdout)

 def test_missing_dll_is_a_problem(self):
  self.seed({'navigator_api_dll':str(self.t/'dll'/'nothing'/'SymNaviA.dll')})
  self.dll.unlink()
  r=self.check()
  self.assertEqual(r.returncode,1,r.stdout+r.stderr)
  self.assertIn('・Navigator の DLL を読む',r.stdout[r.stdout.index('【問題あり】'):])

 @unittest.skipIf(os.name=='nt','ワーカーの代役は POSIX の実行ファイル（Windows では動かさない）')
 def test_job_that_fails_is_a_problem(self):
  """ジョブが失敗を返したら「問題あり」。失敗の文をそのまま「なぜ」に出す（以前は「問題無し」と出していた）。"""
  r=self.check(self.fake_worker(),MODE='fail')
  self.assertEqual(r.returncode,1,r.stdout+r.stderr)
  self.assertIn('問題あり 3 件',r.stdout)  # CSV・Parquet・SQLite3 の 3 件。DLL と記録は合格
  self.assertIn('偽の失敗: 出力先を作れません',r.stdout)
  self.assertIn('次に:',r.stdout)

 @unittest.skipIf(os.name=='nt','ワーカーの代役は POSIX の実行ファイル（Windows では動かさない）')
 def test_worker_that_ends_without_a_result_is_a_problem(self):
  """結果を書かずに（終了コード 0 で）終わったワーカーは、成功と見なさない。"""
  r=self.check(self.fake_worker(),MODE='crash')
  self.assertEqual(r.returncode,1,r.stdout+r.stderr)
  self.assertIn('問題あり 3 件',r.stdout)

 @unittest.skipIf(os.name=='nt','ワーカーの代役は POSIX の実行ファイル（Windows では動かさない）')
 def test_success_without_output_is_a_problem(self):
  """ワーカーが「成功」と言っても、出力のファイルが無ければ問題あり。"""
  r=self.check(self.fake_worker(),MODE='noout')
  self.assertEqual(r.returncode,1,r.stdout+r.stderr)
  self.assertIn('出力のファイルがありません',r.stdout)

 @unittest.skipIf(os.name=='nt','ワーカーの代役は POSIX の実行ファイル（Windows では動かさない）')
 def test_output_with_missing_rows_is_a_problem(self):
  """出力の行が欠けていたら問題あり（何行あるはずが何行だったかを出す）。"""
  r=self.check(self.fake_worker(),MODE='short')
  self.assertEqual(r.returncode,1,r.stdout+r.stderr)
  self.assertRegex(r.stdout,r'3 行あるはずが 0 行')

 @unittest.skipIf(os.name=='nt','ワーカーの代役は POSIX の実行ファイル（Windows では動かさない）')
 def test_failure_line_in_the_log_during_the_check_is_a_problem(self):
  """確認の間に、記録（app.log）へ PARALLEL_JOB_ERROR・SETTINGS_SCHEMA_FAILED・database is locked の行が出たら、確認が通っていても問題あり。"""
  # 行の水準は WARNING にして、言葉そのものを見ていること（[ERROR] の印に頼っていないこと）を確かめる。[ERROR] だけの行も失敗
  for line,level in (('PARALLEL_JOB_ERROR line=1 job=x error=boom','WARNING'),('SETTINGS_SCHEMA_FAILED boom','WARNING'),
                     ('sqlite3.OperationalError: database is locked','WARNING'),('なにかの失敗','ERROR')):
   with self.subTest(line=line):
    (self.t/'local'/'logs'/'app.log').unlink(missing_ok=True)  # 前の行の分を残さない
    r=self.check(self.fake_worker(),MODE='logerr',LOGLINE=line,LEVEL=level)
    self.assertEqual(r.returncode,1,r.stdout+r.stderr)
    block=r.stdout[r.stdout.index('【問題あり】'):]
    self.assertIn('・記録に失敗の行が無い',block)
    self.assertIn(line,block)  # 失敗の行そのものを出す（探させない）

 def test_recent_failure_line_is_a_notice_not_a_pass(self):
  """この確認より前（直近 24 時間）の失敗の行は、「合格」で隠さず「注意」に出す（確認そのものは通っているので、問題ありにはしない）。"""
  import datetime
  log=self.t/'local'/'logs'/'app.log';log.parent.mkdir(parents=True,exist_ok=True)
  when=(datetime.datetime.now()-datetime.timedelta(hours=3)).strftime('%Y-%m-%d %H:%M:%S,000')
  old=(datetime.datetime.now()-datetime.timedelta(days=5)).strftime('%Y-%m-%d %H:%M:%S,000')
  log.write_text(f'{old} [ERROR] [pid 1] PARALLEL_JOB_ERROR line=1 job=古い error=x\n{when} [ERROR] [pid 1] PARALLEL_JOB_ERROR line=1 job=最近 error=y\n',encoding='utf-8')
  r=self.check()
  self.assertEqual(r.returncode,0,r.stdout+r.stderr)
  self.assertNotIn('■ 合格です',r.stdout)
  self.assertIn('■ 合格（注意が 1 件あります）',r.stdout)
  block=r.stdout[r.stdout.index('【注意】'):]
  self.assertIn('job=最近',block)
  self.assertNotIn('job=古い',block,'24 時間より前の行は数えない')

 def test_cmd_is_well_formed(self):
  """desktop/tools/jikki_check.cmd の形（Windows でしか動かないので、静的に確かめる）: CRLF・UTF-8・goto 先のラベルがある・終わりを待つ・終了コードで知らせる。"""
  raw=(ROOT/'desktop'/'tools'/'jikki_check.cmd').read_bytes()
  self.assertNotIn(b'\n',raw.replace(b'\r\n',b''),'改行は CRLF')
  text=raw.decode('utf-8')
  labels=set(re.findall(r'^:(\w+)',text,re.M))
  for g in re.findall(r'goto (\w+)',text):self.assertIn(g,labels,f'goto {g} の行き先がない')
  self.assertIn('start "" /wait "%EXE%" --jikki-check',text)
  self.assertIn('last.txt',text)
  self.assertNotIn('Python',text,'Python を使わない実機チェックの説明にする')


if __name__=='__main__':
 unittest.main()
