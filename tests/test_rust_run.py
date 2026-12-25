"""実行の受け付けと、指令1つを最後まで流す役（desktop/core の runner.rs。2.41.0・段 5e-2a）。

Python の process・command_dispatcher・join_running・absorb_waiting・finish_batch と同じ決まりで、本物の設定（見本の写し）と
偽のワーカー（対象のコメントに書いた秒数だけ待ち、決めた答えを書く）で、実行を入れてから締めるまでを流す。
確かめること: 正常終了の言い方と記録・あとから入れた手動の実行の合流（黒板ができる前に入れた物も）・自動実行の失敗の知らせと
取り直しの予約・接続情報が無いとき・中止（失敗として知らせない）・Power Query の対象があるときは引き受けない。
実行: python -m unittest tests.test_rust_run -v
"""
import json,os,shutil,sqlite3,subprocess,sys,unittest
from contextlib import closing
from pathlib import Path

sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import fakeworker  # noqa: E402
import test_rust_save  # noqa: E402
from test_rust_config import MAKE  # noqa: E402
from test_rust_parity import ROOT  # noqa: E402

# 偽のワーカー。対象のコメント（JSON）の sleep 秒だけ待ち、ok なら成功の答えを書く（RNE と手元で答えの形が違う）
FAKE=r'''
import json,os,sys,time
p=json.loads(open(sys.argv[1],encoding='utf-8').read());j=p['job']
f=json.loads(j.get('comment') or '{}')
def trace(kind):
 if f.get('trace'):
  os.makedirs(f['trace'],exist_ok=True);open(os.path.join(f['trace'],kind+'.'+j['id']+'.json'),'w',encoding='utf-8').write(json.dumps(time.time()))
trace('start')
time.sleep(float(f.get('sleep',0.2)))
trace('end')
def put(d):
 path=os.environ['NAVI_WORKER_RESULT'];open(path+'.tmp','w',encoding='utf-8').write(json.dumps(d,ensure_ascii=False));os.replace(path+'.tmp',path)
ok=f.get('ok',True)
if 'local' in p:
 put({'ok':ok,'job':j['name'],'result':j['name']+' OK' if ok else '','error':'' if ok else 'わざと失敗',
      'record':{'status':'ok' if ok else 'failed','detail':'1件' if ok else 'わざと失敗','rows':1 if ok else None,'cols':1 if ok else None,'output_file':'','metrics':{}}})
else:
 put({'ok':ok,'job':j['name'],'result':j['name']+' OK' if ok else '','error':'' if ok else 'わざと失敗','rows':1,'columns':1,'elapsed':0.2,'target':''})
sys.exit(0 if ok else 2)
'''

CONF='[Default]\nSymNaviServer = srv:2001\nSymNaviUSERID = 試験\nSymNaviPASSWD = 秘密\n'


def job(i,kind='rne',**fake):
 j={'id':i,'name':'名'+i,'enabled':True,'source':kind,'comment':json.dumps(fake),'output_file':i+'.csv','output_format':'csv'}
 if kind=='rne':j['rne']=i+'.RNE'
 return j


