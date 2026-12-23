"""後処理の言葉の表（GET /api/post/meta）と、繰り返し列の展開（POST /api/m-query/repeat）が、Python（navi_post・navi_web）と
Rust（desktop/core の post.rs）で同じ結果になるか（2.77.0）。

同じ問い合わせを Python（Flask の試験用の窓口）と Rust の答え口へ送り、答えの JSON を比べる（どちらも書き込みは無い）。
列名は、手で書いた場合（括弧・単位・全角の数字・番号の欠け・共通の列・列名の重なり）と、乱数で作った 400 通りで比べる。
Python でしか同じに決められない場合（`int()` が読めない指定・列名に NUL・位置が重なる型〈Python は set の順が実行ごとに変わる〉）は、
Rust が答えずに Python へ回すことも確かめる。
実行: python -m unittest tests.test_rust_post -v
"""
import json,os,random,sys,unittest

sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import test_rust_save,test_rust_writes  # noqa: E402
from test_rust_writes import ASK,NOW,post  # noqa: E402

REPEAT='/api/m-query/repeat'
STEMS=[['品名','数量'],['品名','数量','単価'],['明細'],['型番','備考'],['amount','qty','note']]
COMMON=['伝票番号','日付','得意先','備考','合計']
FORMS=[lambda p,i:f'{p}{i}',lambda p,i:f'{p}_{i}',lambda p,i:f'{p}({i})',lambda p,i:f'{p}（{i}）',lambda p,i:f'{p}-{i}',
       lambda p,i:f'{p}【{i}】',lambda p,i:f'明細{i}_{p}',lambda p,i:f'第{i}回{p}',lambda p,i:f'{p}{i}回',lambda p,i:f'{p} {i}',
       lambda p,i:f'{p}{str(i).translate(str.maketrans("0123456789","０１２３４５６７８９"))}',lambda p,i:f'{p}{i:02d}']


def make_columns(rng):
 cols=[];blocks=rng.randint(1,2)
 for _ in range(blocks):
  stems=rng.choice(STEMS);form=rng.choice(FORMS);n=rng.randint(2,6)
  nums=sorted(rng.sample(range(1,12),n)) if rng.random()<0.3 else list(range(1,n+1))
  if rng.random()<0.2:nums=[x+2020 for x in nums]
  pairs=[(p,i) for i in nums for p in stems] if rng.random()<0.6 else [(p,i) for p in stems for i in nums]
  if rng.random()<0.25 and len(pairs)>3:pairs.pop(rng.randrange(len(pairs)))      # 番号の欠けた型
  cols+=[form(p,i) for p,i in pairs]
 if rng.random()<0.6:cols=rng.sample(COMMON,rng.randint(1,3))+cols+rng.sample(COMMON,rng.randint(0,2))
 if rng.random()<0.15:cols.append(rng.choice(cols))                                # 列名の重なり
 if rng.random()<0.2:cols.append(f'{rng.randint(2020,2026)}年{rng.randint(1,12)}月売上')
 if rng.random()<0.15:rng.shuffle(cols)
 return [c for i,c in enumerate(cols) if c not in cols[:i]] if rng.random()<0.9 else cols


def step_of(rng,cols):
 """列から組を作って、わざと崩した手順（無い列・重なり・空の名前・__）を混ぜる。"""
 w=rng.randint(1,3);n=rng.randint(1,4);pool=list(cols) or ['x']
 groups=[[rng.choice(pool) if rng.random()>0.1 else None for _ in range(w)] for _ in range(n)]
 s={'op':'x','groups':groups,'numbers':list(range(1,n+1)),'names':[rng.choice(['品名','数量','__x','','番号',*COMMON]) for _ in range(w)],
    'index':rng.choice(['番号','','__i','品名','伝票番号'])}
 if rng.random()<0.1:s['names']=[]
 if rng.random()<0.1:s['groups']=s['groups'][:1]
 if rng.random()<0.1:s['numbers']=[3,1,2][:n]
 return s


