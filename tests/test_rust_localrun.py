"""手元のテキストから作る対象 1 件（desktop/core/src/localrun.rs。lib/api_worker.py の `local`）が、Python と同じ結果になるか。

実機の Navigator は要らない。同じ payload を、Python のワーカー（lib/api_worker.py）と Rust のワーカー（`datarelay-core --navi-worker`）へ流して比べる。
比べるもの: 結果の辞書（秒数・時刻を除く）・実行の記録 record・公開したファイルの中身・控えの並び・失敗の文。
Rust のワーカーで取れない対象（結合・クエリ・後処理・同時出力・正規表現の区切り）は、Rust が断ること（＝親は Python へ回す）も確かめる。
実行: python -m unittest tests.test_rust_localrun -v
"""
import json,os,re,subprocess,sys,tempfile,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path[:0]=[str(ROOT),str(ROOT/'lib'),str(ROOT/'tests')]
from test_rust_parity import core_exe  # noqa: E402
from test_rust_export import dump  # noqa: E402

NOW='2026-12-11T09:05:07'
SEED=r"""
import json,os,sys
sys.path[:0]=[sys.argv[1],sys.argv[1]+'/lib']
import app
from navi_textrun import save_text_layout
for l in json.loads(sys.stdin.read()):save_text_layout(l)
"""
VOLATILE=('elapsed','started_at','finished_at','duration','seconds')


def strip(v):
 if isinstance(v,dict):return {k:strip(x) for k,x in v.items() if not (k in VOLATILE or k.endswith('_seconds') or k.endswith('_at') or k=='wait_seconds')}
 if isinstance(v,list):return [strip(x) for x in v]
 return v


