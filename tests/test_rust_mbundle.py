"""登録内容の持ち出し（GET /api/bundle/info・GET /api/bundle/export。desktop/core/src/bundle.rs・段 6-42）が、Python（navi_bundle・navi_web）と同じか。

同じ問い合わせを Python（Flask の試験用の窓口）と Rust の答え口へ送る。ZIP は、中の名前と、JSON として読んだ中身を比べる
（書いた日時と ZIP の中の時刻は、実行した時刻なので比べない）。持ち出す部分の選び方・対象の絞り込み・
予定の整え方（種類・時刻・曜日・月の日・日付・間隔）・読取マスタ・結合マスタ・クエリの結び直しの名前・ファイル名・書き出せないときの誤りを比べる。
持ち込み（POST /api/bundle/import）は、同じ手順を Python と Rust の別々の写しへ流し、答えと写しの中身（id は出てきた順の印へ）を比べる。
ZIP に作れない形・JSON として読めない文・multipart のような Rust が決められない形は、Rust は書かずに Python へ回す。
実行: python -m unittest tests.test_rust_mbundle -v
"""
import base64,hashlib,io,json,os,re,sys,unittest,zipfile
from urllib.parse import unquote

sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import golden,materials  # noqa: E402
import test_rust_save,test_rust_writes  # noqa: E402
from test_rust_save import MAKE,full_cfg,layout_sql  # noqa: E402
from test_rust_writes import ASK,NOW,Masker,dump,post  # noqa: E402
from test_rust_writes import LAYOUT,DELIM,BAD_LAYOUT,RECIPE,BAD_RECIPE  # noqa: E402

# ZIP は文字でない本文なので、base64 と Content-Disposition も返す窓口にする
ASK_BIN=ASK.replace("out.append({'status':r.status_code,'body':r.get_data(as_text=True)})",
                    "out.append({'status':r.status_code,'body':r.get_data().decode('utf-8','replace'),'body_b64':__import__('base64').b64encode(r.get_data()).decode(),'cd':r.headers.get('Content-Disposition','')})")
assert ASK_BIN!=ASK


def get(path):return {'method':'GET','path':path}


def rules():
 return [{'type':'daily','time':'6:05','name':'毎日'},{'type':'weekdays','weekdays':[1,'3','x',9,-1,'6',1.5,None,'-2'],'time':'23:59'},{'type':'weekdays','weekdays':[]},
         {'type':'weekdays','weekdays':'135'},{'type':'monthly','month_days':[1,15,'31',32,0,-1,'-1',-2,'x'],'time':'00:00'},{'type':'monthly'},
         {'type':'specific_dates','dates':['2026-12-24','2026/12/25','2026-1-1','x','2026-12-31T10:00',None,5],'time':'24:00'},{'type':'specific_dates','dates':'2026-12-24'},
         {'type':'interval','interval_minutes':'30','time':'12:30'},{'type':'interval','interval_minutes':0},{'type':'interval','interval_minutes':'x'},{'type':'interval','interval_minutes':-5},{'type':'interval','interval_minutes':[1]},
         {'type':'interval'},{'type':'bad','time':'9:7'},{'type':'daily','time':'7:00','name':'','enabled':None},{'enabled':False,'name':'x'*100},{'enabled':0,'type':'daily','time':'12:60'},{},
         {'type':'daily','time':'06:00\n'},{'type':'daily','time':' 6:00'},{'type':'interval','interval_minutes':True},{'type':'interval','interval_minutes':2.9}]


def zip_as_text(stdin):
 """頼みの中の zip（base64）を、中の名前と中身の並びに直す（zip の中の時刻は流すたびに変わるので、鍵には中身を入れる）。"""
 if 'body_b64' not in stdin:return stdin
 v=json.loads(stdin)
 for q in v:
  if base64.b64decode(q.get('body_b64') or '')[:2]==b'PK':
   try:z=zipfile.ZipFile(io.BytesIO(base64.b64decode(q['body_b64'])))
   except zipfile.BadZipFile:continue
   q['body_b64']=[[i.filename,hashlib.sha256(z.read(i)).hexdigest()] for i in z.infolist()]
 return json.dumps(v,ensure_ascii=False)


