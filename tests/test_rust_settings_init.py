"""設定の手元の写しを使える形にそろえる手順が、Python（app.init_settings_db）と Rust（settings_init.rs）で同じ結果になるか（2.54.0〜）。

同じ初めの状態（置き場のファイル一式）を2つ作り、片方へ Python、もう片方へ Rust の手順を流して、できた写し・マスターの表の形と中身
（時刻の列は除く）・控えのファイルの名前・持ち主の記録を比べる。評価の道具: 初めの状態を増やすほど、食い違いを見つけやすい。
実行: python -m unittest tests.test_rust_settings_init -v
"""
import json,os,shutil,sqlite3,subprocess,sys,tempfile,time,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path.insert(0,str(ROOT/'tests'))
import golden,materials  # noqa: E402
from test_rust_parity import core_exe,EXE  # noqa: E402

PY="import sys;sys.path[:0]=[sys.argv[1],sys.argv[1]+'/lib'];import app;app.migrate_legacy_settings()"

def env_for(d):
 return dict(os.environ,NAVI_LOCAL_ROOT=str(d/'local'),NAVI_DATA_ROOT=str(d/'data'),NAVI_CONFIG_DIR=str(d/'data'/'Config'),
             NAVI_SECRET_FILE=str(d/'local'/'s.json'),DATARELAY_NO_BOOT='1',PYTHONIOENCODING='utf-8',USERNAME='parity')

def good_db(path,rev=None,settings=None,markers=(),extra=None):
 """Python 自身に作らせた、いまの形の写し。版・設定値・移行済みの印を足す。"""
 def live():
  with tempfile.TemporaryDirectory() as t:
   t=Path(t);e=dict(env_for(t),**golden.py_env(__name__))
   subprocess.run([sys.executable,'-c',PY,str(ROOT)],env=e,cwd=str(ROOT),check=True,capture_output=True)
   return materials.dump_db(t/'local'/'cache'/'app_settings.sqlite3')
 materials.restore_db(golden.answer(__name__,'good',{},None,live,store=materials.MATERIALS,salt=PY),path)
 c=sqlite3.connect(path)
 if rev is not None:c.execute("INSERT OR REPLACE INTO schema_info VALUES('settings_revision',?)",(str(rev),))
 for m in markers:c.execute("INSERT OR REPLACE INTO schema_info VALUES(?, '1')",(m,))
 if settings is not None:
  v=json.dumps(settings,ensure_ascii=False) if isinstance(settings,(dict,list)) else str(settings)
  c.execute("INSERT OR REPLACE INTO app_settings VALUES('settings',?,?,'2026-01-01T00:00:00')",(v,'json' if isinstance(settings,(dict,list)) else 'text'))
 if extra:extra(c)
 c.commit();c.close()

