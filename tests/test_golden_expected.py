"""段 9b・9c・9d・9e: ルート・ワーカー・純関数の突き合わせ試験（tests/test_rust_*.py の 9b の 12 本・9c の 13 本・9d の 12 本・9e の 14 本）が、写し取った固定の Python の答えで比べる形を保っているか。

見張るもの:
- 各試験に、`tests/parity/expected/<名前>.json.gz`（写し取った Python の答え）があり、空でない・鍵と形が正しい
- 置き換えた試験は、Python の答えを `golden.answer(...)` の道だけで取っている（直に流す Python は、写しが使えないときの `live` の中だけ）
- 共通の道具（tests/golden.py）の動き: 写しがあれば Python（live）を流さない・写しが無ければ流す・写しの有る試験で鍵が無ければ落ちる・
  bytes とタプルを往復できる・一時フォルダーの名前を直して戻す・同じ頼みで答えが割れたら取り直しを断る
実行: python -m unittest tests.test_golden_expected -v
"""
import base64,getpass,gzip,io,json,os,re,shutil,socket,sys,tempfile,unittest,zipfile
from unittest import mock
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path.insert(0,str(ROOT/'tests'))
import golden  # noqa: E402

EXPECTED=ROOT/'tests'/'parity'/'expected'
# 写しに置き換えた試験。config・writes は、関数ごとの突き合わせ 1 本・from_iso の 1 本だけ（残りは Python が作る写しの見本に依るので、生の Python のまま）
NAMES='parity variantfile variantsperiod inspectrun periodrun splitpart axisnow splitrun axisplan variantcond config writes'.split()
# 段 9c: import app・lib/navi_*.py を直に呼んでいた物と、Python の台本を流していた物
NAMES+='variantsplit rowaxis rowplan splitmerge splitdata splitmodel racers variantsrun finishvariants export extract mparse mops'.split()
# 段 9d: 純関数・台本の答えを写しに置き換えた物（login・diagworker・accdb・inspect・log・paths は、材料を Python が作る部分を除く）
NAMES+='navistatus mlex mlib casefold paths log inspect diagworker accdb login mdocument mdoceval'.split()
# 段 9e: 置き場・配布・既定・起動アイコンの試験（HIER は tests/test_rust_usersroot.py の UsersRootParityTest を継ぐ群。Python の答えは gold_answers・gold_side を通して取る）と publish
HIER='releasepub releaseset releasedir releasestatus releasewatch shortcut favicon residency defaults defaultswrite defaultsapply defaultstick exit'.split()
NAMES+=HIER+['publish']
# 段 9f: 材料の設定の写し・Python の答え・Python が動いたあとの写しを、写し取った物から置く試験（GOLDPY は tests/test_rust_save.py の py を借りる群。クラスに gold_py=True がある）。
# HIER の 13 本は、Rust 側の材料づくり（py_make）も写しから置く（tests/materials.py）
GOLDPY='axisblock post poststeps mpostpreview mqueries navidiag scheduler validate commands rnelayout variantspreview rnemaster runsplit splittrial'.split()
# 段 9i: 読ませるファイルを一時フォルダーの下に置く画面の下読み（mpreview）
GOLDPY+='mpreview'.split()
NAMES9I='navi localrun'.split()   # 段 9i: golden.answer を直に呼ぶ試験（navi は Python の navigator_api を偽の DLL につないで流し、localrun は Python のワーカーを流していた）
NAMES9J='jobrun postrun'.split()   # 段 9j: 偽の DLL へつなぐ対象 1 件の実行（postrun は jobrun の run_one を借りるので、写しは試験ごとに持つ）
# 段 9l: 残りの突き合わせ試験。GOLDPY9L は gold_py を使う物（1 つのファイルに、Python を使わない組も同居する）、NAMES9L は golden.answer を直に呼ぶ物
GOLDPY9L='book diag fieldshape inspectroutes inspecttask join logedit masters mbundle mfolder navistatus_route nondict run runner save schedule serve splitbatch text viewer'.split()
NAMES9L='naviscan settings_init splittrialrun usersroot variantscount'.split()
NAMES+=GOLDPY+NAMES9I+NAMES9J+GOLDPY9L+NAMES9L
MATERIALS=ROOT/'tests'/'parity'/'materials'
MATS=HIER+GOLDPY+GOLDPY9L+'accdb axisnow config jobrun login settings_init splitrun splittrialrun usersroot variantscount writes'.split()   # 後ろの並びは、答えは golden.answer で取り、材料だけを写しから置く物