def calm_part(name,raw):
 """書き出した日時（比べるときも伏せる）を決めた値に、アプリの版を <V> にする（版を上げても写しが古くならない。比べる側は norm）。"""
 at=r'書き出した日時: .*' if name=='README.txt' else r'"exported_at": "[^"]*"'
 return re.sub(at,lambda m:m.group(0)[:m.group(0).index(': ')+2]+('2026-01-01' if name=='README.txt' else '"2026-01-01T00:00:00"'),raw.decode('utf-8')).replace(golden.app_version(),'<V>').encode('utf-8')


def calm_export(out):
 """持ち出しの zip の答えを、中の時刻を決めた値にして写す（比べるのは中の名前と中身）。zip のときの body（読めない字の並び）は空にする。"""
 for r in out:
  if isinstance(r,dict) and base64.b64decode(r.get('body_b64') or '')[:2]==b'PK':r.update(body_b64=materials.calm_zip(r['body_b64'],calm_part),body='')
 return out


class MBundleParityTest(unittest.TestCase):
 maxDiff=None
 gold_calm=staticmethod(calm_export)
 gold_stdin=staticmethod(zip_as_text)
 gold_py=True   # 段 9l: 材料の設定の写し・Python の答えを、写し取った答えで比べる（tests/materials.py）
 setUpClass=classmethod(test_rust_save.SaveParityTest.setUpClass.__func__)
 tearDownClass=classmethod(test_rust_save.SaveParityTest.tearDownClass.__func__)
 env,paths,py,rust,twin=(getattr(test_rust_save.SaveParityTest,k) for k in ('env','paths','py','rust','twin'))
 exe=property(lambda self:test_rust_save.SaveParityTest.exe)
 rust_q=test_rust_writes.WritesParityTest.rust_q
 t=property(lambda self:test_rust_save.SaveParityTest.t)

 def make(self,name,cfg_edit=None):
  cfg=full_cfg('')
  cfg['jobs'][4]['post']={'enabled':True,'mode':'query','query_id':'Q3'}
  cfg['jobs'][4]['schedules']=[dict(r) if isinstance(r,dict) else r for r in rules()]
  cfg['jobs'][1]['name']='名前/に:使えない字*?'
  cfg['jobs'][2]['variants']={'enabled':True,'item':'x','values':['a']}
  cfg['jobs'][3]['viewer']={'a':1};cfg['jobs'][3]['group']='グループ'
  if cfg_edit:cfg_edit(cfg)
  ins='INSERT INTO m_queries (id,display_order,name,description,code,output_query,updated_at) VALUES(?,?,?,?,?,?,?)'
  self.py(MAKE,name,json.dumps({'cfg':cfg,'sql':layout_sql()+[[ins,['Q2',1,'使わない','','let a=1 in a','','t']],[ins,['Q3',2,'後処理','','let a=1 in a','','t']]]},ensure_ascii=False))

 def both(self,tag,reqs,cfg_edit=None):
  self.make(tag,cfg_edit);self.twin(tag,tag+'py',tag+'rs')
  py=self.py(ASK_BIN,tag+'py',json.dumps(reqs,ensure_ascii=False),NOW)
  rs=self.rust_q(tag+'rs',reqs)
  return py,rs

 @staticmethod
 def norm(r):
  """答えを、比べられる形に。ZIP は中の名前と中身（日時は伏せる）。"""
  if 'zip' not in (r.get('cd') or r.get('headers') and str(r.get('headers')) or '') and not (r.get('body_b64') and base64.b64decode(r['body_b64'])[:2]==b'PK'):
   return (r['status'],json.loads(r['body']))
  z=zipfile.ZipFile(io.BytesIO(base64.b64decode(r['body_b64'])))
  assert z.testzip() is None
  out={}
  for n in z.namelist():
   raw=z.read(n).decode('utf-8').replace(golden.app_version(),'<V>')   # いまの版だけを直すので、違う版を書けば割れる
   if n=='README.txt':raw=re.sub(r'書き出した日時: .*','書き出した日時: X',raw)
   else:
    d=json.loads(raw)
    if isinstance(d,dict) and 'exported_at' in d:d['exported_at']='X'
    raw=d
   out[n]=raw
  return (r['status'],out)

 @staticmethod
 def filename(r):
  cd=r.get('cd')
  if cd is None:
   cd=dict(map(tuple,r['headers'])).get('Content-Disposition','')
  m=re.search(r"filename\*=UTF-8''([^;]+)",cd)
  return unquote(m.group(1)) if m else (re.search(r'filename="?([^";]+)',cd) or [None,''])[1]

 def compare(self,py,rs,reqs):
  used=0
  for q,p,x in zip(reqs,py,rs):
   if x['status']==0:continue
   self.assertEqual(self.norm(x),self.norm(p),q['path'])
   if p['status']==200 and q['path'].startswith('/api/bundle/export'):
    a=re.sub(r'\d{8}_\d{6}','S',self.filename(x));b=re.sub(r'\d{8}_\d{6}','S',self.filename(p));self.assertEqual(a,b,q['path'])
   used+=1
  return used

 def test_info_and_export(self):
  reqs=[get('/api/bundle/info')]
  for parts in (None,'','all','jobs','schedules','layouts','recipes','queries','jobs,schedules','schedules,jobs','queries,all','bad','jobs,bad',' jobs , queries ','JOBS'):
   reqs.append(get('/api/bundle/export'+('' if parts is None else f'?parts={parts}')))
  for ids in ('j1','j1,j2','j2','j3','j4','j5','nope','','j1,nope',' j1 , ','j1,j2,j3,j4,j5'):
   reqs.append(get(f'/api/bundle/export?job_ids={ids}'))
   reqs.append(get(f'/api/bundle/export?parts=jobs,schedules&job_ids={ids}'))
   reqs.append(get(f'/api/bundle/export?parts=layouts,recipes,queries&job_ids={ids}'))
  py,rs=self.both('mbu',reqs)
  used=self.compare(py,rs,reqs)
  self.assertGreater(used,len(reqs)*0.85,f'{used}/{len(reqs)}')
  by=[json.loads(p['body']) if p['status']!=200 or not p.get('body_b64') or base64.b64decode(p['body_b64'])[:2]!=b'PK' else None for p in py]
  self.assertEqual(by[0]['counts']['jobs'],5);self.assertGreater(by[0]['counts']['schedules'],10)
  self.assertTrue(any(p['status']==400 for p in py));self.assertTrue(any(p['status']==404 for p in py))
  z=zipfile.ZipFile(io.BytesIO(base64.b64decode(py[1]['body_b64'])))
  self.assertEqual(z.namelist(),['manifest.json','README.txt','jobs.json','schedules.json','text-layouts.json','join-recipes.json','m-queries.json'])

 def test_names_in_the_zip_can_be_read_back(self):
  """Rust が作った ZIP を Python の zipfile が読め、CRC が合うこと。"""
  reqs=[get('/api/bundle/export')]
  py,rs=self.both('mbz',reqs)
  self.assertNotEqual(rs[0]['status'],0)
  z=zipfile.ZipFile(io.BytesIO(base64.b64decode(rs[0]['body_b64'])))
  self.assertIsNone(z.testzip())
  self.assertEqual(z.namelist(),['manifest.json','README.txt','jobs.json','schedules.json','text-layouts.json','join-recipes.json','m-queries.json'])
  m=json.loads(z.read('manifest.json'))
  self.assertEqual(m['counts']['jobs'],5);self.assertEqual([x['part'] for x in m['parts']],['jobs','schedules','layouts','recipes','queries'])
  self.assertTrue(rs[0]['headers'] and ('Cache-Control','no-store') in [tuple(h) for h in rs[0]['headers']])