def old_form(path):
 """列がまだ少ない古い形（jobs 13列・text_layouts に parse_json 無し・split_plans に mode 無し）。"""
 c=sqlite3.connect(path)
 c.executescript("""
 CREATE TABLE app_settings (key TEXT PRIMARY KEY,value TEXT NOT NULL,value_type TEXT NOT NULL DEFAULT 'text',updated_at TEXT NOT NULL);
 CREATE TABLE jobs (id TEXT PRIMARY KEY,display_order INTEGER NOT NULL DEFAULT 0,enabled INTEGER NOT NULL DEFAULT 1,name TEXT NOT NULL,rne TEXT NOT NULL,rne_path TEXT NOT NULL,output_folder TEXT NOT NULL,output_format TEXT NOT NULL,output_file TEXT NOT NULL,table_name TEXT NOT NULL,sheet_name TEXT NOT NULL,read_type TEXT NOT NULL,updated_at TEXT NOT NULL);
 CREATE TABLE text_layouts (id TEXT PRIMARY KEY,display_order INTEGER NOT NULL DEFAULT 0,name TEXT NOT NULL,description TEXT NOT NULL DEFAULT '',encoding TEXT NOT NULL DEFAULT 'cp932',unit TEXT NOT NULL DEFAULT 'byte',trim TEXT NOT NULL DEFAULT 'both',skip_head INTEGER NOT NULL DEFAULT 0,skip_tail INTEGER NOT NULL DEFAULT 0,skip_blank INTEGER NOT NULL DEFAULT 1,header_row INTEGER NOT NULL DEFAULT 0,columns_json TEXT NOT NULL DEFAULT '[]',sample_path TEXT NOT NULL DEFAULT '',updated_at TEXT NOT NULL);
 CREATE TABLE split_plans (rne_key TEXT NOT NULL,parts INTEGER NOT NULL,rne_path TEXT NOT NULL DEFAULT '',rne_mtime_ns TEXT NOT NULL DEFAULT '',rne_size INTEGER NOT NULL DEFAULT 0,columns_json TEXT NOT NULL,plan_json TEXT NOT NULL,keys_json TEXT NOT NULL,anchors_json TEXT NOT NULL DEFAULT '[]',observed_speedup REAL,rows INTEGER,cols INTEGER,source TEXT NOT NULL DEFAULT '',proven_at TEXT NOT NULL,PRIMARY KEY(rne_key,parts));
 CREATE TABLE rne_columns (rne_key TEXT PRIMARY KEY,rne_path TEXT NOT NULL,rne_mtime_ns TEXT NOT NULL DEFAULT '',rne_size INTEGER NOT NULL DEFAULT 0,columns_json TEXT NOT NULL,column_count INTEGER NOT NULL DEFAULT 0,row_count INTEGER,source TEXT NOT NULL DEFAULT '',job_id TEXT NOT NULL DEFAULT '',job_name TEXT NOT NULL DEFAULT '',captured_at TEXT NOT NULL);
 CREATE TABLE schema_info (key TEXT PRIMARY KEY,value TEXT NOT NULL);
 INSERT INTO split_plans VALUES('k',2,'p','1',5,'[]','{}','[]','[]',1.5,10,3,'s','2026-01-01');
 INSERT INTO jobs VALUES('j1',0,1,'n','r','rp','of','xlsx','f','t','s','rt','2026-01-01');
 INSERT INTO app_settings VALUES('settings','{"api_parallel_lines": 6, "api_parallel_max_lines": 8, "名前": "あ"}','json','2026-01-01');
 """)
 c.commit();c.close()

def dump(side,root):
 """写し・マスターの中身と、置き場に残ったファイルの名前。時刻の列と置き場の絶対パスは除く。"""
 out={}
 for label,p in (('local',side/'local'/'cache'/'app_settings.sqlite3'),('master',side/'data'/'Config'/'app_settings.sqlite3')):
  if not p.is_file():out[label]=None;continue
  try:
   c=sqlite3.connect(p);c.execute('SELECT count(*) FROM sqlite_master').fetchone()
  except sqlite3.DatabaseError:
   out[label]={'壊れたまま':p.stat().st_size};continue
  d={}
  for name,sql in c.execute("SELECT name,sql FROM sqlite_master WHERE type IN ('table','index') AND name NOT LIKE 'sqlite_%' ORDER BY name"):
   if name in golden.ADDED_TABLES:continue
   info=[list(r[1:]) for r in c.execute(f'PRAGMA table_info({name})')]
   cols=[r[1] for r in c.execute(f'PRAGMA table_info({name})')]
   rows=[]
   if sql and sql.startswith('CREATE TABLE'):
    for r in c.execute(f'SELECT * FROM "{name}" ORDER BY 1,2'):
     rows.append([ '<時刻>' if cols[i] in ('updated_at','proven_at') else v for i,v in enumerate(r)])
   d[name]={'sql':sql,'info':info,'rows':rows}
  out[label]=d;c.close()
 files=[]
 for base in (side/'local'/'cache',side/'data'/'Config',side/'data'):
  if base.is_dir():files+=sorted(f.relative_to(side).as_posix() for f in base.iterdir() if f.is_file() and not f.name.endswith('.tmp'))
 out['files']=files
 own=side/'local'/'cache'/'app_settings.master.txt'
 out['owner']=own.read_text(encoding='utf-8').replace('\\','/').lower().replace(side.as_posix().lower(),'<side>') if own.is_file() else None   # Windows は normcase で小文字・区切りを揃える
 return out


def setting(x,label='local'):
 return next(r[1] for r in x[label]['app_settings']['rows'] if r[0]=='settings')


