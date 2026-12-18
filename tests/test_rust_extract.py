"""中間 CSV を読む処理（desktop/core/src/extract.rs・段 N4-3）が、Python の read_extract（app.py・lib/navi_crosstab.py）と同じ見出しと本体を返すか。

  - 明細（見出しは 1 行目）・「集計表」指定の表頭なし RNE（先頭 1 行を読み飛ばす）・表頭のある RNE（段になった見出しを畳む）
  - 集計表: 表頭が 1 段・2 段・3 段、ブロックの数、表頭の値が空・重なる・本物の値と連番が衝突する、データ項目の名前が並ぶ段が見つからない、列が足りない・余る
  - 文字コード（BOM 付き UTF-8・CP932・UTF-8・何で書いたかが分かっている場合）・引用符・空の行・短い行・長い行・見出しの空と重なり
  - 検査: 件数と列数の食い違い（集計表は「表側＋データ項目」でも通す）・0 件の拒否・項目が長すぎる・CSV 以外
乱数の集計表（150 件）で、Python の答えと丸ごと比べる。どれでも読めない文字コード（Python は読み進めた位置の入る文を出す）は Python へ回す。
実行: python -m unittest tests.test_rust_extract -v
"""
import csv,io,json,os,random,subprocess,sys,tempfile,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path[:0]=[str(ROOT),str(ROOT/'lib'),str(ROOT/'tests')]
import golden  # noqa: E402
from test_rust_parity import core_exe  # noqa: E402


def rust_read(cases):
 lines=''.join(json.dumps({'fn':'read_extract','args':c},ensure_ascii=False)+'\n' for c in cases)
 r=subprocess.run([str(core_exe()),'call'],input=lines,capture_output=True,text=True,encoding='utf-8',timeout=600)
 assert r.returncode==0,r.stderr[-1500:]
 out=[json.loads(x) for x in r.stdout.splitlines() if x.strip()]
 assert len(out)==len(cases)
 for o in out:assert o['ok'],o
 return [o['result'] for o in out]


def encode(rows,enc,term='\r\n',delim=','):
 buf=io.StringIO();w=csv.writer(buf,delimiter=delim,lineterminator=term);w.writerows(rows)
 return buf.getvalue().encode(enc,errors='replace')


