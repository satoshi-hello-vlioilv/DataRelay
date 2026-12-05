"""大文字小文字を無視する比べ方（casefold。desktop/core/src/casefold.rs・mlang の list.rs・text.rs・table.rs・build.rs・段 6-26）が、Python と同じか。

Comparer.OrdinalIgnoreCase・Comparer.FromCulture(…, true) を、リスト（Distinct・Contains・PositionOf・Union・Intersect・Difference など）・文字（Contains・StartsWith・EndsWith・
PositionOf）・テーブル（Distinct・Join・NestedJoin・Group）へ渡し、直接も呼ぶ。字は、大文字小文字・ß・ﬁ・İ・Σ/ς・全角・入れ子（リスト・レコード）で比べる。
比べ方が IgnoreCase でない物（Comparer.Ordinal・自分で書いた関数・null）は、無視しない。
実行: python -m unittest tests.test_rust_mignorecase -v
"""
import itertools,sys,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path.insert(0,str(ROOT/'tests'))
import test_rust_meval as me  # noqa: E402

CMPS=['Comparer.OrdinalIgnoreCase','Comparer.FromCulture("en-US",true)','Comparer.FromCulture("ja-JP",1)','Comparer.FromCulture("en-US",false)','Comparer.FromCulture("en-US")','Comparer.Ordinal','null','(a,b)=>0','each 1','Comparer.FromCulture("en-US",null)','Comparer.FromCulture("en-US","yes")']
TXT=['"a"','"A"','"abc"','"ABC"','"Abc"','"ß"','"SS"','"ss"','"Straße"','"STRASSE"','"ﬁ"','"FI"','"fi"','"İ"','"i̇"','"i"','"I"','"ı"','"Σ"','"σ"','"ς"','"ΑΣ"','"ας"','"Ａ"','"ａ"','"日本"','""','"é"','"É"','"e\\u0301"','"Ǆ"','"ǆ"','"ǅ"']
LISTS=['{"a","A","b","B","ß","SS","ss"}','{"Abc","aBC","ABC","abc"}','{}','{"x"}','{"a",1,"A",null,true,"B"}','{{"a"},{"A"},{"b"}}','{[k="a"],[k="A"],[k="B"]}','{"Straße","STRASSE","strasse"}','{"İ","i̇","i","I"}','{"ΑΣ","ας","ΑΣ"}','{1,2,1}','{"a","a"}']


