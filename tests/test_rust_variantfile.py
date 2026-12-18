"""値 1 つぶんの 変換 → 公開（desktop/core/src/variantfile.rs・段 N4-16）が、Python の _variant_file（app.py）と同じ結果になるか。

値ごとのファイルを同時に作るときの鍵（番の鍵・共有の鍵。desktop/core/src/gates.rs）も、同じ入り口で使う。
Python: 本物の app._variant_file に、分けた中間 CSV と値ごとの対象を渡す。Rust: `datarelay-core call` の variant_file（variantfile.rs）。
比べるもの: 返す辞書・公開先と控えのファイルの並びと中身・通った段の並び・分けた中間 CSV と作業ファイルの後始末。
実行: python -m unittest tests.test_rust_variantfile -v
"""
import json,os,subprocess,sys,tempfile,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path[:0]=[str(ROOT),str(ROOT/'lib'),str(ROOT/'tests')]
from test_rust_parity import core_exe  # noqa: E402
from test_rust_export import dump  # noqa: E402
import golden  # noqa: E402

NOW='2026-12-11T09:05:07'

PY=r"""
import json,os,sys
sys.path[:0]=[sys.argv[1],sys.argv[1]+'/lib']
import app,navi_publish as P
from datetime import datetime
from pathlib import Path
class Fixed(datetime):
 @classmethod
 def now(cls,tz=None):return datetime.fromisoformat(os.environ['DATARELAY_FIXED_NOW'])
P.datetime=Fixed;P.MARK_GRACE_SECONDS=0.0
app.datetime=Fixed
c=json.loads(sys.stdin.read())
stages=[]
gate=app._variant_convert_gate();share=app._ShareGate(c['limit'])
r=app._variant_file(c['one'],{'path':c['part_path'],'rows':c['part_rows']},c['cfg'],backup=Path(c['backup']),local_export=Path(c['local_export']),stamp=c['stamp'],
                    expected_cols=c['expected_cols'],line=c['line'],report=lambda st,**k:stages.append(st),gate=gate.turn(0),share=share)
print(json.dumps({'result':r,'stages':stages},ensure_ascii=False,default=str))
"""


