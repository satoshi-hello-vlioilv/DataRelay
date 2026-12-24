"""事前診断 POST /api/validate が、Python（lib/navi_web.py の validate）と Rust（desktop/core の validate.rs）で同じ答えになるか（2.142.0）。

同じ設定の写しを 2 つ作り、片方を Flask の窓口へ、もう片方を Rust の答え口へ同じ問い合わせで流して、答えの全体を比べる。
- RNE の対象: RNE が在る（名前だけ・個別のパス・置き場の外）・出力先が在る／無い／別の基準の物・同時出力（ACCDB を含む／含まない）・ACCDB テンプレートが在る／無い
- 結合の対象: 結合マスタが在る・無い・ファイルが足りない・読めないマスタ
- テキストの対象: 読むファイルが在る・無い・読取マスタが無い・壊れた・列が ACCESS の上限を超える
- 接続情報: 登録済み・symnavim.conf から・どちらも無い（RNE の対象が有る／無い）
- DLL: 設定したDLLが無い・別のところに置いたDLLが有る
- 対象が 1 件も無い
- Python へ回す: クエリの対象・RNE が見つからない（近くを探す）
実行: python -m unittest tests.test_rust_validate -v
"""
import json,os,shutil,sys,unittest

sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import test_rust_save  # noqa: E402
from test_rust_writes import ASK,post  # noqa: E402
from test_rust_config import MAKE,ROOT  # noqa: E402

NOW='2026-11-02T09:05:07.123456'
SQL_LAYOUT='INSERT INTO text_layouts (id,display_order,name,description,encoding,unit,trim,skip_head,skip_tail,skip_blank,header_row,columns_json,sample_path,updated_at,parse_json) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)'
SQL_RECIPE='INSERT INTO join_recipes (id,display_order,name,description,sources_json,joins_json,columns_json,updated_at) VALUES(?,?,?,?,?,?,?,?)'
SQL_QUERY='INSERT INTO m_queries (id,display_order,name,description,code,output_query,updated_at) VALUES(?,?,?,?,?,?,?)'


def layout(lid,name,cols,**k):
 return [SQL_LAYOUT,[lid,0,name,'','utf-8','char','both',0,0,1,0,json.dumps(cols,ensure_ascii=False),'','2026-11-01T00:00:00',json.dumps(k.get('parse') or {})]]


