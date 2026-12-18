"""出力の書き出し（desktop/core/src/export.rs・段 N4-2）が、Python の export_data（app.py・lib/navi_output.py・lib/navi_xlsx.py）と同じファイルを作るか。

見出しと本体（文字の並び）を渡して、SQLite3・CSV・TXT・XLSX へ書き出す。
  - SQLite3: 表の中身（型の指定・NULL・索引・_更新情報）を取り出して比べる（作成日時だけは時刻なので外す）
  - CSV・TXT: バイト列が同じ（BOM 付き UTF-8・引用符の付け方・行の終わり）
  - XLSX: ZIP の中の各ファイルの中身が同じ（ZIP の時刻は比べない）
  - 失敗: 形式と拡張子の食い違い・列の上限・書き込み件数などを、同じ文で断る
乱数の本体（引用符・改行・制御文字・日本語・数値や日付の書き方）と、型の指定（整数・数値・小数・日付・日時）を混ぜる。
ACCDB は Access（COM）を起動するので、Rust は書かない（Python へ回す）。Python が答えるのに Rust が回した件数も確かめる。
実行: python -m unittest tests.test_rust_export -v
"""
import json,os,random,sqlite3,subprocess,sys,tempfile,unittest,zipfile
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path[:0]=[str(ROOT),str(ROOT/'lib'),str(ROOT/'tests')]
import golden  # noqa: E402
from test_rust_parity import core_exe  # noqa: E402


def rust_export(cases):
 lines=''.join(json.dumps({'fn':'export_data','args':c},ensure_ascii=False)+'\n' for c in cases)
 r=subprocess.run([str(core_exe()),'call'],input=lines,capture_output=True,text=True,encoding='utf-8',timeout=600)
 assert r.returncode==0,r.stderr[-1500:]
 out=[json.loads(x) for x in r.stdout.splitlines() if x.strip()]
 assert len(out)==len(cases)
 for o in out:assert o['ok'],o
 return [o['result'] for o in out]


def dump(path,fmt):
 """書いたファイルの中身（比べられる形）。"""
 p=Path(path)
 if not p.is_file():return None
 if fmt=='sqlite3':
  import contextlib
  with contextlib.closing(sqlite3.connect(p)) as c:
   out={'schema':c.execute("SELECT type,name,tbl_name,sql FROM sqlite_master ORDER BY name").fetchall()}
   for (name,) in c.execute("SELECT name FROM sqlite_master WHERE type='table' ORDER BY name").fetchall():
    rows=c.execute('SELECT * FROM "'+name.replace('"','""')+'"').fetchall()
    if name=='_更新情報':rows=[r for r in rows if r[0]!='作成日時']
    out[name]=[[(v,type(v).__name__) for v in r] for r in rows]
   return out
 if fmt=='xlsx':
  with zipfile.ZipFile(p) as z:return {n:z.read(n).decode('utf-8') for n in sorted(z.namelist())}
 return p.read_bytes()


def value(rnd,kind):
 if kind=='text':return rnd.choice(['','a','東京','a,b','"q"','x\ny','x\r\ny','  pad  ','<&>','\x01ctl\x1f','😀','0012','1_000',"it's",'a"b"c','\t'])
 if kind in ('integer','numeric','real'):return rnd.choice(['','0','12','-3','1.5',' 7 ','1e5','1_000','abc','nan','inf','-inf','+4','00123','12-','.5','5.','1__0','_1','١٢','1 2'])
 if kind=='date':return rnd.choice(['','2026-08-14','2026-8-4','2026-08-14 09:30:00','20260814','abc','2026-13-01','2026-02-30','0001-01-01','1899-12-30','1900-01-01','9999-12-31','2026-08-14x',' 2026-08-14 '])
 return rnd.choice(['','2026-08-14 09:30:00','2026-08-14 9:5:7','2026-08-14','2026-08-14 24:00:00','2026-08-14 09:30','abc','2026-08-14T09:30:00','1899-12-30 12:00:00','2026-08-14 23:59:59',' 2026-08-14 00:00:01 '])


