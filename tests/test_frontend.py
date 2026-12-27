"""画面（static/app.js・templates/index.html）と窓（desktop/server/src/window.rs）のつながりを、静的に確かめる。

画面の組み替え（2.1.3: 集計表・共通設定・ログ）で、JS が探す要素が HTML から消えると、
その欄だけが黙って動かなくなる。D&D が窓に横取りされて集計表が組めなかった不具合（2.1.3）も、ここで再発を止める。
本物の WebView の中での動き（札を押して表ができる）は、tests/window_check.js（tests/test_server.py の WindowTest が流す）が確かめる。

実行: python -m unittest tests.test_frontend -v
"""
import json,re,shutil,subprocess,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
JS=(ROOT/'static'/'app.js').read_text(encoding='utf-8')
HTML=(ROOT/'templates'/'index.html').read_text(encoding='utf-8')+(ROOT/'desktop'/'server'/'ui'/'splash.html').read_text(encoding='utf-8')   # 起動画面は、サーバーが差し込む
WINDOW=(ROOT/'desktop'/'server'/'src'/'window.rs').read_text(encoding='utf-8')


class IdWiringTest(unittest.TestCase):
 def test_every_id_the_script_looks_for_exists(self):
  refs=set(re.findall(r"\$\('#([A-Za-z0-9_-]+)'\)",JS))|set(re.findall(r"getElementById\('([A-Za-z0-9_-]+)'\)",JS))
  have=set(re.findall(r'id="([A-Za-z0-9_-]+)"',HTML))|set(re.findall(r'id="([A-Za-z0-9_-]+)"',JS))|set(re.findall(r"\.id='([A-Za-z0-9_-]+)'",JS))
  self.assertGreater(len(refs),300)
  self.assertEqual(sorted(refs-have),[],'JS が探す id は、HTML（か JS が作る部品）にある')

 def test_ids_are_unique(self):
  ids=re.findall(r'id="([A-Za-z0-9_-]+)"',HTML)
  self.assertEqual(sorted({x for x in ids if ids.count(x)>1}),[],'HTML の id は重ならない')


class SectionVisibilityTest(unittest.TestCase):
 """タブのページは section{display:none}／section.on で切り替える。画面が作る <section> は、この規則に巻き込まれないよう
 自分で display を持つか、.on で切り替える作りにする（2.2.4: 事前診断の中身 section.diag-group が隠れ、件数だけが出ていた）。"""
 def test_sections_made_by_the_script_set_their_own_display(self):
  CSS=(ROOT/'static'/'app.css').read_text(encoding='utf-8')
  self.assertIn('section{display:none}',CSS)
  for cls in sorted(set(re.findall(r'<section class="([a-z0-9-]+)',JS))):
   own=re.search(r'\.'+re.escape(cls)+r'(?:\.on)?\{[^}]*display:',CSS)
   self.assertIsNotNone(own,f'section.{cls} は自分で display を持つ（無いと section{{display:none}} で隠れる）')


class DragDropTest(unittest.TestCase):
 """Windows の窓（Tauri）は、WebView2 の D&D を横取りする。外さないと画面の HTML5 の D&D（集計表・並べ替え・ファイル落とし）が届かない"""
 def test_window_hands_drag_and_drop_to_the_page(self):
  w=WINDOW[WINDOW.index('fn open_window('):]
  w=w[:w.index('.build()')]
  self.assertIn('WebviewWindowBuilder::new(app, "main"',w)
  self.assertIn('.disable_drag_drop_handler()',w,'窓の作りで D&D の横取りを外す')

 def test_stray_file_drop_does_not_navigate(self):
  self.assertRegex(JS,r"window\.addEventListener\('dragover',e=>\{if\(!e\.defaultPrevented&&\[\.\.\.\(e\.dataTransfer\?\.types\|\|\[\]\)\]\.includes\('Files'\)\)",
                   '落とし先の無い所へファイルを落としても、WebView がファイルを開きに行かない')


class PivotDesignerTest(unittest.TestCase):
 """集計表の組み立て（2.1.3 案 J）: 札を押すだけで組める。値は1つの選択（件数・合計など）"""
 def test_buttons_and_sentence(self):
  for i in ('pivot-field-list','pivot-rows','pivot-columns','pivot-measure','pivot-empty','pivot-export-open','pivot-export-pop','pivot-export','pivot-clear'):
   self.assertIn(f'id="{i}"',HTML,i)
  self.assertNotIn('pivot-aggregate',HTML+JS,'集計方法は値の選択へまとめた')
  self.assertIn("togglePivotField(x.dataset.role,x.dataset.col)",JS,'札を押すと置く（D&D だけに頼らない）')
  self.assertRegex(HTML,r'id="pivot-rows"[^>]*class="pv-slot axis-drop"|class="pv-slot axis-drop"[^>]*data-role="rows"','D&D の落とし先も残す')


