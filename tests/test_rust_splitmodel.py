"""列分割の効き目を見積もる計算（desktop/core/src/splitmodel.rs・段 N3b-4）が、Python（app.py と lib/navi_split.py の同じ名前の関数）と同じ答えになるか。

どれも時計もファイルも触らない純粋な計算なので、乱数で作った入力（列・外せる列・データ量・実行の内訳・回線の空き・実測の試行・設定）を、同じ関数へ流して答えを比べる。
丸め（Python の round）と、float の `//`、`round()` の偶数丸めまで同じであること。読めない設定の値（Python では ValueError）は、Rust が Python へ回すこと。
実行: python -m unittest tests.test_rust_splitmodel -v
"""
import json,math,os,random,subprocess,sys,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path[:0]=[str(ROOT),str(ROOT/'lib'),str(ROOT/'tests')]
import golden  # noqa: E402
from test_rust_parity import core_exe  # noqa: E402


def run_rust(cases):
 lines=''.join(json.dumps({'fn':'split_model','args':c},ensure_ascii=False)+'\n' for c in cases)
 r=subprocess.run([str(core_exe()),'call'],input=lines,capture_output=True,text=True,encoding='utf-8',timeout=300)
 assert r.returncode==0,r.stderr[-1500:]
 out=[json.loads(x) for x in r.stdout.splitlines() if x.strip()]
 assert len(out)==len(cases)
 for o in out:assert o['ok'],o
 return [o['result'] for o in out]


def fake_weights(rnd,columns,with_masks):
 if rnd.random()<0.2:return None
 rows=rnd.choice([0,1,5,40,300])
 cols={};masks={};total=0
 names=[c for c in columns if rnd.random()<0.85]
 for c in names:
  fill=rnd.choice([0.0,0.2,0.5,0.9,1.0])
  m=[1 if rnd.random()<fill else 0 for _ in range(rows)]
  b=sum(m)*rnd.randint(1,30)
  cols[c]={'bytes':b,'share':0,'filled':sum(m),'fill_ratio':(sum(m)/rows if rows else 0)};masks[c]=m;total+=b
 w={'rows':rows,'total_bytes':rnd.choice([total or 1,total*50_000,0,10_000_000,3_000_000_000]) if rnd.random()<0.7 else total,'columns':cols}
 if with_masks:w['masks']=masks
 return w


def fake_case(rnd):
 pool=['受注日','品番','数量','得意先','A','B','C','D','E','F','G','H','I','J']
 columns=[rnd.choice(pool) for _ in range(rnd.randint(0,14))] if rnd.random()<0.3 else rnd.sample(pool,rnd.randint(0,len(pool)))
 removable=[c for c in columns if rnd.random()<0.6]+(['外の列'] if rnd.random()<0.2 else [])
 timing=None
 if rnd.random()<0.8:
  ex=rnd.choice([0,0.5,12.5,40,200]);sv=rnd.choice([0,0.0,1.2,3,9.5,60]);tot=rnd.choice([0,ex+sv,ex+sv+rnd.choice([0,2.5,10]),max(0,ex+sv-3)])
  timing={'execute':ex,'save':sv,'total':tot,'rows':10,'cols':3,'measured_at':'x'}
 link=rnd.choice([None,{},{'headroom':None},{'headroom':0},{'headroom':1.0},{'headroom':1.3},{'headroom':2.5},{'headroom':2.5000001},{'headroom':3.5},{'headroom':8.0},{'samples':0}])
 trials=[]
 for p in sorted(rnd.sample([1,2,3,4,5,6],rnd.randint(0,4))):trials.append({'parts':p,'observed_speedup':rnd.choice([0.6,0.99,1.0,1.05,1.3,2.25,None,0]),'samples':rnd.randint(1,4)})
 trials=[t for t in trials]
 settings={}
 for k in ('split_min_part_mb','split_min_gain_seconds'):
  if rnd.random()<0.4:settings[k]=rnd.choice([0,1,2,2.5,0.05,10,'3','4.5',' 6 ',None,'',False,True,0.0,'abc',[1],[],{'a':1}])
 return {'columns':columns,'removable':removable,'weights':fake_weights(rnd,columns,True),'timing':timing,'link':link,'trials':trials,'settings':settings,
         'parts':rnd.randint(1,8),'max_parts':rnd.randint(1,8),'slope':rnd.choice([None,0,-1,0.3,0.5,1,1.7,0.1234567])}


