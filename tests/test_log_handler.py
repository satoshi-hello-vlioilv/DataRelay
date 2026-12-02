"""ログの書き方（2.46.0）: 書くたびに開いて閉じる（lib/navi_log.AppendHandler）。

開いたままだと、窓（Rust）がログの付け替え・空にする・行の削除をするとき、Python が掴んでいるせいで Windows が断る。
確かめること: ①書いていない間はファイルを掴んでいない（付け替えられ、そのあとも書ける）
②並列のプロセスが長い行を同時に書いても、行が混ざらない・欠けない ③改行は OS の改行。
実行: python -m unittest tests.test_log_handler -v
"""
import os,subprocess,sys,tempfile,unittest
from pathlib import Path

LIB=str(Path(__file__).resolve().parent.parent/'lib')
WRITER=r'''
import sys
sys.path.insert(0,sys.argv[1])
import navi_log
log=navi_log.setup(sys.argv[2]);tag=sys.argv[3]
for i in range(int(sys.argv[4])):log.info('%s-%04d %s',tag,i,'あ'*int(sys.argv[5]))
'''


def fresh(test,d):
 """この試験の間だけ、共有のロガー（navi_log）を一時の置き場へ向ける。終わったら、元のハンドラー・置き場へ戻す
 （戻さないと、置き場が消えたあとに別の試験が書いて、書き込みの失敗が出る）。"""
 sys.path.insert(0,LIB)
 import navi_log
 saved=(list(navi_log.log.handlers),navi_log.LOCAL_LOGS,navi_log.LOG_PATH,navi_log.log_dedup)
 def restore():
  navi_log.log.handlers[:]=saved[0];navi_log.LOCAL_LOGS,navi_log.LOG_PATH,navi_log.log_dedup=saved[1:]
 test.addCleanup(restore)
 navi_log.log.handlers[:]=[]
 return navi_log,navi_log.setup(d)


class AppendHandlerTest(unittest.TestCase):
 def test_file_is_not_held_between_writes(self):
  with tempfile.TemporaryDirectory() as d:
   navi_log,log=fresh(self,d);p=Path(d)/'app.log'
   log.info('一行目')
   if os.path.isdir('/proc/self/fd'):
    held=[x for x in os.listdir('/proc/self/fd') if os.path.realpath(f'/proc/self/fd/{x}')==str(p.resolve())]
    self.assertEqual(held,[],'書いたあとは app.log を掴んでいない')
   os.replace(p,Path(d)/'app.1.log')       # Windows では、掴んでいれば PermissionError になる
   log.info('二行目')
   self.assertIn('二行目',p.read_text(encoding='utf-8'));self.assertIn('一行目',(Path(d)/'app.1.log').read_text(encoding='utf-8'))
   p.write_text('',encoding='utf-8');log.info('三行目')   # 空にした直後も、その先頭から書ける
   self.assertEqual(len(p.read_text(encoding='utf-8').splitlines()),1)

 def test_newline_is_the_os_newline(self):
  with tempfile.TemporaryDirectory() as d:
   navi_log,log=fresh(self,d)
   log.info('甲\n乙 \\n そのまま')
   raw=(Path(d)/'app.log').read_bytes()
   self.assertTrue(raw.endswith(os.linesep.encode()))
   self.assertEqual(raw.count(os.linesep.encode()),2,'本文の改行も、その OS の改行で書く')
   self.assertIn('\\n そのまま'.encode(),raw,'バックスラッシュと n の2文字は、そのまま残す')

 def test_parallel_processes_do_not_mix_lines(self):
  with tempfile.TemporaryDirectory() as d:
   n,width,procs=300,3000,4        # 1行が 9KB 超（バッファーの大きさを越える）
   ps=[subprocess.Popen([sys.executable,'-c',WRITER,LIB,d,f'P{k}',str(n),str(width)]) for k in range(procs)]
   for p in ps:self.assertEqual(p.wait(),0)
   lines=(Path(d)/'app.log').read_text(encoding='utf-8').splitlines()
   self.assertEqual(len(lines),n*procs,'行が欠けていない')
   for line in lines:self.assertTrue(line.endswith('あ'*width) and ' P' in line,line[:80])
   for k in range(procs):self.assertEqual(sum(f'] P{k}-' in x for x in lines),n)


if __name__=='__main__':unittest.main()