class ExportParityTest(unittest.TestCase):
 maxDiff=None

 @classmethod
 def setUpClass(cls):
  cls.app=None   # 段 9c: Python の答えは写し取った固定の値（tests/parity/expected）で比べる。生の Python は、写しが使えないとき（Windows・取り直し）だけ読む

 def py(self,dst,job,headers,body):
  if self.app is None:
   import app
   type(self).app=app
  try:
   r=self.app.export_data(Path('src'),Path(dst),dict(job),False,None,None,data=(headers,body))
   return {'ok':list(r)}
  except Exception as e:return {'error':str(e)}

 def run_cases(self,cases):
  """cases: [(job, headers, body)] → Python と Rust の両方へ流して比べる。"""
  with tempfile.TemporaryDirectory() as tmp:
   t=Path(tmp);todo=[]
   ext_of=lambda job:{'xlsx':'.xlsx','csv':'.csv','txt':'.txt','sqlite3':'.sqlite3','accdb':'.accdb'}.get(str(job.get('output_format') or 'sqlite3'),'.out')
   for i,(job,hs,body) in enumerate(cases):todo.append({'dst':str(t/f'rs{i}{ext_of(job)}'),'job':job,'headers':hs,'body':body})
   def py_side():
    out=[]
    for i,(job,hs,body) in enumerate(cases):
     pd=t/f'py{i}{ext_of(job)}'
     out.append({'ans':self.py(pd,job,hs,body),'dump':golden.key_of(dump(pd,str(job.get('output_format') or 'sqlite3')))})   # 書いたファイルの中身は控え（SHA-256）で比べる
    return out
   # 段 9c: Python の側は、写し取った答えで比べる（Linux だけ。理由は tests/golden.py）
   pys=golden.answer(__name__,'export_data',cases,t,py_side)
   py=[(x['ans'],None) for x in pys]
   rs=rust_export(todo)
   unsure=0;bad=[]
   for i,((pr,_),rr) in enumerate(zip(py,rs)):
    job,hs,body=cases[i];fmt=str(job.get('output_format') or 'sqlite3')
    if rr.get('unsure'):
     unsure+=1
     # Python と同じに決められない値（Unicode の数字）を含むときだけ、Python へ回してよい
     if 'error' not in pr and fmt!='accdb' and not any('١' in c for row in body for c in row):bad.append((i,'Rust が回したが Python は答えた',pr,fmt))
     continue
    rd=t/f'rs{i}{ext_of(job)}'
    if pr!=rr:bad.append((i,'答え',pr,rr));continue
    if pys[i]['dump']!=golden.key_of(dump(rd,fmt)):bad.append((i,'ファイルの中身',fmt,job.get('_column_types')))
   self.assertEqual(bad[:2],[],f'{len(bad)}/{len(cases)} 件が食い違う')
   return py,rs,unsure

 def job(self,fmt,**kw):
  ext={'xlsx':'.xlsx','csv':'.csv','txt':'.txt','sqlite3':'.sqlite3','accdb':'.accdb'}[fmt]
  return dict({'name':'試験','output_format':fmt,'output_file':'out'+ext,'table':'仕掛','rne':'X.RNE','sheet':'シート'},**kw)

 def test_plain_formats(self):
  hs=['品番','数量','備考'];body=[['A1','10','メモ'],['B,2','','"引用"'],['C\n3','30','']]
  cases=[(self.job(f),hs,body) for f in ('sqlite3','csv','txt','xlsx')]
  cases+=[(self.job(f),hs,[]) for f in ('sqlite3','csv','txt','xlsx')]
  cases+=[(self.job(f),['a'],[['']]) for f in ('csv','txt')]    # 項目 1 つで空 → ""
  cases+=[(self.job(f),['a'],[[''],['x']]) for f in ('csv','txt','xlsx','sqlite3')]
  py,rs,unsure=self.run_cases(cases)
  self.assertTrue(all('ok' in p for p,_ in py[:12]),py)
  self.assertEqual(unsure,0)

 def test_typed_columns(self):
  rnd=random.Random(20261210);cases=[]
  kinds=['text','integer','numeric','real','date','datetime']
  for n in range(400):
   cols=rnd.randint(1,6);ks=[rnd.choice(kinds) for _ in range(cols)];hs=[f'列{i}' for i in range(cols)]
   body=[[value(rnd,ks[c]) for c in range(cols)] for _ in range(rnd.choice([0,1,3,20]))]
   fmt=rnd.choice(['sqlite3','xlsx','csv','txt'])
   types={h:k for h,k in zip(hs,ks) if rnd.random()<0.9}
   job=self.job(fmt,_column_types=types if rnd.random()<0.85 else json.dumps(types,ensure_ascii=False))
   if rnd.random()<0.2:job['index_columns']=rnd.sample(hs+['無い'],min(len(hs)+1,rnd.randint(1,6)))
   if rnd.random()<0.2:job['sheet']=rnd.choice(['','x'*40,'a&b<c>"d"','日本語のシート名が長い'*4])
   cases.append((job,hs,body))
  py,rs,unsure=self.run_cases(cases)
  self.assertGreater(sum(1 for p,_ in py if 'ok' in p),380)
  self.assertLess(unsure,60,'Python へ回すのは、Unicode の数字を含むなど少数だけ')

 def test_failures(self):
  many=[f'c{i}' for i in range(2001)]
  cases=[(self.job('sqlite3'),many,[]),(self.job('xlsx'),[f'c{i}' for i in range(16385)],[]),(self.job('csv'),many,[['x']*2001]),
         (self.job('csv',output_file='out.txt'),['a'],[['1']]),(self.job('xlsx',output_format='Excel',output_file='out.xlsx'),['a'],[['1']]),
         (dict(self.job('sqlite3'),output_format='',output_file='x.csv'),['a'],[['1']]),
         ({k:v for k,v in self.job('sqlite3').items() if k!='table'},['a'],[['1']]),({k:v for k,v in self.job('sqlite3').items() if k!='rne'},['a'],[['1']]),
         (self.job('sqlite3'),['a','a'],[['1','2']]),(self.job('sqlite3',table='a"b'),['x"y'],[['1']]),
         (self.job('accdb'),['a'],[['1']]),(self.job('sqlite3',index_columns='abc'),['a'],[['1']]),(self.job('sqlite3',index_columns={'a':1,'b':2}),['a','b'],[['1','2']]),
         (self.job('sqlite3',index_columns=5),['a'],[['1']])]
  py,rs,unsure=self.run_cases(cases)
  errs=[i for i,(p,_) in enumerate(py) if 'error' in p]
  self.assertEqual(errs,[0,1,3,4,5,6,7,8,10,13],'断る場面（CSV の 2,001 列は上限が無いので通る。10 は ACCESS（COM が無い）・13 は索引の指定が数で、Rust は Python へ回す）')
  self.assertEqual([i for i,r in enumerate(rs) if r.get('unsure')],[10,13])
  self.assertIn('2,000列まで',py[0][0]['error']);self.assertIn('16,384列まで',py[1][0]['error']);self.assertEqual(py[6][0]['error'],"'table'")

if __name__=='__main__':
 unittest.main()
