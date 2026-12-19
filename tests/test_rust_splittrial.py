"""「分け方を試す」画面のルート（GET /api/split-trial/options・POST /api/split-trial-batch。desktop/core/src/splittrial.rs）が、
Python（lib/navi_web.py の split_trial_options_api・split_trial_batch_start。lib/navi_split.py の split_trial_options）と同じ結果になるか。

options は、控え（列・軸の調査・速さ・実績・使えない軸・基準）と直近の出力を作り、同じ問い合わせを Python と Rust に流して比べる。
batch は、始める前に断る3つ（対象が無い・測るものが無い・上限超え）だけを Rust が答える。始める場合は Python へ回る（Rust が答えない）ことを確かめる。
実行: python -m unittest tests.test_rust_splittrial -v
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


def diff(a,b,path=''):
 """2 つの JSON の違う場所の一覧（どこが違うかを見せるため）。"""
 if isinstance(a,dict) and isinstance(b,dict):
  out=[]
  for k in sorted(set(a)|set(b)):
   out+=diff(a.get(k,'<無い>'),b.get(k,'<無い>'),f'{path}/{k}')
  return out
 if isinstance(a,list) and isinstance(b,list) and len(a)==len(b):
  return [d for i,(x,y) in enumerate(zip(a,b)) for d in diff(x,y,f'{path}[{i}]')]
 return [] if a==b else [(path,a,b)]


def opts(job,**q):
 s=f'/api/split-trial/options?job_id={job}'
 for k,v in q.items():s+=f'&{k}={v}'
 return get(s)


class SplitTrialParityTest(D.DiagParityTest):
 gold_py=True   # 段 9f: 材料の設定の写し・Python の答え・Python が動いたあとの写しを、写し取った物から置く（tests/materials.py）
 gold_dirs=('shared',)   # Python の答えを決める入力のフォルダー（置き場の外）
 def gold_calm(self,out):
  """写すとき、軸の控えの古さ（age_minutes。いまの時計からの経過分）を 0 にする（試験の比べは age_minutes・stale を見ない）。"""
  def fn(b):
   if isinstance(b,dict) and isinstance(b.get('baseline'),dict) and 'age_minutes' in b['baseline']:b['baseline']['age_minutes']=0.0
  return materials.calm_bodies(out,fn)

 # 親の試験は走らせない（この試験の用意だけを借りる）
 for _n in [n for n in dir(D.DiagParityTest) if n.startswith('test_')]:locals()[_n]=None
 del _n

 def base(self,name):
  sh=self.t/'shared';out=sh/'out';out.mkdir(parents=True,exist_ok=True)
  # 直近の出力。軸ごとの偏り: 工場=3値で偏りなし / 偏り=1つの値が約90% / 空あり=空の行が混ざる / 区分=2値
  rows=['工場,区分,偏り,空あり,数量']
  for i in range(100):
   rows.append(f'{"ABC"[i%3]},{"xy"[i%2]},{"big" if i%10 else "small"},{"" if i%7==0 else "v"+str(i%3)},{i}')
  (out/'a.csv').write_bytes(('\r\n'.join(rows)+'\r\n').encode('cp932'));materials.settime(out/'a.csv')
  kinds=('ok','dup','norem','incompat','incompat_out','nocache','stale','nosurvey','nothing','notime','skew','blank','missing','crosstab_no','blocked','oldbase')
  files={}
  for k in kinds:
   p=sh/f'p_{k}.RNE';p.write_bytes(('x'*(10+len(k))).encode());materials.settime(p);files[k]=p
  files['missing']=sh/'無い.RNE'
  def sig(p):
   st=Path(p).stat();return str(st.st_mtime_ns),st.st_size
  jobs=[]
  for k,p in files.items():
   outf='b.csv' if k in ('incompat',) else 'a.csv'   # incompat は直近の出力が無い
   jobs.append({'id':f'j_{k}','name':f'名{k}','enabled':True,'rne_path':str(p),'rne':p.name,'output_format':'csv','output_file':outf,'output_folder':str(out)})
  sql=[]
  def cols(k,columns=('工場','区分','偏り','空あり','数量'),removable=None,stale=False):
   p=files[k];m,s=sig(p) if p.exists() else ('1',1)
   removable=removable if removable is not None else (lambda i,c:i%2==0)
   classify=[{'name':c,'removable':bool(removable(i,c))} for i,c in enumerate(columns)]
   sql.append(["INSERT INTO rne_columns(rne_key,rne_path,rne_mtime_ns,rne_size,columns_json,classify_json,condition_json,column_count,row_count,source,job_id,job_name,captured_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?)",
               [rne_key(p),str(p),'1' if stale else m,1 if stale else s,json.dumps(list(columns),ensure_ascii=False),json.dumps(classify,ensure_ascii=False),
                json.dumps(['工場'],ensure_ascii=False),len(columns),123,'実行',f'j_{k}',f'名{k}','2026-11-01T10:00:00']])
  for k in kinds:
   if k in ('nocache','nothing','missing','dup','norem'):continue
   cols(k,stale=(k=='stale'))
  cols('dup',columns=('a','b','a','c','d','e','f','g'))
  cols('norem',removable=lambda i,c:False)
  def timing(k,rows=1000,total=60.0):
   p=files[k];sql.append(["INSERT INTO rne_timing(rne_key,rne_path,execute_seconds,save_seconds,total_seconds,rows,cols,measured_at) VALUES(?,?,?,?,?,?,?,?)",[rne_key(p),str(p),50.0,total-50.0,total,rows,5,'2026-11-01T11:00:00']])
  for k in kinds:
   if k not in ('notime','nothing','nocache','missing'):timing(k)
  # 軸の読み直しの実績（中央値が出るよう偶数件）。notime は実績なし。blocked は split_plans の row_json から
  for k in ('ok','skew','blank','blocked'):
   for i,v in enumerate((4.0,6.0,None,0.0,9.5,3.0)):
    sql.append(["INSERT INTO rne_runs(rne_key,rne_path,job_id,job_name,finished_at,hour,weekday,status,trigger,engine,shape,how,parts,row_axis,rows,cols,elapsed,execute_seconds,save_seconds,merge_seconds,axis_seconds,transfer_bytes,transfer_kbs,lines,host,cpu,format) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
                [rne_key(files[k]),str(files[k]),f'j_{k}',f'名{k}',f'2026-11-0{i+1}T10:00:00',9,1,'ok','manual','api','row','',2,'',100,4,10.0,1.0,0.5,0.25,v,1000,12.5,2,'PC1',8,'csv']])
  sql.append(["INSERT INTO split_plans(rne_key,mode,parts,rne_path,rne_mtime_ns,rne_size,columns_json,plan_json,keys_json,anchors_json,row_json,observed_speedup,rows,cols,source,proven_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
              [rne_key(files['nosurvey']),'row',2,str(files['nosurvey']),*sig(files['nosurvey']),'[]','{}','[]','[]',json.dumps({'axis_seconds':8.0,'axis_name':'工場'}),2.0,100,5,'影実行','2026-11-01T12:00:00']])
  sql.append(["INSERT INTO rne_axis_blocks(rne_key,axis_name,rne_path,parts,reason,server_message,values_count,blocked_at) VALUES(?,?,?,?,?,?,?,?)",
              [rne_key(files['blocked']),'工場',str(files['blocked']),4,'条件式が長すぎる','msg',3,'2026-11-01T13:00:00']])
  sql.append(["INSERT INTO split_trials(rne_key,rne_path,parts,observed_speedup,identical,detail,metrics,tried_at) VALUES(?,?,?,?,?,?,?,?)",
              [rne_key(files['incompat']),str(files['incompat']),2,None,0,'rowset: 食い違い','','2026-11-02T10:00:00']])
  sql.append(["INSERT INTO split_trials(rne_key,rne_path,parts,observed_speedup,identical,detail,metrics,tried_at) VALUES(?,?,?,?,?,?,?,?)",
              [rne_key(files['incompat_out']),str(files['incompat_out']),2,None,0,'rowset: 食い違い','','2026-11-02T10:00:00']])
  cfg={'rne_folder':str(sh),'jobs':jobs,'settings':{'split_min_speedup':1.05}}
  self.py(MAKE,name,json.dumps({'cfg':cfg,'sql':sql},ensure_ascii=False))
  runtime=self.t/name/'local'/'runtime'/'split_baseline'
  def dir_of(p):
   h=hashlib.sha1(rne_key(p).encode('utf-8')).hexdigest()[:16];d=runtime/f'{p.stem}_{h}';d.mkdir(parents=True,exist_ok=True);return d
  AX=[{'name':'工場','location':'表側','index':1,'type_name':'文字','category_count':3,'categories':['A','B','C']},
      {'name':'区分','location':'表側','index':2,'type_name':'文字','category_count':2,'categories':['x','y']},
      {'name':'偏り','location':'表側','index':0,'type_name':'文字','category_count':2,'categories':['big','small']},
      {'name':'空あり','location':'表側','index':3,'type_name':'文字','category_count':3,'categories':['v0','v1','v2']},
      {'name':'単一','location':'表側','index':4,'category_count':1},
      {'name':'日','location':'条件','index':5,'is_time':True,'period':{'from':'2026-01-01','to':'2026-02-01'}},
      {'name':'無い列','location':'表側','index':6,'type_name':'文字','category_count':3,'categories':['p','q','r']}]
  def survey(k,axes,fresh=True):
   m,s=sig(files[k]);(dir_of(files[k])/'axes.json').write_text(json.dumps({'axes':axes,'rne_mtime_ns':m if fresh else '1','rne_size':s,'taken_at':'2026-11-01T10:30:00'},ensure_ascii=False),encoding='utf-8')
  for k in ('ok','dup','norem','incompat','incompat_out','notime','blocked','oldbase','crosstab_no'):survey(k,AX)
  survey('stale',AX,fresh=False)
  survey('skew',[AX[2]]);survey('blank',[AX[3]]);survey('nocache',AX)
  def baseline(k,at):
   d=dir_of(files[k]);(d/'meta.json').write_text(json.dumps({'rne':str(files[k]),'rows':100,'cols':5,'elapsed':55.5,'taken_at':at}),encoding='utf-8');(d/'normal.csv').write_text('a\n',encoding='utf-8')
  baseline('ok','2026-11-02T08:50:07');baseline('oldbase','2026-11-02T09:00:07');baseline('blocked','2026-11-02T09:05:07')
  return files

 def case(self,name,reqs):
  self.base(name);self.twin(name,name+'py',name+'rs')
  py=self.py(D.DIAG_ASK,name+'py',json.dumps(reqs),D.NOW);rs=self.rust(name+'rs',reqs)
  out=[]
  for i,(q,p,x) in enumerate(zip(reqs,py,rs)):
   what=f'{i}: {q["path"]} {q.get("body","")[:80]}'
   self.assertNotEqual(x['status'],0,f'Rust が答えなかった: {what}')
   want=p['body'] if not isinstance(p['body'],str) else json.loads(p['body'])
   self.assertEqual(x['status'],p['status'],what)
   # 基準からの経過は Python が実際の時刻で数える（Rust は固定の時刻）ので、ここでは比べない（下の試験で値を確かめる）
   self.assertEqual([d for d in diff(json.loads(x['body']),want) if d[0] not in ('/baseline/age_minutes','/baseline/stale')],[],what)
   out.append(json.loads(x['body']))
  return out

 def test_options_states(self):
  ks=('ok','dup','norem','incompat','incompat_out','nocache','stale','nosurvey','nothing','notime','skew','blank','missing','crosstab_no','blocked','oldbase')
  r=self.case('st1',[opts(f'j_{k}') for k in ks])
  by=dict(zip(ks,r))
  self.assertTrue(by['ok']['column']['ok'] and by['ok']['row']['ok'] and by['ok']['grid']['ok'])
  self.assertEqual(by['ok']['axis_seconds'],5.0,'軸の読み直しの中央値（4・6・9.5・3 → 5.0）')
  self.assertIn('同じ名前の列',by['dup']['column']['why']);self.assertIn('外せる列が1本もありません',by['norem']['column']['why'])
  self.assertIn('錨',by['incompat']['column']['why']);self.assertTrue(by['incompat_out']['column']['ok'])
  self.assertTrue(by['nocache'].get('need_columns'));self.assertIn('更新',by['stale']['column']['why'])
  self.assertIn('見つかりません',by['missing']['error']) if '見つかりません' in by['missing'].get('error','') else self.assertTrue(by['missing']['error'])
  self.assertFalse(by['skew']['row']['ok']);self.assertIn('一か所に集まって',by['skew']['row']['why'])
  self.assertFalse(by['blank']['row']['ok']);self.assertIn('値が空の行',by['blank']['row']['why'])
  self.assertEqual(by['ok']['baseline']['stale'],True);self.assertEqual(by['oldbase']['baseline']['age_minutes'],5.0);self.assertEqual(by['blocked']['baseline']['age_minutes'],0.0)
  self.assertTrue(any(a['blocked'] for a in by['blocked']['row']['axes']))

 def test_options_row_parts(self):
  r=self.case('st2',[opts('j_ok',row_parts=p) for p in ('2','3','5','8','9','1','','x')[:7]]+[opts('j_skew',row_parts=4),opts('j_skew',row_parts=8)])
  self.assertEqual(len(r),9)

 def test_options_no_job(self):
  r=self.case('st3',[get('/api/split-trial/options'),get('/api/split-trial/options?job_id='),get('/api/split-trial/options?job_id=無い')])
  self.assertTrue(all(x['error']=='保存済みの対象を選んでください' for x in r))

 def test_odd_requests_go_to_python(self):
  self.base('st4');self.twin('st4','st4py','st4rs')
  rs=self.rust('st4rs',[opts('j_ok',row_parts='x')])
  self.assertEqual([x['status'] for x in rs],[0])

 def test_batch_refusals(self):
  b=lambda **d:post('/api/split-trial-batch',dict({'job_id':'j_ok'},**d))
  many=[f'軸{i}' for i in range(9)]
  r=self.case('st5',[post('/api/split-trial-batch',{}),b(job_id='無い'),b(shapes=[]),b(shapes=['x']),b(kind='axes'),b(kind='axes',axes=['']),
                     b(kind='axes',axes=many),b(shapes=['row'],axes=many),b(shapes=['column','row','grid'],axes=many),b(kind='axes',axes=many+['y'])])
  self.assertEqual(r[0]['error'],'保存済みの対象を選んでください')
  self.assertIn('測る対象がありません',r[2]['error']);self.assertIn('9本を指定',r[6]['error']);self.assertIn('9本を指定',r[7]['error']);self.assertIn('11本を指定',r[8]['error']);self.assertIn('10本を指定',r[-1]['error'])

 def test_batch_start_goes_to_python(self):
  self.base('st6');self.twin('st6','st6py','st6rs')
  b=lambda **d:post('/api/split-trial-batch',dict({'job_id':'j_ok'},**d))
  rs=self.rust('st6rs',[b(),b(kind='axes',axes=['工場']),b(shapes=['row'],axes=['工場','区分']),b(kind='axes',axes=['a']*8),b(parts='x'),b(shapes='column'),b(axes='abc')])
  self.assertEqual([x['status'] for x in rs],[0]*7,'始める場合・読み方が決まらない形は Python へ回す')


if __name__=='__main__':
 unittest.main()
