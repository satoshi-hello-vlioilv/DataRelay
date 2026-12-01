"""実行役が Rust（窓）のとき、Python 側が「いま実行が走っているか」を run_state.json で知ること（2.43.0・段 5e-2c-1）。

実行役が Rust になると、Python の status・command_queue には何も入らない。見ないままだと「走っていない」と答え、
実行中に開き直し・ログの削除・記録の付け替えができてしまう。DATARELAY_RUNNER=rust のときだけ、窓が書く run_state.json
（running・pending・completed・total・at）を読む。更新が 30 秒以上止まっていれば、窓が落ちたとみて、走っていないことにする。
ほかに確かめること: Python が積んだ知らせを Rust へ渡す置き場（spool）に足すこと・実行を流す係と予定の巡回を Python が止めること・
実行役が Python のとき（既定）は何も変わらないこと。
実行: python -m unittest tests.test_external_runner -v
"""
import json,os,sys,time,unittest

sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import test_rust_save  # noqa: E402
from test_rust_config import MAKE  # noqa: E402

PROBE=r'''
import json,os,sys,time
sys.path[:0]=[sys.argv[1],sys.argv[1]+'/lib']
import app
spec=json.loads(sys.stdin.read());out={}
def put(d):
 if d is None:
  try:app.RUN_STATE_FILE.unlink()
  except OSError:pass
  return
 app.RUN_STATE_FILE.write_text(json.dumps(d),encoding='utf-8')
c=app.app.test_client()
for name,state in spec['states'].items():
 put(None if state is None else dict(state,at=time.time()-state.get('age',0)))
 out[name]={'run_active':app.run_active(),'pending':app.pending_queue_count(),'restart':app.restart_block_reason(),
            'residency':app.residency_reason(),'tray':app.tray_status_text(),
            'rotate':c.post('/api/log/rotate').status_code,'residency_api':c.get('/api/residency').get_json()['running'],
            'delete':c.post('/api/log/delete-lines',json={'lines':[]}).status_code}
put(None)
out['runner_rust']=app.RUNNER_RUST
print(json.dumps(out,ensure_ascii=False))
'''

SPOOL=r'''
import json,sys
sys.path[:0]=[sys.argv[1],sys.argv[1]+'/lib']
import app
try:app.ALERT_SPOOL.unlink()
except OSError:pass
app.add_alert('info','新しい版','中身',['受注'])
app.add_alert('warn','二つ目','あ'*500)
try:lines=app.ALERT_SPOOL.read_text(encoding='utf-8').splitlines()
except OSError:lines=[]
print(json.dumps({'lines':[json.loads(x) for x in lines],'memory':len(app.alerts)},ensure_ascii=False))
'''

SCHED=r'''
import json,sys,time
sys.path[:0]=[sys.argv[1],sys.argv[1]+'/lib']
import app
calls=[];seq=iter([False,True])
app.stop_event.wait=lambda t=None:next(seq)
app.time.sleep=lambda x:None
app.schedule_tick=lambda *a,**k:calls.append('tick')
app.rotate_log_if_needed=lambda *a,**k:calls.append('rotate')
app.scheduler()
print(json.dumps({'calls':calls,'runner_rust':app.RUNNER_RUST}))
'''

STATES={'none':None,
        'idle':{'running':False,'pending':0,'completed':0,'total':0},
        'running':{'running':True,'pending':1,'completed':1,'total':3},
        'waiting':{'running':False,'pending':2,'completed':0,'total':0},
        'stale':{'running':True,'pending':1,'completed':1,'total':3,'age':120}}


class ExternalRunnerTest(unittest.TestCase):
 setUpClass=classmethod(test_rust_save.SaveParityTest.setUpClass.__func__)
 tearDownClass=classmethod(test_rust_save.SaveParityTest.tearDownClass.__func__)
 env,paths,py=(getattr(test_rust_save.SaveParityTest,k) for k in ('env','paths','py'))

 def run_py(self,name,code,stdin,rust):
  old=os.environ.pop('DATARELAY_RUNNER',None)
  if rust:os.environ['DATARELAY_RUNNER']='rust'
  try:return self.py(code,name,stdin)
  finally:
   os.environ.pop('DATARELAY_RUNNER',None)
   if old is not None:os.environ['DATARELAY_RUNNER']=old

 def base(self,name):
  self.py(MAKE,name,json.dumps({'cfg':{'jobs':[]}}))

 def test_state_is_read_only_in_rust_mode(self):
  self.base('xr')
  on=self.run_py('xr',PROBE,json.dumps({'states':STATES}),True)
  self.assertTrue(on['runner_rust'])
  self.assertEqual((on['none']['run_active'],on['idle']['run_active']),(False,False))
  r=on['running']
  self.assertEqual((r['run_active'],r['pending'],r['restart'],r['residency'],r['tray']),
                   (True,1,'処理を実行中です','処理を実行中','実行中 1/3'))
  self.assertEqual((r['rotate'],r['delete'],r['residency_api']),(409,409,True),'実行中は、ログの付け替え・削除を断る')
  w=on['waiting']
  self.assertEqual((w['run_active'],w['pending'],w['restart'],w['residency']),(False,2,'実行キュー 2件が待機中です','実行キュー 2件が待機中'))
  s=on['stale']
  self.assertEqual((s['run_active'],s['pending'],s['restart']),(False,0,''),'更新が止まった状態は、窓が落ちたとみて無いことにする')
  self.assertEqual((s['rotate'],s['delete']),(200,200))

 def test_default_mode_ignores_the_file(self):
  """既定（実行役が Python）では、run_state.json があっても読まない（何も変わらない）。"""
  self.base('xd')
  off=self.run_py('xd',PROBE,json.dumps({'states':{'running':STATES['running']}}),False)
  self.assertFalse(off['runner_rust'])
  r=off['running']
  self.assertEqual((r['run_active'],r['pending'],r['restart'],r['rotate']),(False,0,'',200))

 def test_alerts_are_spooled_only_in_rust_mode(self):
  self.base('xs')
  on=self.run_py('xs',SPOOL,'',True)
  self.assertEqual([x['title'] for x in on['lines']],['新しい版','二つ目'])
  self.assertEqual((on['lines'][0]['kind'],on['lines'][0]['jobs'],len(on['lines'][1]['detail'])),('info',['受注'],400))
  self.assertEqual(on['memory'],2,'Python の側の一覧にも残る（これまでどおり）')
  off=self.run_py('xs',SPOOL,'',False)
  self.assertEqual(off['lines'],[],'既定では spool に書かない')

 def test_python_does_not_run_or_tick_in_rust_mode(self):
  """実行役が Rust のとき、Python の予定の巡回はログの付け替えだけ。実行を流す係は起こさない。"""
  self.base('xt')
  on=self.run_py('xt',SCHED,'',True)
  self.assertEqual(on['calls'],['rotate'])
  off=self.run_py('xt',SCHED,'',False)
  self.assertIn('tick',off['calls'])
  src=open(os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))),'app.py'),encoding='utf-8-sig').read()
  self.assertIn("if not RUNNER_RUST:threading.Thread(target=command_dispatcher",src,'実行を流す係は、Rust のときは起こさない')


if __name__=='__main__':unittest.main()
