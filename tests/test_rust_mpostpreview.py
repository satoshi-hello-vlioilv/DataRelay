"""後処理の下読み（POST /api/post/preview。desktop/core/src/postpreview.rs・段 6-41）が、Python（navi_mrun.preview_post・navi_web）と同じか。

同じ問い合わせを Python（Flask の試験用の窓口）と Rust の答え口へ送り、答えの JSON を比べる（かかった時間の値だけは 0 にする）。
対象の見本（後処理の前の表。この PC の post_sample の JSON）を置き、型を戻す（整数・数・日付・日時・文字のまま）・空のセルが null になる・
手順の種類ごと（ピボット解除・繰り返し列・ピボット・グループ化・列を残す／消す・名前を変える・並べ替え・M の式）と、手順の番号（step）・
クエリを選ぶ後処理・足りない手順や壊れた手順・見本が無いとき（後処理が掛かっている対象・まだ保存していない対象）を比べる。
後処理が掛かっていない対象で見本の控えが無いときは、いまの出力ファイルの先頭を見本にする（どちらの答えも比べる）。
実行: python -m unittest tests.test_rust_mpostpreview -v
"""
import json,os,random,sys,unittest

sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import test_rust_save,test_rust_writes  # noqa: E402
import golden  # noqa: E402
import materials  # noqa: E402
from test_rust_writes import ASK,NOW,post  # noqa: E402
from test_rust_config import MAKE  # noqa: E402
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


def js_number(v):
 """画面（JavaScript）の数は小数だけなので、2 の 53 乗を超える整数は、小数にして比べる（Rust は小数で渡す）。"""
 return float(v) if type(v) is int and abs(v)>1<<53 else v


def mask(b):
 if isinstance(b,dict):
  if 'elapsed' in b:b['elapsed']=0
  if isinstance(b.get('timing'),dict):b['timing']={k:0 for k in b['timing']}
  if isinstance(b.get('rows'),list):b['rows']=[[js_number(v) for v in r] for r in b['rows']]
 return b