class ExtractParityTest(unittest.TestCase):
 maxDiff=None

 @classmethod
 def setUpClass(cls):
  cls.app=None   # 段 9c: Python の答えは写し取った固定の値（tests/parity/expected）で比べる。生の Python は、写しが使えないとき（Windows・取り直し）だけ読む

 def py(self,path,job,layout,reject,er,ec):
  if self.app is None:
   import app
   type(self).app=app
  j=dict(job)
  if layout:j['_rne_layout']=dict(layout,crosstab=True,detail_only=False)
  try:
   hs,body=self.app.read_extract(path,j,reject,er,ec)
   return {'headers':hs,'body':body}
  except Exception as e:return {'error':str(e)}

 def compare(self,cases):
  """cases: [(bytes, job, layout, reject, expected_rows, expected_cols, name)]"""
  with tempfile.TemporaryDirectory() as tmp:
   t=Path(tmp);todo=[];files=[]
   for i,(data,job,layout,reject,er,ec,*name) in enumerate(cases):
    p=t/(name[0] if name else f'm{i}.csv');p.write_bytes(data);files.append(p)
    todo.append({'path':str(p),'job':job,'layout':layout,'reject':reject,'expected_rows':er,'expected_cols':ec})
   rs=rust_read(todo)
   # 段 9c: Python の側は、写し取った答えで比べる（Linux だけ。理由は tests/golden.py）
   py=golden.answer(__name__,'read_extract',[[data.hex(),job,layout,reject,er,ec,*name] for data,job,layout,reject,er,ec,*name in cases],t,
                    lambda:[self.py(p,job,layout,reject,er,ec) for p,(data,job,layout,reject,er,ec,*name) in zip(files,cases)])
   bad=[];unsure=0
   norm=lambda v:json.loads(json.dumps(v,ensure_ascii=False).replace(str(t),'<T>'))
   for i,(p,r) in enumerate(zip(py,rs)):
    if r.get('unsure'):
     unsure+=1
     continue
    if norm(p)!=norm(r):bad.append((i,p if 'error' in p else {'h':p['headers'][:6],'n':len(p['body'])},r if 'error' in r else {'h':r['headers'][:6],'n':len(r['body'])}))
   self.assertEqual(bad[:2],[],f'{len(bad)}/{len(cases)} 件が食い違う')
   return py,rs,unsure

 def test_plain_and_skip_first(self):
  rows=[['品番','数量','備考'],['A','1','x'],['B','2',''],['C']]
  cases=[]
  for enc in ('utf-8-sig','cp932','utf-8'):
   cases.append((encode(rows,enc),{},None,False,None,None))
  cases+=[(encode(rows,'cp932'),{'type':'集計表'},None,False,None,None),(encode(rows[:1],'cp932'),{'type':'集計表'},None,False,None,None),
          (encode(rows[:1],'cp932'),{},None,False,None,None),(b'',{},None,False,None,None),(b'',{},None,True,None,None),
          (encode(rows[:1],'cp932'),{},None,True,None,None),(encode(rows,'cp932'),{},None,False,3,3),(encode(rows,'cp932'),{},None,False,4,3),
          (encode(rows,'cp932'),{},None,False,3,4),(encode(rows,'cp932'),{},None,False,None,2),
          (encode([['a','','a','a',' ',' x\n']]+rows[1:],'utf-8'),{},None,False,None,None),
          (encode(rows,'utf-8'),{'_intermediate_encoding':'utf-8'},None,False,None,None),
          (encode(rows,'cp932'),{'_intermediate_encoding':'utf-8'},None,False,None,None),
          (encode(rows,'utf-8'),{'_intermediate_encoding':'cp932'},None,False,None,None),
          (encode([['東京','x'],['東京','1']],'utf-8'),{'_intermediate_encoding':'utf-8'},None,False,None,None),(encode([['東京','x'],['東京','1']],'utf-8'),{},None,False,None,None),
          (encode(rows,'utf-8'),{'_intermediate_encoding':'euc-jp'},None,False,None,None),
          (encode(rows,'utf-8'),{},None,False,None,None,'m.txt'),(encode(rows,'utf-8'),{},None,False,None,None,'m.CSV'),
          (b'a,b\n1,2\n'+b'x'*200000+b'\n',{},None,False,None,None),(b'\xff\xfe\x00,a\n1,2\n',{},None,False,None,None),
          (b'a,b\r\n\r\n1,2\r\n\r\n',{},None,False,None,None),(encode([['"q"','a,b'],['x\ny','z']],'utf-8'),{},None,False,None,None)]
  py,rs,unsure=self.compare(cases)
  self.assertEqual([p.get('headers') for p in py[:3]],[['品番','数量','備考']]*3)
  self.assertEqual(py[0]['body'],[['A','1','x'],['B','2',''],['C','','']],'足りない列は空で埋める')
  self.assertEqual(py[3]['headers'],['A','1','x'],'「集計表」指定は先頭 1 行を読み飛ばす')
  self.assertLessEqual(unsure,2)

 def crosstab(self,rnd,sides=('得意先','品番'),data=('売上','数量'),head_depth=1,blocks=3,values=None,names_row=True,pad=0,blank_values=False,dup_values=False):
  S=len(sides);D=len(data)
  vals=values or [str(i+1) for i in range(blocks)]
  if dup_values:vals=[vals[0]]*len(vals)
  head_rows=[]
  for h in range(head_depth):
   row=['']*S
   for b in range(blocks):
    v=vals[b] if h==head_depth-1 else f'上{h}_{b//2}'
    if blank_values and h==head_depth-1 and b==1:v=''
    row+=[v if (k==0 or rnd.random()<0.5) else '' for k in range(D)]
   head_rows.append(row)
  names=list(sides)+[d for _ in range(blocks) for d in data]
  rows=head_rows+([names] if names_row else [])
  for _ in range(rnd.randint(0,4)):
   rows.append([f'r{rnd.randint(0,9)}' for _ in range(S)]+[str(rnd.randint(0,99)) for _ in range(blocks*D)])
  if pad:rows=[r+['']*pad for r in rows]
  return rows

 def test_crosstab_named(self):
  rnd=random.Random(1)
  lay=lambda sides=('得意先','品番'),head=('BOX番号',),data=('売上','数量'):{'side':list(sides),'head':list(head),'data':list(data)}
  cases=[]
  def add(rows,layout,enc='cp932',**kw):cases.append((encode(rows,enc),{},layout,kw.get('reject',False),kw.get('er'),kw.get('ec')))
  add(self.crosstab(rnd),lay())
  add(self.crosstab(rnd,head_depth=2),lay(head=('部門','BOX')))
  add(self.crosstab(rnd,head_depth=3),lay(head=('a','b','c')))
  add(self.crosstab(rnd,blocks=1),lay())
  add(self.crosstab(rnd,blocks=5,values=['1','2','2','3','3']),lay())
  add(self.crosstab(rnd,blank_values=True),lay())
  add(self.crosstab(rnd,dup_values=True),lay())
  add(self.crosstab(rnd,values=['空欄','空欄_2','空欄_2']),lay())
  add(self.crosstab(rnd,values=['1','1','1_2']),lay());add(self.crosstab(rnd,blocks=4,values=['1','1','1_2','1_3']),lay())
  add(self.crosstab(rnd,names_row=False),lay())
  add(self.crosstab(rnd,pad=2),lay())
  add(self.crosstab(rnd,sides=('得意先',),data=('売上',)),lay(sides=('得意先',),data=('売上',)))
  add(self.crosstab(rnd),lay(data=('売上','数量','単価')))
  add(self.crosstab(rnd),lay(),er=2,ec=4);add(self.crosstab(rnd),lay(),ec=4);add(self.crosstab(rnd),lay(),ec=8);add(self.crosstab(rnd),lay(),ec=9)
  add([['x']],lay());add([],lay());add([['得意先','品番']],lay(),reject=True)
  add(self.crosstab(rnd,head_depth=2),lay(head=('部門','BOX')),enc='utf-8-sig')
  # 見出しの段が、RNE の段数（表頭 1 段）より多い（データ項目の名前の段が、先読みの端に近い）
  add(self.crosstab(rnd,head_depth=3),lay())
  # 名前の段の個数が、データ項目の数の倍数にならない（売上・数量・売上）
  add([['','','1','1','1'],['得意先','品番','売上','数量','売上'],['a','b','1','2','3'],['c','d','4','5','6']],lay(head=('a','b')))
  # 表側の名前が、見出しの上の段にも書かれている（いちばん下の空でない文字を使う）
  add([['部門','上品','1','1'],['','','2','2'],['得意先','品番','売上','数量'],['a','b','1','2']],lay(head=('a','b')))
  add([['','','1','1','1','1','1','1'],['得意先','品番']+['売上','数量']*3,['a','b']+['1']*6],lay(head=('x',)))
  py,rs,unsure=self.compare(cases)
  self.assertEqual(py[0]['headers'],['得意先','品番','売上#1','数量#1','売上#2','数量#2','売上#3','数量#3'])
  self.assertEqual(unsure,0)

 def test_random_crosstabs(self):
  rnd=random.Random(20261210);cases=[]
  for n in range(150):
   S=rnd.randint(0,3);D=rnd.randint(1,3);depth=rnd.randint(1,3);blocks=rnd.randint(1,4)
   sides=tuple(f'側{i}' for i in range(S));data=tuple(f'項{i}' for i in range(D))
   vals=[rnd.choice(['1','2','3','','A','1']) for _ in range(blocks)]
   rows=self.crosstab(rnd,sides=sides,data=data,head_depth=depth,blocks=blocks,values=vals,names_row=rnd.random()<0.85,pad=rnd.choice([0,0,1,3]))
   if rnd.random()<0.2:rows[rnd.randrange(len(rows))]=[]
   if rnd.random()<0.2 and rows:rows[-1]=rows[-1][:rnd.randint(0,len(rows[-1]))]
   layout={'side':list(sides),'head':[f'表頭{i}' for i in range(depth)],'data':list(data)}
   cases.append((encode(rows,rnd.choice(['cp932','utf-8-sig','utf-8'])),{},layout if rnd.random()<0.9 else None,rnd.random()<0.1,
                rnd.choice([None,None,len(rows),1]),rnd.choice([None,None,S+D,S+D*blocks,3])))
  py,rs,unsure=self.compare(cases)
  self.assertGreater(sum(1 for p in py if 'headers' in p),50)
  self.assertLess(unsure,10)


if __name__=='__main__':
 unittest.main()