class PostParityTest(unittest.TestCase):
 gold_py=True   # 段 9f: 材料の設定の写し・Python の答え・Python が動いたあとの写しを、写し取った物から置く（tests/materials.py）
 setUpClass=classmethod(test_rust_save.SaveParityTest.setUpClass.__func__)
 tearDownClass=classmethod(test_rust_save.SaveParityTest.tearDownClass.__func__)
 env,paths,py,rust,twin=(getattr(test_rust_save.SaveParityTest,k) for k in ('env','paths','py','rust','twin'))
 exe=property(lambda self:test_rust_save.SaveParityTest.exe)
 make=test_rust_writes.WritesParityTest.make
 rust_q=test_rust_writes.WritesParityTest.rust_q

 def both(self,tag,reqs):
  self.make(tag);self.twin(tag,tag+'py',tag+'rs')
  py=self.py(ASK,tag+'py',json.dumps(reqs,ensure_ascii=False),NOW)
  rs=self.rust_q(tag+'rs',reqs)
  return py,rs

 def check(self,reqs,py,rs,allow_python=0):
  gone=[]
  for r,p,x in zip(reqs,py,rs):
   what=f'{r["method"]} {r["path"]} {r.get("body","")[:200]}'
   if x['status']==0:
    gone.append(what);continue
   self.assertEqual((x['status'],json.loads(x['body'])),(p['status'],json.loads(p['body'])),what)
  self.assertLessEqual(len(gone),allow_python,f'Python へ回した数が多い: {gone[:3]}')
  return gone

 def test_meta(self):
  reqs=[{'method':'GET','path':'/api/post/meta'}]
  py,rs=self.both('pm',reqs);self.check(reqs,py,rs)
  b=json.loads(py[0]['body'])
  self.assertEqual([o['op'] for o in b['ops']][:3],['unpivot','repeat','pivot']);self.assertEqual(len(b['aggs']),7);self.assertEqual(b['input_name'],'取り出した表')

 def test_repeat_handwritten(self):
  cols=lambda c,**k:post(REPEAT,dict({'columns':c},**k))
  L=lambda s,w,c:{'start':s,'width':w,'count':c}
  base=['伝票番号','品名1','数量1','品名2','数量2','品名3','数量3','備考']
  reqs=[cols(base),cols([]),cols(['a','b']),cols(['a1','b1']),cols(['x1','x2']),
        cols(['品名1','品名2','品名3','数量1','数量2','数量3']),                                   # 列ごとの並び
        cols(['明細1_品番','明細1_数量','明細2_品番','明細2_数量']),                               # 前置きを除く
        cols(['品名(1)','数量(1)','品名(2)','数量(2)']),cols(['品名（1）','品名（2）','品名（3）']),
        cols(['2024年1月売上','2024年2月売上','2024年3月売上']),cols(['第1回','第2回','第3回']),
        cols(['１月','２月','３月']),cols(['品名01','品名02','品名03']),cols(['品名1','品名01','品名2']),
        cols(['数量1','数量2','数量4','品名1','品名2','品名3','品名4']),                               # 番号の欠けた型
        cols(['a1','a2','a3','a1','a2','a3']),cols(['月1','月2','月3','月1']),
        cols(base,layout=L(2,2,3)),cols(base,layout=L(2,2,4)),cols(base,layout=L(0,2,2)),cols(base,layout=L(2,0,2)),cols(base,layout=L(2,2,0)),
        cols(base,layout=L('2','2','3')),cols(base,layout=L(2.0,2,3)),cols(base,layout=L(True,2,3)),cols(base,layout=L(2,2,3.9)),
        cols(['a','b','c','d'],layout=L(1,2,2)),cols(['x1','x3','x2','x4'],layout=L(1,2,2)),cols(['a1','a2','b1','b2'],layout=L(1,2,2)),
        cols(['品名1','数量1','品名1','数量1'],layout=L(1,2,2)),cols(['','',''],layout=L(1,1,3)),cols(['a１','a２','a３'],layout=L(1,1,3)),
        cols(base,layout=None),cols(base,layout=[1]),
        cols(base,step={'groups':[['品名1','数量1'],['品名2','数量2']],'names':['品名','数量']}),
        cols(base,step={'groups':[['品名1','数量1'],['品名1','数量2']],'names':['品名','数量']}),
        cols(base,step={'groups':[['品名1'],['無い列']],'names':['品名','品名']}),
        cols(base,step={'groups':[['品名1'],[None]],'names':['品名'],'index':'備考'}),
        cols(base,step={'groups':[['品名1'],['品名2']],'names':['__x'],'index':'__i'}),
        cols(base,step={'groups':[['品名1']],'names':[]}),cols(base,step={'groups':[],'names':['a','']}),cols(base,step={}),
        cols(base,step={'op':'sort','groups':[['品名1'],['品名2']],'names':['品名'],'numbers':[2,1],'index':'  '}),
        cols(base,layout=L(2,2,3),step={'groups':[['品名1'],['品名2']],'names':['品名']}),
        cols(base+['無い']*3,step={'groups':[[f'q{i}'] for i in range(8)],'names':['n']}),             # 表に無い列が 5 を超える
        cols(['品名＃1','品名＃2','品名＃3']),cols(['売上1件','売上2件','売上3件']),                         # 区切りの ＃・単位の 件
        cols([f'{s}{i}' for k,s in enumerate('abcdefg') for i in range(1,k+3)]),                  # 番号の組が違うまとまり 7 つ → 候補は 5 つまで
        cols(base,step={'groups':[['品名1','数量1','品名2','数量2','備考','伝票番号'],['品名1','数量1','品名2','数量2','備考','伝票番号']],
                        'names':['a','b','c','d','e','f']}),                                      # 同じ列が 5 を超える
        cols(base,step={'groups':[['無い1','無い2','無い3','無い4','無い5'],['品名1','品名2','数量1','数量2','備考']],'names':['a','b','c','d','e']}),   # 表に無い列がちょうど 5
        cols(base,step={'groups':[['品名1'],['品名2']],'names':['_x'],'index':'_i'}),                 # _ 始まりは使える
        post(REPEAT,{'columns':'abc'}),post(REPEAT,{'columns':{'a1':1,'a2':2}}),post(REPEAT,{'columns':[1,2.5,None,True,['x1']]}),
        post(REPEAT,{'columns':base,'step':'x'}),post(REPEAT,{'columns':base},type='text/plain'),post(REPEAT,'null'),post(REPEAT,'{}'),
        cols(['a%d'%i for i in range(1,5001)]),cols(['a%d'%i for i in range(1,6001)])]
  py,rs=self.both('pr',reqs);self.check(reqs,py,rs)
  b=json.loads(py[0]['body'])
  self.assertEqual((len(b['candidates']),b['candidates'][0]['count'],b['candidates'][0]['width']),(1,3,2))
  self.assertEqual(json.loads(py[17]['body'])['layout']['how'],'layout')

 def test_repeat_random(self):
  rng=random.Random(20261205);reqs=[]
  for i in range(400):
   cols=make_columns(rng);d={'columns':cols}
   if rng.random()<0.5 and len(cols)>=2:
    w=rng.randint(1,3);c=rng.randint(1,4);d['layout']={'start':rng.randint(0,len(cols)),'width':w,'count':c}
   if rng.random()<0.5:d['step']=step_of(rng,cols)
   reqs.append(post(REPEAT,d))
  py,rs=self.both('pz',reqs);gone=self.check(reqs,py,rs,allow_python=20)
  kinds={json.loads(p['body'])['candidates'][0]['layout'] for p in py if json.loads(p['body'])['candidates']}
  self.assertEqual(kinds,{'block','mixed'},'見本が両方の並びを含んでいること')
  self.assertGreater(sum(1 for p in py if json.loads(p['body'])['candidates']),150,'見つかる場合が十分あること')
  self.assertGreater(sum(1 for p in py if 'layout_error' in json.loads(p['body'])),10)
  self.assertGreater(sum(1 for p in py if json.loads(p['body']).get('problems')),50)

 def test_python_only_cases(self):
  """読めない指定は、理由を返す（旧 Python は int() の英語の文）。"""
  base=['品名1','数量1','品名2','数量2']
  reqs=[post(REPEAT,{'columns':base,'layout':{'start':'x','width':2,'count':2}}),post(REPEAT,{'columns':base,'layout':{}}),post(REPEAT,{'columns':base,'layout':{'start':1,'width':2}}),
        post(REPEAT,{'columns':base,'layout':{'start':None,'width':2,'count':2}}),post(REPEAT,{'columns':base,'layout':{'start':1.5e30,'width':2,'count':2}}),
        post(REPEAT,{'columns':['a\0','a1','a2']}),post(REPEAT,{'columns':['a%s'%('9'*30),'a%s'%('8'*30)]}),post(REPEAT,{'columns':5}),
        post(REPEAT,'{bad'),post(REPEAT,{'columns':['a1','a2'],'step':{'numbers':[5e30]}})]
  py,rs=self.both('po',reqs)
  self.assertEqual([x['status'] for x in rs],[200]*5+[0,200,500,0,200],'columns が数のとき（8 番目）は決めた失敗の答え（tests/test_rust_fieldshape.py）。型の印を含む列名と、壊れた本文だけ回す')
  self.assertEqual([p['status'] for p in py][:5],[200]*5,'Python も layout_error の文にして答える（文は int() の英語）')
  for x in rs[:5]:self.assertIn('数字で入れてください',json.loads(x['body'])['layout_error'])
  self.assertEqual(json.loads(rs[6]['body'])['candidates'],[],'20 桁を超える番号は、繰り返しの番号とみなさない')
  self.assertIn('layout_error',json.loads(py[0]['body']))


if __name__=='__main__':
 unittest.main()
