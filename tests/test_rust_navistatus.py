"""Navigator API の診断の結果の解釈（desktop/core/src/navistatus.rs・段 N2b-1）が、Python（lib/navi_diag.py）と同じか。

dll_diagnostic_issues（画面に出す問題の一覧）と api_readiness（使えるか・何が足りないかの判定）は、辞書を受けて辞書を返すだけの関数なので、
乱数で作った入力（探した結果・bit 数・公開関数・必要な条件）を Python と Rust の両方へ流して、答えが同じかを比べる。
Python の側は、navi_diag.py からこの 2 つの関数だけをソースから取り出して動かす（アプリ本体を読み込まずに済む）。
実行: python -m unittest tests.test_rust_navistatus -v
"""
import ast,json,random,struct,subprocess,sys,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path[:0]=[str(ROOT),str(ROOT/'tests')]
import golden  # noqa: E402
from test_rust_parity import core_exe  # noqa: E402

DEFAULT_REQ={'required_bits':64,'reason':'既定の理由','preferred_folders':['dllVC14x64'],'search_roots':['C:\\NAVIAP'],'runtime_missing':[],'runtime':['vcruntime140.dll']}


def load_python_functions():
 """navi_diag.py から、2 つの関数をソースのまま取り出す。_dll_requirement は、決まった既定を返す物に差し替える。"""
 src=(ROOT/'lib'/'navi_diag.py').read_text(encoding='utf-8-sig')
 tree=ast.parse(src);want={'dll_diagnostic_issues','api_readiness'}
 mod=ast.Module(body=[n for n in tree.body if isinstance(n,ast.FunctionDef) and n.name in want],type_ignores=[])
 ns={'struct':struct,'_dll_requirement':lambda cfg=None:dict(DEFAULT_REQ)}
 exec(compile(mod,'navi_diag_functions','exec'),ns)
 return ns['dll_diagnostic_issues'],ns['api_readiness']


def run_rust(cases):
 q=json.dumps({'fn':'navi_status','args':{'cases':cases}},ensure_ascii=False)+'\n'
 r=subprocess.run([str(core_exe()),'call'],input=q,capture_output=True,text=True,encoding='utf-8',timeout=120)
 if r.returncode:raise AssertionError(r.stderr[-2000:])
 a=json.loads(r.stdout.strip().splitlines()[-1])
 if not a['ok']:raise AssertionError(a['error'])
 return a['result']


def make_cases(n,seed):
 rng=random.Random(seed);pick=rng.choice
 def attempt(i):
  a={'path':f'C:\\naviap\\d{i}\\SymNaviA.dll','exists':pick([True,True,False,None,0,1]),'dll_bits':pick([None,32,64,64,0,16,128]),'python_bits':64,
     'result':pick(['loaded','bit_mismatch','not_found','load_error','refused',None,None])}
  if rng.random()<0.4:a['error']=pick(['','読み込めません','WinError 193'])
  return a
 def requirement():
  r={}
  for k,vals in (('required_bits',[None,0,32,64]),('preferred_folders',[[],['dllVC14x64'],['a','b']]),('search_roots',[[],['C:\\NAVIAP'],['C:\\a','D:\\b','E:\\c']]),
                 ('reason',['','理由あり']),('runtime_missing',[[],['vcruntime140.dll'],['a.dll','b.dll']]),('runtime',[[],['vcruntime140.dll','msvcp140.dll']]),
                 ('file_name',['SymNaviA.dll','X.dll']),('python_bits',[0,32,64])):
   if rng.random()<0.6:r[k]=pick(vals)
  return r
 cases=[]
 for _ in range(n):
  attempts=[attempt(i) for i in range(rng.randrange(0,5))]
  exports=pick([None,[],['NaviOpenCatalog','NaviA'],['NaviA','NaviB','NAVIC','other','Navi'],['x']])
  bound=pick([None,[],['NaviA'],['NaviA','NaviA'],['NaviOpenCatalog','NaviB']])
  req=pick([{},{},requirement(),requirement()])
  cases.append({'kind':'issues','attempts':attempts,'python_bits':pick([None,0,32,64]),'exports':exports,'bound':bound,'requirement':req,'default_requirement':DEFAULT_REQ})
  info={'ok':pick([True,False,None]),'dll':pick([None,'','C:\\naviap\\SymNaviA.dll']),'dll_bits':pick([None,0,32,64]),'python_bits':pick([None,0,32,64]),
        'attempts':attempts,'exports':exports,'requirement':req}
  if rng.random()<0.5:info['search_roots']=pick([[],['C:\\a'],['C:\\a','C:\\b']])
  for k in [k for k in ('ok','dll','dll_bits','python_bits','exports','requirement') if rng.random()<0.1]:info.pop(k)
  cases.append({'kind':'readiness','info':info})
 return cases


class NaviStatusParityTest(unittest.TestCase):
 maxDiff=None

 def test_issues_and_readiness_match_python(self):
  cases=make_cases(1500,20261207)
  def live():
   issues,readiness=load_python_functions()
   def py(c):
    if c['kind']=='issues':return issues(c['attempts'],c['python_bits'],c['exports'],c['bound'],c['requirement'])
    return readiness(c['info'])
   return [json.loads(json.dumps(py(c),ensure_ascii=False)) for c in cases]
  # 段 9d: Python（lib/navi_diag.py）の答えは、写し取った固定の値（tests/parity/expected）で比べる。写しが使えないとき（Windows・取り直し）だけ生の Python
  want=golden.answer(__name__,'status',cases,None,live);got=run_rust(cases)
  bad=[(cases[i],want[i],got[i]) for i in range(len(cases)) if want[i]!=got[i]]
  self.assertEqual(bad[:2],[],f'{len(bad)} 件が食い違う')
  # 見本が、分かれ目を通っていること（同じ答えどうしを比べて合格にしない）
  titles={x['title'].split('（')[0].split(':')[0] for i,c in enumerate(cases) if c['kind']=='issues' for x in want[i]}
  for t in ('このPCで必要なDLL','DLLが見つかりません','見つかったDLLのbit数が合いません','bit数が合わない候補は自動で除外しました','DLLは存在しますが読み込めません','DLLを正常に読み込みました'):
   self.assertIn(t,titles,f'{t} の場合が試験に足りない')
  states={(x['key'],x['state']) for i,c in enumerate(cases) if c['kind']=='readiness' for x in want[i]['items']}
  for k in ('dll','bits','runtime','exports','roots'):self.assertGreaterEqual(len({s for kk,s in states if kk==k}),2,f'{k} の状態が 1 通りしか出ていない')
  self.assertTrue({w['ok'] for i,w in enumerate(want) if cases[i]['kind']=='readiness'}>={True,False})


if __name__=='__main__':
 unittest.main()
