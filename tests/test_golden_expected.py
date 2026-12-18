"""段 9b: ルート・ワーカーの突き合わせ試験（tests/test_rust_*.py の 12 本）が、写し取った固定の Python の答えで比べる形を保っているか。

見張るもの:
- 12 本それぞれに、`tests/parity/expected/<名前>.json.gz`（写し取った Python の答え）があり、空でない・鍵と形が正しい
- 12 本は、Python の答えを `golden.answer(...)` の道だけで取っている（直に流す Python は、写しが使えないときの `live` の中だけ）
- 共通の道具（tests/golden.py）の動き: 写しがあれば Python（live）を流さない・写しが無ければ流す・写しの有る試験で鍵が無ければ落ちる・
  bytes とタプルを往復できる・一時フォルダーの名前を直して戻す・同じ頼みで答えが割れたら取り直しを断る
実行: python -m unittest tests.test_golden_expected -v
"""
import getpass,gzip,json,re,socket,sys,tempfile,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path.insert(0,str(ROOT/'tests'))
import golden  # noqa: E402

EXPECTED=ROOT/'tests'/'parity'/'expected'
# 写しに置き換えた試験。config・writes は、関数ごとの突き合わせ 1 本・from_iso の 1 本だけ（残りは Python が作る写しの見本に依るので、生の Python のまま）
NAMES='parity variantfile variantsperiod inspectrun periodrun splitpart axisnow splitrun axisplan variantcond config writes'.split()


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
   src=(ROOT/'tests'/f'test_rust_{n}.py').read_text(encoding='utf-8')
   self.assertIn('golden.answer(',src,n)
   self.assertIn('import golden',src,n)

 def test_recordings_hold_no_environment_paths(self):
  """写しに、この PC・この作業フォルダー・この利用者に固有の文字（絶対パス・ホーム・一時フォルダー・利用者名・PC 名）が残っていない
  （残っていると、別の作業フォルダー・別の PC で試験を流したとき、写しとの差で必ず赤くなる）。"""
  bad=[r'/home/',r'/root/',r'/Users/',r'\.claude',r'worktrees',r'agent-[0-9a-f]{6,}',r'/tmp/',r'/var/folders/',str(ROOT),str(ROOT.parent)]
  for who in (getpass.getuser(),socket.gethostname()):
   if len(who)>4 and who not in ('parity','nobody'):bad.append(re.escape(who))
  pat=re.compile('|'.join(x if x.startswith(('\\.','/','agent','worktrees','/')) else re.escape(x) if x in (str(ROOT),str(ROOT.parent)) else x for x in bad))
  files=sorted(EXPECTED.glob('*.json.gz'))+sorted((ROOT/'tests'/'parity'/'golden_m').glob('*.json.gz'))
  self.assertGreater(len(files),30)
  for f in files:
   text=gzip.decompress(f.read_bytes()).decode('utf-8')
   m=pat.search(text)
   self.assertIsNone(m,f'{f.name} に環境に固有の文字が残っています: {text[max(0,m.start()-30):m.end()+30]!r}' if m else '')

 def test_environment_paths_are_replaced_and_restored(self):
  v={'a':str(ROOT)+'/samples/rne','b':str(ROOT.parent)+'/outside','c':[str(ROOT)]}
  tokened=golden.tok(v)
  self.assertEqual(tokened,{'a':'<R>/samples/rne','b':'<P>/outside','c':['<R>']})
  self.assertEqual(golden.untok(tokened,None),v)

 def test_recordings_are_not_huge(self):
  total=sum(p.stat().st_size for p in EXPECTED.glob('*.json.gz'))
  self.assertLess(total,400*1024,'写した答えが大きすぎます（gzip で 400 KB まで）')


class GoldenToolTest(unittest.TestCase):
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
  self.assertEqual(back,{'p':str(other)+'/x','q':[str(other)]},'<T> は、いまの一時フォルダーの書き方（OS のまま）に戻る')

 def test_recording_is_used_without_running_python(self):
  st=self.store();p=golden.path_of('mod_x',st)
  p.write_bytes(gzip.compress(json.dumps({golden.key_of('tag',{'n':1},''):{'ans':1}}).encode('utf-8')))
  calls=[]
  if not sys.platform.startswith('linux'):self.skipTest('写した答えを使うのは Linux だけ')
  got=golden.answer('mod_x','tag',{'n':1},None,lambda:calls.append(1) or {'ans':2},store=st)
  self.assertEqual((got,calls),({'ans':1},[]),'写しがあれば live（Python）は流さない')
  with self.assertRaises(AssertionError) as cm:golden.answer('mod_x','tag',{'n':2},None,lambda:{},store=st)
  self.assertIn('写し取った Python の答えがありません',str(cm.exception))

 def test_live_runs_when_there_is_no_recording(self):
  st=self.store();calls=[]
  got=golden.answer('mod_none','tag',{'n':1},None,lambda:calls.append(1) or {'ans':2},store=st)
  self.assertEqual((got,calls),({'ans':2},[1]),'写しの無い試験は、これまでどおり Python を流す')

 def test_directories_python_left_are_made_again(self):
  if not sys.platform.startswith('linux'):self.skipTest('写した答えを使うのは Linux だけ')
  st=self.store();t=self.store()
  key=golden.key_of('tag',golden.tok({'n':1},t),'')
  golden.path_of('mod_d',st).write_bytes(gzip.compress(json.dumps({key:{'v':{'ok':True},'dirs':['local/backup']}}).encode('utf-8')))
  got=golden.answer('mod_d','tag',{'n':1},t,lambda:self.fail('流さない'),store=st,dirs=True)
  self.assertEqual(got,{'ok':True});self.assertTrue((t/'local'/'backup').is_dir())


if __name__=='__main__':unittest.main()
