"""分割した片の割り当てと結合（desktop/core/src/splitmerge.rs・段 N4-8）が、Python（app.py の _split_part_specs・merge_row_parts・
merge_column_parts・_merge_split_results）と同じ結果になるか。

  - 片の割り当て: 列だけ・行だけ・行×列
  - 行の片を縦に積む: 見出しは 1 回・見出しの食い違い・空のファイル・失敗したときに書けたところまで残ること
  - 列の片を横につなぐ: 共通の列で突き合わせ・並び順の復元・同名の列・キーが一意でない・行集合の食い違い・列順の指定の食い違い
  - 行×列: 行の組ごとに列を結んでから縦に積む
結果（行数・列数）、失敗の種類と文、書き出したファイルのバイト列が同じであること。読めない・書けない物（cp932 の外の字など）は Python へ回す。
実行: python -m unittest tests.test_rust_splitmerge -v
"""
import csv,io,json,subprocess,sys,tempfile,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path[:0]=[str(ROOT),str(ROOT/'lib'),str(ROOT/'tests')]
import golden  # noqa: E402
from test_rust_parity import core_exe  # noqa: E402


def csv_bytes(rows,enc='cp932'):
 buf=io.StringIO();csv.writer(buf).writerows(rows)
 return buf.getvalue().encode(enc)


def rust(case):
 r=subprocess.run([str(core_exe()),'call'],input=json.dumps({'fn':'split_merge','args':case},ensure_ascii=False)+'\n',
                  capture_output=True,text=True,encoding='utf-8',timeout=120)
 assert r.returncode==0,r.stderr[-1500:]
 o=json.loads(r.stdout.strip().splitlines()[-1]);assert o['ok'],o
 return o['result']


