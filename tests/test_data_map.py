"""作ったデータの日ごとの集計（2.266.0。/api/data-map と made_daily）。本物のサーバーで実行して、残る数を確かめる。"""
import json
import shutil
import sqlite3
import subprocess
import sys
import time
import unittest
import pathlib
from contextlib import closing
from datetime import datetime,timedelta

sys.path.insert(0,str(pathlib.Path(__file__).resolve().parent))
from test_server import Place,Server


class DataMapTest(unittest.TestCase):
 @classmethod
 def setUpClass(cls):
  cls.tmp=Place();cls.top=pathlib.Path(cls.tmp.name);cls.home=cls.top/'home';cls.out=cls.top/'出力';cls.out.mkdir()
  (cls.top/'元.csv').write_bytes('工程,数量\r\n切断,1\r\n曲げ,2\r\n溶接,3\r\n'.encode('utf-8-sig'))
  cls.s=Server(cls.home)
  _,lay=cls.s.json('POST','/api/text-layouts',{'name':'カンマ','mode':'delimited','delimiter':'comma','header_row':True,'encoding':'utf-8','columns':[{'name':'工程','field':1},{'name':'数量','field':2}]})
  job=lambda i,f,**k:{'id':i,'name':'名前 '+i,'enabled':True,'source':'text','text_path':str(cls.top/'元.csv'),'layout_id':lay['layout']['id'],'rne':'','rne_path':'',
   'output_folder':str(cls.out),'output_format':'csv','output_file':f,'naming_mode':'fixed','schedules':[],**k}
  _,c=cls.s.json('GET','/api/config');c['jobs']=[job('二つ','二つ.csv',extra_formats=['xlsx']),job('失敗','失敗.csv',text_path=str(cls.top/'無い.csv'))]
  st,b=cls.s.json('PUT','/api/config',c)
  if st!=200:raise AssertionError(b)

 @classmethod
 def tearDownClass(cls):cls.s.stop();cls.tmp.cleanup()

 def map(self,q=''):st,b=self.s.json('GET','/api/data-map'+q);self.assertEqual(st,200,b);return b

 def run_job(self,i,want):
  """実行して、集計の回数が want になるまで待つ（足すのは裏の糸）。"""
  st,b=self.s.json('POST','/api/run',{'job_ids':[i]});self.assertEqual(st,200,b);end=time.time()+40
  while time.time()<end:
   runs=[m['runs'] for m in self.map()['made'] if m['job_id']==i]
   if runs and min(runs)>=want and not self.s.json('GET','/api/status')[1].get('running'):return
   time.sleep(.2)
  self.fail(f'集計に出ない: {self.map()}')

 def test_what_was_made_is_counted_by_day_and_format(self):
  self.s.json('POST','/api/run',{'job_ids':['失敗']})
  end=time.time()+40
  while time.time()<end and '失敗' not in str(self.s.json('GET','/api/calendar')[1]['executed']):time.sleep(.2)
  self.run_job('二つ',1);self.run_job('二つ',2);b=self.map();today=datetime.now().strftime('%Y-%m-%d')
  got={m['format']:m for m in b['made']}
  self.assertEqual(set(got),{'csv','xlsx'},'失敗した対象は数えない。同時に出した形式は、別に数える')
  for f,m in got.items():
   size=(self.out/f'二つ.{f}').stat().st_size
   self.assertEqual((m['job_name'],m['runs'],m['sized'],m['rows']),('名前 二つ',2,2,3),m);self.assertAlmostEqual(m['bytes'],size*2,delta=40)
  self.assertEqual((b['days'],b['today']),(30,today));self.assertEqual(self.map('?days=9999')['days'],400);self.assertEqual(self.map('?days=x')['days'],30)

 def test_a_viewer_can_look(self):
  _,who=self.s.person('地図を見る人','view');self.assertEqual(self.s.json('GET','/api/data-map',cookie=who)[0],200)


class OldRecordTest(unittest.TestCase):
 def test_the_history_becomes_the_first_map(self):
  """前の版の実行の記録から、回数と行数を起こす。大きさは分からないので、分からないままにする。2 度は起こさない。"""
  tmp=Place();self.addCleanup(tmp.cleanup);home=pathlib.Path(tmp.name)/'home';s=Server(home);s.json('GET','/api/config');s.stop()
  dbs=[p for p in home.rglob('*.sqlite3') if self.has(p)];self.assertTrue(dbs,list(home.rglob('*')))
  day=(datetime.now()-timedelta(days=3)).strftime('%Y-%m-%d')
  for p in dbs:
   with closing(sqlite3.connect(p)) as c,c:
    for t,st,rows,f in (('08','ok',10,'日次.CSV'),('09','ok',12,'日次.CSV'),('10','failed',None,'日次.CSV'),('11','ok',5,'値_東.xlsx')):
     c.execute('INSERT INTO run_history(job_id,job_name,finished_at,status,rows,output_file) VALUES(?,?,?,?,?,?)',('j','日次',f'{day}T{t}:00:00',st,rows,f))
    c.execute("DELETE FROM made_daily");c.execute("DELETE FROM schema_info WHERE key='migrated_made_daily'")
  for _ in range(2):
   s=Server(home)
   try:st,b=s.json('GET','/api/data-map')
   finally:s.stop()
   self.assertEqual([(m['day'],m['job_id'],m['format'],m['runs'],m['sized'],m['rows'],m['bytes']) for m in b['made']],[(day,'j','csv',2,0,12,0),(day,'j','xlsx',1,0,5,0)])

 @staticmethod
 def has(p):
  try:
   with closing(sqlite3.connect(p)) as c:return bool(c.execute("SELECT 1 FROM sqlite_master WHERE name='run_history'").fetchone())
  except sqlite3.DatabaseError:return False


