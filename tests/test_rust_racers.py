"""指定した取り方を同時に起こして終わった順に集める処理（desktop/core/src/racers.rs・段 N4-12）が、Python の _spawn_racers（app.py）と
同じ結果になるか。

本物のワーカーは使わない。同じ形の見本のワーカー（lib/api_worker.py という名前の小さな Python）を置いた作業場所を作り、
Python（app.BASE をその場所へ向ける）と Rust（--base でその場所を渡す）に同じ指図を流して比べる。
見本のワーカーは payload の `mock` に従って、待つ・結果を書く・結果を書かずに終わる（終了コード）・状態を書く。
比べるもの: 結果（ok・part・group・order・error・aborted）。finished_at は実測の秒なので比べない（あることだけ確かめる）。
確かめる場面: 終わった順（order）・結果を書かずに終わった失敗（終了コード）・同時に動かす数（limit）・先に決着がついたら残りを止める（stop_when）・
中止（cancel。まだ起こしていないものも「中断」）・同じ指図が 2 回目も同じこと。
時間制限の打ち切りは 60 秒の下限があるため、ここでは待たない（Rust の単体試験で、短い制限で確かめる）。
実行: python -m unittest tests.test_rust_racers -v
"""
import json,os,subprocess,sys,tempfile,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path[:0]=[str(ROOT),str(ROOT/'lib'),str(ROOT/'tests')]
import golden  # noqa: E402
from test_rust_parity import core_exe  # noqa: E402

MOCK=r'''
import json,os,sys,time
p=json.load(open(sys.argv[1],encoding='utf-8'));m=p.get('mock') or {}
if m.get('status'):json.dump({'stage':m['status']},open(os.environ['NAVI_WORKER_STATUS'],'w'))
time.sleep(m.get('sleep',0))
if 'result' in m:json.dump(dict(m['result'],part=os.environ['NAVI_WORKER_LINE']),open(os.environ['NAVI_WORKER_RESULT'],'w',encoding='utf-8'),ensure_ascii=False)
sys.exit(m.get('exit',0))
'''

PY=r'''
import json,sys,time
from pathlib import Path
sys.path[:0]=[sys.argv[1],sys.argv[1]+'/lib']
import app
app.BASE=Path(sys.argv[2])
c=json.loads(sys.stdin.read())
if c.get('cancel'):app.cancel_requested.set()
stop=(lambda done:any(d.get('ok') for d in done)) if c.get('stop')=='first_ok' else None
r=app._spawn_racers({},{},'u','p','',Path(c['work']),c['specs'],timeout=c.get('timeout',1800),stop_when=stop,payload_of=lambda spec,d:spec['payload'],limit=c.get('limit'))
print(json.dumps(r,ensure_ascii=False))
'''


def spec(i,**mock):
 return {'index':i,'label':f'ライン{i}','group':'g' if i%2 else 'h','out_csv':f'p{i}.csv','drop':[],'payload':{'mock':mock}}


def strip(rs):
 out=[]
 for r in rs:
  r=dict(r);assert isinstance(r.pop('finished_at'),(int,float)),r;out.append(r)
 return out


