"""対象の RNE を開いて時間型の管理ポイントとデータ項目を読む（POST /api/period-control-points。desktop/core/src/inspectroutes.rs・段 N3b-3）が、
Python（lib/navi_web.py の period_control_points）と同じ答えを返すか。

  1. 出力ファイルの見出し読み: Python の read_header_names と Rust を、符号化（BOM 付き UTF-8・CP932・UTF-8・どれでもない）・引用符・区切り・
     空の行・SQLite3 の表の選び方・XLSX のシートの選び方と 1 行目の中身の組み合わせで比べる（どの OS でも）。
  2. ルートの手前で終わる場面（RNE の指定が無い・見つからない・接続情報が無い）: Python と同じ問い合わせを流して答えを比べる（どの OS でも）。
  3. DLL を通る場面: Python の NavigatorApi は Windows でしか動かないので、Python との突き合わせは Windows だけ。
     Linux では、同じ偽の DLL（SymNaviA.dll の名前で置く）へ Rust だけで流して、答えの形と、列の控えが残ることを確かめる。
     XLSX の出力は、見出しが文字だけで読める形のときは Rust が答え（2.171.0）、読めない形は Python へ回ること（Rust は答えない）を確かめる。
実行: python -m unittest tests.test_rust_inspectroutes -v
"""
import base64,contextlib,csv,io,json,os,random,sqlite3,subprocess,sys,tempfile,unittest
import openpyxl
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path[:0]=[str(ROOT),str(ROOT/'lib'),str(ROOT/'tests')]
import golden,materials  # noqa: E402
import test_rust_diag as D  # noqa: E402
import test_rust_rnemaster as M  # noqa: E402
from test_rust_config import MAKE  # noqa: E402
from test_rust_navi import fake_dll  # noqa: E402
from test_rust_parity import core_exe  # noqa: E402
from test_rust_writes import post  # noqa: E402


def rust_headers(path,job):
 q=json.dumps({'fn':'header_names','args':{'path':str(path),'job':job}},ensure_ascii=False)+'\n'
 r=subprocess.run([str(core_exe()),'call'],input=q,capture_output=True,text=True,encoding='utf-8',timeout=60)
 assert r.returncode==0,r.stderr[-1500:]
 a=json.loads(r.stdout.strip().splitlines()[-1]);assert a['ok'],a;return a['result']


def file_mark(path):
 """読ませるファイルの中身の控え（鍵用）。XLSX は、書いた時刻や OS の印を除いた、中の物ごとの控え。"""
 return golden._zip_state(path) or golden.file_sha(path)


