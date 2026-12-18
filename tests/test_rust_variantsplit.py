"""値ごとに分ける取り方の振り分けと判定（desktop/core/src/variantsplit.rs・段 N4-14）が、Python（lib/navi_variants.py の split_csv・need_relax・
relax_hint・relaxed・summary）と同じ結果になるか。

中間 CSV を、乱数で（cp932・BOM 付き UTF-8・UTF-8 で）作り、同じ指図を Python と Rust に流して、返り値と、書いた値ごとのファイルの中身（バイト）を比べる。
空のマス（上の値を引き継ぐ）・空の行・全部空の行・引用符と改行を含む欄・分ける値の指定（足りない値は空のファイル）・出てきた値すべて（上限を超えたら失敗）・
列が無い・見出しだけ・空のファイル・短い行・文字コードを読み違える並びを確かめる。
実行: python -m unittest tests.test_rust_variantsplit -v
"""
import json,random,subprocess,sys,tempfile,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path[:0]=[str(ROOT),str(ROOT/'lib'),str(ROOT/'tests')]
import golden  # noqa: E402
from test_rust_parity import core_exe  # noqa: E402


def rust(cases):
 lines=''.join(json.dumps({'fn':'variant_split','args':c},ensure_ascii=False)+'\n' for c in cases)
 r=subprocess.run([str(core_exe()),'call'],input=lines,capture_output=True,text=True,encoding='utf-8',timeout=300)
 assert r.returncode==0,r.stderr[-1500:]
 out=[json.loads(x) for x in r.stdout.splitlines() if x.strip()]
 assert len(out)==len(cases)
 for o in out:assert o['ok'],o
 return [o['result'] for o in out]


def dump(d):
 return {p.name:p.read_bytes().hex() for p in sorted(Path(d).glob('*')) if p.is_file()}


def norm(v,d):
 s=json.dumps(v,ensure_ascii=False).replace(str(d).replace('\\','\\\\'),'<D>').replace(str(d),'<D>')
 return json.loads(s)


