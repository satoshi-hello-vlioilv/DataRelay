"""段 9g: 写しの中の「日付らしい文字列」の控え（今日が写しに混ざっていないかの見張り）。

答えに「いま」が入る試験は、写す日の今日が写しに残ると、別の日に流したとき割れる。そこで次の 2 つをしている:
- 写しを使う道・写し取る道では、Rust・Python とも「いま」を決めた日時（tests/golden.py の FIXED_NOW）にそろえる。
- 全写しファイルの中の日付らしい文字列（2026-12-18・2026/12/18・2026.12.18・20261218。年は 2000〜2099）と UNIX 秒らしい数（10 桁）を数え、`tests/parity/dates.json` に控える。
  写しに控えと違う日付が入ったら（今日が混ざったら）、tests/test_golden_expected.py の見張りが赤くなる。
  取り直して日付が変わるのが正しいときは、`python tests/golden_dates.py --write` で控えを書き直し、差分を読む。
"""
import gzip,json,re,sys
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
PARITY=ROOT/'tests'/'parity'
MANIFEST=PARITY/'dates.json'
DIRS=('expected','golden_m','materials','expected_nt','golden_m_nt','materials_nt')
# 時刻の数（UNIX 秒。10 桁で 15〜19 億台。小数点以下は数えない）も、日付と同じに控える（流した時刻が写しに残っていないかを見る）
EPOCH=re.compile(r'(?<![0-9A-Za-z.])(1[5-9]\d{8})(?:\.\d+)?(?![0-9])')
# 英数字に続く並び（SHA-256 の鍵や id の一部）は日付に数えない。8 桁の並びは、月日として成り立つ物だけ
PAT=re.compile(r'(?<![0-9A-Za-z])(20\d\d)([-/.]?)(0[1-9]|1[0-2])\2(0[1-9]|[12]\d|3[01])(?![0-9])')


def scan(text):
 """文字の中の日付らしい文字列を、{'2026-12-18': 回数} で返す（書き方の違いは YYYY-MM-DD に直して数える）。"""
 out={}
 for m in PAT.finditer(text):
  k=f'{m.group(1)}-{m.group(3)}-{m.group(4)}'
  out[k]=out.get(k,0)+1
 for m in EPOCH.finditer(text):
  k='epoch:'+m.group(1)
  out[k]=out.get(k,0)+1
 return out


def scan_all():
 """tests/parity の全写し（.json.gz）の日付の控え: {'expected/test_rust_x': {日付: 回数}}。日付の無い写しは含めない。"""
 out={}
 for d in DIRS:
  for p in sorted((PARITY/d).glob('*.json.gz')):
   s=scan(gzip.decompress(p.read_bytes()).decode('utf-8'))
   if s:out[f'{d}/{p.name[:-len(".json.gz")]}']=dict(sorted(s.items()))
 return out


def write():
 MANIFEST.write_text(json.dumps(scan_all(),ensure_ascii=False,indent=0,sort_keys=True,separators=(',',':'))+'\n',encoding='utf-8')


if __name__=='__main__':
 if '--write' in sys.argv:write();print('wrote',MANIFEST)
 else:print(json.dumps(scan_all(),ensure_ascii=False)[:2000])