class HeaderParityTest(unittest.TestCase):
 maxDiff=None

 def py_headers(self,path,job):
  def live():
   import app
   try:return {'names':['' if x is None else str(x) for x in app.read_header_names(path,job)]}   # 列の名前はいつも字（Rust は数・日付の見出しも字で返す）
   except Exception as e:return {'error':type(e).__name__}
  return golden.answer(__name__,'header',{'name':Path(path).name,'job':job,'data':file_mark(path)},None,live)

 def check(self,path,job):
  py=self.py_headers(path,job);rs=rust_headers(path,job)
  if rs.get('error'):return 'refused'   # Rust は理由の文、Python は例外の型の名前なので、理由があることだけを見る
  self.assertEqual(rs,py,f'{Path(path).name} {job}');return 'same'

 def test_csv_and_txt_in_many_encodings(self):
  rnd=random.Random(7)
  heads=[['受注日','品番','数量','得意先'],['a','b','c'],['a,b','c"d','e\nf'],['','x',''],['日本語のみ'],['ｱｲｳ','ﾊﾟｽ','Ａ'],[]]
  with tempfile.TemporaryDirectory() as tmp:
   t=Path(tmp);n=0;passes=0
   for ext,delim in (('csv',','),('txt','\t')):
    for i,h in enumerate(heads):
     for enc in ('utf-8-sig','cp932','utf-8'):
      for body in ('','1,2,3\n','\n','"x\ny",z\n'):
       def q(v):
        return '"'+v.replace('"','""')+'"' if any(c in v for c in (delim,'"','\n','\r')) else v
       line=delim.join(q(v) for v in h)
       for nl in ('\n','\r\n'):
        try:data=(line+nl+body).encode(enc)
        except UnicodeEncodeError:continue
        p=t/f'f{n}.{ext}';n+=1;p.write_bytes(data)
        if self.check(p,{'output_format':ext})=='refused':self.assertIn('error',self.py_headers(p,{'output_format':ext}),'旧 Python が読めた見出しは読む');passes+=1
   # 壊れた並び・BOM だけ・空・符号化できない並び・長い見出し（1 回分を超える）
   for k,data in enumerate([b'',b'\xef\xbb\xbf',b'\xff\xfe\x00',b'a,b\n\x81',b'\x82\xa0\x82',bytes([0x80,0xa0,0xfd]),b'a,"b\n',b'"',b',',b'\n\n',
                            ('x,'*5000+'y\n').encode(),('"'+'あ'*5000+'",b\n').encode('utf-8')]):
    for ext in ('csv','txt'):
     p=t/f'e{k}.{ext}';p.write_bytes(data)
     if self.check(p,{'output_format':ext})=='refused':self.assertIn('error',self.py_headers(p,{'output_format':ext}),'旧 Python が読めた見出しは読む');passes+=1
   self.assertGreater(n,200);self.assertLess(passes,40)

 def test_sqlite3_table_choice(self):
  with tempfile.TemporaryDirectory() as tmp:
   t=Path(tmp)
   def make(name,tables):
    p=t/name
    # with sqlite3.connect() は閉じない（Windows では、開いたままのファイルを一時フォルダーの片付けで消せない）
    with contextlib.closing(sqlite3.connect(p)) as c:
     for tb,cols in tables.items():c.execute('CREATE TABLE "'+tb.replace('"','""')+'" ('+','.join('"'+x.replace('"','""')+'" TEXT' for x in cols)+')')
     c.commit()
    return p
   p=make('a.sqlite3',{'出力':['受注日','品番'],'_更新情報':['x'],'B表':['q','r','s']})
   for table in ('','出力','B表','無い','_更新情報'):self.check(p,{'output_format':'sqlite3','table':table})
   self.check(make('b.sqlite3',{}),{'output_format':'sqlite3'})
   self.check(make('c.sqlite3',{'X更新情報':['a']}),{'output_format':'sqlite3'})   # LIKE の _ は 1 字にあたる
   self.check(make('d.sqlite3',{'t"q':['a','b"c']}),{'output_format':'sqlite3','table':'t"q'})
   bad=t/'bad.sqlite3';bad.write_bytes(b'not a database'*20)
   py=self.py_headers(bad,{'output_format':'sqlite3'});self.assertIn('error',py)
   self.assertTrue(rust_headers(bad,{'output_format':'sqlite3'}).get('error'),'読めない DB は理由を返す')

 def test_other_formats(self):
  with tempfile.TemporaryDirectory() as tmp:
   p=Path(tmp)/'x.accdb';p.write_bytes(b'x')
   self.assertEqual(self.check(p,{'output_format':'accdb'}),'same')
   q=Path(tmp)/'x.xlsx';q.write_bytes(b'x')
   self.assertTrue(rust_headers(q,{'output_format':'xlsx'}).get('error'),'ZIP でない物は理由を返す')
   q.write_bytes(b'PK\x03\x04dummy')
   self.assertTrue(rust_headers(q,{'output_format':'xlsx'}).get('error'),'壊れた ZIP は理由を返す')

 def test_xlsx_headers(self):
  """XLSX の見出し（2.171.0）。数・日付の見出しも含めて、Python（openpyxl の読み取り専用）と同じ名前を返す。"""
  from openpyxl import Workbook
  from openpyxl.cell.rich_text import CellRichText,TextBlock
  from openpyxl.cell.text import InlineFont
  import datetime
  with tempfile.TemporaryDirectory() as tmp:
   t=Path(tmp)
   def book(name,sheets,state=None):
    wb=Workbook();wb.remove(wb.active)
    for sn,cells in sheets:
     ws=wb.create_sheet(sn)
     for (r,c),v in cells.items():ws.cell(row=r,column=c,value=v)
     if state and sn in state:ws.sheet_state=state[sn]
    p=t/name;wb.save(p);return p
   same=pass_=0
   def chk(p,job,expect):
    nonlocal same,pass_
    got=self.check(p,{'output_format':'xlsx',**job});self.assertEqual(got,expect,f'{p.name} {job}')
    same+=got=='same';pass_+=got=='refused'
   two=book('two.xlsx',[('データ',{(1,1):'受注日',(1,2):'品番',(1,3):'数量',(2,1):'x'}),('S2',{(1,1):'別',(1,2):'シート'})])
   for job in ({},{'sheet':'S2'},{'sheet':'データ'},{'sheet':'無い'},{'sheet':None},{'sheet':5},{'sheet':['S2']},{'sheet':''}):chk(two,job,'same')
   special=['a b',' 先頭空白','末尾空白 ','改行\nあり','タブ\tあり','&<>"\'','😀','ｱｲｳ','Ａ１','日本語'*30,'a','a']
   chk(book('special.xlsx',[('s',{(1,i+1):v for i,v in enumerate(special)})]),{},'same')
   chk(book('gap.xlsx',[('s',{(1,3):'c',(1,5):'e',(2,1):'z'})]),{},'same')
   chk(book('blank1.xlsx',[('s',{(1,1):None,(2,1):'z'})]),{},'same')            # 1 行目は空のセルだけ（見出しは 0 個）
   chk(book('row2.xlsx',[('s',{(2,1):'z'})]),{},'same')                              # 1 行目そのものが無い
   chk(book('none.xlsx',[('s',{})]),{},'same')                                      # 空のシート
   chk(book('num.xlsx',[('s',{(1,1):1,(1,2):'a'})]),{},'same')                      # 数の見出し
   chk(book('flt.xlsx',[('s',{(1,1):1.5,(1,2):'a'})]),{},'same')
   chk(book('bool.xlsx',[('s',{(1,1):True,(1,2):'a'})]),{},'same')
   chk(book('date.xlsx',[('s',{(1,1):datetime.date(2026,1,2),(1,2):'a'})]),{},'same')
   chk(book('empty.xlsx',[('s',{(1,1):'',(1,2):'a'})]),{},'same')                 # 空の文字は openpyxl が書かない（空のセル）
   chk(book('esc.xlsx',[('s',{(1,1):'a_x000D_b',(1,2):'a'})]),{},'same')            # エスケープの読み方が分かれる文字
   chk(book('hid.xlsx',[('h',{(1,1):'隠れ'}),('v',{(1,1):'見える'})],{'h':'hidden'}),{},'same')
   chk(book('hid2.xlsx',[('h',{(1,1):'隠れ'}),('v',{(1,1):'見える'})],{'h':'hidden'}),{'sheet':'h'},'same')
   chk(book('dup.xlsx',[('d',{(1,1):'a'}),('e',{(1,1):'b'})]),{'sheet':'e'},'same')
   # 飾り文字（リッチテキスト）。openpyxl は読むとき飾りを落として文字をつなぐ
   wb=Workbook();ws=wb.active;ws['A1']=CellRichText('赤',TextBlock(InlineFont(b=True),'太字'),'普通');ws['B1']='b'
   rich=t/'rich.xlsx';wb.save(rich);chk(rich,{},'same')
   # このアプリが書く XLSX（インラインの文字）
   def direct_book(p,*a):
    def live():
     import navi_xlsx
     navi_xlsx.write_xlsx_direct(p,*a);return materials.calm_zip(base64.b64encode(p.read_bytes()).decode())
    p.write_bytes(base64.b64decode(golden.answer(__name__,'book',{'name':p.name,'args':a},None,live)))
   direct=t/'direct.xlsx';direct_book(direct,'集計',['受注日','品番','数量','得意先'],[['2026-01-01','A','1','東京']])
   chk(direct,{},'same')
   direct2=t/'direct2.xlsx';direct_book(direct2,'数',['n','d'],[[1,'2026-01-01']],{'n':'int','d':'date'})
   chk(direct2,{},'same')
   big=t/'wide.xlsx';chk(book('wide.xlsx',[('w',{(1,i):f'列{i}' for i in range(1,301)})]),{},'same')
   self.assertGreaterEqual(same,23);self.assertEqual(pass_,0)


