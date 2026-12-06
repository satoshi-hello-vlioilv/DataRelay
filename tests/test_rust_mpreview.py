"""画面の下読み（POST /api/m-query/preview。desktop/core/src/mpreview.rs・段 6-40）が、Python（navi_mrun.preview・navi_web）と同じか。

同じ問い合わせを Python（Flask の試験用の窓口）と Rust の答え口へ送り、答えの JSON を比べる。かかった時間（elapsed・timing）の値だけは測った値なので 0 にして比べる。
式の種類（数・文字・日付・リスト・レコード・表・関数・型・バイナリ・入れ子・誤りのセル）・列の型・先頭 200 行での切り詰め・複数のクエリと選び方・
書き方の誤り・評価の誤り（どのクエリのどのステップか）・足りない名前の知らせ・ファイルとブックを読む式（下読みの行数の上限 1000 での切り詰めと知らせ）を比べる。
後処理の式（取り出した表）と、Python と同じと言い切れない物は、Rust が答えず Python へ回る。
実行: python -m unittest tests.test_rust_mpreview -v
"""
import json,os,shutil,sys,tempfile,unittest
from pathlib import Path

sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import test_rust_save,test_rust_writes  # noqa: E402
from test_rust_writes import ASK,NOW,post  # noqa: E402
import test_rust_mxlsx as xl  # noqa: E402

PREVIEW='/api/m-query/preview'
# 試験用の窓口は navi_mrun.datetime を差し替える（isinstance(v, datetime) の判定が変わってしまう）。下読みは時刻を使わないので、差し替えない
ASK=ASK.replace('for m in (app,navi_web,navi_textrun,navi_joinrun,navi_mrun):','for m in (app,navi_web,navi_textrun,navi_joinrun):')


def mask(b):
 if isinstance(b,dict):
  if 'elapsed' in b:b['elapsed']=0
  if isinstance(b.get('timing'),dict):b['timing']={k:0 for k in b['timing']}
 return b


