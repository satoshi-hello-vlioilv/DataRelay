"""行分割の下調べに使う計算（desktop/core/src/rowplan.rs・段 N3b-5）が、Python（app.py の column_samples・axis_balance_scores・row_split_candidates・range_cuts・
row_condition_calls・balance_groups・row_split_breakdown）と同じ答えか。

直近の出力ファイル（CSV・TXT・SQLite3）から、列ごとの値の分布を数え、軸の散らばり（いちばん多い値の割合・空の行）と、行を分ける候補（範囲で区切る列・値を組に配る列）を出す。
数字だけの列は数として並べる（'999' と '1898'）。乱数で作ったファイル（数字・文字・空・符号化・同名の列・種類の多い列）で、答えを丸ごと比べる。
値の種類が 5000 を超える列は、Python は乱数（Random(20260808)）の標本抽出になる。Rust も同じ乱数（pyrandom.rs）で同じ標本を残し、答えを丸ごと比べる（test_sampled_columns）。
実行: python -m unittest tests.test_rust_rowplan -v
"""
import contextlib,csv,io,json,os,random,sqlite3,subprocess,sys,tempfile,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path[:0]=[str(ROOT),str(ROOT/'lib'),str(ROOT/'tests')]
import golden  # noqa: E402
from test_rust_parity import core_exe  # noqa: E402


def run_rust(cases):
 lines=''.join(json.dumps({'fn':'row_plan','args':c},ensure_ascii=False)+'\n' for c in cases)
 r=subprocess.run([str(core_exe()),'call'],input=lines,capture_output=True,text=True,encoding='utf-8',timeout=600)
 assert r.returncode==0,r.stderr[-1500:]
 out=[json.loads(x) for x in r.stdout.splitlines() if x.strip()]
 assert len(out)==len(cases)
 for o in out:assert o['ok'],o
 return [o['result'] for o in out]


def make_value(rnd,kind):
 if kind=='num':return rnd.choice(['','0','7','12','999','1898','-3','1.5','2.25','100','0.5',' 4 '])
 if kind=='text':return rnd.choice(['','東京','大阪','A','B','c','名古屋','支店 1','Z'])
 if kind=='mixed':return rnd.choice(['','1','2','x','10','y'])
 if kind=='few':return rnd.choice(['a','b'])
 if kind=='wide':return str(rnd.randint(0,400))
 if kind=='many':return f'k{rnd.randint(0,5400)}'
 return ''


