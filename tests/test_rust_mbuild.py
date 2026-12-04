"""M の定数（Order.Ascending など）と、関数を作る関数（Splitter・Combiner・Comparer・Replacer）と、それを使う Table.FromList・ToList
（desktop/core/src/mlang/build.rs・段 6-16）が、Python（lib/navi_mlib.py）と同じか。評価の枠組みは test_rust_meval のものを借りる。
実行: python -m unittest tests.test_rust_mbuild -v
"""
import itertools,sys,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path.insert(0,str(ROOT/'tests'))
import test_rust_meval as me  # noqa: E402

CONSTS=['Any.Type', 'Binary.Type', 'Byte.Type', 'Character.Type', 'Currency.Type', 'Date.Type', 'DateTime.Type', 'DateTimeZone.Type', 'Decimal.Type', 'Double.Type', 'Duration.Type', 'Function.Type', 'Guid.Type', 'Int16.Type', 'Int32.Type', 'Int64.Type', 'Int8.Type', 'List.Type', 'Logical.Type', 'None.Type', 'Null.Type', 'Number.Type', 'Password.Type', 'Percentage.Type', 'Record.Type', 'Single.Type', 'Table.Type', 'Text.Type', 'Time.Type', 'Type.Type', 'Uri.Type']+['Order.Ascending','Order.Descending','JoinKind.Inner','JoinKind.LeftOuter','JoinKind.RightOuter','JoinKind.FullOuter','JoinKind.LeftAnti','JoinKind.RightAnti','JoinAlgorithm.Dynamic','JoinAlgorithm.RightIndex',
        'JoinSide.Left','JoinSide.Right','MissingField.Error','MissingField.Ignore','MissingField.UseNull','QuoteStyle.None','QuoteStyle.Csv','CsvStyle.QuoteAfterDelimiter','CsvStyle.QuoteAlways',
        'ExtraValues.List','ExtraValues.Error','ExtraValues.Ignore','GroupKind.Local','GroupKind.Global','Occurrence.First','Occurrence.Last','Occurrence.All','RoundingMode.Up','RoundingMode.ToEven',
        'Day.Sunday','Day.Saturday','RelativePosition.FromStart','RelativePosition.FromEnd','Precision.Double','Precision.Decimal','TraceLevel.Critical','TraceLevel.Verbose',
        'PercentileMode.ExcelInclusive','PercentileMode.SqlCont','TextEncoding.Utf8','TextEncoding.Utf16','TextEncoding.Unicode','TextEncoding.BigEndianUnicode','TextEncoding.Ascii','TextEncoding.Windows','TextEncoding.Utf32','Culture.Current']
TEXTS=['""','"a,b,c"','"a,,b"','",a,"','"a b  c"','" a b "','"x|y;z"','"abc"','"日本語,テキスト"','"\\"a,b\\",c"','"a\\"\\"b,c"','"AbcDef"','"ab12cd"','"a-b-c"','null','1','true','{1}','[a=1]','"a,b#(lf)c"','"１２３"']


