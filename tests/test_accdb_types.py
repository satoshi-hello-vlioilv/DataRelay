"""ACCESS（accdb）出力の「評価関数」: 同じ入力から Python の道と Rust の道が作る DDL・bulk.csv・schema.ini を、バイトまで突き合わせる。

背景: 実機で、ACCESS 出力は成功と出るのに、accdb の中に取り込みの型変換エラーの表（bulk_インポートエラー）ができていた。
実機の中身は手元から見えないので、まず「Python と Rust が Access へ渡す物（列の名前と型・CSV のバイト列・取り込み定義）が違うか」を機械で確かめる。
差は 0 本であることを毎回確かめる（差が出たらこの試験が赤くなり、どの入力のどこが違うかを書く）。
あわせて、Access の取り込みで型の変換エラーになりうる値（列の型に合わない値）を拾う Rust の関数（accdb::fits）の答えを、表で確かめる。

実行: python -m unittest tests.test_accdb_types -v
一覧を見る: DATARELAY_ACCDB_REPORT=1 python -m unittest tests.test_accdb_types.PythonRustBytesTest -v
"""
import os,sys,unittest

sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import test_rust_accdb as A  # noqa: E402

KINDS=['text','integer','numeric','real','date','datetime']
# 入力の値（利用者の指定: 文字列・数値・小数・負数・日付/日時・空・先頭ゼロ・長い文字列・引用符・カンマ・改行・全角/半角・絵文字）
VALUES={
 'text':'abc','int':'12345','dec':'1.5','neg':'-7','date':'2026-12-10','datetime':'2026-12-10 09:05:07','empty':'',
 'zip0':'007','long300':'あ'*300,'long256':'x'*256,'quote':'a"b','comma':'a,b','lf':'x\ny','crlf':'x\r\ny',
 'zen':'ＡＢＣ１２３','han':'ｱｲｳ','kanji':'髙﨑','maru':'①','emoji':'😀','space':' pad ','thousand':'1,234','big':'99999999999','float0':'3.0','exp':'1e5',
}


def run(cases):
 return A.rust_prepare([{'headers':h,'body':b,'kinds':k,'table':t,'dir':'C:\\tmp\\x_bulk','dst':'C:\\out\\a.accdb'} for h,b,k,t in cases])


def corpus():
 """全部の値 × 全部の型を 1 列ずつ（先頭に文字の列を 1 本置いて、列の順のずれも見る）と、全部を 1 表にした物。"""
 cases=[]
 for name,v in VALUES.items():
  for k in KINDS:
   cases.append((['id',f'{name}_{k}','末尾'],[['1',v,'z'],['2','','y']],['text',k,'text'],'仕掛'))
 hs=[f'c_{n}' for n in VALUES for _ in [0]]
 cases.append((hs,[[v for v in VALUES.values()]],['text']*len(hs),'表]1'))
 cases.append((hs,[[v for v in VALUES.values()]],[KINDS[i%len(KINDS)] for i in range(len(hs))],'t'))
 return cases


def diffs():
 """差の一覧（入力の名前・どこ・Python・Rust）。cp932 で書けない入力は、Python が書けない場合に Rust も断ること。"""
 cases=corpus();got=run(cases);out=[]
 for (h,b,k,t),g in zip(cases,got):
  want=A.py_prepare(h,b,dict(zip(h,k)),t)
  if want is None:
   if 'error' not in g:out.append((h,k,'cp932','Python は書けない','Rust は書いた'))
   continue
  if 'error' in g:out.append((h,k,'error','Python は書ける',g['error']));continue
  for key in ('csv','schema','ddl'):
   if g[key]!=want[key]:out.append((h,k,key,want[key],g[key]))
 return cases,got,out


class PythonRustBytesTest(unittest.TestCase):
 def test_no_differences(self):
  cases,got,out=diffs()
  if os.environ.get('DATARELAY_ACCDB_REPORT'):
   for (h,b,k,t),g in zip(cases,got):
    print(k,'->',g.get('ddl') or g.get('error'))
  self.assertGreater(sum('error' not in g for g in got),120)
  self.assertEqual(out,[],f'{len(out)} 件、Python と Rust が Access へ渡す物が違う')

 def test_csv_is_cp932_without_bom_and_crlf(self):
  cases=[(['a','b'],[['x','東京'],['y','1,5']],['text','text'],'t')]
  c=bytes.fromhex(run(cases)[0]['csv'])
  self.assertFalse(c.startswith(b'\xef\xbb\xbf'),'BOM なし')
  self.assertEqual(c,'a,b\r\nx,東京\r\ny,"1,5"\r\n'.encode('cp932'))

 def test_schema_ini_declares_the_same_types_as_the_table(self):
  """schema.ini の型と DDL の型が、同じ列で食い違わないこと（片方が文字・片方が数だと、取り込みの変換エラーの元）。"""
  pair={'LONGTEXT':'LongChar','LONG':'Long','DOUBLE':'Double','DATETIME':'DateTime'}
  cases=[(['a','b','c','d','e','f'],[['1']*6],KINDS,'t')]
  g=run(cases)[0]
  schema=bytes.fromhex(g['schema']).decode('cp932').split('\r\n')
  cols=[l.split('" ')[1] for l in schema if l[:3]=='Col' and l[3:4].isdigit()]
  ddl=g['ddl'].split('(',1)[1].rstrip(')').split(', ')
  self.assertEqual([pair[d.split('] ')[1]] for d in ddl],cols)
  self.assertIn('DateTimeFormat=yyyy-mm-dd hh:nn:ss',schema)


class RiskTableTest(unittest.TestCase):
 """Access の取り込み（TransferText と schema.ini）で型の変換エラーになりうる値の見立て（Rust の accdb::fits と同じ規則を、Python で書き直して表にした物）。

 根拠（Access・ACE の決まり）: Long は 32 ビット（-2147483648〜2147483647）。Double は桁区切りのカンマ・全角・文字を受けない。
 DateTime は schema.ini の DateTimeFormat（yyyy-mm-dd hh:nn:ss）に合う物だけ。空は未入力として取り込める。実機で確かめた表ではない。"""
 def test_table(self):
  import re
  def fits(k,v):
   if v=='':return True
   if k=='integer':return re.fullmatch(r'-?\d+',v) is not None and -2**31<=int(v)<2**31
   if k in('numeric','real'):return re.fullmatch(r'-?\d+(\.\d+)?([eE][+-]?\d+)?',v) is not None
   if k in('date','datetime'):return re.fullmatch(r'\d{4}-\d\d-\d\d \d\d:\d\d:\d\d',v) is not None
   return True
  bad={(n,k) for n,v in VALUES.items() for k in KINDS if not fits(k,v)}
  # 先頭ゼロの文字列を整数にすると、先頭の 0 は落ちる（変換エラーではなく、値が変わる）
  self.assertIn(('big','integer'),bad)
  self.assertIn(('thousand','integer'),bad)
  self.assertIn(('float0','integer'),bad)
  self.assertIn(('date','datetime'),bad)
  self.assertNotIn(('zip0','integer'),bad)
  self.assertNotIn(('long300','text'),bad)
  self.assertEqual({n for n,k in bad if k=='text'},set())


if __name__=='__main__':unittest.main()
