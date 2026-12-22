"""後処理（desktop/core/src/postrun.rs）を Rust のワーカーで流した結果が、Python のワーカーと同じになるか。

後処理 = 取り出した表に M の式を当ててから、変換して公開する。実機の Navigator へはつながない。偽の DLL（見出し a,b・3 行: 1,10 / 2,20 / 3,30）へ、
同じ対象を Python と Rust の両方で流し、結果の辞書・公開したファイル・結果の 1 行（「後処理 … 3件→2件」）・進み具合の板・偽の DLL の呼び出しを突き合わせる（tests/test_rust_jobrun.py の道具を使う）。
  - ふつうの 1 本（手順・M の式・XLSX・同時出力・0 件・誤りのセル・使えない手順）
  - 値ごとに分けて出す回（まとめて 1 回）の後処理と同時出力
  - 親の振り分け（取れる後処理・取れない後処理）
変異試験（test_pinned_contents / test_comparison_is_not_blind）: 突き合わせが盲目でないこと（後処理の違いが、公開した中身と結果の 1 行の違いとして必ず出る）と、期待する中身を固定して、
  両方が同じ間違いをしても気づけること。
実行: python -m unittest tests.test_rust_postrun -v
"""
import json,os,sys,tempfile,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path[:0]=[str(ROOT),str(ROOT/'lib'),str(ROOT/'tests')]
import test_rust_jobrun as J  # noqa: E402   （クラスを名前で取り込むと、試験の一覧に紛れて全部が二重に走る）


def post(*steps):return {'enabled':True,'mode':'steps','steps':list(steps)}


SORT_DESC=post({'op':'sort','keys':[['a','desc']]})
SUM_ALL=post({'op':'group','keys':['b'],'aggs':[{'func':'sum','column':'a','name':'合計'}]})
KEEP_BIG=post({'op':'m','expr':'Table.SelectRows(前, each Number.From([b]) >= 20)'})
NONE_LEFT=post({'op':'m','expr':'Table.SelectRows(前, each Number.From([b]) > 1000)'})
UNPIVOT=post({'op':'unpivot','columns':['a'],'attr':'列','value':'値'})
BAD_COLUMN=post({'op':'select','columns':['無い列']})
BROKEN=post({'op':'m','expr':'Table.SelectRows(前, each Number.From("x") > 1)'})


