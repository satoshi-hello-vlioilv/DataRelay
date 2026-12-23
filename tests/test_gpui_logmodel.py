"""GPUI 版のログの読み解き（desktop/ui/src/screens/logmodel.rs）の、凍結した期待値を見張る。

Web の `app.js` の logparse の塊を node で動かした答え（`tests/parity/gpui_logmodel.json`）が、いまの `app.js` と食い違っていないことを確かめる。
Rust 側は、同じ JSON と自分の答えを `cargo test`（desktop/ui）で突き合わせる。Web の読み解きを変えたら、次で期待値を作り直す:
  UPDATE_GOLDEN=1 python -m unittest tests.test_gpui_logmodel

実行: python -m unittest tests.test_gpui_logmodel -v
"""
import json,os,shutil,subprocess,unittest
from pathlib import Path

from tests.test_frontend import LOG,JS

ROOT=Path(__file__).resolve().parent.parent
GOLDEN=ROOT/'tests'/'parity'/'gpui_logmodel.json'

# 凍結する試験のログ。実際のログ（LOG）に加え、続きの行・読めない値・空・注意だけの実行・中断・値ごと（すべて）を足す
CASES=[
 ('actual-like',LOG),
 ('empty',''),
 ('no-timestamp-first','先頭が時刻でない行\n2026-10-11 06:00:00 [INFO] 起動\n'),
 ('crlf-and-odd-values','\r\n'.join([
  '2026-11-02 09:00:00,001 [INFO] 処理開始 trigger=manual-single jobs=1',
  '2026-11-02 09:00:01,000 [INFO] VARIANTS_START line=1 job=A method=combined item=BOX values=all',
  '2026-11-02 09:00:09,000 [INFO] JOB_RESULT job=A engine=text rows=12abc elapsed=3.5s target=x',
  '2026-11-02 09:00:10,000 [WARNING] 注意: 列が足りません',
  '2026-11-02 09:00:11,000 [INFO] 正常終了 | A',
  '2026-11-02 09:30:00,000 [INFO] 処理開始 trigger=schedule-retry jobs=2',
  '2026-11-02 09:30:05,000 [INFO] PIPELINE job=B engine=api',
  '2026-11-02 09:30:06,000 [ERROR] LOCAL_JOB_FAILED job=B elapsed=0.00s error=ファイルがありません',
  '2026-11-02 09:30:07,000 [INFO] 異常終了: ユーザーが中断しました',
  '2026-11-02 10:00:00 [INFO] 処理開始 trigger=other jobs=',
  '2026-11-02 10:00:01 [INFO] 異常終了: 理由なし\n続きの行',
  '2026-11-02 11:00:00 [INFO] 処理開始 trigger=manual jobs=1',
  '2026-11-02 11:00:03 [INFO] JOB_RESULT job=C rows=1234567 elapsed=2.25s',
  '2026-11-02 11:00:04 [INFO] 正常終了',
  ''])),
 ('cancelled-and-crashed-worker','\n'.join([
  '2026-12-23 09:00:00,001 [INFO] [pid 1] 処理開始 trigger=manual jobs=2 対象=[\'A\', \'B\']',
  '2026-12-23 09:00:01,000 [INFO] [pid 1] WORKER_START line=ライン 1 pid=2 job=A queue_index=1/2',
  '2026-12-23 09:00:02,000 [INFO] [pid 1] WORKER_END line=ライン 1 pid=2 job=A returncode=3221225477 ok=False elapsed=1.00s',
  '2026-12-23 09:00:03,000 [INFO] [pid 1] WORKER_END line=ライン 1 pid=3 job=B returncode=1 ok=False elapsed=1.00s',
  '2026-12-23 09:00:04,000 [ERROR] [pid 1] 異常終了: 2件失敗しました\n・A: 落ちた\n・B: 落ちた',
  '2026-12-23 09:10:00,001 [INFO] [pid 1] 処理開始 trigger=schedule-batch:1 jobs=1 対象=[\'A\']',
  '2026-12-23 09:10:01,000 [INFO] [pid 1] WORKER_START line=ライン 1 pid=4 job=A queue_index=1/1',
  '2026-12-23 09:10:02,000 [INFO] [pid 1] RUN_CANCELLED 中断されました: 0/1件完了後に中断されました',
  '2026-12-23 09:20:00,000 [INFO] [pid 1] 設定保存 job=A',
  ''])),
]
PARTS=[
 ({'summary':True,'env':True,'issues':True,'full':False},{'版':'2.1.3','同時実行ライン':6,'PC':''},1),
 ({'summary':False,'env':False,'issues':False,'full':True},None,3),
 ({'summary':True,'env':False,'issues':True,'full':False},None,3),
]


class GpuiLogModelGolden(unittest.TestCase):
 @classmethod
 def setUpClass(cls):
  cls.node=shutil.which('node')
  if not cls.node:raise unittest.SkipTest('node がありません')
  a=JS.index('/* ---- logparse begin ---- */');b=JS.index('/* ---- logparse end ---- */')
  k=JS.index('function logKind(');cls.block=JS[a:b]+JS[k:JS.index('\n',k)]   # logKind は塊の外（絞り込みの横）にある 1 行の関数

 def js_case(self,text):
  code=self.block+'''
const text=process.argv[1],partsList=JSON.parse(process.argv[2]);
const runs=buildLogRuns(parseLogEntries(text));
const fin=v=>Number.isFinite(v)?v:null;
const sum=runs.map(r=>({kind:r.kind,no:r.no,ts:r.ts,end:r.end,trigger:r.trigger||'',state:r.state,failed:r.failed,issues:r.issues,rows:r.rows,seconds:r.seconds,
 variants:r.variants||null,reason:r.reason||null,key:r.key,title:logRunTitle(r),tone:logRunState(r)[0],label:logRunState(r)[1],
 trigger_name:r.kind==='run'?logTriggerName(r.trigger):null,
 jobs:r.jobs.map(j=>({name:j.name,state:j.state,rows:fin(j.rows),elapsed:fin(j.elapsed),error:j.error})),
 entries:r.entries.map(e=>{let line=e.raw.join('\\n');return [e.ts,e.ms,e.level,e.pid,e.msg,logKind(line),logLevel(line),logIsIssue(e)]})}));
const reports=[];
runs.forEach((r,i)=>partsList.forEach(([parts,env,ctx])=>reports.push({run:i,parts,env,ctx,text:logReportText(r,parts,env,ctx)})));
console.log(JSON.stringify({runs:sum,reports}));'''
  r=subprocess.run([self.node,'-e',code,text,json.dumps(PARTS)],capture_output=True,text=True,encoding='utf-8',timeout=180)
  self.assertEqual(r.returncode,0,r.stderr)
  return json.loads(r.stdout)

 def test_golden_matches_the_web(self):
  got={'note':'Web の app.js（logparse）を node で動かした答え。作り直し: UPDATE_GOLDEN=1 python -m unittest tests.test_gpui_logmodel',
       'cases':[dict(name=n,text=t,**self.js_case(t)) for n,t in CASES]}
  if os.environ.get('UPDATE_GOLDEN'):
   GOLDEN.write_text(json.dumps(got,ensure_ascii=False,indent=1)+'\n',encoding='utf-8')
  want=json.loads(GOLDEN.read_text(encoding='utf-8'))
  self.assertEqual(got,want,'Web のログの読み解きが、凍結した期待値と違う。意図した変更なら UPDATE_GOLDEN=1 で作り直し、Rust 側（desktop/ui）も合わせる')


if __name__=='__main__':
 unittest.main()
