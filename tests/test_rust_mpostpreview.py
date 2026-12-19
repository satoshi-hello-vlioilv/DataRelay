"""後処理の下読み（POST /api/post/preview。desktop/core/src/postpreview.rs・段 6-41）が、Python（navi_mrun.preview_post・navi_web）と同じか。

同じ問い合わせを Python（Flask の試験用の窓口）と Rust の答え口へ送り、答えの JSON を比べる（かかった時間の値だけは 0 にする）。
対象の見本（後処理の前の表。この PC の post_sample の JSON）を置き、型を戻す（整数・数・日付・日時・文字のまま）・空のセルが null になる・
手順の種類ごと（ピボット解除・繰り返し列・ピボット・グループ化・列を残す／消す・名前を変える・並べ替え・M の式）と、手順の番号（step）・
クエリを選ぶ後処理・足りない手順や壊れた手順・見本が無いとき（後処理が掛かっている対象・まだ保存していない対象）を比べる。
後処理が掛かっていない対象で見本の控えが無いとき（出力ファイルから読む道）と、Python と同じと言い切れない物は、Rust が答えず Python へ回る。
実行: python -m unittest tests.test_rust_mpostpreview -v
"""
import json,os,random,sys,unittest

sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import test_rust_save,test_rust_writes  # noqa: E402
import materials  # noqa: E402
from test_rust_writes import ASK,NOW,post  # noqa: E402
from test_rust_poststeps import POOL,STEPS,BAD_STEPS,step_of  # noqa: E402

PREVIEW='/api/post/preview'
INS='INSERT INTO m_queries (id,display_order,name,description,code,output_query,updated_at) VALUES(?,?,?,?,?,?,?)'
QUERIES=[('QA','入力を並べる','let\n    ソース = 取り出した表,\n    並べ = Table.Sort(ソース,{{"数量",Order.Descending}})\nin\n    並べ',''),
         ('QB','補助つき','// 補助\nlet a = 取り出した表 in a\n// 本体\nlet b = Table.FirstN(補助, 2) in b','本体'),
         ('QC','定数','let a = 1 in a',''),
         ('QD','壊れた式','let a = (1 in a',''),
         ('QE','誤りの式','let ソース = 取り出した表, x = Table.AddColumn(ソース, "z", each error "ぼん") in x',''),
         ('QF','存在しない名前','let a = 取り出した表 in zzz','')]
HEAD=['品名','数量','単価','x y','a"b','1abc',' 前後',' ','日付','日時','真偽']
ROWS=[['りんご','3','100','a','b','1','p','','2024/01/05','2024-01-05 09:03:00','x'],
      ['みかん','5','80.5','c','d','2','q','','2024-01-06','2024/01/06 10:00','y'],
      ['りんご','1,234','1e3','a','b','3','p',None,'','','z'],
      ['ぶどう','abc','','e','f','4','r','',  '2024-13-45','xxxx','x'],
      ['','7','1_0','g','h','5','s','','2024-01-07','2024-01-05T09:03:00.5','y'],
      ['もも','0','-5','a','b','6','p','','2024-01-05','2024-01-05 25:00:00','x']]
TYPES={'数量':'integer','単価':'numeric','日付':'date','日時':'datetime','品名':'text'}


def mask(b):
 if isinstance(b,dict):
  if 'elapsed' in b:b['elapsed']=0
  if isinstance(b.get('timing'),dict):b['timing']={k:0 for k in b['timing']}
 return b