class MIgnoreCaseTest(unittest.TestCase):
 setUpClass=classmethod(me.MEvalTest.setUpClass.__func__)
 both=me.MEvalTest.both
 check=me.MEvalTest.check

 def calls(self):
  out=[]
  for c,a,b in itertools.product(CMPS[:6]+['Comparer.FromCulture("de-DE",true)'],TXT,TXT):out.append(f'({c})({a},{b})')
  for c,a,b in itertools.product(CMPS[:3],['1','null','{"a"}','{"A"}','[a="A"]','true','#date(2026,1,2)','1.5','"a"','"A"'],['1','null','{"a"}','{"A"}','[a="a"]','true','#date(2026,1,2)','1.5','"a"','"A"']):out.append(f'({c})({a},{b})')
  for c in CMPS:
   for l in LISTS:
    out+=[f'List.Distinct({l},{c})',f'List.IsDistinct({l},{c})',f'List.Union({{{l},{{"A","c"}}}},{c})',f'List.Intersect({{{l},{{"A","SS","b"}}}},{c})',f'List.Difference({l},{{"A","ss","ΑΣ"}},{c})',
          f'List.RemoveItems({l},{{"A","ss","STRASSE"}},{c})',f'List.RemoveMatchingItems({l},{{"a","I"}},{c})',f'List.ContainsAny({l},{{"A","zz"}},{c})',f'List.ContainsAll({l},{{"A","B"}},{c})',f'List.PositionOfAny({l},{{"A","SS"}},2,{c})']
    for v in ['"A"','"ss"','"SS"','"İ"','"ας"','"Straße"','{"a"}','[k="A"]','1','null']:
     out+=[f'List.Contains({l},{v},{c})',f'List.PositionOf({l},{v},0,{c})',f'List.PositionOf({l},{v},1,{c})',f'List.PositionOf({l},{v},2,{c})']
  for c,t,s in itertools.product(CMPS,['"Hello World"','"HELLO"','"Straße"','"STRASSE"','"ﬁne"','"FINE"','"İstanbul"','"istanbul"','"ΑΣ ας"','"abcABC"','""','null','"日本語"','"ＡＢＣ"'],['"hello"','"WORLD"','"ss"','"SS"','"fi"','"FI"','"i"','"İ"','"ας"','"abc"','"C"','""','"ａｂｃ"','null']):
   out+=[f'Text.Contains({t},{s},{c})',f'Text.StartsWith({t},{s},{c})',f'Text.EndsWith({t},{s},{c})',f'Text.PositionOf({t},{s},0,{c})',f'Text.PositionOf({t},{s},1,{c})',f'Text.PositionOf({t},{s},2,{c})']
  tb='#table({"k","v"},{{"a",1},{"A",2},{"b",3},{"B",4},{"ß",5},{"SS",6},{"ss",7},{null,8}})'
  tb2='#table({"k","w"},{{"A","x"},{"b","y"},{"SS","z"},{"c","q"}})'
  tb3='#table({"k"},{{"a"},{"A"},{"ß"},{"SS"},{"ss"},{"STRASSE"},{null}})'   # 全列で比べても、大文字小文字だけが違う行
  for c in CMPS:
   out+=[f'Table.Distinct({tb3},{c})',f'Table.IsDistinct({tb3},{c})',f'Table.Distinct({tb},{c})',f'Table.Distinct({tb},{{{{"k"}},{c}}})',f'Table.Distinct({tb},{{{{"k","v"}},{c}}})',f'Table.IsDistinct({tb},{{{{"k"}},{c}}})',
         f'Table.Group({tb},"k",{{{{"n",each Table.RowCount(_),Int64.Type}}}},0,{c})',f'Table.Group({tb},"k",{{{{"n",each Table.RowCount(_),Int64.Type}}}},1,{c})',f'Table.Group({tb},{{"k"}},{{{{"s",each List.Sum([v]),Int64.Type}}}},1,{c})',
         f'Table.Group({tb},"k",{{{{"n",each Table.RowCount(_),Int64.Type}}}},0,{{{c}}})']
   for kind in ['JoinKind.Inner','JoinKind.LeftOuter','JoinKind.FullOuter','JoinKind.LeftAnti']:
    out+=[f'Table.NestedJoin({tb},{{"k"}},{tb2},{{"k"}},"nj",{kind},{c})',f'Table.NestedJoin({tb},"k",{tb2},"k","nj",{kind},{{{c}}})',f'Table.Join({tb},"k",Table.RenameColumns({tb2},{{{{"k","k2"}}}}),"k2",{kind},{c})',
          f'Table.Join({tb},{{"k"}},Table.RenameColumns({tb2},{{{{"k","k2"}}}}),{{"k2"}},{kind},{{{c}}})']
  out+=['Comparer.FromCulture("en-US",true)("A","a")','Comparer.OrdinalIgnoreCase("Straße","STRASSE")','Comparer.Equals(Comparer.OrdinalIgnoreCase,"A","a")','Comparer.Equals(Comparer.Ordinal,"A","a")','Comparer.OrdinalIgnoreCase("a")','Comparer.OrdinalIgnoreCase()','Comparer.FromCulture()',
        'Comparer.FromCulture("x",{1})("a","A")','Comparer.FromCulture("x",error "e")','(Comparer.FromCulture("x",true)) is function','Value.Type(Comparer.OrdinalIgnoreCase)','List.Sort({"b","A","a","B"},Comparer.OrdinalIgnoreCase)','List.Max({"b","A"},null,Comparer.OrdinalIgnoreCase)']
  return out

 def test_ignore_case_matches_python(self):
  cs=self.calls();used=self.check(cs);self.assertGreater(used,len(cs)*0.55,f'{used}/{len(cs)}')

 def test_names_are_ported(self):
  rs,_=self.both(['Comparer.OrdinalIgnoreCase("a","A")','List.Contains({"A"},"a",Comparer.OrdinalIgnoreCase)','Text.Contains("ABC","b",Comparer.OrdinalIgnoreCase)','List.Distinct({"a","A"},Comparer.OrdinalIgnoreCase)',
                  'Table.Distinct(#table({"k"},{{"a"},{"A"}}),{"k",Comparer.OrdinalIgnoreCase})'])
  self.assertNotIn({'unsupported':True},rs)
  self.assertEqual([r['ok'] for r in rs[:3]],[{'i':'0'},True,True])


if __name__=='__main__':unittest.main()
