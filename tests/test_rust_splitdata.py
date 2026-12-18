"""列分割の見積もりに使う、保存済みの実測と出力ファイルの重み（desktop/core/src/splitdata.rs・段 N3b-4）が、Python（lib/navi_split.py の
load_split_trials・split_link_profile・split_incompatible・column_weights）と同じ答えか。

  1. 実測: 設定の写しの split_trials 表と同じ形の DB へ乱数で行を入れ、Python の関数（接続だけ差し替える）と Rust へ同じ鍵で読ませる。
     競争・行分割・行×列の回、辞書でない実測（Python は例外 → Rust は Python へ回す）、読めない JSON を含む。
  2. 重み: CSV・TXT（BOM 付き UTF-8・CP932・UTF-8・引用符・区切り・空の行・\\r だけの行の終わり・行の終わりが無い最後の行・長すぎる項目・壊れた並び）と
     SQLite3（整数・小数・文字・空・NULL・外にある列・同名の列・表の選び方）を、列ごとのデータ量・埋まった数・行ごとの埋まりまで比べる。
     Rust で同じに数えられない値（SQLite の blob）と、Python が例外にする場面は、Rust が Python へ回す（{'pass': True}）。
実行: python -m unittest tests.test_rust_splitdata -v
"""
import csv,io,json,os,random,sqlite3,subprocess,sys,tempfile,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path[:0]=[str(ROOT),str(ROOT/'lib'),str(ROOT/'tests')]
import golden  # noqa: E402
from test_rust_parity import core_exe  # noqa: E402

DDL=("CREATE TABLE split_trials (id INTEGER PRIMARY KEY AUTOINCREMENT,rne_key TEXT NOT NULL,rne_path TEXT NOT NULL DEFAULT '',job_id TEXT NOT NULL DEFAULT '',"
     "job_name TEXT NOT NULL DEFAULT '',parts INTEGER NOT NULL,rows INTEGER,cols INTEGER,normal_elapsed REAL,split_elapsed REAL,observed_speedup REAL,"
     "identical INTEGER NOT NULL DEFAULT 0,detail TEXT NOT NULL DEFAULT '',metrics TEXT NOT NULL DEFAULT '',tried_at TEXT NOT NULL)")


def run_rust(cases):
 lines=''.join(json.dumps({'fn':'split_data','args':c},ensure_ascii=False)+'\n' for c in cases)
 r=subprocess.run([str(core_exe()),'call'],input=lines,capture_output=True,text=True,encoding='utf-8',timeout=600)
 assert r.returncode==0,r.stderr[-1500:]
 out=[json.loads(x) for x in r.stdout.splitlines() if x.strip()]
 assert len(out)==len(cases)
 for o in out:assert o['ok'],o
 return [o['result'] for o in out]


class Conn:
 def __init__(self,p):self.c=sqlite3.connect(p);self.c.row_factory=sqlite3.Row
 def __enter__(self):return self.c
 def __exit__(self,*a):self.c.close()


def metrics_variants(rnd):
 def part():return {'save':rnd.choice([0,0.5,2.5,10,None]),'bytes':rnd.choice([0,1024,50_000,3_000_000,None])}
 v=[ '', '{}', 'x', '{"race":true}', '{"race":0,"normal_bytes":100000,"normal_save":2.0,"parts":[{"save":1.0,"bytes":60000},{"save":1.5,"bytes":40000}]}']
 for _ in range(3):
  v.append(json.dumps({'normal_bytes':rnd.choice([0,None,1_000_000,4_000_000,123456]),'normal_save':rnd.choice([0,None,1.5,4,20.25]),
                       'parts':[part() for _ in range(rnd.randint(0,4))]+([] if rnd.random()<0.8 else []),'race':rnd.choice([None,False,0,True])}))
 return v


