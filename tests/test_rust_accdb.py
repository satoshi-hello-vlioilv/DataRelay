"""ACCESS（.accdb）出力まわりの、手元（Windows の外）でも確かめられる部分。

  ・GET /api/output-capabilities … 形式の並びと、SQLite・CSV・TXT の ok、空のひな形が置いていないときの accdb（使えない）。
    ひな形があるときに使えるかは、その PC に ACCESS の部品が入っているかで変わるので、答えの形だけを見る。
  ・cp932 の書き方（Navigator へ渡す文字）… 全部の文字で、写し取った Python の答えと比べる。
書き出しそのもの（列の型・DAO を呼ぶ順・本物のエンジンで書いて読み直す確かめ）は、desktop/core/src/accdb.rs の試験（Windows の CI の ace_roundtrip まで）にある。
実行: python -m unittest tests.test_rust_accdb -v
"""
import json,os,subprocess,sys,unittest

sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import golden  # noqa: E402
import test_rust_defaults as D  # noqa: E402
from test_rust_config import full_cfg  # noqa: E402

ROOT=D.U.ROOT
sys.path[:0]=[str(ROOT/'lib')]
get=D.get


class Cp932Test(unittest.TestCase):
 def test_every_character_like_python(self):
  """0〜U+2FFFF の全部の文字（と、いくつかの並び）で、Rust の cp932 が Python の cp932 と同じバイト列か（書けないときは書けない）。"""
  from test_rust_parity import core_exe
  chars=[chr(c) for c in range(0x30000) if not 0xD800<=c<=0xDFFF]
  texts=chars+['a髙b','①～〜','x\u00a5y','日本語ABC123','\ue000\uf8f0']
  lines=''.join(json.dumps({'fn':'cp932_encode','args':{'texts':texts[i:i+5000]}},ensure_ascii=False)+'\n' for i in range(0,len(texts),5000))
  r=subprocess.run([str(core_exe()),'call'],input=lines,capture_output=True,text=True,encoding='utf-8',timeout=900)
  self.assertEqual(r.returncode,0,r.stderr[-1500:])
  got=[]
  for x in r.stdout.splitlines():
   if x.strip():
    o=json.loads(x);self.assertTrue(o['ok'],o);got+=o['result']
  self.assertEqual(len(got),len(texts))
  bad=[]
  # 段 9d: Python の cp932 の答えは、写し取った固定の値で比べる。写すのは、書ける字の 16 進だけ（書けない字は表に無い＝書けない）。Windows・取り直しのときだけ生の Python
  def live():
   enc={}
   for i,t in enumerate(texts):
    try:enc[str(i)]=t.encode('cp932').hex()
    except UnicodeEncodeError:pass
   return enc
  enc=golden.answer(__name__,'cp932',{'chars':'U+0000..U+2FFFF からサロゲートを除く＋いくつかの並び','n':len(texts),'tail':texts[-5:]},None,live)
  for i,(t,g) in enumerate(zip(texts,got)):
   want=enc.get(str(i))
   if want!=g:bad.append((t,want,g))
  self.assertGreater(len(enc),5000,'cp932 で書ける字の表が小さすぎる（写しが壊れている）')
  self.assertEqual(bad[:10],[],f'{len(bad)} 文字が食い違う')


class CapabilitiesParityTest(D.DefaultsParityTest):
 test_full_defaults=test_missing_and_broken_defaults=test_odd_shapes_go_to_python=test_unreachable_and_dev_tree=test_offer_in_installed_app=None
 test_offer_diff_buckets=test_restart_check_when_idle=None

 accdb_compared=True

 def mask(self,v,name,side):
  status,body=super().mask(v,name,side)
  out={'status':status,'keys':list(body) if isinstance(body,dict) else body}
  if isinstance(body,dict):
   out['basic']={k:body[k]['ok'] for k in ('sqlite3','csv','txt') if k in body}
   out['accdb']=body['accdb']['ok'] if self.accdb_compared else isinstance(body['accdb']['ok'],bool)
  return out

 def test_without_a_template(self):
  """テンプレートが無い（COM が使えても使えない）。Python も Rust も accdb は使えない。"""
  r=self.both('ac1',[get('/api/output-capabilities')])
  self.assertFalse(r[0]['accdb']['ok'])
  self.assertEqual(sorted(r[0]),['accdb','csv','parquet','sqlite3','txt','xlsx'])

 def test_with_a_template(self):
  """テンプレートが置いてある。使えるかは COM しだい（この環境の事実）なので、Rust が答えたことと形だけを見る。"""
  def put(app,place,name):
   (app/'assets').mkdir(exist_ok=True);(app/'assets'/'empty.accdb').write_bytes(b'x')
  self.accdb_compared=False
  try:self.both('ac2',[get('/api/output-capabilities')],setup=put)
  finally:self.accdb_compared=True

 def test_configured_template(self):
  """設定の置き場所（相対）を指す。無ければ使えない。"""
  cfg=full_cfg('');cfg['accdb_template']='.\\none\\x.accdb'
  r=self.both('ac3',[get('/api/output-capabilities')],cfg=cfg)
  self.assertFalse(r[0]['accdb']['ok'])

 def test_odd_template_goes_to_python(self):
  """設定の値が文字でないときは、Python の動きが決まらないので、Rust は回す。"""
  cfg=full_cfg('');cfg['accdb_template']=5
  self.both('ac4',[get('/api/output-capabilities')],cfg=cfg,expect_pass=(0,))

if __name__=='__main__':unittest.main()
