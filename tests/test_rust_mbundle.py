"""登録内容の持ち出し（GET /api/bundle/info・GET /api/bundle/export。desktop/core/src/bundle.rs・段 6-42）が、Python（navi_bundle・navi_web）と同じか。

同じ問い合わせを Python（Flask の試験用の窓口）と Rust の答え口へ送る。ZIP は、中の名前と、JSON として読んだ中身を比べる
（書いた日時と ZIP の中の時刻は、実行した時刻なので比べない）。持ち出す部分の選び方・対象の絞り込み・
予定の整え方（種類・時刻・曜日・月の日・日付・間隔）・読取マスタ・結合マスタ・クエリの結び直しの名前・ファイル名・書き出せないときの誤りを比べる。
持ち込み（POST /api/bundle/import）は、まだ Python。
実行: python -m unittest tests.test_rust_mbundle -v
"""
import base64,io,json,os,re,sys,unittest,zipfile
from urllib.parse import unquote

sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import test_rust_save,test_rust_writes  # noqa: E402
from test_rust_save import MAKE,full_cfg,layout_sql  # noqa: E402
from test_rust_writes import ASK,NOW  # noqa: E402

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


class MBundleParityTest(unittest.TestCase):
 maxDiff=None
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
   raw=z.read(n).decode('utf-8')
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


if __name__=='__main__':
 unittest.main()
