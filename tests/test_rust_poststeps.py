"""後処理の手順を M の式に直して足す部分（POST /api/m-query/add-step・POST /api/post/to-query）が、Python（navi_post・navi_mrun・navi_web）と
Rust（desktop/core の poststeps.rs）で同じ結果になるか（2.78.0）。

同じ問い合わせを Python（Flask の試験用の窓口）と Rust の答え口へ送り、答えの JSON を比べる。足した式は文字列として一字ずつ同じでなければならない
（Excel の詳細エディターに貼り戻す式なので）。to-query は写し（m_queries の表）の中身も比べる。
手順は、全部の種類を、書き方の違う式（let・1つの式だけ・複数のクエリ・section・壊れた式）に当てる。列名には引用符・空白・記号・先頭の数字も入れる。
実行: python -m unittest tests.test_rust_poststeps -v
"""
import json,os,random,sys,unittest

sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import test_rust_save,test_rust_writes  # noqa: E402
from test_rust_mqueries import MQueriesParityTest  # noqa: E402
from test_rust_writes import ASK,NOW,Masker,dump,post  # noqa: E402

ADD='/api/m-query/add-step'
TO='/api/post/to-query'
SRC='#table({"品名","数量","単価"}, {{"りんご", 3, 100}, {"みかん", 5, 80}})'
LET2='let\n    ソース = '+SRC+',\n    変更された型 = Table.TransformColumnTypes(ソース, {{"数量", Int64.Type}})\nin\n    変更された型'
CODES={'let2':LET2,'one':SRC,'let1':'let\n    ソース = '+SRC+'\nin\n    ソース','crlf':LET2.replace('\n','\r\n'),
       'trail':LET2+'\n\n// 末尾のコメント\n','inline':'let ソース = '+SRC+' in ソース','notlast':'let a = 1, b = 2 in a',
       'multi':'// 補助\nlet\n    a = '+SRC+'\nin\n    a\n\n// 本体\nlet\n    ソース = 補助,\n    b = Table.FirstN(ソース, 1)\nin\n    b',
       'section':'section Section1;\nshared A = '+SRC+';\nshared B = Table.FirstN(A, 1);','fn':'(x) => x + 1','num':'1 + 2',
       'quoted':'let\n    #"ソース 1" = '+SRC+',\n    #"if" = #"ソース 1"\nin\n    #"if"','comment':'let\n    ソース = '+SRC+' // 注\n    \nin\n    ソース // 終わり\n',
       'digit_last':'let\n    #"1段目" = '+SRC+'\nin\n    #"1段目"','multiline_one':'#table(\n    {"品名"},\n    {{"りんご"}, {"みかん"}}\n)',
       'kw_try':'let\n    #"try" = '+SRC+'\nin\n    #"try"','kw_type':'let\n    #"type" = '+SRC+'\nin\n    #"type"','kw_each':'let\n    #"each" = '+SRC+'\nin\n    #"each"',
       'comma_tail':'let a = 1, in a','bad':'let a = (1 in a','empty':'','spaces':'  \n ','intail':'let a = 1 in a in','inword':'let\n    ソース = 1\ninx\n    ソース'}