class PostRunParityTest(unittest.TestCase):
 maxDiff=None

 def setUp(self):
  self.h=J.JobRunParityTest('test_formats');self.h.gold_mod=__name__   # Python の答えの写しは、この試験の名前で持つ

 def run_one(self,job,**kw):return self.h.run_one(job,**kw)

 def with_post(self,p,fmt='csv',**kw):return self.h.job(fmt,post=p,**kw)

 def test_steps_and_expression(self):
  for p,rows in ((SORT_DESC,3),(SUM_ALL,3),(KEEP_BIG,2),(UNPIVOT,3)):
   py,_=self.run_one(self.with_post(p))
   r=py[0];self.assertTrue(r['ok'],r);self.assertEqual(r['rows'],rows,p)
   self.assertIn('後処理 ',r['result'],r['result'])

 def test_result_line_counts(self):
  py,_=self.run_one(self.with_post(KEEP_BIG))
  self.assertIn('後処理 M の式 3件→2件',py[0]['result'])

 def test_formats(self):
  for fmt in ('txt','sqlite3','xlsx'):                 # XLSX も、直接受信せず CSV（後処理のあと）を通す
   py,_=self.run_one(self.with_post(KEEP_BIG,fmt,table='仕掛',sheet='S'))
   self.assertTrue(py[0]['ok'] and py[0]['rows']==2,py[0])

 def test_with_extra_formats_and_unchanged(self):
  py,_=self.run_one(self.with_post(KEEP_BIG,extra_formats=['txt','sqlite3']))
  r=py[0];self.assertTrue(r['ok'],r);self.assertEqual(len(r['extra_formats']),2)
  self.run_one(self.with_post(KEEP_BIG,skip_if_unchanged=True),runs=2)

 def test_zero_rows(self):
  py,_=self.run_one(self.with_post(NONE_LEFT))            # 0 件でも設定が許せば出す
  self.assertTrue(py[0]['ok'] and py[0]['rows']==0,py[0])
  def tweak(j,cfg):cfg['settings']['reject_zero_rows']=True
  py,_=self.run_one(self.with_post(NONE_LEFT),tweak=tweak)  # 止める設定なら、後処理の名前入りの文で止まる
  self.assertFalse(py[0]['ok']);self.assertIn('後処理（',py[0]['error'])

 def test_failures(self):
  for p in (BAD_COLUMN,BROKEN):
   py,_=self.run_one(self.with_post(p));self.assertFalse(py[0]['ok'],py[0])
  py,_=self.run_one(self.with_post({'enabled':True,'mode':'query','query_id':'無い'}));self.assertFalse(py[0]['ok'])

 def test_backup_and_pending(self):
  def pre(b):
   (b/'out').mkdir(exist_ok=True);(b/'out'/'out.csv').write_text('古い',encoding='utf-8')
  self.run_one(self.with_post(SORT_DESC),runs=2,pre=pre)

 def test_inactive_post_is_ignored(self):
  py,_=self.run_one(self.h.job('csv',post={'enabled':False,'steps':[{'op':'select','columns':['a']}]}))
  self.assertNotIn('後処理',py[0]['result'])

 def test_variants_with_post_and_extras(self):
  save=J.JobRunParityTest.CSV('A,1','B,2','C,3','A,4','D,5')
  var=self.h.variants_job(post=post({'op':'sort','keys':[['数量','desc']]}))
  py,_=self.run_one(var,save_csv=save,rne_items=('営業所',))
  r=py[0];self.assertTrue(r['ok'],r);self.assertEqual(len(r['variant_results']),3)
  py,_=self.run_one(self.h.variants_job(extra_formats=['txt']),save_csv=save,rne_items=('営業所',))   # 値ごとの同時出力
  self.assertTrue(py[0]['ok'],py[0])
  py,_=self.run_one(self.h.variants_job(extra_formats=['txt','sqlite3'],post=post({'op':'select','columns':['数量']})),save_csv=save,rne_items=('営業所',))
  self.assertTrue(py[0]['ok'],py[0])

 def test_variants_parallel_with_post(self):
  save=J.JobRunParityTest.CSV('A,1','B,2','C,3','A,4')
  py,_=self.run_one(self.h.variants_job(var={'method':'parallel'},post=post({'op':'sort','keys':[['数量','desc']]})),save_csv=save,rne_items=('営業所',))
  self.assertTrue(py[0]['ok'],py[0])

 def test_pinned_contents(self):
  """期待する中身を、Python との突き合わせとは別に固定する（Python と Rust が同じ間違いをしても転ぶ）"""
  def read(b):return (b/'out'/'out.csv').read_bytes().decode('utf-8-sig').replace('\r\n','\n')
  seen={}
  for key,p in (('sort',SORT_DESC),('keep',KEEP_BIG),('none',None)):
   self.run_one(self.with_post(p) if p else self.h.job('csv'),peek=lambda rs,py,key=key:seen.__setitem__(key,(read(rs),read(py))))
  self.assertEqual(seen['sort'],('a,b\n3,30\n2,20\n1,10\n',)*2)
  self.assertEqual(seen['keep'],('a,b\n2,20\n3,30\n',)*2)
  self.assertEqual(seen['none'],('a,b\n1,10\n2,20\n3,30\n',)*2)

 def test_comparison_is_not_blind(self):
  """後処理を変えると、公開した中身も結果の 1 行も必ず変わる（突き合わせが、後処理の有無・違いを見逃さない）"""
  lines={}
  for key,p in (('sort',SORT_DESC),('keep',KEEP_BIG),('sum',SUM_ALL)):
   py,_=self.run_one(self.with_post(p));lines[key]=py[0]['result']
  self.assertEqual(len(set(lines.values())),3,lines)
  self.assertEqual(lines['keep'],'見本: 2件/2列 / 後処理 M の式 3件→2件')

 def test_parent_routing(self):
  """取れる後処理（手順・M の式）は Rust のワーカーへ。式が Rust の M の受け持ちの外のクエリは Python のワーカーへ（その見分けは postrun.rs の route。ここでは、振り分けが後処理で止まらないことを確かめる）"""
  cases=[(self.h.job('csv',post=KEEP_BIG),True),(self.h.job('csv',post=SORT_DESC),True),
         (self.h.job('csv',post={'enabled':True,'mode':'query','query_id':'無い'}),True),    # 選んだクエリが無い: 止め方は Python と同じ文（run_post の中）。post が文字などの読めない形は、Python のワーカーへ（念のため）
         (self.h.job('csv',post={'enabled':True,'mode':'query','query_id':'Q1'}),True),      # Rust の M が読める式のクエリ
         (self.h.job('csv',post={'enabled':False,'steps':[{'op':'select','columns':['a']}]}),True)]
  with tempfile.TemporaryDirectory() as tmp:
   t=Path(tmp).resolve()
   cfg={'rne_folder':str(t),'default_output_folder':str(t),'navigator_api_dll':'','accdb_template':'','settings':{},'jobs':[],
        'm_queries':[{'id':'Q1','name':'整える','code':'let S = 取り出した表 in S','output':''},]}
   out=self.h._parent_call(t,[{'fn':'job_route','args':{'base':str(ROOT),'cfg':cfg,'job':j}} for j,_ in cases])
  for (j,want),o in zip(cases,out):self.assertEqual(o['ok'] and o['result']['rust'],want,(j.get('post'),o))

if __name__=='__main__':
 unittest.main()
