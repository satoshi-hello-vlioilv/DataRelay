"""段 9f: 試験の材料（設定の写し）を写し取った中身から置く道具（tests/materials.py）と、写し取った材料（tests/parity/materials）の確かめ。

見張るもの:
- 設定の写しの中身の控え（表・索引・行〈型つき〉・sqlite_sequence・user_version）は、置き直すと同じ中身に戻る（標準の sqlite3 だけで組み立てる）
- 写しがあれば Python を起こさずに材料・Python の答え・Python が動いたあとの写しを置く／写しが無ければ（Windows・記録時を含む）これまでどおり生の Python を流す
- 置いた設定の写しは、手元の写しの持ち主の記録（app_settings.master.txt）と、手元・マスターの更新時刻が Python の書き戻しと同じ形
- 写し取った材料は、いまの Python（app.py）が同じ頼みで作る物と同じ中身（Linux。古くなった写しの見張り）
- 写し取った材料の表の形は、Rust（datarelay-core init-settings）が作る表の形と同じ（Python を介さずに作れる土台が同じこと）
実行: python -m unittest tests.test_golden_materials -v
"""
import contextlib,gzip,json,os,sqlite3,subprocess,sys,tempfile,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path.insert(0,str(ROOT/'tests'))
import golden  # noqa: E402
import materials  # noqa: E402
from test_rust_config import MAKE,full_cfg  # noqa: E402
from test_rust_paths import ref_python  # noqa: E402
from test_rust_parity import core_exe  # noqa: E402

LINUX=golden.USE!='live'   # 段 9h: 写しを使う道（OS を問わない）。生の Python の道（DATARELAY_GOLDEN_USE=live）では写しを使わないので飛ばす


class FakeCase:
 """道具が使う口だけ持つ見本（t・paths・env）。"""
 def __init__(self,t):self.t=Path(t)
 def paths(self,name):
  d=self.t/name
  return d/'local'/'cache'/'app_settings.sqlite3',d/'data'/'Config'/'app_settings.sqlite3'
 def env(self,name):return dict(os.environ)


def gz(obj):
 return gzip.compress(json.dumps(golden._enc(obj),ensure_ascii=False).encode('utf-8'))   # 写しの形（bytes は印つきの文字）


def sample_db(p):
 with contextlib.closing(sqlite3.connect(str(p))) as c:
  c.execute('CREATE TABLE a(id INTEGER PRIMARY KEY AUTOINCREMENT,t TEXT,r REAL,b BLOB,n INTEGER)')
  c.execute('CREATE INDEX a_t ON a(t)')
  c.execute('CREATE TABLE schema_info(key TEXT PRIMARY KEY,value TEXT)')
  c.executemany('INSERT INTO a(t,r,b,n) VALUES(?,?,?,?)',[('あ',2.5,b'\x00\xff',None),('',1e16,b'',7),(None,-0.5,None,-3)])
  c.execute('DELETE FROM a WHERE id=2')
  c.execute("INSERT INTO schema_info VALUES('settings_revision','3')")
  c.execute('PRAGMA user_version=5')
  c.commit()


