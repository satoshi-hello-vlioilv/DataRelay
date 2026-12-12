"""ACCESS（.accdb）出力の下準備（desktop/core/src/accdb.rs）が、Python（app.py・lib/navi_output.py・lib/navi_web.py）と同じ決まりか。

比べる物:
  ・列の型の対応（DDL の型・schema.ini の型）… tests/parity/accdb_types.json の表を、Python の関数と比べる。Rust の側は同じ表を cargo test で比べる。
  ・テーブルを作る DDL と schema.ini の行 … app.py の組み立てと同じ式を、この試験の中で書いて比べる（Rust の側の期待は cargo test の中の同じ文字列）。
  ・GET /api/output-capabilities … 同じ問い合わせを Python と Rust に流す。
    答えの文（detail）は、Rust の側が「内蔵」「COM」の言い方になるので比べない。比べるのは、形式の並びと、SQLite・CSV・TXT の ok、
    空のテンプレートが置いていないときの accdb（COM の有無に関わらず使えない）。置いてあるときの accdb は、COM が使えるかで変わり、
    Python は pywin32 の有無にも左右されるので、Rust が答えたこと（Python へ回さない）と ok が真偽であることだけを見る。
実行: python -m unittest tests.test_rust_accdb -v
"""
import json,os,sys,unittest
from pathlib import Path

sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import test_rust_defaults as D  # noqa: E402
from test_rust_config import full_cfg  # noqa: E402

ROOT=D.U.ROOT
sys.path[:0]=[str(ROOT/'lib')]
get=D.get
TYPES=ROOT/'tests'/'parity'/'accdb_types.json'


class AccdbTypesTest(unittest.TestCase):
 def test_python_matches_the_table(self):
  import navi_output as o
  rows=json.loads(TYPES.read_text(encoding='utf-8'))['types']
  self.assertGreater(len(rows),10)
  for raw,ddl,schema in rows:
   self.assertEqual(o.accdb_column_type(raw),ddl,f'DDL の型 {raw!r}')
   self.assertEqual(o.accdb_schema_type(raw),schema,f'schema.ini の型 {raw!r}')

 def test_the_table_covers_every_output_type(self):
  rows=json.loads(TYPES.read_text(encoding='utf-8'))['types']
  self.assertEqual({r[1] for r in rows},{'LONG','DOUBLE','DATETIME','LONGTEXT'})
  self.assertEqual({r[2] for r in rows},{'Long','Double','DateTime','LongChar'})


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
  self.assertEqual(sorted(r[0]),['accdb','csv','sqlite3','txt','xlsx'])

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
