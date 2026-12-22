"""入力の種類「フォルダー」（desktop/core/src/folderlist.rs）が、保存 → 試し読み → 実行 → 出力まで通るか。

Python には無い入力なので、突き合わせではなく決めた答えと比べる。歩き方の細かい決まりは Rust の単体試験（folderlist.rs の tests）にある。
実行: python -m unittest tests.test_rust_folderlist -v
"""
import csv,io,json,os,sqlite3,subprocess,sys,tempfile,unittest
from contextlib import closing
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path[:0]=[str(ROOT/'tests')]
from test_rust_parity import core_exe  # noqa: E402

FILES={'b.txt':3,'A.XLSX':5,'営業/2026/売上, 4月.csv':7,'tmp/x.log':11}


class FolderListTest(unittest.TestCase):
 maxDiff=None

 def setUp(self):
  tmp=tempfile.TemporaryDirectory();self.addCleanup(tmp.cleanup);self.t=Path(tmp.name).resolve()
  self.src=self.t/'src'
  for rel,size in FILES.items():
   p=self.src/rel;p.parent.mkdir(parents=True,exist_ok=True);p.write_bytes(b'x'*size)
  for d in ('out','work','backup','local','data/Config'):(self.t/d).mkdir(parents=True)

 def env(self):
  t=self.t
  return dict(os.environ,NAVI_LOCAL_ROOT=str(t/'local'),NAVI_DATA_ROOT=str(t/'data'),NAVI_CONFIG_DIR=str(t/'data'/'Config'),NAVI_SECRET_FILE=str(t/'s.json'),
              PYTHONIOENCODING='utf-8',DATARELAY_PUBLISH_GRACE='0',DATARELAY_NO_BOOT='1',NAVI_WORKER_STATUS=str(t/'status.json'),NAVI_WORKER_RESULT=str(t/'result.json'))

 def run_job(self,settings=None,**job):
  j=dict({'id':'f1','name':'一覧','source':'folder','folder':{'path':str(self.src)},'output_format':'sqlite3','output_file':'list.sqlite3','rne':'','table':'DATA',
          'output_folder':str(self.t/'out'),'naming_mode':'fixed','enabled':True},**job)
  cfg={'default_output_folder':str(self.t/'out'),'settings':dict({'backup_enabled':False,'reject_zero_rows':False},**(settings or {})),'jobs':[],'text_layouts':[],'join_recipes':[],'m_queries':[]}
  payload=self.t/'payload.json'
  payload.write_text(json.dumps({'local':{'trigger':'manual','slot':1,'held':{'waited':0.0}},'job':j,'cfg':cfg,'work':str(self.t/'work'),'backup':str(self.t/'backup'),
                                 'job_index':1,'total_jobs':1,'program':str(ROOT)},ensure_ascii=False),encoding='utf-8')
  r=subprocess.run([str(core_exe()),'--navi-worker',str(payload)],capture_output=True,text=True,encoding='utf-8',env=self.env(),timeout=300)
  res=self.t/'result.json';self.assertTrue(res.is_file(),r.stderr[-2000:])
  return json.loads(res.read_text(encoding='utf-8'))

 def answer(self,*reqs):
  lines=''.join(json.dumps({'method':m,'path':p,'query':'','body':json.dumps(b,ensure_ascii=False) if b is not None else '','headers':{'Content-Type':'application/json'}},ensure_ascii=False)+'\n' for m,p,b in reqs)
  r=subprocess.run([str(core_exe()),'answer','--base',str(ROOT)],input=lines,env=self.env(),cwd=str(ROOT),capture_output=True,text=True,encoding='utf-8',timeout=120)
  self.assertEqual(r.returncode,0,r.stderr[-3000:])
  return [(x['status'],json.loads(x['body'])) for x in map(json.loads,filter(str.strip,r.stdout.split('\n')))]

 def test_the_database_holds_the_tree(self):
  r=self.run_job(extra_formats=['csv','xlsx','parquet'])
  self.assertTrue(r['ok'],r)
  self.assertIn('フォルダー 3・ファイル 4',r['detail'])
  self.assertEqual({k:r['record']['metrics'][k] for k in ('engine','folder_folders','folder_files','folder_unread')},{'engine':'folder','folder_folders':3,'folder_files':4,'folder_unread':0})
  with closing(sqlite3.connect(self.t/'out'/'list.sqlite3')) as c:
   self.assertEqual([x[0] for x in c.execute("SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE '\_%' ESCAPE '\\'")],['DATA'])
   rows=c.execute('SELECT 種類,名前,階層,サイズ,typeof(サイズ),配下のファイル数,配下のサイズ FROM DATA ORDER BY rowid').fetchall()
   # 親フォルダー → 相対パス で、自分だけの表から木に戻せる
   self.assertEqual(c.execute('SELECT count(*) FROM DATA a WHERE 階層>0 AND NOT EXISTS(SELECT 1 FROM DATA p WHERE p.相対パス=a.親フォルダー)').fetchone()[0],0)
   self.assertRegex(c.execute("SELECT 更新日時 FROM DATA WHERE 名前='b.txt'").fetchone()[0],r'^\d{4}-\d\d-\d\d \d\d:\d\d:\d\d$')
  self.assertEqual(rows[0][0:4:3]+rows[0][5:],('フォルダー',None,4,26))
  self.assertEqual([(a,b,d) for a,b,_,d,*_ in rows[1:]],[('ファイル','A.XLSX',5),('ファイル','b.txt',3),('フォルダー','tmp',None),('ファイル','x.log',11),
                   ('フォルダー','営業',None),('フォルダー','2026',None),('ファイル','売上, 4月.csv',7)])
  self.assertEqual({x[4] for x in rows if x[0]=='ファイル'},{'integer'},'大きさは数で入る')
  self.assertEqual(sorted(p.name for p in (self.t/'out').iterdir()),['list.csv','list.parquet','list.sqlite3','list.xlsx'])
  raw=(self.t/'out'/'list.csv').read_bytes()
  body=list(csv.reader(io.StringIO(raw.decode('utf-8-sig') if raw.startswith(b'\xef\xbb\xbf') else raw.decode('cp932'))))
  self.assertEqual((len(body),len(body[0])),(9,13))

 def test_choices_and_post_steps(self):
  r=self.run_job(folder={'path':str(self.src),'include':'file','pattern':'*.csv;*.xlsx'},output_format='csv',output_file='list.csv',
                 post={'enabled':True,'mode':'steps','steps':[{'op':'remove','columns':['フルパス']}]})
  self.assertTrue(r['ok'],r);self.assertEqual(r['record']['rows'],2)

 def test_a_lost_folder_keeps_the_last_output(self):
  self.assertTrue(self.run_job()['ok']);before=(self.t/'out'/'list.sqlite3').read_bytes()
  r=self.run_job(folder={'path':str(self.t/'無い')})
  self.assertFalse(r['ok']);self.assertIn('フォルダーが見つかりません',r['error'])
  self.assertIn('決まっていません',self.run_job(folder={})['error'])
  r=self.run_job(settings={'reject_zero_rows':True},folder={'path':str(self.src),'include':'file','pattern':'*.無い'})
  self.assertIn('0件',r['error'])
  self.assertEqual((self.t/'out'/'list.sqlite3').read_bytes(),before,'失敗した回は前の出力に触らない')

 @unittest.skipIf(sys.platform=='win32' or os.geteuid()==0 if hasattr(os,'geteuid') else True,'権限を外して確かめられるのは、管理者でない Linux だけ')
 def test_a_folder_without_permission_is_written_down(self):
  p=self.src/'tmp';p.chmod(0);self.addCleanup(p.chmod,0o755)
  r=self.run_job();self.assertTrue(r['ok']);self.assertIn('読めない所 1',r['detail'])
  with closing(sqlite3.connect(self.t/'out'/'list.sqlite3')) as c:
   self.assertEqual(c.execute("SELECT 状態,配下のサイズ FROM DATA WHERE 名前='tmp'").fetchone(),('読む権限がありません',None))
  # ファイルだけの一覧にはフォルダーの行が無い。抜けに気づけるよう、試し読みは場所と理由を別に答える
  st,d=self.answer(('POST','/api/folder-peek',{'folder':{'path':str(self.src),'include':'file'}}))[0]
  self.assertEqual((st,d['unread'],d['unread_at']),(200,1,[{'path':'tmp','why':'読む権限がありません'}]))
  self.assertNotIn('フォルダー',[x[0] for x in d['rows']])

 def test_peek(self):
  ok,bad,none=self.answer(('POST','/api/folder-peek',{'folder':{'path':str(self.src),'include':'file'}}),('POST','/api/folder-peek',{'folder':{'path':str(self.t/'無い')}}),('POST','/api/folder-peek',{}))
  self.assertEqual((ok[0],ok[1]['total'],ok[1]['files'],ok[1]['bytes'],ok[1]['cut']),(200,4,4,26,False))
  self.assertEqual(len(ok[1]['columns']),len(ok[1]['rows'][0]))
  self.assertEqual((bad[0],none[0]),(400,400));self.assertIn('見つかりません',bad[1]['error'])

 def test_save_and_reload(self):
  r=subprocess.run([str(core_exe()),'init-settings','--base',str(ROOT)],env=self.env(),cwd=str(ROOT),capture_output=True,text=True,encoding='utf-8');self.assertEqual(r.returncode,0,r.stderr[-1500:])
  cfg=self.answer(('GET','/api/config',None))[0][1]
  base={'rne':'','output_format':'sqlite3','output_file':'a.sqlite3','output_folder':'','schedules':[]}
  cfg['jobs']=[dict(base,id='a',name='一覧',source='folder',folder={'path':' '+str(self.src),'depth':'2','pattern':'*.csv、*.txt'}),dict(base,id='b',name='表',source='text',text_path='x.txt',folder={'path':''})]
  put,got=self.answer(('PUT','/api/config',cfg),('GET','/api/config',None))
  self.assertEqual(put[0],200,put)
  a,b=got[1]['jobs']
  self.assertEqual((a['source'],a['table'],a['folder']),('folder','DATA',{'path':str(self.src),'include':'all','depth':2,'pattern':['*.csv','*.txt'],'exclude':[],'hidden':False}))
  self.assertNotIn('folder',b,'使っていない対象には項目を足さない')


if __name__=='__main__':unittest.main()
