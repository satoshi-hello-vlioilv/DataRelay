"""対象の RNE を開いて時間型の管理ポイントとデータ項目を読む（POST /api/period-control-points。desktop/core/src/inspectroutes.rs・段 N3b-3）が、
Python（lib/navi_web.py の period_control_points）と同じ答えを返すか。

  1. 出力ファイルの見出し読み: Python の read_header_names と Rust を、符号化（BOM 付き UTF-8・CP932・UTF-8・どれでもない）・引用符・区切り・
     空の行・SQLite3 の表の選び方の組み合わせで比べる（どの OS でも）。
  2. ルートの手前で終わる場面（RNE の指定が無い・見つからない・接続情報が無い）: Python と同じ問い合わせを流して答えを比べる（どの OS でも）。
  3. DLL を通る場面: Python の NavigatorApi は Windows でしか動かないので、Python との突き合わせは Windows だけ。
     Linux では、同じ偽の DLL（SymNaviA.dll の名前で置く）へ Rust だけで流して、答えの形と、列の控えが残ることを確かめる。
     XLSX の出力は Rust ではまだ読めないので、Python へ回ること（Rust は答えない）を確かめる。
実行: python -m unittest tests.test_rust_inspectroutes -v
"""
import contextlib,json,os,random,sqlite3,subprocess,sys,tempfile,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path[:0]=[str(ROOT),str(ROOT/'lib'),str(ROOT/'tests')]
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


class HeaderParityTest(unittest.TestCase):
 maxDiff=None

 def py_headers(self,path,job):
  import app
  try:return {'names':list(app.read_header_names(path,job))}
  except Exception as e:return {'error':type(e).__name__}

 def check(self,path,job):
  py=self.py_headers(path,job);rs=rust_headers(path,job)
  if rs.get('pass'):return 'pass'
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
        if self.check(p,{'output_format':ext})=='pass':passes+=1
   # 壊れた並び・BOM だけ・空・符号化できない並び・長い見出し（1 回分を超える）
   for k,data in enumerate([b'',b'\xef\xbb\xbf',b'\xff\xfe\x00',b'a,b\n\x81',b'\x82\xa0\x82',bytes([0x80,0xa0,0xfd]),b'a,"b\n',b'"',b',',b'\n\n',
                            ('x,'*5000+'y\n').encode(),('"'+'あ'*5000+'",b\n').encode('utf-8')]):
    for ext in ('csv','txt'):
     p=t/f'e{k}.{ext}';p.write_bytes(data)
     if self.check(p,{'output_format':ext})=='pass':passes+=1
   self.assertGreater(n,200);self.assertLess(passes,40,'Rust が Python へ回すのは、見出しが 1 回分に収まらない例だけ')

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
   self.assertTrue(rust_headers(bad,{'output_format':'sqlite3'}).get('pass'),'読めない DB は Python へ回す')

 def test_other_formats(self):
  with tempfile.TemporaryDirectory() as tmp:
   p=Path(tmp)/'x.accdb';p.write_bytes(b'x')
   self.assertEqual(self.check(p,{'output_format':'accdb'}),'same')
   q=Path(tmp)/'x.xlsx';q.write_bytes(b'x')
   self.assertTrue(rust_headers(q,{'output_format':'xlsx'}).get('pass'))


class RouteParityTest(M.RneMasterParityTest):
 for _n in [n for n in dir(M.RneMasterParityTest) if n.startswith('test_')]:locals()[_n]=None
 del _n

 def base(self,name,vault=True,with_dll=True):
  sh=self.t/'shared';(sh/'out').mkdir(parents=True,exist_ok=True);(sh/'dll').mkdir(exist_ok=True)
  rne=sh/'cats.RNE';rne.write_text('x',encoding='utf-8')
  dll=sh/'dll'/'SymNaviA.dll'
  if not dll.exists():dll.write_bytes(fake_dll().read_bytes())
  out=sh/'out'
  (out/'j_csv.csv').write_bytes('受注日,品番,数量,得意先\n1,2,3,4\n'.encode('cp932'))
  (out/'j_dup.csv').write_bytes('a,b,a,a,c,c\n1,2,3,4,5,6\n'.encode('utf-8-sig'))
  if not (out/'j_sq.sqlite3').exists():
   with contextlib.closing(sqlite3.connect(out/'j_sq.sqlite3')) as c:
    c.execute('CREATE TABLE "出力" ("売上" TEXT,"数量" TEXT)');c.commit()
  (out/'j_xlsx.xlsx').write_bytes(b'PK\x03\x04dummy')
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
  py=self.py(M.D.DIAG_ASK,'b1py',json.dumps(reqs),M.D.NOW);rs=self.rust('b1rs',reqs)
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
  self.assertEqual(rs[5]['status'],0,'XLSX の出力は Python へ回す（Rust は答えない）')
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
  cache=master['master']['columns']   # 控えは RNE ごとに 1 件。同じ RNE の最後の書き込み（SQLite の出力）が残る
  self.assertEqual((cache['have'],cache['source'],cache['list']),(True,'output',['売上','数量']),cache)

 @unittest.skipUnless(os.name=='nt','Python の NavigatorApi は Windows でしか動かない。DLL を通る場面の突き合わせは Windows の CI だけ')
 def test_matches_python_through_the_fake_dll(self):
  rne=self.base('b3');self.vault('b3');self.twin('b3','b3py','b3rs')
  self.vault('b3py');self.vault('b3rs')
  reqs=self.reqs({'job_id':'j_none'},{'job_id':'j_csv'},{'job_id':'j_dup'},{'job_id':'j_sq'},{'rne_path':str(rne)},master=False)
  py=self.py(M.D.DIAG_ASK,'b3py',json.dumps(reqs),M.D.NOW);rs=self.rust('b3rs',reqs)
  for i,(q,p,x) in enumerate(zip(reqs,py,rs)):
   self.assertNotEqual(x['status'],0,f'Rust が答えなかった: {i} {q["body"]}')
   pb=p['body'] if not isinstance(p['body'],str) else json.loads(p['body'])
   xb=json.loads(x['body'])
   for side in (pb,xb):
    if isinstance(side,dict):
     for k in ('output_column_source',):side.pop(k,None)
   self.assertEqual((x['status'],xb),(p['status'],pb),f'{i}: {q["body"]}')


if __name__=='__main__':
 unittest.main()
