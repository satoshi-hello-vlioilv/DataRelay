"""データビュワー（CSV・TXT・SQLite3）が、Python（navi_web.data_viewer・app.read_preview_data・navi_localcopy.read_copy）と
Rust（desktop/core の viewer.rs・localcopy.rs）で同じ答えになるか（2.28.0）。

- CSV の読み方（CPython の _csv.c と同じ順）を、乱数の字で csv.reader と比べる
- 比べるルート: GET /api/data-viewer/jobs・GET /api/data-viewer/<job_id>。cp932・BOM 付き UTF-8・終わりの印の行・囲みの中の改行・
  タブ区切り・SQLite（表の選び方・_更新情報・小数・NULL）・空の SQLite・どの文字コードでも読めない CSV・公開している途中の印・
  無いファイル・無い対象・無い値で比べる
- 手元の写し（work\\read-cache）の名前が Python と同じ（同じ版の写しを Python と Rust で使い回せる）ことも比べる
- 値ごとに分けて出す対象（2.29.0。variants.rs）: 指定した値だけ・出てきた値すべて・値ごとの名前と置き場の型・対象の名前の型の {値}・
  前回の実行が作ったファイル（実行記録の variant_results）・同じ名前になる値・?value= の %XX と + で比べる
- 集計表の書き出し（POST /api/data-viewer/export-pivot。2.32.0）: CSV・TXT の中身（BOM・囲み・行の終わり）と、ファイル名・見出しを比べる。
  CSV の書き方は乱数の字で csv.writer と比べる。EXCEL（2.171.0）は、ZIP の中の部品（名前の並びと中身）を 1 つずつ比べる
- 同じ名前になる値（道が決まらない）・写しを替える場合・EXCEL の見出しが 0 列の集計表は、Rust が Python へ回す
- Parquet（2.201.0）: Python は pyarrow を持たず読めないので、Python との突き合わせはしない。Rust が実際に書いた Parquet を、ルートで読み戻す
  （型・NULL・日本語・空・行グループをまたぐ大きさ・壊れたファイル・拡張子だけで形式を決める対象）
実行: python -m unittest tests.test_rust_viewer -v
"""
import base64,csv,io,json,os,random,sqlite3,subprocess,sys,unittest,zipfile
from contextlib import closing

sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import materials  # noqa: E402
import test_rust_save  # noqa: E402
from test_rust_writes import ASK  # noqa: E402
from test_rust_config import MAKE  # noqa: E402
from test_rust_parity import ROOT  # noqa: E402
from test_rust_parquet import rust_export  # noqa: E402

NOW='2026-11-02T09:05:07.123456'


def get(path):return {'method':'GET','path':path,'body':''}