class ValidateParityTest(unittest.TestCase):
 gold_py=True   # 段 9f: 材料の設定の写し・Python の答え・Python が動いたあとの写しを、写し取った物から置く（tests/materials.py）
 setUpClass=classmethod(test_rust_save.SaveParityTest.setUpClass.__func__)
 tearDownClass=classmethod(test_rust_save.SaveParityTest.tearDownClass.__func__)
 env,paths,py,rust,twin=(getattr(test_rust_save.SaveParityTest,k) for k in ('env','paths','py','rust','twin'))

 def case(self,name,jobs,sql=(),cfg=None,saved=False,conf=None,files=(),base_dir=None):
  """見本 name を作って 2 つに写し、同じ問い合わせの答えを返す。→ (Python の答え, Rust の答え)"""
  sh=self.t/name/'share';sh.mkdir(parents=True,exist_ok=True);(sh/'out').mkdir(exist_ok=True)
  for f in ('在庫.RNE','a.csv','b.csv','t.txt','x.accdb'):
   (sh/f).write_bytes(b'x')
  for f in files:(sh/f).write_bytes(b'x')
  (self.t/name/'data'/'rne').mkdir(parents=True,exist_ok=True)   # データの基準の rne（RNE の基本フォルダーの標準の場所の 1 つ）
  if conf is not None:(sh/'symnavim.conf').write_text(conf,encoding='utf-8')
  base={'rne_folder':str(sh),'text_folder':str(sh),'default_output_folder':str(sh/'out'),'accdb_template':str(sh/'x.accdb'),
        'symnavim_conf':str(sh/'symnavim.conf') if conf is not None else '','settings':{'backup_enabled':False},'jobs':jobs}
  base.update(cfg or {})
  self.py(MAKE,name,json.dumps({'cfg':base,'sql':list(sql)},ensure_ascii=False))
  self.twin(name,name+'py',name+'rs')
  if saved:
   for n in (name+'py',name+'rs'):(self.t/n/'s.json').write_text(json.dumps({'server':'s','user':'u','password':'p'}),encoding='utf-8')
  q=[post('/api/validate',{})]
  py=self.py(ASK,name+'py',json.dumps(q),NOW)[0]
  rs=(self.rust(name+'rs',q,base_dir) if base_dir else self.rust(name+'rs',q))[0]
  return py,rs,name

 def same(self,case):
  py,rs,name=case
  mask=lambda body,n:json.loads(body.replace(json.dumps(str(self.t/n))[1:-1],'ENV').replace((self.t/n).as_posix(),'ENV'))   # 写しの道では、Python 側の置き場は / 区切りで戻る（Windows の Rust の答えは \\ 区切り）
  self.assertNotEqual(rs['status'],0,f'Rust が答えなかった: {name}')
  self.assertEqual((rs['status'],mask(rs['body'],name+'rs')),(py['status'],mask(py['body'],name+'py')),name)
  return json.loads(py['body'])

 def labels_full(self,d):return {x['label']:x['detail'] for x in d['checks']}

 def labels(self,d):return {x['label']:(x['level'],x['detail'][:40]) for x in d['checks']}

 def test_rne_jobs(self):
  jobs=[{'id':'r1','name':'名前だけ','rne':'在庫.RNE','output_format':'csv'},
        {'id':'r2','name':'個別','rne':'在庫.RNE','rne_path':'${SH}/在庫.RNE','output_format':'xlsx','extra_formats':['csv','txt'],'output_folder':'${SH}/out'},
        {'id':'r3','name':'出力先無し','rne':'在庫.RNE','output_format':'sqlite3','output_folder':'${SH}/無い'},
        {'id':'r4','name':'ACCDB同時','rne':'在庫.RNE','output_format':'csv','extra_formats':['accdb']}]
  self.t_sh=self.t/'rj'/'share'
  jobs=json.loads(json.dumps(jobs).replace('${SH}',json.dumps(str(self.t/'rj'/'share'))[1:-1]))
  d=self.same(self.case('rj',jobs,saved=True))
  lb=self.labels(d)
  self.assertEqual(lb['名前だけ RNE'][0],'ok');self.assertEqual(lb['出力先無し 出力先'][0],'error')
  self.assertIn('個別 同時出力',lb);self.assertIn('ACCDB空テンプレート',lb);self.assertIn('Navigator API DLL',lb)
  self.assertFalse(d['ok'])

 def test_accdb_template_missing_and_no_login(self):
  jobs=[{'id':'r1','name':'ACCDB','rne':'在庫.RNE','output_format':'accdb'}]
  d=self.same(self.case('am',jobs,cfg={'accdb_template':'${SH}/無い.accdb'.replace('${SH}',str(self.t/'am'/'share'))}))
  self.assertEqual(self.labels(d)['ACCDB空テンプレート'][0],'error')
  self.assertEqual(self.labels(d)['Navigator の接続情報'][0],'error')

 def test_login_states(self):
  rne=[{'id':'r1','name':'RNE','rne':'在庫.RNE'}]
  txt=[{'id':'t1','name':'テキスト','source':'text','text_path':'t.txt','layout_id':'L1'}]
  lay=layout('L1','読取',[{'name':'a','start':1,'length':3}])
  conf='[Default]\nSymNaviServer = srv\nSymNaviUSERID = 利用者\nSymNaviPASSWD = 秘密\n'
  for name,jobs,kw in (('lg1',rne,{'conf':conf}),('lg2',txt,{}),('lg3',rne,{'conf':'[X]\nSymNaviServer=s\n'}),('lg4',rne,{'saved':True,'conf':conf})):
   d=self.same(self.case(name,jobs,sql=[lay],**kw))
   self.assertIn('Navigator の接続情報',self.labels(d))
  self.assertEqual(self.labels(self.same(self.case('lg5',rne,sql=[lay],conf=conf)))['Navigator の接続情報'][0],'warning')

 def test_join_jobs(self):
  ok=[SQL_RECIPE,['R1',0,'結合','',json.dumps([{'path':'a.csv'},{'path':'b.csv'}]),json.dumps([{'type':'LEFT','keys':[{'left':'k','right':'k'}]}]),'[]','t']]
  miss=[SQL_RECIPE,['R2',1,'足りない','',json.dumps([{'path':'a.csv'},{'path':'無い1.csv'},{'path':'無い2.csv'},{'path':'無い3.csv'},{'path':'無い4.csv'}]),
                    json.dumps([{'type':'LEFT','keys':[{'left':'k','right':'k'}]}]),'[]','t']]
  bad=[SQL_RECIPE,['R3',2,'','',json.dumps([{'path':'a.csv'}]),'[]','[]','t']]
  jobs=[{'id':'j1','name':'結合OK','source':'join','recipe_id':'R1'},{'id':'j2','name':'足りない','source':'join','recipe_id':'R2'},
        {'id':'j3','name':'壊れた','source':'join','recipe_id':'R3'},{'id':'j4','name':'無い','source':'join','recipe_id':'無い'},
        {'id':'j5','name':'選んでない','source':'join','recipe_id':'  '}]
  d=self.same(self.case('jn',jobs,sql=[ok,miss,bad]))
  lb=self.labels(d)
  self.assertEqual(lb['結合OK 結合マスタ'][0],'ok');self.assertEqual(lb['足りない 結合マスタ'][0],'error')
  self.assertIn('見つからないファイル',next(x['detail'] for x in d['checks'] if x['label']=='足りない 結合マスタ'))

 def test_text_jobs(self):
  many=[{'name':f'c{i}','start':i+1,'length':1} for i in range(256)]
  jobs=[{'id':'t1','name':'テキストOK','source':'text','text_path':'t.txt','layout_id':'L1'},
        {'id':'t2','name':'ファイル無し','source':'text','text_path':'無い.txt','layout_id':'L1'},
        {'id':'t3','name':'マスタ無し','source':'text','text_path':'t.txt','layout_id':'L9'},
        {'id':'t4','name':'壊れたマスタ','source':'text','text_path':'t.txt','layout_id':'L2'},
        {'id':'t5','name':'列が多い','source':'text','text_path':'t.txt','layout_id':'L3','output_format':'accdb','extra_formats':['csv']},
        {'id':'t6','name':'区切り','source':'text','text_path':'.\\t.txt','layout_id':'L4','output_format':'sqlite3'}]
  sql=[layout('L1','読取',[{'name':'a','start':1,'length':3},{'name':'b','start':4,'length':2}]),layout('L2','',[{'name':'a','start':1,'length':0}]),
       layout('L3','多い',many),layout('L4','区切り',[{'name':'x'},{'name':'y','field':3}],parse={'mode':'delimited','delimiter':'comma'})]
  d=self.same(self.case('tx',jobs,sql=sql))
  lb=self.labels(d)
  self.assertEqual(lb['テキストOK 読取ファイル'][0],'ok');self.assertEqual(lb['ファイル無し 読取ファイル'][0],'error')
  self.assertEqual(lb['壊れたマスタ 読取マスタ'][0],'error');self.assertTrue(any('列数（ACCESS）' in k for k in lb))

 def test_dll_and_empty(self):
  d=self.same(self.case('em',[],cfg={'navigator_api_dll':'C:\\no\\SymNaviA.dll','rne_folder':'.\\nothing'}))
  self.assertEqual(self.labels(d)['RNE参照構成'][0],'ok')
  jobs=[{'id':'r1','name':'RNE','rne':'在庫.RNE'}]
  self.same(self.case('d2',jobs,files=['SymNaviA.dll'],cfg={'navigator_api_dll':'${SH}/SymNaviA.dll'.replace('${SH}',str(self.t/'d2'/'share'))}))
  jobs3=[{'id':'r1','name':'RNE','rne':'在庫.RNE','rne_path':str(self.t/'d3'/'share'/'在庫.RNE')}]
  self.same(self.case('d3',jobs3,cfg={'navigator_api_search_roots':[str(self.t/'d3'/'share')],'rne_folder':'.\\nothing'}))
  # PE ヘッダーを持つ DLL（このプロセスと同じ bit・違う bit）
  pe=lambda m:b'MZ'+b'\0'*0x3a+(0x40).to_bytes(4,'little')+b'PE\0\0'+m.to_bytes(2,'little')+b'\0'*20
  for name,mach in (('d4',0x8664),('d5',0x14c)):
   sh=self.t/name/'share';sh.mkdir(parents=True,exist_ok=True);(sh/'SymNaviA.dll').write_bytes(pe(mach))
   d=self.same(self.case(name,jobs,cfg={'navigator_api_dll':str(sh/'SymNaviA.dll')}))
   self.assertEqual(str(sh) in self.labels_full(d)['Navigator API DLL'],mach==0x8664)   # 合わない bit の DLL は選ばれず、別の候補へ回る


 def test_column_limit_edge_and_other_base(self):
  exact=[{'name':f'c{i}','start':i+1,'length':1} for i in range(255)]
  jobs=[{'id':'t1','name':'ちょうど','source':'text','text_path':'.\\CLAUDE.md','layout_id':'L1','output_format':'accdb','output_folder':'.\\tests'}]
  d=self.same(self.case('ed',jobs,sql=[layout('L1','255列',exact)]))
  lb=self.labels(d)
  self.assertFalse(any('列数' in k for k in lb),'ちょうど上限の列数は断らない')
  # 別の基準（アプリの場所）の物を使っているときは注意（warning）になる
  self.assertEqual(lb['ちょうど 読取ファイル'][0],'warning');self.assertEqual(lb['ちょうど 出力先'][0],'warning')
  # RNE の基本フォルダーが、標準の場所と同じ（重ねて数えない）
  d=self.same(self.case('dd',[{'id':'r1','name':'RNE','rne':'在庫.RNE','rne_path':str(self.t/'dd'/'share'/'在庫.RNE')}],cfg={'rne_folder':'.\\rne'}))
  self.assertEqual(next(x['detail'] for x in d['checks'] if x['label']=='RNE参照構成').count(' / '),0)

 def test_query_jobs(self):
  """クエリの対象: 式が読めるか・出すクエリが決まるか・式に書いた場所が在るか。"""
  sh=self.t/'qy'/'share';f=lambda n:str(sh/n)
  Q=lambda i,name,code,out='':[SQL_QUERY,[i,0,name,'',code,out,'2026-11-01T00:00:00']]
  ok=f'// 元\nlet a = Csv.Document(File.Contents("{f("a.csv")}")), b = Folder.Files("{f("out")}") in a\n// 結果\nlet c = 元 in c'
  sql=[Q('Q1','読める',ok,'結果'),Q('Q2','場所なし',f'let a = File.Contents("{f("無い.xlsx")}"), b = Folder.Files("{f("無いフォルダー")}"), c = Folder.Contents("{f("out")}"), d = File.Contents("相対の無い.csv"), e = File.Contents("{f("4つ目.csv")}") in a'),
       Q('Q3','壊れた','let a = (1 in a'),Q('Q4','出す物なし','let a = 1 in a','無い'),Q('Q5','','let a=1 in a'),Q('Q6','空','')]
  jobs=[{'id':f'q{i}','name':f'対象{i}','source':'mquery','query_id':q,**k} for i,(q,k) in enumerate([('Q1',{}),('Q2',{}),('Q3',{}),('Q4',{}),('Q5',{}),('Q6',{}),('無い',{}),('',{}),('Q1',{'query_out':'元'}),('Q1',{'query_out':'どこ'})])]
  d=self.same(self.case('qy',jobs,sql=sql));lb=self.labels_full(d)
  self.assertEqual(lb['対象0 クエリ'],'読める / 出すクエリ 結果 / 読む場所 2か所');self.assertIn('見つからない場所: ',lb['対象1 クエリ']);self.assertIn('出すクエリ 元',lb['対象8 クエリ'])
  self.assertEqual([x['ok'] for x in d['checks'] if x['label'].endswith(' クエリ')],[True,False,False,False,False,False,False,False,True,False])

 def test_missing_rne_with_candidates(self):
  """見つからない RNE には、探した場所と、近くで見つけた同じ名前のファイルを添える。"""
  from pathlib import Path
  p=self.t/'msbase'/'data'/'奥'/'もう1段';p.mkdir(parents=True);(p/'近くの見本9.RNE').write_bytes(b'x')
  jobs=[{'id':'r1','name':'どこにも無い','rne':'どこにも無い見本9.RNE'},{'id':'r2','name':'近くにある','rne':'近くの見本9.RNE'},{'id':'r3','name':'在る','rne':'在庫.RNE'}]
  # アプリの場所は、試験の中の小さな写しにする。近くを探すのは 3 秒までで、アプリの 2 つ上まで歩くので、
  # この作業フォルダーのままだと、隣に物が多い PC では、試験の物に着く前に時間が切れる（2.241.0 の確かめで起きた）
  app=self.t/'near'/'1段'/'app'
  for d in ('lib','templates'):shutil.copytree(ROOT/d,app/d,ignore=shutil.ignore_patterns('__pycache__'))
  _py,rs,name=self.case('msbase',jobs,base_dir=app);self.assertEqual(rs['status'],200)
  x={v['label']:v for v in json.loads(rs['body'])['checks']}
  self.assertEqual([(x[k+' RNE']['ok'],x[k+' RNE']['needs_reselect']) for k in ('どこにも無い','近くにある','在る')],[(False,True),(False,False),(True,False)])
  self.assertTrue([c for c in x['近くにある RNE']['candidates'] if Path(c).name=='近くの見本9.RNE' and 'もう1段' in c],x['近くにある RNE'])
  self.assertIn('RNE',x['どこにも無い RNE']['detail'])


if __name__=='__main__':unittest.main()
