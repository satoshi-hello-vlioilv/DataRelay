"""行分割に使う「軸」を選ぶ規則（desktop/core/src/rowaxis.rs・段 N3b-5）が、Python（app.py の axis_usable・axis_filter_too_long・row_filter_cost・pick_row_axis・
pick_row_axis_by_mode と lib/navi_split.py の row_axis_choice）と同じ答え・同じ理由の文になるか。

使えない理由の文と、選んだ理由の文は、画面にそのまま出る。乱数で作った軸（期間・値の数・値の見本・読めなかった理由・置き場・番号）・散らばり・拒否された軸・決め方（4 通りと不正な値）を
同じ関数へ流し、答え（選んだ軸・並べた一覧・理由）を丸ごと比べる。Python が例外にする値（読めない数）は、Rust が Python へ回すこと。
実行: python -m unittest tests.test_rust_rowaxis -v
"""
import json,os,random,subprocess,sys,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path[:0]=[str(ROOT),str(ROOT/'lib'),str(ROOT/'tests')]
import golden  # noqa: E402
from test_rust_parity import core_exe  # noqa: E402


def run_rust(cases):
 lines=''.join(json.dumps({'fn':'row_axis','args':c},ensure_ascii=False)+'\n' for c in cases)
 r=subprocess.run([str(core_exe()),'call'],input=lines,capture_output=True,text=True,encoding='utf-8',timeout=300)
 assert r.returncode==0,r.stderr[-1500:]
 out=[json.loads(x) for x in r.stdout.splitlines() if x.strip()]
 assert len(out)==len(cases)
 for o in out:assert o['ok'],o
 return [o['result'] for o in out]


def fake_axis(rnd,i):
 name=rnd.choice(['得意先','支店','明細番号','月度','備考','区分','ﾛｯﾄ番号',f'軸{i}','列"q'])+(str(i) if rnd.random()<0.5 else '')
 a={'name':name,'location':rnd.choice(['表側','表側','表頭','条件','その他']),'index':rnd.choice([0,1,2,3,None]),'type_name':'x'}
 r=rnd.random()
 if r<0.15:
  a['is_time']=rnd.choice([True,1]);a['period']=rnd.choice([{},{'from':'20250101','to':'20250331'},{'from':'20250101'},None,{'from':'','to':'x'}])
 else:
  a['is_time']=rnd.choice([False,None,0])
 a['over8000']=rnd.choice([False,False,False,True,None])
 a['category_count']=rnd.choice([None,0,1,2,3,5,73,1746,2501,5000,7282,'5','1',2.0,True])
 a['category_error']=rnd.choice(['','','サーバーが断った','値を読めない'])
 a['categories']=[rnd.choice(['A','東京','x'*rnd.randint(1,30),'長い名前'*rnd.randint(1,8)]) for _ in range(rnd.choice([0,0,3,6,40]))]
 return a


def fake_case(rnd):
 axes=[fake_axis(rnd,i) for i in range(rnd.randint(0,6))]
 names=[a['name'] for a in axes]
 scores={n:{'top_share':rnd.choice([0.1,0.285,0.5,0.86,1.0]),'distinct':rnd.randint(1,50),'rows':rnd.randint(1,1000),'blank_rows':rnd.choice([0,0,0,3,42])} for n in names if rnd.random()<0.6}
 blocked={n:{'reason':rnd.choice(['条件式が長すぎる','','サーバーが断った'])} for n in names if rnd.random()<0.2}
 return {'axes':axes,'parts':rnd.choice([1,2,2,3,4,8]),'scores':scores if rnd.random()<0.85 else {},'blocked':blocked,
         'mode':rnd.choice(['first','index','name','balanced','x','']),'index':rnd.randint(1,4),
         'name':rnd.choice(names+['無い軸',' ',''] if names else ['無い軸',''])+rnd.choice(['',' ']),'prefer':rnd.choice(names+[''] if names else [''])}