class RowPlanParityTest(unittest.TestCase):
 maxDiff=None

 @classmethod
 def setUpClass(cls):
  cls.app=None   # 段 9c: Python の答えは写し取った固定の値（tests/parity/expected）で比べる。生の Python は、写しが使えないとき（Windows・取り直し）だけ読む

 def pyans(self,t,fn,c):
  """Python の答え。写し取った答えがあればそれ（Linux だけ。理由は tests/golden.py）。頼みに、読ませるファイルの中身の控えを入れる。"""
  return golden.answer(__name__,fn,{'c':c,'sha':golden.file_sha(c['path']) if c.get('path') else ''},t,lambda:json.loads(json.dumps(self.py(fn,dict(c)),ensure_ascii=False,default=str)))

 def py(self,fn,c):
  if self.app is None:
   import app
   type(self).app=app
  a=self.app
  try:
   job=c.get('job') or {}
   if fn=='scores':
    a._viewer_output_path=lambda j,cfg,p=c['path']:Path(p)
    return a.axis_balance_scores(job,{},c['names'])
   if fn=='candidates':return a.row_split_candidates(c['path'],job,c['columns'],c['removable'],c['parts'])
   if fn=='breakdown':return a.row_split_breakdown(c.get('timing'),c.get('deferred'))
  except Exception:return {'pass':True}
  raise KeyError(fn)

 def build(self,t,rnd,case,ext):
  kinds=[rnd.choice(['num','text','mixed','few','wide','empty','many']) for _ in range(rnd.randint(2,5))]
  names=[rnd.choice(['得意先','支店','明細','数量','備考','区分'])+str(i) for i in range(len(kinds))]
  if rnd.random()<0.15 and len(names)>2:names[1]=names[0]            # 同名の列
  rows=[[make_value(rnd,k) for k in kinds] for _ in range(rnd.choice([0,1,2,5,40,300]))]
  p=t/f'f{case}.{ext}'
  if ext=='sqlite3':
   with contextlib.closing(sqlite3.connect(p)) as c:
    c.execute('CREATE TABLE "出力" ('+','.join(f'"{n}{i}"' for i,n in enumerate(names))+')')
    for r in rows:c.execute('INSERT INTO "出力" VALUES ('+','.join('?' for _ in names)+')',[(None if v=='' and rnd.random()<0.5 else (float(v) if k=='num' and v.strip() and rnd.random()<0.3 and v.strip().lstrip('-').replace('.','',1).isdigit() else v)) for v,k in zip(r,kinds)])
    c.commit()
   names=[f'{n}{i}' for i,n in enumerate(names)]
  else:
   buf=io.StringIO();w=csv.writer(buf,delimiter=',' if ext=='csv' else '\t',lineterminator=rnd.choice(['\n','\r\n']));w.writerow(names);w.writerows(rows)
   p.write_bytes(buf.getvalue().encode(rnd.choice(['utf-8-sig','cp932','utf-8'])))
  return p,names,kinds

 def test_scores_and_candidates(self):
  rnd=random.Random(21);bad=[];n=0;passes=0;answered=0
  with tempfile.TemporaryDirectory() as tmp:
   t=Path(tmp)
   for case in range(160):
    ext=rnd.choice(['csv','txt','sqlite3'])
    p,names,kinds=self.build(t,rnd,case,ext)
    job={'output_format':ext,'table':'出力'}
    removable=[x for x in names if rnd.random()<0.5]
    extra=['無い列'] if rnd.random()<0.2 else []
    parts=rnd.choice([2,2,3,4])
    jobs=[('scores',{'path':str(p),'job':job,'names':names+extra}),('candidates',{'path':str(p),'job':job,'columns':names+extra,'removable':removable,'parts':parts})]
    for fn,c in jobs:
     r=run_rust([dict(c,fn=fn)])[0];py=self.pyans(t,fn,c);n+=1
     if py not in (None,{'pass':True},{}):answered+=1
     if r=={'pass':True}:
      passes+=1
      if py!={'pass':True} and 'many' not in kinds:bad.append((case,fn,'Rust が回したが Python は答えた',py))
      continue
     if r!=py:bad.append((case,fn,ext,kinds,py,r))
  self.assertEqual(bad[:2],[],f'{len(bad)}/{n} 件が食い違う')
  self.assertGreater(answered,150,'答えが出る場面が十分にある');self.assertLess(passes,n//3)

 def test_scores_when_no_axis_name_matches_the_output(self):
  # 出力の表に調べる列が 1 つも無い（SQLite3 で軸の名前が出力の列名と合わない）。Python は以前ここで落ちていた
  with tempfile.TemporaryDirectory() as tmp:
   p=Path(tmp)/'o.sqlite3'
   with contextlib.closing(sqlite3.connect(p)) as c:
    c.execute('CREATE TABLE "出力" ("a","b")');c.execute('INSERT INTO "出力" VALUES (1,2)');c.commit()
   c={'path':str(p),'job':{'output_format':'sqlite3','table':'出力'},'names':['軸1','軸2'],'fn':'scores'}
   self.assertEqual(self.pyans(Path(tmp),'scores',c),{});self.assertEqual(run_rust([c])[0],{})

 def test_numbers_are_sorted_as_numbers(self):
  with tempfile.TemporaryDirectory() as tmp:
   p=Path(tmp)/'n.csv';p.write_text('金額,区分\n999,a\n1898,b\n20,a\n5,b\n1000,a\n300,b\n',encoding='utf-8')
   c={'path':str(p),'job':{'output_format':'csv'},'columns':['金額','区分'],'removable':['金額'],'parts':2,'fn':'candidates'}
   r=run_rust([c])[0];py=self.pyans(Path(tmp),'candidates',c)
   self.assertEqual(r,py);first=r['candidates'][0]
   self.assertEqual((first['column'],first['order'],first['method']),('金額','numeric','range'))
   self.assertEqual(first['api']['calls'][0]['lcheck'],0);self.assertEqual(first['api']['calls'][1]['lcheck'],1)

 def test_breakdown(self):
  cs=[{'timing':t} for t in (None,{},{'execute':0,'save':0},{'execute':12.5,'save':3.25},{'execute':'x'},{'execute':0.005,'save':0.004},{'execute':10})]
  t={'execute':12.5,'save':3.25,'rows':1234,'bytes':5000000}
  cs+=[{'timing':a,'deferred':d} for a in (t,{'execute':10,'save':0},{'execute':0.5,'save':2,'bytes':7},{},None) for d in ({'rows':0,'execute_seconds':4.1},{'rows':55,'execute_seconds':99},{'rows':7,'execute_seconds':0},{},None)]
  for c in cs:
   r=run_rust([dict(c,fn='breakdown')])[0]
   if c['timing']==({'execute':'x'}):continue
   self.assertEqual(r,self.pyans(None,'breakdown',c))

 def cand(self,p,job,columns,removable,parts=2):
  c={'path':str(p),'job':job,'columns':columns,'removable':removable,'parts':parts,'fn':'candidates'}
  r=run_rust([c])[0];py=self.pyans(Path(p).parent,'candidates',c)
  self.assertEqual(r,py);return r

 def test_digit_limits_value_count_limits_and_top_eight(self):
  with tempfile.TemporaryDirectory() as tmp:
   t=Path(tmp)
   # 数字に見える長さの上限（18 桁まで数、19 桁は文字として並べる）
   rows=[[str(10**17+i*7),str(10**18+i*7),'a' if i%2 else 'b'] for i in range(30)]
   buf=io.StringIO();w=csv.writer(buf);w.writerow(['n18','n19','k']);w.writerows(rows)
   p=t/'d.csv';p.write_bytes(buf.getvalue().encode('utf-8'))
   r=self.cand(p,{'output_format':'csv'},['n18','n19','k'],['n18','n19'])
   orders={x['column']:x['order'] for x in r['candidates'] if x['method']=='range'}
   self.assertEqual(orders,{'n18':'numeric','n19':'text'})
   # 値の種類がちょうど 200・201 の列（管理ポイント側は 200 まで列挙する）
   rows=[[str(i%200),str(i%201)] for i in range(402)]
   buf=io.StringIO();w=csv.writer(buf);w.writerow(['c200','c201']);w.writerows(rows)
   p=t/'e.csv';p.write_bytes(buf.getvalue().encode('utf-8'))
   r=self.cand(p,{'output_format':'csv'},['c200','c201'],[])
   self.assertEqual([x['column'] for x in r['candidates']],['c200'])
   # 候補は良い順に 8 件まで
   cols=[f'k{i}' for i in range(11)]
   rows=[[rnd_v for rnd_v in [f'v{(r*(i+1))%3}' for i in range(11)]] for r in range(60)]
   buf=io.StringIO();w=csv.writer(buf);w.writerow(cols);w.writerows(rows)
   p=t/'f.csv';p.write_bytes(buf.getvalue().encode('utf-8'))
   r=self.cand(p,{'output_format':'csv'},cols,[],3)
   self.assertEqual(len(r['candidates']),8);self.assertEqual(r['examined'],11)

 def write_wide(self,t,name,ext,rnd,rows,kinds,names):
  """種類の多い列を含む出力を書く。kinds は列ごとの値の作り方（'id' 重ならない整数、'dec' 小数つき、'code' 文字、'few' 2 種、'wide' 400 種、'skew' 先頭だけ種類が多い）。"""
  ids=rnd.sample(range(10**7),rows)
  def val(k,i):
   if k=='id':return str(ids[i])
   if k=='dec':return rnd.choice(['',f'{rnd.randint(0,10**6)}.{rnd.randint(0,99)}',str(rnd.randint(0,10**6))])
   if k=='code':return f'k{rnd.randint(0,rows*3)}'
   if k=='few':return rnd.choice(['a','b'])
   if k=='skew':return str(i) if i<5200 else str(rnd.choice([0,1,2,3,2600,2601]))   # 先頭は種類が多く、あとは同じ値の繰り返し（標本に同じ値が並ぶ）
   return str(rnd.randint(0,400))
  data=[[val(k,i) for k in kinds] for i in range(rows)]
  p=t/f'{name}.{ext}'
  if ext=='sqlite3':
   with contextlib.closing(sqlite3.connect(p)) as c:
    c.execute('CREATE TABLE "出力" ('+','.join(f'"{n}"' for n in names)+')')
    c.executemany('INSERT INTO "出力" VALUES ('+','.join('?' for _ in names)+')',data);c.commit()
  else:
   buf=io.StringIO();w=csv.writer(buf,delimiter=',' if ext=='csv' else '\t',lineterminator='\n');w.writerow(names);w.writerows(data)
   p.write_bytes(buf.getvalue().encode(rnd.choice(['utf-8-sig','cp932','utf-8'])))
  return p

 def test_sampled_columns(self):
  """種類が 5000 を超える列は標本になる。標本の残し方（最初の 4000 種＋1 件、そのあとは乱数で入れ替え）と、列をまたいで 1 つの乱数を共有する順序まで Python と同じ。"""
  rnd=random.Random(20260808);n=0;sampled=0
  with tempfile.TemporaryDirectory() as tmp:
   t=Path(tmp)
   # 5000 行（ちょうど上限。まだ正確に数える）・5001 行（5001 番目の種で標本へ切り替わる）・4000 を超えて乱数で入れ替わる行数
   for case,(rows,ext) in enumerate([(5000,'csv'),(5001,'csv'),(5002,'txt'),(9000,'csv'),(9000,'sqlite3'),(14000,'txt'),(14000,'sqlite3')]):
    kinds=['id','code','few','dec','wide','skew']
    names=['伝票','得意先','区分','金額','支店','偏り']
    if case%3==2:names[3]=names[0]                                  # 同名の列（あとの列が前の列を上書きする）
    p=self.write_wide(t,f'w{case}',ext,rnd,rows,kinds,names)
    job={'output_format':ext,'table':'出力'}
    for removable,parts in [(['伝票','金額'],2),(['伝票','得意先','金額','偏り'],3),(['偏り'],2),([],4)]:
     for fn,c in (('scores',{'path':str(p),'job':job,'names':names}),('candidates',{'path':str(p),'job':job,'columns':names,'removable':removable,'parts':parts})):
      r=run_rust([dict(c,fn=fn)])[0];py=self.pyans(t,fn,c);n+=1
      self.assertNotEqual(r,{'pass':True},f'{rows}行 {ext} {fn}: Rust は標本の列も答える')
      self.assertEqual(r,py,f'{rows}行 {ext} {fn} {removable}')
      if fn=='candidates' and rows>5000:
       sampled+=sum(1 for x in r['candidates'] if x['method']=='range' and x['exact'] is False)
  self.assertGreater(sampled,10,'標本の列から区切りを出す場面が十分にある')

 def test_sampled_range_is_stretched_to_all_rows(self):
  with tempfile.TemporaryDirectory() as tmp:
   t=Path(tmp);rnd=random.Random(5)
   p=self.write_wide(t,'s','csv',rnd,6500,['id','few'],['伝票','区分'])
   r=self.cand(p,{'output_format':'csv'},['伝票','区分'],['伝票'],3)
   top=[x for x in r['candidates'] if x['column']=='伝票'][0]
   self.assertEqual((top['exact'],top['distinct'],top['method']),(False,None,'range'))
   self.assertEqual(top['rows'],6500)
   self.assertLess(abs(sum(g['rows'] for g in top['groups'])-6500),3)

 def test_sampled_management_point_is_not_listed_and_has_no_weights(self):
  """種類が多すぎる管理ポイント（範囲で割れない列）は候補に出ない。軸の散らばりも測らない（Python と同じ）。"""
  with tempfile.TemporaryDirectory() as tmp:
   t=Path(tmp);rnd=random.Random(6)
   p=self.write_wide(t,'m','csv',rnd,9000,['code','few'],['得意先','区分'])
   job={'output_format':'csv'}
   r=self.cand(p,job,['得意先','区分'],[],2)
   self.assertEqual([x['column'] for x in r['candidates']],['区分']);self.assertEqual(r['examined'],2)
   c={'path':str(p),'job':job,'names':['得意先','区分'],'fn':'scores'}
   self.assertEqual(run_rust([c])[0],self.pyans(t,'scores',c))
   self.assertEqual(list(run_rust([c])[0]),['区分'])


if __name__=='__main__':
 unittest.main()