class MPostPreviewParityTest(unittest.TestCase):
 gold_py=True   # 段 9f: 材料の設定の写し・Python の答え・Python が動いたあとの写しを、写し取った物から置く（tests/materials.py）
 def gold_calm(self,out):
  """写すとき、Python が測った時間（elapsed・timing）を 0 にする（試験の比べ〈mask〉でも 0 にしてから比べる）。"""
  def fn(b):
   if isinstance(b,dict):
    if 'elapsed' in b:b['elapsed']=0
    if isinstance(b.get('timing'),dict):b['timing']={k:0 for k in b['timing']}
  return materials.calm_bodies(out,fn)

 maxDiff=None
 setUpClass=classmethod(test_rust_save.SaveParityTest.setUpClass.__func__)
 tearDownClass=classmethod(test_rust_save.SaveParityTest.tearDownClass.__func__)
 env,paths,py,rust,twin=(getattr(test_rust_save.SaveParityTest,k) for k in ('env','paths','py','rust','twin'))
 exe=property(lambda self:test_rust_save.SaveParityTest.exe)
 make=test_rust_writes.WritesParityTest.make
 rust_q=test_rust_writes.WritesParityTest.rust_q

 def lenient(self,tag,reqs,samples):
  """samples: {対象の id: 見本の JSON の文字}。Rust が答えた物だけを Python と比べる。"""
  self.make(tag,extra=[[INS,[i,o,n,'',c,out,'t']] for o,(i,n,c,out) in enumerate(QUERIES,10)]);self.twin(tag,tag+'py',tag+'rs')
  for n in (tag+'py',tag+'rs'):
   d=self.t/n/'local'/'runtime'/'post_sample';d.mkdir(parents=True,exist_ok=True)
   for jid,txt in samples.items():(d/f'{jid}.json').write_text(txt,encoding='utf-8')
  py=self.py(ASK,tag+'py',json.dumps(reqs,ensure_ascii=False),NOW)
  rs=self.rust_q(tag+'rs',reqs);used=0
  for r,p,x in zip(reqs,py,rs):
   if x['status']==0:continue
   self.assertEqual((x['status'],mask(json.loads(x['body']))),(p['status'],mask(json.loads(p['body']))),f'{r.get("body","")[:700]}');used+=1
  return used,py,rs

 t=property(lambda self:test_rust_save.SaveParityTest.t)

 def sample(self,**kw):
  d={'headers':HEAD,'rows':ROWS,'total_rows':4321,'types':TYPES,'value':'東京','saved_at':'2026-11-01T09:00:00'}
  d.update(kw);return json.dumps(d,ensure_ascii=False)

 def test_preview(self):
  rng=random.Random(20261209)
  def req(post_,job='j2',step=None,**kw):return post(PREVIEW,dict({'job_id':job,'post':post_,'step':step},**kw))
  S=lambda *ops:{'enabled':True,'mode':'steps','steps':list(ops)}
  reqs=[]
  for k,st in STEPS.items():reqs.append(req(S(st)))
  for k,st in BAD_STEPS and []:pass
  for st in BAD_STEPS:reqs.append(req(S(st)))
  for _ in range(60):reqs.append(req(S(*[step_of(rng) for _ in range(rng.randint(1,4))]),step=rng.choice([None,0,1,2,3,-1,99])))
  chain=S(STEPS['unpivot_sel'],STEPS['select'],STEPS['sort'],STEPS['rename'],STEPS['m'])
  reqs+=[req(chain,step=s) for s in (None,0,1,2,3,4,5,-1,99,'1',1.7,True,False,[],'x',{'a':1})]
  reqs+=[req(S(STEPS['group'],STEPS['sort']),step=s) for s in (None,0,1)]
  reqs+=[req(S(STEPS['m_multi'],{'op':'m','expr':'error "止まる"'},STEPS['select']),step=s) for s in (None,0,1,2)]
  reqs+=[req(S(STEPS['pivot'],STEPS['unpivot']),step=s) for s in (None,0,1)]
  reqs+=[req(None),req({}),req('x'),req(5),req({'enabled':False}),req({'enabled':True,'mode':'steps','steps':[]}),req({'enabled':True,'mode':'bad','steps':[STEPS['select']]})]
  for qid in ('Q3','QA','QB','QC','QD','QE','QF','nope','',None,5):
   reqs.append(req({'enabled':True,'mode':'query','query_id':qid}))
   reqs.append(req({'enabled':True,'mode':'query','query_id':qid,'query_out':'本体'}))
  reqs+=[req({'enabled':True,'mode':'query','query_id':'QB','query_out':x}) for x in ('補助','nope','',None)]
  # 見本が無い・対象が無い
  for jid in ('j1','j5','nope','',None,5):
   reqs.append(req(S(STEPS['select']),job=jid));reqs.append(req({'enabled':True,'mode':'query','query_id':'QA'},job=jid))
  reqs+=[req(S(STEPS['select']),job='j3'),req(S(STEPS['select']),job='j4')]
  reqs+=[post(PREVIEW,{'job_id':'j2'}),post(PREVIEW,{}),post(PREVIEW,'null'),post(PREVIEW,{'job_id':'j2','post':S(STEPS['select'])},type='text/plain')]
  samples={'j2':self.sample(),'j3':self.sample(types={},value='',total_rows=None),'j4':self.sample(rows=[['x',5,None,'a','b','1','p','','','','x']])}
  used,py,rs=self.lenient('mpp',reqs,samples)
  by=[json.loads(p['body']) for p in py]
  self.assertGreater(used,len(reqs)*0.75,f'{used}/{len(reqs)}')
  ok=[b for b in by if b.get('ok')];bad=[b for b in by if b.get('ok') is False]
  self.assertGreater(len(ok),50);self.assertGreater(len(bad),20)
  self.assertTrue(any(b.get('step_info') and any(x for x in b['step_info']) for b in by))
  self.assertTrue(any(b.get('error_step') is not None for b in by))
  self.assertTrue(any(b.get('no_sample') for b in by))
  self.assertTrue(any(b.get('input') for b in by))

 def test_sample_forms(self):
  """見本の控えの形ごと（型の戻し・空・壊れた JSON）。"""
  req=lambda jid:post(PREVIEW,{'job_id':jid,'post':{'enabled':True,'mode':'steps','steps':[{'op':'sort','keys':[['数量','desc']]}]}})
  samples={'j1':self.sample(types={'数量':'real','単価':'integer','日付':'datetime','日時':'date','品名':'text'}),
           'j2':self.sample(rows=[],total_rows=0),'j3':self.sample(headers=['a','a'],rows=[['1','2']]),'j4':'{bad','j5':self.sample(rows=[['1','2']]*3,headers=['数量','単価'],types={'数量':'integer','単価':'numeric'})}
  used,py,rs=self.lenient('mps',[req(j) for j in samples],samples)
  self.assertGreaterEqual(used,3)

 def test_typed_cells(self):
  """型を戻す文字（数・日付・日時）の細かい形。"""
  cells=['1','-1','+5',' 7 ','1_000','1,234','1.5','1e3','1E3','.5','5.','abc','','0x10','１２','٣','nan','inf','-inf','Infinity','1e999','99999999999999999999','123456789012345678901234567890123456789','1.0','2.0e0',
         '2024-01-05','2024/01/05','2024-1-5','2024-01-05 09:03','2024-01-05 09:03:07','2024-01-05T09:03:07','2024-01-05 09:03:07.5','2024-01-05 09:03:07.123456','2024-01-05 09:03:07.1234567','2024-02-30','2024-13-01','2024-01-05 24:00','2024-01-05 09:60',
         '20240105','2024-01-05Z','2024-01-05 09:03:07+09:00','2024-W01-1','12:30','2024-01','2024-01-05 ','2024-01-05 09','abc def','2024年1月5日','T','Z','-','.']
  rows=[[c,c,c,c,c] for c in cells]
  samp=json.dumps({'headers':['i','n','d','t','x'],'rows':rows,'total_rows':len(rows),'types':{'i':'integer','n':'numeric','d':'date','t':'datetime'},'value':'','saved_at':'t'},ensure_ascii=False)
  reqs=[post(PREVIEW,{'job_id':'j2','post':{'enabled':True,'mode':'steps','steps':[{'op':'select','columns':['i','n','d','t','x']}]}}),post(PREVIEW,{'job_id':'j2','post':{'enabled':True,'mode':'steps','steps':[{'op':'m','expr':'前'}]}})]
  used,py,rs=self.lenient('mpt',reqs,{'j2':samp})
  self.assertGreaterEqual(used,0)
  # 個々の文字は 1 つずつ別の見本にして比べる（1 つでも Rust が決められない形があると、その見本の比べが空になるため）
  one=[]
  for i,c in enumerate(cells):
   one.append(json.dumps({'headers':['i','n','d','t','x'],'rows':[[c,c,c,c,c]],'total_rows':1,'types':{'i':'integer','n':'numeric','d':'date','t':'datetime'},'value':'','saved_at':'t'},ensure_ascii=False))
  total=0;answered=0
  for s in range(0,len(one),10):
   chunk=one[s:s+10];ids=[f'j{k}' for k in range(len(chunk))]
   # 対象 id は設定に無いので、j2 の見本を差し替えて 1 件ずつ流す代わりに、見本の id ごとに対象を作れない。ここでは j2 の見本を複数回に分けて置き換える
   for txt in chunk:
    used,py,rs=self.lenient('mpt%d'%total,reqs[:1],{'j2':txt});total+=1;answered+=used
  self.assertGreater(answered,total*0.4,f'{answered}/{total}')

 def test_no_sample_goes_to_python_unless_post_is_active(self):
  """見本の控えが無いとき: 後処理が掛かっている対象（j1・j5）は「見本なし」と答え、掛かっていない対象（j2〜j4）は出力ファイルから読む道なので Python へ回す。"""
  req=lambda jid:post(PREVIEW,{'job_id':jid,'post':{'enabled':True,'mode':'steps','steps':[{'op':'select','columns':['a']}]}})
  used,py,rs=self.lenient('mpn',[req(j) for j in ('j1','j5','j2','j3','j4')],{})
  self.assertEqual([x['status']!=0 for x in rs],[True,True,False,False,False])
  self.assertEqual(used,2)


if __name__=='__main__':
 unittest.main()