class SplitModelParityTest(unittest.TestCase):
 maxDiff=None

 @classmethod
 def setUpClass(cls):
  cls.app=cls.ns=None   # 段 9c: Python の答えは写し取った固定の値（tests/parity/expected）で比べる。生の Python は、写しが使えないとき（Windows・取り直し）だけ読む

 def py(self,fn,c):
  if self.app is None:
   import app  # noqa: F401  navi_split は本体から名前を借りる
   import navi_split
   type(self).app=app;type(self).ns=navi_split
  a=self.app;n=self.ns
  try:
   if fn=='payload':return a.split_payload_profile(c['columns'],c['removable'],c['weights'])
   if fn=='ratio':return a.split_transfer_ratio(c['columns'],c['removable'],c['parts'],c['weights'])
   if fn=='gain':return n.predict_split_gain(c['columns'],c['removable'],c['parts'],c['trials'],c['timing'],c['weights'],c['link'])
   if fn=='cap':return list(n.split_volume_cap(c['weights'],c['timing'],c['min_part_mb'],c['min_gain_seconds']))
   if fn=='recommend':
    b,g,d=n.recommend_split_parts(c['columns'],c['removable'],c['max_parts'],c['trials'],c['timing'],c['weights'],c['settings'],c['link']);return [b,g,d]
   if fn=='reason':return a.split_gain_reason(c['columns'],c['removable'],c['parts'],c['timing'],c['weights'])
   if fn=='anchors':
    x,y=n.pick_anchor_columns(c['removable'],c['weights'],c.get('limit',3));return [x,y]
   if fn=='useful':return n.split_useful_parts(c['link'])
   if fn=='breakeven':return a.split_breakeven_share(c['slope'])
  except (ValueError,TypeError):return {'pass':True}
  raise KeyError(fn)

 def check(self,fn,cases,key=None):
  for c in cases:c['fn']=fn
  rs=run_rust(cases);bad=[]
  # 段 9c: Python の答えは、写し取った答えで比べる（Linux だけ。理由は tests/golden.py）。空の割り当て・None は JSON へ寄せてから比べる
  pys=golden.answer(__name__,'split_model:'+fn,cases,None,lambda:[json.loads(json.dumps(self.py(fn,c),ensure_ascii=False)) for c in cases])
  for c,r,p in zip(cases,rs,pys):
   if r!=p:bad.append((c,p,r))
  self.assertEqual(bad[:2],[],f'{fn}: {len(bad)}/{len(cases)} 件が食い違う')
  return rs

 def cases(self,n,seed):
  rnd=random.Random(seed);return [fake_case(rnd) for _ in range(n)]

 def test_payload_and_ratio(self):
  cs=self.cases(1500,1)
  self.check('payload',[dict(c) for c in cs]);self.check('ratio',[dict(c) for c in cs])

 def test_gain_and_reason(self):
  cs=self.cases(2500,2)
  r=self.check('gain',[dict(c) for c in cs]);self.check('reason',[dict(c) for c in cs])
  self.assertTrue(any(x not in (1.0,) for x in r),'1.0 以外の見込みも出る')

 def test_volume_cap(self):
  cs=self.cases(2500,3)
  for c in cs:
   c['min_part_mb']=float(c['settings'].get('split_min_part_mb') or 2.0) if isinstance(c['settings'].get('split_min_part_mb'),(int,float)) else 2.0
   c['min_gain_seconds']=float(c['settings'].get('split_min_gain_seconds') or 5.0) if isinstance(c['settings'].get('split_min_gain_seconds'),(int,float)) else 5.0
  r=self.check('cap',cs)
  self.assertTrue(any(x[0]==1 for x in r) and any((x[0] or 0)>1 for x in r) and any(x[0] is None for x in r))

 def test_recommend(self):
  cs=self.cases(4000,4)
  r=self.check('recommend',cs)
  best={x[0] for x in r if isinstance(x,list)}
  self.assertTrue(len(best)>=3,f'いろいろな分割数が選ばれる: {best}')
  self.assertTrue(any(isinstance(x,dict) for x in r),'読めない設定の値は Python へ回る')

 def test_anchors_useful_and_breakeven(self):
  cs=self.cases(3000,5)
  for c in cs:c['limit']=random.Random(len(c['columns'])).choice([0,1,2,3,5])
  r=self.check('anchors',[dict(c) for c in cs])
  self.assertTrue(any(x[0] for x in r) and any(not x[0] for x in r))
  self.check('useful',[dict(c) for c in cs]);self.check('breakeven',[dict(c) for c in cs])

 def test_python_rounding_edges(self):
  # round_ties_even と float の // の境目（2.5 は 2、3.5 は 4。ちょうどの倍数・ほぼ倍数）
  cs=[]
  for h in (0.5,1.5,2.5,3.5,4.5,1.4999999,2.5000001,0.49,0.51,100.5):cs.append({'link':{'headroom':h}})
  self.check('useful',cs)
  base={'columns':['a','b','c','d'],'removable':['a','b','c','d'],'timing':None,'link':None,'trials':[],'settings':{},'parts':2,'max_parts':4}
  for total,mb in ((2*1024*1024,2.0),(6*1024*1024,2.0),(6*1024*1024-1,2.0),(3*1024*1024,1.0),(10**9,0.1),(10**9,0.3),(7,2.0),(1,0.05)):
   c=dict(base,weights={'rows':1,'total_bytes':total,'columns':{'a':{'bytes':total,'fill_ratio':1.0}}},min_part_mb=mb,min_gain_seconds=5.0)
   self.check('cap',[c])


if __name__=='__main__':
 unittest.main()