class MaterialsToolTest(unittest.TestCase):
 def store(self):
  d=tempfile.TemporaryDirectory();self.addCleanup(d.cleanup);return Path(d.name)

 def test_dump_restore_round_trip(self):
  d=self.store();sample_db(d/'s.sqlite3')
  a=golden.rt(materials.dump_db(d/'s.sqlite3'))
  materials.restore_db(a,d/'r.sqlite3')
  b=golden.rt(materials.dump_db(d/'r.sqlite3'))
  self.assertEqual(a,b,'置き直すと同じ中身')
  self.assertEqual(a['uv'],5);self.assertEqual(a['seq'],[['a',3]],'欠けた id のあとの番号も残る')
  self.assertEqual([r[2:] for r in a['rows']['a']],[[2.5,b'\x00\xff',None],[-0.5,None,-3]])
  with contextlib.closing(sqlite3.connect(str(d/'r.sqlite3'))) as c:
   self.assertEqual(c.execute('PRAGMA quick_check').fetchone()[0],'ok')
   self.assertEqual(c.execute("SELECT name FROM sqlite_master WHERE type='index' AND name='a_t'").fetchone()[0],'a_t')
   c.execute("INSERT INTO a(t) VALUES('x')");self.assertEqual(c.execute('SELECT MAX(id) FROM a').fetchone()[0],4,'AUTOINCREMENT の続きから振る')
  self.assertIsNone(materials.dump_db(d/'none.sqlite3'))

 def test_files_are_not_kept_only_contents(self):
  """写しに残すのは中身の控え（JSON）で、SQLite のファイルそのものではない（ファイルのバイトは SQLite の版で変わる）。"""
  d=self.store();sample_db(d/'s.sqlite3')
  v=materials.dump_db(d/'s.sqlite3')
  self.assertEqual(set(v),{'objs','rows','seq','uv'});json.dumps(golden._enc(v))

 def case(self,store,calls):
  """gold_py を、見本の頼みで流す。写しの置き場を差し替える。"""
  t=self.store();tc=FakeCase(t)
  def live(code,name,stdin,*args):
   calls.append(name)
   local,master=tc.paths(name);local.parent.mkdir(parents=True,exist_ok=True);master.parent.mkdir(parents=True,exist_ok=True)
   sample_db(local);sample_db(master);return [{'status':200}]
  return tc,live

 def test_gold_is_used_without_python_and_live_runs_without_gold(self):
  if not LINUX:self.skipTest('生の Python の道では写した材料を使わない')
  mats=self.store();exp=self.store();calls=[]
  tc,live=self.case(mats,calls)
  tc.__class__.__module__='test_rust_fake_x'
  spec={'cfg':{'jobs':[]},'sql':[]}
  # 写しが無い: 生の Python（live）を流す
  r=materials.gold_py(tc,MAKE,'m1',json.dumps(spec),(),True,live,mats=mats,exp=exp)
  self.assertEqual(calls,['m1']);self.assertTrue(Path(r['local']).is_file())
  # 写しを作る（記録）
  golden.path_of('test_rust_fake_x',mats).write_bytes(gz({golden.key_of('mat',spec,''):{'local':materials.dump_db(Path(r['local'])),'master':materials.dump_db(Path(r['master']))}}))
  calls.clear()
  r2=materials.gold_py(tc,MAKE,'m2',json.dumps(spec),(),True,live,mats=mats,exp=exp)
  self.assertEqual(calls,[],'写しがあれば Python は起こさない')
  local,master=tc.paths('m2')
  self.assertEqual(golden.rt(materials.dump_db(local)),golden.rt(materials.dump_db(master)))
  self.assertEqual(local.with_name('app_settings.master.txt').read_text(encoding='utf-8'),os.path.normcase(os.path.abspath(str(master))),'手元の写しの持ち主の記録')
  self.assertEqual(os.stat(master).st_mtime_ns,os.stat(local).st_mtime_ns,'更新時刻は Python の書き戻しと同じ（同じ）')
  self.assertEqual(r2,{'local':str(local),'master':str(master)})
  # 頼みが違う（写しに無い）と、取り直しを促して落ちる
  with self.assertRaises(AssertionError) as cm:materials.gold_py(tc,MAKE,'m3',json.dumps({'cfg':{'jobs':[1]},'sql':[]}),(),True,live,mats=mats,exp=exp)
  self.assertIn('写し取った Python の答えがありません',str(cm.exception))

 def test_python_answers_and_post_state_come_from_the_recording(self):
  if not LINUX:self.skipTest('生の Python の道では写した答えを使わない')
  mats=self.store();exp=self.store();calls=[]
  tc,live=self.case(mats,calls)
  tc.__class__.__module__='test_rust_fake_y'
  tc.paths('p')[0].parent.mkdir(parents=True);tc.paths('p')[1].parent.mkdir(parents=True)
  sample_db(tc.paths('p')[0]);sample_db(tc.paths('p')[1])
  post=materials.pair_of(tc,'p')
  case={'code':__import__('hashlib').sha256('ASK'.encode('utf-8')).hexdigest()[:16],'stdin':'[]','args':[],'state':materials.state_of(tc,'p')}
  after=golden.rt(post);after['local']['rows']['schema_info']=[['settings_revision','9']]
  golden.path_of('test_rust_fake_y',exp).write_bytes(gz({golden.key_of('py',golden.tok(case,tc.t),''):{'v':[{'status':201}],'post':after}}))
  out=materials.gold_py(tc,'ASK','p','[]',(),False,live,mats=mats,exp=exp)
  self.assertEqual((out,calls),([{'status':201}],[]),'答えは写しから・Python は起こさない')
  with contextlib.closing(sqlite3.connect(str(tc.paths('p')[0]))) as c:
   self.assertEqual(c.execute("SELECT value FROM schema_info WHERE key='settings_revision'").fetchone()[0],'9','Python が動いたあとの写しも置く')

 def test_state_key_follows_content_and_ignores_the_path_fingerprint(self):
  t=self.store();tc=FakeCase(t)
  for n in ('a','b'):
   local,master=tc.paths(n);local.parent.mkdir(parents=True);master.parent.mkdir(parents=True);sample_db(local);sample_db(master)
  d=t/'a'/'local'/'runtime'/'split_baseline'/'x_0123456789abcdef';d.mkdir(parents=True);(d/'axes.json').write_text(json.dumps({'p':str(t/'a')}),encoding='utf-8')
  d=t/'b'/'local'/'runtime'/'split_baseline'/'x_fedcba9876543210';d.mkdir(parents=True);(d/'axes.json').write_text(json.dumps({'p':str(t/'a')}),encoding='utf-8')
  fa=materials.state_of(tc,'a')['files'];fb=materials.state_of(tc,'b')['files']
  self.assertEqual(fa[0][0],'local/runtime/split_baseline/x_<h16>/axes.json');self.assertEqual(fa[0][0],fb[0][0],'名前の指紋は、道が違えば変わるので印にする')
  self.assertEqual(fa,fb,'中身の中の一時フォルダーの名前は直す')

 def test_zip_is_kept_by_members_not_by_bytes(self):
  import zipfile
  t=self.store();tc=FakeCase(t);(t/'in_a').mkdir();(t/'in_b').mkdir()
  for n,ts in (('in_a',(2020,1,1,0,0,0)),('in_b',(2021,6,1,3,4,5))):
   with zipfile.ZipFile(t/n/'x.xlsx','w') as z:z.writestr(zipfile.ZipInfo('a.xml',ts),'<x/>')
  tc.gold_dirs=('in_',)
  tc.paths('z')[0].parent.mkdir(parents=True);tc.paths('z')[1].parent.mkdir(parents=True);sample_db(tc.paths('z')[0]);sample_db(tc.paths('z')[1])
  inputs=materials.state_of(tc,'z')['inputs']
  self.assertEqual(inputs[0][1],inputs[1][1],'zip の中の時刻は流すたびに変わるので数えない')


