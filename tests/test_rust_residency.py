"""常駐を続ける理由（GET /api/residency）と、裏で走っているもの（GET /api/background-tasks）が、Python（app.residency_reason・
lib/navi_web.py の background_tasks）と同じ答えか（desktop/core/src/residency.rs・2.149.0）。

tests/test_rust_defaults.py と同じ仕立て（小さなアプリの場所を作り、同じ問い合わせを Python と Rust に流して比べる）。実行役は両方とも Rust の想定
（DATARELAY_RUNNER=rust。Python は run_state.json を読む）。比べる場面: 何も無い・有効な予定がある・予定が全部無効・対象が無効・対象が 0 件。
走っている・待っている・分け方を試している、は実行役の状態が要るので、Rust の単体試験（residency.rs）で確かめる。
実行: python -m unittest tests.test_rust_residency -v
"""
import copy,os,sys,unittest

sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import test_rust_defaults as D  # noqa: E402
import test_rust_usersroot as U  # noqa: E402
from test_rust_config import full_cfg  # noqa: E402

get=U.get
BOTH=[get('/api/residency'),get('/api/background-tasks')]


def cfg_with(jobs):
 c=full_cfg('');c['jobs']=jobs;return c


class ResidencyParityTest(D.DefaultsParityTest):
 # 継いだ試験は、この群では流さない
 for _n in [n for n in dir(D.DefaultsParityTest) if n.startswith('test_')]:locals()[_n]=None
 del _n

 def test_idle_with_a_schedule(self):
  r=self.both('rs1',BOTH,cfg=full_cfg(''))
  self.assertEqual(r[0]['reason'],'自動実行の予定あり');self.assertEqual(r[0]['status_text'],'自動実行の予定あり')
  self.assertEqual((r[0]['running'],r[0]['queued']),(False,0))
  self.assertEqual((r[1]['count'],r[1]['tasks'],r[1]['settings_flush']),(0,[],0))

 def test_no_jobs_is_free_to_exit(self):
  r=self.both('rs2',BOTH,cfg=cfg_with([]))
  self.assertEqual((r[0]['reason'],r[0]['status_text']),('','待機中'))

 def test_schedules_that_never_fire(self):
  base=full_cfg('')['jobs'][0]
  off=copy.deepcopy(base);off['schedules']=[dict(s,enabled=False) for s in off['schedules']]
  none=copy.deepcopy(base);none['schedules']=[]
  disabled=copy.deepcopy(base);disabled['enabled']=False
  for i,(name,job,reason) in enumerate([('予定が全部無効',off,''),('予定が無い',none,''),('対象が無効',disabled,'')]):
   with self.subTest(name):
    r=self.both(f'rs3{i}',BOTH,cfg=cfg_with([job]))
    self.assertEqual(r[0]['reason'],reason,name)


if __name__=='__main__':
 unittest.main()