@unittest.skipUnless(shutil.which('node'),'node が無い')
class CountTest(unittest.TestCase):
 """画面の数え方（static/data-map.js の DRMap.rows）。画面には触らないので、node だけで確かめる。"""
 def rows(self,made,files,jobs,start='2026-12-01',today='2026-12-10'):
  code=(f"const M=require({json.dumps(str(pathlib.Path(__file__).resolve().parents[1]/'static'/'data-map.js'))});"
   f"const d=M.rows({json.dumps({'from':start,'today':today,'made':made})},{json.dumps(files)},{json.dumps(jobs)});"
   "console.log(JSON.stringify({n:d.days.length,first:d.days[0],span:d.span,none:d.none,bars:M.bins(d.days).length,rows:d.rows.map(r=>({...r,lane:M.LANES[r.lane].name,days:r.days.map(x=>x.runs)}))}))")
  p=subprocess.run(['node','-e',code],capture_output=True,text=True,encoding='utf-8');self.assertEqual(p.returncode,0,p.stderr);return json.loads(p.stdout)

 @staticmethod
 def made(day,i,f,runs,sized,b,rows=1):return {'day':day,'job_id':i,'job_name':'前の名前','format':f,'runs':runs,'sized':sized,'rows':rows,'bytes':b}

 def test_runs_sizes_and_guesses(self):
  d=self.rows([self.made('2026-12-09','a','csv',2,2,200,5),self.made('2026-12-09','a','xlsx',2,2,600,5),
               self.made('2026-12-01','b','csv',3,0,0),self.made('2026-12-10','b','csv',2,1,50),self.made('2026-12-10','昔','csv',1,1,7)],
              {'a':[{'format':'csv','size':100},{'format':'xlsx','size':300}],'c':[{'format':'parquet','size':9}]},
              [{'id':'a','name':'A'},{'id':'b','name':'B'},{'id':'c','name':'C'},{'id':'d','name':'D'}])
  r={x['id']:x for x in d['rows']};self.assertEqual((d['n'],d['span'],d['none']),(10,10,['D']),'まだ何も作っていない対象は、名前だけ')
  self.assertEqual((r['a']['runs'],r['a']['made'],r['a']['size'],r['a']['kinds'],r['a']['guessed'],r['a']['lane']),(2,800,400,{'size':[0,100,300],'made':[0,200,600]},False,'週に 1 回ほど'),'同時に出した 2 つの形式は、1 回と数える')
  self.assertEqual((r['b']['runs'],r['b']['made'],r['b']['guessed'],r['b']['often']),(5,250,True,'週に約 4 回'),'大きさの無い回は、分かっている 1 回分で見積もる')
  self.assertEqual((r['c']['runs'],r['c']['lane'],r['昔']['name']),(0,'作っていない','前の名前'))

 def test_how_often_counts_from_the_first_record(self):
  d=self.rows([self.made(f'2026-12-{n:02}','a','csv',1,1,1) for n in (8,9,10)],{},[{'id':'a','name':'A'}])
  self.assertEqual((d['span'],d['rows'][0]['often'],d['rows'][0]['lane']),(3,'1 日に約 1 回','ほぼ毎日'),'使い始めて 3 日の毎日の対象は、毎日と言う')

 def test_lane_names_match_the_real_count(self):
  """段の名前は、実際の回数を大きく言わない（月に 1 回の物を「月に数回」と呼ばない）。"""
  want={(1,):'月に 1 回ほど',(1,15):'月に数回',(1,8,15,22):'週に 1 回ほど',tuple(range(1,31,3)):'週に数回',tuple(range(1,31)):'ほぼ毎日'}
  for days,lane in want.items():
   made=[self.made(f'2026-11-{n:02}','a','csv',1,1,1) for n in days]+[self.made('2026-11-01','b','csv',1,1,1)]
   d=self.rows(made,{},[],start='2026-11-01',today='2026-11-30');self.assertEqual({x['id']:x['lane'] for x in d['rows']}['a'],lane,days)

 def test_a_long_period_starts_at_the_first_record(self):
  a=self.rows([self.made('2026-06-01','a','csv',1,1,1)],{},[],start='2025-12-11');self.assertEqual((a['first'],a['bars']),('2026-06-01',28))
  a=self.rows([self.made('2026-12-10','a','csv',1,1,1)],{},[],start='2025-12-11');self.assertEqual((a['n'],a['bars']),(60,60),'記録が浅くても、60 日は見せる')


if __name__=='__main__':unittest.main()