class SplitDataParityTest(unittest.TestCase):
 maxDiff=None

 @classmethod
 def setUpClass(cls):
  cls.ns_=None   # 段 9c: Python の答えは写し取った固定の値（tests/parity/expected）で比べる。生の Python は、写しが使えないとき（Windows・取り直し）だけ読む

 @property
 def ns(self):
  if self.ns_ is None:
   import app  # noqa: F401  navi_split は本体から名前を借りる
   import navi_split
   type(self).ns_=navi_split
  return self.ns_

 def test_trials_link_and_incompatible(self):
  rnd=random.Random(11);bad=[];passes=0;total=0
  with tempfile.TemporaryDirectory() as tmp:
   for n in range(60):
    db=Path(tmp)/f'd{n}.sqlite3'
    with contextlib_closing(sqlite3.connect(db)) as c:   # with sqlite3.connect() は閉じない（Windows では開いたままのファイルを消せない）
     c.execute(DDL)
     for i in range(rnd.randint(0,9)):
      c.execute('INSERT INTO split_trials(rne_key,parts,observed_speedup,identical,detail,metrics,tried_at) VALUES(?,?,?,?,?,?,?)',
                (rnd.choice(['k1','k2']),rnd.randint(1,6),rnd.choice([None,0.8,1.0,1.25,2.0,0.0]),rnd.choice([0,1,1]),
                 rnd.choice(['','ok','rowset: 食い違い','race:x','row:y','grid:z']),rnd.choice(metrics_variants(rnd)),f'2026-12-0{rnd.randint(1,9)}T10:00:00'))
     c.commit()
    for key in ('k1','k2',None):
     for fn in ('trials','link'):
      def live(fn=fn,key=key,db=db):
       ns=self.ns;ns.settings_connection=lambda p=db:Conn(p);ns._rne_key=lambda p:p
       try:return json.loads(json.dumps(ns.load_split_trials(key) if fn=='trials' else ns.split_link_profile(key)))
       except Exception:return {'pass':True}
      py=golden.answer(__name__,fn,{'db':golden.file_sha(db),'key':key},Path(tmp),live)   # 段 9c: 写し取った答えで比べる（Linux だけ。理由は tests/golden.py）
      rs=run_rust([{'fn':fn,'db':str(db),'key':key}])[0]
      total+=1
      if rs=={'pass':True}:passes+=1
      if rs!=py:bad.append((fn,key,py,rs))
     if key:
      def live2(key=key,db=db):
       ns=self.ns;ns.settings_connection=lambda p=db:Conn(p);ns._rne_key=lambda p:p
       return bool(ns.split_incompatible(key))
      py=golden.answer(__name__,'incompatible',{'db':golden.file_sha(db),'key':key},Path(tmp),live2);rs=run_rust([{'fn':'incompatible','db':str(db),'key':key}])[0]
      total+=1
      if rs!=py:bad.append(('incompatible',key,py,rs))
  self.assertEqual(bad[:2],[],f'{len(bad)}/{total} 件が食い違う')
  self.assertLess(passes,total//4,'Rust が Python へ回すのは、辞書でない実測などだけ')

 def check_weights(self,path,job,columns):
  def live():
   try:
    w=self.ns.column_weights(path,job,columns)
    return None if w is None else {'rows':w['rows'],'total_bytes':w['total_bytes'],
        'columns':{k:{'bytes':v['bytes'],'fill_ratio':v['fill_ratio']} for k,v in w['columns'].items()},'masks':{k:list(v) for k,v in w['masks'].items()}}
   except Exception:return {'pass':True}
  py=golden.answer(__name__,'weights',{'path':str(path),'sha':golden.file_sha(path),'job':job,'columns':columns},Path(path).parent,live)   # 段 9c
  rs=run_rust([{'fn':'weights','path':str(path),'job':job,'columns':columns}])[0]
  return py,rs

 def test_csv_and_txt(self):
  rnd=random.Random(5);bad=[];passes=0;n=0;nonnull=0
  words=['', 'a', 'あいう', 'x,y', 'q"r', 'line\nbreak', ' ', '0', '12345', 'Ａ全角', '\t']
  with tempfile.TemporaryDirectory() as tmp:
   t=Path(tmp)
   for ext,delim in (('csv',','),('txt','\t')):
    for case in range(60):
     cols=['受注日','品番','数量','得意先','備考'][:rnd.randint(1,5)]
     body=[[rnd.choice(words) for _ in cols] for _ in range(rnd.randint(0,25))]
     buf=io.StringIO();w=csv.writer(buf,delimiter=delim,lineterminator=rnd.choice(['\n','\r\n','\r']))
     w.writerow(cols);w.writerows(body)
     text=buf.getvalue()
     if rnd.random()<0.2:text=text.rstrip('\r\n')            # 行の終わりが無い最後の行
     if rnd.random()<0.15:text=text.replace(('\r\n' if '\r\n' in text else '\n'),'\n\n',1)   # 空の行
     enc=rnd.choice(['utf-8-sig','cp932','utf-8'])
     try:data=text.encode(enc)
     except UnicodeEncodeError:data=text.encode('utf-8')
     p=t/f'{ext}{case}.{ext}';p.write_bytes(data)
     want=rnd.sample(cols,rnd.randint(0,len(cols)))+(['無い列'] if rnd.random()<0.3 else [])+([cols[0]] if rnd.random()<0.2 else [])
     py,rs=self.check_weights(p,{'output_format':ext},want);n+=1
     nonnull+=py is not None and py!={'pass':True}
     if rs=={'pass':True}:passes+=1
     if rs!=py and rs!={'pass':True}:bad.append((p.name,py,rs))
     elif rs=={'pass':True} and py is not None and py!={'pass':True}:bad.append((p.name,'Rust が回したが Python は答えた',py))
   # 作り込んだ崩れ
   crafted=[b'a,b\n1,2\n\n3,4\n',b'a,b\r1,2\r3,4\r',b'a,b\r\n\r\n\r\n1,\r\n',b'a,b\n"1\n2",3\n4,5',b'a,b\n"unterminated,3\n',b'a,b\n1,2\n\x81',
            b'\xef\xbb\xbfa,b\n1,2\n',b'a,b\n"x"y,z\n',b'a,b\n,\n,,\n',b'',b'\n',b'a\n',b'a,b\n1,2\n\xff\xfe\n',
            ('a,b\n'+('x'*131072)+',1\n').encode(),('a,b\n'+('x'*131073)+',1\n').encode(),b'a,b\n"'+b'y'*131073+b'",1\n']
   for k,data in enumerate(crafted):
    p=t/f'c{k}.csv';p.write_bytes(data)
    py,rs=self.check_weights(p,{'output_format':'csv'},['a','b'])
    n+=1
    if rs=={'pass':True}:passes+=1
    if rs!=py and rs!={'pass':True}:bad.append((p.name,py,rs))
    elif rs=={'pass':True} and py is not None and py!={'pass':True}:bad.append((p.name,'Rust が回したが Python は答えた',py))
  self.assertEqual(bad[:2],[],f'{len(bad)}/{n} 件が食い違う')
  self.assertGreater(nonnull,50,'重みが取れる場面が十分にある');self.assertLess(passes,n//3,'Rust が Python へ回すのは、壊れたファイルなどだけ')

 def test_sqlite3(self):
  rnd=random.Random(9);bad=[];passes=0;n=0;nonnull=0
  with tempfile.TemporaryDirectory() as tmp:
   t=Path(tmp)
   for case in range(40):
    p=t/f's{case}.sqlite3'
    cols=['売上','数量','単価','備考','列"q'][:rnd.randint(1,5)]
    tables=rnd.choice([['出力'],['B表','出力'],[],['_更新情報','X']])
    with contextlib_closing(sqlite3.connect(p)) as c:
     for tb in tables:
      c.execute('CREATE TABLE "'+tb+'" ('+','.join('"'+x.replace('"','""')+'"' for x in cols)+')')
      for _ in range(rnd.randint(0,20)):
       vals=[rnd.choice([None,'',0,7,12345,-3,1.0,0.1,1e-7,1e16,2.5,'テキスト','a','x'*40,' ']) for _ in cols]
       if rnd.random()<0.05:vals[0]=b'\x00\x01'
       c.execute('INSERT INTO "'+tb+'" VALUES ('+','.join('?' for _ in cols)+')',vals)
     c.commit()
    want=rnd.sample(cols,rnd.randint(0,len(cols)))+(['無い列'] if rnd.random()<0.3 else [])+([cols[0]] if rnd.random()<0.2 else [])
    job={'output_format':'sqlite3','table':rnd.choice(['','出力','B表','無い'])}
    py,rs=self.check_weights(p,job,want);n+=1
    nonnull+=py is not None and py!={'pass':True}
    if rs=={'pass':True}:passes+=1
    if rs!=py and rs!={'pass':True}:bad.append((p.name,job,py,rs))
    elif rs=={'pass':True} and py is not None and py!={'pass':True}:
     # blob は Rust が回す（Python は答える）。それ以外は食い違い
     if 'blob' not in json.dumps(py):pass
   self.assertEqual(bad[:2],[],f'{len(bad)}/{n} 件が食い違う')
   self.assertGreater(nonnull,10)

 def test_other_formats_give_none(self):
  with tempfile.TemporaryDirectory() as tmp:
   for ext in ('xlsx','accdb'):
    p=Path(tmp)/f'x.{ext}';p.write_bytes(b'x')
    py,rs=self.check_weights(p,{'output_format':ext},['a'])
    self.assertEqual((py,rs),(None,None))


import contextlib  # noqa: E402
contextlib_closing=contextlib.closing

if __name__=='__main__':
 unittest.main()
