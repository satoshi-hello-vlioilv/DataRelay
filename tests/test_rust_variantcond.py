"""値ごとに分けて出す回の問い合わせ条件（desktop/core/src/variantcond.rs・段 N4-17）が、Python の _variant_conditions（app.py）と同じになるか。

偽の DLL（desktop/fakenavi）へ、同じ指図（条件欄の絞り込みを外す・表側のカテゴリを指定の値だけにする）を流し、返す note と、偽の DLL が記録した呼び出しの順序と引数を比べる。
実行: python -m unittest tests.test_rust_variantcond -v
"""
import json,os,subprocess,sys,tempfile,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path[:0]=[str(ROOT),str(ROOT/'lib'),str(ROOT/'tests')]
from test_rust_navi import fake_dll,read_trace  # noqa: E402
from test_rust_parity import core_exe  # noqa: E402
import golden  # noqa: E402

PY=r"""
import json,sys
sys.path[:0]=[sys.argv[1],sys.argv[1]+'/lib',sys.argv[1]+'/tests']
import test_rust_navi as TN
import app
c=json.loads(sys.stdin.read())
a=TN.py_api(sys.argv[2]);a.open_session('ok','pw','');h=a.open_catalog(c['rne'])[0]
try:out={'note':app._variant_conditions(a,h,{'name':'見本'},c['ov'],'ライン 1')}
except Exception as e:out={'error':str(e)}
print(json.dumps(out,ensure_ascii=False,default=str))
"""


class VariantCondParityTest(unittest.TestCase):
 maxDiff=None

 def both(self,ov):
  with tempfile.TemporaryDirectory() as tmp:
   t=Path(tmp).resolve();dll=fake_dll();res={}
   def side_run(side):
    d=t/side;d.mkdir();rne=d/'cats.RNE';rne.write_text('x',encoding='utf-8')
    env=dict(os.environ,FAKENAVI_TRACE=str(d/'trace.jsonl'),PYTHONIOENCODING='utf-8',DATARELAY_NO_BOOT='1',NAVI_TEST_CODEPAGE='cp932')
    c={'rne':str(rne),'ov':ov}
    if side=='py':
     r=subprocess.run([sys.executable,'-c',PY,str(ROOT),str(dll)],input=json.dumps(c,ensure_ascii=False),capture_output=True,text=True,encoding='utf-8',timeout=120,env=env,cwd=str(ROOT))
     if r.returncode:raise AssertionError(r.stderr[-2500:])
     o=json.loads(r.stdout.strip().splitlines()[-1])
    else:
     r=subprocess.run([str(core_exe()),'call'],input=json.dumps({'fn':'variant_conditions','args':dict(c,dll=str(dll))},ensure_ascii=False)+'\n',capture_output=True,text=True,encoding='utf-8',timeout=120,env=env)
     if r.returncode:raise AssertionError(r.stderr[-2500:])
     o=json.loads(r.stdout.strip().splitlines()[-1]);self.assertTrue(o['ok'],o);o=o['result'];o.pop('log',None)
    s=json.dumps({'out':o,'trace':read_trace(d/'trace.jsonl')},ensure_ascii=False)
    for form in (str(d),str(d).replace('\\','\\\\')):s=s.replace(form,'<D>')
    return json.loads(s)
   # 段 9b: Python の側（答えと、偽の DLL が記録した呼び出し）は、写し取った答えで比べる（Linux だけ。理由は tests/golden.py）
   res['py']=golden.answer(__name__,'variant_conditions',{'ov':ov},t,lambda:side_run('py'),salt=PY,restore=False)
   res['rs']=side_run('rs')
   self.assertEqual(res['rs'],res['py'],ov)
   return res['py']['out']

 def ov(self,**kw):
  return dict({'item':'得意先','values':['東京','大阪'],'all':False,'rne_keys':[],'side_index':0},**kw)

 def test_restrict_the_side(self):
  o=self.both(self.ov(rne_keys=['東京','大阪']))      # キーの値だけなら外さず、表側だけ絞る
  self.assertEqual(o['note']['relax'],'');self.assertNotEqual(o['note']['restrict'],'',o);self.assertEqual(o['note']['restrict_error'],'')

 def test_relax_and_restrict(self):
  o=self.both(self.ov(item='営業所',rne_keys=['LS4'],values=['LS1','LS2'],side_index=None))
  self.assertNotEqual(o['note']['relax'],'',o);self.assertIn('サーバー側では絞れません',o['note']['restrict_error'])
  self.both(self.ov(rne_keys=['東京'],values=['東京','大阪']))              # キーの値だけなら外さない
  self.both(self.ov(rne_keys=['東京'],values=['大阪']))                      # キーに無い値を頼めば外す

 def test_everything(self):
  self.both(self.ov(all=True,values=[],rne_keys=['LS4'],item='営業所'))
  self.both(self.ov(all=True,values=[],rne_keys=[]))

 def test_failures(self):
  self.both(self.ov(values=['無い値'],rne_keys=['無い値']))
  self.both(self.ov())                                                      # キーが空で値を頼むと外す。この見本の項目は条件欄に無いので失敗する
  self.both(self.ov(item='明細番号',side_index=1,values=['0001'],rne_keys=['0001']))   # 一覧にできない軸
  self.both(self.ov(item='区分',values=['A','B'],rne_keys=['A','B']))                                       # 絞れなかったら、理由を note に書く
  self.both(self.ov(item='無い項目',values=['x'],side_index=3))
  self.both(self.ov(item='無い項目',rne_keys=['k'],values=['x'],side_index=None))   # 外す段の失敗は例外のまま


if __name__=='__main__':unittest.main()
