"""期間指定つきの「出てきた値を数える」（desktop/core/src/variantscount.rs の count_variant_values。2.185.0〜）が、
Python の app.count_variant_values（ワーカーの `inspect` の `variant_count`）と同じ答え・同じ呼び出しの記録になるか。

実機の Navigator へはつながない。偽の DLL（desktop/fakenavi。`SymNaviA.dll` の名前で置く。数える中間 CSV は FAKENAVI_SAVE_FILE のバイト列）へ、
  - Python: 本物の app.process_catalog_inspect（DLL を読み込む入り口だけ偽の DLL へ差し替える。Python の NavigatorApi は Windows でしか動かないため）
  - Rust : `datarelay-core --navi-worker payload.json`
で同じ問い合わせを流し、答え（秒数を除く）・偽の DLL が記録した呼び出しの順序と引数（期間を当てる→条件欄のキーを外す→実行の直前の確かめ→実行）を比べる。
期間は、管理ポイント（時間型）・条件欄の日付・期間指定なし・無効・当てられない（無い管理ポイント・無い条件の項目）を比べる。
ルートの側（どのとき Rust が答え、どのとき Python へ回すか）は tests/test_rust_variantscount.py が確かめる。
実行: python -m unittest tests.test_rust_variantsperiod -v
"""
import json,os,re,subprocess,sys,tempfile,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path[:0]=[str(ROOT),str(ROOT/'lib'),str(ROOT/'tests')]
import test_rust_rnelayout as L  # noqa: E402
from test_rust_navi import fake_dll,read_trace  # noqa: E402
from test_rust_parity import core_exe  # noqa: E402
import golden  # noqa: E402

PY_RUNNER=r"""
import json,os,sys
sys.path[:0]=[sys.argv[1],sys.argv[1]+'/lib',sys.argv[1]+'/tests']
import test_rust_navi as TN
import navigator_api as N
class FakeApi(N.NavigatorApi):
 def __init__(self,logger=None,dll_path=None,base_dir=None,search_roots=None):
  a=TN.py_api(os.environ['FAKE_DLL']);self.__dict__.update(a.__dict__)
N.NavigatorApi=FakeApi
import app
case=json.loads(sys.stdin.read())
out=app.process_catalog_inspect(case['job'],case['cfg'],'ok','pw','',['variant_count'])
print(json.dumps(out,ensure_ascii=False,default=str))
"""

SECONDS=('elapsed',)
SAVED='営業所,数量\nLS4,1\nLS9,2\nLS4,3\n,4\nLS5,5\n'
# 条件欄に 営業所（キー LS4・LS5）と 受注日（日付）が並ぶ RNE
COND_ITEMS=L.cond_item(20,'営業所','',0,1,['LS4','LS5'])+L.cond_item(21,'受注日','2026/1/1',2,3,['x'])


def make_rne(path,cond_date=False):
 if cond_date:
  lines=L.build(crosstab=False,conds=False,extra=COND_ITEMS,cond_ids=(20,21))
 else:
  lines=['営業所' if x=='設備名' else x for x in L.build(crosstab=False)]
 Path(path).write_bytes(L.to_bytes(lines))