class MPreviewParityTest(unittest.TestCase):
 maxDiff=None
 setUpClass=classmethod(test_rust_save.SaveParityTest.setUpClass.__func__)
 tearDownClass=classmethod(test_rust_save.SaveParityTest.tearDownClass.__func__)
 env,paths,py,rust,twin=(getattr(test_rust_save.SaveParityTest,k) for k in ('env','paths','py','rust','twin'))
 exe=property(lambda self:test_rust_save.SaveParityTest.exe)
 make=test_rust_writes.WritesParityTest.make
 rust_q=test_rust_writes.WritesParityTest.rust_q

 def lenient(self,tag,reqs):
  """Rust が答えた物だけを Python と比べる。答えた数・Python の答え・Rust の答えを返す。"""
  self.make(tag);self.twin(tag,tag+'py',tag+'rs')
  py=self.py(ASK,tag+'py',json.dumps(reqs,ensure_ascii=False),NOW)
  rs=self.rust_q(tag+'rs',reqs);used=0
  for r,p,x in zip(reqs,py,rs):
   if x['status']==0:continue
   self.assertEqual((x['status'],mask(json.loads(x['body'].replace(tag+'rs',tag+'py')))),(p['status'],mask(json.loads(p['body']))),f'{r.get("body","")[:600]}');used+=1
  return used,py,rs

 def books(self):
  tmp=Path(tempfile.mkdtemp(prefix='mpreview_'));self.addCleanup(shutil.rmtree,tmp,ignore_errors=True)
  rows=[(i,[xl.cell(f'A{i}',i),xl.cell(f'B{i}',i*1.5),xl.cell(f'C{i}','名前'+str(i),t='str')]) for i in range(1,1201)]
  xl.raw_book(tmp/'big.xlsx',{'s':xl.sheet_xml(rows,dim='A1:C1200')},package=True)
  small=[(1,[xl.cell('A1','列A',t='str'),xl.cell('B1','列B',t='str'),xl.cell('C1','日',t='str')]),(2,[xl.cell('A2',1),xl.cell('B2',2.5),xl.cell('C2',44927,s=1)]),(3,[xl.cell('A3',2),xl.cell('B3','#N/A',t='e'),xl.cell('C3',44928.5,s=1)])]
  xl.raw_book(tmp/'small.xlsx',{'シート1':xl.sheet_xml(small,dim='A1:C3'),'シート2':xl.sheet_xml(small[:2],dim='A1:B2')},styles=xl.styles_xml([0,14]),package=True)
  (tmp/'data.csv').write_text('a,b\n'+'\n'.join(f'{i},x{i}' for i in range(1500))+'\n',encoding='utf-8')
  (tmp/'files').mkdir();(tmp/'files'/'a.txt').write_text('x');(tmp/'files'/'b.csv').write_text('y')
  return tmp

 def test_preview(self):
  tmp=self.books();q=lambda p:str(p).replace('"','""')
  big,small,csv,files=q(tmp/'big.xlsx'),q(tmp/'small.xlsx'),q(tmp/'data.csv'),q(tmp/'files')
  codes=['1','1.5','-0.0','1e300','12345678901234567890','"文字"','""','null','true','#nan','#infinity','-#infinity','{1,2,3}','{}','{1..5}','[a=1,b="x"]','[]',
         '#date(2024,1,5)','#datetime(2024,1,5,9,3,0)','#datetimezone(2024,1,5,9,3,0,9,0)','#time(9,3,5)','#duration(1,2,3,4)','type number','Int64.Type','(x) => x','#binary({1,2,3})','null meta [a=1]',
         'Table.FromRows({{1,"a"},{2,"b"}},{"n","s"})','Table.FromRows({},{"a","b"})','Table.FromRows({{1},{2.5},{null}},{"x"})','Table.FromRows({{1},{"a"}},{"x"})','Table.FromRows({{#date(2024,1,5)},{#datetime(2024,1,5,1,2,3)}},{"x"})',
         'Table.FromRows({{#date(2024,1,5)},{#date(2024,1,6)}},{"x"})','Table.FromRows({{#time(1,2,3)}},{"x"})','Table.FromRows({{true},{false}},{"x"})','Table.FromRows({{{1,2}},{[a=1]}},{"x"})',
         'Table.FromRows({{Table.FromRows({{1}},{"a"})}},{"t"})','Table.FromRows({{1,2}},{"a","b"}) & Table.FromRows({{3,4}},{"a","b"})',
         'let t = Table.FromRows({{1,"a"},{2,"b"}},{"n","s"}) in Table.TransformColumnTypes(t,{{"n",Int64.Type},{"s",type text}})',
         'let t = Table.FromRows({{1,"a"},{2,"b"}},{"n","s"}) in Table.TransformColumnTypes(t,{{"n",type number},{"s",type nullable text}})',
         'let t = Table.FromRows({{1,"2024-01-05"}},{"n","d"}) in Table.TransformColumnTypes(t,{{"d",type date},{"n",type datetime}})',
         'let t = Table.FromRows({{1}},{"n"}) in Table.TransformColumnTypes(t,{{"n",type logical}})',
         'let t = Table.FromRows({{1,2}},{"a","b"}) in Table.AddColumn(t,"c",each [a]/0)','let t = Table.FromRows({{1,2},{3,4}},{"a","b"}) in Table.AddColumn(t,"c",each if [a]=1 then error "boom" else [a])',
         'let t = Table.FromRows({{1,2}},{"a","b"}) in Table.AddColumn(t,"c",each error "boom")',
         'Table.FromRows(List.Transform({1..300}, each {_, _*2}),{"a","b"})','Table.FromRows(List.Transform({1..200}, each {_}),{"a"})','Table.FromRows(List.Transform({1..201}, each {_}),{"a"})',
         'List.Transform({1..250}, each _*2)','Table.ToRecords(Table.FromRows({{1,2}},{"a","b"}))','[a=1,b=Table.FromRows({{1}},{"x"}),c={1,2},d=(x)=>x,e=null,f=#date(2024,1,5)]',
         'let a = 1, b = a + 1, c = b * 2 in c','let a = 1, b = a / "x", c = b + 1 in c','let a = zzz in a','let a = in','1 +','(','"abc','let a = 1 in','[a=1,a=2]','{1,}',
         'let a = error "x" in a','error "直接"','error [Reason="R", Message="M", Detail=[k=1]]','let f = (x) => x in f','1 / 0','"a" + 1','Number.FromText("x")','Table.SelectRows(1, each true)','Folder.Files("")',
         f'Folder.Files("{files}")',f'Folder.Contents("{files}")',f'File.Contents("{files}\\a.txt")' if os.name=='nt' else f'File.Contents("{files}/a.txt")',
         f'Csv.Document(File.Contents("{csv}"))',f'Table.PromoteHeaders(Csv.Document(File.Contents("{csv}")))',f'Excel.Workbook(File.Contents("{small}"))',f'Excel.Workbook(File.Contents("{small}"),true)',
         f'Excel.Workbook(File.Contents("{small}"),true){{[Item="シート1"]}}[Data]',f'Excel.Workbook(File.Contents("{big}"),null,true){{0}}[Data]',f'Excel.Workbook(File.Contents("{big}"),true){{0}}[Data]',
         f'Excel.Workbook(File.Contents("{big}"))','Web.Contents("http://x")','Excel.CurrentWorkbook()','Sql.Database("a","b")',

         'let t = Table.FromRows({{1},{2}},{"n"}) in Table.TransformColumnTypes(t,{{"n",Int8.Type}})','let t = Table.FromRows({{1},{2}},{"n"}) in Table.TransformColumnTypes(t,{{"n",Byte.Type}})','let t = Table.FromRows({{1},{2}},{"n"}) in Table.TransformColumnTypes(t,{{"n",Int16.Type}})',
         'let t = Table.FromRows({{1},{2}},{"n"}) in Table.TransformColumnTypes(t,{{"n",Int32.Type}})','let t = Table.FromRows({{1},{2}},{"n"}) in Table.TransformColumnTypes(t,{{"n",Currency.Type}})','let t = Table.FromRows({{1},{2}},{"n"}) in Table.TransformColumnTypes(t,{{"n",type datetimezone}})',
         'let t = Table.FromRows({{1},{2}},{"n"}) in Table.TransformColumnTypes(t,{{"n",type time}})','let t = Table.FromRows({{1},{2}},{"n"}) in Table.TransformColumnTypes(t,{{"n",type duration}})',
         'Table.FromRows({{#datetimezone(2024,1,5,9,3,0,9,0)},{#datetimezone(2024,1,6,9,3,0,9,0)}},{"x"})','Table.FromRows({{#duration(1,2,3,4)}},{"x"})','Table.FromRows({{"a"},{1}},{"x"})','Table.FromRows({{1},{"a"}},{"x"}) ','Table.FromRows({{true},{1}},{"x"})',
         'Table.FromRows({{1},{#date(2024,1,5)}},{"x"})','Table.FromRows({{null},{null}},{"x"})','Table.FromRows({{1},{2.5},{3}},{"x"})','Table.FromRows({{#date(2024,1,5)},{#datetime(2024,1,5,1,2,3)}},{"x"})',
         '// A\nlet t = Table.FromRows({{1}},{"a"}), u = Table.AddColumn(t,"b",each error "元の誤り") in u\n// B\nlet s = A, v = Table.AddColumn(s,"c",each [b]) in v\n// C\nTable.RowCount(B)',
         '// A\nlet x = error "元" in x\n// B\nlet y = A + 1 in y\n// C\nlet z = B + 1 in z','// A\nerror "元"\n// B\nA',
         'let t = Table.FromRows({{1}},{"a"}), x = Table.Column(Table.AddColumn(t,"b",each error "e"),"b"){0} in x','Table.Column(Table.AddColumn(Table.FromRows({{1}},{"a"}),"b",each error "e"),"b"){0}',
         'let a = 未1 + 未2 + 未3 + 未4 + 未5 + 未6 + 未7 in a','let a = 未1 + 未2 + 未3 + 未4 + 未5 in a','let a = 未1 in a',
         '// A\n1\n// B\nA + 1','// A\nlet x = 1, y = x + 1 in y\n// B\nA * 10','// A\nB\n// B\nA','// F\n(x) => x + 1\n// Main\nF(1)','// P\n"abc" meta [IsParameterQuery=true]\n// Main\nP & "d"',
         '// A\nlet a = 1 in a\n// B\nlet b = 取り出さない in b','// A\n1\n// A\n2','section S;\nshared a = 1;\nshared b = a + 1;','section S;\nshared a = zz;','// A\nlet\n  x = 1,\n  y = x + z\nin y',
         'let a = 取得 in a','let a = Folder.Files("x"), b = Table.SelectRows(a, each [Name] = "n") in b','','   ','// 名前\n']
  reqs=[post(PREVIEW,{'code':c}) for c in codes]
  multi='// A\nlet x = 1, y = x + 1, z = y * 2 in z\n// B\nlet p = A + 1, q = p * 2 in q\n// F\n(n) => n + 1'
  reqs+=[post(PREVIEW,{'code':multi,'query':qn,'step':st}) for qn,st in (('A',None),('A','x'),('A','y'),('A','z'),('A','nope'),('B',None),('B','p'),('B','q'),('F',None),('F','n'),('nope',None),(None,'x'),('',''),('B',''),('A',0))]
  reqs+=[post(PREVIEW,{'code':multi,'name':n}) for n in ('Q','','クエリ名')]
  reqs+=[post(PREVIEW,{'code':'1','full':f}) for f in (True,False,1,0,'x','',None,[],[1],{})]
  reqs+=[post(PREVIEW,{'code':f'Excel.Workbook(File.Contents("{big}"),null,true){{0}}[Data]','full':True}),post(PREVIEW,{'code':f'Csv.Document(File.Contents("{csv}"))','full':True})]
  reqs+=[post(PREVIEW,{'code':5}),post(PREVIEW,{'code':None}),post(PREVIEW,{}),post(PREVIEW,'null'),post(PREVIEW,{'code':'1','query':['a']}),post(PREVIEW,{'code':'1','step':5}),post(PREVIEW,{'code':'1','name':5}),
         post(PREVIEW,{'code':'1'},type='text/plain')]
  used,py,rs=self.lenient('mpr',reqs)
  by=[json.loads(p['body']) for p in py]
  self.assertGreater(used,len(reqs)*0.8,f'{used}/{len(reqs)}')
  ok=[b for b in by if b.get('ok')];bad=[b for b in by if b.get('ok') is False]
  self.assertGreater(len(ok),60);self.assertGreater(len(bad),20)
  # 先頭 200 行での切り詰め・下読みの行数の上限（1000 行）での切り詰めと知らせ
  trunc=[b for b in by if b.get('ok') and b.get('row_count',0)>200]
  self.assertTrue(any(len(b['rows'])==200 for b in trunc))
  self.assertTrue(any(b.get('notes') and 'Excel' not in str(b['notes']) and '1000' in str(b['notes']) for b in by),'下読みの上限の知らせ')
  # 取り出した表を使う式は Python へ回す
  rq=self.rust_q('mprr',[post(PREVIEW,{'code':'let a = 取り出した表 in a'})])
  self.assertEqual(rq[0]['status'],0)


if __name__=='__main__':
 unittest.main()