class VariantFileParityTest(unittest.TestCase):
 maxDiff=None

 def env(self,t,side):
  return dict(os.environ,NAVI_LOCAL_ROOT=str(t/side/'local'),NAVI_DATA_ROOT=str(t/side/'data'),NAVI_CONFIG_DIR=str(t/side/'data'/'Config'),
              PYTHONIOENCODING='utf-8',DATARELAY_FIXED_NOW=NOW,DATARELAY_PUBLISH_GRACE='0',DATARELAY_NO_BOOT='1')

 def one(self,fmt='csv',**kw):
  ext={'csv':'.csv','txt':'.txt','sqlite3':'.sqlite3','xlsx':'.xlsx'}[fmt]
  return dict({'id':'j1','name':'見本','rne':'cats.RNE','output_format':fmt,'output_file':'v_東京'+ext,'table':'仕掛','sheet':'S','naming_mode':'fixed','type':'詳細データ',
               '_variant_value':'東京','enabled':True},**kw)

 def pre_state(self,pre):
  """pre（先に置いておくファイル）の中身。Python の答えを写すときの鍵に入れる（pre の書き方が変われば鍵が変わる）。"""
  if not pre:return None
  with tempfile.TemporaryDirectory() as tmp:
   b=Path(tmp).resolve()
   for d in ('out','backup','export','local','data/Config'):(b/d).mkdir(parents=True)
   pre(b)
   return sorted((p.relative_to(b).as_posix(),p.read_bytes().hex()) for p in b.rglob('*') if p.is_file())

 def run_both(self,one,rows=None,pre=None,runs=1,cfg_settings=None,limit=1,header='品名,数量\n'):
  rows=['りんご,3','みかん,5','ぶどう,7'] if rows is None else rows
  with tempfile.TemporaryDirectory() as tmp:
   t=Path(tmp).resolve()
   def side_run(side):
    b=t/side
    for d in ('out','backup','export','local','data/Config'):(b/d).mkdir(parents=True)
    if pre:pre(b)
    cfg={'default_output_folder':str(b/'out'),'settings':dict({'backup_generations':3,'backup_enabled':True,'backup_retention_days':30,'backup_mode':'generations','reject_zero_rows':False},**(cfg_settings or {}))}
    outs=[]
    for n in range(runs):
     part=b/'export'/f'part_{n:02d}.csv';part.write_text(header+'\n'.join(rows)+('\n' if rows else ''),encoding='utf-8-sig')
     c={'one':dict(one,output_folder=str(b/'out')),'cfg':cfg,'part_path':str(part),'part_rows':len(rows),'backup':str(b/'backup'),'local_export':str(b/'export'),
        'stamp':'20261211_090507_000000_L1','expected_cols':2,'line':'ライン 1','limit':limit}
     if side=='py':
      r=subprocess.run([sys.executable,'-c',PY,str(ROOT)],input=json.dumps(c,ensure_ascii=False),capture_output=True,text=True,encoding='utf-8',timeout=300,cwd=str(ROOT),env=self.env(t,side))
      if r.returncode:raise AssertionError(r.stderr[-2500:])
      o=json.loads(r.stdout.strip().split('\n')[-1])
     else:
      r=subprocess.run([str(core_exe()),'call'],input=json.dumps({'fn':'variant_file','args':dict(c,base=str(ROOT))},ensure_ascii=False)+'\n',capture_output=True,text=True,encoding='utf-8',timeout=300,env=self.env(t,side))
      if r.returncode:raise AssertionError(r.stderr[-2500:])
      o=json.loads(r.stdout.strip().split('\n')[-1]);self.assertTrue(o['ok'],o)
      if 'unsure' in o['result']:return 'unsure'
      o=o['result']
     outs.append(o)
    s=json.dumps(outs,ensure_ascii=False)
    for form in (str(b),str(b).replace('\\','\\\\')):s=s.replace(form,'<B>')
    tree={}
    for sub in ('out','backup','export'):
     for p in sorted((b/sub).rglob('*')):
      if p.is_file():tree[f'{sub}/{p.relative_to(b/sub)}']=dump(p,{'.sqlite3':'sqlite3','.xlsx':'xlsx'}.get(p.suffix,'x')) if sub!='export' else 'x'
    return {'res':json.loads(s),'tree':tree}
   # 段 9b: Python の側（結果・通った段・公開先と控えのファイル）は、写し取った答えで比べる（Linux だけ。理由は tests/golden.py）
   case={'one':one,'rows':rows,'pre':self.pre_state(pre),'runs':runs,'cfg_settings':cfg_settings,'limit':limit,'header':header}
   py=golden.answer(__name__,'variant_file',case,t,lambda:side_run('py'),salt=PY,restore=False)
   rs=side_run('rs')
   if rs=='unsure':return 'unsure'
   rs=golden.rt(rs)
   self.assertEqual(rs['res'],py['res'],'結果と通った段')
   self.assertEqual(rs['tree'],py['tree'],'公開先・控え・作業場所のファイル')
   return py['res']

 def test_formats(self):
  for fmt in ('csv','txt','sqlite3','xlsx'):
   o=self.run_both(self.one(fmt))
   r=o[0]['result']
   self.assertTrue(r['ok'] and r['rows']==3 and r['published'],o)
   self.assertEqual(o[0]['stages'],['scan','convert_start','convert','publish'])

 def test_cleans_up_the_split_file(self):
  with tempfile.TemporaryDirectory() as tmp:
   o=self.run_both(self.one())
   self.assertTrue(o[0]['result']['ok'])

 def test_unchanged_and_skip(self):
  o=self.run_both(self.one(skip_if_unchanged=True),runs=2)
  self.assertFalse(o[0]['result']['unchanged']);self.assertTrue(o[1]['result']['unchanged']);self.assertEqual(o[1]['stages'],['scan','convert_start','unchanged'])
  self.run_both(self.one(skip_if_unchanged=False),runs=2)

 def test_backup_and_pending(self):
  def pre(b):(b/'out'/'v_東京.csv').write_text('古い',encoding='utf-8')
  self.run_both(self.one(),pre=pre,runs=3)
  def pre2(b):
   pre(b);(b/'out'/'v_東京.pending_20261201_000000.csv').write_text('保留',encoding='utf-8')
  self.run_both(self.one(),pre=pre2)
  for st in ({'backup_enabled':False},{'backup_generations':1},{'backup_mode':'days','backup_retention_days':20}):
   self.run_both(self.one(),pre=pre,runs=3,cfg_settings=st)

 def test_failures(self):
  o=self.run_both(self.one(output_format='Excel',output_file='v_東京.csv'))
  self.assertFalse(o[0]['result']['ok']);self.assertEqual(o[0]['result']['rows'],3);self.assertIn('出力形式不一致',o[0]['result']['error'])
  o=self.run_both(self.one(),rows=[],cfg_settings={'reject_zero_rows':True})
  self.assertFalse(o[0]['result']['ok'])
  self.run_both(self.one(),rows=[])                       # 0 件でも出す設定なら出す

 def test_share_limit(self):
  self.run_both(self.one(),limit=1)
  self.run_both(self.one(),limit=4)

 def test_post_and_extras(self):
  """後処理（値ごとのファイルに当てる）・同時出力（値ごとのファイルから残りの形式も作る）。通った段（post・extras）まで Python と同じ"""
  o=self.run_both(self.one(post={'enabled':True,'mode':'steps','steps':[{'op':'sort','keys':[['数量','desc']]}]}))
  self.assertTrue(o[0]['result']['ok'] and o[0]['result']['rows']==3,o);self.assertEqual(o[0]['stages'][:2],['scan','post'],o)
  o=self.run_both(self.one(extra_formats=['txt','sqlite3']))
  self.assertTrue(o[0]['result']['ok'],o);self.assertIn('extras',o[0]['stages'])
  o=self.run_both(self.one('xlsx',post={'enabled':True,'mode':'steps','steps':[{'op':'select','columns':['数量']}]},extra_formats=['csv']))
  self.assertTrue(o[0]['result']['ok'],o)
  o=self.run_both(self.one(post={'enabled':True,'mode':'steps','steps':[{'op':'select','columns':['無い列']}]}))      # 後処理の失敗は、その値の失敗
  self.assertFalse(o[0]['result']['ok'],o)

 def test_undecidable_extras_still_go_to_python(self):
  self.assertEqual(self.run_both(self.one(extra_formats=5)),'unsure')


if __name__=='__main__':unittest.main()