POOL=['品名','数量','単価','a"b','x y','1abc','商品-名','#hash','列_1','全角　空白',' 前後',' ','合計']
STEPS={
 'unpivot':{'op':'unpivot','columns':['品名']},'unpivot_sel':{'op':'unpivot','mode':'selected','columns':['数量','単価'],'attr':'項目','value':'数'},
 'repeat':{'op':'repeat','groups':[['品名','数量'],['x y','1abc']],'numbers':[1,2],'names':['品','数'],'index':'回'},
 'repeat_keep':{'op':'repeat','groups':[['品名',None],['数量','単価'],['a"b','x y']],'numbers':[2,5,9],'names':['p','q'],'index':'番号','drop_empty':False},
 'pivot':{'op':'pivot','column':'品名','value':'数量'},'pivot_count':{'op':'pivot','column':'品名','value':'数量','agg':'count'},
 'pivot_none':{'op':'pivot','column':'x y','value':'a"b','agg':'none'},'pivot_first':{'op':'pivot','column':'1abc','value':'単価','agg':'first'},
 'pivot_avg':{'op':'pivot','column':'品名','value':'数量','agg':'average'},
 'group':{'op':'group','keys':['品名'],'aggs':[{'func':'sum','column':'数量'},{'func':'count'},{'func':'count_distinct','column':'単価'}]},
 'group2':{'op':'group','keys':['品名','x y'],'aggs':[{'func':'average','column':'a"b','name':'平均'},{'func':'max','column':'1abc'},{'func':'min','column':'数量'}]},
 'select':{'op':'select','columns':['品名','数量']},'remove':{'op':'remove','columns':['単価','a"b']},
 'rename':{'op':'rename','pairs':[['品名','名前'],['数量','個数']]},'sort':{'op':'sort','keys':[['数量','desc'],['品名']]},
 'pivot_space':{'op':'pivot','column':' 前後','value':' ','agg':'max'},
 'group_space':{'op':'group','keys':[' 前後'],'aggs':[{'func':'sum','column':' '},{'func':'count_distinct','column':' 前後'}]},
 'm':{'op':'m','expr':'  Table.SelectRows(前, each [数量] > 0)\n'},'m_multi':{'op':'m','expr':'let x = 前 in\n x'},
}
BAD_STEPS=[{},None,[],{'op':'nothing'},{'op':'unpivot'},{'op':'unpivot','mode':'selected'},{'op':'pivot'},{'op':'pivot','column':'a'},
           {'op':'pivot','column':'a','value':'a'},{'op':'group'},{'op':'group','keys':['a'],'aggs':[{'func':'sum'}]},
           {'op':'group','keys':['a'],'aggs':[{'func':'count','name':'a'}]},
           {'op':'group','keys':['a','b'],'aggs':[{'func':'count','name':'a'},{'func':'sum','column':'x','name':'b'},{'func':'sum','column':'y','name':'b'}]},{'op':'select'},{'op':'remove'},{'op':'rename'},{'op':'rename','pairs':[['a']]},
           {'op':'sort'},{'op':'m'},{'op':'m','expr':'  '},{'op':'repeat'},{'op':'repeat','groups':[['a']],'names':['x']},
           {'op':'repeat','groups':[['a'],['a']],'names':['x']},{'op':'repeat','groups':[['a'],[None]],'names':['__x']},
           {'op':'repeat','groups':[['a'],['b']],'names':['']}]


def step_of(rng):
 op=rng.choice(['unpivot','pivot','group','select','remove','rename','sort','m','repeat'])
 col=lambda:rng.choice(POOL)
 if op=='unpivot':return {'op':op,'mode':rng.choice(['selected','other','x']),'columns':rng.sample(POOL,rng.randint(0,3)),'attr':rng.choice(['','属性','a"b']),'value':rng.choice(['','値'])}
 if op=='pivot':return {'op':op,'column':col(),'value':col(),'agg':rng.choice(['sum','count','average','min','max','first','none','bad'])}
 if op=='group':return {'op':op,'keys':rng.sample(POOL,rng.randint(0,2)),'aggs':[{'func':rng.choice(['count','sum','average','min','max','count_distinct','x']),'column':rng.choice(POOL+['']),'name':rng.choice(['','集計','a"b'])} for _ in range(rng.randint(0,3))]}
 if op in ('select','remove'):return {'op':op,'columns':rng.sample(POOL,rng.randint(0,4))}
 if op=='rename':return {'op':op,'pairs':[[col(),col()] for _ in range(rng.randint(0,3))]}
 if op=='sort':return {'op':op,'keys':[[col(),rng.choice(['asc','desc',None])] for _ in range(rng.randint(0,3))]}
 if op=='m':return {'op':op,'expr':rng.choice(['','Table.FirstN(前, 1)',' \n 前 \n','let x = 前 in x'])}
 w=rng.randint(1,3);n=rng.randint(1,3)
 return {'op':op,'groups':[[rng.choice(POOL+[None]) for _ in range(w)] for _ in range(n)],'numbers':sorted(rng.sample(range(1,9),n)),
         'names':[rng.choice(['品','数','','__a','x y']) for _ in range(w)],'index':rng.choice(['','番号','回']),'drop_empty':rng.choice([True,False])}