@unittest.skipUnless(LINUX,'生の Python の道では写した材料を使わない')
class RecordedMaterialsTest(unittest.TestCase):
 @classmethod
 def setUpClass(cls):
  cls.tmp=tempfile.TemporaryDirectory();cls.t=Path(cls.tmp.name).resolve()

 @classmethod
 def tearDownClass(cls):cls.tmp.cleanup()

 def live_dump(self,spec):
  """いまの Python（app.py）が、取り直しと同じ手順（時刻・id を固定）で作る設定の写しの中身。"""
  d=self.t/'live';env=dict(os.environ,DATARELAY_NO_BOOT='1',PYTHONIOENCODING='utf-8',NAVI_LOCAL_ROOT=str(d/'local'),NAVI_DATA_ROOT=str(d/'data'),
                           NAVI_CONFIG_DIR=str(d/'data'/'Config'),NAVI_SECRET_FILE=str(d/'s.json'))
  r=subprocess.run([ref_python(),'-c',materials.frozen(MAKE,True,'make'),str(ROOT)],input=json.dumps(spec,ensure_ascii=False),env=env,cwd=str(ROOT),capture_output=True,text=True,encoding='utf-8',timeout=300)
  if r.returncode:self.skipTest('この Python では app.py を読み込めません（flask など）: '+r.stderr[-200:])
  return golden.rt({'local':materials.dump_db(d/'local'/'cache'/'app_settings.sqlite3'),'master':materials.dump_db(d/'data'/'Config'/'app_settings.sqlite3')})

 def test_recorded_material_is_what_python_makes_today(self):
  """写し取った材料（基本の設定）が、いまの Python が同じ手順で作る物と同じ中身。app.py・既定の雛形を直したのに取り直していなければ、ここで赤くなる。"""
  spec={'cfg':full_cfg(''),'sql':[]}
  rec=golden.answer('test_rust_navidiag','mat',spec,None,lambda:self.fail('写しがあるはず'),store=materials.MATERIALS,force=True)
  self.assertEqual(rec,self.live_dump(spec))

 def test_the_built_fake_dll_does_not_change_the_key(self):
  """組み立てた偽の DLL は、組み立てるたびにバイトが変わる。鍵には印だけを入れる（ほかの PC・CI の写しと合わなくなる）。小さい作り物は中身で見分ける。"""
  d=self.t/'dll';d.mkdir();f=d/'SymNaviA.dll'
  def key(b):f.write_bytes(b);return materials._others(d,self.t)
  self.assertEqual(key(b'\x7fELF'+b'a'*200_000),key(b'\x7fELF'+b'b'*200_000));self.assertNotEqual(key(b'MZ1'),key(b'MZ2'))

 def test_recorded_schema_has_the_tables_rust_makes(self):
  """Rust（datarelay-core init-settings）が作る設定の写しと、表・列の名前が同じ（写しは Python を介さず、標準の sqlite3 で組み立てた物が Rust の読む形と同じ）。"""
  exe=core_exe()
  if not exe:self.skipTest('datarelay-core がありません')
  d=self.t/'rust'
  env=dict(os.environ,NAVI_LOCAL_ROOT=str(d/'local'),NAVI_DATA_ROOT=str(d/'data'),NAVI_CONFIG_DIR=str(d/'data'/'Config'),NAVI_SECRET_FILE=str(d/'s.json'))
  r=subprocess.run([str(exe),'init-settings','--base',str(ROOT)],env=env,cwd=str(ROOT),capture_output=True,text=True,encoding='utf-8',timeout=120)
  self.assertEqual(r.returncode,0,r.stderr[-500:])
  rec=golden.answer('test_rust_navidiag','mat',{'cfg':full_cfg(''),'sql':[]},None,lambda:self.fail('写しがあるはず'),store=materials.MATERIALS,force=True)
  materials.restore_db(rec['local'],self.t/'rec.sqlite3')
  def shape(p):
   with contextlib.closing(sqlite3.connect(str(p))) as c:
    return {t:[(r[1],r[2]) for r in c.execute(f'PRAGMA table_info("{t}")')] for (t,) in c.execute("SELECT name FROM sqlite_master WHERE type='table' AND name!='sqlite_sequence' ORDER BY name")}
  self.assertEqual(shape(self.t/'rec.sqlite3'),shape(d/'local'/'cache'/'app_settings.sqlite3'))


if __name__=='__main__':unittest.main()
