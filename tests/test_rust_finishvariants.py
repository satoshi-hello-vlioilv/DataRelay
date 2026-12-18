"""まとめて受け取った中間 CSV を値ごとに分けて 変換 → 公開 する（desktop/core/src/finishvariants.rs・段 N4-18）が、Python の _finish_variants（app.py）と同じになるか。

比べるもの: 返す辞書（秒数を除く）・note・公開先と控えのファイルの並びと中身・作業場所の後始末・進み具合の更新（値が 1 つなら全部の並び。
複数の値は同時に進むので更新の順は決まらないため、最初と最後と、値ごとの最後の様子）。
実行: python -m unittest tests.test_rust_finishvariants -v
"""
import json,os,re,subprocess,sys,tempfile,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path[:0]=[str(ROOT),str(ROOT/'lib'),str(ROOT/'tests')]
import golden  # noqa: E402
from test_rust_parity import core_exe  # noqa: E402
from test_rust_export import dump  # noqa: E402

NOW='2026-12-11T09:05:07'

PY=r"""
import json,os,sys,time
sys.path[:0]=[sys.argv[1],sys.argv[1]+'/lib']
import app,navi_publish as P
from datetime import datetime
from pathlib import Path
class Fixed(datetime):
 @classmethod
 def now(cls,tz=None):return datetime.fromisoformat(os.environ['DATARELAY_FIXED_NOW'])
P.datetime=Fixed;P.MARK_GRACE_SECONDS=0.0
app.datetime=Fixed
ups=[]
app.update_parallel_line=lambda line,**k:ups.append({'state':k.get('state'),'percent':k.get('percent'),'phase':k.get('phase'),'detail':k.get('detail'),'variants':k.get('variants'),'has_elapsed':'elapsed' in k})
c=json.loads(sys.stdin.read())
j=c['job']
try:
 r=app._finish_variants(j,c['cfg'],intermediate=Path(c['intermediate']),backup=Path(c['backup']),local_export=Path(c['local_export']),stamp=c['stamp'],fmt='csv',extras=[],
                        expected_cols=c['expected_cols'],job_started=time.perf_counter(),line=c['line'],note=c['note'],rp=c['rp'],run_metrics=c['metrics'])
 out={'result':r,'note':c['note'],'updates':ups}
except Exception as e:out={'error':str(e),'note':c['note'],'updates':ups}
print(json.dumps(out,ensure_ascii=False,default=str))
"""


BOOT="import json,sys;sys.path[:0]=[sys.argv[1],sys.argv[1]+'/lib'];import app;c=json.loads(sys.stdin.read());print(json.dumps(app.variant_jobs(c['job'],c['cfg']),ensure_ascii=False))"


def lastof(us):   # 値ごとの最後の様子（済・失敗）
 return sorted({json.dumps(v,ensure_ascii=False,sort_keys=True) for u in us for v in u['variants'] if v['state'] in('ok','ng')})


def shape(o):
 """比べる形に絞る。複数の値は同時に進むので、更新の途中の順・中身は流すたびに違う（写しに残すと取り直すたびに割れる）。
 最初と最後と、値ごとの最後の様子と、更新の数だけを残す（値が 1 つなら全部の並び）。"""
 o=dict(o);us=o.get('updates') or []
 if len((o.get('result') or {}).get('variant_results',[]))>1:o['updates']={'first':us[:1],'last':us[-1:],'lastof':lastof(us),'n':len(us)}
 return o


def clean(o):
 o=json.loads(json.dumps(o,ensure_ascii=False))
 r=o.get('result')
 if r:
  r.pop('elapsed',None)
  for k in ('result','error'):
   if isinstance(r.get(k),str):r[k]=re.sub(r' / [0-9.]+秒','',r[k])
 return o