class VariantSplitParityTest(unittest.TestCase):
 maxDiff=None

 @classmethod
 def setUpClass(cls):
  cls.nv_=None   # 段 9c: Python の答えは写し取った固定の値（tests/parity/expected）で比べる。生の Python は、写しが使えないとき（Windows・取り直し）だけ読む

 @property
 def nv(self):
  if self.nv_ is None:
   import navi_variants
   type(self).nv_=navi_variants
  return self.nv_

 def one(self,raw,item,values,limit=300):
  """1 つのファイルを Python と Rust で分けて、返り値と書いたファイルを比べる"""
  with tempfile.TemporaryDirectory() as tmp:
   t=Path(tmp);src=t/'in.csv';src.write_bytes(raw)
   def py_side():
    out=t/'py'/'out'
    try:v={'v':json.loads(json.dumps(self.nv.split_csv(src,item,values,out,limit=limit),ensure_ascii=False))}
    except Exception as e:v={'error':str(e)}
    # 失敗したときに途中まで書いたファイルは、呼ぶ側が作業の置き場ごと消すので比べない（成功したときだけ、書いたファイルの中身まで比べる）
    return (norm(v,out),dump(out) if out.is_dir() and 'v' in v else None)
   # 段 9c: Python の側は、写し取った答えで比べる（Linux だけ。理由は tests/golden.py）
   py=golden.answer(__name__,'split_csv',{'raw':raw.hex(),'item':item,'values':values,'limit':limit},t,py_side,restore=False)
   out=t/'rs'/'out'
   v=rust([{'op':'split','path':str(src),'item':item,'values':values,'out':str(out),'limit':limit}])[0]
   rs=golden.rt((norm(v,out),dump(out) if out.is_dir() and 'v' in v else None))
   self.assertEqual(rs,py,(raw[:200],item,values))
   return py[0]

 def make(self,rnd,enc):
  items=['東京','大阪','名古屋','札幌','福岡','a,b','引用"符"','x']
  head=['日付','拠点','金額','備考']
  rows=[head]
  last=''
  for _ in range(rnd.randint(0,25)):
   k=rnd.random()
   if k<0.08:rows.append([])                                   # 空の行
   elif k<0.14:rows.append(['','','',''])                       # 全部空
   elif k<0.2:rows.append(['d','','1','メモ'])                  # 拠点が空（上の値を引き継ぐ）
   elif k<0.25:rows.append(['d'])                               # 短い行
   elif k<0.3:rows.append(['d',' '+rnd.choice(items)+' ','2','改\r\n行'])   # 前後の空白・欄の中の改行
   else:rows.append(['d',rnd.choice(items),str(rnd.randint(0,999)),rnd.choice(['','メモ','a"b','c,d'])])
  import csv,io
  buf=io.StringIO();csv.writer(buf,lineterminator='\r\n').writerows(rows)
  s=buf.getvalue()
  if enc=='utf-8-sig':return b'\xef\xbb\xbf'+s.encode('utf-8')
  return s.encode(enc,errors='replace') if enc!='cp932' else s.encode('cp932',errors='replace')

 def test_random_files(self):
  rnd=random.Random(11);n=0
  for _ in range(120):
   enc=rnd.choice(['cp932','utf-8-sig','utf-8']);raw=self.make(rnd,enc)
   item=rnd.choice(['拠点','拠点','拠点','無い列','日付'])
   values=rnd.choice([None,None,['東京','大阪'],['大阪','東京','存在しない'],['x'],[],['東京','東京']])
   limit=rnd.choice([300,300,3,1])
   self.one(raw,item,values,limit);n+=1
  self.assertEqual(n,120)

 def test_edges(self):
  self.one(b'','拠点',None)
  self.one(b'\r\n','拠点',None)
  self.one('拠点,金額\r\n'.encode('cp932'),'拠点',None)                       # 見出しだけ
  self.one('拠点,金額\r\n'.encode('cp932'),'拠点',['東京'])                    # 見出しだけ・値の指定（空のファイルを作る）
  self.one('拠点,金額\r\n東京,1\r\n,2\r\n,3\r\n大阪,4\r\n'.encode('cp932'),'拠点',None)   # 空のマスは上の値を引き継ぐ
  self.one(',金額\r\n,1\r\n東京,2\r\n'.encode('cp932'),'拠点',None)            # 見出しに無い
  self.one('拠点,金額\r\n,1\r\n東京,2\r\n'.encode('cp932'),'拠点',None)        # 先頭から値が空の行は、どこにも入れない
  self.one('拠点,金額\r\n東京\r\n,\r\n'.encode('cp932'),'金額',None)           # 短い行
  self.one('拠点,金額\r\n東京\r\n'.encode('cp932'),'金額',None)
  self.one('拠点\r\n東京\r\n\r\n,\r\n'.encode('cp932'),'拠点',None)
  self.one('拠点\r\n東京\r\n'.encode('cp932')+b'\xff\xfe','拠点',None)         # どの文字コードでも読めない
  self.one(('拠点,金額\r\n'+''.join(f'値{i},1\r\n' for i in range(10))).encode('cp932'),'拠点',None,limit=9)   # 上限ちょうど・超える
  self.one(('拠点,金額\r\n'+''.join(f'値{i},1\r\n' for i in range(10))).encode('cp932'),'拠点',None,limit=10)
  self.one(('拠点,金額\r\n東京,'+'あ'*140000+'\r\n').encode('utf-8'),'拠点',None)   # 1 項目が大きすぎる

 def test_judgements(self):
  rnd=random.Random(5);cases=[]
  names=['a','b','c','d','東京']
  for _ in range(400):
   values=rnd.sample(names,rnd.randint(0,4));keys=rnd.sample(names,rnd.randint(0,3));found=rnd.sample(names,rnd.randint(0,5));every=rnd.random()<0.4
   cases+=[{'op':'need_relax','values':values,'keys':keys,'every':every},{'op':'relax_hint','values':values,'keys':keys},
           {'op':'relaxed','values':values,'keys':keys,'found':found,'every':every}]
  got=rust(cases)
  def live():
   out=[]
   for c in cases:
    if c['op']=='need_relax':p=self.nv.need_relax(c['values'],c['keys'],c['every'])
    elif c['op']=='relax_hint':p=self.nv.relax_hint(c['values'],c['keys'])
    else:p=self.nv.relaxed(c['found'],c['keys'],c['values'],c['every'])
    out.append({'v':p})
   return out
  pys=golden.answer(__name__,'judgements',cases,None,live)   # 段 9c
  for c,r,p in zip(cases,got,pys):self.assertEqual(r,p,c)

 def test_summary(self):
  rnd=random.Random(9);cases=[]
  for _ in range(200):
   res=[{'value':rnd.choice(['東京','大阪','a']),'ok':rnd.random()<0.6,'rows':rnd.choice([0,5,999,1000,1234567,None]),'error':rnd.choice(['','失敗です','x'*90,'あ'*61])} for _ in range(rnd.randint(0,5))]
   cases.append({'op':'summary','results':res})
  pys=golden.answer(__name__,'summary',cases,None,lambda:[{'v':self.nv.summary(c['results'])} for c in cases])   # 段 9c
  for c,r,p in zip(cases,rust(cases),pys):self.assertEqual(r,p,c)


if __name__=='__main__':unittest.main()
