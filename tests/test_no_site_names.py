"""公開するリポジトリに、職場の共有サーバーの名前が載っていないか。

2.228.0 で、既定値・見本・文書に残っていた共有サーバーの名前を外した。名前そのものをここに書くと意味が無いので、形で見張る:
UNC（\\\\名前\\…）の名前のうち、英字 3 つ以上で始まり数字を含む物（機器の番号が付いた、実在の名前の形）を拒む。
見本には server・srv・fileserver のような、数字の無い名前を使う。圧縮した写し（.gz）と設定のひな形（SQLite）の中も見る。
"""
import gzip,re,sqlite3,subprocess,unittest
from contextlib import closing
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
# \ の数は、JSON や文字列の書き方の入れ子で 2・4・8…と増える。前が場所の続き（C:\ や名前）なら UNC ではない
UNC=re.compile(rb'(?<![\w\\:.*)%\]-])\\{2,}([A-Za-z]{3}[A-Za-z0-9_-]*)(?=\\)')
# 写しの中の置き場の印（tests/golden.py の <T>・<R>・<P> と、Windows の書き方を残した <T~0N2>）。続く \ は、その場所の続き
MARK=re.compile(rb'<[TRP](?:w2?)?(?:~\w+)?>(?=\\)')
SKIP={'.dll','.accdb','.ico','.png','.webp','.exe'}


def site_names(b):
 # uff09 のような物は、JSON の文字の書き方（\\uff09）で、名前ではない。半角カナ・置き換えの字（uffXX）は、後ろに英数字が続くこともある
 return sorted({m.decode() for m in UNC.findall(MARK.sub(b'.',b)) if re.search(rb'\d',m) and not re.match(rb'u[0-9a-f]{4}$|uff[0-9a-f]{2}',m)})


def text_of(p):
 """見張る中身。写し（.gz）はほどき、設定のひな形（SQLite）は値を 1 つずつ書き出す（生のバイトでは、前の列の字と詰めて並び、切れ目が分からない）。"""
 if p.suffix=='.gz':return gzip.decompress(p.read_bytes())
 if p.suffix=='.sqlite3':
  with closing(sqlite3.connect(f'{p.resolve().as_uri()}?mode=ro&immutable=1',uri=True)) as c:return '\n'.join(c.iterdump()).encode('utf-8')
 return p.read_bytes()


class NoSiteNamesTest(unittest.TestCase):
 def test_the_pattern_finds_real_looking_names(self):
  bs='\\'
  for n in (2,4,8):self.assertEqual(site_names(f'"{bs*n}abcfile02x{bs*(n//2)}Dir"'.encode()),['abcfile02x'])
  self.assertEqual(site_names(f'<v>{bs*2}abcfile02x{bs}Dir</v>'.encode()),['abcfile02x'],'写しの印でない < > の後ろは見張る')
  for ok in (r'<T~0N2>\\shared2\\v',r'<T>\\conf_cp932\\py',r'\\server\share','C:'+bs*2+'NAVIAP'+bs*2+'dllVC14x64'+bs*2+'a',r'.\\rne2\\x',r'\\srv\d0',r'\\uff71-2026\\n'):self.assertEqual(site_names(ok.encode()),[],ok)

 def test_no_tracked_file_holds_a_site_name(self):
  r=subprocess.run(['git','ls-files','-z'],cwd=ROOT,capture_output=True)
  if r.returncode:self.skipTest('git の作業フォルダーではない')
  bad=[]
  for f in filter(None,r.stdout.decode('utf-8').split('\0')):
   p=ROOT/f
   if p.suffix.lower() in SKIP or not p.is_file():continue
   bad+=[f'{f}: {n}' for n in site_names(text_of(p))]
  self.assertEqual(bad,[],'共有サーバーの名前らしい字があります。見本なら \\\\server\\share のような、数字の無い名前にする')
