"""データの新しさと、場所の確かめ・直しが、Python（navi_diag・navi_web）と Rust（desktop/core の diag.rs）で同じ答えになるか（2.33.0）。

比べるルート: GET /api/freshness・POST /api/path-check・POST /api/apply-path-suggestion、GET /api/machine-paths（2.34.0）
- 新しさ: 予定の間隔（間隔・曜日・毎月・切ったルール・知らない種類）・実績の間隔（並びのずれた記録・読めない時刻・3回に満たない）・
  失敗・共有先へ反映できていない（理由と助言）・予定より遅れ・まだ無い・無効な対象で比べる
- 場所の確かめ: symnavim.conf（在る）・RNE（在る・置き場の名前だけ・値を差し替えて確かめる・無い対象・不正な確認対象）
- 場所の直し: 置き場の中の候補（.\… で持つ）・外の候補（絶対パス）・無い候補・不正な対象・無い対象。直したあとの設定の写しも比べる
- このPCでの場所: 名前だけの RNE・個別のパス・出力先を持たない対象・ACCDB を同時に出す対象・結合マスタの名前だけのファイル・
  別の利用者のフォルダー・<PC>・読める／壊れた symnavim.conf・このPCに接続情報があるとき・控えを取らない設定で比べる
- 見つからない物は、近くを探して候補を添える（探す順と時間の上限は旧 Python と変えてあるので、Rust の答えだけを確かめる）
実行: python -m unittest tests.test_rust_diag -v
"""
import json,os,sys,unittest

sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import test_rust_save  # noqa: E402
from test_rust_writes import ASK,Masker,dump,post  # noqa: E402
from test_rust_config import MAKE  # noqa: E402

NOW='2026-11-02T09:05:07.123456'
# 新しさの見方は navi_diag が自分の datetime で「いま」を取るので、そこも決まった日時にする
DIAG_ASK=ASK.replace('import app,navi_web,navi_textrun,navi_joinrun,navi_mrun','import app,navi_web,navi_textrun,navi_joinrun,navi_mrun,navi_diag').replace(
 'for m in (app,navi_web,navi_textrun,navi_joinrun,navi_mrun):','for m in (app,navi_web,navi_textrun,navi_joinrun,navi_mrun,navi_diag):')


def get(path):return {'method':'GET','path':path,'body':''}