class ExpectedRecordingsTest(unittest.TestCase):
 def test_every_replaced_test_has_a_recording(self):
  for n in NAMES:
   p=EXPECTED/f'test_rust_{n}.json.gz'
   self.assertTrue(p.exists(),f'{p.name} がありません')
   g=json.loads(gzip.decompress(p.read_bytes()).decode('utf-8'))
   self.assertGreater(len(g),0,p.name)
   for k in g:self.assertRegex(k,r'^[0-9a-f]{64}$',p.name)

 def test_no_recording_without_a_test(self):
  have={p.name[:-len('.json.gz')] for p in EXPECTED.glob('*.json.gz')}
  self.assertEqual(have,{f'test_rust_{n}' for n in NAMES})

 def test_replaced_tests_get_python_answers_only_through_golden(self):
  for n in NAMES:
   if n in HIER or n in GOLDPY+GOLDPY9L:continue
   src=(ROOT/'tests'/f'test_rust_{n}.py').read_text(encoding='utf-8')
   if n=='postrun':   # run_one を jobrun から借りる（gold_mod で自分の名前の写しを引く）
    self.assertIn('gold_mod',src);continue
   self.assertIn('golden.answer(',src,n)
   self.assertIn('import golden',src,n)

 def test_hierarchy_tests_get_python_answers_only_through_the_gold_helpers(self):
  """段 9e の継ぎ先の 13 本は、どれも UsersRootParityTest を継ぎ、Python 側の答え・置き場の残りを、基底の gold_answers・gold_side（golden.answer を呼ぶ）で取る。"""
  import importlib
  base_src=(ROOT/'tests'/'test_rust_usersroot.py').read_text(encoding='utf-8')
  self.assertIn('golden.answer(',base_src);self.assertIn('def gold_answers',base_src)
  usersroot=importlib.import_module('test_rust_usersroot')
  for n in HIER:
   m=importlib.import_module(f'test_rust_{n}')
   classes=[c for c in vars(m).values() if isinstance(c,type) and issubclass(c,unittest.TestCase) and c.__module__==m.__name__ and c.__name__.endswith('ParityTest')]
   self.assertTrue([c for c in classes if issubclass(c,usersroot.UsersRootParityTest)],n)
  # 比べる口（両方に流して比べる 3 つ）は、どれも Python 側を gold_answers で取る
  for n in ('defaults','releasepub','shortcut'):
   self.assertIn('gold_answers(',(ROOT/'tests'/f'test_rust_{n}.py').read_text(encoding='utf-8'),n)

 def test_goldpy_tests_get_python_only_through_the_save_helper(self):
  """段 9f の 14 本は、Python の答え・材料を、tests/test_rust_save.py の py（gold_py=True のとき tests/materials.py の gold_py を通る）だけで取る。"""
  self.assertIn('materials.gold_py(',(ROOT/'tests'/'test_rust_save.py').read_text(encoding='utf-8'))
  import importlib
  for n in GOLDPY:
   m=importlib.import_module(f'test_rust_{n}')
   classes=[c for c in vars(m).values() if isinstance(c,type) and issubclass(c,unittest.TestCase) and c.__module__==m.__name__ and any(k.startswith('test_') and callable(getattr(c,k,None)) for k in dir(c))]
   self.assertTrue(classes,n)
   for c in classes:self.assertIs(getattr(c,'gold_py',False),True,f'{n}.{c.__name__}: gold_py=True がありません（親から継いでもよい）')
   self.assertNotIn('subprocess.run([ref_python()',(ROOT/'tests'/f'test_rust_{n}.py').read_text(encoding='utf-8'),f'{n}: Python は self.py だけで流す')

 def test_9l_tests_use_the_recorded_materials(self):
  """段 9l: 材料と Python の答えを写しから置く組（gold_py=True）が、どのファイルにもある。"""
  import importlib
  for n in GOLDPY9L:
   m=importlib.import_module(f'test_rust_{n}')
   classes=[c for c in vars(m).values() if isinstance(c,type) and issubclass(c,unittest.TestCase) and c.__module__==m.__name__]
   self.assertTrue([c for c in classes if getattr(c,'gold_py',False)],n)

 def test_9i_tests_do_not_load_python_parts_at_import(self):
  """段 9i の navi・localrun は、Python の部品（app・navigator_api・lib の navi_*）を、読み込むとき（モジュールの先頭）には読み込まない。写しが使えるときは Python を起こさず、読み込むのは live の中だけ。"""
  import ast
  for n in NAMES9I:
   src=(ROOT/'tests'/f'test_rust_{n}.py').read_text(encoding='utf-8')
   top=[(x.module if isinstance(x,ast.ImportFrom) else a.name) for x in ast.parse(src).body if isinstance(x,(ast.Import,ast.ImportFrom)) for a in (x.names if isinstance(x,ast.Import) else [x])]
   bad=[m for m in top if m and (m.split('.')[0] in ('app','navigator_api') or m.startswith('navi_'))]
   self.assertEqual(bad,[],f'{n}: Python の部品を先頭で読み込んでいる')
   self.assertIn('golden.answer(',src,n)

 def test_9j_run_one_gets_python_only_through_golden(self):
  """段 9j: 対象 1 件の実行（jobrun・postrun）は、Python の答えを golden.answer の道だけで取る。Python の部品は先頭で読み込まず、
  分割の裏付け（Python が作る設定の写し）も、写しから置く（段 9l。materials.seeded）。"""
  import ast
  src=(ROOT/'tests'/'test_rust_jobrun.py').read_text(encoding='utf-8')
  top=[(x.module if isinstance(x,ast.ImportFrom) else a.name) for x in ast.parse(src).body if isinstance(x,(ast.Import,ast.ImportFrom)) for a in (x.names if isinstance(x,ast.Import) else [x])]
  self.assertEqual([m for m in top if m and (m.split('.')[0] in ('app','navigator_api') or m.startswith('navi_'))],[])
  self.assertIn("golden.answer(mod,'run'",src)
  self.assertNotIn('live_py',src,'生の Python だけで流す道は、もう無い');self.assertIn('materials.seeded(',src)

 def test_tree_state_age_is_days_not_times(self):
  """段 9j: 「いまから N 日前」の更新時刻は、流す日が変わっても同じ控えになる（日数で控える）。"""
  import os,time
  with tempfile.TemporaryDirectory() as tmp:
   f=Path(tmp)/'a.txt';f.write_text('x',encoding='utf-8')
   def at(days):
    ts=time.time()-days*86400;os.utime(f,(ts,ts));return golden.tree_state(tmp,mtime='age')
   self.assertEqual(at(10),at(10));self.assertNotEqual(at(10),at(40));self.assertEqual(at(0)[0][3],0);self.assertEqual(at(80)[0][3],80)

 def test_calm_now_masks_only_times_near_now(self):
  """段 9i: 試験が作ったファイルの時刻（流すたびに変わる）は「いま」の印にそろえ、決めた日付（写した日の決めた時計・試験が決めた日付）は残す。"""
  import datetime as dt
  n=dt.datetime(2026,12,19,23,34,5)
  self.assertEqual(golden.calm_now({'x':'2026/12/20 0:10:02'},now=dt.datetime(2026,12,20,0,12,0)),{'x':'<今>'},'時が 1 桁の字（0 時台）も印にする')
  v={'a':'2026/12/19 23:30:00','b':['2026-12-19T23:34:05'],'c':'2026-12-18T12:00:00','d':'2024-01-05 09:03:00','e':'2026-12-19 21:00:00','f':{'k':'2026-12-19T23:34:05.5 x'}}
  out=golden.calm_now(v,now=n)
  self.assertEqual((out['a'],out['b'],out['c'],out['d'],out['e']),('<今>',['<今>'],'2026-12-18T12:00:00','2024-01-05 09:03:00','2026-12-19 21:00:00'))
  self.assertEqual(out['f'],{'k':'<今>.5 x'},'秒までの字を印にする（小数の続きは残る）')
  self.assertEqual(golden.calm_now({'x':'2026-12-19 23:34:05'},now=n+dt.timedelta(hours=2)),{'x':'2026-12-19 23:34:05'},'窓（60 分）の外は残す')
  self.assertEqual(golden.calm_now({'x':'2026-12-19 23:34:05'},now=n+dt.timedelta(hours=2),minutes=180),{'x':'<今>'})

 def test_tree_state_is_about_names_and_contents(self):
  """段 9i: 入力の木の控えは、名前・中身・リンク先で変わり、作った時刻では変わらない（更新時刻を入れない道では、更新時刻でも変わらない）。"""
  import os,tempfile
  with tempfile.TemporaryDirectory() as tmp:
   a=Path(tmp)/'a';b=Path(tmp)/'b'
   for d in (a,b):
    (d/'sub').mkdir(parents=True);(d/'x.txt').write_text('abc',encoding='utf-8');(d/'sub'/'y.bin').write_bytes(b'\xff\x00')
   for d in (a,b):
    for f in ('x.txt','sub/y.bin'):os.utime(d/f,ns=(10**18,10**18))
   self.assertEqual(golden.tree_state(a),golden.tree_state(b))
   os.utime(b/'x.txt',ns=(2*10**18,2*10**18))
   self.assertNotEqual(golden.tree_state(a),golden.tree_state(b));self.assertEqual(golden.tree_state(a,mtime=False),golden.tree_state(b,mtime=False))
   (b/'x.txt').write_text('abd',encoding='utf-8')
   self.assertNotEqual(golden.tree_state(a,mtime=False),golden.tree_state(b,mtime=False))
   self.assertEqual(golden.tree_state(a,skip=('sub',)),[e for e in golden.tree_state(a) if not e[0].startswith('sub')])
   self.assertEqual(golden.tree_state(a,mtime=False)[0][:2],['sub','dir'])

 def test_windows_roots_nested_in_json_come_back_to_the_linux_key(self):
  """段 9i（Windows の CI で見つかった差の種類）: 入れ子の JSON（本文の中の本文）の中の Windows の置き場は、バックスラッシュが 8 重になる。
  <T> に直り、パスの区切りは / にそろい、入れ子の " の逃がし（\\\"）は壊さない。ntpath の形の置き場を、Linux の置き場と同じ鍵にそろえる。"""
  import json
  root='C:\\Users\\RUNNER~1\\AppData\\Local\\Temp\\tmpab'
  def make(r,sep,depth):
   out=[]
   for f in ('big.xlsx','files','files'+sep+'a.txt'):
    v={'code':'Excel.Workbook(File.Contents("%s"))'%(r+sep+'mpr_books'+sep+f).replace('"','""')}
    for _ in range(depth):v=json.dumps(v)
    out.append(v)
   return out
  for depth in (0,1,2,3):
   w=golden.tok({'x':make(root,'\\',depth)},root);l=golden.tok({'x':make('/tmp/tmpab','/',depth)},'/tmp/tmpab')
   self.assertNotIn('RUNNER',json.dumps(w),depth)
   self.assertEqual(golden._canon_tails(w),l,depth)

 def test_local_export_gets_python_only_through_golden(self):
  """段 9i: 持ち出しの JSON（local_export）を使う defaults 系 3 本は、Python の答えを `golden.answer` の道だけで取る（直に流す Python は live の中だけ）。"""
  src=(ROOT/'tests'/'test_rust_defaults.py').read_text(encoding='utf-8')
  body=src[src.index(' def local_export'):src.index(' def both(')]
  self.assertIn("golden.answer(type(self).__module__,'export'",body)
  live=body[body.index('def live():'):body.index('return golden.answer')]
  self.assertIn('subprocess.run(',live)
  self.assertNotIn('subprocess.run(',body.replace(live,''),'Python は live の中でだけ流す')
  for n in ('defaultsapply','defaultstick'):
   t=(ROOT/'tests'/f'test_rust_{n}.py').read_text(encoding='utf-8')
   self.assertIn('self.local_export(',t,n);self.assertNotIn('EXPORT',t.replace('A.EXPORT',''),n)

 def test_materials_have_a_recording_for_each_test(self):
  have={p.name[:-len('.json.gz')] for p in MATERIALS.glob('*.json.gz')}
  self.assertEqual(have,{f'test_rust_{n}' for n in MATS})
  for n in MATS:
   g=json.loads(gzip.decompress((MATERIALS/f'test_rust_{n}.json.gz').read_bytes()).decode('utf-8'))
   self.assertGreater(len(g),0,n)
   for k,v in g.items():
    self.assertRegex(k,r'^[0-9a-f]{64}$',n)
    if 'objs' in v:v={'local':v,'master':v}   # 設定の写し 1 つだけを置く材料（settings_init）
    self.assertEqual(set(v),{'local','master'},n)
    for side in ('local','master'):
     self.assertEqual(set(v[side]),{'objs','rows','seq','uv'},n)
     self.assertIn('app_settings',v[side]['rows'],n)

 def test_recordings_hold_no_environment_paths(self):
  """写しに、この PC・この作業フォルダー・この利用者に固有の文字（絶対パス・ホーム・一時フォルダー・利用者名・PC 名）が残っていない
  （残っていると、別の作業フォルダー・別の PC で試験を流したとき、写しとの差で必ず赤くなる）。OS に依らない: 固定の目印と、この環境の文字（JSON の書き方の違いも含む）を調べる。"""
  patterns=[r'/home/',r'/root/',r'/Users/(?!other/)',r'runneradmin|runnervm|RUNNER~1',r'\.claude',r'worktrees',r'agent-[0-9a-f]{6,}',r'/tmp/',r'/var/folders/']
  literals=[]
  for _,r in golden.env_roots():literals+=[r,r.replace('\\','\\\\'),r.replace('\\','/')]
  for who in (getpass.getuser(),socket.gethostname()):
   if len(who)>4 and who not in ('parity','nobody'):literals.append(who)
  pat=re.compile('|'.join(patterns+[re.escape(x) for x in literals if x]))
  files=golden.recordings()   # 段 9f: 材料の写しも
  self.assertGreater(len(files),30)
  for f in files:
   text=gzip.decompress(f.read_bytes()).decode('utf-8')
   m=pat.search(text)
   self.assertIsNone(m,f'{f.name} に環境に固有の文字が残っています: {text[max(0,m.start()-30):m.end()+30]!r}' if m else '')

 def test_windows_names_do_not_leak_into_keys_or_recordings(self):
  """Windows の道: 直すのはこの PC 自身の名前だけ（試験が仮に付けた名前は、写しの鍵にそのまま入る）。利用者名は印にして残し、読むときにいまの利用者に戻す。"""
  with mock.patch.object(golden,'NT',True),mock.patch.dict(golden.BASE_ENV,COMPUTERNAME='CIHOST1'),mock.patch.dict(os.environ,COMPUTERNAME='PCX'):
   self.assertEqual(golden.tok({'env':'PCX','host':'CIHOST1'}),{'env':'PCX','host':'vm'})
   with tempfile.TemporaryDirectory() as d,mock.patch.object(golden.getpass,'getuser',return_value='someone'):
    st,mod=Path(d)/'expected','test_rust_diag';k=(str(st),mod)
    self.addCleanup(lambda:[golden._STORES.pop(k,None),golden._DIRTY.discard(k)])
    v={'user':'someone','profile':'C:\\Users\\someone','other':'someoneelse'}
    with mock.patch.object(golden,'_STORES',{k:{'a':v}}),mock.patch.object(golden,'_DIRTY',{k}):golden.flush()
    text=gzip.decompress(golden.nt_path(mod,st).read_bytes()).decode('utf-8')
    self.assertEqual(json.loads(text)['a'],{'user':'<USER>','profile':'C:\\Users\\<USER>','other':'someoneelse'})
    golden.getpass.getuser.return_value='another'
    self.assertEqual(golden.load(mod,st)['a'],{'user':'another','profile':'C:\\Users\\another','other':'someoneelse'})

 def test_guard_catches_a_leaked_path(self):
  """見張りの目印そのものの確かめ（固定の見本）: 絶対パスの混ざった文字は目印に掛かる。"""
  for leak in ('/home/someone/x','C:\\Users\\someone','/tmp/tmpabcdef12/x','/a/.claude/worktrees/b'):
   self.assertTrue(re.search(r'/home/|/Users/|/tmp/|\.claude|worktrees',leak.replace('\\','/')),leak)

 def roundtrip(self,env,values):
  for v in values:
   t=golden.tok(v,env=env)
   dumped=json.dumps(t,ensure_ascii=False)
   for _,r in env:self.assertNotIn(r,dumped,'環境の置き場の文字が残っている')
   self.assertEqual(golden.untok(t,None,env=env),v,'記号から元に戻る')
   self.assertIn('<',dumped)

 def test_environment_paths_roundtrip_with_fixed_samples(self):
  """OS に依らない固定の見本: / の形の置き場も、\\ の形（Windows の D:\\a\\…）の置き場も、/ でも \\ でも書かれた答えから記号に直り、元に戻る。"""
  for root,parent in (('/home/u/proj/DataRelay','/home/u/proj'),('D:\\a\\DataRelay\\DataRelay','D:\\a\\DataRelay')):
   env=[('R',root),('P',parent)]
   fwd=root.replace('\\','/');back=root.replace('/','\\')
   self.roundtrip(env,[{'a':root},{'a':fwd+'/samples/rne','b':back+'\\samples\\rne'},{'c':[root,parent+'/outside'],'d':parent.replace('/','\\')+'\\outside'},
                       {'body':json.dumps({'p':back})}])   # 本文の入れ子（\\ が 4 つに見える形）

 def test_environment_paths_roundtrip_in_this_environment(self):
  """この OS の作業フォルダーそのままの書き方（Linux は /、Windows は D:\\a\\… の \\）でも、記号に直り・元に戻る。"""
  env=golden.env_roots();root,parent=str(ROOT),str(ROOT.parent)
  sep='\\' if '\\' in root else '/'
  self.roundtrip(env,[{'a':root},{'a':root+sep+'samples'+sep+'rne','b':parent+sep+'outside','c':[root]},{'body':json.dumps({'p':root})}])

 def test_recordings_are_not_huge(self):
  """段 9g: 写しの大きさの上限は、1 本ごと・置き場ごと・全部の合計の 3 つ（以前は答えの置き場の合計 2 MB だけで、1.85 MB まで来ていた）。
  1 本の上限は、飛び抜けて大きい 1 本〈rowaxis。約 0.74 MB。同じ形の答えを 4000 件並べた掃引で、gzip 前は約 14 MB〉が、ほかの本の余地を食わないための物。
  置き場ごとの上限は、答えの置き場が 3 MB（いま 1.85 MB。段 9 の残り 25 本ほどで 1 本 30〜100 KB 足す見込み）、M 言語と材料は 1 MB（いま 0.63 MB と 0.11 MB）。
  合計の上限 7 MB は、リポジトリが写しで肥えすぎないための最後の歯止め（tests/ は配る zip に入らない: test_zip_leaves_out_recordings）。"""
  caps={'expected':3*1024*1024,'golden_m':2*1024*1024,'materials':1024*1024,'expected_nt':3*1024*1024,'materials_nt':1024*1024}   # 段 9k: M 言語は mxlsx（約 0.66 MB。ブック 1 冊ごとの表の答え）が入って 1 MB を超えるので 2 MB に
  every=0
  for d,cap in caps.items():
   files=list((ROOT/'tests'/'parity'/d).glob('*.json.gz'))
   for f in files:self.assertLess(f.stat().st_size,1024*1024,f'{f.name} が大きすぎます（1 本は gzip で 1 MB まで）')
   total=sum(f.stat().st_size for f in files);every+=total
   self.assertLess(total,cap,f'{d} の写しの合計が大きすぎます（gzip で {cap//1024//1024} MB まで）')
  self.assertLess(every,7*1024*1024,'写しの合計が大きすぎます（gzip で 7 MB まで。Windows の写しを含む）')

 def test_zip_leaves_out_recordings(self):
  """写しは配る zip（git archive）に入らない: tests/ 全体と tests/parity が export-ignore の下にある。"""
  attrs=(ROOT/'.gitattributes').read_text(encoding='utf-8').splitlines()
  self.assertIn('/tests export-ignore',[x.strip() for x in attrs])

 def test_recordings_hold_no_new_dates_or_times(self):
  """段 9g: 写しに、日付らしい文字列・UNIX 秒らしい数が、控え（tests/parity/dates.json）に無い形で残っていない。
  写した日の今日が写しに混ざる（答えが実行した日で変わる）と、控えと数が合わなくなって赤くなる。取り直して変わるのが正しいときは `python tests/golden_dates.py --write`。"""
  import golden_dates as GD
  want=json.loads(GD.MANIFEST.read_text(encoding='utf-8'));got=GD.scan_all()
  bad=[]
  for f in sorted(set(want)|set(got)):
   a,b=want.get(f,{}),got.get(f,{})
   if a!=b:bad.append(f'{f}: '+', '.join(f'{k} 控え{a.get(k,0)}→写し{b.get(k,0)}' for k in sorted(set(a)|set(b)) if a.get(k,0)!=b.get(k,0))[:300])
  self.assertEqual(bad,[],'写しの日付・時刻の数が控えと違います（今日が混ざっていないか確かめ、正しければ控えを書き直す）')

 def test_date_guard_catches_today_mixed_into_a_recording(self):
  """変異（見張りそのものの確かめ）: 写しの本文に今日の日付〈どの書き方でも〉や今の UNIX 秒を混ぜると、数が増えて控えと合わなくなる。"""
  import datetime,time
  import golden_dates as GD
  d=datetime.date.today()
  forms=[d.strftime('%Y-%m-%d'),d.strftime('%Y/%m/%d'),d.strftime('%Y.%m.%d'),d.strftime('%Y%m%d'),d.strftime('%Y-%m-%dT09:05:07'),'"'+d.strftime('%Y-%m-%d')+' 15:56:18"']
  want=json.loads(GD.MANIFEST.read_text(encoding='utf-8'))
  name='expected/test_rust_parity'
  text=gzip.decompress((EXPECTED/'test_rust_parity.json.gz').read_bytes()).decode('utf-8')
  self.assertEqual(GD.scan(text),want[name],'混ぜる前は控えと同じ')
  for form in forms:
   self.assertNotEqual(GD.scan(text+' '+form),want[name],form)
  self.assertNotEqual(GD.scan(text+' %d'%int(time.time())),want[name],'今の UNIX 秒')
  self.assertNotEqual(GD.scan(text+' %.3f'%time.time()),want[name],'小数つきの UNIX 秒')
  # SHA-256 の鍵や id の一部の 8 桁は、日付に数えない（偽の赤を出さない）
  self.assertEqual(GD.scan('a'+d.strftime('%Y%m%d')+'b0'),{})
  self.assertEqual(GD.scan('0f'+d.strftime('%Y%m%d')),{})

 def test_recordings_hold_no_app_version_or_runtime_marks(self):
  """段 9f・9g: アプリの版（<V> に直す物）・Python の版・ライブラリの名前など、環境や版で変わる値が、写しに直書きされていない。"""
  import golden_dates  # noqa: F401
  v=golden.app_version()
  pat=re.compile(re.escape(v)+r'|(?<![0-9.])2\.[12]\d\d\.\d{1,2}(?![0-9.])|[Cc][Pp]ython[ /-]?3\.\d+|Python 3\.\d+\.\d+|python3\.\d+|glibc|GLIBC|manylinux|x86_64-linux|"win32"|"linux"|Windows-\d')
  files=golden.recordings()
  for f in files:
   text=gzip.decompress(f.read_bytes()).decode('utf-8')
   m=pat.search(text)
   self.assertIsNone(m,f'{f.name} に版・環境の文字が直書きされています: {text[max(0,m.start()-30):m.end()+30]!r}' if m else '')
   # zip（持ち出し・ブック）の答えは base64 なので、上の見方では中が見えない。ほどいて、いまの版が無いことを見る
   for b in re.findall(r'UEsDB[A-Za-z0-9+/]+=*',text):
    raw=io.BytesIO(base64.b64decode(b))
    if not zipfile.is_zipfile(raw):continue   # 試験がわざと壊した物
    with zipfile.ZipFile(raw) as z:
     for n in z.namelist():self.assertNotIn(v.encode(),z.read(n),f'{f.name} の zip の {n} に、いまの版が直書きされています（版を上げると写しが古くなる）')


