"""クエリの集まりの評価（desktop/core/src/mlang/document.rs の Document.evaluate・段 6-38）が、Python（lib/navi_m.py の Document.evaluate）と同じか。

主のクエリ・名前を指したクエリ・ステップまでの値・補助クエリ（関数・パラメーター）・クエリどうしの参照と循環・書き方の誤り・無いクエリ・
外から渡す値（取り出した表。渡されないときの誤り）・誤りがどのクエリ・ステップで起きたか（誤りの文）を比べる。
標準の関数は Rust へ移した物だけを使う。Python が落ちる入力と Rust が扱わない入力は、突き合わせから除く（Python が落ちるのに Rust が答えたら失敗）。
実行: python -m unittest tests.test_rust_mdoceval -v
"""
import json,subprocess,sys,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path.insert(0,str(ROOT/'tests'))
import golden  # noqa: E402
from test_rust_parity import core_exe,EXE  # noqa: E402
from test_rust_paths import ref_python  # noqa: E402
import test_rust_meval as me  # noqa: E402
from test_rust_mops import canon  # noqa: E402

HEAD=me.PY.split('out=[]\n_NOW')[0]
PY=HEAD+r'''
from navi_m import Document
out=[]
for case in json.loads(sys.stdin.read()):
 try:
  inputs={}
  if case.get('input') is not None:inputs={'取り出した表':force(compile_node(parse(case['input']))(Env(LIB)))}
  d=Document.from_text(case['text'],'クエリ1',inputs=inputs)
  out.append({'ok':enc(d.evaluate(case.get('name'),step=case.get('step')))})
 except MSyntaxError as e:out.append({'syntax':str(e)})
 except MError as e:out.append({'error':errj(e)})
 except RecursionError:out.append({'unsupported':True})
 except Exception as e:out.append({'raises':type(e).__name__})
print(json.dumps(out,ensure_ascii=False))
'''

DOC_A='// 売上\nlet a = {1,2,3}, b = List.Sum(a) in b\n// 係数\n2\n// 結果\nlet s = 売上 * 係数 in s'
DOC_B='// 関数\n(x) => x + 1\n// 主\nlet a = 関数(1), b = a * 10 in b'
DOC_C='// A\nlet x = B + 1 in x\n// B\nlet y = A + 1 in y'
DOC_D='// P\n"abc" meta [IsParameterQuery=true]\n// Q\nlet t = Table.FromRows({{1,2},{3,4}},{"a","b"}), u = Table.AddColumn(t, "c", each [a] + [b]) in u'
DOC_E='let Source = Table.FromRows({{1,"x"},{2,"y"}},{"n","s"}), 並べ = Table.Sort(Source,{{"n",Order.Descending}}), 数 = Table.RowCount(並べ) in 数'
DOC_F='// 結果\nlet a = 1, b = a / "x", c = b + 1 in c'
DOC_G='// 先\nerror "先で失敗"\n// 後\n先 + 1'
DOC_H='section Section1;\nshared 一 = 1;\nshared 二 = 一 + 1;\nshared 三 = let a = 二 * 3 in a;'
DOC_I='let a = 取り出した表, b = Table.RowCount(a) in b'
DOC_J='// 結果\nTable.AddColumn(取り出した表, "x", each 1)'

CASES=[{'text':t} for t in ['1','1 + 2','let a = 1 in a',DOC_A,DOC_B,DOC_C,DOC_D,DOC_E,DOC_F,DOC_G,DOC_H,DOC_I,DOC_J,'let a = zzz in a','let a = in','','  ','// 名前\n','(x) => x','"a" meta [IsParameterQuery=true]']]
for t,names in ((DOC_A,['売上','係数','結果','nope','']),(DOC_B,['関数','主']),(DOC_C,['A','B']),(DOC_D,['P','Q']),(DOC_F,['結果']),(DOC_G,['先','後']),(DOC_H,['一','二','三','四'])):
 for n in names:CASES.append({'text':t,'name':n})
