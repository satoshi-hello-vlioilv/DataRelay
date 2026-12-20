"""画面の下読み（POST /api/m-query/preview。desktop/core/src/mpreview.rs・段 6-40）が、Python（navi_mrun.preview・navi_web）と同じか。

同じ問い合わせを Python（Flask の試験用の窓口）と Rust の答え口へ送り、答えの JSON を比べる。かかった時間（elapsed・timing）の値だけは測った値なので 0 にして比べる。
式の種類（数・文字・日付・リスト・レコード・表・関数・型・バイナリ・入れ子・誤りのセル）・列の型・先頭 200 行での切り詰め・複数のクエリと選び方・
書き方の誤り・評価の誤り（どのクエリのどのステップか）・足りない名前の知らせ・ファイルとブックを読む式（下読みの行数の上限 1000 での切り詰めと知らせ）を比べる。
後処理の式（取り出した表）は、使っている対象の見本（この PC の post_sample の JSON）を入れて下読みする（対象を指定した場合・クエリから対象を探す場合・見本が無い場合）。
Python と同じと言い切れない物は、Rust が答えず Python へ回る。
実行: python -m unittest tests.test_rust_mpreview -v
"""
import json,os,shutil,sys,tempfile,unittest
from pathlib import Path

sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import test_rust_save,test_rust_writes  # noqa: E402
import golden  # noqa: E402
from test_rust_writes import ASK,NOW,post  # noqa: E402
import test_rust_mxlsx as xl  # noqa: E402
from test_rust_mpostpreview import HEAD,ROWS,TYPES  # noqa: E402
from test_rust_save import MAKE,full_cfg,layout_sql  # noqa: E402

PREVIEW='/api/m-query/preview'
# 試験用の窓口は navi_mrun.datetime を差し替える（isinstance(v, datetime) の判定が変わってしまう）。下読みは時刻を使わないので、差し替えない
ASK=ASK.replace('for m in (app,navi_web,navi_textrun,navi_joinrun,navi_mrun):','for m in (app,navi_web,navi_textrun,navi_joinrun):')


def gold_on():return golden.RECORD or golden.use_gold('test_rust_mpreview')


def path_spans(b,code,root='mpr_books'):
 """式の中に置き場（一時フォルダー）の道が入る式は、字の位置（spans）がその道の長さで変わる（Linux の写しの道と、Windows の長い道）。
 道の始まりより後ろの位置は、道の長さに依る値なので印にそろえる（道の始まりまでの位置〈写しも同じ〉と、道の無い式の位置は、そのまま比べる）。root は式の中の道の始まりを見つける印（一時フォルダーの道）。"""
 at=code.find(root) if isinstance(code,str) else -1
 if at<0 or not isinstance(b,dict):return b
 for q in b.get('queries') or []:
  if isinstance(q,dict) and isinstance(q.get('spans'),list):q['spans']=[[x if x<=at else '<道に依る>' for x in sp] if isinstance(sp,list) else sp for sp in q['spans']]
 return b


def mask(b):
 if gold_on():b=golden.calm_now(b)   # 段 9i: 読ませたフォルダーの一覧に出る、作った・読んだ時刻（流すたびに変わる）は「いま」の印にそろえる
 if isinstance(b,dict):
  if 'elapsed' in b:b['elapsed']=0
  if isinstance(b.get('timing'),dict):b['timing']={k:0 for k in b['timing']}
 return b


