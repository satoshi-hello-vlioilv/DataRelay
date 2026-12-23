"""手元のテキストから作る対象 1 件（desktop/core/src/localrun.rs。lib/api_worker.py の `local`）が、Python と同じ結果になるか。

実機の Navigator は要らない。同じ payload を、Python のワーカー（lib/api_worker.py）と Rust のワーカー（`datarelay-core --navi-worker`）へ流して比べる。
比べるもの: 結果の辞書（秒数・時刻を除く）・実行の記録 record・公開したファイルの中身・控えの並び・失敗の文。
後処理（手順・M の式・クエリで選ぶ）は Rust も当てる（Python と同じ結果）。同時出力（主の形式を公開したあと、同じ中間データから残りの形式も作る）も Rust が仕上げる（2.186.0〜）。Rust のワーカーで取れない対象（ACCESS を含む同時出力・正規表現の区切り）は、Rust が断ること（＝親は Python へ回す）も確かめる。
実行: python -m unittest tests.test_rust_localrun -v
"""
import json,os,re,subprocess,sys,tempfile,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path[:0]=[str(ROOT),str(ROOT/'lib'),str(ROOT/'tests')]
from test_rust_parity import core_exe  # noqa: E402
from test_rust_export import dump  # noqa: E402
import golden  # noqa: E402

NOW='2026-12-11T09:05:07'
SEED=r"""
import json,os,sys
sys.path[:0]=[sys.argv[1],sys.argv[1]+'/lib']
import app
from navi_textrun import save_text_layout
from navi_joinrun import save_join_recipe
from navi_mrun import save_m_query
d=json.loads(sys.stdin.read())
for l in d['layouts']:save_text_layout(l)
for r in d['recipes']:save_join_recipe(r)
for q in d['queries']:save_m_query(q)
"""
VOLATILE=('elapsed','started_at','finished_at','duration','seconds')