JOBS,SCH,LAY,REC,QRY='datarelay-jobs','datarelay-schedules','symfonavi-text-layouts','symfonavi-join-recipes','datarelay-m-queries'


def fixed_info(name):
 """時刻と作った OS を決めた、zip の要素の札（流すたび・OS ごとにバイトが変わらないように）。"""
 i=zipfile.ZipInfo(name,(2026,1,1,0,0,0));i.create_system=3;i.compress_type=zipfile.ZIP_DEFLATED;i.external_attr=0o600<<16;return i


def zip_of(files):
 b=io.BytesIO()
 with zipfile.ZipFile(b,'w',zipfile.ZIP_DEFLATED) as z:
  for n,v in files.items():z.writestr(fixed_info(n),v if isinstance(v,(str,bytes)) else json.dumps(v,ensure_ascii=False))
 return b.getvalue()


def imp(blob,q='',**k):
 t=dict({'type':'application/octet-stream'},**k)
 if isinstance(blob,bytes):return {'method':'POST','path':'/api/bundle/import'+q,'body_b64':base64.b64encode(blob).decode(),**t}
 return post('/api/bundle/import'+q,blob if isinstance(blob,str) else json.dumps(blob,ensure_ascii=False),**t)


def job(**k):return dict({'name':'新規','source':'text','text_path':'a.txt','output_file':'o.csv'},**k)