class MPreviewParityTest(unittest.TestCase):
 maxDiff=None
 gold_py=True   # 段 9i: 材料の設定の写し・Python の答えを、写し取った物から置く（tests/materials.py）
 gold_dirs=('mpr_books',)   # 読ませるブック・CSV の入力のフォルダー（置き場の外。中身が Python の答えの鍵に入る）

 def gold_calm(self,out):
  """写し取る Python の答え（流すたびに変わる、かかった時間・ファイルの時刻）を、比べる形（0・「いま」の印）に直して残す。"""
  return [dict(p,body=json.dumps(mask(json.loads(p['body'])),ensure_ascii=False)) if isinstance(p,dict) and isinstance(p.get('body'),str) else p for p in out]

 setUpClass=classmethod(test_rust_save.SaveParityTest.setUpClass.__func__)
 tearDownClass=classmethod(test_rust_save.SaveParityTest.tearDownClass.__func__)
 env,paths,py,rust,twin=(getattr(test_rust_save.SaveParityTest,k) for k in ('env','paths','py','rust','twin'))
 exe=property(lambda self:test_rust_save.SaveParityTest.exe)
 make=test_rust_writes.WritesParityTest.make
 rust_q=test_rust_writes.WritesParityTest.rust_q

 @staticmethod
 def code_of(r):
  try:c=json.loads(r.get('body','')).get('code')
  except (ValueError,AttributeError):return None
  return c

 def lenient(self,tag,reqs):
  """Rust が答えた物だけを Python と比べる。答えた数・Python の答え・Rust の答えを返す。"""
  self.make(tag);self.twin(tag,tag+'py',tag+'rs')
  py=self.py(ASK,tag+'py',json.dumps(reqs,ensure_ascii=False),NOW)
  rs=self.rust_q(tag+'rs',reqs);used=0
  for r,p,x in zip(reqs,py,rs):
   if x['status']==0:continue
   code=self.code_of(r)
   self.assertEqual((x['status'],path_spans(mask(json.loads(x['body'].replace(tag+'rs',tag+'py'))),code,str(self.t))),(p['status'],path_spans(mask(json.loads(p['body'])),code,str(self.t))),f'{r.get("body","")[:600]}');used+=1
  return used,py,rs

 def test_path_spans_are_masked_only_after_the_path(self):
  """置き場の道が入る式だけ、道より後ろの位置を印にする。道の前・道の無い式は、そのまま比べる。"""
  a=lambda code,sp:path_spans({'queries':[{'spans':sp}]},code)['queries'][0]['spans']
  self.assertEqual(a('Folder.Files("C:\\tmp\\mpr_books\\files")',[[0,48]]),[[0,'<道に依る>']])
  self.assertEqual(a('Folder.Files("C:\\much\\longer\\tmp\\mpr_books\\files")',[[0,83]]),[[0,'<道に依る>']])
  self.assertEqual(a('1 + 2',[[0,5]]),[[0,5]])
  self.assertEqual(a(None,[[0,5]]),[[0,5]])

 def books(self):
  tmp=self.t/'mpr_books';tmp.mkdir()   # 一時フォルダーの下に置く（鍵と写しの中の場所は <T> に直る。後始末はクラスの一時フォルダーごと）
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
  # 取り出した表を使う式は、見本が見つからなければ Python へ回す（見本の置き場が無い）
  rq=self.rust_q('mprr',[post(PREVIEW,{'code':'let a = 取り出した表 in a'})])
  self.assertEqual(rq[0]['status'],0)

 def test_inputs_from_post_sample(self):
  """取り出した表（後処理の前の見本）を使う式の下読み。見本は対象を指定するか、クエリを後処理に使っている対象から探す。"""
  def sample(**kw):
   d={'headers':HEAD,'rows':ROWS,'total_rows':4321,'types':TYPES,'value':'東京','saved_at':'2026-11-01T09:00:00'};d.update(kw);return json.dumps(d,ensure_ascii=False)
  # j3 は後処理（クエリ Q3）が掛かっていて見本の控えが無い。j5 も同じクエリ。j1 は後処理の手順が掛かっていて控えがある
  samples={'j1':sample(types={},saved_at=None),'j2':sample(),'j5':sample(value=None,total_rows=None,rows=ROWS[:2]),'j4':sample(rows=[['x',5,None,'a','b','1','p','','','','x']])}
  codes=['let a = 取り出した表 in a','取り出した表','let a = 取り出した表 in Table.Sort(a,{{"数量",Order.Descending}})',
         'let a = 取り出した表 in Table.RowCount(a)','let a = 取り出した表 in Table.ColumnNames(a)','let a = 取り出した表 in Table.AddColumn(a,"z",each error "ぼん")',
         '// 補助\nlet a = 取り出した表 in a\n// 本体\nlet b = Table.FirstN(補助, 2) in b','let a = 取り出した表 in zzz','let a = (取り出した表 in a',
         'let a = 取り出した表, b = Table.SelectRows(a, each [数量] > 1) in b','let a = 取り出した表 in a // ' + 'x'*3000]
  reqs=[]
  for c in codes:
   for job,qid in (('j2',''),('j5',''),('j3',''),('j4',''),('',''),('','Q3'),('nope','Q3'),('j2','Q3'),('j1',''),('j1','Q3'),('nope',''),('','nope'),('j2','nope')):
    reqs.append(post(PREVIEW,{'code':c,'sample_job':job,'query_id':qid}))
  reqs+=[post(PREVIEW,{'code':codes[8+1],'sample_job':'j2','query':q,'step':st}) for q,st in ((None,'a'),(None,'b'),('x',None))]
  reqs+=[post(PREVIEW,{'code':codes[6],'sample_job':'j2','query':q,'step':st,'full':f}) for q,st,f in (('補助',None,False),('本体',None,True),('本体','b',False))]
  reqs+=[post(PREVIEW,{'code':codes[0],'sample_job':5}),post(PREVIEW,{'code':codes[0],'sample_job':['j2']}),post(PREVIEW,{'code':codes[0],'sample_job':None,'query_id':'Q3'}),
         post(PREVIEW,{'code':codes[0],'query_id':5})]
  tag='mpi'
  cfg=full_cfg('');cfg['jobs'][2]['post']={'enabled':True,'mode':'query','query_id':'Q3'};cfg['jobs'][4]['post']={'enabled':True,'mode':'query','query_id':'Q3'}
  ins='INSERT INTO m_queries (id,display_order,name,description,code,output_query,updated_at) VALUES(?,?,?,?,?,?,?)'
  self.py(MAKE,tag,json.dumps({'cfg':cfg,'sql':layout_sql()+[[ins,['Q2',1,'使わない','','let a=1 in a','','t']],[ins,['Q3',2,'後処理','','let a=1 in a','','t']]]},ensure_ascii=False))
  self.twin(tag,tag+'py',tag+'rs')
  for n in (tag+'py',tag+'rs'):
   d=self.t/n/'local'/'runtime'/'post_sample';d.mkdir(parents=True,exist_ok=True)
   for jid,txt in samples.items():(d/f'{jid}.json').write_text(txt,encoding='utf-8')
  py=self.py(ASK,tag+'py',json.dumps(reqs,ensure_ascii=False),NOW)
  rs=self.rust_q(tag+'rs',reqs);used=0
  for r,p,x in zip(reqs,py,rs):
   if x['status']==0:continue
   self.assertEqual((x['status'],mask(json.loads(x['body']))),(p['status'],mask(json.loads(p['body']))),r.get('body','')[:300]);used+=1
  by=[json.loads(p['body']) for p in py]
  self.assertGreater(used,len(reqs)*0.5,f'{used}/{len(reqs)}')
  hit=[b for b in by if isinstance(b.get('input_sample'),dict)]
  self.assertGreater(len(hit),40)
  self.assertTrue(any(b['input_sample'].get('job_id')=='j5' for b in hit),'クエリから対象を探した')
  self.assertTrue(any(b['input_sample'].get('job_id')=='j2' and b['input_sample'].get('value')=='東京' for b in hit))
  # クエリ Q3 を後処理に使う対象は j3（控えなし）と j5（控えあり）。先頭の j3 に見本が無くても、次の j5 の見本を使う（Rust が答えた）
  q3=[(r,x) for r,x in zip(reqs,rs) if json.loads(r['body']).get('query_id')=='Q3' and json.loads(r['body']).get('sample_job') in ('',None,'nope') and 'let a = 取り出した表 in a'==json.loads(r['body'])['code']]
  self.assertTrue(q3)
  for r,x in q3:
   self.assertEqual(x['status'],200,r['body']);self.assertEqual(json.loads(x['body'])['input_sample']['job_id'],'j5')
  # 見本が見つからない・読めない物は、Rust は答えず Python へ回す
  gone=[r for r,x in zip(reqs,rs) if x['status']==0]
  self.assertTrue(gone)


if __name__=='__main__':
 unittest.main()
