"""ワーカーの既定（2.176.0〜）が Rust であること、python と書けば Python へ戻ること、ACCESS だけは別（既定は Python）であることを見張る。

種類ごとの環境変数 DATARELAY_*_WORKER（job・split・local・diag・query）は、未指定なら Rust のワーカー、`python` と書いた PC だけ Python のワーカー（逃げ道）。
選び方は desktop/core/src/worker.rs の `rust_chosen` 1 つだけが持つ（読む場所が散らばると、既定を替えるたびに取りこぼす）。ここでは次を確かめる:

- 5 つの switch の名前を、`rust_chosen("…")`・`rust_worker_exe("…")` の引数以外の形（`env::var("…") == "rust"` など）で読む所が、Rust の本体にも app.py にも無い
  （変異: わざと生の読み方を足した見本では、この見張りが必ず「ある」と言う）
- 分割の 1 片を起こす app.split_worker_command は、窓の実行ファイルがあれば既定で Rust、python と書けば Python（test_rust_splitpart と同じ入口で、ここでは環境を外した状態を明示）
- ACCESS（DATARELAY_ACCDB）は、既定が Rust（2.197.0〜。Python が居ない形でも書けるように）。`python` と書いた PC だけ Python（逃げ道。実機の ACE では未確認）
- 実機チェック（jikki.rs）の切り替えは、種類ごとに rust / python を明示し、ACCESS も rust / python を明示する
実行: python -m unittest tests.test_worker_default -v
"""
import os,re,sys,tempfile,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
CORE=ROOT/'desktop'/'core'/'src'
SWITCHES=('DATARELAY_JOB_WORKER','DATARELAY_SPLIT_WORKER','DATARELAY_LOCAL_WORKER','DATARELAY_DIAG_WORKER','DATARELAY_QUERY_WORKER')

def raw_reads(text,names=SWITCHES):
 """switch の名前が、選び方の関数（rust_chosen・rust_worker_exe）へ渡す引数としてではなく、生で書かれている行。コメント・文字列の説明は数えない。"""
 found=[]
 for n,line in enumerate(text.splitlines(),1):
  code=line.split('//')[0] if '//' in line.split('"')[0] else line   # 行頭がコメントの行は除く（簡易）
  if line.lstrip().startswith(('//','///','//!','#','"""')):continue
  for name in names:
   for m in re.finditer(re.escape(name),code):
    before=code[:m.start()]
    if re.search(r'(rust_chosen|rust_worker_exe)\(\s*"$',before):continue   # 正しい入口への引数
    if re.search(r'(^|[\s\[,(])$',before) and re.search(r'^[\s,\]]*$|^"',code[m.end():]) and before.rstrip().endswith('"') and ('const' in code or code.strip().startswith('"')):continue   # 名前の一覧（WORKER_SWITCHES・jikki の一覧）
    found.append((n,name,line.strip()))
 return found

class NoRawReadTest(unittest.TestCase):
 def test_mutation_is_caught(self):
  """見張りが生きているか: 生の読み方の見本では必ず見つける。"""
  bad='if std::env::var("DATARELAY_JOB_WORKER").as_deref() != Ok("rust") { return None; }'
  self.assertTrue(raw_reads(bad),'生の読み方を見逃した')
  good='if !crate::worker::rust_chosen("DATARELAY_JOB_WORKER") { return None; }'
  self.assertFalse(raw_reads(good),'正しい入口を誤って咎めた')
  py="os.environ.get('DATARELAY_SPLIT_WORKER')=='rust'"
  self.assertTrue(raw_reads(py))

 def test_core_has_no_raw_read(self):
  for f in sorted(CORE.glob('*.rs')):
   if f.name=='worker.rs':continue   # 選び方の本体と、名前の一覧は、ここだけが持つ
   hit=raw_reads(f.read_text(encoding='utf-8'))
   self.assertEqual(hit,[],f'{f.name}: switch を生で読んでいる（worker::rust_chosen を使う）')

 def test_worker_rs_defines_the_default(self):
  src=(CORE/'worker.rs').read_text(encoding='utf-8')
  self.assertIn('pub fn rust_chosen(name: &str) -> bool',src)
  self.assertIn('!std::env::var(name).is_ok_and(|v| v.trim().eq_ignore_ascii_case("python"))',src,'既定は Rust。python と書いた時だけ Python')
  for name in SWITCHES:self.assertIn(f'"{name}"',src,'種類ごとの switch は WORKER_SWITCHES に 1 度だけ書く')
  main=(ROOT/'desktop'/'src'/'main.rs').read_text(encoding='utf-8')
  self.assertIn('WORKER_DEFAULTS',main,'起動のとき、いまの担当を app.log に残す')

 def test_app_py_has_no_raw_read_either(self):
  src=(ROOT/'app.py').read_text(encoding='utf-8')
  self.assertNotIn("DATARELAY_SPLIT_WORKER')=='rust'",src)
  self.assertIn("os.environ.get('DATARELAY_SPLIT_WORKER','').strip().lower()!='python'",src)

class SplitCommandTest(unittest.TestCase):
 def setUp(self):
  import app
  self.app=app
  self.exe=Path(tempfile.mkdtemp())/'DataRelay.exe';self.exe.write_bytes(b'x')
  self.old=dict(os.environ)
  for k in ('DATARELAY_EXE',)+SWITCHES:os.environ.pop(k,None)   # 試験の共通の固定（tests/__init__.py）を外し、製品の既定で確かめる
 def tearDown(self):
  os.environ.clear();os.environ.update(self.old)
 def cmd(self,**env):
  os.environ.update(env)
  return self.app.split_worker_command({'split_part':{'out_csv':'a'},'job':{'name':'x'}},Path('p.json'))
 def test_default_is_rust(self):
  self.assertEqual(self.cmd(DATARELAY_EXE=str(self.exe)),[str(self.exe),'--navi-worker','p.json'])
 def test_python_is_the_way_back(self):
  self.assertEqual(self.cmd(DATARELAY_EXE=str(self.exe),DATARELAY_SPLIT_WORKER='python')[0],sys.executable)

class JikkiAndAccessTest(unittest.TestCase):
 def test_accdb_is_rust_unless_python(self):
  src=(CORE/'accdb.rs').read_text(encoding='utf-8')
  self.assertIn('!std::env::var("DATARELAY_ACCDB").is_ok_and(|v| v.trim().eq_ignore_ascii_case("python"))',src,'ACCESS は python と書いた PC だけ Python（既定は Rust）')
 def test_jikki_switches_each_kind_explicitly(self):
  src=(CORE/'jikki.rs').read_text(encoding='utf-8')
  self.assertIn('std::env::set_var(k, if rust { "rust" } else { "python" })',src,'Python の側は python と明示する（未指定だと Rust になってしまうため）')
  self.assertIn('std::env::set_var("DATARELAY_ACCDB", if rust { "rust" } else { "python" })',src,'ACCESS も Python の側は python と明示する（未指定は Rust になるため）')

if __name__=='__main__':unittest.main()