class FinishVariantsParityTest(unittest.TestCase):
 maxDiff=None

 def env(self,t,side):
  return dict(os.environ,NAVI_LOCAL_ROOT=str(t/side/'local'),NAVI_DATA_ROOT=str(t/side/'data'),NAVI_CONFIG_DIR=str(t/side/'data'/'Config'),
              PYTHONIOENCODING='utf-8',DATARELAY_FIXED_NOW=NOW,DATARELAY_PUBLISH_GRACE='0',DATARELAY_NO_BOOT='1')

 def both(self,rows,values,every=False,rne_keys=None,item='拠点',header='拠点,品名,数量\n',pattern='v_{値}',budget=2,pre=None,job_extra=None,settings=None):
  with tempfile.TemporaryDirectory() as tmp:
   t=Path(tmp).resolve()
   def setup(side):
    b=t/side
    for d in ('out','backup','export','local','data/Config'):(b/d).mkdir(parents=True)
    if pre:pre(b)
    mid=b/'export'/'mid.csv';mid.write_bytes((header+''.join(r+'\n' for r in rows)).encode('cp932'))
    var={'enabled':True,'item':item,'scope':'all' if every else 'listed','values':[] if every else values,'pattern':pattern,'folder':'','method':'combined'}
    j=dict({'id':'j1','name':'見本','rne':'cats.RNE','output_format':'csv','output_file':'out.csv','output_folder':str(b/'out'),'table':'仕掛','sheet':'S','naming_mode':'fixed',
            'type':'詳細データ','variants':var,'_split_budget':budget},**(job_extra or {}))
    cfg={'rne_folder':str(t),'default_output_folder':str(b/'out'),'settings':dict({'backup_generations':3,'backup_enabled':True,'backup_retention_days':30,'backup_mode':'generations','reject_zero_rows':False},**(settings or {}))}
    ov={'item':item,'values':[] if every else list(values),'all':every,'rne_keys':list(rne_keys if rne_keys is not None else values),'side_index':0}
    # Python で値ごとの 1 回ぶんの対象を作り、同じ物を Rust へも渡す（出てきた値すべてのときは、Rust が出てきた値から自分で作る）。これも写し取った Python の答え
    def boot_live():
     boot=subprocess.run([sys.executable,'-c',BOOT,str(ROOT)],input=json.dumps({'job':j,'cfg':cfg},ensure_ascii=False),capture_output=True,text=True,encoding='utf-8',env=self.env(t,side),cwd=str(ROOT),timeout=120)
     return json.loads(boot.stdout.strip().splitlines()[-1])
    parts=[] if every else golden.answer(__name__,'variant_jobs',{'job':j,'cfg':cfg},t,boot_live,salt=BOOT)
    jj=dict(j,_cond_override=ov,_variant_parts=parts)
    c={'job':jj,'cfg':cfg,'intermediate':str(mid),'backup':str(b/'backup'),'local_export':str(b/'export'),'stamp':'20261211_090507_000000_L1','expected_cols':3,
       'line':'ライン 1','rp':'/r/cats.RNE','note':{'relax':'形','restrict':''},'metrics':{'execute_seconds':1.5}}
    return b,c
   def normal(b,o):
    s=json.dumps(clean(o),ensure_ascii=False)
    for form in (str(b),str(b).replace('\\','\\\\')):s=s.replace(form,'<B>')
    return json.loads(s)
   def tree(b):
    out={}
    for sub in ('out','backup','export'):
     for p in sorted((b/sub).rglob('*')):
      if p.is_file():out[f'{sub}/{p.relative_to(b/sub)}']=dump(p,'x') if sub!='export' else 'x'
    return out
   def py_side():
    b,c=setup('py')
    r=subprocess.run([sys.executable,'-c',PY,str(ROOT)],input=json.dumps(c,ensure_ascii=False),capture_output=True,text=True,encoding='utf-8',timeout=300,cwd=str(ROOT),env=self.env(t,'py'))
    if r.returncode:raise AssertionError(r.stderr[-2500:])
    return {'o':shape(normal(b,json.loads(r.stdout.strip().split('\n')[-1]))),'tree':tree(b)}
   rb,rc=setup('rs')
   # 段 9c: Python の側は、写し取った答えで比べる（Linux だけ。理由は tests/golden.py）。頼みに、置いた材料の控えを入れる
   g=golden.answer(__name__,'finish_variants',{'rows':rows,'values':values,'every':every,'rne_keys':rne_keys,'item':item,'header':header,'pattern':pattern,'budget':budget,
                                                'job_extra':job_extra,'settings':settings,'state':golden.fs_state(rb,skip=('local','data'))},t,py_side,salt=PY+BOOT,restore=False)
   r=subprocess.run([str(core_exe()),'call'],input=json.dumps({'fn':'finish_variants','args':dict(rc,base=str(ROOT),fmt='csv')},ensure_ascii=False)+'\n',capture_output=True,text=True,encoding='utf-8',timeout=300,env=self.env(t,'rs'))
   if r.returncode:raise AssertionError(r.stderr[-2500:])
   o=json.loads(r.stdout.strip().split('\n')[-1]);self.assertTrue(o['ok'],o);o=o['result']
   self.assertNotIn('unsure',o,o);o.pop('log',None)
   py,rs=g['o'],shape(normal(rb,o))
   self.assertEqual(rs.get('result'),py.get('result'),'結果');self.assertEqual(rs.get('error'),py.get('error'),'失敗の文');self.assertEqual(rs['note'],py['note'],'note')
   pu,ru=py['updates'],rs['updates']
   if isinstance(pu,dict):
    self.assertEqual(ru['first'],pu['first'],'最初の更新');self.assertEqual(ru['last'],pu['last'],'最後の更新')
    self.assertEqual(ru['lastof'],pu['lastof'],'値ごとの最後の様子');self.assertEqual(ru['n'],pu['n'],'更新の数')
   else:
    self.assertEqual(ru,pu,'更新の全部')
   self.assertEqual(golden.rt(tree(rb)),g['tree'],'公開先・控え・作業場所のファイル')
   return py

 ROWS=['東京,りんご,3','大阪,みかん,5','名古屋,ぶどう,7','東京,もも,2','福岡,なし,1']

 def test_listed_values(self):
  o=self.both(self.ROWS,['東京','大阪','名古屋'],rne_keys=['東京','大阪','名古屋'])
  r=o['result'];self.assertTrue(r['ok']);self.assertEqual(r['rows'],4);self.assertEqual(r['variant_method'],'combined');self.assertEqual(r['variant_lines'],3)

 def test_one_value_is_sequential(self):
  o=self.both(self.ROWS,['東京'],rne_keys=['東京'])
  self.assertTrue(o['result']['ok']);self.assertGreater(len(o['updates']),4)

 def test_everything(self):
  o=self.both(self.ROWS,[],every=True,rne_keys=['東京'])
  self.assertTrue(o['result']['ok']);self.assertEqual(len(o['result']['variant_results']),4)

 def test_everything_unsure_relax(self):
  o=self.both(['東京,りんご,3','東京,みかん,5'],[],every=True,rne_keys=['東京'])
  self.assertIn('relax_unsure',o['note'])

 def test_failures(self):
  o=self.both(self.ROWS,['東京','大阪'],item='無い列',rne_keys=['東京','大阪']);self.assertIn('列が無い',o['error'])
  o=self.both(['東京,りんご,3'],['大阪'],rne_keys=['東京']);self.assertIn('外せず',o['error'])
  o=self.both([],[],every=True,rne_keys=[]);self.assertIn('1つも出てきませんでした',o['error'])

 def test_blank_and_empty_values(self):
  o=self.both([',あ,1',' ,い,2']+self.ROWS,['東京','無い'],rne_keys=['東京','無い'])
  self.assertTrue(o['result']['ok']);self.assertEqual(o['note'].get('blank'),2)

 def test_pending_and_backup(self):
  def pre(b):
   (b/'out'/'v_東京.csv').write_text('古い',encoding='utf-8');(b/'out'/'v_大阪.pending_20261201_000000.csv').write_text('保留',encoding='utf-8')
  self.both(self.ROWS,['東京','大阪'],rne_keys=['東京','大阪'],pre=pre)

 def test_share_limit_and_many_values(self):
  vals=['値%02d'%i for i in range(12)]
  rows=[f'{v},x,{i}' for i,v in enumerate(vals)]
  o=self.both(rows,vals,rne_keys=vals,budget=1);self.assertEqual(o['result']['variant_share_limit'],1)
  self.both(rows,vals,rne_keys=vals,budget=4)

 def test_not_handled_yet(self):
  """同時出力の形式を決められない対象は、Rust では仕上げられない（後処理・同時出力は値ごとのファイルで当てる。tests/test_rust_variantfile.py）"""
  with tempfile.TemporaryDirectory() as tmp:
   t=Path(tmp)
   c={'job':{'name':'見本','extra_formats':5,'_cond_override':{'item':'拠点','values':['東京']},'_variant_parts':[]},'cfg':{},'intermediate':str(t/'m.csv'),'backup':str(t),'local_export':str(t),
      'stamp':'s','expected_cols':1,'line':'L','rp':'','note':{},'metrics':{},'base':str(ROOT),'fmt':'csv'}
   r=subprocess.run([str(core_exe()),'call'],input=json.dumps({'fn':'finish_variants','args':c},ensure_ascii=False)+'\n',capture_output=True,text=True,encoding='utf-8',env=self.env(t,'rs'),timeout=60)
   self.assertTrue(json.loads(r.stdout.strip().split('\n')[-1])['result'].get('unsure'))


if __name__=='__main__':unittest.main()