class MPostPreviewParityTest(unittest.TestCase):
 gold_py=True   # 段 9f: 材料の設定の写し・Python の答え・Python が動いたあとの写しを、写し取った物から置く（tests/materials.py）
 gold_drop=('local/work/read-cache/',)   # 出力ファイルを見本にする道の、手元の写し（名前が一時フォルダーの道から決まる）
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
   if golden.beyond(x):continue
   if p['status']==500:   # 作りかけの手順は、Python は手順ごとの大きさを数える所で落ちていた（500）。Rust は、どこが読めないかをほかの誤りと同じ形で返す
    a,b=json.loads(p['body'])['error']['message'],json.loads(x['body'])
    self.assertEqual((x['status'],b['ok'],'下読みに失敗しました: '+b['error']['message']),(200,False,a),r.get('body','')[:700]);used+=1;continue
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
         '2024-01-05','2024/01/05','2024-1-5','2024-01-05 09:03','2024-01-05 09:03:07','2024-01-05T09:03:07','2024-01-05 09:03:07.5','2024-01-05 09:03:07.123456','2024-02-30','2024-13-01','2024-01-05 24:00','2024-01-05 09:60',
         '20240105','2024-01-05Z','12:30','2024-01','2024-01-05 ','abc def','2024年1月5日','T','Z','-','.']
  rows=[[c,c,c,c,c] for c in cells]
  samp=json.dumps({'headers':['i','n','d','t','x'],'rows':rows,'total_rows':len(rows),'types':{'i':'integer','n':'numeric','d':'date','t':'datetime'},'value':'','saved_at':'t'},ensure_ascii=False)
  reqs=[post(PREVIEW,{'job_id':'j2','post':{'enabled':True,'mode':'steps','steps':[{'op':'select','columns':['i','n','d','t','x']}]}}),post(PREVIEW,{'job_id':'j2','post':{'enabled':True,'mode':'steps','steps':[{'op':'m','expr':'前'}]}})]
  used,py,rs=self.lenient('mpt',reqs,{'j2':samp})
  self.assertEqual(used,len(reqs))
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
  self.assertEqual(answered,total)
  # 日付のめずらしい書き方（秒の下の 7 桁目・時差・週・時だけ）は、Rust は文字のまま見せる（Python は日付に直していた）
  odd=['2024-01-05 09:03:07.1234567','2024-01-05 09:03:07+09:00','2024-W01-1','2024-01-05 09']
  self.make('mpto');d=self.t/'mpto'/'local'/'runtime'/'post_sample';d.mkdir(parents=True,exist_ok=True)
  (d/'j2.json').write_text(json.dumps({'headers':['t'],'rows':[[c] for c in odd],'types':{'t':'datetime'}}),encoding='utf-8')
  self.assertEqual(json.loads(self.rust_q('mpto',[post(PREVIEW,{'job_id':'j2','post':{}})])[0]['body'])['rows'],[[c] for c in odd])

 def test_no_sample(self):
  """見本の控えも出力ファイルも無いとき: 「見本なし」と答える（後処理が掛かっていれば、出力は後処理のあとの表なので見本にしない）。"""
  req=lambda jid:post(PREVIEW,{'job_id':jid,'post':{'enabled':True,'mode':'steps','steps':[{'op':'select','columns':['a']}]}})
  used,py,rs=self.lenient('mpn',[req(j) for j in ('j1','j5','j2','j3','j4')],{})
  self.assertEqual(used,5);self.assertTrue(all(json.loads(x['body']).get('no_sample') for x in rs))

 def test_sample_from_the_output_file(self):
  """見本の控えが無く、後処理をまだ使っていない対象は、いまの出力ファイル（CSV・EXCEL・SQLite3・値ごとのファイル）の先頭 1000 行を見本にする。"""
  o=self.t/'mpo_out';o.mkdir(exist_ok=True)
  body=[['品番','数量','日付']]+[[f'A{i:04d}',str(i),'2026-01-05'] for i in range(1200)]
  (o/'a.csv').write_bytes('\r\n'.join(','.join(r) for r in body).encode('cp932'));(o/'東京.csv').write_bytes('品番,数量,日付\r\nT1,"1,234",2026/1/5\r\n'.encode('cp932'))
  (o/'空.csv').write_bytes(b'');(o/'壊.xlsx').write_bytes(b'x')
  from openpyxl import Workbook
  wb=Workbook();ws=wb.active;ws.title='別';ws.append(['x']);ws=wb.create_sheet('Page1');[ws.append([r[0],int(r[1]) if r[1].isdigit() else r[1],r[2]]) for r in body[:30]];wb.save(o/'b.xlsx')
  for p in o.iterdir():os.utime(p,(1767500000,1767500000))
  base=dict(output_folder=str(o),naming_mode='fixed',type='詳細データ')
  jobs=[dict(base,id='o1',name='CSV',output_file='a.csv',output_format='csv'),dict(base,id='o2',name='EXCEL',output_file='b.xlsx',output_format='xlsx',sheet='Page1'),
        dict(base,id='o3',name='値ごと',output_file='x.csv',output_format='csv',variants={'enabled':True,'item':'拠点','values':['大阪','東京'],'pattern':'{値}'}),
        dict(base,id='o4',name='空',output_file='空.csv',output_format='csv'),dict(base,id='o5',name='壊れた',output_file='壊.xlsx',output_format='xlsx'),
        dict(base,id='o6',name='後処理あり',output_file='a.csv',output_format='csv',post={'enabled':True,'mode':'query','query_id':'QA'}),dict(base,id='o7',name='まだ',output_file='無い.csv',output_format='csv')]
  self.py(MAKE,'mpo',json.dumps({'cfg':{'jobs':jobs},'sql':[]},ensure_ascii=False));self.twin('mpo','mpopy','mpors')
  reqs=[post(PREVIEW,{'job_id':j['id'],'post':{'enabled':True,'mode':'steps','steps':[{'op':'sort','keys':[['数量','desc']]}]}}) for j in jobs]
  reqs+=[post('/api/m-query/preview',{'code':'let a = 取り出した表 in Table.FirstN(a,3)','sample_job':j,'query_id':q}) for j,q in (('o1',''),('o2',''),('o3',''),('o7',''),('','QA'),('','無い'))]
  py=self.py(ASK,'mpopy',json.dumps(reqs,ensure_ascii=False),NOW);rs=self.rust_q('mpors',reqs)
  for r_,p,x in zip(reqs,py,rs):self.assertEqual((x['status'],mask(json.loads(x['body']))),(p['status'],mask(json.loads(p['body']))),r_['body'])
  b=[json.loads(x['body']) for x in rs]
  self.assertEqual([(v.get('input') or {}).get('source') for v in b[:7]],['output','output','output','output',None,None,None])
  self.assertEqual((b[0]['input']['rows'],b[0]['input']['total_rows'],b[2]['input']['value'],b[1]['input']['types']),(1000,1200,'東京',['text','integer','text']))
  self.assertEqual([bool(v['input_sample']) for v in b[7:]],[True,True,True,False,False,False])


if __name__=='__main__':
 unittest.main()