class SharedSettingsTest(unittest.TestCase):
 """何人かで同じ設定を直すとき（2.244.0）。合わせ方は tests/test_config_merge.py、画面とのつながりはここ"""
 def test_merge_loads_before_the_script(self):
  self.assertLess(HTML.index('/static/config-merge.js'),HTML.index('/static/app.js'))

 def test_only_one_way_to_save(self):
  """設定の全体を保存する所は、合わせてから送る sendConfig と、窓を閉じるときの最後の保存だけ"""
  self.assertEqual(len(re.findall(r"fetch\('/api/config',\{method:'PUT'",JS)),2)
  self.assertNotRegex(JS,r'cfg\.settings_revision=','版だけを進めると、ほかの人の変更を知らずに上書きする')

 def test_every_field_named_in_the_choice_has_a_word(self):
  words=set(re.findall(r'(\w+):\'',JS[JS.index('const JOB_WORD='):JS.index('const JOB_PLAIN=')]))
  plain=set(re.findall(r"'(\w+)'",JS[JS.index('const JOB_PLAIN='):JS.index('function clashValue(')]))
  self.assertEqual(plain-words,set())


class ViewerColumnsTest(unittest.TestCase):
 """データビュワーの表示列・条件・日付のまとめ（2.2.0 案 K）。中身は static/viewer-model.js、画面は app.js"""
 def test_model_loads_before_the_script(self):
  m=HTML.index('/static/viewer-model.js');a=HTML.index('/static/app.js')
  self.assertLess(m,a,'app.js が使う DRV を先に読む')

 def test_band_is_shared_by_all_tabs(self):
  bar=HTML.index('id="viewer-bar"');lst=HTML.index('id="viewer-list"');ana=HTML.index('id="viewer-analysis"')
  self.assertLess(bar,lst,'帯は一覧の外（一覧・集計表・グラフで共通）')
  self.assertLess(lst,ana)
  for i in ('viewer-search','viewer-conds','viewer-cond-add','viewer-cond-pop','viewer-cols-open','viewer-cols-pop','viewer-filter-summary','pivot-date-pop'):
   self.assertIn(f'id="{i}"',HTML,i)
  self.assertNotIn('viewer-list-tools',HTML,'一覧だけの検索欄はやめた')

 def test_every_condition_has_a_chip_text(self):
  model=(ROOT/'static'/'viewer-model.js').read_text(encoding='utf-8')
  ops=re.findall(r"\['(\w+)','[^']+'\]",model[model.index('const OPS='):model.index('const noValueOp')])
  block=JS[JS.index('const COND_TEXT='):JS.index('function labelOf(')]
  self.assertEqual(len(ops),12)
  self.assertEqual(sorted(ops),sorted(re.findall(r'(\w+):\(?c[,)=]',block)),'帯の札の文は 12 の比べ方すべてにある')

 def test_settings_are_saved_per_job(self):
  self.assertIn('j.viewer=v;dirty()',JS,'表示の設定は対象（cfg.jobs[i].viewer）に、変えた時点で保存する')
  self.assertIn('viewerSpec=specClone(viewerJob()?.viewer)',JS,'開くときに対象の表示の設定を読む')

 def test_pivot_uses_the_filtered_rows(self):
  self.assertIn('base=viewerCondRows||viewerRows',JS,'検索は条件で絞った行から')
  self.assertIn('buildPivot(viewerFiltered,',JS,'集計表・グラフは絞った行から数える')


LOG='''2026-10-10 15:22:10,440 [INFO] [pid 4120] 設定保存 job=設備単位実績 値ごと=7値
2026-10-11 06:00:00,102 [INFO] [pid 4120] 処理開始 trigger=schedule-batch:3 jobs=3
2026-10-11 06:00:01,870 [INFO] [pid 4120] WORKER_START batch_id=b1 line=1 pid=5124 job=設備単位実績 queue_index=1/3
2026-10-11 06:00:02,870 [INFO] [pid 4120] WORKER_START batch_id=b1 line=2 pid=5125 job=在庫一覧 queue_index=2/3
2026-10-11 06:00:41,205 [ERROR] [pid 5125] PARALLEL_JOB_ERROR line=2 job=在庫一覧 elapsed=40.34s error=条件の項目が見つかりません: 倉庫区分
Traceback (most recent call last):
RuntimeError: 条件の項目が見つかりません
2026-10-11 06:01:30,118 [INFO] [pid 4120] PARALLEL_JOB_RESULT line=1 job=設備単位実績 format=sqlite3 rows=14102 columns=10 elapsed=89.95s target=x
2026-10-11 06:01:31,000 [INFO] [pid 4120] JOB_RESULT job=受注残 engine=text format=xlsx rows=30 columns=4 elapsed=1.00s target=y
2026-10-11 06:01:36,560 [WARNING] [pid 4120] 異常終了: 1件失敗しました
2026-10-11 07:00:00,000 [INFO] [pid 4120] 処理開始 trigger=manual jobs=1
2026-10-11 07:00:01,000 [INFO] [pid 4120] PIPELINE job=途中で止まった対象 engine=api
2026-10-11 07:40:12,018 [INFO] [pid 4120] 処理開始 trigger=manual jobs=1
2026-10-11 07:40:12,061 [INFO] [pid 4120] VARIANTS_START line=1 job=設備単位実績 method=combined item=BOX values=LS4,LS3,DL2
2026-10-11 07:42:41,950 [INFO] [pid 4120] PARALLEL_JOB_RESULT line=1 job=設備単位実績 format=sqlite3 rows=4030 columns=10 elapsed=149.88s target=x
2026-10-11 07:42:42,002 [INFO] [pid 4120] 正常終了 | 設備単位実績 4030行
2026-10-11 07:50:00,000 [INFO] [pid 4120] 処理開始 trigger=manual jobs=2
'''