class SplitMergeParityTest(unittest.TestCase):
 maxDiff=None

 @classmethod
 def setUpClass(cls):
  cls.app=None   # 段 9c: Python の答えは写し取った固定の値（tests/parity/expected）で比べる。生の Python は、写しが使えないとき（Windows・取り直し）だけ読む

 def pyapp(self):
  if self.app is None:
   import app
   type(self).app=app
  return self.app

 def run_both(self,op,files_data,kind=None,chosen=None,keys=None,order=None,ap=None):
  """files_data: [bytes]。Python と Rust に同じ中身を別の場所で流し、戻り・失敗・書き出したファイルを比べる（Python の側は写し取った答え）。"""
  def hide(v,d):   # 作業場所の名前を消す（Windows の \\ は JSON で \\\\ になるので、両方の形を消す）
   x=json.dumps(v,ensure_ascii=False)
   for form in (str(d),str(d).replace('\\','\\\\')):x=x.replace(form,'<D>')
   return json.loads(x)
  with tempfile.TemporaryDirectory() as tmp:
   t=Path(tmp)
   def place(side):
    d=t/side;d.mkdir()
    if op=='column' or kind=='column':(d/'out').mkdir()    # 列の結合は置き場のフォルダーを作らない（行の結合は作る）
    files=[]
    for i,b in enumerate(files_data):
     f=d/f'p{i+1}.csv';f.write_bytes(b);files.append(f)
    return d,files
   def py_side():
    d,files=place('py');a=self.pyapp();dest=d/'out'/'merged.csv'
    try:
     if op=='row':res=a.merge_row_parts(files,dest)
     elif op=='column':res=a.merge_column_parts(files,dest,keys,order)
     else:
      specs,_n,_t=a._split_part_specs(kind,chosen,ap,d)
      res=a._merge_split_results(kind,specs,[{'file':f} for f in files],chosen,d,dest)
     py={'ok':True,'rows':res[0],'cols':res[1]}
    except a.SplitRowsetMismatch as e:py={'ok':False,'kind':'mismatch','error':str(e)}
    except ValueError as e:py={'ok':False,'kind':'fail','error':str(e)}
    except Exception as e:py={'ok':False,'kind':'other','error':repr(e)}
    return {'py':hide(py,d),'pb':dest.read_bytes() if dest.is_file() else None}
   d,files=place('rs');dest_rs=d/'out'/'merged.csv'
   case={'op':op,'files':[str(f) for f in files],'dest':str(dest_rs),'keys':keys or [],'order':order or [],
         'kind':kind,'chosen':chosen,'ap':ap or [],'work':str(d)}
   rs=rust(case)
   if rs.get('kind')=='unsure':return {},rs,None,None
   rs=hide({k:v for k,v in rs.items() if k in ('ok','rows','cols','kind','error')},d)
   rb=dest_rs.read_bytes() if dest_rs.is_file() else None
   # 段 9c: Python の側は、写し取った答えで比べる（Linux だけ。理由は tests/golden.py）
   g=golden.answer(__name__,'merge',{'op':op,'files':[b.hex() for b in files_data],'kind':kind,'chosen':chosen,'keys':keys,'order':order,'ap':ap},t,py_side,restore=False)
   return g['py'],rs,g['pb'],rb

 def same(self,*a,**k):
  py,rs,pb,rb=self.run_both(*a,**k)
  self.assertNotEqual(rs.get('kind'),'unsure',(py,rs))
  self.assertEqual(rs,py);self.assertEqual(rb,pb,'書き出したファイル')
  return py

 # ---- 片の割り当て ----
 def test_specs(self):
  chosen={'plan':[{'index':1,'drop':['b','c']},{'index':2,'drop':['a']},{'index':3,'drop':[]}]}
  ap=[{'index':1,'row_axis':{'kind':'category','values':['x']}},{'index':2,'row_axis':{'kind':'period','from':'2026/1/1','to':'2026/3/31'}}]
  with tempfile.TemporaryDirectory() as tmp:
   work=Path(tmp)
   for kind in ('column','row','grid'):
    def live():
     specs,total,text=self.pyapp()._split_part_specs(kind,chosen,ap if kind!='column' else None,work)
     return [[{'index':s['index'],'label':s['label'],'drop':s['drop'],'row_axis':s.get('row_axis'),'row_group':s.get('row_group'),
               'col_group':s.get('col_group'),'out_csv':str(s['out_csv'])} for s in specs],total,text]
    want=golden.answer(__name__,'specs',{'kind':kind,'chosen':chosen,'ap':ap if kind!='column' else None},work,live)   # 段 9c
    r=rust({'op':'specs','kind':kind,'chosen':chosen,'ap':ap if kind!='column' else [],'work':str(work)})
    self.assertEqual(golden.rt([r['specs'],r['total'],r['text']]),want,kind)

 # ---- 行の片 ----
 def test_row(self):
  h=['日付','店','数量']
  p1=csv_bytes([h,['2026/1/1','東京','3'],['2026/1/2','大阪','5,000']])
  p2=csv_bytes([h,['2026/2/1','名古屋','"引用"'],['2026/2/2','福岡','']])
  r=self.same('row',[p1,p2]);self.assertEqual((r['rows'],r['cols']),(4,3))
  self.same('row',[p1])                                                  # 1 片だけ
  self.same('row',[p1,csv_bytes([h])])                                   # 本体の無い片
  self.same('row',[p1,csv_bytes([['日付','店'],['a','b']])])               # 見出しの食い違い（途中まで書く）
  self.same('row',[p1,csv_bytes([['日付','店','別名'],['a','b','c']])])      # 列の数は同じで名前が違う
  self.same('row',[p1,b''])                                              # 空のファイル
  self.same('row',[b'',p1])
  self.same('row',[])                                                    # 片が無い
  self.same('row',[csv_bytes([['a'],['x\r\ny'],['']])])                  # 1 列・改行を含む欄・空の欄

 # ---- 列の片 ----
 def test_column(self):
  k=['日付','店']
  p1=csv_bytes([k+['売上','数量'],['2026/1/1','東京','10','1'],['2026/1/1','大阪','20','2']])
  p2=csv_bytes([k+['原価'],['2026/1/1','大阪','7'],['2026/1/1','東京','5']])       # 行の並びが違う
  p3=csv_bytes([k+['利益','売上'],['2026/1/1','東京','5','10'],['2026/1/1','大阪','13','20']])   # 重なる列
  r=self.same('column',[p1,p2,p3],keys=k,order=k+['売上','数量','原価','利益']);self.assertEqual((r['rows'],r['cols']),(2,6))
  self.same('column',[p1,p2],keys=k,order=None)                         # 順序の指定なし
  self.same('column',[p1,p2],keys=['無い列'],order=k+['売上','数量','原価'])    # 想定した列が全片には無い（ログだけ）
  self.same('column',[p1,csv_bytes([['別'],['x']])],keys=k)              # 共通の列が無い
  self.same('column',[p1,csv_bytes([k+['原価'],['2026/1/1','東京','1'],['2026/1/1','神戸','2']])],keys=k)   # 行集合の食い違い
  self.same('column',[p1,csv_bytes([k+['原価'],['2026/1/1','東京','1']])],keys=k)                          # 行の数の食い違い
  self.same('column',[csv_bytes([k+['売上'],['d','a','1'],['d','a','2']]),p2],keys=k)                       # キーが一意でない
  self.same('column',[csv_bytes([k+['売上','売上'],['d','a','1','2']]),p2],keys=k)                          # 同名の列（片）
  self.same('column',[p1,p2],keys=k,order=k+['売上','売上','数量','原価'])                                  # 同名の列（指定）
  self.same('column',[p1,p2],keys=k,order=k+['売上','数量'])                                                # 指定より列が多い
  self.same('column',[p1,p2],keys=k,order=k+['売上','数量','原価','存在しない'])                              # 指定の列が無い
  self.same('column',[csv_bytes([]),p2],keys=k)                                                              # 空
  self.same('column',[p1,p2],keys=k,order=k+['売上','数量','原価'])

 # ---- 行×列 ----
 def test_grid_and_dispatch(self):
  k=['日付','店']
  a1=csv_bytes([k+['売上'],['d','東'],['d','大']]);a1=csv_bytes([k+['売上'],['d','東','1'],['d','大','2']])
  a2=csv_bytes([k+['原価'],['d','東','3'],['d','大','4']])
  b1=csv_bytes([k+['売上'],['e','名','5']]);b2=csv_bytes([k+['原価'],['e','名','6']])
  chosen={'plan':[{'index':1,'drop':['原価']},{'index':2,'drop':['売上']}],'keys':k,'columns':k+['売上','原価']}
  ap=[{'index':1,'row_axis':{'kind':'category'}},{'index':2,'row_axis':{'kind':'category'}}]
  r=self.same('results',[a1,a2,b1,b2],kind='grid',chosen=chosen,ap=ap);self.assertEqual((r['rows'],r['cols']),(3,4))
  self.same('results',[a1,a2],kind='column',chosen=chosen,ap=[])
  self.same('results',[a1,b1],kind='row',chosen=chosen,ap=ap)
  self.same('results',[a1,a2,b1,csv_bytes([k+['原価'],['e','別','6']])],kind='grid',chosen=chosen,ap=ap)   # 2 つ目の組で行集合が食い違う

 def test_not_for_rust(self):
  """cp932 に無い字・読めない並びは、Python と同じに決められないので Python へ回す"""
  p=b'a\r\n\x81\r\n'      # 途中で切れた 2 バイトの字
  py,rs,_,_=self.run_both('row',[p,p])
  self.assertEqual(rs.get('kind'),'unsure',rs)



if __name__=='__main__':
 unittest.main()