def strip(v):
 if isinstance(v,dict):return {k:strip(x) for k,x in v.items() if not (k in VOLATILE or k.endswith('_seconds') or k.endswith('_at') or k in ('wait_seconds','m_elapsed'))}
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

 def run_both(self,job=None,text=b'A,1\r\nB,2\r\nC,x\r\n',layouts=None,pre=None,make_text=True,settings=None,recipes=None,queries=None,files=None,os_native=False):
  """os_native: 答えが OS の動きで変わる試験（公開先をフォルダーにして断つ、など）。写しは Linux の答えなので、Linux 以外では生の Python の答えと比べる（写しの道では取れない）"""
  layouts=[self.LAYOUT] if layouts is None else layouts
  out={}
  with tempfile.TemporaryDirectory() as tmp:
   t=Path(tmp).resolve()
   (t/'in.txt').write_bytes(text) if make_text else None
   for fname,data in (files or {}).items():(t/fname).write_bytes(data)
   fill=lambda x:json.loads(json.dumps(x).replace('<T>',str(t).replace('\\','\\\\')))   # 材料の場所（<T> を一時フォルダーに）
   recipes=fill(recipes or []);queries=fill(queries or [])
   for side in ('py','rs'):
    b=t/side
    for d in ('out','work','backup','local','data/Config'):(b/d).mkdir(parents=True)
    if pre:pre(b)
    j=dict({'id':'j1','name':'手元','source':'text','text_path':str(t/'in.txt'),'layout_id':'L1','output_format':'csv','output_file':'out.csv','rne':'',
            'output_folder':str(b/'out'),'naming_mode':'fixed','enabled':True},**(job or {}))
    st={'backup_generations':3,'backup_enabled':True,'backup_retention_days':30,'backup_mode':'generations','reject_zero_rows':False}
    st.update(settings or {})
    cfg={'default_output_folder':str(b/'out'),'text_folder':str(t),'settings':st,'jobs':[],'text_layouts':layouts,'join_recipes':recipes,'m_queries':queries}
    case={'local':{'trigger':'manual','slot':1,'held':{'waited':0.0}},'job':j,'cfg':cfg,'work':str(b/'work'),'backup':str(b/'backup'),'job_index':1,'total_jobs':1}
    pre_state=golden.tree_state(b,mtime=False)   # 動かす前の置き場の中身（pre が置いた物）。Python の答えを決める入力
    e=self.env(t,side);payload=b/'payload.json';payload.write_text(json.dumps(dict(case,program=str(ROOT)) if side=='rs' else case,ensure_ascii=False),encoding='utf-8')
    def collect(r,b=b):
     rf=b/'result.json'
     self.assertTrue(rf.is_file(),r.stderr[-2000:])
     res=json.loads(rf.read_text(encoding='utf-8'))
     files={}
     for sub in ('out','backup'):
      for p in sorted((b/sub).rglob('*')):
       if p.is_file():files[re.sub(r'_\d{8}_\d{6}','_<S>',f'{sub}/{p.relative_to(b/sub)}')]=(dump(p,'sqlite3') if p.suffix=='.sqlite3' else dump(p,'xlsx') if p.suffix=='.xlsx' else p.read_bytes().decode('utf-8','replace'))   # XLSX は ZIP の時刻が違うので、中身で比べる
     s=re.sub(r' / [0-9.]+秒','',json.dumps(strip(res),ensure_ascii=False).replace(str(b),'<B>').replace(str(t),'<T>').replace(str(b).replace('\\','\\\\'),'<B>').replace(str(t).replace('\\','\\\\'),'<T>'))
     return {'n':json.loads(s),'files':files,'res':json.loads(re.sub(r' / [0-9.]+秒','',json.dumps(strip(res),ensure_ascii=False)))}   # 流すたびに変わる値（秒・時刻）は、写しにも試験が見る値にも残さない
    if side=='py':
     def live(e=e,payload=payload):
      r=subprocess.run([sys.executable,'-c',SEED,str(ROOT)],input=json.dumps({'layouts':layouts,'recipes':recipes,'queries':queries},ensure_ascii=False),capture_output=True,text=True,encoding='utf-8',env=e,timeout=300)
      if r.returncode:raise AssertionError(r.stderr[-2000:])
      r=subprocess.run([sys.executable,str(ROOT/'lib'/'api_worker.py'),str(payload)],capture_output=True,text=True,encoding='utf-8',env=e,timeout=300)
      return collect(r)
     # 段 9i: Python のワーカーの答え（結果の辞書・公開先と控えの中身）は、写し取った答えを使う（tests/parity/expected/test_rust_localrun.json.gz）。
     # 頼み = payload・材料（読取マスタ・結合・クエリ）・置いた入力（一時フォルダー直下の入力ファイルと、pre が置き場へ置いた物）
     if os_native and not golden.same_os(__name__.split('.')[-1]):v=golden.rt(live())   # この OS の Python の答え（写しは Linux の動き）
     else:v=golden.answer(__name__,'run',{'case':case,'layouts':layouts,'recipes':recipes,'queries':queries,'inputs':golden.tree_state(t,mtime=False,skip=('py','rs'),zipmode=True),'pre':pre_state},t,live,restore=False)   # 比べる形（n）は、自分で <T>・<B> に直してある。<T> を戻さない
    else:
     r=subprocess.run([str(core_exe()),'--navi-worker',str(payload)],capture_output=True,text=True,encoding='utf-8',env=e,timeout=300)
     v=golden.rt(collect(r))   # 写した答えと同じ形（タプル→配列）にそろえる
    out[side]=(v['n'],v['files'],v['res'])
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
  for job in ({'extra_formats':['accdb']},{'extra_formats':5}):   # 形式を決められない対象も。ACCESS は Access（COM）を起こす。Rust が起こさない PC では Python のワーカー
   o=self.run_both(job=job)
   self.assertFalse(o['rs'][2]['ok'],job)
   self.assertIn('Rust のワーカーでは取れません',o['rs'][2]['error'],job)

 # ---- 同時出力（finish.rs の publish_extras。2.186.0〜）----------------------------
 def test_extra_formats_on_text(self):
  """手元のテキストの同時出力: 主の形式を公開したあと、同じ中間 CSV から残りの形式も作って公開する。公開先・控えの中身と、結果の 1 行まで Python と同じ"""
  r=self.same(job={'extra_formats':['txt','sqlite3'],'table':'仕掛','sheet':'S'})
  self.assertTrue(r['ok'],r);self.assertIn('同時出力 2/2形式（TXT・SQLite3）',r['detail'])
  for primary,ext,extras in (('xlsx','.xlsx',['csv']),('sqlite3','.sqlite3',['xlsx','txt','csv']),('txt','.txt',['xlsx'])):
   r=self.same(job={'output_format':primary,'output_file':'out'+ext,'table':'仕掛','sheet':'S','extra_formats':extras})
   self.assertTrue(r['ok'],r);self.assertIn('同時出力 %d/%d形式'%(len(extras),len(extras)),r['detail'])
  # 主と重なる形式・読めない形式は落とす
  r=self.same(job={'extra_formats':['csv','txt','無い']});self.assertIn('同時出力 1/1形式（TXT）',r['detail'])

 def test_extra_formats_backup_and_pending(self):
  """同時出力の公開先にも、控え・保留の適用が同じに効く。前回と同じなら更新しない（skip_if_unchanged）は、同時出力があれば止めない"""
  def pre(b):
   (b/'out'/'out.csv').write_text('古い',encoding='utf-8');(b/'out'/'out.txt').write_text('古い',encoding='utf-8')
   (b/'out'/'out.pending_20261201_000000.txt').write_text('保留',encoding='utf-8')
  self.same(job={'extra_formats':['txt']},pre=pre)
  r=self.same(job={'extra_formats':['txt'],'skip_if_unchanged':True});self.assertFalse(r['job_result']['unchanged'])

 def test_extra_formats_failure(self):
  """同時出力の 1 つが公開できなくても、主の出力と残りは続ける。公開先をフォルダーにして公開できなくする。
  結果は OS で違う（Linux: 失敗 TXT。Windows: フォルダーを使用中と見て更新保留 TXT）。どちらの OS でも Python と Rust が同じ答えになること〈突き合わせ〉と、OS ごとの形を確かめる"""
  def pre(b):(b/'out'/'out.txt').mkdir()
  r=self.same(job={'extra_formats':['txt','sqlite3'],'table':'仕掛','sheet':'S'},pre=pre,os_native=True)
  self.assertTrue(r['ok'],r)
  self.assertIn('更新保留 TXT' if os.name=='nt' else '失敗 TXT',r['detail'])
  self.assertIn('同時出力 ',r['detail'])             # 残りの SQLite3 は続く

 def test_extra_formats_with_post_and_sources(self):
  """後処理・結合・クエリと同時出力を重ねても、Python と同じ"""
  r=self.same(job={'extra_formats':['txt'],'post':{'enabled':True,'mode':'steps','steps':[{'op':'sort','keys':[['数量','desc']]}]}})
  self.assertIn('同時出力 1/1形式',r['detail']);self.assertIn('後処理 ',r['detail'])
  r=self.same(job={'source':'mquery','query_id':'Q1','extra_formats':['txt','sqlite3'],'table':'結果','sheet':'S'},queries=[self.query('let S=#table({"A"},{{"1"}}) in S')])
  self.assertIn('同時出力 2/2形式',r['detail'])

 # ---- 結合（source=join）----------------------------------------------------
 AB={'a.csv':'コード,品名\r\nA,りんご\r\nB,みかん\r\nC,ぶどう\r\n'.encode('cp932'),
     'b.csv':'コード,数量\r\nA,10\r\nA,11\r\nB,20\r\nD,40\r\n'.encode('cp932')}

 def recipe(self,srcs,joins=None,columns=None,rid='R1',name='結合1'):
  s=[dict({'alias':'ABCDEFGH'[i],'name':'','path':'','format':'csv','table':'','sheet':'','layout_id':''},**x) for i,x in enumerate(srcs)]
  j=joins or [{'type':'inner','keys':[{'left':'コード','right':'コード'}]} for _ in s[1:]]
  return {'id':rid,'name':name,'description':'','sources':s,'joins':j,'columns':columns or [],'updated_at':''}

 def join(self,recipe,job=None,**kw):
  return self.same(job=dict({'source':'join','recipe_id':recipe['id']},**(job or {})),recipes=[recipe],**kw)

 def two(self,**kw):
  return self.recipe([{'path':'<T>/a.csv'},{'path':'<T>/b.csv'}],**kw)

 def test_join_types(self):
  for kind in ('inner','left'):
   r=self.join(self.two(joins=[{'type':kind,'keys':[{'left':'コード','right':'コード'}]}]),files=self.AB)
   self.assertTrue(r['ok'],r)
   self.assertEqual(r['record']['rows'],3 if kind=='inner' else 4,r)       # 右に同じキーが 2 件ある A は 2 行になる
   self.assertEqual(r['record']['metrics']['join_sources'],2)

 def test_join_columns_and_formats(self):
  cols=[{'source':'A','name':'品名','as':'名前'},{'source':'B','name':'数量','as':''}]
  for fmt,ext in (('csv','.csv'),('txt','.txt'),('sqlite3','.sqlite3')):
   r=self.join(self.two(columns=cols),job={'output_format':fmt,'output_file':'j'+ext,'table':'結合'},files=self.AB)
   self.assertTrue(r['ok'],r)

 def test_join_three_and_two_keys(self):
  files=dict(self.AB,**{'c.csv':'コード,品名,色\r\nA,りんご,赤\r\nB,みかん,橙\r\n'.encode('utf-8-sig')})
  rec=self.recipe([{'path':'<T>/a.csv'},{'path':'<T>/b.csv'},{'path':'<T>/c.csv'}],
                  joins=[{'type':'left','keys':[{'left':'コード','right':'コード'}]},
                         {'type':'left','keys':[{'left':'コード','right':'コード'},{'left':'品名','right':'品名'}]}])
  self.assertTrue(self.join(rec,files=files)['ok'])

 def test_join_sqlite_and_fixed_sources(self):
  import sqlite3
  con=sqlite3.connect(':memory:');con.execute('CREATE TABLE 在庫 (コード TEXT, 在庫 INTEGER)');con.executemany('INSERT INTO 在庫 VALUES(?,?)',[('A',5),('B',6),('Z',9)])
  blob=con.serialize();con.close()
  rec=self.recipe([{'path':'<T>/a.csv'},{'path':'<T>/z.sqlite3','format':'sqlite3','table':'在庫'},{'path':'<T>/in.txt','format':'fixed','layout_id':'L1'}],
                  joins=[{'type':'left','keys':[{'left':'コード','right':'コード'}]},{'type':'left','keys':[{'left':'コード','right':'コード'}]}])
  r=self.join(rec,files=dict(self.AB,**{'z.sqlite3':blob}))
  self.assertTrue(r['ok'],r)

 def test_join_failures(self):
  for kw in ({'recipes':[]},{'files':{'a.csv':self.AB['a.csv']}},{'job':{'recipe_id':''}},{'files':self.AB,'settings':{'reject_zero_rows':True},'nomatch':True}):
   rec=self.two(joins=[{'type':'inner','keys':[{'left':'コード','right':'品名'}]}]) if kw.pop('nomatch',False) else self.two()
   job=dict({'source':'join','recipe_id':'R1'},**kw.pop('job',{}))
   kw.setdefault('recipes',[rec])
   o=self.run_both(job=job,**kw)
   self.assertEqual(o['rs'][0],o['py'][0],kw)
   self.assertFalse(o['py'][2]['ok'],kw)

 def test_join_excel_full_and_relative_sources(self):
  """EXCEL の材料・「どちらも全部残す」・テキストの置き場からの相対の固定長。"""
  import io
  from datetime import date
  from openpyxl import Workbook
  wb=Workbook();ws=wb.active;ws.title='表';[ws.append(v) for v in (['コード','数量','日'],['A',10,date(2026,1,5)],['A',2.5,None],['D',None,None])];o=io.BytesIO();wb.save(o)
  x=o.getvalue()
  key=[{'left':'コード','right':'コード'}]
  for kind in ('inner','left','full'):
   r=self.join(self.recipe([{'path':'<T>/a.csv'},{'path':'<T>/x.xlsx','format':'xlsx','sheet':'表'}],joins=[{'type':kind,'keys':key}]),files=dict(self.AB,**{'x.xlsx':x}))
   self.assertEqual((r['ok'],r['record']['rows']),(True,{'inner':2,'left':4,'full':5}[kind]),r)
  r=self.join(self.two(joins=[{'type':'full','keys':key}]),files=self.AB);self.assertEqual(r['record']['rows'],5,r)
  r=self.join(self.recipe([{'path':'<T>/a.csv'},{'path':'<T>/b.csv'},{'path':'<T>/b.csv','name':'2回目'}],joins=[{'type':'full','keys':key},{'type':'full','keys':key}]),files=self.AB);self.assertTrue(r['ok'],r)
  rec=self.recipe([{'path':'<T>/a.csv'},{'path':'in.txt','format':'fixed','layout_id':'L1'}])
  r=self.run_both(job={'source':'join','recipe_id':'R1'},recipes=[rec],files=self.AB)['rs'][2];self.assertEqual((r['ok'],r['record']['rows']),(True,3),r)

 def test_join_broken_book(self):
  o=self.run_both(job={'source':'join','recipe_id':'R1'},recipes=[self.recipe([{'path':'<T>/a.csv'},{'path':'<T>/x.xlsx','format':'xlsx'}])],files=dict(self.AB,**{'x.xlsx':b'x'}))
  self.assertFalse(o['rs'][2]['ok']);self.assertIn('EXCEL のブックとして読めません',o['rs'][2]['error'])

 # ---- クエリ（source=mquery）------------------------------------------------
 def query(self,code,qid='Q1',name='見本',output=''):
  return {'id':qid,'name':name,'description':'','code':code,'output':output,'updated_at':''}

 def mq(self,code,job=None,**kw):
  return self.same(job=dict({'source':'mquery','query_id':'Q1'},**(job or {})),queries=[self.query(code)],**kw)

 def test_query_basic_and_types(self):
  r=self.mq('let S = #table({"コード","数量","価格","日"},{{"A","1","1.5","2026-01-05"},{"B","2",null,"2026-02-06"}}), T = Table.TransformColumnTypes(S,{{"数量",Int64.Type},{"価格",type number},{"日",type date}}) in T')
  self.assertTrue(r['ok'] and r['record']['rows']==2,r)
  self.assertEqual(r['record']['metrics']['m_query'],'見本')

 def test_query_csv_source_and_formats(self):
  code='let S = Table.PromoteHeaders(Csv.Document(File.Contents("<T>/a.csv"),[Delimiter=",",Encoding=932]),[PromoteAllScalars=true]) in S'
  for fmt,ext in (('csv','.csv'),('sqlite3','.sqlite3')):
   r=self.mq(code,job={'output_format':fmt,'output_file':'q'+ext,'table':'結果'},files=self.AB)
   self.assertTrue(r['ok'] and r['record']['rows']==3,r)

 def test_query_error_cells_and_nested(self):
  r=self.mq('let S = #table({"A","B"},{{"1","2"},{"3","4"}}), E = Table.AddColumn(S,"C",each Number.From("x")), N = Table.AddColumn(E,"D",each S) in N')
  self.assertTrue(r['ok'],r)
  self.assertIn('誤りのセル',r['detail'])

 def test_query_choice_and_failures(self):
  two='let A = #table({"x"},{{"1"}}), B = #table({"y"},{{"2"},{"3"}}) in A'
  for job in ({'query_out':'B'},{'query_out':'ありません'},{}):
   o=self.run_both(job=dict({'source':'mquery','query_id':'Q1'},**job),queries=[self.query(two)])
   self.assertEqual(o['rs'][0],o['py'][0],job)
  for kw in ({'queries':[]},{'queries':[self.query('let S = #table({"A"},{}) in S')],'settings':{'reject_zero_rows':True}},
             {'queries':[self.query('let S = (x) => x in S')]}):
   o=self.run_both(job={'source':'mquery','query_id':'Q1'},**kw)
   self.assertEqual(o['rs'][0],o['py'][0],kw)
   self.assertFalse(o['py'][2]['ok'],kw)

 def test_query_refusals(self):
  o=self.run_both(job={'source':'mquery','query_id':'Q1','extra_formats':['accdb']},queries=[self.query('let S=#table({"A"},{{"1"}}) in S')])
  self.assertIn('Rust のワーカーでは取れません',o['rs'][2]['error'])

 # ---- 後処理（postrun.rs）---------------------------------------------------
 def test_post_steps_on_text(self):
  """テキストの対象の後処理: 手順（並べ替え・グループ化・M の式）。結果の 1 行に「後処理 … N件→M件」、記録の metrics に post*"""
  for steps in ([{'op':'sort','keys':[['数量','desc']]}],[{'op':'m','expr':'Table.SelectRows(前, each [数量] <> null and [数量] > 1)'}],
                [{'op':'group','keys':['コード'],'aggs':[{'func':'sum','column':'数量','name':'計'}]}]):
   r=self.same(job={'post':{'enabled':True,'mode':'steps','steps':steps}})
   self.assertTrue(r['ok'],r);self.assertIn('後処理 ',r['detail']);self.assertIn('post',r['record']['metrics'])
  for fmt,ext in (('txt','.txt'),('sqlite3','.sqlite3')):
   self.same(job={'output_format':fmt,'output_file':'out'+ext,'table':'仕掛','sheet':'S','post':{'enabled':True,'mode':'steps','steps':[{'op':'sort','keys':[['数量','desc']]}]}})

 def test_post_errors_and_zero(self):
  steps=[{'op':'m','expr':'Table.SelectRows(前, each [数量] = 99)'}]
  r=self.same(job={'post':{'enabled':True,'mode':'steps','steps':steps}});self.assertTrue(r['ok'],r)                       # 0 件でも出す設定
  r=self.same(job={'post':{'enabled':True,'mode':'steps','steps':steps}},settings={'reject_zero_rows':True});self.assertFalse(r['ok'],r)
  r=self.same(job={'post':{'enabled':True,'mode':'steps','steps':[{'op':'select','columns':['無い列']}]}});self.assertFalse(r['ok'],r)

 def test_post_query_mode(self):
  """後処理に、保存したクエリを選ぶ（クエリは「取り出した表」を使う）。選び間違い（無い・使えない）も同じ文で止まる"""
  q=self.query('let S = Table.SelectRows(取り出した表, each [数量] > 1) in S',qid='P1',name='絞る')
  r=self.same(job={'post':{'enabled':True,'mode':'query','query_id':'P1'}},queries=[q]);self.assertTrue(r['ok'],r)
  r=self.same(job={'post':{'enabled':True,'mode':'query','query_id':'無い'}},queries=[q]);self.assertFalse(r['ok'],r)

 def test_post_on_query_source(self):
  r=self.mq('let S = #table({"A","B"},{{"1","2"},{"3","4"}}) in S',job={'post':{'enabled':True,'mode':'steps','steps':[{'op':'sort','keys':[['A','desc']]}]}})
  self.assertTrue(r['ok'],r)