def J(items):return {'kind':JOBS,'version':1,'jobs':items}
def S(items):return {'kind':SCH,'jobs':items}
def L(items):return {'kind':LAY,'layouts':items}
def R(items):return {'kind':REC,'recipes':items}
def Q(items):return {'kind':QRY,'queries':items}


def q(**k):return dict({'name':'月次','code':'let a = 1 in a'},**k)


JOB_ITEMS=[job(id='X',schedules=[{'type':'daily'}],layout_name='固定',mquery_name='クエリ',recipe_name='無い結合',post={'enabled':True,'mode':'query','query_name':'後処理'}),
           job(name='値ごと',source='rne',rne='x.rne',layout_name='存在しない',post={'query_name':'無いクエリ'}),
           job(name='型だけ',source='join',output_file='j.csv',recipe_name='結合',extra='余計'),
           {'name':'','source':'rne'},job(name='種類違い',source='zzz'),job(name='RNE無し',source='rne'),job(name='RNE名',source='rne',rne_path=' p.rne '),
           job(name='テキスト無し',text_path=' '),job(name='出力無し',output_file=''),5,None,[1],'x',
           job(name='入力既定',source='',rne='r.rne'),{'name':'入力既定2','source':'','rne':'r.rne','output_file':'o.csv'},{'name':'入力なし','output_file':'o.csv'},job(name='数の指定',layout_name=7,mquery_name=['a'],recipe_name={'k':1})]
SCHED_ITEMS=[{'job_name':'日次 仕掛','schedules':[{'type':'weekdays','weekdays':[1,2],'time':'7:30'},{'type':'weekdays'},{'type':'bad'},{'type':'specific_dates'},{}]},
             {'job_name':' 値ごと ','schedules':[{'type':'daily'}]},{'job_name':'無い対象','schedules':[{'type':'daily'}]},{'job_name':'','schedules':[{}]},
             {'job_name':'型だけ','schedules':[]},{'job_name':'型だけ'},{'job_name':'空だけ','schedules':[{'type':'weekdays'}]},5,None,
             {'job_name':'ずらしが大きすぎる','schedules':[{'type':'interval','interval_minutes':'15','name':'x'*90},{'type':'monthly','month_days':[31,'-1',40]}]}]
LAYOUT_ITEMS=[dict(LAYOUT,name='固定'),BAD_LAYOUT,dict(DELIM,name='新しい区切り'),dict(DELIM,name='新しい区切り 2',id='X'),None,{}]
RECIPE_ITEMS=[dict(RECIPE,name='結合'),BAD_RECIPE,dict(RECIPE,name='新しい結合',id='Z')]
QUERY_ITEMS=[q(name='新しい',description='d'),q(name='使わない',code='let z = 9 in z'),q(name='壊れた',code='let (1'),q(name=''),{},None]