class CalendarFitTest(unittest.TestCase):
 """カレンダーのマスに並べる札の配分（calFit）。どの組み合わせでも、マスに入る数を超えない"""
 def fit(self,cases):
  node=shutil.which('node')
  if not node:self.skipTest('node がありません')
  a=JS.index('function calFit(');block=JS[a:JS.index('\n}',a)+2]
  r=subprocess.run([node,'-e',block+'\nconsole.log(JSON.stringify(JSON.parse(process.argv[1]).map(c=>calFit(...c))))',json.dumps(cases)],capture_output=True,text=True,encoding='utf-8',timeout=60)
  self.assertEqual(r.returncode,0,r.stderr);return json.loads(r.stdout)

 def test_never_overflows_and_never_hides_silently(self):
  cases=[[s,i,[k%3==0 for k in range(e)],cap] for s in range(8) for i in (0,1) for e in range(8) for cap in range(2,8)]
  for (s,i,bad,cap),f in zip(cases,self.fit(cases)):
   shown=f['s']+f['i']+len(f['e']);rest=s+i+len(bad)-shown
   self.assertLessEqual(shown+(1 if rest else 0),cap,(s,i,bad,cap,f))
   if rest:self.assertEqual(shown,cap-1,('空いた行を残さない',s,i,bad,cap,f))
   if bad:self.assertTrue(f['e'],('実績がある日は、実績を必ず 1 つは見せる',s,i,bad,cap,f))

 def test_failures_come_first_in_the_original_order(self):
  self.assertEqual(self.fit([[5,1,[False,True,False,False,True,False],5]])[0],{'s':1,'i':1,'e':[1,4]})
  self.assertEqual(self.fit([[3,0,[False],9]])[0],{'s':3,'i':0,'e':[0]},'入りきる日は、そのまま全部')

 def test_hidden_always_wins(self):
  """hidden の付いた物が、部品の display（grid・flex）で出てしまわない。規則は全体に 1 つ"""
  css=(ROOT/'static'/'app.css').read_text(encoding='utf-8')
  self.assertRegex(css,r'(?m)^\[hidden\]\{display:none!important\}$')


class LogParseTest(unittest.TestCase):
 """ログ・診断（2.1.3 案 K）のログの読み解き。app.js の logparse の塊だけを node で動かす"""
 @classmethod
 def setUpClass(cls):
  cls.node=shutil.which('node')
  if not cls.node:raise unittest.SkipTest('node がありません')
  a=JS.index('/* ---- logparse begin ---- */');b=JS.index('/* ---- logparse end ---- */')
  cls.block=JS[a:b]

 def run_js(self,expr):
  code=self.block+'\nconst runs=buildLogRuns(parseLogEntries(process.argv[1]));\nconsole.log(JSON.stringify('+expr+'));'
  r=subprocess.run([self.node,'-e',code,LOG],capture_output=True,text=True,encoding='utf-8',timeout=180)
  self.assertEqual(r.returncode,0,r.stderr)
  return json.loads(r.stdout)

 def test_runs_newest_first_with_state(self):
  got=self.run_js("runs.map(r=>[r.kind,r.no,r.state,r.failed,logRunState(r)[1]])")
  self.assertEqual(got,[['run',4,'running',0,'実行中'],['run',3,'ok',0,'成功'],['run',2,'stopped',0,'終わりの記録なし'],
                        ['run',1,'ng',1,'失敗 1'],['other',0,'other',0,'その他']],'新しい順。終わりの記録の無い古い実行は「止まった」、最後の実行は「実行中」')

 def test_jobs_rows_and_titles(self):
  got=self.run_js("[runs[3].jobs.map(j=>[j.name,j.state,j.rows]),runs[3].rows,runs[3].seconds,logTriggerName(runs[3].trigger),logRunTitle(runs[1]),logRunTitle(runs[3]),logRunTitle(runs[4])]")
  self.assertEqual(got[0],[['設備単位実績','ok',14102],['在庫一覧','ng',None],['受注残','ok',30]],'API の結果・失敗と、手元の処理の結果を対象ごとに拾う')
  self.assertEqual(got[1:4],[14132,96,'自動'])
  self.assertEqual(got[4],'設備単位実績（値ごと 3値）')
  self.assertEqual(got[5],'3件（設備単位実績・在庫一覧 ほか）')
  self.assertEqual(got[6],'設定の保存 1回 ほか')

 def test_cancel_and_a_crashed_worker_are_told_apart(self):
  """中断は「中断」、結果を残せずに落ちたワーカーの対象は「失敗」。どちらも「終わりの記録なし」「途中」にしない。"""
  got=self.run_js('''(()=>{const f=t=>buildLogRuns(parseLogEntries(t)).map(r=>[r.state,r.reason,r.jobs.map(j=>j.state)]);
   return [f('2026-12-23 09:00:00,001 [INFO] [pid 1] 処理開始 trigger=manual jobs=1\\n2026-12-23 09:00:01,000 [INFO] [pid 1] WORKER_END line=1 job=A ok=False\\n2026-12-23 09:00:02,000 [ERROR] [pid 1] 異常終了: 1件失敗しました'),
    f('2026-12-23 09:00:00,001 [INFO] [pid 1] 処理開始 trigger=manual jobs=1\\n2026-12-23 09:00:02,000 [INFO] [pid 1] RUN_CANCELLED 中断されました: 0/1件完了後に中断されました')]})()'''.replace('\n   ',' ').replace('\n    ',' '))
  self.assertEqual(got,[[['ng','1件失敗しました',['ng']]],[['cancelled','0/1件完了後に中断されました',[]]]])

 def test_a_run_that_stopped_before_starting_names_its_jobs_and_reason(self):
  """始まる前に止まった実行（接続情報が無いなど）は、流すはずだった対象と理由を出す。対象ごとの失敗は、理由が全部同じときだけ 1 つにまとめる。"""
  got=self.run_js("""(()=>{const h='2026-12-24 08:30:06,379 [INFO] [pid 1] ',e=h.replace('INFO','ERROR'),one=t=>{const r=buildLogRuns(parseLogEntries(t))[0];return [logRunTitle(r),logRunWhy(r)]},
   job=(n,x)=>h+'PARALLEL_JOB_ERROR job='+n+' elapsed=1 error='+x+'\\n',run=b=>one(h+"処理開始 trigger=manual jobs=2 対象=['A', \\"B's（第一）\\"]\\n"+b);
   return [run(e+'異常終了: 接続情報が登録されていません。登録してください'),run(job('A','無い')+job('B','無い')+e+'異常終了: 2件失敗しました'),run(job('A','無い')+job('B','遅い')+e+'異常終了: 2件失敗しました'),run(h+'正常終了 | A')]})()""".replace('\n   ',' '))
  self.assertEqual(got,[["2件（A・B's（第一））",'接続情報が登録されていません。登録してください'],['2件（A・B）','無い'],['2件（A・B）',''],["2件（A・B's（第一））",None]])

 def test_continuation_lines_join_the_error(self):
  got=self.run_js("runs[3].entries.filter(e=>e.level==='ERROR').map(e=>[e.raw.length,e.msg.split('\\n').length])")
  self.assertEqual(got,[[3,3]],'例外の続き（時刻で始まらない行）は、直前のエラーの1件にまとめる')

 def test_report_text(self):
  rep=self.run_js("logReportText(runs[3],{summary:true,env:true,issues:true,full:false},{'版':'2.1.3','同時実行ライン':6},1)")
  self.assertIn('■ 実行指令 1 · 2026-10-11 06:00:00 · 自動',rep)
  self.assertIn('  - 在庫一覧: 失敗 40.3秒 / 条件の項目が見つかりません: 倉庫区分',rep)
  self.assertIn('■ 環境\n  版: 2.1.3\n  同時実行ライン: 6',rep)
  self.assertIn('■ エラーと注意の行（2件・前後1行）',rep)
  self.assertIn('RuntimeError: 条件の項目が見つかりません',rep,'エラーの続きの行も写す')
  self.assertNotIn('処理開始 trigger=schedule',rep,'前後1行より外は写さない')
  full=self.run_js("logReportText(runs[3],{full:true},null)")
  self.assertIn('■ この実行のログの全文',full);self.assertIn('処理開始 trigger=schedule-batch:3',full)

