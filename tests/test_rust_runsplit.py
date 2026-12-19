"""次に本番で実行したらどの形で取るのか（POST /api/run-split-state。desktop/core/src/runsplit.rs・段 R12）が、
Python（lib/navi_web.py の run_split_state。app.py の plan_run_split・pick_split_plan・runtime_split_view）と同じ結果になるか。

RNE の種類（良い割り当て・列定義なし・列定義が古い・同名の列・列の顔ぶれの違い・割り当てが古い・割り当てなし・集計表・不完全な割り当て）×
動作（自動・常に・競争・使わない）×分け方（自動・列・行・行×列）×設定（ラインの数・速さの基準・分割を使わない設定）の組で、
同じ問い合わせを Python と Rust に流して比べる。判定は保存済みの控えを読むだけで、サーバーには問い合わせない。
実行: python -m unittest tests.test_rust_runsplit -v
"""
import json,os,sys,unittest
from pathlib import Path

sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import test_rust_rnemaster as M  # noqa: E402
import test_rust_rnelayout as L  # noqa: E402
from test_rust_config import MAKE  # noqa: E402
import materials  # noqa: E402
from test_rust_writes import post  # noqa: E402

COLS=['受注日','品番','数量','得意先']


class RunSplitParityTest(M.RneMasterParityTest):
 for _n in [n for n in dir(M.RneMasterParityTest) if n.startswith('test_')]:locals()[_n]=None
 del _n

 def base(self,name,settings=None):
  sh=self.t/'shared';sh.mkdir(exist_ok=True)
  kinds=['good','nocache','stale','dupes','diffcols','staleplans','noplans','crosstab','incomplete','nothingfits','ties','partial','manydupes','threedupes']
  files={}
  for k in kinds:
   p=sh/f'rs_{k}.RNE';p.write_bytes(L.to_bytes(L.build(crosstab=True)) if k=='crosstab' else ('x'*(10+len(k))).encode());materials.settime(p);files[k]=p
  sig=lambda p:(str(Path(p).stat().st_mtime_ns),Path(p).stat().st_size)
  sql=[];jobs=[]
  for k,p in files.items():
   jobs.append({'id':f'j_{k}','name':f'名{k}','enabled':True,'rne_path':str(p),'rne':p.name,'output_format':'csv','output_file':f'{k}.csv'})
  jobs.append({'id':'j_xlsx','name':'名xlsx','enabled':True,'rne_path':str(files['good']),'rne':files['good'].name,'output_format':'xlsx','output_file':'x.xlsx'})
  def cache(k,columns=COLS,stale=False):
   p=files[k];m,s=sig(p)
   sql.append(["INSERT INTO rne_columns(rne_key,rne_path,rne_mtime_ns,rne_size,columns_json,classify_json,condition_json,column_count,row_count,source,job_id,job_name,captured_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?)",
               [M.rne_key(p),str(p),'1' if stale else m,1 if stale else s,json.dumps(list(columns),ensure_ascii=False),'[]','[]',len(columns),10,'実行',f'j_{k}',f'名{k}','2026-11-01T10:00:00']])
  def plan(k,mode,parts,speed,row=None,columns=COLS,stale=False,body=None,keys=None):
   p=files[k];m,s=sig(p)
   sql.append(["INSERT INTO split_plans(rne_key,mode,parts,rne_path,rne_mtime_ns,rne_size,columns_json,plan_json,keys_json,anchors_json,row_json,observed_speedup,rows,cols,source,proven_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
               [M.rne_key(p),mode,parts,str(p),'1' if stale else m,1 if stale else s,json.dumps(list(columns),ensure_ascii=False),
                json.dumps(body if body is not None else [{'c':i} for i in range(max(2,parts))]),json.dumps(keys if keys is not None else ['k1']),'[]',
                json.dumps(row or {},ensure_ascii=False),speed,1000,4,'影実行','2026-11-01T12:00:00']])
  full=lambda k:(plan(k,'column',3,1.5),plan(k,'row',3,2.25,{'axis_name':'工場','parts':3}),plan(k,'grid',6,0.9,{'axis_name':'日','parts':2}),plan(k,'column',2,1.0))
  cache('good');full('good')
  cache('stale',stale=True);full('stale')
  dup=['受注日','品番','品番','数量'];cache('dupes',dup);plan('dupes','column',3,1.5,columns=dup);plan('dupes','row',3,2.0,{'axis_name':'工場','parts':3},columns=dup)
  cache('diffcols');plan('diffcols','column',3,1.5,columns=['別','列'])
  cache('staleplans');full('staleplans');sql.append(["UPDATE split_plans SET rne_mtime_ns='1' WHERE rne_key=?",[M.rne_key(files['staleplans'])]])
  cache('noplans')
  cache('crosstab');full('crosstab')
  cache('incomplete');plan('incomplete','column',3,1.5,body=[{'c':1}]);plan('incomplete','row',3,2.0,{'axis_name':'工場','parts':1});plan('incomplete','grid',6,1.2,{'parts':2});plan('incomplete','column',4,1.1,keys=[])
  cache('nothingfits');plan('nothingfits','column',5,1.5);plan('nothingfits','row',6,1.4,{'axis_name':'工場','parts':6})
  cache('ties');plan('ties','row',3,1.5,{'axis_name':'工場','parts':3});plan('ties','column',3,1.5);plan('ties','grid',3,1.5,{'axis_name':'日','parts':3})
  cache('partial');plan('partial','grid',4,1.4,{'axis_name':'日','parts':2});plan('partial','column',3,1.4);plan('partial','column',12,1.4)
  many=['a','a','b','b','c','c','d','d'];cache('manydupes',many);plan('manydupes','column',3,1.5,columns=many);plan('manydupes','row',3,2.0,{'axis_name':'工場','parts':3},columns=many)
  three=['a','a','b','b','c','c','d'];cache('threedupes',three);plan('threedupes','column',3,1.5,columns=three)
  st=dict({'api_parallel_lines':12},**(settings or {}))
  self.py(MAKE,name,json.dumps({'cfg':{'rne_folder':str(sh),'jobs':jobs,'settings':st},'sql':sql},ensure_ascii=False))
  return files

 def state_reqs(self,combos_for):
  reqs=[]
  for k,combos in combos_for.items():
   for mode,shape in combos:
    body={'job_id':f'j_{k}'}
    if mode:body['split_mode']=mode
    if shape:body['split_shape']=shape
    reqs.append(post('/api/run-split-state',body))
  return reqs

 ALL=[(m,s) for m in ('auto','force','race','off') for s in ('auto','column','row','grid')]+[(None,None),('強い','変な'),('AUTO',' Row ')]
 FEW=[('auto','auto'),('force','column'),('race','row'),('off','grid'),(None,None)]

 def run_case(self,name,settings,combos_for):
  reqs=self.state_reqs(combos_for)
  files=self.base(name,settings);self.twin(name,name+'py',name+'rs')
  py=self.py(M.D.DIAG_ASK,name+'py',json.dumps(reqs),M.D.NOW);rs=self.rust(name+'rs',reqs)
  out=[]
  for i,(q,p,x) in enumerate(zip(reqs,py,rs)):
   what=f'{i}: {q["body"][:90]}'
   self.assertNotEqual(x['status'],0,f'Rust が答えなかった: {what}')
   pb=p['body'] if not isinstance(p['body'],str) else json.loads(p['body'])
   self.assertEqual((x['status'],json.loads(x['body'])),(p['status'],pb),what)
   out.append(json.loads(x['body']))
  return out

 def test_kinds_modes_and_shapes(self):
  r=self.run_case('rs1',None,{'good':self.ALL,'nocache':self.FEW,'stale':self.FEW,'dupes':self.FEW+[('auto','row'),('force','grid')],'diffcols':self.FEW,
                              'staleplans':self.FEW,'noplans':self.FEW,'crosstab':self.FEW,'incomplete':self.ALL,'nothingfits':self.FEW,'xlsx':self.ALL,'ties':self.ALL,'partial':self.ALL,'manydupes':self.ALL,'threedupes':self.ALL})
  reasons={x['runtime_split']['reason'] for x in r}
  for want in ('列定義がまだありません','この対象は分割を使わない設定です','XLSXはAPIが直接書き出す方が速いため、自動では分割しません（常に分割を選ぶと分割します）'):
   self.assertIn(want,reasons)
  self.assertTrue(any(x['runtime_split']['active'] for x in r),'分割する判定も出る')
  self.assertTrue(any('集計表' in x['runtime_split']['reason'] for x in r))
  self.assertTrue(any('同じ名前の列があります' in x['runtime_split']['reason'] for x in r))
  self.assertTrue(any('保存済みの割り当てが不完全です' in x['runtime_split']['reason'] or '行の割り当てが不完全' in x['runtime_split']['reason'] or '行の軸が分かりません' in x['runtime_split']['reason'] for x in r))

 def test_budget_and_speed_gate(self):
  both=self.ALL
  for name,st in (('rs2',{'api_parallel_lines':1}),('rs3',{'api_parallel_lines':2}),('rs4',{'api_parallel_lines':3}),('rs5',{'split_min_speedup':5.0}),
                  ('rs6',{'split_run_enabled':False}),('rs7',{'api_parallel_lines':0,'split_min_speedup':0}),('rs9',{'split_min_speedup':1.5}),('rs10',{'split_min_speedup':'1.5'})):
   self.run_case(name,st,{'good':both,'nothingfits':self.FEW,'dupes':self.FEW,'ties':self.ALL,'partial':self.ALL})

 def test_no_job_and_odd_requests(self):
  files=self.base('rs8');self.twin('rs8','rs8py','rs8rs')
  reqs=[post('/api/run-split-state',{}),post('/api/run-split-state',{'job_id':'無い'})]
  py=self.py(M.D.DIAG_ASK,'rs8py',json.dumps(reqs),M.D.NOW);rs=self.rust('rs8rs',reqs)
  for p,x in zip(py,rs):self.assertEqual((x['status'],json.loads(x['body'])),(p['status'],p['body'] if not isinstance(p['body'],str) else json.loads(p['body'])))
  odd=self.rust('rs8rs',[post('/api/run-split-state',{'job_id':5})])
  self.assertEqual([x['status'] for x in odd],[0])


if __name__=='__main__':
 unittest.main()
