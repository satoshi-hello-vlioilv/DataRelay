"""行を分ける軸の割り当て（desktop/core/src/axisplan.rs・段 N4-9）が、Python（app.py の balance_values・split_period_range・
axis_usable_parts・plan_axis_split）と同じ結果になるか。

値の配り方（重みなし・重みあり・重みの無い値は中央値・同じ重み・値が組より少ない）、期間の等分（月度・日付・割れない・不正な日付・全角の数字は Python へ回す）、
実際に割れる数、軸の割り当て（時間型・値の型）を、乱数で作った入力でも丸ごと比べる。
実行: python -m unittest tests.test_rust_axisplan -v
"""
import json,random,subprocess,sys,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path[:0]=[str(ROOT),str(ROOT/'lib'),str(ROOT/'tests')]
from test_rust_parity import core_exe  # noqa: E402
import golden  # noqa: E402


def rust(cases):
 lines=''.join(json.dumps({'fn':'axis_plan','args':c},ensure_ascii=False)+'\n' for c in cases)
 r=subprocess.run([str(core_exe()),'call'],input=lines,capture_output=True,text=True,encoding='utf-8',timeout=300)
 assert r.returncode==0,r.stderr[-1500:]
 out=[json.loads(x) for x in r.stdout.splitlines() if x.strip()]
 assert len(out)==len(cases)
 for o in out:assert o['ok'],o
 return [o['result'] for o in out]


class AxisPlanParityTest(unittest.TestCase):
 maxDiff=None

 @classmethod
 def setUpClass(cls):
  cls.app=None   # 段 9b: Python の答えは写し取った固定の値（tests/parity/expected）で比べる。生の Python（app）は、写しが使えないとき（Windows・取り直し）だけ読む

 def py(self):
  if self.app is None:
   import app
   type(self).app=app
  return self.app

 def check(self,cases,py_fn,why=''):
  rs=rust(cases);bad=[];unsure=0
  def live():
   out=[]
   for c in cases:
    try:out.append({'v':json.loads(json.dumps(py_fn(c),ensure_ascii=False))})
    except Exception as e:out.append({'err':repr(e)})
   return out
  pys=golden.answer(__name__,'axis_plan',cases,None,live)   # 段 9b: 写し取った答えで比べる（Linux だけ。理由は tests/golden.py）
  for c,r,p in zip(cases,rs,pys):
   if r.get('unsure'):unsure+=1;continue
   if p!=r:bad.append((c,p,r))
  self.assertFalse(bad,bad[:3])
  return unsure

 def test_balance(self):
  rnd=random.Random(7)
  cases=[]
  for _ in range(300):
   n=rnd.randint(0,12);vals=[rnd.choice(['A','B','東京','大阪','x1','x10','x2','é','z'])+str(rnd.randint(0,30)) for _ in range(n)]
   if rnd.random()<0.3 and vals:vals+=vals[:2]            # 同じ値の重なり
   w=None
   if rnd.random()<0.7 and vals:w={v:rnd.choice([1,2,3,10,100,1000,2.5,0]) for v in rnd.sample(vals,rnd.randint(0,len(vals)))}
   cases.append({'op':'balance','values':vals,'parts':rnd.randint(1,5),'weights':w})
  cases+=[{'op':'balance','values':['a','b','c'],'parts':4,'weights':None},{'op':'balance','values':['a','b'],'parts':2,'weights':{'a':5,'b':5}},
          {'op':'balance','values':['a','b','c','d'],'parts':2,'weights':{'a':9,'c':1}}]
  def f(c):
   g=self.py().balance_values(c['values'],c['parts'],c['weights'])
   return g
  self.assertEqual(self.check(cases,f),0)

 def test_period(self):
  rnd=random.Random(3);cases=[]
  def ymd():return f'{rnd.randint(2020,2027)}{rnd.randint(1,12):02d}{rnd.randint(1,31):02d}'
  for _ in range(300):
   if rnd.random()<0.4:s=f'{rnd.randint(2020,2026)}{rnd.randint(1,12):02d}00';e=f'{rnd.randint(2020,2027)}{rnd.randint(1,12):02d}00'
   else:s=ymd();e=ymd()
   cases.append({'op':'period','from':s,'to':e,'parts':rnd.randint(2,6)})
  cases+=[{'op':'period','from':'20260101','to':'20261231','parts':3},{'op':'period','from':'20260101','to':'20260102','parts':3},
          {'op':'period','from':'20260230','to':'20260301','parts':2},{'op':'period','from':'202601','to':'20260301','parts':2},
          {'op':'period','from':None,'to':'','parts':2},{'op':'period','from':20260101,'to':20260301,'parts':2},
          {'op':'period','from':'20260100','to':'20261200','parts':5},{'op':'period','from':'20261200','to':'20260100','parts':2},
          {'op':'period','from':'20260100','to':'20260100','parts':2},{'op':'period','from':'20260101','to':'20260103','parts':2},
          {'op':'period','from':'20260101','to':'20260104','parts':3},{'op':'period','from':'00000101','to':'00000301','parts':2}]
  self.assertEqual(self.check(cases,lambda c:self.py().split_period_range(c['from'],c['to'],c['parts'])),0)
  fw=[{'op':'period','from':'２０２６０１０１','to':'２０２６１２３１','parts':2}]
  self.assertEqual(self.check(fw,lambda c:self.py().split_period_range(c['from'],c['to'],c['parts'])),1)   # 全角の数字は Python へ

 def test_usable_and_plan(self):
  rnd=random.Random(11);cases=[];plans=[]
  for _ in range(150):
   if rnd.random()<0.4:
    s=f'{rnd.randint(2024,2026)}{rnd.randint(1,12):02d}{rnd.randint(1,28):02d}';e=f'{rnd.randint(2026,2027)}{rnd.randint(1,12):02d}{rnd.randint(1,28):02d}'
    ax={'name':'日付','locate':'表側','location':'表側','index':1,'is_time':True,'period':{'from':s,'to':e}}
   else:
    cats=[str(rnd.choice(['東京','大阪','名古屋','福岡','札幌',3,4,'神戸']))+str(i) if rnd.random()<0.8 else i for i in range(rnd.randint(0,9))]
    ax={'name':'店','locate':'表側','location':'表側','index':0,'is_time':False,'categories':cats}
   parts=rnd.randint(1,5)
   cases.append({'op':'usable','axis':ax,'parts':parts})
   w=None
   if not ax['is_time'] and cats and rnd.random()<0.7:w={str(c):rnd.choice([1,5,20,100]) for c in rnd.sample(cats,rnd.randint(0,len(cats)))}
   plans.append({'op':'plan','axis':ax,'parts':parts,'weights':w,'total_rows':rnd.choice([0,0,100,1234,99999])})
  self.assertEqual(self.check(cases,lambda c:self.py().axis_usable_parts(c['axis'],c['parts'])),0)
  def pf(c):return self.py().plan_axis_split(c['axis'],c['parts'],c['weights'],c['total_rows'])
  self.assertEqual(self.check(plans,pf),0)


if __name__=='__main__':
 unittest.main()