class ViewerParityTest(unittest.TestCase):
 gold_drop=('local/work/read-cache/',)   # 手元の写しは、名前が一時フォルダーの道から決まる（materials.check_copies で確かめる）
 gold_dirs=('viewer',)
 gold_calm=staticmethod(lambda out:[dict(r,b64=materials.calm_zip(r['b64'])) if isinstance(r,dict) and r.get('b64') else r for r in out])   # EXCEL の集計表（zip の中の時刻は比べない）
 gold_py=True   # 段 9l: 材料の設定の写し・Python の答えを、写し取った答えで比べる（tests/materials.py）
 setUpClass=classmethod(test_rust_save.SaveParityTest.setUpClass.__func__)
 tearDownClass=classmethod(test_rust_save.SaveParityTest.tearDownClass.__func__)
 env,paths,py,twin=(getattr(test_rust_save.SaveParityTest,k) for k in ('env','paths','py','twin'))

 def rust(self,name,reqs):
  """道と ?以降（query）を分けて Rust の答え口へ送る。"""
  lines=''.join(json.dumps({'method':q['method'],'path':q['path'].split('?')[0],'query':q['path'].split('?',1)[1] if '?' in q['path'] else '',
                            'body':q.get('body',''),'headers':{'Content-Type':q.get('type','application/json')}},ensure_ascii=False)+'\n' for q in reqs)
  r=subprocess.run([str(self.exe),'answer','--base',str(ROOT)],input=lines,env=dict(self.env(name),DATARELAY_FIXED_NOW=NOW),cwd=str(ROOT),
                   capture_output=True,text=True,encoding='utf-8',timeout=120)
  if r.returncode:raise AssertionError(r.stderr[-3000:])
  return [json.loads(x) for x in r.stdout.split('\n') if x.strip()]

 def test_csv_reader_like_python(self):
  rnd=random.Random(9)
  al=['a',',','"','\n','\r','\t',' ','あ','""','\r\n','x"y','\x00','\x1a']
  texts=[''.join(rnd.choice(al) for _ in range(rnd.randrange(0,18))) for _ in range(6000)]
  ds=[rnd.choice([',','\t']) for _ in texts]
  q=''.join(json.dumps({'fn':'csv','args':{'text':t,'delimiter':d}})+'\n' for t,d in zip(texts,ds))
  r=subprocess.run([str(self.exe),'call'],input=q,capture_output=True,text=True,encoding='utf-8',timeout=300)
  rs=[json.loads(x)['result'] for x in r.stdout.split('\n') if x.strip()]
  self.assertEqual(len(rs),len(texts))
  bad=[(t,d,x) for t,d,x in zip(texts,ds,rs) if x!='pass' and list(csv.reader(io.StringIO(t,newline=''),delimiter=d))!=x]
  self.assertEqual(bad[:5],[])
  self.assertLess(sum(x=='pass' for x in rs),10)

 def outputs(self):
  o=self.t/'viewer';o.mkdir(exist_ok=True)
  (o/'受注.csv').write_bytes('コード,名前,メモ\r\n1,"東京, 本社","改行\r\nあり"\r\n2,大阪,\r\n\x1a\r\n'.encode('cp932'))
  (o/'bom.csv').write_bytes(b'\xef\xbb\xbf'+'a,b\n1,2,3\n\n4\n'.encode('utf-8'))
  (o/'tab.txt').write_bytes('品番\t数\nA\t10\nB\t20\n'.encode('utf-8'))
  (o/'bad.csv').write_bytes(b'\x81\x20\xff\n')
  db=o/'在庫.sqlite3'
  if db.exists():db.unlink()
  with closing(sqlite3.connect(str(db))) as c,c:
   c.execute('CREATE TABLE "在庫" (品番 TEXT, 数 INTEGER, 単価 REAL, 備考 TEXT)')
   c.executemany('INSERT INTO "在庫" VALUES(?,?,?,?)',[('A',10,1.5,None),('B',-3,0.1+0.2,'x'),('C',None,1e20,''),('D',7,2.0,'あ')])
   c.execute('CREATE TABLE "_更新情報" (k TEXT)');c.execute('CREATE TABLE "z別表" (k TEXT)')
  empty=o/'空.sqlite3'
  if empty.exists():empty.unlink()
  with closing(sqlite3.connect(str(empty))) as c,c:c.execute('CREATE TABLE "_更新情報" (k TEXT)')
  (o/'途中.csv').write_bytes(b'a\n1\n');(o/'.途中.csv.123.incoming').write_bytes(b'')
  materials.settle(o,lambda p:p.name.endswith('.incoming'))   # 書きかけの印は、新しいことが要る
  return o

 def make(self,name,extra_jobs=(),sql=()):
  o=self.outputs()
  job=lambda i,n,f,fmt,**k:dict(id=i,name=n,output_folder=str(o),output_file=f,output_format=fmt,naming_mode='fixed',**k)
  cfg={'jobs':[job('v1','受注','受注.csv','csv'),job('v2','BOM','bom.csv','csv'),job('v3','タブ','tab.txt','txt'),
               job('v4','在庫','在庫.sqlite3','sqlite',table='在庫'),job('v5','表の名前違い','在庫.sqlite3','sqlite3',table='無い表'),
               job('v6','空','空.sqlite3','sqlite3'),job('v7','読めない','bad.csv','csv'),job('v8','途中','途中.csv','csv'),
               job('v9','まだ無い','無い.csv','csv'),*extra_jobs]}
  self.py(MAKE,name,json.dumps({'cfg':cfg,'sql':list(sql)},ensure_ascii=False))
  return o

 def test_viewer(self):
  self.make('vbase');self.twin('vbase','vpy','vrs')
  reqs=[get('/api/data-viewer/jobs')]+[get(f'/api/data-viewer/v{i}') for i in range(1,10)]+[
        get('/api/data-viewer/v1?value='),get('/api/data-viewer/v1?value=x'),get('/api/data-viewer/無い'),get('/api/data-viewer/v1')]
  py=self.py(ASK,'vpy',json.dumps(reqs,ensure_ascii=False),NOW)
  rs=self.rust('vrs',reqs)
  for q,p,x in zip(reqs,py,rs):
   self.assertNotEqual(x['status'],0,f'Rust が答えなかった: {q["path"]}')
   self.assertEqual((x['status'],json.loads(x['body'])),(p['status'],json.loads(p['body'])),q['path'])
  # 見本が中身を持っていること
  b=[json.loads(p['body']) for p in py]
  self.assertTrue(b[1]['ok'] and b[1]['rows'] and b[4]['ok'] and b[4]['headers']==['品番','数','単価','備考'])
  self.assertEqual([b[i].get('error','')[:6] for i in (6,7)],['表示できるテ','文字コードを'])
  self.assertEqual(b[8].get('kind'),'copying')
  # 手元の写しの名前が同じ（同じ版の写しを使い回せる）
  materials.check_copies(self,'vpy','vrs',[self.t/'viewer'],5)
  # Rust の写しを Python が使い回す（写しを作り直さない）
  before=sorted(os.listdir(self.t/'vrs'/'local'/'work'/'read-cache'))
  again=self.py(ASK,'vrs',json.dumps([get('/api/data-viewer/v1')],ensure_ascii=False),NOW)[0]
  self.assertEqual(json.loads(again['body']),json.loads(py[1]['body']))
  self.assertEqual(sorted(os.listdir(self.t/'vrs'/'local'/'work'/'read-cache')),before)

 def test_variants(self):
  o=self.t/'viewer';o.mkdir(exist_ok=True)
  for n in ('受注_東京.csv','受注_大阪.csv','前回_名古屋.csv'):(o/n).write_bytes('コード,拠点\r\n1,x\r\n'.encode('cp932'))
  (o/'東京').mkdir(exist_ok=True);(o/'東京'/'月報.csv').write_bytes(b'a\n1\n')
  (o/'_').mkdir(exist_ok=True);(o/'_'/'月報.csv').write_bytes(b'a\n2\n')
  base=dict(output_folder=str(o),output_format='csv',naming_mode='fixed')
  var=lambda **k:{'enabled':True,'item':'拠点',**k}
  jobs=[dict(base,id='w1',name='指定',output_file='受注.csv',variants=var(values=['東京',' 大阪 ','東京','福岡',''])),
        dict(base,id='w2',name='置き場',output_file='x.csv',variants=var(values=['東京','..','a/b'],pattern='月報',folder=str(o)+'/{値}')),
        dict(base,id='w3',name='すべて',output_file='受注.csv',variants=var(scope='all')),
        dict(base,id='w4',name='まだ',output_file='受注.csv',variants=var(scope='all')),
        dict(base,id='w5',name='同じ名前',output_file='受注.csv',variants=var(values=['東京'],pattern='固定',folder='{値}{date}')),
        dict(base,id='w6',name='名前の型',output_file='受注.csv',naming_mode='template',output_pattern='{name}_{値:upper}_{date}',
             variants=var(values=['ab','東京'])),
        dict(base,id='w7',name='切ってある',output_file='受注.csv',variants={'enabled':False,'item':'拠点','values':['東京']}),
        dict(base,id='w8',name='項目なし',output_file='受注.csv',variants={'enabled':True,'values':['東京']}),
        dict(base,id='w9',name='前回',output_file='受注.csv',variants=var(values=['名古屋','東京']))]
  run=lambda i,res:("INSERT OR REPLACE INTO job_runs(job_id,job_name,finished_at,status,trigger,detail,rows,cols,output_file,updated_at,metrics) "
                    "VALUES(?,?,?,?,?,?,?,?,?,?,?)",[i,i,'2026-11-01T10:00:00','success','manual','',3,2,'',
                                                     '2026-11-01T10:00:00',json.dumps({'variant_results':res},ensure_ascii=False)])
  sql=[run('w3',[{'value':'大阪','target':str(o/'受注_大阪.csv'),'ok':True,'rows':5},{'value':'東京','target':str(o)+'//受注_東京.csv','ok':False},
                 {'value':'札幌','target':str(o/'無い.csv'),'ok':True,'rows':0},{'value':None,'target':'x'},{'value':'大阪','target':str(o/'受注_大阪.csv'),'ok':True,'rows':6}]),
       run('w9',[{'value':'名古屋','target':str(o/'前回_名古屋.csv'),'ok':True,'rows':1},{'value':'東京','target':str(o/'無い.csv'),'ok':1,'rows':2}]),
       run('w1',[{'value':'大阪','ok':True,'rows':9}])]
  self.make('wbase',extra_jobs=jobs,sql=sql);self.twin('wbase','wpy','wrs')
  q='?value='
  reqs=[get('/api/data-viewer/jobs')]+[get(f'/api/data-viewer/w{i}') for i in range(1,10)]+[
        get('/api/data-viewer/w1'+q+'%E5%A4%A7%E9%98%AA'),get('/api/data-viewer/w1'+q+'福岡'),get('/api/data-viewer/w1'+q+'無い'),
        get('/api/data-viewer/w1'+q),get('/api/data-viewer/w2'+q+'..'),get('/api/data-viewer/w2'+q+'a%2Fb'),
        get('/api/data-viewer/w3'+q+'%E6%9D%B1%E4%BA%AC'),get('/api/data-viewer/w3'+q+'%e6%9c%ad%e5%b9%8c'),get('/api/data-viewer/w6'+q+'ab'),
        get('/api/data-viewer/w7'+q+'東京'),get('/api/data-viewer/v1'+q+'a+b'),get('/api/data-viewer/w1?x=1&value=%E6%9D%B1%E4%BA%AC&value=x'),
        get('/api/data-viewer/w1?valu%65=%zz')]
  py=self.py(ASK,'wpy',json.dumps(reqs,ensure_ascii=False),NOW)
  rs=self.rust('wrs',reqs)
  same=lambda body,env:json.loads(body.replace(json.dumps(str(self.t/env))[1:-1],'ENV'))   # 型の相対の置き場は、それぞれのデータの置き場で決まる
  for r,p,x in zip(reqs,py,rs):
   self.assertNotEqual(x['status'],0,f'Rust が答えなかった: {r["path"]}')
   self.assertEqual((x['status'],same(x['body'],'wrs')),(p['status'],same(p['body'],'wpy')),r['path'])
  # 見本が中身を持っていること（値ごとのファイルが並び、前回の実行の道と件数を使い、値で選べる）
  items={x['id']:x for x in json.loads(py[0]['body'])['items']}
  self.assertEqual([f['value'] for f in items['w1']['files']],['東京','大阪','福岡'])
  self.assertEqual([f['value'] for f in items['w3']['files']],['大阪','東京','札幌'])
  self.assertEqual(items['w3']['files'][0]['rows'],6);self.assertEqual(items['w4']['files'],[])
  self.assertEqual([f['file'] for f in items['w2']['files']],['月報.csv']*3)
  self.assertTrue(items['w9']['files'][0]['exists'] and items['w9']['files'][0]['file']=='前回_名古屋.csv')
  self.assertEqual(items['w7']['files'],[])
  b=[json.loads(p['body']) for p in py]
  self.assertEqual((b[10]['value'],b[10]['ok']),('大阪',True));self.assertEqual(b[14]['value'],'..')
  self.assertEqual(py[12]['status'],404);self.assertEqual(py[4]['status'],404)

 def test_csv_writer_like_python(self):
  rnd=random.Random(11)
  al=['a',',','"','\n','\r','\t',' ','あ','','x"y','\x00']
  rows=[[''.join(rnd.choice(al) for _ in range(rnd.randrange(0,5))) for _ in range(rnd.randrange(0,4))] for _ in range(3000)]
  ds=[rnd.choice([',','\t']) for _ in rows]
  q=''.join(json.dumps({'fn':'csv_row','args':{'row':r,'delimiter':d}})+'\n' for r,d in zip(rows,ds))
  r=subprocess.run([str(self.exe),'call'],input=q,capture_output=True,text=True,encoding='utf-8',timeout=300)
  rs=[json.loads(x)['result'] for x in r.stdout.split('\n') if x.strip()]
  self.assertEqual(len(rs),len(rows))
  def py(row,d):
   b=io.StringIO();csv.writer(b,delimiter=d,quoting=csv.QUOTE_MINIMAL).writerow(row);return b.getvalue()
  bad=[(row,d,x) for row,d,x in zip(rows,ds,rs) if py(row,d)!=x]
  self.assertEqual(bad[:5],[])

 def test_export_pivot(self):
  self.make('pbase');self.twin('pbase','ppy','prs')
  P=lambda body,**k:{'method':'POST','path':'/api/data-viewer/export-pivot','body':body if isinstance(body,str) else json.dumps(body,ensure_ascii=False),**k}
  m=[['用途','件数','メモ'],['缶材',3,None],['箔, 薄物',1.5,'改行\nあり'],['"引用"',True,{'a':[1,None]}],'1列だけ',[],['',''],[0,-0.0,1e20]]
  reqs=[P({'format':'csv','name':'集計 結果','matrix':m}),P({'format':'TXT','name':' a/b:c*?"<>| ','matrix':m}),P({'matrix':[['x']]}),
        P({'format':'text','name':'','matrix':[['']]}),P({'format':'pdf','matrix':m}),P({'format':'csv','matrix':[]}),P({'format':'csv','matrix':'x'}),
        P({'format':'csv'}),P('null'),P('{bad'),P({'matrix':[['x']]},type='text/plain'),P({'name':'東京','matrix':[[1],[2,3]]})]
  script=ASK.replace("out.append({'status':r.status_code,'body':r.get_data(as_text=True)})",
                     "out.append({'status':r.status_code,'body':r.get_data(as_text=True),'headers':{k:r.headers.get(k) for k in ('Content-Type','Content-Disposition','Cache-Control')}})")
  self.assertNotEqual(script,ASK,'Python の答えに見出しを足せていない')
  py=self.py(script,'ppy',json.dumps(reqs,ensure_ascii=False),NOW)
  lines=''.join(json.dumps({'method':q['method'],'path':q['path'],'query':'','body':q['body'],'headers':{'Content-Type':q.get('type','application/json')}},ensure_ascii=False)+'\n' for q in reqs)
  r=subprocess.run([str(self.exe),'answer','--base',str(ROOT)],input=lines,env=dict(self.env('prs'),DATARELAY_FIXED_NOW=NOW),cwd=str(ROOT),
                   capture_output=True,text=True,encoding='utf-8',timeout=120)
  rs=[json.loads(x) for x in r.stdout.split('\n') if x.strip()]
  for q,p,x in zip(reqs,py,rs):
   self.assertNotEqual(x['status'],0,f'Rust が答えなかった: {q["body"]}')
   self.assertEqual(x['status'],p['status'],q['body'])
   if p['status']==200 and p['headers']['Content-Disposition']:
    self.assertEqual(x['body'],p['body'],q['body'])
    self.assertEqual({k:v for k,v in x['headers'] if k in p['headers']},p['headers'],q['body'])
   else:
    self.assertEqual(json.loads(x['body']),json.loads(p['body']),q['body'])
  self.assertTrue(py[0]['body'].startswith('\ufeff用途,件数,メモ\r\n') and '"箔, 薄物",1.5,"改行\nあり"' in py[0]['body'])
  self.assertIn("filename*=UTF-8''%E9%9B%86%E8%A8%88%20%E7%B5%90%E6%9E%9C_20261102_090507.csv",py[0]['headers']['Content-Disposition'])
  self.assertEqual([p['status'] for p in py],[200,200,200,400,400,400,400,400,400,400,400,200])   # 'text' は形式の別名ではない（未対応の形式）

 def test_export_pivot_non_dict_body_is_a_decided_failure(self):
  """段 6: 本文が辞書でない真の値（並び・字・数・真）は、Python が `data.get` で落ちる（500）。Rust は回さず、決めた 500 の答えを返す。
  偽の値（null・0・空の並び）は空の辞書として扱う（400 の「集計結果がありません」）ので、ここには入れない。"""
  self.make('ndbase');self.twin('ndbase','ndpy','ndrs')
  P=lambda body:{'method':'POST','path':'/api/data-viewer/export-pivot','body':body}
  reqs=[P(b) for b in ('[1]','"abc"','5','true')]+[P('null'),P('0'),P('[]')]
  py=self.py(ASK,'ndpy',json.dumps(reqs,ensure_ascii=False),NOW)
  rs=self.rust('ndrs',reqs)
  self.assertEqual([p['status'] for p in py],[500]*4+[400]*3,'前提: Python は辞書でない真の本文で落ちる（500）・偽の本文は空の辞書')
  self.assertEqual([x['status'] for x in rs],[500]*4+[400]*3)
  for x in rs[:4]:self.assertEqual(json.loads(x['body']),{'ok':False,'error':'問い合わせの本文が辞書ではありません'})
  for p,x in zip(py[4:],rs[4:]):self.assertEqual(json.loads(x['body']),json.loads(p['body']))

 def test_export_pivot_xlsx(self):
  """EXCEL の集計表（2.171.0）。ZIP の中の部品を、名前の並びと中身で 1 つずつ比べる（ZIP の日時は比べない）。"""
  self.make('xbase');self.twin('xbase','xpy','xrs')
  P=lambda body,**k:{'method':'POST','path':'/api/data-viewer/export-pivot','body':body if isinstance(body,str) else json.dumps(body,ensure_ascii=False),**k}
  m=[['用途','件数','メモ'],['缶材',3,None],['箔, 薄物',1.5,'改行\nあり & <タグ> "引用"'],['先頭 空白',True,{'a':[1,None]}],'1列だけ',[],['',''],[0,-0.0,1e20],['😀','日本語'+'あ'*40,'\ttab']]
  reqs=[P({'format':'xlsx','name':'集計 結果','matrix':m}),P({'format':'XLSX','name':' a/b:c*?"<>| ','matrix':[['x']]}),P({'format':'xlsx','matrix':[['見出しだけ','b']]}),
        P({'format':'xlsx','name':'東京','matrix':[[1],[2,3],[4,5,6]]}),P({'format':'xlsx','matrix':[]}),P({'format':'xlsx','matrix':'x'}),P({'format':'xlsx'})]
  script=ASK.replace("out.append({'status':r.status_code,'body':r.get_data(as_text=True)})",
                     "out.append({'status':r.status_code,'body':r.get_data(as_text=True) if r.status_code!=200 else '','b64':__import__('base64').b64encode(r.get_data()).decode(),'headers':{k:r.headers.get(k) for k in ('Content-Type','Content-Disposition','Cache-Control')}})")
  self.assertNotEqual(script,ASK,'Python の答えに本文の写しを足せていない')
  py=self.py(script,'xpy',json.dumps(reqs,ensure_ascii=False),NOW)
  rs=self.rust('xrs',reqs)
  parts=lambda b:[(i.filename,z.read(i)) for z in [zipfile.ZipFile(io.BytesIO(base64.b64decode(b)))] for i in z.infolist()]
  for q,p,x in zip(reqs,py,rs):
   self.assertNotEqual(x['status'],0,f'Rust が答えなかった: {q["body"]}')
   self.assertEqual(x['status'],p['status'],q['body'])
   if p['status']==200:
    self.assertEqual(parts(x['body_b64']),parts(p['b64']),q['body'])
    self.assertEqual({k:v for k,v in x['headers'] if k in p['headers']},p['headers'],q['body'])
   else:
    self.assertEqual(json.loads(x['body']),json.loads(p['body']),q['body'])
  self.assertEqual([p['status'] for p in py],[200,200,200,200,400,400,400])
  self.assertTrue(py[0]['headers']['Content-Type'].endswith('spreadsheetml.sheet'))
  # Python の openpyxl で読み戻せる（中身は全部文字）
  from openpyxl import load_workbook
  wb=load_workbook(io.BytesIO(base64.b64decode(rs[0]['body_b64'])),read_only=True)
  self.assertEqual(wb.sheetnames,['集計結果'])
  self.assertEqual([list(r) for r in wb.active.iter_rows(values_only=True)][:3],[['用途','件数','メモ'],['缶材','3',''],['箔, 薄物','1.5','改行\nあり & <タグ> "引用"']])
  wb.close()

 def test_excel_viewer(self):
  """EXCEL の出力を開く（数・小数・日付・真偽・誤り・空き・列の抜け・行の抜けと、見るシートの選び方）。"""
  from openpyxl import Workbook
  from datetime import datetime as D,date,time,timedelta
  o=self.t/'viewer';o.mkdir(exist_ok=True)
  wb=Workbook();ws=wb.active;ws.title='一覧'
  ws.append(['品番','数','単価','日','日時','はい','時刻','長さ','混在','','品番'])
  for i in range(40):ws.append([f'A{i:03d}',i-3,i/4,date(2026,1,1)+timedelta(days=i),D(2026,1,1,9,3,i),i%2==0,time(9,3,i),timedelta(hours=i,minutes=30),[None,'x',5,1.0,1e20,0.1+0.2,-0.0][i%7],None,'後ろ'])
  ws['A50']='飛んだ行';ws['C51']=1234567890123;ws['B52']='#N/A';ws['B53']='=1+1';ws['A54']=' 前後 ';ws['A55']='改行\nあり'
  w2=wb.create_sheet('別');w2['B3']='途中から';w2['C4']=7;wb.create_sheet('空');wb.save(o/'表.xlsx')
  one=Workbook();one.active.title='S';one.active.append(['見出しだけ','b']);one.save(o/'見出し.xlsx')
  (o/'壊れ.xlsx').write_bytes(b'PK')
  materials.settle(o,lambda p:p.name.endswith('.incoming'))
  j=lambda i,f,**k:dict(id=i,name=i,output_folder=str(o),output_file=f,naming_mode='fixed',output_format='xlsx',**k)
  jobs=[j('e1','表.xlsx'),j('e2','表.xlsx',sheet='別'),j('e3','表.xlsx',sheet='空'),j('e4','表.xlsx',sheet='無い'),j('e5','見出し.xlsx',sheet='S'),j('e6','壊れ.xlsx')]
  self.make('vxl',extra_jobs=jobs);self.twin('vxl','vxpy','vxrs')
  reqs=[get('/api/data-viewer/'+x['id']) for x in jobs]
  py=self.py(ASK,'vxpy',json.dumps(reqs,ensure_ascii=False),NOW);rs=self.rust('vxrs',reqs)
  p,x=([json.loads(v['body']) for v in q] for q in (py,rs))
  for i in range(5):self.assertEqual((rs[i]['status'],x[i]),(py[i]['status'],p[i]),jobs[i])
  self.assertTrue(x[0]['ok'] and x[0]['total_rows']>40,x[0])
  self.assertEqual((py[5]['status'],p[5]['ok'],rs[5]['status'],x[5]['ok']),(200,False,200,False));self.assertIn('EXCEL のブックとして読めません',x[5]['error'])

 def test_python_only_cases(self):
  """同じ名前になる値は、道が決まらない（Python は今いるフォルダーを見ていた）。一覧には「まだ無い」と出し、開くときは理由を返す。見出しが 0 列の集計表は断る。"""
  self.make('vonly',extra_jobs=[dict(id='x2',name='同じ名前',output_folder=str(self.t/'viewer'),output_file='受注.csv',output_format='csv',
                                     variants={'enabled':True,'item':'拠点','values':['東京','大阪'],'pattern':'固定'})])
  xl={'method':'POST','path':'/api/data-viewer/export-pivot','body':json.dumps({'format':'xlsx','matrix':[[]]})}
  rs=self.rust('vonly',[get('/api/data-viewer/x2?value='+__import__('urllib.parse').parse.quote('大阪')),get('/api/data-viewer/jobs'),xl])
  self.assertEqual([x['status'] for x in rs],[404,200,400],[x['body'][:200] for x in rs])
  self.assertIn('同じファイル名',json.loads(rs[0]['body'])['error']);self.assertEqual([f['exists'] for f in json.loads(rs[1]['body'])['items'][-1]['files']],[False,False])
  os.remove(self.paths('vonly')[1])
  self.assertEqual(self.rust('vonly',[get('/api/data-viewer/v1')])[0]['status'],200,'マスターが無くても、Rust が写しから作り直して答える')
  self.assertTrue(os.path.isfile(self.paths('vonly')[1]))

 def test_parquet_viewer(self):
  """Rust が書いた Parquet を、データビュワーのルートで読み戻す（Python は読めないので突き合わせは無い）。"""
  o=self.t/'viewer';o.mkdir(exist_ok=True)
  kinds={'数量':'integer','単価':'numeric','日付':'date','日時':'datetime'}
  hs=['品番','数量','単価','日付','日時','混在']
  body=[['A001','12','1.5','2026-08-14','2026-08-14 09:30:00','7'],['','','','','','x'],['日本語','-3','1e2','2026-08-15','2026-08-15','8']]
  job=lambda f,**k:{'output_format':'parquet','output_file':f,'rne':'A.RNE','table':'仕掛','_column_types':dict(kinds,混在='integer'),**k}
  big=[[str(i)] for i in range(100005)]
  rust_export([{'dst':str(o/'型.parquet'),'job':job('型.parquet'),'headers':hs,'body':body},
               {'dst':str(o/'空.parquet'),'job':job('空.parquet'),'headers':['a','b'],'body':[]},
               {'dst':str(o/'大.parquet'),'job':job('大.parquet'),'headers':['n'],'body':big}])
  (o/'壊れ.parquet').write_bytes('品番,数\nA,1\n'.encode('utf-8'))
  pj=lambda i,n,f,**k:dict(id=i,name=n,output_folder=str(o),output_file=f,naming_mode='fixed',**k)
  self.make('vpq',extra_jobs=[pj('q1','型','型.parquet',output_format='parquet'),pj('q2','空','空.parquet',output_format='parquet'),
                              pj('q3','大','大.parquet',output_format='parquet'),pj('q4','壊れ','壊れ.parquet',output_format='parquet'),
                              pj('q5','拡張子だけ','型.parquet',output_format='')])
  rs=self.rust('vpq',[get('/api/data-viewer/jobs')]+[get(f'/api/data-viewer/q{i}') for i in range(1,6)])
  for x in rs:self.assertEqual(x['status'],200,'Parquet は Rust だけが読める')
  jobs={i['id']:i for i in json.loads(rs[0]['body'])['items']}
  self.assertEqual([jobs[k]['format'] for k in ('q1','q2','q3','q4','q5')],['parquet']*5)
  self.assertTrue(all(jobs[k]['exists'] for k in ('q1','q2','q3','q4','q5')))
  b=[json.loads(x['body']) for x in rs[1:]]
  self.assertTrue(b[0]['ok'])
  self.assertEqual((b[0]['format'],b[0]['headers'],b[0]['total_rows'],b[0]['truncated']),('parquet',hs,3,False))
  self.assertEqual(b[0]['rows'],[['A001','12','1.5','2026-08-14','2026-08-14 09:30:00','7'],['','','','','','x'],
                                 ['日本語','-3','100.0','2026-08-15','2026-08-15 00:00:00','8']])
  self.assertEqual((b[1]['ok'],b[1]['headers'],b[1]['rows'],b[1]['total_rows']),(True,['a','b'],[],0))
  # 大きなファイルは先頭だけ（ビュワーの上限 100000 行）。全体の件数は付帯情報から
  self.assertEqual((b[2]['preview_limit'],b[2]['total_rows'],b[2]['truncated']),(100000,100005,True))
  self.assertEqual((b[2]['rows'][0],b[2]['rows'][-1]),(['0'],['99999']))
  # 壊れたファイルは、Python へ回さず理由を画面へ返す
  self.assertFalse(b[3]['ok']);self.assertIn('Parquet を開けません',b[3]['error'])
  # 形式が空でも、拡張子 .parquet で決まる
  self.assertEqual((b[4]['ok'],b[4]['format'],b[4]['total_rows']),(True,'parquet',3))


if __name__=='__main__':unittest.main()