class RunResponseTest(unittest.TestCase):
 """実行ボタンを押してからの応え（2.202.0。案の比べ方は tests/ui-proposals/2026-12-run-response）。
 何も走っていないときに押したら、押した行と右上を「開始中」にし、実際の実行が見えたら外す。最終完了の時刻は「前回 12/18 03:05」の形。
 待ち表示（showWaiting）は、描画の前に閉じて見えないので出さない。"""

 @classmethod
 def setUpClass(cls):
  cls.node=shutil.which('node')
  if not cls.node:raise unittest.SkipTest('node がありません')
  a=JS.index('let runPend=null;');b=JS.index('async function runBurstPoll')
  l=JS.index('function lastDoneLabel');l2=JS.index('\n',l)
  cls.block=JS[a:b]+JS[l:l2]

 def run_js(self,expr):
  code=self.block+'\nconsole.log(JSON.stringify('+expr+'));'
  r=subprocess.run([self.node,'-e',code],capture_output=True,text=True,encoding='utf-8',timeout=180)
  self.assertEqual(r.returncode,0,r.stderr)
  return json.loads(r.stdout)

 def test_pending_row_until_the_real_run_is_seen(self):
  self.assertEqual(self.run_js("runPendRow('a')"),None,'押す前は何も出さない')
  self.assertEqual(self.run_js("(runPend={t:Date.now(),ids:new Set(['a']),rid0:'x',seen:false},[runPendRow('a').state,runPendRow('b')])"),['開始中',None],'押した行だけ「開始中」')
  self.assertEqual(self.run_js("(runPend={t:Date.now(),ids:new Set(['a']),rid0:'x',seen:false},runPendSeen({running:true,run_id:'x'}),runPendOn())"),True,'前の実行の run_id のままなら、まだ見えていない')
  self.assertEqual(self.run_js("(runPend={t:Date.now(),ids:new Set(['a']),rid0:'x',seen:false},runPendSeen({running:true,run_id:'y'}),[runPendOn(),runPendRow('a')])"),[False,None],'実際の実行が見えたら外す')
  self.assertEqual(self.run_js("(runPend={t:Date.now(),ids:new Set(['a']),rid0:'x',seen:true},runPendSeen({running:false,run_id:'y'}),runPend)"),None,'実行が終わったら、ボタンの「完了 n/N」も含めて元に戻す')
  self.assertEqual(self.run_js("(runPend={t:Date.now()-RUN_PEND_MS-1,ids:new Set(['a']),rid0:'x',seen:false},runPendSeen({running:true,run_id:'y'}),runPend)"),None,'見えないまま時間が切れたら、あとで始まった別の実行を自分の物と取り違えない')
  self.assertEqual(self.run_js("(runPend={t:Date.now()-RUN_PEND_MS-1,ids:new Set(['a']),rid0:'x',seen:false},runPendOn())"),False,'いつまでも「開始中」のままにしない')


 # --- 2.219.0: 受け付けたあとは、サーバーが受付済み（run_pending）を返す間、上限なしで「開始中」を出し続ける ---
 def test_pending_has_no_cap_while_server_says_accepted(self):
  old="Date.now()-RUN_PEND_MS-1"
  # 受け付けた応答が戻る前（acc 無し）は、従来どおり上限で外す
  self.assertEqual(self.run_js(f"(runPend={{t:{old},ids:new Set(['a']),rid0:'x',seen:false}},runPendOn())"),False,'受け付ける前は上限で外す')
  # 受け付けたあと（acc あり）は、上限を過ぎても外さない（遅い開始）
  self.assertEqual(self.run_js(f"(runPend={{t:{old},acc:Date.now(),ids:new Set(['a']),rid0:'x',seen:false}},runPendSeen({{running:false,run_id:'x',run_pending:true}}),[runPendOn(),runPendRow('a').state])"),[True,'開始中'],'サーバーが受付済みを返す間は、上限を過ぎても「開始中」')
  # 受付済みの印が消え、実行も見えなければ（取り消し・失敗）外す
  self.assertEqual(self.run_js("(runPend={t:Date.now(),acc:Date.now(),ids:new Set(['a']),rid0:'x',seen:false},runPendSeen({running:false,run_id:'x',run_pending:false}),runPend)"),None,'受付済みでなくなり、実行も無ければ外す')
  # 実行が見えたら処理中の段へ進む（開始中のまま途切れず移る）
  self.assertEqual(self.run_js(f"(runPend={{t:{old},acc:Date.now(),ids:new Set(['a']),rid0:'x',seen:false}},runPendSeen({{running:true,run_id:'y',run_pending:false}}),[runPendOn(),runPend.seen])"),[False,True],'遅れて実行が始まったら、処理中の段へ進む')
  # 受付済みの印を持たない状態（古い版）は、従来の上限に戻る
  self.assertEqual(self.run_js(f"(runPend={{t:{old},acc:Date.now(),ids:new Set(['a']),rid0:'x',seen:false}},runPendSeen({{running:false,run_id:'x'}}),runPend)"),None,'印が無ければ上限で外す')
  # 押していなくても、サーバーが受け付けた指令を持っていれば「開始中」を出す（画面を開き直した・予定で始まった）
  self.assertEqual(self.run_js("(runPend=null,runPendSeen({running:false,run_id:'x',run_pending:true,run_pending_ids:['a']}),[runPendOn(),runPendRow('a').state,runPendRow('b')])"),[True,'開始中',None],'サーバーの受付済みを採る')

 def test_response_sent_before_acceptance_is_dropped(self):
  self.assertEqual(self.run_js("(runPend={t:100,acc:300,ids:new Set(['a']),rid0:'x',seen:false},[gateAdmit({k:'status',seq:1,at:200}),gateAdmit({k:'status',seq:2,at:300})])"),[False,True],'受け付ける前に出した応答は、受付済みを語らないので捨てる')

 # --- 表示を一方向に保つ規則（2.203.0）。押した後に、古い応答が画面を前の表示へ戻さない ---
 def test_older_response_is_dropped(self):
  self.assertEqual(self.run_js("(a=gateSend('status'),b=gateSend('status'),[gateAdmit(b),gateAdmit(a)])"),[True,False],'追い越された古い応答は捨てる')
  self.assertEqual(self.run_js("(a=gateSend('status'),b=gateSend('status'),[gateAdmit(a),gateAdmit(b)])"),[True,True],'出した順に届けば、どちらも受け入れる')
  self.assertEqual(self.run_js("(a=gateSend('status'),b=gateSend('queue'),c=gateSend('queue'),[gateAdmit(c),gateAdmit(b),gateAdmit(a)])"),[True,False,True],'状態と実行キューは別の通し番号で数える')

 def test_response_sent_before_the_click_is_dropped_until_the_run_is_seen(self):
  self.assertEqual(self.run_js("(runPend={t:200,ids:new Set(['a']),rid0:'x',seen:false},[gateAdmit({k:'status',seq:1,at:199}),gateAdmit({k:'status',seq:2,at:200})])"),[False,True],'押す前に出した応答は、押した後の状態を語らないので捨てる')
  self.assertEqual(self.run_js("(runPend={t:200,ids:new Set(['a']),rid0:'x',seen:true},gateAdmit({k:'status',seq:1,at:199}))"),True,'実際の実行が見えたあとは、番号の規則だけで判断する')
  self.assertEqual(self.run_js("(runPend=null,gateAdmit({k:'queue',seq:1,at:1}))"),True,'押していないときは何も捨てない')

 def test_pending_moves_forward_only(self):
  # 実行が見える前の「待機中」の応答では、「開始中」を外さない
  self.assertEqual(self.run_js("(runPend={t:Date.now(),ids:new Set(['a']),rid0:'x',seen:false},runPendSeen({running:false,run_id:'x'}),[runPendOn(),runPend.seen])"),[True,False])
  # 見えたら「処理中」の段へ進む。その実行が終わった応答で外す
  self.assertEqual(self.run_js("(runPend={t:Date.now(),ids:new Set(['a']),rid0:'x',seen:false},runPendSeen({running:true,run_id:'y'}),runPend.seen)"),True)
  self.assertEqual(self.run_js("(runPend={t:Date.now(),ids:new Set(['a']),rid0:'x',seen:true},runPendSeen({running:true,run_id:'y'}),runPend.seen)"),True,'走っている間は外さない')
  # 取り直しの間に始まって終わった短い実行は、「開始中」を 4 秒残さず外す
  self.assertEqual(self.run_js("(runPend={t:Date.now(),ids:new Set(['a']),rid0:'x',seen:false},runPendSeen({running:false,run_id:'y'}),runPend)"),None)
  # 上限の秒数が過ぎたら、見えなくても外す
  self.assertEqual(self.run_js("(runPend={t:Date.now()-RUN_PEND_MS,ids:new Set(['a']),rid0:'x',seen:false},runPendSeen({running:false,run_id:'x'}),runPend)"),None)

 def test_pending_row_wins_over_a_leftover_done_display(self):
  a=JS.index('function paintRowProgress');b=JS.index("}else if(rowQueue[id])",a)
  self.assertIn('runPendRow(id)||rowLive[id]',JS[a:b],'前の実行の完了表示が残っていても、押した行は「開始中」を出す')
  self.assertIn('if(!gateAdmit(g))return;latestStatus=s;',JS,'状態の応答は、受け入れてから反映する')
  self.assertIn('if(!gateAdmit(g))return;applyRowQueueProgress(d);',JS,'実行キューの応答も同じ')

 def test_last_done_label(self):
  self.assertEqual(self.run_js("lastDoneLabel('2026-12-18T03:05:31')"),'前回 12/18 03:05')
  self.assertEqual(self.run_js("[lastDoneLabel(''),lastDoneLabel(null),lastDoneLabel('実行待ち')]"),['','','実行待ち'])

 def test_run_does_not_flash_the_unseen_waiting_dialog(self):
  a=JS.index('async function runJobs(ids){');b=JS.index("$('#run-all').onclick")
  self.assertNotIn('showWaiting',JS[a:b],'押した応答は数十 ms で返るので、待機ダイアログは描画の前に閉じて見えなかった')