class SettingsInitParityTest(unittest.TestCase):
 @classmethod
 def setUpClass(cls):
  cls.exe=core_exe()
  if not cls.exe:raise AssertionError(f'Rust の答え口（desktop/target/debug/{EXE}）がありません。先に `cd desktop && cargo build --locked` を流してください')
  cls.tmp=tempfile.TemporaryDirectory();cls.t=Path(cls.tmp.name).resolve()

 @classmethod
 def tearDownClass(cls):cls.tmp.cleanup()

 def scenario(self,name,build):
  """build(side) が初めの状態を作る。同じ状態を2つへ写し、Python と Rust を流して比べる。"""
  src=self.t/name/'src';(src/'data'/'Config').mkdir(parents=True);(src/'local'/'cache').mkdir(parents=True)
  build(src)
  a=self.t/name/'py';b=self.t/name/'rs'
  shutil.copytree(src,a);shutil.copytree(src,b)
  def live():
   r=subprocess.run([sys.executable,'-c',PY,str(ROOT)],env=env_for(a),cwd=str(ROOT),capture_output=True,text=True,encoding='utf-8')
   self.assertEqual(r.returncode,0,r.stderr[-1500:])
   return dump(a,ROOT)
  # Python がそろえたあとの形は写しから引く（段 9l）。鍵は、初めの状態のファイルの名前と中身（写しは表の中身）
  x=golden.answer(__name__,'init',{'name':name,'files':[[p.relative_to(src).as_posix(),golden.file_sha(p)] for p in sorted(src.rglob('*'),key=lambda q:q.relative_to(src).parts) if p.is_file()]},self.t,live,salt=PY)
  r=subprocess.run([str(self.exe),'init-settings','--base',str(ROOT)],env=env_for(b),cwd=str(ROOT),capture_output=True,text=True,encoding='utf-8')
  self.assertEqual(r.returncode,0,r.stderr[-1500:])
  y=dump(b,ROOT)
  self.assertEqual(x,y,name)
  return x

 def test_nothing_at_all(self):
  x=self.scenario('empty',lambda s:None)
  self.assertIsNotNone(x['master'],'マスターが無ければ、できた写しから作る')

 def test_template(self):
  self.scenario('template',lambda s:good_db(s/'data'/'Config'/'app_settings.template.sqlite3',settings={'api_parallel_lines':6}))

 def test_old_layout(self):
  self.scenario('old',lambda s:good_db(s/'data'/'app_settings.sqlite3',rev=3,settings={'a':1}))

 def test_master_only(self):
  self.scenario('master_only',lambda s:good_db(s/'data'/'Config'/'app_settings.sqlite3',rev=5,settings={'a':1}))

 def test_master_newer_and_older(self):
  def newer(s):good_db(s/'data'/'Config'/'app_settings.sqlite3',rev=5,settings={'m':1});good_db(s/'local'/'cache'/'app_settings.sqlite3',rev=3,settings={'l':1})
  def older(s):good_db(s/'data'/'Config'/'app_settings.sqlite3',rev=2,settings={'m':1});good_db(s/'local'/'cache'/'app_settings.sqlite3',rev=7,settings={'l':1})
  x=self.scenario('newer',newer);self.assertEqual(setting(x),'{"m": 1}')
  x=self.scenario('older',older);self.assertEqual(setting(x),'{"l": 1}')

 def test_no_revision_uses_mtime(self):
  def build(s):
   m=s/'data'/'Config'/'app_settings.sqlite3';l=s/'local'/'cache'/'app_settings.sqlite3'
   good_db(m,settings={'m':1});good_db(l,settings={'l':1})
   now=time.time();os.utime(l,(now-1000,now-1000));os.utime(m,(now,now))
  x=self.scenario('mtime',build);self.assertEqual(setting(x),'{"m": 1}')

 def test_foreign_cache(self):
  def build(s):
   good_db(s/'data'/'Config'/'app_settings.sqlite3',rev=1,settings={'m':1});good_db(s/'local'/'cache'/'app_settings.sqlite3',rev=9,settings={'l':1})
   (s/'local'/'cache'/'app_settings.master.txt').write_text('/somewhere/else/app_settings.sqlite3',encoding='utf-8')
  x=self.scenario('foreign',build);self.assertTrue(any('other.bak' in f for f in x['files']))

 def test_broken_files(self):
  def local(s):good_db(s/'data'/'Config'/'app_settings.sqlite3',rev=1,settings={'m':1});(s/'local'/'cache'/'app_settings.sqlite3').write_bytes(b'not a database'*50)
  def master(s):good_db(s/'local'/'cache'/'app_settings.sqlite3',rev=1,settings={'l':1});(s/'data'/'Config'/'app_settings.sqlite3').write_bytes(b'broken'*40)
  def empty_master(s):good_db(s/'local'/'cache'/'app_settings.sqlite3',rev=1,settings={'l':1});(s/'data'/'Config'/'app_settings.sqlite3').write_bytes(b'')
  x=self.scenario('broken_local',local);self.assertTrue(any('broken' in f for f in x['files']))
  self.scenario('broken_master',master);self.scenario('empty_master',empty_master)

 def test_old_schema_and_migrations(self):
  def build(s):
   old_form(s/'local'/'cache'/'app_settings.sqlite3')
  x=self.scenario('old_schema',build)
  self.assertIn('mode',[r[0] for r in x['local']['split_plans']['info']])
  self.assertEqual(json.loads(setting(x))['api_parallel_lines'],12)
  self.assertEqual(json.loads(setting(x))['api_parallel_max_lines'],24)

 def test_migration_variants(self):
  M=('migrated_parallel_lines_12','migrated_parallel_max_lines_24')
  cases={'lines6':{'api_parallel_lines':6},'lines6f':{'api_parallel_lines':6.0},'linesT':{'api_parallel_lines':True},'lines7':{'api_parallel_lines':7},
         'max8':{'api_parallel_max_lines':8},'max0':{'api_parallel_max_lines':0},'max30':{'api_parallel_max_lines':30},'maxS':{'api_parallel_max_lines':'8'},
         'maxBad':{'api_parallel_max_lines':'x'},'maxList':{'api_parallel_max_lines':[1]},'maxNone':{'api_parallel_max_lines':None},'maxFloat':{'api_parallel_max_lines':8.9},
         'empty':{},'jp':{'名前':'あ','api_parallel_lines':6}}
  for k,v in cases.items():
   self.scenario('mig_'+k,lambda s,v=v:good_db(s/'local'/'cache'/'app_settings.sqlite3',rev=1,settings=v))
  # 移行済みの印があれば、触らない
  self.scenario('mig_done',lambda s:good_db(s/'local'/'cache'/'app_settings.sqlite3',rev=1,settings={'api_parallel_lines':6,'api_parallel_max_lines':8},markers=M))
  self.scenario('mig_half',lambda s:good_db(s/'local'/'cache'/'app_settings.sqlite3',rev=1,settings={'api_parallel_lines':6,'api_parallel_max_lines':8},markers=M[:1]))
  # 設定が辞書でない値 → 移行は失敗として記録され、何も変えない
  self.scenario('mig_text',lambda s:good_db(s/'local'/'cache'/'app_settings.sqlite3',rev=1,settings='plain text'))
  self.scenario('mig_list',lambda s:good_db(s/'local'/'cache'/'app_settings.sqlite3',rev=1,settings=[1,2]))

 def test_legacy_config_json(self):
  """古い config.json（設定を SQLite へ移す前の版）は、設定が空のときだけ取り込み、控え（config.migrated.json）を残して消す。"""
  cfg={'jobs':[{'id':'a','name':'日次','rne':'x.RNE'}],'backup_folder':'D:\\控え','api_parallel_lines':6}
  def empty(s):good_db(s/'local'/'cache'/'app_settings.sqlite3',rev=1,extra=lambda c:c.execute('DELETE FROM app_settings'))   # 雛形には設定が入っているので、空の写しを用意する
  def legacy(s):empty(s);(s/'data'/'config.json').write_text(json.dumps(cfg,ensure_ascii=False),encoding='utf-8')
  x=self.scenario('legacy',legacy)
  self.assertTrue(any(f.endswith('config.migrated.json') for f in x['files']))
  self.assertFalse(any(f.endswith('/config.json') for f in x['files']))
  # 設定がすでにあれば、取り込まない（config.json はそのまま）
  def has(s):good_db(s/'local'/'cache'/'app_settings.sqlite3',rev=1,settings={'a':1});(s/'data'/'config.json').write_text('{"jobs":[]}',encoding='utf-8')
  x=self.scenario('legacy_skip',has);self.assertTrue(any(f.endswith('/config.json') for f in x['files']))
  # 控えがすでにあれば、上書きしない
  def kept(s):legacy(s);(s/'data'/'config.migrated.json').write_text('{"old":1}',encoding='utf-8')
  self.scenario('legacy_kept',kept)
