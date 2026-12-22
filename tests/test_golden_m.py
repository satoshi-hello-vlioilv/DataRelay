"""段 9a・9d: M 言語の突き合わせ試験（tests/test_rust_m*.py の 20 本＋mlib）が、Python を流さずに、写し取った固定の答えで比べる形を保っているか。

見張るもの:
- 20 本それぞれに、`tests/parity/golden_m/<名前>.json.gz`（写し取った Python の答え）があり、空でない・形が正しい
- 20 本の試験ファイルは、Python の部品（lib の navi_*）を読み込まず、Python を起こさない（`both`・`check` を meval から借りるだけ）
- 写した答えを使う道（meval の `both`）は、取り直す印（DATARELAY_GOLDEN=record）が無く、写した答えがある試験では Python を起こさない
実行: python -m unittest tests.test_golden_m -v
"""
import gzip,json,re,sys,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
GOLD=ROOT/'tests'/'parity'/'golden_m'
# meval は、取り直す道具（PY）を持つので別に数える。mlib（段 9d）は、名前の一覧の突き合わせだけ tests/parity/expected の写しで比べ、関数の答えは meval の `both` を借りる

NAMES='mbinary mbuild mcalendar mclock mconvert mcsvjson mdatefmt mdatetext mignorecase mlist mmisc mnumfmt mrecord mtable mtemporal mtext mtypes munavailable mvalues meval mlib'.split()
NAMES+=['mfiles','mxlsx']   # 段 9i: 実ファイルの木を読む式（鍵に入力の木の控えを入れる。tests/test_rust_meval.py の gold_roots）   # 段 9k: mxlsx（ブックは要素の中身で鍵に入れる。gold_tree）


class GoldenMTest(unittest.TestCase):
 def test_every_replaced_test_has_a_recording(self):
  for n in NAMES:
   p=GOLD/f'test_rust_{n}.json.gz'
   self.assertTrue(p.exists(),f'{p.name} がありません')
   g=json.loads(gzip.decompress(p.read_bytes()).decode('utf-8'))
   self.assertGreater(len(g),0,p.name)
   for k,v in g.items():
    self.assertRegex(k,r'^[0-9a-f]{64}$',p.name)
    self.assertIsInstance(v,list,p.name)
    for r in v:self.assertIsInstance(r,dict,p.name)

 def test_no_recording_without_a_test(self):
  have={p.name[:-len('.json.gz')] for p in GOLD.glob('*.json.gz')}
  self.assertEqual(have,{f'test_rust_{n}' for n in NAMES})

 def test_replaced_tests_do_not_load_python_parts(self):
  for n in NAMES:
   if n in ('meval','mlib'):continue
   src=(ROOT/'tests'/f'test_rust_{n}.py').read_text(encoding='utf-8')
   self.assertNotRegex(src,r'(?m)^\s*(import|from)\s+navi_',f'{n}: Python の部品を読み込んでいる')
   self.assertNotIn('ref_python',src,n)
   if n=='mxlsx':self.assertNotIn('sys.executable',src,n)   # LibreOffice（soffice）を起こす 1 本がある。Python は起こさない
   else:self.assertNotIn('subprocess',src,n)

 def test_python_is_started_only_when_recording(self):
  src=(ROOT/'tests'/'test_rust_meval.py').read_text(encoding='utf-8')
  # Python を起こす所（PY を -c で渡す所）は 1 か所で、取り直す道（RECORD）か、写した答えが無い試験の中だけ
  hits=[m.start() for m in re.finditer(r"subprocess\.run\(\[self\.py,'-c',PY",src)]
  self.assertEqual(len(hits),1)
  before=src[:hits[0]]
  self.assertIn('if not _use_gold(mod):',before.split('\n')[-3])   # 写した答えを使えないときだけ
  self.assertIn('cls.py=ref_python() if not _use_gold(',src)
  # 写した答えは、段 9h から OS を問わず使う（口は DATARELAY_GOLDEN_USE。仕組みは 9b で tests/golden.py に寄せた）
  self.assertIn("DATARELAY_GOLDEN_USE",(ROOT/'tests'/'golden.py').read_text(encoding='utf-8'))
  self.assertIn('golden.use_gold(mod,GOLDEN_DIR)',src)


if __name__=='__main__':unittest.main()