class OutputFormatOrderTest(unittest.TestCase):
 """出力形式の並び（2.201.0）: Parquet・SQLite3・TXT・CSV・EXCEL・ACCESS。並びを決めるのは app.js の FORMATS の 1 か所で、
 出力形式のプルダウンも「同時に出す形式」のボタンもそこから作る。サーバー側（Python・Rust）の一覧も同じ並びにそろえる。
 新しく作る対象の初期値は Parquet。読めない値の戻し先は、これまでどおり SQLite3。"""
 ORDER=['parquet','sqlite3','txt','csv','xlsx','accdb']

 @classmethod
 def setUpClass(cls):
  cls.node=shutil.which('node')
  if not cls.node:raise unittest.SkipTest('node がありません')
  a=JS.index('const FORMATS=');b=JS.index('function expectedExt')
  n=JS.index('function normalizeFormat');m=JS.index('\n',n)
  e=JS.index('function expectedExt');e2=JS.index('\n',e)
  cls.block=JS[a:b]+JS[e:e2]+'\n'+JS[n:m]

 def run_js(self,expr):
  code=self.block+'\nconsole.log(JSON.stringify('+expr+'));'
  r=subprocess.run([self.node,'-e',code],capture_output=True,text=True,encoding='utf-8',timeout=60)
  self.assertEqual(r.returncode,0,r.stderr)
  return json.loads(r.stdout)

 def test_screen_order_and_default(self):
  self.assertEqual(self.run_js('Object.keys(FORMATS)'),self.ORDER)
  self.assertEqual(self.run_js('DEFAULT_FORMAT'),'parquet')
  self.assertEqual(self.run_js('FORMATS[DEFAULT_FORMAT].ext'),'.parquet')
  # 読めない値・空の戻し先は変えない（既存の設定・別名の読み方が変わらない）
  self.assertEqual(self.run_js("['',null,'zzz','sqlite','db','excel','access'].map(normalizeFormat)"),['sqlite3','sqlite3','zzz','sqlite3','sqlite3','xlsx','accdb'])

 def test_pulldown_and_chips_come_from_the_one_list(self):
  self.assertRegex(HTML,r'<select id="m-format"></select>','プルダウンの選択肢は HTML に書かず、FORMATS から作る')
  self.assertIn("document.getElementById('m-format')",JS)
  self.assertIn("ALL_FORMATS.map(k=>`<option value=\"${k}\">${FORMATS[k].name} (${FORMATS[k].ext})</option>`)",JS)
  self.assertIn('const ALL_FORMATS=Object.keys(FORMATS);',JS)
  self.assertEqual(JS.count('ALL_FORMATS.map(x=>'),2,'同時に出す形式のボタン（対象の編集・一括）は ALL_FORMATS の並び')

 def test_new_job_starts_as_default_format(self):
  i=JS.index('function openEditor(job)');head=JS[i:i+700]
  self.assertIn('output_format:DEFAULT_FORMAT,output_file:\'NEW\'+expectedExt(DEFAULT_FORMAT)',head)
  self.assertNotIn("output_format:'sqlite3'",head)
  self.assertEqual(self.run_js("'NEW'+expectedExt(DEFAULT_FORMAT)"),'NEW.parquet')

 def test_core_lists_have_the_same_order(self):
  naming=(ROOT/'desktop'/'core'/'src'/'naming.rs').read_text(encoding='utf-8')
  self.assertEqual(re.findall(r'"(\w+)"',re.search(r'pub const FORMATS: \[&str; 6\] = \[([^\]]*)\]',naming).group(1)),self.ORDER)
  masters=(ROOT/'desktop'/'core'/'src'/'masters.rs').read_text(encoding='utf-8')
  self.assertEqual(re.findall(r'\("(\w+)", (?:true|false)\)',re.search(r'pub const TYPE_FORMATS[^=]*=\s*\[([^;]*)\];',masters).group(1)),self.ORDER)


