"""M の標準の関数（desktop/core/src/mlang/library.rs。2.51.0・段 6-5）のうち、Rust へ移した物が、Python（lib/navi_mlib.py）と同じか。

①名前の一覧: Rust が持つ「Python にある名前」〈libnames.rs〉と名前空間の一覧が、いまの Python と同じ〈作り直しを忘れたら落ちる〉。
  移した関数の名前が、Python にもあること。
②関数の答え: 移した関数を、いろいろな値〈null・真偽・整数・小数・無限大・NaN・字・リスト・レコード・型・関数〉の総当たりで呼び、
  結果と誤り〈文・理由・詳細〉を Python と比べる。引数の数が合わない呼び方も含める。
  Rust が扱わない入力〈128 ビットを超える整数・libm に頼る関数・読めない字の int()〉は、突き合わせから除く。
実行: python -m unittest tests.test_rust_mlib -v
"""
import itertools,json,subprocess,sys,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path.insert(0,str(ROOT/'tests'))
from test_rust_parity import core_exe,EXE  # noqa: E402
from test_rust_paths import ref_python  # noqa: E402
import test_rust_meval as me  # noqa: E402
from test_rust_mops import canon  # noqa: E402

PY_NAMES=r'''
import json,sys
sys.path[:0]=[sys.argv[1]+'/lib']
import navi_m,navi_mlib
lib=navi_mlib.library()
print(json.dumps({'names':sorted(lib),'namespaces':sorted(navi_m._namespaces())}))
'''

POOL=['null','true','false','0','1','-1','2','3','7','10','-7','1.5','-2.5','0.0','-0.0','1e300','#infinity','-#infinity','#nan',
      '9007199254740993','9007199254740992','100000000000000000000','"true"','"False"','" TRUE "','"x"','""','"12"','{1}','[a=1]','type number','(x)=>x']


BIG=('1e300','9007199254740993','9007199254740992','100000000000000000000','#infinity','-#infinity')


class MLibTest(unittest.TestCase):
 """評価の枠組み（both・check）は test_rust_meval のものを借りる。"""
 setUpClass=classmethod(me.MEvalTest.setUpClass.__func__)
 both=me.MEvalTest.both
 check=me.MEvalTest.check

 def test_names_match_python(self):
  r=subprocess.run([str(self.exe),'call'],input=json.dumps({'fn':'m_libnames','args':{}})+'\n',capture_output=True,text=True,encoding='utf-8',timeout=60)
  a=json.loads(r.stdout.strip().splitlines()[-1])['result']
  p=subprocess.run([self.py,'-c',PY_NAMES,str(ROOT)],capture_output=True,text=True,encoding='utf-8',timeout=60)
  self.assertEqual(p.returncode,0,p.stderr[-1500:]);py=json.loads(p.stdout.strip().splitlines()[-1])
  self.assertEqual(a['names'],py['names'],'名前の一覧が古い。python3.12 desktop/tools/gen_mlib_names.py で作り直す')
  self.assertEqual(a['namespaces'],py['namespaces'],'名前空間の一覧が古い。python3.12 desktop/tools/gen_mlib_names.py で作り直す')
  self.assertEqual([n for n in a['ported'] if n not in set(py['names'])],[],'Python に無い名前を Rust が持っている')

 def calls(self):
  one=['Logical.FromText','Logical.ToText','Number.Abs','Number.Sign','Number.Sqrt','Number.IsNaN','Number.IsEven','Number.IsOdd','Number.Factorial']
  two=['Number.Mod','Number.IntegerDivide','Number.BitwiseAnd','Number.BitwiseOr','Number.Power']
  out=[]
  for f in one:
   out.append(f'{f}()')
   for a in (POOL if f!='Number.Factorial' else [x for x in POOL if x not in BIG]):out.append(f'{f}({a})')   # 階乗に大きな整数を渡すと、Python は終わらない
   out.append(f'{f}(1, 2)')
  for f in two:
   out.append(f'{f}(1)')
   pool=POOL if f!='Number.Power' else [x for x in POOL if x not in BIG]   # 冪に大きな整数を渡すと、Python は終わらない（Rust は Unsupported）
   for a,b in itertools.product(pool,pool):out.append(f'{f}({a}, {b})')
   out.append(f'{f}(7, 2, null)');out.append(f'{f}(7, 2, 3, 4)')
  for v in ('#infinity','#nan','Number.PI','Number.E','Number.Epsilon','Number.MaxValue','Number.MinValue','Number.PositiveInfinity','Number.NegativeInfinity','Number.NaN'):out.append(v)
  return out

 def test_ported_functions_match_python(self):
  cs=self.calls();used=self.check(cs);self.assertGreater(used,len(cs)*0.75)

 def test_aliases_share_a_function_name(self):
  """Python は別名を同じ関数の物にして、関数の名前は最初の名前にする（誤りの文の頭に出る）。"""
  self.check(['Number.Factorial(-1)','Number.Factorial("x")','Number.IsEven(null)','Number.IsEven(#nan)','Number.IsOdd(#infinity)'])

 def test_unported_names_go_to_python(self):
  rs,_=self.both(['Table.SelectRows','List.Sum({1})','Text.Upper("a")','Order.Ascending','Number.Round(1.5)'])
  self.assertEqual(rs,[{'unsupported':True}]*5)

 def test_unknown_names_are_errors_like_python(self):
  """Python にも無い名前は、Rust も同じ誤り。名前空間の名前なら「まだ使えません」。"""
  self.check(['Table.NoSuchThing','Foo.Bar','NoSuch','Table.NoSuch(1)','List.Nope','Number.Nope(2)'])