class DiagParityTest(unittest.TestCase):
 gold_py=True   # 段 9l: 材料の設定の写し・Python の答えを、写し取った答えで比べる（tests/materials.py）
 setUpClass=classmethod(test_rust_save.SaveParityTest.setUpClass.__func__)
 tearDownClass=classmethod(test_rust_save.SaveParityTest.tearDownClass.__func__)
 env,paths,py,rust,twin=(getattr(test_rust_save.SaveParityTest,k) for k in ('env','paths','py','rust','twin'))

 def make(self,name):
  sh=self.t/'shared';sh.mkdir(exist_ok=True)
  (sh/'symnavim.conf').write_text('x');(sh/'在庫.RNE').write_bytes(b'r');(sh/'候補.RNE').write_bytes(b'r')
  rule=lambda **k:dict({'enabled':True,'time':'06:00'},**k)
  jobs=[
   {'id':'f1','name':'毎時','enabled':True,'rne':'在庫.RNE','rne_path':str(sh/'在庫.RNE'),'schedules':[rule(type='interval',interval_minutes=30),rule(type='daily',enabled=False)]},
   {'id':'f2','name':'曜日','enabled':True,'rne':'','rne_path':str(sh/'無い.RNE'),'schedules':[rule(type='weekdays',weekdays=[0,3]),rule(type='monthly',day=1)]},
   {'id':'f3','name':'失敗','enabled':True,'schedules':[rule(type='specific_dates',dates=['2026-12-01'])]},
   {'id':'f4','name':'反映待ち','enabled':True,'schedules':[rule(type='知らない'),rule(type='interval',interval_minutes=0)]},
   {'id':'f5','name':'実績の間隔','enabled':True,'schedules':[]},
   {'id':'f6','name':'まだ無い','enabled':1},
   {'id':'f7','name':'切ってある','enabled':False},
   {'id':'f8','name':'古い','enabled':True,'rne':'在庫.RNE'},
  ]
  run=lambda i,at,st,metrics,rows=5:["INSERT OR REPLACE INTO job_runs(job_id,job_name,finished_at,status,trigger,detail,rows,cols,output_file,updated_at,metrics) VALUES(?,?,?,?,?,?,?,?,?,?,?)",
                                    [i,i,at,st,'schedule:x','',rows,2,f'{i}.csv',at,json.dumps(metrics,ensure_ascii=False)]]
  hist=lambda i,at:['INSERT INTO run_history(job_id,job_name,finished_at,status,trigger,detail,rows,cols,output_file) VALUES(?,?,?,?,?,?,?,?,?)',[i,i,at,'success','manual','',1,1,'']]
  sql=[run('f1','2026-11-02T08:50:00','success',{}),run('f2','2026-10-20T06:00:00','success',{'pending':3}),run('f3','2026-11-01T06:00:00','failed',{}),
       run('f4','2026-11-02T06:00:00','success',{'published':False,'hold_reason':'使用中','hold_waited':20,'hold_attempts':4,'hold_advice':'閉じて'},rows=None),
       run('f5','2026-11-01T09:00:00','success',{}),run('f8','2026-10-01T06:00:00','success',{'hold_advice':['a','b']}),
       *[hist('f5',t) for t in ['2026-11-01T09:00:00','2026-10-31T09:00:00','2026-10-29T21:30:00','2026-10-30T09:00:00','2026-10-28T09:00:00','壊れた']],
       *[hist('f8',t) for t in ['2026-10-01T06:00:00','2026-09-30T06:00:00']]]
  cfg={'rne_folder':str(sh),'symnavim_conf':str(sh/'symnavim.conf'),'accdb_template':str(sh/'無い.accdb'),'jobs':jobs}
  self.py(MAKE,name,json.dumps({'cfg':cfg,'sql':sql},ensure_ascii=False))
  return sh

 def test_freshness_and_paths(self):
  sh=self.make('dbase');self.twin('dbase','dpy','drs')
  for n in ('dpy','drs'):(self.t/n/'data'/'候補.conf').write_text('c')
  inside=lambda n:str(self.t/n/'data'/'候補.conf')
  pc=lambda **k:post('/api/path-check',k)
  ap=lambda **k:post('/api/apply-path-suggestion',k)
  def reqs(n):
   return [get('/api/freshness'),pc(item='symnavim_conf'),pc(item='rne',job_id='f1'),pc(item='rne',job_id='f2'),pc(item='rne',job_id='f1',value='在庫.RNE'),
           pc(item='rne',job_id='f2',value=str(sh/'候補.RNE'),expected_name=''),pc(item='rne',job_id='無い'),pc(item='bad'),pc(),
           ap(item='symnavim_conf',candidate=inside(n)),ap(item='rne',job_id='f2',candidate=str(sh/'候補.RNE')),ap(item='rne',job_id='無い',candidate=str(sh/'候補.RNE')),
           ap(item='bad',candidate=str(sh/'候補.RNE')),ap(item='rne',job_id='f2',candidate=str(sh/'無い.RNE')),ap(item='rne',job_id='f2'),get('/api/freshness')]
  py=self.py(DIAG_ASK,'dpy',json.dumps(reqs('dpy'),ensure_ascii=False),NOW)
  rs=self.rust('drs',reqs('drs'))
  same=lambda body,n:json.loads(body.replace(json.dumps(str(self.t/n))[1:-1],'ENV'))
  for q,p,x in zip(reqs('dpy'),py,rs):
   what=f'{q["method"]} {q["path"]} {q.get("body","")[:120]}'
   self.assertNotEqual(x['status'],0,f'Rust が答えなかった: {what}')
   self.assertEqual((x['status'],same(x['body'],'drs')),(p['status'],same(p['body'],'dpy')),what)
  b=[json.loads(p['body']) for p in py]
  # 見本が中身を持っていること
  st={x['id']:x for x in b[0]['items']}
  self.assertEqual([x['id'] for x in b[0]['items']][:2],['f3','f4'])
  self.assertEqual({k:st[k]['state'] for k in st},{'f1':'ok','f2':'stale','f3':'failed','f4':'held','f5':'ok','f6':'never','f8':'stale'})
  self.assertEqual((st['f1']['expect_minutes'],st['f2']['expect_minutes'],st['f4']['expect_minutes'],st['f5']['expect_source'],st['f8']['expect_source']),
                   (30,4320,1,'observed','default'))
  self.assertEqual(st['f4']['hold_advice'],['閉', 'じ', 'て'])
  self.assertTrue(b[2]['ok'] and not b[3]['ok'] and b[3]['tried'] and b[5]['ok'])
  self.assertEqual(b[9]['path'],'.\\候補.conf');self.assertEqual(b[10]['path'],str(sh/'候補.RNE'))
  self.assertEqual([py[i]['status'] for i in (6,7,11,12,13,14)],[404,400,404,400,400,400])
  a,c=Masker()(dump(self.paths('dpy')[0])),Masker()(dump(self.paths('drs')[0]))
  for k in a:self.assertEqual(a[k],c[k],f'写しの {k} が違う')

 def machine(self,name,conf,saved,backup=True):
  sh=self.t/name/'share';sh.mkdir(parents=True,exist_ok=True)
  (self.t/name/'local'/'backup').mkdir(parents=True,exist_ok=True)   # アプリが起動のときに作る、このPCの控えの置き場（<PC>\\backup）。写しの材料はフォルダーを持たないので、ここで作る
  (sh/'symnavim.conf').write_text(conf,encoding='utf-8')
  jobs=[{'id':'m1','name':'名前だけ','rne':'在庫.RNE','output_format':'csv','extra_formats':['accdb']},
        {'id':'m2','name':'個別','rne_path':str(sh/'x.RNE'),'output_folder':str(sh),'source':'text','text_path':'t.txt'}]
  recipe=['INSERT INTO join_recipes (id,display_order,name,description,sources_json,joins_json,columns_json,updated_at) VALUES(?,?,?,?,?,?,?,?)',
          ['R1',0,'結合','',json.dumps([{'path':'a.csv'},{'path':str(sh/'b.csv')}]),'[]','[]','t']]
  cfg={'rne_folder':'.\\rne','text_folder':str(sh),'default_output_folder':str(sh/'無い'),'backup_folder':'<PC>\\backup',
       'symnavim_conf':str(sh/'symnavim.conf'),'accdb_template':str(sh/'無い.accdb'),'navigator_api_dll':'C:\\Users\\other\\x.dll',
       'settings':{'backup_enabled':backup},'jobs':jobs}
  self.py(MAKE,name,json.dumps({'cfg':cfg,'sql':[recipe]},ensure_ascii=False))
  if saved:(self.t/name/'s.json').write_text(json.dumps({'server':'s','user':'u','password':'p'}),encoding='utf-8')

 def test_machine_paths(self):
  cases=[('ma','[Default]\nSymNaviServer = srv\nSymNaviUSERID = 利用者\nSymNaviPASSWD = 秘密\n',False,True),
         ('mb','[X]\nSymNaviServer=s\n',False,0),('mc','[X]\nSymNaviServer=s\n',True,False)]
  for base,conf,saved,backup in cases:
   self.machine(base,conf,saved,backup);self.twin(base,base+'py',base+'rs')
   for n in (base+'py',base+'rs'):
    (self.t/n/'share').mkdir(exist_ok=True);(self.t/n/'share'/'symnavim.conf').write_text(conf,encoding='utf-8')
    if saved:(self.t/n/'s.json').write_text(json.dumps({'server':'s','user':'u','password':'p'}),encoding='utf-8')
   py=self.py(DIAG_ASK,base+'py',json.dumps([get('/api/machine-paths')]),NOW)[0]
   rs=self.rust(base+'rs',[get('/api/machine-paths')])[0]
   self.assertNotEqual(rs['status'],0,f'Rust が答えなかった: {base}')
   same=lambda body,n:json.loads(body.replace(json.dumps(str(self.t/n))[1:-1],'ENV'))
   a,b=same(rs['body'],base+'rs'),same(py['body'],base+'py')
   # 作業フォルダーの説明は、している事に合わせて書き直した（2.234.0。旧 Python の「起動時に空にします」は、していなかった）。ほかの字は写しと同じ
   ra,rb=([x for x in v['fixed'] if x['label']=='作業フォルダー'][0] for v in (a,b))
   self.assertIn('次に開いたときに片づけます',ra['note']);self.assertIn('起動時に空にします',rb['note']);rb['note']=ra['note']
   self.assertEqual((rs['status'],a),(py['status'],b),base)
   d=json.loads(py['body']);st={x['key']:(x['state'],x['role']) for x in d['rows']}
   # 見本が中身を持っていること
   self.assertEqual(st['navigator_api_dll'][0],'ng');self.assertEqual(st['accdb_template'],('ng','required'))
   self.assertEqual(st['backup_folder'][1],'required' if backup else 'unused')
   self.assertEqual(st['symnavim_conf'],{'ma':('ok','fallback'),'mb':('ng','fallback'),'mc':('warn','unused')}[base])
   self.assertEqual(len(d['fixed']),8);self.assertTrue(d['host'])

 # 「テキストの基本フォルダー」を使うかの判定（名前だけの指定か、個別のパスか）が、パスの書き方によらず Python と同じか。
 # 実機の並べ比べで、この行の役割（required／fallback）だけが食い違った（2.115.0）。原因は実機のパスの書き方にあるので、書き方を並べて確かめる。
 PATH_FORMS=['a.csv','.\\a.csv','..\\a.csv','./a.csv','../a.csv','C:\\data\\a.csv','D:/data/a.csv','\\\\srv\\share\\a.csv','//srv/share/a.csv',
             '/abs/a.csv','\\a.csv','C:a.csv','%USERPROFILE%\\a.csv','%NOPE_VAR_X%\\a.csv','~\\a.csv','~/a.csv','$HOME/a.csv','${HOME}/a.csv',
             '$NOPE_VAR_X/a.csv','<PC>\\a.csv',' C:\\data\\a.csv ','"C:\\data\\a.csv"',"'a.csv'",'a.csv ','%LOCALAPPDATA%\\a.csv','%localappdata%\\a.csv',
             '%OneDrive%\\a.csv','C:\\data\\..\\a.csv','\\\\?\\C:\\data\\a.csv','file:///C:/a.csv','', ' ']

 def test_text_folder_role_for_path_forms(self):
  bad=[]
  for i,form in enumerate(self.PATH_FORMS):
   base=f'tf{i}'
   jobs=[{'id':'t1','name':'テキスト','source':'text','text_path':form,'output_format':'csv','output_folder':'.\\out'}]
   recipe=['INSERT INTO join_recipes (id,display_order,name,description,sources_json,joins_json,columns_json,updated_at) VALUES(?,?,?,?,?,?,?,?)',
           ['R1',0,'結合','',json.dumps([{'path':form}]),'[]','[]','t']]
   cfg={'rne_folder':'.\\rne','text_folder':'.\\text','default_output_folder':'.\\out','settings':{'backup_enabled':False},'jobs':jobs}
   self.py(MAKE,base,json.dumps({'cfg':cfg,'sql':[recipe]},ensure_ascii=False));self.twin(base,base+'py',base+'rs')
   py=self.py(DIAG_ASK,base+'py',json.dumps([get('/api/machine-paths')]),NOW)[0]
   rs=self.rust(base+'rs',[get('/api/machine-paths')])[0]
   self.assertNotEqual(rs['status'],0,f'Rust が答えなかった: {form!r}')
   pick=lambda body:next((x['role'],x['why']) for x in json.loads(body)['rows'] if x['key']=='text_folder')
   if pick(rs['body'])!=pick(py['body']):bad.append((form,pick(rs['body'])[0],pick(py['body'])[0]))
  self.assertEqual(bad,[],'Rust と Python で役割が違う書き方（書き方・Rust・Python）。1 つでもあれば、判定の読み方がずれている')

 def test_python_only_cases(self):
  """見つからない物は近くを探して候補を添える。相対の候補・確認する物が無い本文は断る。"""
  sh=self.make('donly')
  deep=self.t/'donly'/'data'/'奥'/'もう1段';deep.mkdir(parents=True,exist_ok=True);(deep/'近くの見本8.RNE').write_bytes(b'x')
  # 候補探しは、アプリの場所の 2 つ上までを近い順に歩いて 3 秒で切り上げる。作業フォルダーの周りの大きさで結果が変わらないよう、小さなアプリの場所で流す
  app=self.t/'donly'/'上'/'中'/'app';app.mkdir(parents=True)
  rs=self.rust('donly',[post('/api/path-check',{'item':'accdb_template'}),post('/api/path-check',{'item':'rne','job_id':'f8','value':'近くの見本8.RNE','expected_name':'近くの見本8.RNE'}),
                        post('/api/path-check',{'item':'rne','job_id':'f8','value':'どこにも無い見本8.RNE','expected_name':'どこにも無い見本8.RNE'}),
                        post('/api/apply-path-suggestion',{'item':'rne','job_id':'f2','candidate':'候補.RNE'}),post('/api/path-check','null')],base=app)
  self.assertEqual([x['status'] for x in rs],[200,200,200,400,400]);b=[json.loads(x['body']) for x in rs]
  self.assertFalse(b[0]['ok']);self.assertEqual((b[1]['ok'],b[1]['needs_reselect'],[c for c in b[1]['candidates'] if 'もう1段' in c]!=[]),(False,False,True))
  self.assertEqual((b[2]['ok'],b[2]['candidates'],b[2]['needs_reselect']),(False,[],True));self.assertTrue(b[2]['tried'])
  self.assertTrue(sh.is_dir())
  # 実行の時刻が読めない形（小数の秒が1桁）でも、新しさの一覧は出す（その対象の経過だけが分からない）
  self.make('dfrac')
  self.py(MAKE,'dfrac',json.dumps({'sql':[["UPDATE job_runs SET finished_at='2026-10-01T06:00:00.5' WHERE job_id='f8'",[]]]}))
  x=self.rust('dfrac',[get('/api/freshness')])[0];f8=[i for i in json.loads(x['body'])['items'] if i['id']=='f8']
  self.assertEqual((x['status'],f8[0]['last_run'],f8[0]['age_minutes']),(200,'2026-10-01T06:00:00.5',None))
  # symnavim.conf の書き方の誤りは、その行に理由を出す（ほかの場所の一覧は出す）
  self.machine('mdup','[A]\nSymNaviServer=s\n[A]\n',False)
  x=self.rust('mdup',[get('/api/machine-paths')])[0];self.assertEqual(x['status'],200)
  self.assertIn('書き方に誤りがあります',x['body'])


if __name__=='__main__':unittest.main()