class PauseScreenTest(unittest.TestCase):
 """自動実行の一時停止（2.13.0）: 入口・止めている間の札・長さの浮き窓が揃い、同じ受け口を呼ぶ（中身の決まりと食い違わない）。"""
 def test_parts(self):
  for i in ('pause-quick','pause-chip','pause-extend','pause-resume','pause-menu','pause-at','leg-paused'):self.assertIn(f'id="{i}"',HTML,i)
  for k in ('hour','today','manual'):self.assertIn(f'data-len="{k}"',HTML)
  self.assertIn("'/api/schedule-pause'",JS)
  self.assertIn('setSchedPause(d.pause)',JS,'予定の一覧の読み直しで、止めているかも受け取る')
  self.assertLess(HTML.index('id="pause-quick"'),HTML.index('class="runtime ctl"'),'入口は状態の札の左（全件実行から離す）')


class SafeScreenTest(unittest.TestCase):
 """脆弱性の確認（2.5.3）で直したところが、画面で戻っていないか。"""
 def test_ids_and_types_are_escaped(self):
  self.assertEqual(re.findall(r'"\$\{[a-z]\.(?:id|job_id)\}"',JS),[],'ID を HTML の属性へ、E() を通さずに入れない')
  self.assertNotRegex(JS,r'\$\{typeName\(','予定の種類（知らない値はそのまま返す）も E() を通す')
  self.assertIn('data-iso="${E(x)}">${E(x)}',JS)

 @unittest.skipUnless(shutil.which('node'),'node がありません')
 def test_nested_quantifier_regex_is_refused(self):
  code=(f"const M=require({json.dumps(str(ROOT/'static'/'viewer-model.js'))});const out=[];"
        "for(const s of ['match([a],\"(a+)+$\")','extract([a],\"(\\\\w*)*x\")','match([a],\"^(\\\\d{4})-(\\\\d{2})$\")']){"
        "try{out.push(String(M.compile(s).run(n=>'2026-10')))}catch(e){out.push('ERR:'+e.message)}}console.log(JSON.stringify(out))")
  r=subprocess.run(['node','-e',code],capture_output=True,text=True,encoding='utf-8',timeout=180);self.assertEqual(r.returncode,0,r.stderr)
  self.assertEqual(['繰り返しの中に繰り返し' in x for x in json.loads(r.stdout)],[True,True,False],'ふつうの正規表現は使える')