for t,n,steps in ((DOC_E,None,['Source','並べ','数','nope']),(DOC_F,'結果',['a','b','c','d']),(DOC_D,'Q',['t','u']),(DOC_A,'結果',['s']),(DOC_A,'売上',['a','b']),(DOC_A,'係数',['係数']),(DOC_B,'関数',['x']),(DOC_B,'主',['a','b'])):
 for st in steps:CASES.append({'text':t,'name':n,'step':st})
for inp in ('Table.FromRows({{1,2},{3,4}},{"a","b"})','Table.FromRows({},{"a"})','1','null','Table.FromRows({{1}},{"a"}) & error "x"'):
 for t in (DOC_I,DOC_J):CASES.append({'text':t,'input':inp})
 CASES.append({'text':DOC_J,'input':inp,'name':'結果'})
CASES+=[{'text':DOC_I},{'text':DOC_J},{'text':DOC_I,'step':'a'},{'text':DOC_I,'step':'b','input':'Table.FromRows({{1,2}},{"a","b"})'},{'text':DOC_J,'name':'取り出した表'}]
CASES+=[{'text':'// 取り出した表\n5\n// 主\n取り出した表 + 1'},{'text':'// 取り出した表\n5\n// 主\n取り出した表 + 1','input':'7'}]


class MDocEvalTest(unittest.TestCase):
 @classmethod
 def setUpClass(cls):
  cls.exe=core_exe();cls.py=ref_python()
  if not cls.exe:raise AssertionError(f'Rust の答え口（desktop/target/debug/{EXE}）がありません')

 def both(self,cases):
  r=subprocess.run([str(self.exe),'call'],input=json.dumps({'fn':'m_doc_eval','args':{'cases':cases}},ensure_ascii=False)+'\n',capture_output=True,text=True,encoding='utf-8',timeout=900)
  self.assertEqual(r.returncode,0,r.stderr[-2000:])
  a=json.loads(r.stdout.strip().split('\n')[-1]);self.assertTrue(a['ok'],a)
  def live():
   p=subprocess.run([self.py,'-c',PY,str(ROOT)],input=json.dumps(cases,ensure_ascii=False),capture_output=True,text=True,encoding='utf-8',timeout=900)
   self.assertEqual(p.returncode,0,p.stderr[-2000:])
   return json.loads(p.stdout.strip().split('\n')[-1])
  # 段 9d: Python の答えは、写し取った固定の値（tests/parity/expected・Python 3.12）で比べる（Windows・取り直しのときだけ生の Python）。台本は鍵に入る
  return a['result'],golden.answer(__name__,'doc_eval',{'cases':cases},None,live,salt=PY)

 def check(self,cases):
  rs,py=self.both(cases);self.assertEqual(len(rs),len(py));used=0
  for c,r,p in zip(cases,rs,py):
   if r.get('unsupported') or p.get('unsupported'):continue
   if 'raises' in p:self.fail(f'Python が落ちるのに Rust は答えた: {c!r} → {r} / {p}')
   self.assertEqual(canon(r),canon(p),f'事例 {c!r}');used+=1
  return used

 def test_evaluate_matches_python(self):
  used=self.check(CASES);self.assertGreater(used,len(CASES)*0.85,f'{used}/{len(CASES)}')

 def test_common_documents_are_answered_by_rust(self):
  """よくある文書は、Unsupported へ逃げず Rust が答える。"""
  cs=[{'text':DOC_A},{'text':DOC_B},{'text':DOC_E},{'text':DOC_F},{'text':DOC_A,'name':'結果'},{'text':DOC_E,'step':'並べ'},{'text':DOC_I,'input':'Table.FromRows({{1}},{"a"})'},{'text':DOC_C}]
  rs,_=self.both(cs)
  self.assertNotIn({'unsupported':True},rs)


if __name__=='__main__':unittest.main()