class MBuildTest(unittest.TestCase):
 setUpClass=classmethod(me.MEvalTest.setUpClass.__func__)
 both=me.MEvalTest.both
 check=me.MEvalTest.check

 def calls(self):
  out=list(CONSTS)
  for x in TEXTS:
   for d in ('","','"|"','""','"ab"','null','1','"a"'):
    out.append(f'Splitter.SplitTextByDelimiter({d})({x})')
    out.append(f'Splitter.SplitTextByDelimiter({d}, QuoteStyle.Csv)({x})');out.append(f'Splitter.SplitTextByDelimiter({d}, QuoteStyle.None)({x})')
   for ds in ('{","}','{",","|"}','{"|",","}','{}','{""}','{"a","b"}','{"ab","a"}','{1}','null','{"|",";"}'):
    out.append(f'Splitter.SplitTextByEachDelimiter({ds})({x})');out.append(f'Splitter.SplitTextByEachDelimiter({ds}, null, true)({x})')
    out.append(f'Splitter.SplitTextByAnyDelimiter({ds})({x})')
   for p in ('{0,3}','{0}','{2,1}','{0,5,9}','{}','{-1}','{1.5}','null','{"a"}'):out.append(f'Splitter.SplitTextByPositions({p})({x})')
   for p in ('{1,2}','{3}','{0,2}','{-1}','{}','{5,5,5}','null'):out.append(f'Splitter.SplitTextByLengths({p})({x})')
   for n in ('1','2','3','0','-1','100','null','1.5'):out.append(f'Splitter.SplitTextByRepeatedLengths({n})({x})')
   out.append(f'Splitter.SplitByNothing()({x})');out.append(f'Splitter.SplitTextByWhitespace()({x})')
   for b,a in (('"a"','"b"'),('{"a","b"}','{"c","d"}'),('(c)=>c="a"','(c)=>c="B"'),('"-"','"-"'),('{}','{}'),('"a"','(c)=>c=","'),('{"1"}','{"a"}'),('5','"a"')):out.append(f'Splitter.SplitTextByCharacterTransition({b}, {a})({x})')
  for lst in ('{"a","b"}','{"a",null,"b"}','{}','{1}','{"a",true}','{{1}}','null','{"x"}','{"日","本","語"}'):
   for d in ('","','""','" - "','null','1'):out.append(f'Combiner.CombineTextByDelimiter({d})({lst})')
   for ds in ('{"-",","}','{"-"}','{}','{1}'):out.append(f'Combiner.CombineTextByEachDelimiter({ds})({lst})')
   for ln in ('{3,2}','{1}','{0,0}','{-1}','{}','{2,2,2}','{"a"}'):out.append(f'Combiner.CombineTextByLengths({ln})({lst})')
  for v,o,n in itertools.product(('"abcabc"','"a"','null','1','""','{1}'),('"a"','"b"','""','null','1','"abc"'),('"X"','""','null','1','"日"')):
   out.append(f'Replacer.ReplaceText({v}, {o}, {n})')
  for v,o,n in itertools.product(('1','"a"','null','{1}','1.0','[a=1]'),('1','"a"','null','{1}','1.0','[a=1]'),('9','"n"','null')):out.append(f'Replacer.ReplaceValue({v}, {o}, {n})')
  for a,b in itertools.product(('1','2','"a"','"b"','null','true','false','1.5','{1}','{2}','[a=1]','#nan'),('1','2','"a"','"b"','null','true','false','1.5','{1}','{2}','[a=1]','#nan')):
   out.append(f'Comparer.Ordinal({a}, {b})');out.append(f'Comparer.FromCulture("ja-JP")({a}, {b})');out.append(f'Comparer.Equals(Comparer.Ordinal, {a}, {b})')
  out+=['Comparer.FromCulture("ja-JP", true)','Comparer.FromCulture("ja-JP", false)("a","a")','Comparer.OrdinalIgnoreCase("A","a")','Comparer.Ordinal(1)','Comparer.Equals(5, 1, 1)']
  for lst,spl,col,df,ex in itertools.product(('{}','{"a,b","c"}','{"a,b,c","d"}','{"x"}','{null,"a,b"}','{1,2}','{"a,b"}'),('null','Splitter.SplitTextByDelimiter("|")','Splitter.SplitByNothing()','Splitter.SplitTextByDelimiter(",")','(x)=>{x}','5'),
                                          ('null','{"p","q"}','{"p"}','3','type table [p=text,q=text]'),('null','0','"d"'),('null','ExtraValues.Error','ExtraValues.Ignore','ExtraValues.List')):
   out.append(f'Table.FromList({lst}, {spl}, {col}, {df}, {ex})')
  for lst in ('{}','{"a,b"}','{1}'):out.append(f'Table.FromList({lst})')
  for t in ('#table({"a","b"},{{"x","y"},{"z",null}})','#table({"a"},{{1}})','#table({},{})','#table({"a","b"},{})','null'):
   out.append(f'Table.ToList({t})')
   for cb in ('null','Combiner.CombineTextByDelimiter("-")','Combiner.CombineTextByLengths({3,3})','(r)=>List.Count(r)','0','5'):out.append(f'Table.ToList({t}, {cb})')
  # 比べ方の引数をほかの関数に渡す（Comparer.Ordinal は大文字小文字を無視しないので、Rust がそのまま扱える）
  for f in ('List.Distinct({"a","A","a"}, {c})','List.Contains({"a"}, "A", {c})','List.PositionOf({"a","b"}, "b", 0, {c})','Text.Contains("abc", "B", {c})','Text.StartsWith("abc", "A", {c})','List.Union({{"a"},{"A","a"}}, {c})',
            'Table.Distinct(#table({"a"},{{"a"},{"A"},{"a"}}), {c})','Table.Group(#table({"a"},{{"a"},{"A"},{"a"}}), "a", {{"n",(s)=>Table.RowCount(s)}}, 1, {c})'):
   for c in ('Comparer.Ordinal','Comparer.FromCulture("ja-JP")','Comparer.OrdinalIgnoreCase','Comparer.FromCulture("ja-JP", true)','null'):out.append(f.replace('{c}',c))
  return out

 def test_build_functions_match_python(self):
  cs=self.calls();used=self.check(cs);self.assertGreater(used,len(cs)*0.55,f'{used}/{len(cs)}')

 def test_every_constant_is_ported(self):
  rs,_=self.both(CONSTS)
  self.assertEqual([c for c,r in zip(CONSTS,rs) if r.get('unsupported')],[],'Rust へ移していない定数がある')

 def test_the_names_are_ported(self):
  rs,_=self.both(['Order.Descending','Splitter.SplitTextByDelimiter(",")("a,b")','Combiner.CombineTextByDelimiter("-")({"a","b"})','Comparer.Ordinal(1,2)'])
  self.assertNotIn({'unsupported':True},rs)


if __name__=='__main__':unittest.main()