def js_block(start,end):
 """app.js から、start の行頭から end の手前までを取り出す（node で動かして確かめる）。"""
 a=JS.index(start);return JS[a:JS.index(end,a)]


class MasterScreenTest(unittest.TestCase):
 """読取マスタ・ファイル結合の設定画面（2.240.0）。直した不具合が戻っていないか。"""
 CSS=(ROOT/'static'/'app.css').read_text(encoding='utf-8')

 def run_js(self,code):
  r=subprocess.run(['node','-e',code],capture_output=True,text=True,encoding='utf-8',timeout=60);self.assertEqual(r.returncode,0,r.stderr)
  return json.loads(r.stdout)

 def test_columns_have_no_height_of_their_own(self):
  """列の一覧に高さの上限と自前の送りを付けると、窓の高さが足りないとき、そこだけが 0 までつぶれて列を直せない。"""
  rule=re.search(r'^\.lay-cols\{([^}]*)\}',self.CSS,re.M).group(1)
  self.assertNotIn('max-height',rule);self.assertNotIn('overflow',rule)

 def test_spaces_in_the_sample_are_kept(self):
  """位置で切る読み方では、空白の数が読み取りの手がかり。HTML の決まりで 1 つに縮めない。"""
  self.assertRegex(self.CSS,r'\.lay-preview \.lay-raw code\{white-space:pre\}')
  self.assertRegex(self.CSS,r'\.lay-preview td\{[^}]*white-space:pre\}')

 def test_last_run_is_painted_in_one_place(self):
  self.assertNotRegex(JS,r'textContent=[^;\n]*(?<!lastDoneLabel\()\bst?\.last_finished_at','日時をそのままの形（2026-12-24T09:05:16）で出さない')
  self.assertIn('paintRuntimeChip(latestStatus)',js_block('function paintSchedPause','\n}\n'))

 def test_word_is_one(self):
  self.assertNotIn('繋',JS+HTML,'画面の言葉は「つなぐ」にそろえる')

 @unittest.skipUnless(shutil.which('node'),'node がありません')
 def test_late_answer_is_dropped(self):
  """見本を読んだ返事が、別のマスタを開いたあとに届いても、いま開いているマスタの所には出さない。"""
  body=js_block('let layPreviewSeq=0;','\n}\n')+'\n}\n'
  code="""const E=x=>String(x),els={},$$=()=>[],$=s=>els[s]??={value:'x.txt',innerHTML:'',classList:{toggle(){},add(){},remove(){}},querySelector:()=>null};
let layEditing={name:'A'},wait=[];const layCollect=()=>({}),layMarkCol=()=>{},toast=()=>{},layIsDelim=()=>false,layTypeLabel=()=>'';
const fetch=()=>new Promise(ok=>wait.push(v=>ok({json:async()=>v})));
"""+body+"""
const ans=t=>({ok:true,headers:['列'],columns:[],types:[],rows:[[t]],raw:[t],notes:[],stat:{rows:1,lines:1,width:1,unit:'byte'}}),tick=()=>new Promise(r=>setTimeout(r,5));
(async()=>{const out=[];
 let a=layPreview(true);layEditing={name:'B'};let b=layPreview(true);await tick();
 wait[1](ans('あと'));await tick();wait[0](ans('まえ'));await tick();out.push(els['#lay-preview-result'].innerHTML);
 els['#lay-preview-result'].innerHTML='';let c=layPreview(true);await tick();layEditing={name:'C'};wait[2](ans('古い'));await tick();out.push(els['#lay-preview-result'].innerHTML);
 console.log(JSON.stringify(out))})()"""
  a,b=self.run_js(code)
  self.assertIn('あと',a);self.assertNotIn('まえ',a);self.assertNotIn('古い',b)

 @unittest.skipUnless(shutil.which('node'),'node がありません')
 def test_bulk_change_can_be_taken_back(self):
  code="""const layRenderCols=()=>{},layRenderWidth=()=>{},layRenderRead=()=>{},layScheduleSave=()=>{},btn={value:''},$=()=>btn,clearTimeout=()=>{},setTimeout=()=>0;let layPreviewTimer=0;
let layEditing={columns:[{name:'a'},{name:'b'}]};
"""+js_block('let layUndo=null;','/* いま直している列を')+js_block('function layChanged(','\n}\n')+"""\n}
const out=[];layBulk('削除',()=>layEditing.columns.splice(0,1));
out.push([layEditing.columns.length,layUndo.before.length,btn.hidden,btn.textContent]);
layChanged();out.push([btn.hidden,layUndo]);console.log(JSON.stringify(out))"""
  self.assertEqual(self.run_js(code),[[1,2,False,'元に戻す（削除）'],[True,None]],'次に何かを変えたら、古い控えへは戻さない')

 @unittest.skipUnless(shutil.which('node'),'node がありません')
 def test_head_row_is_guessed_only_when_sure(self):
  code=js_block('function layLooksLikeHead','\n')+"""
console.log(JSON.stringify([['品番','品名','単価'],['P1000','軸受','機械'],['品番','品番'],['品番',''],['品番'],null].map(layLooksLikeHead)))"""
  self.assertEqual(self.run_js(code),[True,False,False,False,False,False])

 @unittest.skipUnless(shutil.which('node'),'node がありません')
 def test_result_heads_name_their_file(self):
  code="""let jnColMode='auto';const jnEditing={sources:[{alias:'A'},{alias:'B'}],columns:[{source:'B'}]},cols=[['番号','品番'],['品番','品名']],jnColsOf=i=>cols[i];
"""+js_block('function jnColFrom','\n}\n')+"""\n}
const out=[jnColFrom(['番号','品番','品名','知らない列'])];jnColMode='pick';out.push(jnColFrom(['品名']),jnColFrom(['品名','ほか']));console.log(JSON.stringify(out))"""
  self.assertEqual(self.run_js(code),[['A','A','B',''],['B'],[]],'決められないときは印を付けない')


