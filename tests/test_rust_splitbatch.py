"""影実行の状態と口（desktop/core/src/splitbatch.rs）が、Python（app.py の split_trial_state・split_batch_state、lib/navi_web.py の
GET /api/split-trial-batch/status・POST /api/split-trial-batch/stop・GET /api/column-split-trial/status）と同じ答えか。

中身の影実行（_split_trial_run）の突き合わせは test_rust_splittrialrun が受け持つ。ここでは、
  1. 何も始めていないときの 3 つの状態と、動いていないときの止める口が Python と同じ答えか
  2. 窓が Rust の実行役でない（この試験の answer がそう）ときは、始める口を Python へ回し、そのあとの状態の読みも Python へ回すこと
     （Python のメモリにある状態を、Rust の空の状態で上書いて見せない）
実行: python -m unittest tests.test_rust_splitbatch -v
"""
import json,os,subprocess,sys,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path[:0]=[str(ROOT),str(ROOT/'lib'),str(ROOT/'tests')]
import test_rust_inspectroutes as I  # noqa: E402
import test_rust_rnemaster as M  # noqa: E402
from test_rust_writes import post  # noqa: E402

get=M.get
ASK_SLEEP=M.D.DIAG_ASK.replace("for q in json.loads(sys.stdin.read()):\n r=t.open(","for q in json.loads(sys.stdin.read()):\n if 'sleep' in q:\n  time.sleep(q['sleep']);out.append({'status':0,'body':'{}'});continue\n r=t.open(")
TIMES=('started','elapsed','expected')


def strip(v):
 """流すたびに違う時刻・所要秒を外す。"""
 if isinstance(v,dict):return {k:strip(x) for k,x in v.items() if k not in TIMES}
 if isinstance(v,list):return [strip(x) for x in v]
 return v


class SplitBatchParityTest(I.RouteParityTest):
 for _n in [n for n in dir(I.RouteParityTest) if n.startswith('test_')]:locals()[_n]=None
 del _n

 def py_run(self,name,reqs):
  r=subprocess.run([M.D.test_rust_save.ref_python(),'-c',ASK_SLEEP,str(ROOT),M.D.NOW],input=json.dumps(reqs,ensure_ascii=False),env=self.env(name),cwd=str(ROOT),
                   capture_output=True,text=True,encoding='utf-8',timeout=300)
  if r.returncode:raise AssertionError(r.stderr[-3000:])
  return json.loads(r.stdout.strip().split('\n')[-1])

 def rust_run(self,name,reqs):
  lines=''.join((json.dumps({'sleep':q['sleep']}) if 'sleep' in q else json.dumps({'method':q['method'],'path':q['path'],'query':'','body':q.get('body',''),
                 'headers':{'Content-Type':q.get('type','application/json')}},ensure_ascii=False))+'\n' for q in reqs)
  r=subprocess.run([str(self.exe),'answer','--base',str(ROOT)],input=lines,env=dict(self.env(name),DATARELAY_FIXED_NOW=M.D.NOW),cwd=str(ROOT),
                   capture_output=True,text=True,encoding='utf-8',timeout=300)
  self.rust_stderr=r.stderr
  if r.returncode:raise AssertionError(r.stderr[-3000:])
  return [json.loads(x) for x in r.stdout.split('\n') if x.strip()]

 def compare(self,name,reqs,expect_pass=()):
  self.base(name,with_dll=False);self.twin(name,name+'py',name+'rs')
  py=self.py_run(name+'py',reqs);rs=self.rust_run(name+'rs',reqs)
  for i,(q,p,x) in enumerate(zip(reqs,py,rs)):
   if 'sleep' in q:continue
   what=f'{i}: {q["method"]} {q["path"]} {q.get("body","")[:80]}'
   if i in expect_pass:self.assertEqual(x['status'],0,what);continue
   self.assertNotEqual(x['status'],0,f'Rust が答えなかった: {what}')
   same=lambda body,n:strip(json.loads(body.replace(json.dumps(str(self.t/n))[1:-1],'ENV')))
   self.assertEqual((x['status'],same(x['body'],name+'rs')),(p['status'],same(p['body'],name+'py')),what)
  return [json.loads(p['body']) if 'sleep' not in q else {} for q,p in zip(reqs,py)]

 def test_idle_states_match_python(self):
  G=get
  reqs=[G('/api/split-trial-batch/status'),G('/api/column-split-trial/status'),post('/api/split-trial-batch/stop',{})]
  b=self.compare('s1',reqs)
  self.assertEqual((b[0]['ok'],b[0]['running'],b[0]['items']),(True,False,[]))
  self.assertEqual((b[1]['ok'],b[1]['running'],b[1]['phase']),(True,False,''))
  self.assertEqual(b[2],{'ok':False,'error':'速さの測定は動いていません'})

 def test_start_goes_to_python_when_not_the_runner(self):
  reqs=[post('/api/split-trial-batch',{'job_id':'j_csv','kind':'methods','shapes':['column']}),get('/api/split-trial-batch/status'),
        get('/api/column-split-trial/status'),post('/api/split-trial-batch/stop',{})]
  self.base('s2',with_dll=False)
  rs=self.rust_run('s2',reqs)
  self.assertEqual([x['status'] for x in rs],[0,0,0,0],'始めたのが Python なら、状態も止めるのも Python が答える')


if __name__=='__main__':
 unittest.main()