TEMP_NAMED=('local/work/read-cache/','local/runtime/split_baseline/')   # 名前が一時フォルダーの道から決まる控え（写しに入れない）


class RouteParityTest(M.RneMasterParityTest):
 gold_drop=TEMP_NAMED
 for _n in [n for n in dir(M.RneMasterParityTest) if n.startswith('test_')]:locals()[_n]=None
 del _n

 def base(self,name,vault=True,with_dll=True):
  sh=self.t/'shared';(sh/'out').mkdir(parents=True,exist_ok=True);(sh/'dll').mkdir(exist_ok=True)
  rne=sh/'cats.RNE';rne.write_text('x',encoding='utf-8');materials.settime(rne)
  dll=sh/'dll'/'SymNaviA.dll'
  if not dll.exists():dll.write_bytes(fake_dll().read_bytes())
  out=sh/'out'
  (out/'j_csv.csv').write_bytes('受注日,品番,数量,得意先\n1,2,3,4\n'.encode('cp932'))
  (out/'j_dup.csv').write_bytes('a,b,a,a,c,c\n1,2,3,4,5,6\n'.encode('utf-8-sig'))
  if not (out/'j_sq.sqlite3').exists():
   with contextlib.closing(sqlite3.connect(out/'j_sq.sqlite3')) as c:
    c.execute('CREATE TABLE "出力" ("売上" TEXT,"数量" TEXT)');c.commit()
  book=openpyxl.Workbook();book.active.append(['受注日','品番']);book.active.append(['2026-01-05','A']);book.save(out/'j_xlsx.xlsx')
  def job(k,fmt,**kw):
   return dict({'id':f'j_{k}','name':f'名{k}','enabled':True,'rne_path':str(rne),'rne':rne.name,'output_format':fmt,'output_file':f'j_{k}.{fmt}',
                'output_folder':str(out)},**kw)
  jobs=[job('none','csv'),job('csv','csv'),job('dup','csv'),job('sq','sqlite3',table='出力'),job('xlsx','xlsx'),
        dict(job('gone','csv'),rne_path=str(sh/'無い.RNE'),rne='無い.RNE')]
  cfg={'rne_folder':str(sh),'jobs':jobs,'settings':{},'navigator_api_dll':str(dll) if with_dll else ''}
  self.py(MAKE,name,json.dumps({'cfg':cfg,'sql':[]},ensure_ascii=False))
  return rne

 def vault(self,name,user='ok'):
  (self.t/name/'s.json').write_text(json.dumps({'user':user,'password':'pw','server':'','profiles':[],'origin':'form'},ensure_ascii=False),encoding='utf-8')

 cp932=False

 def env(self,name):
  # Python の子は OS の既定のコードページ（英語版の CI では cp1252）を使う。Python と比べる試験では Rust も OS の既定のまま。
  # Rust だけで流す試験は、日本語の項目名を確かめるので、日本語の Windows と同じ cp932 に固定する
  e=super().env(name)
  if self.cp932:e['NAVI_TEST_CODEPAGE']='cp932'
  return e

 def reqs(self,*bodies,master=True):
  # 列の控えが残ったかは rne-master が読む（控えの時刻は Python が現在時刻・Rust が固定の時刻なので、DLL を通る突き合わせからは外す）
  return [post('/api/period-control-points',b) for b in bodies]+([post('/api/rne-master',{'job_id':'j_csv'})] if master else [])

 def test_answers_before_the_dll(self):
  rne=self.base('b1',with_dll=False);self.twin('b1','b1py','b1rs')
  reqs=self.reqs({},{'rne_path':'  '},{'rne_path':str(self.t/'shared'/'無い.RNE')},{'job_id':'j_gone'},{'rne_path':str(rne)},{'job_id':'j_csv'})
  py=self.py(M.D.DIAG_ASK,'b1py',json.dumps(reqs,ensure_ascii=False),M.D.NOW);rs=self.rust('b1rs',reqs)
  for i,(q,p,x) in enumerate(zip(reqs,py,rs)):
   self.assertNotEqual(x['status'],0,f'Rust が答えなかった: {i} {q["body"]}')
   self.assertEqual((x['status'],json.loads(x['body'])),(p['status'],p['body'] if not isinstance(p['body'],str) else json.loads(p['body'])),f'{i}: {q["body"]}')
  bodies=[json.loads(x['body']) for x in rs]
  self.assertEqual(bodies[0],{'ok':False,'error':'RNEファイルを指定してください'})
  self.assertIn('見つかりません',bodies[2]['error']);self.assertIn('接続情報が登録されていません',bodies[4]['error'])

 def test_rust_alone_through_the_fake_dll(self):
  self.cp932=True
  rne=self.base('b2');self.vault('b2')
  reqs=self.reqs({'job_id':'j_none'},{'job_id':'j_csv'},{'job_id':'j_dup'},{'job_id':'j_sq'},{'rne_path':str(rne)},{'job_id':'j_xlsx'})
  rs=self.rust('b2',reqs)
  b=[json.loads(x['body']) if x['status'] else None for x in rs]
  self.assertTrue(all(x and x['ok'] for x in b[:5]),[x and x.get('error') for x in b[:5]])
  self.assertTrue(b[5]['ok'],b[5]);self.assertEqual((b[5]['output_columns'],b[5]['output_column_error']),(['受注日','品番'],''),'XLSX の出力の見出し')
  self.assertEqual(b[0]['output_columns'],[]);self.assertEqual(b[0]['output_column_error'],'まだ出力ファイルがありません（1回実行すると列名が読めます）')
  self.assertEqual(b[1]['output_columns'],['受注日','品番','数量','得意先']);self.assertTrue(b[1]['output_column_source'].endswith('j_csv.csv'))
  self.assertEqual([d['name'] for d in b[2]['duplicates']],['a','c']);self.assertEqual([d['count'] for d in b[2]['duplicates']],[3,2])
  self.assertEqual(b[3]['output_columns'],['売上','数量'])
  self.assertEqual(b[4]['output_column_error'],'保存済みの対象を編集すると、直近の出力から列名を読み取れます')
  # 名前の付いた数（未命名の点は「管理ポイント#1」）と、既知の列名（控えがあるときだけ、外せる列・残す列が変わる）
  self.assertEqual((b[1]['control_point_named'],b[1]['count'],b[1]['data_item_named'],b[1]['data_item_count']),(6,7,4,6))
  self.assertEqual(b[0]['layout']['removable'],['売上','数量','データ項目#3'],'控えが無いうちは、データ欄のすべて')
  self.assertEqual(b[2]['layout']['removable'],['数量'],'控え（直前の出力の見出し）があると、その列名で見分ける')
  for k in ('points','time_points','data_items','layout'):self.assertIn(k,b[1])
  self.assertTrue(b[1]['time_count']>=1 and b[1]['count']>=b[1]['time_count'],b[1]['count'])
  self.assertTrue(b[1]['column_split_ready'])
  # 見出しが読めたので、列の控えが残っている（rne-master が読む）
  self.assertNotEqual(rs[6]['status'],0,'rne-master も Rust が答える')
  master=json.loads(rs[6]['body']);self.assertTrue(master.get('ok'),master)
  cache=master['master']['columns']   # 控えは RNE ごとに 1 件。同じ RNE の最後の書き込み（XLSX の出力）が残る
  self.assertEqual((cache['have'],cache['source'],cache['list']),(True,'output',['受注日','品番']),cache)

 @unittest.skipUnless(os.name=='nt','Python の NavigatorApi は Windows でしか動かない。DLL を通る場面の突き合わせは Windows の CI だけ')
 def test_matches_python_through_the_fake_dll(self):
  rne=self.base('b3');self.vault('b3');self.twin('b3','b3py','b3rs')
  self.vault('b3py');self.vault('b3rs')
  reqs=self.reqs({'job_id':'j_none'},{'job_id':'j_csv'},{'job_id':'j_dup'},{'job_id':'j_sq'},{'rne_path':str(rne)},master=False)
  py=self.py(M.D.DIAG_ASK,'b3py',json.dumps(reqs,ensure_ascii=False),M.D.NOW);rs=self.rust('b3rs',reqs)
  for i,(q,p,x) in enumerate(zip(reqs,py,rs)):
   self.assertNotEqual(x['status'],0,f'Rust が答えなかった: {i} {q["body"]}')
   pb=p['body'] if not isinstance(p['body'],str) else json.loads(p['body'])
   xb=json.loads(x['body'])
   for side in (pb,xb):
    if isinstance(side,dict):
     for k in ('output_column_source',):side.pop(k,None)
   self.assertEqual((x['status'],xb),(p['status'],pb),f'{i}: {q["body"]}')





