"""値ごとに別のワーカーを起こす親（desktop/core/src/variantsrun.rs・段 N4-15）が、Python の _variants_in_parallel・_variants_result（app.py）と
同じ結果になるか。

本物のワーカーは使わない。同じ形の見本のワーカー（lib/api_worker.py という名前の小さな Python）を置いた場所を作り、Python（split_worker_command を見本へ向ける）と
Rust（--base でその場所を渡す）に同じ指図を流して比べる。見本のワーカーは、値の名前で動きを変える（成功・失敗の結果・結果を書かずに終了・遅い）。
比べるもの: 返す辞書（秒数・全体の所要を除く）・進み具合の最初と最後の更新（状態・割合・詳細・値ごとの一覧）・実績の内訳（最も遅い秒・行数の合計）。
実行: python -m unittest tests.test_rust_variantsrun -v
"""
import json,os,re,subprocess,sys,tempfile,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path[:0]=[str(ROOT),str(ROOT/'lib'),str(ROOT/'tests')]
import golden  # noqa: E402
from test_rust_parity import core_exe  # noqa: E402

MOCK=r'''
import json,os,sys,time
p=json.load(open(sys.argv[1],encoding='utf-8'));j=p['job'];v=j['_variant_value'];n=len(v)
time.sleep({'遅':1.6,'中':0.8}.get(v,0))
note={}
if v=='ng':sys.exit(3)
res={'ok':True,'variant_results':[{'value':v,'ok':True,'rows':n*100,'target':'/o/'+v+'.csv','published':v!='未公開','pending':'保留' if v=='保留' else '','unchanged':False,'checked':True,'error':''}],
     'columns':3+n,'execute_seconds':1.25+n,'save_seconds':0.5,'query_rows':n*100,'variant_note':{'relax':('形'+v) if v in ('東京','名古屋') else '','restrict':'' ,'restrict_error':'絞れない' if v=='大阪' else ''}}
if v=='失敗':res={'ok':False,'error':'サーバーが拒否','variant_results':[{'value':v,'ok':False,'rows':0,'target':'','published':False,'pending':'','unchanged':False,'checked':True,'error':'サーバーが拒否'}]}
if v=='空':res={'ok':False,'error':'結果なし'}
json.dump(res,open(os.environ['NAVI_WORKER_RESULT'],'w',encoding='utf-8'),ensure_ascii=False)
'''

PY=r'''
import json,sys
from pathlib import Path
sys.path[:0]=[sys.argv[1],sys.argv[1]+'/lib']
import app
shim=sys.argv[2]
app.split_worker_command=lambda payload,pp:[sys.executable,shim,str(pp)]
ups=[]
app.update_parallel_line=lambda line,**k:ups.append({'state':k.get('state'),'percent':k.get('percent'),'phase':k.get('phase'),'detail':k.get('detail'),'variants':k.get('variants'),'has_elapsed':'elapsed' in k})
if sys.argv[3]=='cancel':app.cancel_requested.set()
c=json.loads(sys.stdin.read())
r=app._variants_in_parallel(c['job'],c['parts'],c['ov'],0,1,c['cfg'],'ok','',c['work'],Path(c['backup']),c['line'],c['rne'])
print(json.dumps({'result':r,'first':ups[0] if ups else None,'last':ups[-1] if ups else None},ensure_ascii=False,default=str))
'''


def clean(v):
 v=json.loads(json.dumps(v,ensure_ascii=False))
 r=v['result'];r.pop('elapsed',None)
 for k in ('result','error'):
  if isinstance(r.get(k),str):r[k]=re.sub(r' / [0-9.]+秒','',r[k])
 return v


