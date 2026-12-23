"""ACCESS（.accdb）出力の下準備（desktop/core/src/accdb.rs）が、Python（app.py・lib/navi_output.py・lib/navi_web.py）と同じ決まりか。

比べる物:
  ・列の型の対応（DDL の型・schema.ini の型）… tests/parity/accdb_types.json の表を、Python の関数と比べる。Rust の側は同じ表を cargo test で比べる。
  ・テーブルを作る DDL と schema.ini の行 … app.py の組み立てと同じ式を、この試験の中で書いて比べる（Rust の側の期待は cargo test の中の同じ文字列）。
  ・GET /api/output-capabilities … 同じ問い合わせを Python と Rust に流す。
    答えの文（detail）は、Rust の側が「内蔵」「COM」の言い方になるので比べない。比べるのは、形式の並びと、SQLite・CSV・TXT の ok、
    空のテンプレートが置いていないときの accdb（COM の有無に関わらず使えない）。置いてあるときの accdb は、COM が使えるかで変わり、
    Python は pywin32 の有無にも左右されるので、Rust が答えたこと（Python へ回さない）と ok が真偽であることだけを見る。
  ・書き出す中身（bulk.csv・schema.ini・DDL）… app.py の accdb の枝と同じ式を、この試験の中で書いて、Rust の出した物（バイト列）と比べる（乱数）。
    cp932 で書けない字があるときは、Python が例外を出す場合に、Rust も断ること。
    COM で Access へ書く部分は、Linux では動かせない（Windows の CI の確かめ〈cargo test の accdb::tests::ace_roundtrip〉と、実機）。
実行: python -m unittest tests.test_rust_accdb -v
"""
import csv,io,json,os,random,subprocess,sys,unittest
from pathlib import Path

sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import golden  # noqa: E402
import test_rust_defaults as D  # noqa: E402
from test_rust_config import full_cfg  # noqa: E402

ROOT=D.U.ROOT
sys.path[:0]=[str(ROOT/'lib')]
get=D.get
TYPES=ROOT/'tests'/'parity'/'accdb_types.json'


def rust_prepare(cases):
 lines=''.join(json.dumps({'fn':'accdb_prepare','args':c},ensure_ascii=False)+'\n' for c in cases)
 from test_rust_parity import core_exe
 r=subprocess.run([str(core_exe()),'call'],input=lines,capture_output=True,text=True,encoding='utf-8',timeout=600)
 assert r.returncode==0,r.stderr[-1500:]
 out=[json.loads(x) for x in r.stdout.splitlines() if x.strip()]
 assert len(out)==len(cases)
 for o in out:assert o['ok'],o
 return [o['result'] for o in out]


def py_prepare(hs,body,types,table_raw):
 """app.py の export_data の accdb の枝（bulk.csv・schema.ini・DDL を作る所）と同じ式。"""
 import navi_output as o
 buf=io.StringIO(newline='')
 w=csv.writer(buf,lineterminator='\r\n',quoting=csv.QUOTE_MINIMAL);w.writerow(hs);w.writerows(body)
 schema_lines=['[bulk.csv]','Format=CSVDelimited','ColNameHeader=True','CharacterSet=932','MaxScanRows=0']
 if [x for x in hs if types.get(x) in ('date','datetime')]:schema_lines.append('DateTimeFormat=yyyy-mm-dd hh:nn:ss')
 for i,h in enumerate(hs,1):schema_lines.append(f'Col{i}="{str(h).replace(chr(34),chr(34)*2)}" {o.accdb_schema_type(types.get(h))}')
 table=table_raw.replace(']',']]')
 cols=', '.join('['+str(h).replace(']',']]')+'] '+o.accdb_column_type(types.get(h)) for h in hs)
 try:
  csv_bytes=buf.getvalue().encode('cp932',errors='strict')
  schema_bytes=('\r\n'.join(schema_lines)+'\r\n').encode('cp932',errors='strict')
 except UnicodeEncodeError:return None
 return {'csv':csv_bytes.hex(),'schema':schema_bytes.hex(),'ddl':f'CREATE TABLE [{table}] ({cols})'}


class PrepareParityTest(unittest.TestCase):
 KINDS=['text','integer','numeric','real','date','datetime']
 CELLS=['','a','東京','a,b','"q"','x\ny','x\r\ny','  pad  ','12','-3','1.5','2026-12-10','2026-12-10 09:05:07',"it's",'ｱｲｳ','①','～','髙','😀']

 def case(self,rnd):
  n=rnd.randint(1,7)
  hs=[]
  while len(hs)<n:
   h=rnd.choice(['件数','日時','x]y','a"b','名前','id','a,b','列 1','[q]','日付','値',f'c{len(hs)}'])
   if h not in hs:hs.append(h)
  kinds=[rnd.choice(self.KINDS) for _ in hs]
  body=[[rnd.choice(self.CELLS) for _ in hs] for _ in range(rnd.randint(0,6))]
  return hs,body,kinds,rnd.choice(['仕掛','表]1','t','my table'])

 def test_matches_python(self):
  rnd=random.Random(20261212)
  cases=[self.case(rnd) for _ in range(300)]
  out=rust_prepare([{'headers':h,'body':b,'kinds':k,'table':t,'dir':'C:\\tmp\\x_bulk','dst':'C:\\out\\a.accdb'} for h,b,k,t in cases])
  seen_err=seen_ok=0
  # 段 9d: Python（app.py の accdb の枝と同じ式・lib/navi_output.py）の答えは、写し取った固定の値（tests/parity/expected）で比べる（Windows・取り直しのときだけ生の Python）
  wants=golden.answer(__name__,'prepare',{'cases':cases},None,lambda:[py_prepare(h,b,dict(zip(h,k)),t) for h,b,k,t in cases])
  for (h,b,k,t),got,want in zip(cases,out,wants):
   if want is None:
    self.assertIn('error',got,f'cp932 で書けないのに Rust が書いた: {h} {b}')
    seen_err+=1;continue
   self.assertNotIn('error',got,f'Python は書けるのに Rust が断った: {got} {h} {b}')
   seen_ok+=1
   for key in ('csv','schema','ddl'):self.assertEqual(got[key],want[key],f'{key}: {h} {k} {b}')
   self.assertEqual(got['count'],f'SELECT COUNT(*) AS C FROM [{t.replace("]","]]")}]')
  self.assertGreater(seen_ok,30);self.assertGreater(seen_err,3)

 def test_insert_and_bulk_dir(self):
  r=rust_prepare([{'headers':['a'],'body':[['1']],'kinds':['text'],'table':'表]1','dir':'C:\\tmp\\x_bulk','dst':'C:\\out\\a.accdb'}])[0]
  self.assertEqual(r['insert'],'INSERT INTO [表]]1] SELECT * FROM [Text;DATABASE=C:\\tmp\\x_bulk;HDR=Yes].[bulk#csv]')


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


class AccdbTypesTest(unittest.TestCase):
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