class VariantsPeriodParityTest(unittest.TestCase):
 maxDiff=None

 def env(self,t,trace):
  return dict(os.environ,NAVI_TEST_CODEPAGE='cp932',NAVI_SECRET_FILE=str(t/'vault.json'),NAVI_LOCAL_ROOT=str(t/'local'),FAKENAVI_TRACE=str(trace),
              FAKENAVI_SAVE_FILE=str(t/'saved.csv'),FAKE_DLL=str(fake_dll()),PYTHONIOENCODING='utf-8')

 def pt(self,**kw):
  return dict({'enabled':True,'target':'point','control_point':'月度','unit':'month','from_offset':-1,'to_offset':0},**kw)

 def cond(self,**kw):
  return dict({'enabled':True,'target':'cond','cond_item':'受注日','range':'between','unit':'month','from_offset':-3,'to_offset':-1},**kw)

 def run_both(self,period=None,item='営業所',cond_date=False,saved=SAVED,rne='cats.RNE',variants=None):
  with tempfile.TemporaryDirectory() as tmp:
   t=Path(tmp).resolve();(t/'dll').mkdir();(t/'rne').mkdir();(t/'local').mkdir()
   (t/'dll'/'SymNaviA.dll').write_bytes(fake_dll().read_bytes())
   make_rne(t/'rne'/rne,cond_date)
   (t/'saved.csv').write_bytes(saved.encode('cp932'))
   (t/'vault.json').write_text(json.dumps({'user':'ok','password':'pw','server':'','profiles':[],'origin':'form'},ensure_ascii=False),encoding='utf-8')
   job={'name':'試験','rne_path':str(t/'rne'/rne),'rne':rne,'_read_names':True,
        'variants':variants or {'enabled':True,'item':item,'scope':'all','values':[],'pattern':'{値}_x','folder':''}}
   if period is not None:job['period']=period
   cfg={'navigator_api_dll':str(t/'dll'/'SymNaviA.dll'),'rne_folder':str(t/'rne'),'settings':{},'jobs':[]}
   out={}
   def norm(v):
    text=json.dumps(v,ensure_ascii=False).replace(str(t),'<T>').replace(str(t).replace('\\','\\\\'),'<T>')
    return json.loads(re.sub(r'variant_count_[0-9a-f]+\.csv','variant_count_X.csv',text))
   def py_side():
    e=self.env(t,t/'py.trace');e.update(golden.py_env(__name__))   # 段 9g: 写し取るときは Python の「いま」を決めた日時にする
    r=subprocess.run([sys.executable,'-c',PY_RUNNER,str(ROOT)],input=json.dumps({'job':job,'cfg':cfg},ensure_ascii=False),capture_output=True,text=True,
                     encoding='utf-8',timeout=180,env=e)
    if r.returncode:raise AssertionError(r.stderr[-2500:])
    res=json.loads(r.stdout.strip().splitlines()[-1])
    return dict(res=norm({k:v for k,v in res.items() if k not in SECONDS}),trace=norm(read_trace(t/'py.trace')))
   # 段 9b: Python の側（答えと、偽の DLL が記録した呼び出し）は、写し取った答えで比べる（Linux だけ。理由は tests/golden.py）
   out['py']=golden.answer(__name__,'variants_period',{'job':job,'cfg':cfg,'saved':saved,'cond_date':cond_date},t,py_side,salt=PY_RUNNER,restore=False)
   e=self.env(t,t/'rs.trace');e.update(golden.now_env(__name__))   # 段 9g: 写しと比べる道は Rust の「いま」も同じ日時に
   payload=t/'payload.json'
   payload.write_text(json.dumps({'job':job,'cfg':cfg,'inspect':{'want':['variant_count']},'program':str(ROOT)},ensure_ascii=False),encoding='utf-8')
   rf=t/'result.json';e['NAVI_WORKER_RESULT']=str(rf)
   p=subprocess.run([str(core_exe()),'--navi-worker',str(payload)],capture_output=True,text=True,encoding='utf-8',timeout=180,env=e)
   res=json.loads(rf.read_text(encoding='utf-8'))
   self.assertEqual(p.returncode,0 if res.get('ok') else 2)
   out['rs']=dict(res=norm({k:v for k,v in res.items() if k not in SECONDS}),trace=norm(read_trace(t/'rs.trace')))
   out['rs']['log']='\n'.join(f.read_text(encoding='utf-8',errors='replace') for f in (t/'local').rglob('app.log'))
   py,rs=out['py'],out['rs']
   self.assertEqual(rs['res'],py['res'],'答え')
   self.assertEqual(rs['trace'],py['trace'],'呼び出しの順序と引数')
   return dict(py,log=rs['log'])

 def names(self,got):
  return [x.get('name') or x.get('op') or x.get('fn') or str(x)[:40] for x in got['trace']]

 def test_no_period_and_disabled_are_unchanged(self):
  base=self.run_both()
  self.assertTrue(base['res']['ok'],base['res'])
  self.assertEqual([(x['value'],x['rows']) for x in base['res']['variant_count']['values']],[('LS4',3),('LS9',1),('LS5',1)],'空のマスは上の値を引き継ぐ')
  self.assertEqual(self.run_both(period={'enabled':False})['trace'],base['trace'],'無効は、期間指定なしと同じ呼び出し')
  self.assertEqual(self.run_both(period={})['trace'],base['trace'])

 def test_point_period(self):
  """管理ポイント（時間型）の期間: 条件欄のキーを外す前に期間を当て、実行の直前に読み戻して確かめる。"""
  base=self.run_both()
  for pt in (self.pt(),self.pt(unit='day',from_offset=-7,to_offset=-1),self.pt(control_point=''),self.pt(range='from')):
   got=self.run_both(period=pt)
   self.assertTrue(got['res']['ok'],got['res'])
   self.assertIn('DYNAMIC_PERIOD line=数える',got['log'],'Rust の側は、行の名前「数える」で期間の記録を残す')
   self.assertGreater(len(got['trace']),len(base['trace']),'期間を当てる呼び出しが増える')
   self.assertEqual(got['res']['variant_count']['values'],base['res']['variant_count']['values'],'数え方は同じ')

 def test_cond_period(self):
  """条件欄の日付の期間（以降・以前・期間）。分ける項目（営業所）の条件欄のキーを外すのと両立する。"""
  for rng in ('between','from','to'):
   got=self.run_both(period=self.cond(range=rng),cond_date=True)
   self.assertTrue(got['res']['ok'],got['res'])
  # 条件欄の項目が無い・RNE の条件欄を使えない（Python と同じ答え・同じ記録）
  self.run_both(period=self.cond(cond_item='無い項目'),cond_date=True)
  self.run_both(period=self.cond())

 def test_period_failures_match_python(self):
  got=self.run_both(period=self.pt(control_point='無い管理ポイント'))
  self.assertFalse(got['res']['ok']);self.assertIn('error',got['res'])
  self.run_both(period=self.pt(),item='無い項目')
  self.run_both(period=self.pt(),saved='数量\n1\n')   # 出力に分ける項目の列が無い
  self.run_both(period=self.pt(),variants={'enabled':True,'item':'','scope':'all','values':[]})

 def test_value_is_found_with_period(self):
  got=self.run_both(period=self.pt(),saved='営業所,数量\nLS5,1\nLS4,2\nLS5,3\n')
  self.assertEqual([(x['value'],x['rows']) for x in got['res']['variant_count']['values']],[('LS5',2),('LS4',1)])
  self.assertTrue(got['res']['variant_count']['relax_unsure'],'キーの値しか返らなければ、外せていないかもしれない')


if __name__=='__main__':
 unittest.main()