class RowAxisParityTest(unittest.TestCase):
 maxDiff=None

 @classmethod
 def setUpClass(cls):
  cls.app=cls.ns=None   # 段 9c: Python の答えは写し取った固定の値（tests/parity/expected）で比べる。生の Python は、写しが使えないとき（Windows・取り直し）だけ読む

 def py(self,fn,c):
  if self.app is None:
   import app
   import navi_split
   type(self).app=app;type(self).ns=navi_split
  a=self.app;n=self.ns
  try:
   ax=c.get('axes');parts=c.get('parts')
   if fn=='usable':return list(a.axis_usable(ax[0],parts))
   if fn=='cost':return list(a.row_filter_cost(ax[0],parts))
   if fn=='toolong':return a.axis_filter_too_long(ax[0],parts)
   if fn=='pick':
    b,r=a.pick_row_axis(ax,parts,c['prefer'],c['blocked']);return [b,r]
   if fn=='pick_mode':
    b,r,w=a.pick_row_axis_by_mode(ax,parts,c['mode'],c['index'],c['name'],c['scores'],c['blocked']);return [b,r,w]
   if fn=='choice':
    ch=n.row_axis_choice(c['data'],c['job']);return {'mode':ch['mode'],'index':ch['index'],'name':ch['name']}
  except (ValueError,TypeError,AttributeError):return {'pass':True}
  raise KeyError(fn)

 def check(self,fn,cases):
  for c in cases:c['fn']=fn
  rs=run_rust([dict(c) for c in cases]);bad=[];passes=0
  skip=lambda c:fn in ('usable','cost','toolong') and not c['axes']
  # 段 9c: Python の答えは、写し取った答えで比べる（Linux だけ。理由は tests/golden.py）
  pys=golden.answer(__name__,'row_axis:'+fn,cases,None,lambda:[None if skip(c) else json.loads(json.dumps(self.py(fn,dict(c)),ensure_ascii=False)) for c in cases])
  for c,r,p in zip(cases,rs,pys):
   if skip(c):continue
   if r=={'pass':True}:
    passes+=1
    if p!={'pass':True}:bad.append((c,'Rust が回したが Python は答えた',p))
    continue
   if r!=p:bad.append((c,p,r))
  self.assertEqual(bad[:2],[],f'{fn}: {len(bad)}/{len(cases)} 件が食い違う')
  return rs,passes

 def cases(self,n,seed):
  rnd=random.Random(seed);return [fake_case(rnd) for _ in range(n)]

 def test_usable_cost_and_toolong(self):
  for fn in ('usable','cost','toolong'):
   cs=self.cases(3000,1)
   rs,passes=self.check(fn,cs)
   self.assertLess(passes,len(cs)//4,'Rust が回すのは、読めない数などだけ')
  rs,_=self.check('usable',self.cases(3000,1))
  whys={x[1] for x in rs if isinstance(x,list)}
  for want in ('期間で区切る','期間が設定されていません','値が8000件を超えるため一覧にできません'):self.assertIn(want,whys)
  self.assertTrue(any('条件式へ並べます' in w for w in whys) and any('値が多すぎます' in w for w in whys) and any('種しかありません' in w for w in whys))

 def test_pick_and_pick_by_mode(self):
  cs=self.cases(4000,2)
  rs,passes=self.check('pick',cs)
  rs2,passes2=self.check('pick_mode',cs)
  self.assertLess(passes2,len(cs)//4)
  whys=[x[2] for x in rs2 if isinstance(x,list)]
  for want in ('名前で指定された','指定された表側#','表側のうち最も散らばっている','表側から順に見て','使える軸がありません','ほかの軸に切り替えます','使えないので、表側の1番目に戻します','飛ばしました'):
   self.assertTrue(any(want in w for w in whys),want)

 def test_row_axis_choice(self):
  rnd=random.Random(3);cs=[]
  for _ in range(1500):
   def d():
    x={}
    for k,vs in (('row_axis_mode',['first','name','index','balanced','BALANCED',None,'','x',3]),('row_axis_name',['得意先',None,'',' 支店 ',5]),
                 ('row_axis_index',[1,3,None,0,'4','x',500,-2,2.5,True,[1]]),('row_column',[None,'備考','',' ',7])):
     if rnd.random()<0.5:x[k]=rnd.choice(vs)
    return x
   cs.append({'data':d(),'job':d()})
  rs,passes=self.check('choice',cs)
  self.assertLess(passes,len(cs)//10)


if __name__=='__main__':
 unittest.main()
