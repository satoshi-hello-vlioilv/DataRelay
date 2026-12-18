"""casefold（desktop/core/src/casefold.rs。表は desktop/tools/gen_casefold.py の生成物）が、Python の str.casefold() と全部の字で同じか。

Unicode の全部の字（サロゲートを除く）を 1 字ずつと、前後に字を付けた文・複数字に広がる字（ß・ﬁ・ΐ など）の並びを、Rust と Python で畳んで比べる。
表を作った Python の版（Unicode 15.0）と、基準の Python の版がずれると割れる（遅れた版で作り直す要の合図）。
実行: python -m unittest tests.test_rust_casefold -v
"""
import json,subprocess,sys,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path.insert(0,str(ROOT/'tests'))
import golden  # noqa: E402
from test_rust_parity import core_exe,EXE  # noqa: E402
from test_rust_paths import ref_python  # noqa: E402


class CasefoldTest(unittest.TestCase):
 @classmethod
 def setUpClass(cls):
  cls.exe=core_exe()
  if not cls.exe:raise AssertionError(f'Rust の答え口（desktop/target/debug/{EXE}）がありません')
  cls.py=ref_python()

 def rust(self,texts):
  r=subprocess.run([str(self.exe),'call'],input=json.dumps({'fn':'casefold','args':{'texts':texts}},ensure_ascii=False)+'\n',capture_output=True,text=True,encoding='utf-8',timeout=600)
  self.assertEqual(r.returncode,0,r.stderr[-2000:])
  a=json.loads(r.stdout.strip().split('\n')[-1]);self.assertTrue(a['ok'],a);return a['result']

 def test_every_character(self):
  cps=[c for c in range(0x110000) if not 0xD800<=c<0xE000]
  texts=[chr(c) for c in cps]
  got=self.rust(texts)
  # 段 9d: Python の str.casefold() の答えは、写し取った固定の値（Python 3.12）で比べる。写すのは、畳むと字が変わる字だけ（約 1,500 字。ほかは同じ字のまま）。
  # 写しが使えないとき（Windows・取り直し）だけ、生の Python で畳む
  changed=golden.answer(__name__,'every_character',{'range':'0..0x110000 から サロゲートを除く'},None,lambda:{str(c):chr(c).casefold() for c in cps if chr(c).casefold()!=chr(c)})
  bad=[(hex(c),changed.get(str(c),chr(c)),g) for c,g in zip(cps,got) if g!=changed.get(str(c),chr(c))]
  self.assertEqual(bad[:10],[],f'{len(bad)} 字が違う')
  self.assertGreater(len(changed),1000,'畳むと変わる字の表が小さすぎる（写しが壊れている）')

 def test_sequences(self):
  seeds=['ß','ẞ','ﬁ','ﬃ','ΐ','ΰ','ǰ','ŉ','İ','ı','ς','σ','Σ','ᾈ','ᾼ','ῼ','ﬅ','ﬆ','ᲀ','ꭰ','Ꭰ','Ａ','ａ','ǅ','ǈ','ǋ','ǲ','Å','K','Ω','µ','μ','ẛ','ſ','A','z','1',' ','日','😀','é','é']
  texts=['']+seeds+[a+b for a in seeds for b in seeds]+['Straße STRASSE strasse','ΣΑΣ σας','İstanbul ISTANBUL','ǅ ǆ Ǆ']
  got=self.rust(texts)
  want=golden.answer(__name__,'sequences',{'texts':texts},None,lambda:[t.casefold() for t in texts])
  self.assertEqual(got,want)


if __name__=='__main__':unittest.main()