class VariantsRunParityTest(unittest.TestCase):
 maxDiff=None

 def both(self,values,budget=2,cancel=False,cfg_extra=None):
  with tempfile.TemporaryDirectory() as td:
   t=Path(td).resolve();(t/'lib').mkdir();(t/'lib'/'api_worker.py').write_text(MOCK,encoding='utf-8');(t/'backup').mkdir()
   job={'id':'j1','name':'値ごと','output_format':'csv','output_file':'a.csv','_split_budget':budget}
   parts=[dict(job,_variant_value=v) for v in values]
   ov={'item':'拠点','values':list(values),'all':False,'rne_keys':[],'side_index':0}
   cfg=dict({'settings':{'api_worker_timeout_minutes':120}},**(cfg_extra or {}))
   def py_side():
    work=t/'py'/'work';work.mkdir(parents=True)
    c=dict(job=job,parts=parts,ov=ov,cfg=cfg,work=str(work),backup=str(t/'backup'),line='ライン 1',rne='/r/x.RNE')
    r=subprocess.run([sys.executable,'-c',PY,str(ROOT),str(t/'lib'/'api_worker.py'),'cancel' if cancel else 'run'],input=json.dumps(c,ensure_ascii=False),capture_output=True,text=True,encoding='utf-8',timeout=300,cwd=str(ROOT),
                     env=dict(os.environ,DATARELAY_NO_BOOT='1',PYTHONIOENCODING='utf-8'))
    if r.returncode:raise AssertionError(r.stderr[-2500:])
    return clean(json.loads(r.stdout.strip().split('\n')[-1]))
   # 段 9c: Python の側は、写し取った答えで比べる（Linux だけ。理由は tests/golden.py）
   py=golden.answer(__name__,'variants_parallel',{'values':values,'budget':budget,'cancel':cancel,'cfg':cfg},t,py_side,salt=PY+MOCK)
   work=t/'rs'/'work';work.mkdir(parents=True)
   c=dict(job=job,parts=parts,ov=ov,cfg=cfg,work=str(work),backup=str(t/'backup'),line='ライン 1',rne='/r/x.RNE')
   # Python は dde_work の下に variants_<時刻> を作る。Rust は渡した場所を作業場所にそのまま使う
   a=dict(c,python=sys.executable,base=str(t),user='ok',server='',cancel=cancel,job_index=0,total_jobs=1,work=str(work/'variants_x'))
   r=subprocess.run([str(core_exe()),'call'],input=json.dumps({'fn':'variants_parallel','args':a},ensure_ascii=False)+'\n',capture_output=True,text=True,encoding='utf-8',timeout=300)
   if r.returncode:raise AssertionError(r.stderr[-2500:])
   o=json.loads(r.stdout.strip().split('\n')[-1]);self.assertTrue(o['ok'],o);self.assertNotIn('unsure',o['result'],o)
   self.assertEqual(clean(o['result']),py,values)
   return py['result']

 def test_all_ok(self):
  r=self.both(['東京','大阪','名古屋'])
  self.assertTrue(r['ok']);self.assertEqual(r['rows'],sum(len(v)*100 for v in ['東京','大阪','名古屋']));self.assertEqual(r['variant_note']['relax'],'形東京');self.assertEqual(r['columns'],5)
  self.assertIn('サーバー側では絞れず',r['result'])

 def test_failures_and_pending(self):
  r=self.both(['東京','失敗','ng','空','保留','未公開'],budget=3)
  self.assertFalse(r['ok']);self.assertIn('失敗:',r['error']);self.assertEqual(r['pending'],'保留');self.assertFalse(r['published'])

 def test_limit_and_order(self):
  self.both(['遅','中','東京'],budget=1)
  self.both(['遅','中','東京'],budget=3)
  self.both(['東京'],budget=0)

 def test_long_text(self):
  self.both(['値ごとの長い名前%02d'%i for i in range(14)],budget=4)      # 詳細は 160 字までに切る

 def test_timeout_setting_and_cancel(self):
  self.both(['東京','大阪'],cfg_extra={'settings':{'api_worker_timeout_minutes':0}})
  self.both(['東京','遅'],cancel=True)
  self.both([])


if __name__=='__main__':unittest.main()