class PostStepsParityTest(unittest.TestCase):
 gold_py=True   # 段 9f: 材料の設定の写し・Python の答え・Python が動いたあとの写しを、写し取った物から置く（tests/materials.py）
 setUpClass=classmethod(test_rust_save.SaveParityTest.setUpClass.__func__)
 tearDownClass=classmethod(test_rust_save.SaveParityTest.tearDownClass.__func__)
 env,paths,py,rust,twin=(getattr(test_rust_save.SaveParityTest,k) for k in ('env','paths','py','rust','twin'))
 exe=property(lambda self:test_rust_save.SaveParityTest.exe)
 make=test_rust_writes.WritesParityTest.make
 rust_q=test_rust_writes.WritesParityTest.rust_q
 seeded=MQueriesParityTest.seeded
 compare=MQueriesParityTest.compare

 def add(self,code,step,**k):
  return post(ADD,dict({'code':code,'step':step},**k))

 def run_add(self,tag,reqs,allow_python=0):
  self.make(tag);self.twin(tag,tag+'py',tag+'rs')
  py=self.py(ASK,tag+'py',json.dumps(reqs,ensure_ascii=False),NOW)
  rs=self.rust_q(tag+'rs',reqs);gone=[]
  for r,p,x in zip(reqs,py,rs):
   what=f'{r["path"]} {r.get("body","")[:300]}'
   if x['status']==0:gone.append(what);continue
   self.assertEqual((x['status'],json.loads(x['body'])),(p['status'],json.loads(p['body'])),what)
  self.assertLessEqual(len(gone),allow_python,f'Python へ回した数が多い: {gone[:3]}')
  return py

 def test_add_step_matrix(self):
  """全部の手順 × 書き方の違う式。"""
  reqs=[self.add(c,s) for c in CODES.values() for s in STEPS.values()]
  py=self.run_add('am',reqs)
  ok=[p for p in py if p['status']==200]
  self.assertGreater(len(ok),150,'足せた場合が十分あること')
  codes={k:i for i,k in enumerate(CODES)}
  first=json.loads(py[codes['let2']*len(STEPS)]['body'])
  self.assertTrue(first['ok']);self.assertEqual(first['step'],first['added'][-1])
  self.assertIn('Table.UnpivotOtherColumns',first['code'])

 def test_add_step_bad(self):
  reqs=[self.add(LET2,s) for s in BAD_STEPS]
  reqs+=[self.add(c,STEPS['select']) for c in ('bad','empty','spaces','intail','inword')]
  reqs+=[self.add(CODES['multi'],STEPS['select'],query=q) for q in ('補助','本体','無い','',None,5,['本体'])]
  reqs+=[post(ADD,{'step':STEPS['select']}),post(ADD,{}),post(ADD,'null'),post(ADD,'{}'),post(ADD,{'code':LET2,'step':STEPS['m']},type='text/plain'),
         post(ADD,{'code':LET2,'step':STEPS['select'],'name':'名前'}),post(ADD,{'code':LET2,'step':STEPS['select'],'name':''}),
         post(ADD,{'code':5,'step':STEPS['select']}),post(ADD,{'code':LET2,'step':STEPS['select'],'name':5})]
  py=self.run_add('ab',reqs)
  self.assertEqual({p['status'] for p in py},{200,400})
  self.assertEqual(json.loads(py[0]['body'])['error'],'手順が分かりません')

 def test_add_step_random(self):
  rng=random.Random(20261206);codes=list(CODES.values())
  reqs=[self.add(rng.choice(codes),step_of(rng)) for _ in range(300)]
  py=self.run_add('ar',reqs,allow_python=0)
  self.assertGreater(sum(1 for p in py if p['status']==200),100);self.assertGreater(sum(1 for p in py if p['status']==400),50)

 def test_chained(self):
  """足した式にまた足す（足したステップ名が重なれば「 1」「 2」を付ける）。"""
  code=LET2;reqs=[];self.make('ac');self.twin('ac','acpy','acrs')
  # 1回目の答えの式を、Python で作ってから次に使う（両方に同じ入力を送るため）
  for st in ('select','select','remove','rename','sort'):
   r=self.py(ASK,'acpy',json.dumps([self.add(code,STEPS[st])],ensure_ascii=False),NOW)[0]
   code=json.loads(r['body'])['code'];reqs.append(self.add(code,STEPS['m']))
  py=self.run_add('ad',reqs)
  self.assertTrue(all(p['status']==200 for p in py))

 def test_to_query(self):
  self.seeded('tbase');self.twin('tbase','tpy','trs')
  sel=STEPS['select'];steps=[STEPS['unpivot'],STEPS['pivot'],STEPS['group'],sel]
  reqs=[post(TO,{'name':'後処理'}),post(TO,{'name':'後処理','job_name':'受注の取り込み','post':{'steps':steps}}),   # 重なれば「後処理 (2)」
        post(TO,{'job_name':'x'*100,'steps':[sel]}),post(TO,{'name':' 空白 ','post':{'steps':[sel,{'op':'bogus'},STEPS['m']]}}),
        post(TO,{'post':{'steps':[{'op':'unpivot'}]}}),post(TO,{'steps':[{'op':'pivot'}]}),post(TO,{'name':' 後処理 ','steps':[sel]}),
        post(TO,{'steps':[{'op':'group','keys':['a','b'],'aggs':[{'func':'count','name':'a'},{'func':'sum','column':'x','name':'b'},{'func':'sum','column':'y','name':'b'}]}]}),post(TO,{'steps':[{'op':'pivot','column':'a'},{'op':'m','expr':''}]}),
        post(TO,{'post':{'steps':[]},'steps':[sel]}),post(TO,{'post':{},'steps':[STEPS['remove']]}),post(TO,{'post':None,'steps':[STEPS['rename']]}),
        post(TO,{'steps':[STEPS['repeat'],STEPS['repeat_keep']]}),post(TO,{'steps':[STEPS['sort']]*3,'name':'同じ'}),
        post(TO,{'name':'同じ','steps':[STEPS['sort']]}),post(TO,{'name':5,'job_name':5}),post(TO,{'name':'','job_name':None}),
        post(TO,{'name':'壊れた名前 "あ"\n改行','steps':[sel]}),post(TO,{'name':'x'*300}),
        post(TO,{'steps':[STEPS['select']]*40}),                                       # 30 を超える手順（確かめは 30 まで・足すのは全部）
        post(TO,{'steps':[{'op':'select','columns':['a']}]*30+[{'op':'select'}]*5}),    # 31 番目以降の足りない手順は確かめない
        post(TO,{'steps':[sel],'post':{'steps':[]}},type='text/plain'),post(TO,'null'),post(TO,'{}'),
        {'method':'GET','path':'/api/m-queries'}]
  py,state=self.compare('t',reqs)
  st=[p['status'] for p in py]
  self.assertEqual(st.count(400),4,st)
  names=[x['name'] for x in state['m_queries']]
  self.assertIn('後処理 (2)',names);self.assertIn('同じ (2)',names)

 def test_python_only_cases(self):
  self.seeded('obase');self.twin('obase','opy','ors')
  before=dump(self.paths('ors')[0])
  reqs=[post(ADD,{'code':LET2,'step':[1]}),post(ADD,{'code':LET2,'step':'x'}),post(ADD,{'code':LET2,'step':5}),post(ADD,{'code':'section Section1;','step':STEPS['select']}),
        post(ADD,'{bad'),post(TO,{'post':'x','steps':[STEPS['select']]}),post(TO,{'steps':'abc'}),post(TO,{'steps':5}),
        post(TO,{'steps':['x']})]
  rs=self.rust_q('ors',reqs[:8]);self.assertEqual([x['status'] for x in rs],[0]*5+[500,200,0],'post が字のとき（6 番目）は決めた失敗の答え（tests/test_rust_fieldshape.py）')
  after=dump(self.paths('ors')[0]);same={k:v for k,v in after.items() if k!='m_queries'}
  self.assertEqual(same,{k:v for k,v in before.items() if k!='m_queries'},'答えなかった・断ったときは何も書かない')


if __name__=='__main__':
 unittest.main()