class LocalRunParityTest(unittest.TestCase):
 maxDiff=None

 def env(self,t,side):
  return dict(os.environ,NAVI_LOCAL_ROOT=str(t/side/'local'),NAVI_DATA_ROOT=str(t/side/'data'),NAVI_CONFIG_DIR=str(t/side/'data'/'Config'),
              PYTHONIOENCODING='utf-8',DATARELAY_FIXED_NOW=NOW,DATARELAY_PUBLISH_GRACE='0',DATARELAY_NO_BOOT='1',
              NAVI_WORKER_STATUS=str(t/side/'status.json'),NAVI_WORKER_RESULT=str(t/side/'result.json'))

 LAYOUT={'id':'L1','name':'見本','encoding':'cp932','unit':'byte','trim':'both','skip_head':0,'skip_tail':0,'skip_blank':True,'header_row':False,
         'mode':'delimited','delimiter':'comma','columns':[{'name':'コード','field':1,'type':'text'},{'name':'数量','field':2,'type':'integer'}]}

 def run_both(self,job=None,text=b'A,1\r\nB,2\r\nC,x\r\n',layouts=None,pre=None,make_text=True,settings=None):
  layouts=[self.LAYOUT] if layouts is None else layouts
  out={}
  with tempfile.TemporaryDirectory() as tmp:
   t=Path(tmp).resolve()
   (t/'in.txt').write_bytes(text) if make_text else None
   for side in ('py','rs'):
    b=t/side
    for d in ('out','work','backup','local','data/Config'):(b/d).mkdir(parents=True)
    if pre:pre(b)
    j=dict({'id':'j1','name':'手元','source':'text','text_path':str(t/'in.txt'),'layout_id':'L1','output_format':'csv','output_file':'out.csv','rne':'',
            'output_folder':str(b/'out'),'naming_mode':'fixed','enabled':True},**(job or {}))
    st={'backup_generations':3,'backup_enabled':True,'backup_retention_days':30,'backup_mode':'generations','reject_zero_rows':False}
    st.update(settings or {})
    cfg={'default_output_folder':str(b/'out'),'text_folder':str(t),'settings':st,'jobs':[],'text_layouts':layouts}
    case={'local':{'trigger':'manual','slot':1,'held':{'waited':0.0}},'job':j,'cfg':cfg,'work':str(b/'work'),'backup':str(b/'backup'),'job_index':1,'total_jobs':1}
    e=self.env(t,side);payload=b/'payload.json';payload.write_text(json.dumps(dict(case,program=str(ROOT)) if side=='rs' else case,ensure_ascii=False),encoding='utf-8')
    if side=='py':
     r=subprocess.run([sys.executable,'-c',SEED,str(ROOT)],input=json.dumps(layouts,ensure_ascii=False),capture_output=True,text=True,encoding='utf-8',env=e,timeout=300)
     if r.returncode:raise AssertionError(r.stderr[-2000:])
     r=subprocess.run([sys.executable,str(ROOT/'lib'/'api_worker.py'),str(payload)],capture_output=True,text=True,encoding='utf-8',env=e,timeout=300)
    else:
     r=subprocess.run([str(core_exe()),'--navi-worker',str(payload)],capture_output=True,text=True,encoding='utf-8',env=e,timeout=300)
    rf=b/'result.json'
    self.assertTrue(rf.is_file(),r.stderr[-2000:])
    res=json.loads(rf.read_text(encoding='utf-8'))
    files={}
    for sub in ('out','backup'):
     for p in sorted((b/sub).rglob('*')):
      if p.is_file():files[re.sub(r'_\d{8}_\d{6}','_<S>',f'{sub}/{p.relative_to(b/sub)}')]=(dump(p,'sqlite3') if p.suffix=='.sqlite3' else p.read_bytes().decode('utf-8','replace'))
    s=re.sub(r' / [0-9.]+秒','',json.dumps(strip(res),ensure_ascii=False).replace(str(b),'<B>').replace(str(t),'<T>').replace(str(b).replace('\\','\\\\'),'<B>').replace(str(t).replace('\\','\\\\'),'<T>'))
    out[side]=(json.loads(s),files,res)
  return out

 def same(self,**kw):
  o=self.run_both(**kw)
  self.assertEqual(o['rs'][0],o['py'][0],'結果の辞書')
  self.assertEqual(o['rs'][1],o['py'][1],'公開先と控えの中身')
  return o['py'][2]

 def test_basic(self):
  r=self.same()
  self.assertTrue(r['ok'] and r['record']['rows']==3,r)

 def test_formats(self):
  for fmt,ext in (('txt','.txt'),('sqlite3','.sqlite3')):
   r=self.same(job={'output_format':fmt,'output_file':'out'+ext,'table':'仕掛','sheet':'S'})
   self.assertTrue(r['ok'],r)

 def test_header_and_skip(self):
  lay=dict(self.LAYOUT,header_row=True,skip_head=1)
  self.same(layouts=[lay],text='memo\r\nコード,数量\r\nA,1\r\nB,2\r\n'.encode('cp932'))

 def test_backup_and_pending(self):
  def pre(b):
   (b/'out'/'out.csv').write_text('古い',encoding='utf-8')
  self.same(pre=pre)                                  # 既存の公開先は控えに残る
  def pre2(b):
   (b/'out'/'out.pending_20261201_000000.csv').write_text('保留',encoding='utf-8')
  self.same(pre=pre2)                                 # 保留は、抽出の前に入れる

 def test_failures(self):
  for kw in ({'make_text':False},{'layouts':[]},{'job':{'layout_id':''}}):
   o=self.run_both(**kw)
   self.assertEqual(o['rs'][0],o['py'][0],kw)
   self.assertFalse(o['py'][2]['ok'],kw)
  r=self.same(text=b'',settings={'reject_zero_rows':True})
  self.assertFalse(r['ok'])

 def test_refusals(self):
  """Rust のワーカーで取れない対象は、Rust が断る（親は Python のワーカーへ回す）"""
  for job in ({'source':'join'},{'source':'mquery'},{'post':{'kind':'x','enabled':True}},{'extra_formats':['txt']}):
   o=self.run_both(job=job)
   self.assertFalse(o['rs'][2]['ok'],job)
   self.assertIn('Rust のワーカーでは取れません',o['rs'][2]['error'],job)
