"""同時に直された設定を、直した所だけ合わせる（static/config-merge.js）。

node で動かして確かめる。2 人で保存したときの通しの動きは tests/test_server.py と画面の確かめで見る。

実行: python -m unittest tests.test_config_merge -v
"""
import json,shutil,subprocess,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
MODEL=ROOT/'static'/'config-merge.js'


def job(i,**k):return {'id':i,'name':f'対象{i}','enabled':True,'output_folder':'o','output_format':'csv','schedules':[],**k}


class ConfigMergeTest(unittest.TestCase):
 @classmethod
 def setUpClass(cls):
  cls.node=shutil.which('node')
  if not cls.node:raise unittest.SkipTest('node がありません')

 def js(self,expr,**data):
  code=f"const M=require({json.dumps(str(MODEL))});const D=JSON.parse(process.argv[1]);console.log(JSON.stringify({expr}));"
  r=subprocess.run([self.node,'-e',code,json.dumps(data,ensure_ascii=False)],capture_output=True,text=True,encoding='utf-8',timeout=60)
  self.assertEqual(r.returncode,0,r.stderr)
  return json.loads(r.stdout)

 def merge(self,base,mine,theirs,picks=None):
  r=self.js('M.merge(D.b,D.m,D.t,D.p)',b=base,m=mine,t=theirs,p=picks or {})
  return r['value'],r['clashes']

 def jobs(self,base,mine,theirs,picks=None):
  v,c=self.merge({'jobs':base},{'jobs':mine},{'jobs':theirs},picks)
  return v['jobs'],[(x['key'],x['unit']) for x in c]

 def test_different_jobs_both_stay(self):
  b=[job('a'),job('b')]
  got,c=self.jobs(b,[job('a'),job('b',output_folder='乙')],[job('a',output_folder='甲'),job('b')])
  self.assertEqual(([j['output_folder'] for j in got],c),(['甲','乙'],[]))

 def test_separate_parts_of_one_job_both_stay(self):
  got,c=self.jobs([job('a')],[job('a',output_folder='乙')],[job('a',enabled=False,name='甲の名前')])
  self.assertEqual((got,c),([job('a',enabled=False,name='甲の名前',output_folder='乙')],[]))

 def test_the_contents_are_not_mixed(self):
  """形式と出力先を別々の人が直したら、混ぜずに聞く（だれも作っていない組み合わせにしない）"""
  b,m,t=[job('a')],[job('a',output_format='xlsx')],[job('a',output_folder='甲')]
  self.assertEqual(self.jobs(b,m,t),(t,[('job/a/content','content')]))
  self.assertEqual(self.jobs(b,m,t,{'job/a/content':'mine'})[0],m)

 def test_the_same_change_is_not_a_clash(self):
  self.assertEqual(self.jobs([job('a')],[job('a',name='新')],[job('a',name='新')]),([job('a',name='新')],[]))

 def test_added_and_removed(self):
  b=[job('a'),job('b'),job('c')]
  got,c=self.jobs(b,[job('m'),job('a'),job('b')],[job('a'),job('t'),job('c')])
  self.assertEqual(([j['id'] for j in got],c),(['m','a','t'],[]))

 def test_removed_by_one_and_changed_by_the_other(self):
  b=[job('a')];new=[job('a',name='直した')]
  for mine,theirs,stays in ((b[1:],new,'theirs'),(new,b[1:],'mine')):
   self.assertEqual(self.jobs(b,mine,theirs),(theirs,[('job/a/gone','gone')]))
   self.assertEqual(self.jobs(b,mine,theirs,{'job/a/gone':'mine'})[0],mine)

 def test_what_the_server_makes_is_not_a_change(self):
  b=[job('a',output_plan={'x':1})];t=[job('a',output_plan={'x':2})]
  self.assertEqual(self.jobs(b,[],t),([],[]),'触っていない対象は消せる')
  self.assertEqual(self.jobs(b,[job('a',output_plan={'x':1},name='新')],t),([job('a',output_plan={'x':2},name='新')],[]))

 def test_order(self):
  ids=lambda s:[job(x) for x in s]
  for b,m,t,want in (('abc','cab','abc','cab'),('abc','abc','cab','cab'),('abc','cab','abxc','cabx'),('abc','aybc','cba','cbay'),('','xy','zw','xyzw')):
   got,c=self.jobs(ids(b),ids(m),ids(t));self.assertEqual((''.join(j['id'] for j in got),c),(want,[]),(b,m,t))

 def test_schedules_one_by_one(self):
  r=lambda i,at:{'id':i,'name':f'予定{i}','time':at}
  b=[job('a',schedules=[r('1','06:00'),r('2','07:00')])]
  m=[job('a',schedules=[r('1','06:30'),r('2','07:00')])];t=[job('a',schedules=[r('2','07:00'),r('3','09:00')])]
  self.assertEqual(self.jobs(b,m,t)[1],[('job/a/schedule/1/gone','gone')])
  t=[job('a',schedules=[r('1','06:00'),r('2','08:00'),r('3','09:00')])]
  got,c=self.jobs(b,m,t);self.assertEqual(([(x['id'],x['time']) for x in got[0]['schedules']],c),([('1','06:30'),('2','08:00'),('3','09:00')],[]))

 def test_common_settings(self):
  b={'jobs':[],'folder':'o','settings':{'x':1,'y':2},'settings_revision':3,'m_queries':[]}
  m={**b,'folder':'乙','settings':{'x':5,'y':2}};t={**b,'settings':{'x':1,'y':9},'settings_revision':7,'m_queries':[1]}
  self.assertEqual(self.merge(b,m,t),({'jobs':[],'folder':'乙','settings':{'x':5,'y':9},'settings_revision':7,'m_queries':[1]},[]))
  v,c=self.merge(b,m,{**t,'folder':'甲'});self.assertEqual((v['folder'],[(x['key'],x['mine'],x['theirs']) for x in c]),('甲',[('setting/folder','乙','甲')]))

 def test_merging_again_changes_nothing(self):
  """合わせた結果を、いまの設定と比べ直しても、同じ結果になる（保存がもう一度断られても壊れない）"""
  b=[job('a'),job('b')];m=[job('b',name='乙'),job('n')];t=[job('a',enabled=False),job('b',group='g')]
  p={'job/a/gone':'mine'};v,_=self.merge({'jobs':b},{'jobs':m},{'jobs':t},p)
  self.assertEqual(self.merge({'jobs':t},v,{'jobs':t}),(v,[]))

 def test_settle_keeps_the_same_objects(self):
  r=self.js("(()=>{const a=D.c.jobs[0];M.settle(D.c,D.n);return [D.c.jobs[1]===a,D.c]})()",c={'jobs':[job('a',old=1)],'gone':1},n={'jobs':[job('b'),job('a',name='新')],'x':1})
  self.assertEqual(r,[True,{'jobs':[job('b'),job('a',name='新')],'x':1}])


if __name__=='__main__':unittest.main()