class SettingsAgreementTest(unittest.TestCase):
 """設定の一覧・ひな形・見本と、中身（desktop/core/src/config.rs）の決まりが揃っているか（2.1.2）。"""
 @classmethod
 def setUpClass(cls):
  cls.core=(ROOT/'desktop'/'core'/'src'/'config.rs').read_text(encoding='utf-8')
  cls.removed=[re.findall(r'"(\w+)"',re.search(r'const '+n+r'[^=]*=\s*\[([^\]]*)\]',cls.core).group(1)) for n in ('REMOVED_SETTINGS','REMOVED_TOP_KEYS')]

 def test_template_and_sample_are_clean(self):
  """初回に複製する雛形と、既定の設定の見本にも、撤去した設定を残さない。"""
  import contextlib,sqlite3
  with contextlib.closing(sqlite3.connect(ROOT/'config'/'app_settings.template.sqlite3')) as c:rows=dict(c.execute('SELECT key,value FROM app_settings'))
  sample=json.loads((ROOT/'samples'/'defaults'/'settings.json').read_text(encoding='utf-8'))
  inner,top=self.removed;self.assertGreater(len(inner)+len(top),10)
  self.assertEqual([k for k in top if k in rows or k in sample.get('top',{})],[])
  self.assertEqual([k for k in inner if k in json.loads(rows['settings']) or k in sample.get('settings',{})],[])


if __name__=='__main__':
 unittest.main()
