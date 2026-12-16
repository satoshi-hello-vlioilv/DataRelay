"""Parquet 出力（desktop/core/src/parquetout.rs）。

Python は pyarrow を持たないので、Python と Rust の突き合わせはできない（Parquet を書けるのは Rust だけ）。
  - Rust: export_data で書いたファイルが Parquet の形（先頭と末尾が PAR1）で、件数と列数が合い、失敗の文が決めた物になる。
    中身を読み戻して固定の期待値と突き合わせる試験は Rust の単体試験（parquetout.rs の tests）にある。
  - Python: 形式として知っている（拡張子・名前）が、書く経路に届いたら決めた文で断る。
実行: python -m unittest tests.test_rust_parquet -v
"""
import json,subprocess,sys,tempfile,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path[:0]=[str(ROOT),str(ROOT/'lib'),str(ROOT/'tests')]
from test_rust_parity import core_exe  # noqa: E402


def rust_export(cases):
 lines=''.join(json.dumps({'fn':'export_data','args':c},ensure_ascii=False)+'\n' for c in cases)
 r=subprocess.run([str(core_exe()),'call'],input=lines,capture_output=True,text=True,encoding='utf-8',timeout=600)
 assert r.returncode==0,r.stderr[-1500:]
 out=[json.loads(x) for x in r.stdout.splitlines() if x.strip()]
 for o in out:assert o['ok'],o
 return [o['result'] for o in out]


class PythonKnowsTheFormat(unittest.TestCase):
 def test_names(self):
  import navi_output as o
  self.assertEqual(o.normalize_output_format('parquet'),'parquet')
  self.assertEqual(o.normalize_output_format('','x.parquet'),'parquet')
  self.assertEqual(o.output_extension('parquet'),'.parquet')
  self.assertEqual(o.OUTPUT_FORMAT_LABEL['parquet'],'Parquet')
  self.assertEqual(o.parse_output_format('Parquet'),'parquet')
  self.assertEqual(o.canonical_output_file('勤怠.csv','parquet'),'勤怠.parquet')
  self.assertEqual(o.canonical_output_file('勤怠.parquet.parquet','parquet'),'勤怠.parquet')
  self.assertTrue(o.format_keeps_types('parquet'))
  self.assertIsNone(o.output_column_limit('parquet'))

 def test_extra_formats_keep_parquet(self):
  import navi_output as o
  self.assertEqual(o.job_extra_formats({'output_format':'csv','extra_formats':['parquet','csv','xlsx']}),['parquet','xlsx'])

 def test_python_refuses_to_write(self):
  import navi_output as o
  with self.assertRaises(ValueError) as c:o.validate_output_contract({'output_format':'parquet','output_file':'a.parquet'},'t')
  self.assertEqual(str(c.exception),o.PARQUET_RUST_ONLY)
  with self.assertRaises(ValueError) as c:o.validate_output_contract({'output_format':'csv','output_file':'a.csv','extra_formats':['parquet']},'t')
  self.assertEqual(str(c.exception),o.PARQUET_RUST_ONLY)
  # 他の形式は今までどおり通る
  self.assertEqual(o.validate_output_contract({'output_format':'csv','output_file':'a.csv'},'t'),'csv')


class RustWritesParquet(unittest.TestCase):
 def test_writes_and_refuses(self):
  with tempfile.TemporaryDirectory() as tmp:
   t=Path(tmp)
   ok=t/'ok.parquet'
   job={'output_format':'parquet','output_file':'ok.parquet','rne':'A.RNE','table':'仕掛','_column_types':{'数量':'integer','日付':'date'}}
   hs=['品番','数量','日付']
   body=[['A1','10','2026-08-14'],['日本語','','']]
   bad_ext={**job,'output_file':'ok.csv'}
   dup=t/'dup.parquet'
   r=rust_export([
    {'dst':str(ok),'job':job,'headers':hs,'body':body},
    {'dst':str(t/'x.parquet'),'job':bad_ext,'headers':hs,'body':body},
    {'dst':str(dup),'job':job,'headers':['a','a'],'body':[['1','2']]},
   ])
   self.assertEqual(r[0],{'ok':[2,3]})
   b=ok.read_bytes()
   self.assertEqual((b[:4],b[-4:]),(b'PAR1',b'PAR1'))
   self.assertIn('出力形式不一致',r[1]['error'])
   self.assertIn('同じ名前の列',r[2]['error'])
   self.assertFalse(dup.exists(),'失敗したときに壊れたファイルを残さない')


if __name__=='__main__':unittest.main()
