"""この RNE について控えてあるもの一式（POST /api/rne-master・POST /api/rne-master/clear-blocks。desktop/core/src/rnemaster.rs・段 R10）が、
Python（lib/navi_web.py の rne_master・rne_master_clear_blocks。app.py の rne_master_view・rne_run_stats）と同じ結果になるか。

控えの DB（rne_columns・rne_timing・split_plans・rne_axis_blocks・rne_runs）と、軸の調査の控え（runtime\\split_baseline\\…\\axes.json）を作り、
同じ問い合わせを Python と Rust に流して比べる。控えの状態（同じファイル・更新された・まだ調べていない・RNE が無い）・使える軸と使えない軸
（期間・値の数・長すぎる条件式）・分け方の割り当ての並びと言い方・使えない軸の取り消し・実績の集計を確かめる。
実行: python -m unittest tests.test_rust_rnemaster -v
"""
import hashlib,json,os,sys,unittest
from pathlib import Path

sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import test_rust_diag as D  # noqa: E402
from test_rust_config import MAKE  # noqa: E402
import materials  # noqa: E402
from test_rust_writes import post  # noqa: E402

get=D.get


def rne_key(p):
 return os.path.normcase(os.path.normpath(str(Path(p).resolve())))


class RneMasterParityTest(D.DiagParityTest):
 gold_py=True   # 段 9f: 材料の設定の写し・Python の答え・Python が動いたあとの写しを、写し取った物から置く（tests/materials.py）
 gold_dirs=('shared',)   # Python の答えを決める入力のフォルダー（置き場の外）
 # 親の試験は走らせない（この試験の用意だけを借りる）
 for _n in [n for n in dir(D.DiagParityTest) if n.startswith('test_')]:locals()[_n]=None
 del _n

 def base(self,name):
  sh=self.t/'shared';sh.mkdir(exist_ok=True)
  files={}
  for n in ('fresh','stale','nocache','nosurvey','sizeonly'):
   p=sh/f'{n}.RNE';p.write_bytes(('x'*(10+len(n))).encode());materials.settime(p);files[n]=p
  files['missing']=sh/'無い.RNE'
  def sig(p):
   st=Path(p).stat();return str(st.st_mtime_ns),st.st_size
  jobs=[{'id':f'j_{n}','name':f'名{n}','enabled':True,'rne_path':str(p),'rne':p.name} for n,p in files.items()]
  sql=[]
  def cols(n,p,mt=None,size=None,columns=('受注日','品番','数量','得意先'),classify=None,condition=('受注日','工場')):
   m,s=sig(p) if Path(p).exists() else ('1',1)
   classify=classify if classify is not None else [{'name':c,'removable':i%2==0} for i,c in enumerate(columns)]
   sql.append(["INSERT INTO rne_columns(rne_key,rne_path,rne_mtime_ns,rne_size,columns_json,classify_json,condition_json,column_count,row_count,source,job_id,job_name,captured_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?)",
               [rne_key(p),str(p),mt if mt is not None else m,size if size is not None else s,json.dumps(list(columns),ensure_ascii=False),
                json.dumps(classify,ensure_ascii=False),json.dumps(list(condition),ensure_ascii=False),len(columns),123,'実行',f'j_{n}',f'名{n}','2026-11-01T10:00:00']])
  cols('fresh',files['fresh']);cols('stale',files['stale'],mt='1',size=1);cols('missing',files['missing']);cols('nosurvey',files['nosurvey'])
  cols('sizeonly',files['sizeonly'],size=sig(files['sizeonly'])[1]+1)   # 控えの列は大きさだけが違う
  def timing(p):
   sql.append(["INSERT INTO rne_timing(rne_key,rne_path,execute_seconds,save_seconds,total_seconds,rows,cols,measured_at) VALUES(?,?,?,?,?,?,?,?)",[rne_key(p),str(p),12.5,0.0,13.75,1000,4,'2026-11-01T11:00:00']])
  timing(files['fresh']);timing(files['stale'])
  def plan(p,mode,parts,speed,row=None,mt=None,size=None,bad=False):
   m,s=sig(p)
   sql.append(["INSERT INTO split_plans(rne_key,mode,parts,rne_path,rne_mtime_ns,rne_size,columns_json,plan_json,keys_json,anchors_json,row_json,observed_speedup,rows,cols,source,proven_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
               [rne_key(p),mode,parts,str(p),mt or m,size if size is not None else s,'not json' if bad else json.dumps(['a','b']),'{}','[]','[]',json.dumps(row or {},ensure_ascii=False),speed,1000,4,'影実行','2026-11-01T12:00:00']])
  f=files['fresh']
  plan(f,'column',3,1.5);plan(f,'row',3,2.25,{'axis_name':'工場','parts':3,'raw_speedup':2.5,'axis_seconds':1.2,'skew':0.1})
  plan(f,'grid',6,None,{'parts':2,'axis_name':'日','raw_speedup':3.0});plan(f,'column',4,2.25);plan(f,'column',5,9.9,bad=True);plan(f,'auto',2,0.5);plan(f,'row',7,0.25);plan(f,'grid',7,0.125,{'parts':2});plan(f,'grid',3,0.0625)
  plan(files['stale'],'column',2,1.1)
  for axis,reason,values,parts in (('ﾛｯﾄ番号','条件式が長すぎる',7282,2),('工場','サーバーが断った',3,4)):
   sql.append(["INSERT INTO rne_axis_blocks(rne_key,axis_name,rne_path,parts,reason,server_message,values_count,blocked_at) VALUES(?,?,?,?,?,?,?,?)",[rne_key(f),axis,str(f),parts,reason,'msg',values,'2026-11-01T13:00:00']])
  for i,(st,el,hour,host,how,trig,fmt) in enumerate([('ok',10.0,9,'PC1','列3分割','manual','csv'),('ok',20.5,9,'PC1','','schedule:x','csv'),('ok',7.0,15,'PC2','行2分割','manual','xlsx'),
                                                      ('failed',5.0,9,'PC1','','manual','csv'),('ok',0.0,3,'PC2','','manual',''),('ok',30.25,15,'','','',"csv"),('ok',11.0,0,'PC1','列3分割','manual','csv')]):
   sql.append(["INSERT INTO rne_runs(rne_key,rne_path,job_id,job_name,finished_at,hour,weekday,status,trigger,engine,shape,how,parts,row_axis,rows,cols,elapsed,execute_seconds,save_seconds,merge_seconds,axis_seconds,transfer_bytes,transfer_kbs,lines,host,cpu,format) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
               [rne_key(f),str(f),'j_fresh','名fresh',f'2026-11-0{i+1}T10:00:00',hour,1,st,trig,'api','column',how,3,'',100,4,el,1.0,0.5,0.25,0.0,1000,12.5,2,host,8,fmt]])
  for i in range(70):
   sql.append(["INSERT INTO rne_runs(rne_key,rne_path,job_id,job_name,finished_at,hour,weekday,status,trigger,engine,shape,how,parts,row_axis,rows,cols,elapsed,execute_seconds,save_seconds,merge_seconds,axis_seconds,transfer_bytes,transfer_kbs,lines,host,cpu,format) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
               [rne_key(files['nosurvey']),str(files['nosurvey']),'j_nosurvey','名nosurvey',f'2026-12-01T10:{i%60:02d}:00',i%24,2,'ok','manual','api','row','',2,'',10,2,1.0+i,0.5,0.1,0.0,0.0,10,1.5,1,'PC9',4,'csv']])
  cfg={'rne_folder':str(sh),'jobs':jobs,'settings':{}}
  self.py(MAKE,name,json.dumps({'cfg':cfg,'sql':sql},ensure_ascii=False))
  # 軸の調査の控え（fresh は同じファイル、stale は古い指紋）
  def survey(p,mt,size,axes):
   key=rne_key(p);name=f'{p.stem}_{hashlib.sha1(key.encode("utf-8")).hexdigest()[:16]}'
   d=self.t/name_dir/'local'/'runtime'/'split_baseline'/name;d.mkdir(parents=True,exist_ok=True)
   (d/'axes.json').write_text(json.dumps({'axes':axes,'rne_mtime_ns':mt,'rne_size':size,'taken_at':'2026-11-01T10:30:00'},ensure_ascii=False),encoding='utf-8')
  name_dir=name
  long_vals=['x'*40]*50
  axes=[{'name':'工場','location':'表側','index':0,'type_name':'文字','category_count':5,'categories':['A','B','C','D','E']},
        {'name':'単一','location':'表側','index':1,'type_name':'文字','category_count':1},
        {'name':'日','location':'条件','index':2,'type_name':'日付','is_time':True,'period':{'from':'2026-01-01','to':'2026-02-01'}},
        {'name':'期間なし','location':'条件','index':3,'is_time':True},
        {'name':'多すぎ','location':'表側','index':4,'over8000':True,'category_count':5,'categories':['a','b','c','d','e']},
        {'name':'読めない','location':'表側','index':5,'category_count':None,'category_error':'エラー'},
        {'name':'長い','location':'表側','index':6,'category_count':3000,'categories':long_vals,'enough':False},
        {'name':'ちょうど','location':'表側','index':7,'category_count':2,'categories':['あ','い'],'enough':True},
        {'name':'値多','location':'表側','index':8,'category_count':6000,'categories':['a']}]
  survey(files['fresh'],sig(files['fresh'])[0],sig(files['fresh'])[1],axes)
  survey(files['stale'],'1',1,axes[:2]);survey(files['missing'],'1',1,axes[:2])
  survey(files['sizeonly'],sig(files['sizeonly'])[0],sig(files['sizeonly'])[1]+1,axes[:2])   # 更新日時は同じで、大きさだけが違う控え
  return files

 def case(self,name,reqs):
  files=self.base(name);self.twin(name,name+'py',name+'rs')
  py=self.py(D.DIAG_ASK,name+'py',json.dumps(reqs),D.NOW);rs=self.rust(name+'rs',reqs)
  out=[]
  for i,(q,p,x) in enumerate(zip(reqs,py,rs)):
   what=f'{i}: {q["path"]} {q.get("body","")[:80]}'
   self.assertNotEqual(x['status'],0,f'Rust が答えなかった: {what}')
   self.assertEqual((x['status'],json.loads(x['body'])),(p['status'],p['body'] if not isinstance(p['body'],str) else json.loads(p['body'])),what)
   out.append(json.loads(x['body']))
  return out

 def test_states_and_contents(self):
  q=lambda n,**kw:post('/api/rne-master',dict({'job_id':f'j_{n}'},**kw))
  r=self.case('rm1',[q('fresh'),q('stale'),q('nocache'),q('nosurvey'),q('missing'),q('fresh',stats=True),q('fresh',stats=0),q('sizeonly')])
  self.assertEqual([x['master']['state'] for x in r[:5]],['fresh','stale','none','none','missing'])
  m=r[0]['master']
  self.assertEqual((m['columns']['count'],m['columns']['removable'],m['columns']['fixed'],m['columns']['condition']),(4,2,2,2))
  self.assertEqual(m['axes']['count'],9);self.assertEqual([a['name'] for a in m['axes']['list']],['工場','日','ちょうど'],'使える軸だけ（期間・値の数・8000 件超・長すぎる条件式で外す）')
  self.assertEqual([p['how'] for p in m['plans']],['列4分割','行3分割','列3分割','列2分割','行7分割','行2×列3（7片）','行0×列3（3片）','行2×列3（6片）'],'実測の速さの大きい順（同じ 2.25 なら DB の並び＝分け方・片数の昇順で列が先。速さの無いものは 0 として最後）。行の片数が無い格子は 行0×…（Python と同じ）')
  self.assertEqual([b['name'] for b in m['axes']['blocked']],['工場','ﾛｯﾄ番号'],'DB の並び（軸の名前の昇順）のまま')
  self.assertEqual(r[7]['master']['state'],'stale','更新日時が同じでも、大きさが違えば更新されたとみなす')
  self.assertEqual(len(r[7]['master']['plans']),0)
  self.assertIn('stats',r[5]);self.assertEqual(r[5]['stats']['ok'],5);self.assertIsNone(r[6]['stats'])
  self.assertEqual(r[5]['stats']['groups']['hour']['items'][0]['key'].endswith('時台'),True)
  big=self.case('rm5',[q('nosurvey',stats=True)])[0]['stats']
  self.assertEqual((big['total'],len(big['runs'])),(70,60),'実績は 400 件まで読み、一覧には新しい 60 件だけ出す')

 def test_clear_blocks(self):
  q=lambda n:post('/api/rne-master/clear-blocks',{'job_id':f'j_{n}'})
  r=self.case('rm2',[post('/api/rne-master',{'job_id':'j_fresh'}),q('fresh'),post('/api/rne-master',{'job_id':'j_fresh'}),q('fresh'),q('stale')])
  self.assertEqual(len(r[0]['master']['axes']['blocked']),2);self.assertEqual((r[1]['removed'],r[3]['removed']),(2,0))
  self.assertEqual(r[2]['master']['axes']['blocked'],[],'取り消したあとの控えは、使えない軸が空')

 def test_no_job(self):
  r=self.case('rm3',[post('/api/rne-master',{}),post('/api/rne-master',{'job_id':'無い'}),post('/api/rne-master/clear-blocks',{}),post('/api/rne-master/clear-blocks',{'job_id':'無い'})])
  self.assertTrue(all(x['error']=='保存済みの対象を選んでください' for x in r))

 def test_odd_requests_go_to_python(self):
  files=self.base('rm4');self.twin('rm4','rm4py','rm4rs')
  rs=self.rust('rm4rs',[post('/api/rne-master',{'job_id':5}),post('/api/rne-master/clear-blocks',{'job_id':['a']})])
  self.assertEqual([x['status'] for x in rs],[0,0])


if __name__=='__main__':
 unittest.main()