class RunTest(unittest.TestCase):
 gold_py=True   # 段 9l: 材料の設定の写し・Python の答えを、写し取った答えで比べる（tests/materials.py）
 setUpClass=classmethod(test_rust_save.SaveParityTest.setUpClass.__func__)
 tearDownClass=classmethod(test_rust_save.SaveParityTest.tearDownClass.__func__)
 env,paths,py,twin=(getattr(test_rust_save.SaveParityTest,k) for k in ('env','paths','py','twin'))

 def prepare(self,name,jobs,ops,login=True,settings=None,timeout=30,sql=None):
  d=self.t/name;d.mkdir(parents=True,exist_ok=True)
  worker=fakeworker.make(self.t/'fake',FAKE,self.exe)
  cfg={'jobs':jobs,'default_output_folder':str(d/'out'),
       'settings':dict({'api_parallel_lines':4,'api_worker_stagger_ms':0,'retry_max':1,'retry_delay_minutes':5},**(settings or {}))}
  if login:(d/'symnavim.conf').write_text(CONF,encoding='utf-8');cfg['symnavim_conf']=str(d/'symnavim.conf')
  self.py(MAKE,name,json.dumps({'cfg':cfg,'sql':sql or []},ensure_ascii=False))
  args={'base':str(ROOT),'worker':str(worker),'program_root':str(ROOT),'work':str(d/'work'),'ops':ops,'timeout':timeout}
  return dict(self.env(name),NAVI_SPAWN_DIR=str(d/'spawns')),json.dumps({'fn':'run_commands','args':args},ensure_ascii=False)+'\n'

 def finish(self,name,out):
  out=json.loads(out.strip().split('\n')[-1])
  if not out.get('ok'):raise AssertionError(out)
  with closing(sqlite3.connect(str(self.paths(name)[0]))) as c:
   out['result']['runs']={r[0]:(r[1],r[2]) for r in c.execute('SELECT job_id,status,trigger FROM job_runs')}
  return out['result']

 def run_ops(self,name,jobs,ops,login=True,settings=None,timeout=30,sql=None):
  return self.call(name,*self.prepare(name,jobs,ops,login,settings,timeout,sql),timeout)

 def call(self,name,env,line,timeout):
  r=subprocess.run([str(self.exe),'call'],input=line,env=env,cwd=str(ROOT),capture_output=True,text=True,encoding='utf-8',timeout=timeout+60)
  if r.returncode:raise AssertionError(r.stderr[-3000:])
  return self.finish(name,r.stdout)

 def history(self,name):
  """Rust が書いた記録（app.log）を、画面の読み解き（app.js の logparse）にそのまま通した「実行の記録」。古い順。"""
  node=shutil.which('node')
  if not node:self.skipTest('node がありません')
  js=(ROOT/'static'/'app.js').read_text(encoding='utf-8');block=js[js.index('/* ---- logparse begin ---- */'):js.index('/* ---- logparse end ---- */')]
  log=(Path(self.env(name)['NAVI_LOCAL_ROOT'])/'logs'/'app.log').read_text(encoding='utf-8')
  code=block+'''
let s='';process.stdin.on('data',d=>s+=d).on('end',()=>console.log(JSON.stringify(buildLogRuns(parseLogEntries(s)).reverse().filter(r=>r.kind==='run')
 .map(r=>({trigger:r.trigger,count:r.jobCount,state:logRunState(r),reason:r.reason||'',jobs:Object.fromEntries(r.jobs.map(j=>[j.name,[j.state,j.rows]]))})))))'''
  r=subprocess.run([node,'-e',code],input=log,capture_output=True,text=True,encoding='utf-8',timeout=60)
  self.assertEqual(r.returncode,0,r.stderr);return json.loads(r.stdout)

 def test_complete(self):
  """材料を作る RNE を先に、結合はそのあと。1回で締まり、正常終了の言い方は Python と同じ。"""
  o=self.run_ops('rok',[job('A'),job('B'),job('T','text')],[{'at':0,'op':'enqueue','ids':[],'trigger':'manual','lines':4}])
  st=o['status']
  self.assertEqual((st['step'],st['running'],st['step_percent']),('complete',False,100))
  self.assertTrue(st['last_result'].startswith('正常終了 | 全件3ファイル / '),st['last_result'])
  self.assertEqual(o['runs'],{'A':('ok','manual'),'B':('ok','manual'),'T':('ok','manual')})
  self.assertEqual((o['dispatched'],o['alerts']['count']),(1,0))
  got=self.history('rok');self.assertEqual(len(got),1,'画面の「実行の記録」に 1 回の実行として出る')
  self.assertEqual((got[0]['trigger'],got[0]['count'],got[0]['state']),('manual',3,['ok','成功']))
  self.assertEqual((got[0]['jobs']['名A'],got[0]['jobs']['名B']),(['ok',1],['ok',1]),'RNE の対象は、結果と行数が出る')

 def test_one_by_one_joins(self):
  """1件ずつ入れた手動の実行は、黒板ができる前に入れた物も含めて、走っている実行へ合流する（2.40.1 と同じ）。"""
  o=self.run_ops('rjoin',[job('A',sleep=1.5),job('B'),job('C'),job('D')],
                 [{'at':0,'op':'enqueue','ids':['A'],'trigger':'manual-single','lines':1},
                  {'at':0.01,'op':'enqueue','ids':['B'],'trigger':'manual-single','lines':1},
                  {'at':0.02,'op':'enqueue','ids':['C'],'trigger':'manual-single','lines':1},
                  {'at':0.6,'op':'enqueue','ids':['D'],'trigger':'manual-single','lines':1}])
  self.assertEqual(o['dispatched'],1,'実行は1回（ほかは合流）')
  self.assertTrue(o['enq'][3]['joined'],'走っている間に入れた物はその場で合流する')
  self.assertEqual(set(o['runs']),{'A','B','C','D'})
  self.assertEqual(o['status']['step'],'complete')

 def test_scheduled_failure_retries(self):
  """自動実行の失敗は知らせ、取り直しを予約する。言い方は finish_batch と同じ。"""
  o=self.run_ops('rfail',[job('A',ok=False),job('B')],[{'at':0,'op':'enqueue','ids':[],'trigger':'schedule:朝','lines':2}])
  st=o['status']
  self.assertEqual(st['step'],'error')
  self.assertEqual(st['last_result'],'異常終了: 1件失敗しました\n・名A: わざと失敗')
  self.assertEqual(st['job_errors'],[{'job':'名A','error':'わざと失敗'}])
  self.assertEqual([x['title'] for x in o['alerts']['alerts']],['1件の実行が失敗しました','5分後に取り直します'])
  self.assertEqual(o['alerts']['retries'][0]['jobs'],['名A'])
  self.assertEqual(o['runs'],{'A':('failed','schedule:朝'),'B':('ok','schedule:朝')})
  got=self.history('rfail')
  self.assertEqual([(g['trigger'],g['state'],g['reason'],g['jobs']['名A'][0],g['jobs']['名B'][0]) for g in got],[('schedule:朝',['ng','失敗 1'],'1件失敗しました','ng','ok')])

 def test_no_login(self):
  o=self.run_ops('rnologin',[job('A')],[{'at':0,'op':'enqueue','ids':[],'trigger':'manual','lines':1}],login=False)
  self.assertEqual(o['status']['step'],'error')
  self.assertIn('接続情報が登録されていません',o['status']['last_result'])
  self.assertEqual(o['alerts']['alerts'][0]['title'],'1件の実行が失敗しました')
  got=self.history('rnologin');self.assertEqual([g['state'] for g in got],[['ng','失敗']]);self.assertIn('接続情報が登録されていません',got[0]['reason'])

 def test_no_login_is_recorded_for_every_job(self):
  """始まる前に止まった自動実行も、流すはずだった対象すべてに失敗と理由を残す（残さないと、一覧には「未実行」や前の成功が出たままになる）。"""
  _,line=self.prepare('rok',[job('A'),job('B'),job('T','text')],[{'at':0,'op':'enqueue','ids':[],'trigger':'schedule:朝','lines':2}])
  self.twin('rok','rnologin2');(self.t/'rok'/'symnavim.conf').unlink()   # 設定は test_complete と同じ。接続情報だけを外す
  o=self.call('rnologin2',self.env('rnologin2'),line,30)
  self.assertEqual(o['runs'],{k:('failed','schedule:朝') for k in 'ABT'})
  with closing(sqlite3.connect(str(self.paths('rnologin2')[0]))) as c:
   self.assertEqual({r[0] for r in c.execute('SELECT detail FROM job_runs')},{o['status']['error_detail']},'一覧が出す理由')
  st=o['status'];self.assertEqual((st['failed_jobs'],[x['job'] for x in st['job_errors']]),(3,['名A','名B','名T']))
  a=o['alerts']['alerts'][0];self.assertEqual((a['title'],a['detail'].count('接続情報が登録されていません')),('3件の実行が失敗しました',1),a)
  self.assertEqual(o['alerts']['retries'][0]['jobs'],['名A','名B','名T'])

 def test_cancel(self):
  """中止は待機キューも空にし、走っている対象を止める。失敗として知らせない。"""
  o=self.run_ops('rcancel',[job('A',sleep=20),job('B')],
                 [{'at':0,'op':'enqueue','ids':['A'],'trigger':'schedule:朝','lines':1},
                  {'at':0.05,'op':'enqueue','ids':['B'],'trigger':'schedule:朝','lines':1},
                  {'at':0.8,'op':'cancel','wait_active':True}],timeout=20)   # 走り始めるまで待つ（遅い PC で決まった秒数だと、走り始める前に中止が届く）
  self.assertEqual(o['enq'][2],{'cancel':True,'cleared':1})
  self.assertEqual(o['status']['step'],'cancelled')
  self.assertEqual(o['status']['last_result'],'中断されました: 0/1件完了後に中断されました')
  self.assertEqual((o['alerts']['count'],o['alerts']['retries']),(0,[]))
  self.assertEqual(o['runs'],{'A':('cancelled','schedule:朝')})
  self.assertEqual([(g['state'],g['reason']) for g in self.history('rcancel')],[(['warn','中断'],'0/1件完了後に中断されました')])

 def stop_ops(self,name,ops):
  """test_cancel と同じ対象（A は長くかかる・B はすぐ終わる）で、選んだ対象だけを止める。"""
  env,line=self.prepare('rcancel',[job('A',sleep=20),job('B')],ops,timeout=20)
  self.twin('rcancel',name);return self.call(name,dict(env,**self.env(name)),line,20)

 def test_stop_one_job(self):
  """選んだ対象だけを止める。ほかは最後まで流れ、止めた物は失敗として知らせず、自動実行でも取り直さない。"""
  o=self.stop_ops('rstop1',[{'at':0,'op':'enqueue','ids':['A','B'],'trigger':'schedule:朝','lines':1},{'at':1.0,'op':'cancel','ids':['A'],'wait_active':True}])
  st=o['status'];self.assertEqual(o['enq'][1],{'stopping':1,'dropped':0})
  self.assertEqual((st['step'],st['queue_completed_ids'],st['queue_failed_ids'],st['queue_stopped_ids']),('complete',['B'],[],['A']))
  self.assertTrue(st['last_result'].endswith(' | 1件は利用者が止めました'),st['last_result'])
  self.assertEqual(o['runs'],{'A':('cancelled','schedule:朝'),'B':('ok','schedule:朝')},'空いたラインで、待っていた B が流れる')
  self.assertEqual((o['alerts']['count'],o['alerts']['retries']),(0,[]))

 def test_stop_every_job_one_by_one(self):
  """全部を止めたら、実行を止めたのと同じ締め方（失敗ではない）。待っている指令からも外れ、対象の無くなった指令は消える。"""
  o=self.stop_ops('rstop2',[{'at':0,'op':'enqueue','ids':['A'],'trigger':'schedule:朝','lines':1},{'at':0.05,'op':'enqueue','ids':['B'],'trigger':'schedule:昼','lines':1},
                            {'at':1.0,'op':'cancel','ids':['A','B'],'wait_active':True}])
  self.assertEqual(o['enq'][2],{'stopping':1,'dropped':1})
  self.assertEqual((o['status']['step'],o['status']['queue_failed_ids'],o['status']['queue_stopped_ids']),('cancelled',[],['A']))
  self.assertEqual((o['alerts']['count'],o['runs']),(0,{'A':('cancelled','schedule:朝')}))

 def test_unselected_power_query_does_not_matter(self):
  """流さない Power Query の対象は、材料の関係に入れない（Python は流す対象だけを見る）。"""
  o=self.run_ops('rmq',[job('A'),{'id':'Q','name':'クエリ','enabled':False,'source':'mquery','query_id':'q1','output_file':'q.csv'}],
                 [{'at':0,'op':'enqueue','ids':['A'],'trigger':'manual','lines':1}])
  self.assertEqual(o['status']['step'],'complete')
  self.assertEqual(o['runs'],{'A':('ok','manual')})

 def query_sql(self,code):
  return [["INSERT INTO m_queries(id,display_order,name,description,code,output_query,updated_at) VALUES('q1',0,'材料を読む','',?,'','t')",[code]]]

 def test_power_query_waits_for_its_material(self):
  """クエリが読むファイルを別の対象が作るなら、その対象のあとに流す。材料の場所は、本物のワーカー（M の式を読む）に聞く。"""
  d=self.t/'rmq2';out=d/'out'
  code='let\n    ソース = Csv.Document(File.Contents("'+str(out/'A.csv').replace('\\','\\\\')+'"),[Delimiter=","])\nin\n    ソース'
  tr=str(self.t/'trace_mq')
  q={'id':'Q','name':'名Q','enabled':True,'source':'mquery','query_id':'q1','output_file':'Q.csv','output_format':'csv','comment':json.dumps({'trace':tr})}
  a=job('A',sleep=1.0,trace=tr)
  # クエリの対象を先に並べても、材料を作る A が先に流れる
  o=self.run_ops('rmq2',[q,a],[{'at':0,'op':'enqueue','ids':[],'trigger':'manual','lines':4}],sql=self.query_sql(code))
  self.assertEqual(o['status']['step'],'complete',o['status'].get('last_result'))
  self.assertEqual(o['runs'],{'A':('ok','manual'),'Q':('ok','manual')})
  t=lambda k,i:json.loads(open(os.path.join(tr,f'{k}.{i}.json'),encoding='utf-8').read())
  self.assertGreaterEqual(t('start','Q'),t('end','A'),'材料を作る A ができてから、クエリを流す')

 def test_no_worker_is_started_while_nothing_can_join(self):
  """走っている実行に空きが無いあいだは、待っている Power Query の対象のために、材料を聞くワーカーを起こさない。
  毎回起こすと、待っているあいだじゅうワーカーを起こし続けてしまう（結果は同じなので、起こした数で見る）。"""
  d=self.t/'rnoworker'
  code='let\n    ソース = Csv.Document(File.Contents("'+str(d/'in.csv').replace('\\','\\\\')+'"),[Delimiter=","])\nin\n    ソース'
  q={'id':'Q','name':'名Q','enabled':True,'source':'mquery','query_id':'q1','output_file':'Q.csv','output_format':'csv'}
  o=self.run_ops('rnoworker',[job('A',sleep=2.5),q],
                 [{'at':0,'op':'enqueue','ids':['A'],'trigger':'manual-single','lines':1},
                  {'at':0.6,'op':'enqueue','ids':['Q'],'trigger':'manual-single','lines':1}],
                 settings={'api_parallel_lines':1},sql=self.query_sql(code))
  self.assertFalse(o['enq'][1]['joined'],'空きが無いので並ぶ')
  self.assertEqual(o['dispatched'],2,'A のあとに Q が、別の実行として流れる')
  self.assertEqual(o['runs'],{'A':('ok','manual-single'),'Q':('ok','manual-single')})
  self.assertEqual(len(os.listdir(d/'spawns')),1,'材料を聞いたのは、Q を流し始めたときの1回だけ')


if __name__=='__main__':unittest.main()