class ColumnPlanParityTest(M.RneMasterParityTest):
 gold_drop=TEMP_NAMED
 gold_calm=staticmethod(lambda out:materials.calm_bodies(out,lambda b:b.update(elapsed=0) if isinstance(b,dict) and 'elapsed' in b else None))   # 所要秒は流すたびに違う（比べるときも外す）
 """POST /api/column-plan。控えに分類が在る場面（RNE を開かずに答えられる）は Python と丸ごと比べる。
 RNE を開く場面（控えが無い・分類が無い・取り直し・更新された）は、Python と同じ理由で止まること（接続情報が無い）を比べ、
 偽の DLL を通る場面は Rust だけで流す（Python と比べるのは Windows だけ）。"""
 for _n in [n for n in dir(M.RneMasterParityTest) if n.startswith('test_')]:locals()[_n]=None
 del _n

 COLS=['受注日','品番','数量','得意先']
 cp932=False

 def env(self,name):
  # Rust だけで流す試験は日本語の項目名を確かめるので、日本語の Windows と同じ cp932 に固定する（Python と比べる試験は OS の既定のまま）
  e=super().env(name)
  if self.cp932:e['NAVI_TEST_CODEPAGE']='cp932'
  return e

 def plan_base(self,name,with_dll=False,vault=False):
  sh=self.t/'shared';(sh/'out').mkdir(parents=True,exist_ok=True);(sh/'dll').mkdir(exist_ok=True)
  out=sh/'out'
  rows=[[('' if (i+j)%3==0 else f'値{i}-{j}') for j in range(4)] for i in range(30)]
  def csv_bytes(header,enc='cp932'):
   buf=io.StringIO();w=csv.writer(buf,lineterminator='\r\n');w.writerow(header);w.writerows(rows);return buf.getvalue().encode(enc)
  (out/'a.csv').write_bytes(csv_bytes(self.COLS))
  DUP=['a','b','a','c','d','e','f','g']
  # データ量の上限（1 パートあたり最低 0.1MB）に当たらないよう、同名の列のファイルだけ大きくする（同名の列の規則が効くかを見るため）
  big=io.StringIO();bw=csv.writer(big,lineterminator='\r\n');bw.writerow(DUP);bw.writerows([[('v'*2000 if (i+j)%3 else '') for j in range(8)] for i in range(60)])
  (out/'dup.csv').write_bytes(big.getvalue().encode('cp932'))
  if not (out/'s.sqlite3').exists():
   with contextlib.closing(sqlite3.connect(out/'s.sqlite3')) as c:
    c.execute('CREATE TABLE "出力" ("売上" TEXT,"数量" TEXT)')
    for i in range(12):c.execute('INSERT INTO "出力" VALUES (?,?)',(f'v{i}' if i%2 else '',str(i)*(i%4)))
    c.commit()
  def sig(p):
   st=Path(p).stat();return str(st.st_mtime_ns),st.st_size
  def rne_of(k):
   p=sh/f'p_{k}.RNE';p.write_bytes(('x'*(10+len(k))).encode());materials.settime(p);return p
  materials.settle(out)
  specs={'cache':('a.csv','csv'),'dup':('dup.csv','csv'),'sq':('s.sqlite3','sqlite3'),'none':('無い.csv','csv'),'stale':('a.csv','csv'),
         'nocache':('a.csv','csv'),'noclass':('a.csv','csv'),'incompat':('a.csv','csv')}
  jobs=[];sql=[];files={}
  for k,(of,fmt) in specs.items():
   p=rne_of(k);files[k]=p
   jobs.append({'id':f'j_{k}','name':f'名{k}','enabled':True,'rne_path':str(p),'rne':p.name,'output_format':fmt,'output_file':of,'output_folder':str(out)})
  jobs.append({'id':'j_gone','name':'名gone','enabled':True,'rne_path':str(sh/'無い.RNE'),'rne':'別名.RNE','output_format':'csv','output_file':'a.csv','output_folder':str(out)})
  cols={'cache':self.COLS,'dup':DUP,'sq':['売上','数量'],'none':self.COLS,'stale':self.COLS,'noclass':self.COLS,'incompat':self.COLS}
  for k,columns in cols.items():
   p=files[k];m,s_=sig(p)
   classify=[] if k=='noclass' else [{'name':c,'removable':i%2==0,'locate':'データ' if i%2==0 else '表側など'} for i,c in enumerate(columns)]
   sql.append(["INSERT INTO rne_columns(rne_key,rne_path,rne_mtime_ns,rne_size,columns_json,classify_json,condition_json,column_count,row_count,source,job_id,job_name,captured_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?)",
               [M.rne_key(p),str(p),'1' if k=='stale' else m,1 if k=='stale' else s_,json.dumps(columns,ensure_ascii=False),json.dumps(classify,ensure_ascii=False),
                json.dumps(['受注日','工場'],ensure_ascii=False),len(columns),30,'output',f'j_{k}',f'名{k}','2026-11-01T10:00:00']])
  for k in ('cache','dup','sq','incompat'):
   sql.append(["INSERT INTO rne_timing(rne_key,rne_path,execute_seconds,save_seconds,total_seconds,rows,cols,measured_at) VALUES(?,?,?,?,?,?,?,?)",[M.rne_key(files[k]),str(files[k]),12.5,20.0,40.0,1000,4,'2026-11-01T11:00:00']])
  for k in ('cache','dup','sq'):
   for parts,sp,det,met in ((2,1.4,'',json.dumps({'normal_bytes':4_000_000,'normal_save':20.0,'parts':[{'save':11.0,'bytes':2_400_000},{'save':9.0,'bytes':2_000_000}]})),
                            (3,1.1,'',''),(2,0.9,'race:x',''),(4,1.6,'',json.dumps({'race':True}))):
    sql.append(["INSERT INTO split_trials(rne_key,rne_path,parts,observed_speedup,identical,detail,metrics,tried_at) VALUES(?,?,?,?,?,?,?,?)",
                [M.rne_key(files[k]),str(files[k]),parts,sp,1,det,met,'2026-11-02T10:00:00']])
  sql.append(["INSERT INTO split_trials(rne_key,rne_path,parts,observed_speedup,identical,detail,metrics,tried_at) VALUES(?,?,?,?,?,?,?,?)",
              [M.rne_key(files['incompat']),str(files['incompat']),2,None,0,'rowset: 食い違い','','2026-11-02T10:00:00']])
  for k,mt in (('cache',{'transfer_bytes':123456}),('dup',{'transfer_bytes':999,'split_parts':2})):
   sql.append(["INSERT OR REPLACE INTO job_runs(job_id,job_name,finished_at,status,trigger,detail,rows,cols,output_file,updated_at,metrics) VALUES(?,?,?,?,?,?,?,?,?,?,?)",
               [f'j_{k}',f'名{k}','t','ok','manual','',30,4,specs[k][0],'t',json.dumps(mt)]])
  p=files['cache'];m,s_=sig(p)
  sql.append(["INSERT INTO split_plans(rne_key,mode,parts,rne_path,rne_mtime_ns,rne_size,columns_json,plan_json,keys_json,anchors_json,row_json,observed_speedup,rows,cols,source,proven_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
              [M.rne_key(p),'column',2,str(p),m,s_,json.dumps(self.COLS,ensure_ascii=False),json.dumps([{'index':1,'keep':['数量'],'drop':[]},{'index':2,'keep':['品番'],'drop':[]}]),
               json.dumps(['受注日']),'[]','{}',1.5,1000,4,'影実行','2026-11-01T12:00:00']])
  dll=sh/'dll'/'SymNaviA.dll'
  if not dll.exists():dll.write_bytes(fake_dll().read_bytes())
  cfg={'rne_folder':str(sh),'jobs':jobs,'settings':{'api_parallel_lines':12,'api_parallel_max_lines':4,'split_min_part_mb':0.1},'navigator_api_dll':str(dll) if with_dll else ''}
  self.py(MAKE,name,json.dumps({'cfg':cfg,'sql':sql},ensure_ascii=False))
  if vault:(self.t/name/'s.json').write_text(json.dumps({'user':'ok','password':'pw','server':'','profiles':[],'origin':'form'},ensure_ascii=False),encoding='utf-8')
  return files

 def req(self,**b):
  return post('/api/column-plan',b)

 @staticmethod
 def norm(b):
  if isinstance(b,dict):b.pop('elapsed',None)
  return b

 def test_answers_from_the_cache_match_python(self):
  self.plan_base('c1');self.twin('c1','c1py','c1rs')
  reqs=[self.req(job_id=k) for k in ('cache','dup','sq','none')]+[self.req(job_id='j_cache',force=False),self.req(),self.req(job_id='j_gone'),self.req(job_id='j_無い')]
  reqs=[self.req(job_id=f'j_{k}') for k in ('cache','dup','sq','none')]+[self.req(),self.req(job_id='j_gone'),self.req(job_id='j_無い')]
  py=self.py(M.D.DIAG_ASK,'c1py',json.dumps(reqs,ensure_ascii=False),M.D.NOW);rs=self.rust('c1rs',reqs)
  seen=[]
  for i,(q,p,x) in enumerate(zip(reqs,py,rs)):
   self.assertNotEqual(x['status'],0,f'Rust が答えなかった: {i} {q["body"]}')
   pb=p['body'] if not isinstance(p['body'],str) else json.loads(p['body']);xb=json.loads(x['body'])
   self.assertEqual((x['status'],self.norm(xb)),(p['status'],self.norm(pb)),f'{i}: {q["body"]}')
   seen.append(xb)
  self.assertTrue(seen[0]['ok'] and seen[0]['source']=='cache' and seen[0]['basis']=='classify')
  self.assertTrue(seen[1]['duplicates'] and seen[1]['recommended_parts']==1,'同名の列があれば分割しない')
  self.assertTrue(any(d['parts']>1 and d['predicted']<0.9 for d in seen[1]['gain_detail']),'同名の列が無ければ分割を勧める見込みのデータ')
  self.assertTrue(seen[0]['link']['samples']>=1 and seen[0]['recommended_parts']>=1)
  self.assertTrue(seen[0]['anchors'] is not None and seen[0]['payload']['unit']=='bytes','出力ファイルの重みを数えた')
  self.assertIn('見つかりません',seen[5]['error']);self.assertEqual(seen[4]['error'],'保存済みの対象を選んでください')

 def test_cases_that_open_the_rne_stop_for_the_same_reason(self):
  self.plan_base('c2');self.twin('c2','c2py','c2rs')
  reqs=[self.req(job_id='j_nocache'),self.req(job_id='j_stale'),self.req(job_id='j_noclass'),self.req(job_id='j_cache',force=True),self.req(job_id='j_none',allow_probe=True)]
  py=self.py(M.D.DIAG_ASK,'c2py',json.dumps(reqs,ensure_ascii=False),M.D.NOW);rs=self.rust('c2rs',reqs)
  for i,(q,p,x) in enumerate(zip(reqs,py,rs)):
   self.assertNotEqual(x['status'],0,f'Rust が答えなかった: {i} {q["body"]}')
   pb=p['body'] if not isinstance(p['body'],str) else json.loads(p['body']);xb=json.loads(x['body'])
   self.assertEqual((x['status'],self.norm(xb)),(p['status'],self.norm(pb)),f'{i}: {q["body"]}')
   if i<4:self.assertFalse(xb['ok']);self.assertIn('接続情報が登録されていません',xb['error'])
   else:self.assertTrue(xb['ok'],'控えに列が在れば、probe を許しても RNE は開かない')

 def test_rust_alone_through_the_fake_dll(self):
  self.cp932=True
  self.plan_base('c3',with_dll=True,vault=True)
  reqs=[self.req(job_id='j_nocache'),self.req(job_id='j_stale'),self.req(job_id='j_noclass'),self.req(job_id='j_cache',force=True),self.req(job_id='j_none',allow_probe=True)]
  rs=self.rust('c3',reqs)
  b=[json.loads(x['body']) for x in rs]
  for i,x in enumerate(b):self.assertTrue(x['ok'],(i,x.get('error')))
  self.assertEqual(b[0]['source'],'output');self.assertEqual(b[0]['columns'],self.COLS);self.assertEqual(b[0]['basis'],'layout')
  self.assertEqual(b[0]['cache_state'],'miss');self.assertEqual(b[1]['cache_state'],'stale');self.assertIn('RNEが更新されていたため取り直しました',b[1]['notes'])
  self.assertEqual(b[0]['removable'],['数量']);self.assertEqual(b[0]['fixed'],['受注日','品番','得意先'])
  self.assertEqual([x['removable'] for x in b[0]['classify']],[False,False,True,False])
  self.assertEqual(b[3]['source'],'output','force は控えを使わず取り直す')
  self.assertEqual(b[4]['columns'],self.COLS)
  # 保存された: 次の問い合わせは控えから答える
  again=json.loads(self.rust('c3',[self.req(job_id='j_nocache')])[0]['body'])
  self.assertEqual((again['source'],again['cache_state']),('cache','hit'))
  self.assertEqual(again['basis'],'classify','分類も保存されたので、RNE を開かずに答える')
  self.assertEqual([x['removable'] for x in again['classify']],[False,False,True,False])
  master=json.loads(self.rust('c3',[post('/api/rne-master',{'job_id':'j_nocache'})])[0]['body'])['master']['columns']
  self.assertEqual(master['condition'],len(b[0]['layout']['condition']),'条件欄の項目も保存された')

 @unittest.skipUnless(os.name=='nt','Python の NavigatorApi は Windows でしか動かない。DLL を通る場面の突き合わせは Windows の CI だけ')
 def test_matches_python_through_the_fake_dll(self):
  self.plan_base('c4',with_dll=True,vault=True);self.twin('c4','c4py','c4rs')
  for n in ('c4py','c4rs'):
   (self.t/n/'s.json').write_text(json.dumps({'user':'ok','password':'pw','server':'','profiles':[],'origin':'form'},ensure_ascii=False),encoding='utf-8')
  reqs=[self.req(job_id='j_nocache'),self.req(job_id='j_stale'),self.req(job_id='j_noclass'),self.req(job_id='j_cache',force=True),self.req(job_id='j_none',allow_probe=True)]
  py=self.py(M.D.DIAG_ASK,'c4py',json.dumps(reqs,ensure_ascii=False),M.D.NOW);rs=self.rust('c4rs',reqs)
  for i,(q,p,x) in enumerate(zip(reqs,py,rs)):
   self.assertNotEqual(x['status'],0,f'Rust が答えなかった: {i} {q["body"]}')
   pb=p['body'] if not isinstance(p['body'],str) else json.loads(p['body']);xb=json.loads(x['body'])
   self.assertEqual((x['status'],self.norm(xb)),(p['status'],self.norm(pb)),f'{i}: {q["body"]}')

 def rsp(self,**b):
  return post('/api/row-split-plan',b)

 def test_row_split_plan_matches_python_without_login(self):
  self.plan_base('r1');self.twin('r1','r1py','r1rs')
  reqs=[self.rsp(job_id=k) for k in ('j_cache','j_dup','j_sq','j_none','j_nocache','j_stale')]+[
        self.rsp(job_id='j_cache',parts=3),self.rsp(job_id='j_cache',parts='4'),self.rsp(job_id='j_cache',parts=99),self.rsp(job_id='j_cache',parts=0),
        self.rsp(job_id='j_cache',row_axis_mode='balanced'),self.rsp(job_id='j_cache',row_axis_mode='name',row_axis_name='得意先'),
        self.rsp(job_id='j_cache',row_column='数量'),self.rsp(),self.rsp(job_id='j_gone'),self.rsp(job_id='j_cache',probe=True)]
  py=self.py(M.D.DIAG_ASK,'r1py',json.dumps(reqs,ensure_ascii=False),M.D.NOW);rs=self.rust('r1rs',reqs)
  seen=[]
  for i,(q,p,x) in enumerate(zip(reqs,py,rs)):
   self.assertNotEqual(x['status'],0,f'Rust が答えなかった: {i} {q["body"]}')
   pb=p['body'] if not isinstance(p['body'],str) else json.loads(p['body']);xb=json.loads(x['body'])
   self.assertEqual((x['status'],self.norm(xb)),(p['status'],self.norm(pb)),f'{i}: {q["body"]}')
   seen.append(xb)
  c=seen[0]
  self.assertTrue(c['ok'] and c['columns']==4 and c['candidates'],'候補が出る');self.assertIn('接続情報が登録されていません',c['axes_error'])
  self.assertTrue(any(x.get('candidate_error','').startswith('直近の出力ファイルがありません') for x in seen),'出力が無い対象')
  self.assertTrue(any(x.get('candidate_error','').startswith('列定義が未取得') for x in seen),'控えが無い対象')

 def test_row_split_plan_rust_alone_through_the_fake_dll(self):
  self.cp932=True
  self.plan_base('r2',with_dll=True,vault=True)
  rs=self.rust('r2',[self.rsp(job_id='j_cache'),self.rsp(job_id='j_cache',row_axis_mode='balanced'),self.rsp(job_id='j_nocache')])
  b=[json.loads(x['body']) for x in rs]
  for i,x in enumerate(b):self.assertTrue(x['ok'],(i,x.get('error')))
  self.assertEqual(b[0]['axes_error'],'');self.assertTrue(b[0]['axes'],'軸が読めた')
  self.assertTrue(all('usable' in a and 'reason' in a and 'rank' in a for a in b[0]['axes']))
  self.assertEqual(b[0]['axis_mode'],'first');self.assertTrue(b[0]['axis'] is None or b[0]['axis']['usable'])
  self.assertEqual(b[1]['axis_mode'],'balanced')
  self.assertEqual(b[2]['candidate_error'][:6],'列定義が未取得'[:6])
  # 軸の一覧が控えに残った（rne-master が読む）
  master=json.loads(self.rust('r2',[post('/api/rne-master',{'job_id':'j_cache'})])[0]['body'])['master']['axes']
  self.assertTrue(master['have'] and master['count']>=1,master)

 @unittest.skipUnless(os.name=='nt','Python の NavigatorApi は Windows でしか動かない。DLL を通る場面の突き合わせは Windows の CI だけ')
 def test_row_split_plan_matches_python_through_the_fake_dll(self):
  self.plan_base('r3',with_dll=True,vault=True);self.twin('r3','r3py','r3rs')
  for n in ('r3py','r3rs'):
   (self.t/n/'s.json').write_text(json.dumps({'user':'ok','password':'pw','server':'','profiles':[],'origin':'form'},ensure_ascii=False),encoding='utf-8')
  reqs=[self.rsp(job_id='j_cache'),self.rsp(job_id='j_cache',row_axis_mode='balanced'),self.rsp(job_id='j_dup'),self.rsp(job_id='j_nocache')]
  py=self.py(M.D.DIAG_ASK,'r3py',json.dumps(reqs,ensure_ascii=False),M.D.NOW);rs=self.rust('r3rs',reqs)
  for i,(q,p,x) in enumerate(zip(reqs,py,rs)):
   self.assertNotEqual(x['status'],0,f'Rust が答えなかった: {i} {q["body"]}')
   try:pb=p['body'] if not isinstance(p['body'],str) else json.loads(p['body']);xb=json.loads(x['body'])
   except ValueError:self.fail(f'JSON ではない答え {i}: {q["body"]}\n  Python: status={p["status"]} body={str(p["body"])[:600]!r}\n  Rust: status={x["status"]} body={str(x["body"])[:600]!r}\n  Python の標準エラー: {getattr(self,"py_stderr","")[-2500:]}')
   self.assertEqual((x['status'],self.norm(xb)),(p['status'],self.norm(pb)),f'{i}: {q["body"]}')


if __name__=='__main__':
 unittest.main()