class RacersParityTest(unittest.TestCase):
 maxDiff=None

 def both(self,case):
  with tempfile.TemporaryDirectory() as td:
   t=Path(td).resolve();(t/'lib').mkdir();(t/'lib'/'api_worker.py').write_text(MOCK,encoding='utf-8')
   def py_side():
    work=t/'py';work.mkdir()
    c=dict(case,work=str(work))
    r=subprocess.run([sys.executable,'-c',PY,str(ROOT),str(t)],input=json.dumps(c,ensure_ascii=False),capture_output=True,text=True,encoding='utf-8',timeout=300,cwd=str(ROOT),
                     env=dict(os.environ,DATARELAY_NO_BOOT='1',PYTHONIOENCODING='utf-8'))
    if r.returncode:raise AssertionError(r.stderr[-2500:])
    # 作業フォルダーの下に、最初に起こしたパートの payload が書かれる
    return {'res':strip(json.loads(r.stdout.strip().split('\n')[-1])),'payload':(work/f'part{c["specs"][0]["index"]}'/'payload.json').is_file()}
   # 段 9c: Python の側は、写し取った答えで比べる（Linux だけ。理由は tests/golden.py）
   py=golden.answer(__name__,'racers',case,t,py_side,salt=PY+MOCK)
   work=t/'rs';work.mkdir()
   a=dict(case,work=str(work),python=sys.executable,base=str(t))
   r=subprocess.run([str(core_exe()),'call'],input=json.dumps({'fn':'racers','args':a},ensure_ascii=False)+'\n',capture_output=True,text=True,encoding='utf-8',timeout=300)
   if r.returncode:raise AssertionError(r.stderr[-2500:])
   o=json.loads(r.stdout.strip().split('\n')[-1]);self.assertTrue(o['ok'],o);self.assertNotIn('unsure',o['result'],o)
   self.assertTrue((work/f'part{case["specs"][0]["index"]}'/'payload.json').is_file(),'rs');self.assertTrue(py['payload'],'py')
   self.assertEqual(strip(o['result']['v']),py['res'])
   return py['res']

 def test_order_and_failure(self):
  # 遅い順に 3・1・2。2 は結果を書かずに終わる（終了コード 3）
  r=self.both({'specs':[spec(1,sleep=1.2,result={'ok':True,'rows':5}),spec(2,sleep=2.4,exit=3),spec(3,sleep=0.0,result={'ok':True,'rows':7},status='x')]})
  self.assertEqual([x['order'] for x in r],[2,3,1])
  self.assertEqual(r[1]['error'],'Worker終了コード 3')
  self.assertTrue(r[1]['part']=='ライン2' and 'rows' not in r[1])

 def test_limit(self):
  r=self.both({'limit':1,'specs':[spec(1,sleep=0.6,result={'ok':True}),spec(2,sleep=0.0,result={'ok':True}),spec(3,sleep=0.3,result={'ok':False,'error':'だめ'})]})
  self.assertEqual([x['order'] for x in r],[1,2,3])
  self.assertEqual(r[2]['error'],'だめ')

 def test_limit_zero_means_all(self):
  # limit=0 は「絞らない」（Python の `if not limit`）。遅い 1 より、すぐ終わる 2 のほうが先
  r=self.both({'limit':0,'specs':[spec(1,sleep=1.5,result={'ok':True}),spec(2,sleep=0.0,result={'ok':True})]})
  self.assertEqual([x['order'] for x in r],[2,1])

 def test_stop_when(self):
  # 1 が先に ok で終わる → 長く待つ 2 は中断、まだ起こしていない 3 も中断（limit=2 で、3 は待ち）
  r=self.both({'stop':'first_ok','limit':2,'specs':[spec(1,sleep=0.0,result={'ok':True}),spec(2,sleep=30,result={'ok':True}),spec(3,sleep=0.0,result={'ok':True})]})
  self.assertEqual([x.get('aborted') for x in r],[None,True,True])
  self.assertEqual(r[1]['error'],'先に決着がついたため中断しました')

 def test_cancel(self):
  r=self.both({'cancel':True,'limit':1,'specs':[spec(1,sleep=30,result={'ok':True}),spec(2,sleep=0.0,result={'ok':True})]})
  self.assertTrue(all(x.get('aborted') and x['error']=='ユーザーにより中断されました' for x in r))

 def test_invalid_result_is_failure_shape(self):
  # 結果が壊れていれば、終了コードの失敗として扱う
  s=spec(1,sleep=0.0);s['payload']['mock']['result']={'ok':True}
  r=self.both({'specs':[s,spec(2,sleep=0.0,exit=0)]})
  self.assertEqual(r[1]['error'],'Worker終了コード 0')


if __name__=='__main__':unittest.main()
