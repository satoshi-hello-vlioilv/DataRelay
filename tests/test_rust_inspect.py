"""RNE を開いて中身を読み取る（desktop/core/src/inspect.rs・段 N3b-1）が、Python の process_catalog_inspect（app.py）と同じ答えを返すか。

実機の Navigator へはつながらない。偽の DLL（desktop/fakenavi）へ、Python（本物の process_catalog_inspect。DLL を開く部分だけ偽の DLL へ差し替える）と
Rust（datarelay-core call navi_inspect）の両方で同じ問い（want の組み合わせ・RNE の種類・名前を読む／読まない・軸の指定）を流し、辞書を丸ごと比べる。
測った時間（elapsed）は比べない。Rust が受け持たない種類（variant_count・timing）は、この関数の外で Python へ回す。
実行: python -m unittest tests.test_rust_inspect -v
"""
import json,os,subprocess,sys,tempfile,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path[:0]=[str(ROOT),str(ROOT/'lib'),str(ROOT/'tests')]
import golden  # noqa: E402
from test_rust_parity import core_exe  # noqa: E402
from test_rust_navi import fake_dll  # noqa: E402

PY_RUNNER=r"""
import json,sys
sys.path[:0]=[sys.argv[1],sys.argv[1]+'/lib',sys.argv[1]+'/tests']
import test_rust_inspect as T
print(json.dumps(T.run_python_here(sys.argv[2],json.loads(sys.stdin.read())),ensure_ascii=False))
"""


def run_python_here(dll,case):
 import app
 import test_rust_navi as TN
 a=TN.py_api(dll);a.open_session('ok','pw','')
 handle=a.open_catalog(case['path'])[0]
 app.open_api_catalog=lambda c,rp:(a,handle)
 job={'rne_path':case['path'],'rne':Path(case['path']).name,'_read_names':case.get('read_names',True),'_known_columns':case.get('known',[])}
 if case.get('axis') is not None:job['_axis']=case['axis']
 cfg={'settings':{'row_axis_category_limit':case.get('limit',8000)},'rne_path':'','jobs':[]}
 out=app.process_catalog_inspect(job,cfg,'u','p','',list(case['want']))
 out.pop('elapsed',None)
 return json.loads(json.dumps(out,ensure_ascii=False,default=str))


def run_python(dll,case):
 r=subprocess.run([sys.executable,'-c',PY_RUNNER,str(ROOT),str(dll)],input=json.dumps(case,ensure_ascii=False),capture_output=True,text=True,
                  encoding='utf-8',timeout=180,env=dict(os.environ,PYTHONIOENCODING='utf-8'))
 if r.returncode:raise AssertionError(r.stderr[-2500:])
 return json.loads(r.stdout.strip().splitlines()[-1])


def run_rust(dll,case):
 q=json.dumps({'fn':'navi_inspect','args':dict(case,dll=str(dll))},ensure_ascii=False)+'\n'
 r=subprocess.run([str(core_exe()),'call'],input=q,capture_output=True,text=True,encoding='utf-8',timeout=180)
 if r.returncode:raise AssertionError(r.stderr[-2000:])
 a=json.loads(r.stdout.strip().splitlines()[-1])
 if not a['ok']:raise AssertionError(a['error'])
 out=a['result'];out.pop('elapsed',None)
 return out


def sp(locate,index,column,location,**kw):return dict({'locate':locate,'index':index,'column':column,'location':location},**kw)


class InspectParityTest(unittest.TestCase):
 maxDiff=None

 def compare(self,case):
  dll=fake_dll()
  with tempfile.TemporaryDirectory() as tmp:
   p=Path(tmp).resolve()/case.pop('rne');p.write_text('x',encoding='utf-8');case['path']=str(p)
   # 段 9d: Python の答えは、写し取った固定の値（tests/parity/expected）で比べる（Windows・取り直しのときだけ生の Python。偽の DLL は頼みに入れない）
   py=golden.answer(__name__,'compare',case,Path(tmp).resolve(),lambda:run_python(dll,case));rs=run_rust(dll,case)
  self.assertEqual(rs,py,json.dumps({k:v for k,v in case.items() if k!='path'},ensure_ascii=False))
  return py

 def test_wants_and_rnes(self):
  wants=[['points'],['items'],['points','items'],['axes'],['points','items','axes']]
  seen={}
  for rne in ('受注.RNE','cats.RNE','timespan.RNE','notime.RNE','twotime.RNE','baddi.RNE','second.RNE'):
   for want in wants:
    for names in (True,False):
     got=self.compare(dict(rne=rne,want=want,read_names=names,known=[]))
     seen[(rne,tuple(want),names)]=got
  self.assertTrue(any(v.get('points') for v in seen.values()),'時間型の管理ポイントが読める場面がある')
  self.assertTrue(any(v.get('axes') for v in seen.values()),'軸が読める場面がある')
  self.assertTrue(any(v.get('data_items') for v in seen.values()),'データ項目が読める場面がある')

 def test_known_columns_change_the_layout(self):
  for known in ([],['売上','得意先','単価'],['売上','数量','無い']):
   self.compare(dict(rne='受注.RNE',want=['items'],read_names=True,known=known))

 def test_axis_values(self):
  for axis in (sp(2,0,'支店','表頭'),sp(1,1,'明細番号','表側'),sp(3,0,'区分','条件'),sp(3,5,'無い','条件'),None,{}):
   for limit in (8000,2):
    self.compare(dict(rne='cats.RNE',want=['axis_values'],read_names=True,known=[],axis=axis,limit=limit))


class DataSourceProfilesTest(unittest.TestCase):
 maxDiff=None
 CASES=[None,{},{'profiles':[]},{'profiles':None},{'user':'a'},
        {'profiles':[{'kind':'rda','user':'u','server':'s'}]},
        {'profiles':[{'kind':'oracle','user':'x','password':'y'}]},
        {'profiles':[{'kind':'rda'},{'kind':'oracle','section':'ApiOracle'},{'kind':'noauth'}]},
        {'profiles':[{'kind':'Oracle'}]},{'profiles':[{}]}]

 def test_matches_python(self):
  for conn in self.CASES:
   for user,pw in (('利用者','pw'),('','')):
    def live(conn=conn,user=user,pw=pw):
     import app
     app.navi_connection=lambda cfg=None,c=conn:(c,'vault' if c else '')
     return json.loads(json.dumps(app.data_source_profiles({},user,pw),ensure_ascii=False))
    want=golden.answer(__name__,'profiles',{'conn':conn,'user':user,'password':pw},None,live)
    q=json.dumps({'fn':'data_source_profiles','args':{'conn':conn,'user':user,'password':pw}},ensure_ascii=False)+'\n'
    r=subprocess.run([str(core_exe()),'call'],input=q,capture_output=True,text=True,encoding='utf-8',timeout=60)
    self.assertEqual(r.returncode,0,r.stderr[-1500:]);a=json.loads(r.stdout.strip().splitlines()[-1]);self.assertTrue(a['ok'],a)
    self.assertEqual(a['result'],want,json.dumps(conn,ensure_ascii=False))


if __name__=='__main__':
 unittest.main()
