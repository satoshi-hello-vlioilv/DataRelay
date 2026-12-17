"""並列ラインが同時に起きたとき、設定の手元の写しを整える手順（settings_init.rs）が「database is locked」で失敗しないか。

実機の記録（同時実行ライン 12）に、起動の瞬間 `SETTINGS_SCHEMA_FAILED（控えを退避して作り直します） database is locked` と
`SETTINGS_INIT_FAILED database is locked` が出ていた。ロックは「壊れている」ではないのに、写しを `.broken` へ取り上げて作り直す道へ
入っていた。ここでは本物の答え口（datarelay-core init-settings）を、同じ置き場へ複数のプロセスで一斉に起こして、次を数える。

  失敗の記録の行数（SETTINGS_SCHEMA_FAILED・SETTINGS_INIT_FAILED）／ 終了コードが 0 でないプロセスの数 ／ `.broken` の数 ／
  あらかじめ入れた設定値（印）が残っているか

評価の道具: 直す前は失敗の行数が 0 より大きくなる（繰り返しの回数を増やすほど見つけやすい）。直したあとは全部 0。
実行: python -m unittest tests.test_rust_settings_race -v
"""
import os,sqlite3,subprocess,sys,tempfile,time,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path.insert(0,str(ROOT/'tests'))
from test_rust_parity import core_exe,EXE  # noqa: E402
from test_rust_settings_init import env_for  # noqa: E402

PROCS=12      # 同時実行ラインの既定
ROUNDS=40     # 一斉に起こす回数（多いほど、直す前の失敗を見つけやすい）
MARK='race-mark'


def run_round(exe,env,n):
 """n 個の init-settings を同時に起こして、(終了コードの一覧, 標準エラーの一覧) を返す。"""
 ps=[subprocess.Popen([str(exe),'init-settings','--base',str(ROOT)],env=env,cwd=str(ROOT),stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True,encoding='utf-8') for _ in range(n)]
 out=[p.communicate() for p in ps]
 return [p.returncode for p in ps],[e for _,e in out]


class SettingsRaceTest(unittest.TestCase):
 @classmethod
 def setUpClass(cls):
  cls.exe=core_exe()
  if not cls.exe:raise AssertionError(f'Rust の答え口（desktop/target/debug/{EXE}）がありません。先に `cd desktop && cargo build --locked` を流してください')

 def setUp(self):
  self.tmp=tempfile.TemporaryDirectory();self.addCleanup(self.tmp.cleanup)
  self.side=Path(self.tmp.name).resolve()
  (self.side/'data'/'Config').mkdir(parents=True);(self.side/'local'/'cache').mkdir(parents=True)
  self.env=env_for(self.side)
  # 1つめだけで、マスター・写し・表を作る（実機は、起動済みの写しへ12本が来る）
  codes,errs=run_round(self.exe,self.env,1)
  self.assertEqual(codes,[0],errs)
  self.local=self.side/'local'/'cache'/'app_settings.sqlite3'
  c=sqlite3.connect(self.local)
  c.execute("INSERT OR REPLACE INTO app_settings VALUES('race_mark',?,'text','2026-01-01T00:00:00')",(MARK,))
  c.commit();c.close()
  # 実機の記録は、全員が `SETTINGS_PULL skip(local up-to-date)`（写しのほうが新しい）。取り込みの競合とは別に、錠だけを見るため、写しを新しくしておく
  later=time.time()+3600;os.utime(self.local,(later,later))

 def log_lines(self,needle):
  p=self.side/'local'/'logs'/'app.log'
  return [l for l in p.read_text(encoding='utf-8',errors='replace').splitlines() if needle in l] if p.is_file() else []

 def mark(self):
  c=sqlite3.connect(self.local)
  try:return c.execute("SELECT value FROM app_settings WHERE key='race_mark'").fetchone()
  finally:c.close()

 def test_parallel_start_never_fails_or_sets_aside_the_copy(self):
  bad=[]
  for i in range(ROUNDS):
   codes,errs=run_round(self.exe,self.env,PROCS)
   bad+=[(i,c,e.strip()[-200:]) for c,e in zip(codes,errs) if c!=0]
  failed=self.log_lines('SETTINGS_SCHEMA_FAILED')+self.log_lines('SETTINGS_INIT_FAILED')
  broken=sorted(f.name for f in self.local.parent.iterdir() if '.broken' in f.name)
  kinds=sorted({l.split('] ',2)[-1][:140] for l in failed})
  print(f'\n  失敗した起動={len(bad)}／{ROUNDS*PROCS} 失敗の記録の行={len(failed)} 退避された控え={len(broken)}'+''.join('\n    '+k for k in kinds))
  self.assertEqual(bad,[],'終了コードが 0 でない起動がある')
  self.assertEqual(failed,[],'失敗の記録が残っている')
  self.assertEqual(broken,[],'ロックを壊れ扱いにして控えを取り上げた')
  self.assertEqual(self.mark(),(MARK,),'あらかじめ入れた設定値が消えた')


if __name__=='__main__':unittest.main()