class GoldenToolTest(unittest.TestCase):
 def test_file_sha_follows_content_not_the_file_form(self):
  """ファイルの中身の控え: 中身が同じなら同じ・違えば違う・無いファイルは空。SQLite は中身の SQL で控える（Python の版で変わるファイルの形に依らない）。"""
  import sqlite3
  d=self.store()
  (d/'a.csv').write_bytes(b'x');(d/'b.csv').write_bytes(b'x');(d/'c.csv').write_bytes(b'y')
  self.assertEqual(golden.file_sha(d/'a.csv'),golden.file_sha(d/'b.csv'));self.assertNotEqual(golden.file_sha(d/'a.csv'),golden.file_sha(d/'c.csv'))
  self.assertEqual(golden.file_sha(d/'none.csv'),'')
  shas=[]
  for n,v in (('1.sqlite3',1),('2.sqlite3',1),('3.sqlite3',2)):
   c=sqlite3.connect(str(d/n));c.execute('CREATE TABLE t(a)');c.execute('INSERT INTO t VALUES(?)',(v,));c.commit();c.close();shas.append(golden.file_sha(d/n))
  self.assertEqual(shas[0],shas[1]);self.assertNotEqual(shas[0],shas[2])

 def store(self):
  d=tempfile.TemporaryDirectory();self.addCleanup(d.cleanup);return Path(d.name)

 def test_round_trip_keeps_bytes_and_turns_tuples_into_lists(self):
  v={'a':(1,2),'b':b'\x00\xff','c':[(b'x',)]}
  self.assertEqual(golden.rt(v),{'a':[1,2],'b':b'\x00\xff','c':[[b'x']]})

 def test_temp_folder_is_replaced_and_restored(self):
  # OS に依らない書き方: 実在する一時フォルダーから作り、区切りは OS のまま（\\ でも / でも）、中の名前は / でつなぐ答えも直る
  t=self.store();other=self.store()
  native=str(t/'x');posix=t.as_posix()+'/x'
  self.assertEqual(golden.tok({'p':native,'q':[str(t)],'r':posix},t),{'p':'<T>'+native[len(str(t)):],'q':['<T>'],'r':'<T>/x'})
  back=golden.untok({'p':'<T>/x','q':['<T>']},other)
  fwd=str(other).replace('\\','/')
  self.assertEqual(back,{'p':fwd+'/x','q':[fwd]},'<T> は、いまの一時フォルダーの / 区切りの形に戻る（\\ だと入れ子の JSON で壊れるため）')

 def test_recording_is_used_without_running_python(self):
  st=self.store();p=golden.path_of('mod_x',st)
  p.write_bytes(gzip.compress(json.dumps({golden.key_of('tag',{'n':1},''):{'ans':1}}).encode('utf-8')))
  calls=[]
  got=golden.answer('mod_x','tag',{'n':1},None,lambda:calls.append(1) or {'ans':2},store=st)
  self.assertEqual((got,calls),({'ans':1},[]),'写しがあれば live（Python）は流さない')
  with self.assertRaises(AssertionError) as cm:golden.answer('mod_x','tag',{'n':2},None,lambda:{},store=st)
  self.assertIn('写し取った Python の答えがありません',str(cm.exception))

 def test_windows_recordings_are_used_only_for_the_os_bound_tests_on_windows(self):
  """OS で答えが違う試験（OS_BOUND）は、Windows では Windows の写しを使う（無ければ落ちる）。ほかの試験と Linux は、Linux の写しを使う。"""
  from unittest import mock
  if golden.RECORD:self.skipTest('写しを使う道だけの確かめ')
  st=self.store();mod='test_rust_mfiles';other='mod_free';lin=st/f'{mod}.json.gz';empty=gzip.compress(b'{}');nt=golden.nt_path(mod,st)
  lin.write_bytes(empty);nt.parent.mkdir();self.addCleanup(shutil.rmtree,nt.parent,True)
  with mock.patch.object(golden,'NT',True):
   self.assertEqual(golden.path_of(mod,st),nt)
   with self.assertRaisesRegex(AssertionError,'Windows の写しがありません'):golden.use_gold(mod,st)
   nt.write_bytes(empty);self.assertTrue(golden.use_gold(mod,st))
   self.assertEqual(golden.path_of(other,st),st/f'{other}.json.gz','OS に依らない試験は、写しを 1 つだけ持つ')
  with mock.patch.object(golden,'NT',False):self.assertEqual(golden.path_of(mod,st),lin)

 def test_every_os_bound_test_has_a_windows_recording(self):
  """OS_BOUND の試験は、Linux の写しがある置き場の全部に、Windows の写しも持つ（Windows の CI で初めて気づくことにならないように、どの OS でも確かめる）。"""
  st=[ROOT/'tests'/'parity'/x for x in ('expected','materials','golden_m')]
  self.assertEqual([str(golden.nt_path(m,d).relative_to(ROOT)) for m in sorted(golden.OS_BOUND) for d in st if (d/f'{m}.json.gz').exists() and not golden.nt_path(m,d).exists()],[])
  self.assertEqual([str(p.relative_to(ROOT)) for d in st for p in Path(str(d)+'_nt').glob('*.gz') if p.name.split('.')[0] not in golden.OS_BOUND],[],'使わない Windows の写し')

 def test_live_runs_when_there_is_no_recording(self):
  st=self.store();calls=[]
  got=golden.answer('mod_none','tag',{'n':1},None,lambda:calls.append(1) or {'ans':2},store=st)
  self.assertEqual((got,calls),({'ans':2},[1]),'写しの無い試験は、これまでどおり Python を流す')

 def test_directories_python_left_are_made_again(self):
  st=self.store();t=self.store()
  key=golden.key_of('tag',golden.tok({'n':1},t),'')
  golden.path_of('mod_d',st).write_bytes(gzip.compress(json.dumps({key:{'v':{'ok':True},'dirs':['local/backup']}}).encode('utf-8')))
  got=golden.answer('mod_d','tag',{'n':1},t,lambda:self.fail('流さない'),store=st,dirs=True)
  self.assertEqual(got,{'ok':True});self.assertTrue((t/'local'/'backup').is_dir())

 def test_app_version_is_a_mark_so_a_version_bump_keeps_the_recordings(self):
  """段 9f: 答えに入るアプリの版は <V> に直して写す（版を上げるたびに写しが古くならない）。明示した置き場（env）で直すときは、版には触れない。"""
  v=golden.app_version();self.assertRegex(v,r'^\d+\.\d+\.\d+$')
  t=golden.tok({'a':v,'b':f'{v}-web','c':[f'x {v} y']})
  self.assertEqual(t,{'a':'<V>','b':'<V>-web','c':['x <V> y']})
  self.assertEqual(golden.untok(t,None),{'a':v,'b':f'{v}-web','c':[f'x {v} y']})
  self.assertEqual(golden.tok({'a':v},env=[('R','/x')]),{'a':v})

 def test_fixed_now_is_for_the_recorded_road_only(self):
  """段 9g: 「いま」を決めた日時は、写しを使う道と写し取る道だけ。写しの無い試験は本物の今日のまま。"""
  st=self.store();golden.path_of('mod_n',st).write_bytes(gzip.compress(b'{}'))
  self.assertEqual(golden.now_env('mod_n',st),{'DATARELAY_FIXED_NOW':golden.FIXED_NOW})
  self.assertEqual(golden.now_env('tests.mod_n',st),{'DATARELAY_FIXED_NOW':golden.FIXED_NOW},'名前に tests. が付いていても同じ')
  self.assertEqual(golden.now_env('mod_none',st),{},'写しの無い試験は本物の今日')
  if not golden.RECORD:self.assertEqual(golden.py_env('mod_n',st),{},'写しを使うとき Python は起こさないので足さない')
  self.assertRegex(golden.FIXED_NOW,r'^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d$')

 def test_python_clock_is_fixed_by_the_recording_prelude(self):
  """写し取るとき Python に渡す置き場（tests/fixednow）: DATARELAY_FIXED_NOW があれば、datetime.now()・today()・utcnow()・date.today() がその日時になる。無ければ本物の今日。"""
  import subprocess
  code="import datetime as d;print(d.datetime.now().isoformat(),d.datetime.today().isoformat(),d.datetime.utcnow().isoformat(),d.date.today().isoformat(),d.datetime.now(d.timezone.utc).isoformat(),d.datetime.now().date())"
  env=dict(__import__('os').environ,PYTHONPATH=str(golden.FIXEDNOW_DIR),DATARELAY_FIXED_NOW='2028-02-29T23:59:58')
  r=subprocess.run([sys.executable,'-W','ignore','-c',code],env=env,capture_output=True,text=True,timeout=60);self.assertEqual(r.returncode,0,r.stderr)
  self.assertEqual(r.stdout.split(),['2028-02-29T23:59:58']*3+['2028-02-29','2028-02-29T23:59:58+00:00','2028-02-29'])
  env.pop('DATARELAY_FIXED_NOW')
  r=subprocess.run([sys.executable,'-c',code],env=env,capture_output=True,text=True,timeout=60);self.assertEqual(r.returncode,0,r.stderr)
  self.assertNotIn('2028-02-29T23:59:58',r.stdout,'環境の変数が無ければ、時計は本物')

 def test_today_dependent_tests_use_the_fixed_now(self):
  """答えに今日が効く 3 本〈相対期間を当てる〉は、Rust にも Python にも「いま」を決めて渡している（写しを使う道・写し取る道だけ）。"""
  for n in ('parity','splitpart','variantsperiod'):
   src=(ROOT/'tests'/f'test_rust_{n}.py').read_text(encoding='utf-8')
   self.assertIn('golden.now_env(',src,n);self.assertIn('golden.py_env(',src,n)

 def test_masks_for_the_recording_do_not_touch_windows_paths(self):
  """写し用の印（/Users/ → /<Users>/）は Linux だけ。Windows の生の値（C:\\Users\\…）には掛けない（#251 の Windows CI で test_dry が割れた）。"""
  import ntpath,test_rust_releasedir as RD
  from pathlib import PureWindowsPath
  win=str(PureWindowsPath('C:/Users/runneradmin/AppData/Local/Temp/tmpx/shared'))
  for form in (json.dumps(win),json.dumps(win.replace('\\','/'))):
   self.assertEqual(RD.mask_users(form,'win32'),form,'Windows では何も直さない')
  self.assertIn('/<Users>/',RD.mask_users('"/t/Users/me"','linux'),'Linux の写しには /Users/ を残さない')
  self.assertEqual(ntpath.normcase(win).count('\\users\\'),1)


if __name__=='__main__':unittest.main()