def full(**k):
 return dict({'manifest.json':{'kind':'datarelay-bundle','version':1,'exported_at':'2026-11-01T00:00:00','app_version':'2.9.0','parts':[]},
              'README.txt':'読まない','jobs.json':J(JOB_ITEMS),'schedules.json':S(SCHED_ITEMS),'text-layouts.json':L(LAYOUT_ITEMS),
              'join-recipes.json':R(RECIPE_ITEMS),'m-queries.json':Q(QUERY_ITEMS)},**k)


def stable(d):
 """写しの中身を、新しく振った id の大小（実行ごとに違う）に頼らない並びへ。予定は「対象の登録順 → 予定の順」に並べ直す。"""
 at={j['id']:i for i,j in enumerate(d['jobs'])}
 d=dict(d);d['schedules']=sorted(d['schedules'],key=lambda x:(at.get(x['job_id'],-1),x['display_order'],str(x['name'])))
 return d


class MBundleImportTest(unittest.TestCase):
 maxDiff=None
 gold_calm=staticmethod(calm_export)
 gold_stdin=staticmethod(zip_as_text)
 gold_py=True   # 段 9l: 材料の設定の写し・Python の答えを、写し取った答えで比べる（tests/materials.py）
 setUpClass=classmethod(test_rust_save.SaveParityTest.setUpClass.__func__)
 tearDownClass=classmethod(test_rust_save.SaveParityTest.tearDownClass.__func__)
 env,paths,py,rust,twin=(getattr(test_rust_save.SaveParityTest,k) for k in ('env','paths','py','rust','twin'))
 exe=property(lambda self:test_rust_save.SaveParityTest.exe)
 rust_q=test_rust_writes.WritesParityTest.rust_q
 make=MBundleParityTest.make

 def compare(self,tag,reqs,cfg_edit=None,answered=True):
  """同じ手順を Python と Rust の別々の写しへ流して、答えと写しの中身を比べる。→ (Python の答えの並び, 写し)。"""
  self.make(tag+'b',cfg_edit);self.twin(tag+'b',tag+'py',tag+'rs')
  py=self.py(ASK,tag+'py',json.dumps(reqs,ensure_ascii=False),NOW)
  rs=self.rust_q(tag+'rs',reqs)
  mp,mr=Masker(),Masker()
  for r,p,x in zip(reqs,py,rs):
   what=f'{r["method"]} {r["path"]} {r.get("body","")[:100]}'
   if answered:self.assertNotEqual(x['status'],0,f'Rust が答えなかった: {what}')
   self.assertEqual((x['status'],mr(json.loads(x['body']))),(p['status'],mp(json.loads(p['body']))),what)
  a,b=mp(stable(dump(self.paths(tag+'py')[0]))),mr(stable(dump(self.paths(tag+'rs')[0])))
  for k in a:self.assertEqual(a[k],b[k],f'写しの {k} が違う')
  for n,m in ((tag+'py',mp),(tag+'rs',mr)):
   local,master=self.paths(n)
   self.assertEqual(m(stable(dump(master))),m(stable(dump(local))),f'{n}: マスターが写しと同じでない')
  return py,a

 def test_preview_tells_what_changes_and_writes_nothing(self):
  """取り込む前の下見（preview=1。2.234.0）。足す物・置き換える物・出力先の変わる対象・動き出す予定の数を返し、何も書かない。"""
  self.make('mpv');before=dump(self.paths('mpv')[0])
  blob=zip_of({'jobs.json':J([job(name='日次 仕掛',output_folder='D:\\よそ'),job(name='新しい対象',output_folder='D:\\よそ'),job(name='共通へ出す')]),
               'schedules.json':S([{'job_name':'新しい対象','schedules':[{'type':'daily','time':'07:00'},{'type':'daily','time':'08:00','enabled':False}]},{'job_name':'無い対象','schedules':[{'type':'daily'}]}]),
               'm-queries.json':Q([q(name='後処理'),q(name='新しいクエリ')])})
  see,=[json.loads(x['body']) for x in self.rust_q('mpv',[imp(blob,'?preview=1')])]
  self.assertEqual((see['ok'],see['preview'],see['rules']),(True,True,1),'止めてある予定は数えない')
  r=see['result']
  self.assertEqual((r['jobs']['replaced'],r['jobs']['added']),(['日次 仕掛'],['新しい対象','共通へ出す']))
  self.assertEqual((r['queries']['replaced'],r['queries']['added']),(['後処理'],['新しいクエリ']))
  self.assertEqual(r['schedules']['replaced'],['新しい対象']);self.assertIn('無い対象',r['schedules']['skipped'][0])
  self.assertEqual([(o['name'],o['to']) for o in see['outputs']],[('日次 仕掛','D:\\よそ'),('新しい対象','D:\\よそ')],'共通の出力先へ出す新しい対象は、並べない')
  self.assertIsNone(see['outputs'][1]['from']);self.assertIsNotNone(see['outputs'][0]['from'])
  self.assertEqual(dump(self.paths('mpv')[0]),before,'下見では書かない')
  bad,=self.rust_q('mpv',[imp(b'xx','?preview=1')]);self.assertEqual(bad['status'],400,'読めない物は、下見の時点で断る')
  done,=[json.loads(x['body']) for x in self.rust_q('mpv',[imp(blob)])]
  self.assertEqual({k:[v['added'],v['replaced']] for k,v in done['result'].items()},{k:[v['added'],v['replaced']] for k,v in r.items()},'下見で言ったとおりに入る')

 def test_full_bundle(self):
  reqs=[imp(zip_of(full())),
        imp(zip_of(full()),q='?parts=jobs'),imp(zip_of(full()),q='?parts=schedules,jobs'),imp(zip_of(full()),q='?parts=queries,layouts,recipes'),
        imp(zip_of(full()),q='?parts=bad'),imp(zip_of(full()),q='?parts='),imp(zip_of(full()),q='?parts=all')]
  py,state=self.compare('mf',reqs)
  b=[json.loads(p['body']) for p in py]
  self.assertEqual(b[0]['parts'],['jobs','schedules','layouts','recipes','queries'])
  self.assertTrue(b[0]['ok']);self.assertEqual(b[4]['ok'],False)
  r=b[0]['result']
  self.assertIn('新規',r['jobs']['added']);self.assertEqual(sorted(r['jobs']['replaced']),['値ごと','型だけ'])
  self.assertGreater(len(r['jobs']['skipped']),6);self.assertIn('日次 仕掛',r['schedules']['replaced'])
  self.assertTrue(r['schedules']['skipped']);self.assertTrue(b[0]['notes']);self.assertTrue(b[0]['summary'])
  self.assertEqual(b[0]['exported_at'],'2026-11-01T00:00:00');self.assertEqual(b[0]['app_version'],'2.9.0')

 def test_single_json_parts(self):
  reqs=[imp(J(JOB_ITEMS)),imp(S(SCHED_ITEMS)),imp(L(LAYOUT_ITEMS)),imp(R(RECIPE_ITEMS)),imp(Q(QUERY_ITEMS)),
        imp('\ufeff'+json.dumps(Q([q(name='BOM 付き')]),ensure_ascii=False)),
        imp(J(JOB_ITEMS),q='?parts=queries'),imp(Q(QUERY_ITEMS),q='?parts=queries,jobs'),
        imp({'kind':JOBS,'jobs':[]}),imp({'kind':JOBS}),imp({'kind':SCH,'jobs':[]}),imp({'kind':SCH,'jobs':[{'job_name':'x','schedules':[{'type':'bad2'}]}]}),
        imp({'kind':LAY,'layouts':[]}),imp({'kind':REC}),imp({'kind':QRY,'queries':None}),
        imp({'kind':'other'}),imp({}),imp([]),imp('[]'),imp('5'),imp('null'),imp({'kind':None}),imp({'kind':5}),imp(''),
        imp({'kind':JOBS,'jobs':'abc'}),imp({'kind':SCH,'jobs':'ab'}),imp({'kind':JOBS,'jobs':0}),
        imp(J([job(name='重なる'),job(name='重なる',output_file='b.csv')])),
        imp(S([{'job_name':'重なる','schedules':[{'type':'daily'}]},{'job_name':'重なる','schedules':[{'type':'daily','name':'二つ目'}]}])),
        imp(J([job(name='重なる',output_file='c.csv')]))]
  py,state=self.compare('ms',reqs)
  st=[p['status'] for p in py]
  self.assertEqual(st[:7],[200]*5+[200,400]);self.assertIn(400,st)

 def test_duplicate_names(self):
  """同じ名前の対象が複数あるとき、名前で引くたびに先頭を選ばず、登録順に 1 件ずつ当てる。"""
  def dup(cfg):cfg['jobs'][4]['name']=cfg['jobs'][3]['name']=cfg['jobs'][1]['name']
  name='名前/に:使えない字*?'
  reqs=[imp(J([job(name=name,output_file='1.csv'),job(name=name,output_file='2.csv'),job(name=name,output_file='3.csv'),job(name=name,output_file='4.csv')])),
        imp(S([{'job_name':name,'schedules':[{'type':'daily','name':'一'}]},{'job_name':name,'schedules':[{'type':'daily','name':'二'}]},
               {'job_name':name,'schedules':[{'type':'daily','name':'三'}]},{'job_name':name,'schedules':[{'type':'daily','name':'四'}]},
               {'job_name':name,'schedules':[{'type':'daily','name':'五'}]}])),
        imp(J([job(name='日次 仕掛',output_file='x.csv')]))]
  py,state=self.compare('md',reqs,dup)
  b=[json.loads(p['body']) for p in py]
  self.assertTrue(any('同じ名前の対象が複数あります' in n for n in b[0]['notes']))

 def test_limits_and_many_duplicates(self):
  """件数の上限（対象は 2000 件・1 つの対象の予定は 200 件まで）と、同じ名前が多いときの覚書（名前順に先頭の 5 つ）。"""
  def many(cfg):
   for n in ('g','e','d','c','b','a','f'):
    for k in (1,2):cfg['jobs'].append(dict(cfg['jobs'][2],id=f'{n}{k}',name=f'重{n}'))
  reqs=[imp(J([job(name=f'限{i:04d}',output_file=f'{i}.csv') for i in range(2001)])),
        imp(S([{'job_name':'日次 仕掛','schedules':[{'type':'daily','name':f'r{i}'} for i in range(201)]}])),
        imp(J([job(name='重a',output_file='z.csv'),job(name=' ',output_file='q.csv'),job(name='\u3000',output_file='q.csv'),job(name='空白だけ\t',source='rne',rne='\u3000')]))]
  py,state=self.compare('ml',reqs,many)
  b=[json.loads(p['body']) for p in py]
  self.assertEqual(len(b[0]['result']['jobs']['added']),2000)
  jid=[j['id'] for j in state['jobs'] if j['name']=='日次 仕掛'][0]
  self.assertEqual(len([x for x in state['schedules'] if x['job_id']==jid]),200)
  note=[n for n in b[0]['notes'] if '同じ名前' in n][0]
  self.assertEqual(note.count('・'),4)

 def test_zip_shapes(self):
  m={'kind':'datarelay-bundle'}
  reqs=[imp(zip_of({'jobs.json':J([job()])})),                                   # 覚書なし
        imp(zip_of({'manifest.json':m})),                                       # 部品なし
        imp(zip_of({'manifest.json':{'kind':'other'},'jobs.json':J([job()])})),
        imp(zip_of({'manifest.json':{'kind':5},'jobs.json':J([job()])})),
        imp(zip_of({'manifest.json':{'kind':''},'jobs.json':J([job(name='空の印')])})),
        imp(zip_of({'manifest.json':[1],'jobs.json':J([job(name='覚書が並び')])})),
        imp(zip_of({'manifest.json':'"x"','jobs.json':J([job(name='覚書が文')])})),
        imp(zip_of({'manifest.json':m,'jobs.json':S([]),'schedules.json':J([])})),     # 部品の印が違う
        imp(zip_of({'manifest.json':m,'jobs.json':[1],'schedules.json':'5','m-queries.json':'null'})),
        imp(zip_of({'manifest.json':m,'jobs.json':J([job(name='一つだけ')]),'schedules.json':S([])}),q='?parts=schedules'),
        imp(zip_of({'manifest.json':m,'jobs.json':J([job(name='読める')]),'schedules.json':[1]})),
        imp(zip_of({'manifest.json':dict(m,exported_at=[1,{'a':None}],app_version=3.5),'jobs.json':J([job(name='覚書の型')])})),
        imp(zip_of({'manifest.json':'\ufeff'+json.dumps(m),'jobs.json':'\ufeff'+json.dumps(J([job(name='BOM の部品')]))})),
        imp(zip_of({'README.txt':'x','other.json':'{}'}))]                       # 一式の ZIP ではない（EXCEL など）→ JSON として読めない
  rs=self.rust_q('mzrs0',reqs) if False else None
  py,state=self.compare('mz',reqs[:-1])
  self.assertEqual([p['status'] for p in py][:3],[200,400,400])

 def test_import_with_reasons(self):
  """読めない物は何も書かずに理由を返し、読める部分がある物は、読めた分だけを取り込んで理由を添える（旧 Python は途中で落ちる物があった）。"""
  self.make('mob');self.twin('mob','mopy','mors')
  before=dump(self.paths('mors')[0])
  bad=[(imp(zip_of({'README.txt':'x','other.json':'{}'})),'ZIPでもJSONでもありません'),(imp(b'PK\x03\x04 broken'),'ZIPとして読めません'),(imp('{bad'),'ZIPでもJSONでもありません'),
       (imp(b'\xff\xfe\x00'),'ZIPでもJSONでもありません'),(imp(zip_of({'manifest.json':{'kind':'datarelay-bundle'},'jobs.json':'{bad'})),'jobs.json を読めません: JSONとして読めません'),
       (imp(zip_of({'jobs.json':b'\xff\xfe{}'})),'jobs.json を読めません')]
  rs=self.rust_q('mors',[q for q,_ in bad])
  for x,(_req,want) in zip(rs,bad):self.assertEqual(x['status'],400,x['body']);self.assertIn(want,json.loads(x['body'])['error'])
  self.assertEqual(dump(self.paths('mors')[0]),before,'断ったときは何も書かない')
  self.assertEqual(json.loads(self.rust_q('mors',[imp({'kind':JOBS,'jobs':{'a':1}})])[0]['body'])['result']['jobs']['skipped'],['取り込める対象が1件もありませんでした'])
  good=[imp(zip_of({'manifest.json':'{bad','jobs.json':J([job(name='覚書だけ壊れた')])})),imp(J([job(name='大きい数',rne='12345678901234567890')])),
        imp({'kind':SCH,'jobs':[{'job_name':'大きい数','schedules':[5,{'type':'weekdays','weekdays':['１',3.0,'x',99]}]}]}),imp({'kind':LAY,'layouts':'abc'}),imp(Q([q(name='重なる'),q(name='重なる',code='1')]))]
  b=[json.loads(x['body']) for x in self.rust_q('mors',good)]
  self.assertEqual([x['ok'] for x in b],[True]*len(b),b)
  self.assertEqual(b[0]['result']['jobs']['added'],['覚書だけ壊れた']);self.assertTrue(any('manifest.json を読めません' in n for n in b[0]['notes']),b[0])
  self.assertEqual((b[1]['result']['jobs']['added'],b[2]['result']['schedules']['replaced']),(['大きい数'],['大きい数']))
  self.assertIn('並びになっていません',b[3]['result']['layouts']['skipped'][0]);self.assertEqual((b[4]['result']['queries']['added'],b[4]['result']['queries']['replaced']),(['重なる'],['重なる']))


if __name__=='__main__':
 unittest.main()
