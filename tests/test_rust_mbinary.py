"""M のバイナリ値（desktop/core/src/mlang/binary.rs・段 6-33）が、Python（lib/navi_mlib.py・lib/navi_msource.py の MBinary）と同じか。

#binary・Binary.FromText・Binary.Length・Text.FromBinary・Text.ToBinary・Lines.FromBinary を、いろいろな値（文字コード・BOM・壊れたバイト・
空・誤りのセル・型違い）で呼び、答え（バイナリはバイトの 16 進）が Python と同じか。バイナリを渡された既存の関数（Value.Is・比べる・文字にする・
並べ替え・Table・List の中身など）も、Rust が答えた物は Python と同じでなければならない（決められない物は Rust が Unsupported と答える）。
実行: python -m unittest tests.test_rust_mbinary -v
"""
import itertools,random,sys,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path.insert(0,str(ROOT/'tests'))
import test_rust_meval as me  # noqa: E402

B64=['""','"Q==="','"===="','"QQ=A"','"QUJD=="','"QQ==QQ"','"QQ=="','"QUI="','"QUJD"','"QUJDRA=="','"SGVsbG8gV29ybGQ="','"44GC44GE"','"/+8="','"QQ"','"QQ="','"Q"','"QUJD="','"QQ==QQ=="','"=QQ="','"Q Q = ="',
     '"QUJD\\n"','"あ"','"QR=="','"QUJD===="','null','1','true','{1}','[a=1]','#date(2026,1,2)','error "e"','1/0']
BYTES=['{}','{0}','{65,66,67}','{255}','{256}','{-1}','{65.9}','{65.5,66.1}','{true,false}','{null}','{"65"}','{"a"}','{1/0}','{error "e"}','{#nan}','{#infinity}','{{1}}','{[a=1]}',
       '{0,1,2,3,4,5,6,7,8,9,10,255,254}','{239,187,191,65}','{255,254,65,0}','{254,255,0,65}','{227,129,130}','{130,160}','{128}','{255,255}','{65,0}','{65}',
       '"QUJD"','"QQ=="','"QQ"','null','1','1.5','true','[a=1]','#date(2026,1,2)','error "e"']
CPS=['null','0','1','65001','1200','1201','20127','1252','932','12000','20932','51932','50220','936','-1','1.5','1200.0','932.0','"932"','"utf-8"','true','false','""','{}','{1}','[a=1]','#nan',
     '#infinity','1e30','#date(2026,1,2)']
TEXTS=['""','"a"','"abc"','"あいう"','"é"','"😀"','"a\\nb"','"a\\r\\nb"','"\\u00e9\\u3042"','"\\ufeff"','"\\ufeffa"','"x"&"y"','null','1','true','{"a"}','[a=1]','error "e"','1/0','"\\u0000"','"\\ud7ff"','"\\uffff"']
DATAS=['{}','{65}','{65,66,67}','{239,187,191}','{239,187,191,227,129,130}','{227,129,130}','{255,254}','{255,254,65,0}','{255,254,65,0,66}','{254,255,0,65}','{254,255,0}',
       '{130,160}','{130,160,130,162}','{130}','{130,160,65}','{227,129}','{255}','{192,128}','{237,160,128}','{240,159,152,128}','{240,159,152}','{244,144,128,128}','{65,128,66}',
       '{0x41}' if False else '{65,0,66,0}','{65,0,66}','{0,216,65,0}','{0,216}','{0,220,0,216}','{61,216,0,222}','{97,0,0,0,98,0,0,0}','{97,0,0,0,98}','{0,0,17,0}','{0,0,0,0}',
       '{129,141,143,144,157,65}','{128,159,160,255}','{27,36,66,36,34,27,40,66}','{164,162}','{142,161}','{143,176,161}','{13,10}','{65,13,10,66,10,13,67}','{11,12,28,29,30,133}',
       '{194,133}']                               # U+2028・U+2029（226,128,168・169）は、出力の行を割るので、別に長さで比べる


class MBinaryTest(unittest.TestCase):
 setUpClass=classmethod(me.MEvalTest.setUpClass.__func__)
 both=me.MEvalTest.both
 check=me.MEvalTest.check

 def calls(self):
  out=[]
  for b in B64:out+=[f'#binary({b})',f'Binary.FromText({b})',f'Binary.FromText({b},BinaryEncoding.Base64)',f'Binary.Length(Binary.FromText({b}))',f'Text.FromBinary(Binary.FromText({b}))']
  for b in BYTES:out+=[f'#binary({b})',f'Binary.Length(#binary({b}))',f'Binary.Length(#binary({b}))=Binary.Length(#binary({b}))']
  for d in ['{65}','{65,66}','{65,66,67,68}','{65,66,67,68,69}','{255,255}','{251}','{0}','{250,251,252,253}']:
   out+=[f'Text.From(#binary({d}))',f'Text.From(#binary({d}))&"x"',f'Binary.FromText(Text.From(#binary({d}))) = #binary({d})',f'Text.Length(Text.From(#binary({d})))']
  out+=['Binary.Length(null)','Binary.Length(1)','Binary.Length("a")','Binary.Length(#binary({}))','Binary.Length()','Binary.Length(#binary({1}),2)','#binary()','#binary({1},2)']
  for d in DATAS:
   b=f'#binary({d})'
   out+=[f'Text.FromBinary({b})',f'Lines.FromBinary({b})',f'Lines.FromBinary({b},null,null,65001)']
   for cp in CPS:
    out.append(f'Text.FromBinary({b},{cp})')
   for cp in ['65001','932','1200','1201','20127','1252','12000','null','0']:out.append(f'Lines.FromBinary({b},null,null,{cp})')
  for d in ['{226,128,168,65,226,128,169}','{65,226,128,168,66}','{226,128,168}']:
   out+=[f'Text.Length(Text.FromBinary(#binary({d})))',f'Text.Length(Text.FromBinary(#binary({d}),65001))',f'List.Count(Lines.FromBinary(#binary({d})))',
         f'Lines.FromBinary(#binary({d})){{0}}=null',f'List.Transform(Lines.FromBinary(#binary({d})),each Text.Length(_))']
  out+=['Text.FromBinary(null)','Text.FromBinary(null,error "e")','Text.FromBinary(1)','Text.FromBinary("a")','Text.FromBinary()','Text.FromBinary(#binary({65}),1,2)','Lines.FromBinary(null)','Lines.FromBinary(1)',
        'Lines.FromBinary(#binary({65}),null,null,error "e")','Text.FromBinary(error "e",error "f")','Text.FromBinary(#binary({65}),error "f")']
  for t in TEXTS:
   out+=[f'Text.ToBinary({t})',f'Binary.Length(Text.ToBinary({t}))']
   for cp in CPS:out.append(f'Text.ToBinary({t},{cp})')
   out+=[f'Text.FromBinary(Text.ToBinary({t}))',f'Text.FromBinary(Text.ToBinary({t},1200),1200)',f'Text.FromBinary(Text.ToBinary({t},65001,true))']
  out+=['Text.ToBinary()','Text.ToBinary("a",65001,true,1)','Text.ToBinary("a",error "e")','Text.ToBinary(error "e",error "f")']
  # バイナリを渡された、ほかの関数・演算
  v='#binary({65,66,67})';w='#binary({65,66,68})';e='#binary({})'
  for x in [v,w,e]:
   for f in ['Value.Is({0}, type binary)','Value.Is({0}, type any)','Value.Is({0}, type text)','Value.Is({0}, type nullable binary)','Value.Equals({0},{0})','Value.Equals({0},null)','Value.Equals({0},"ABC")',
             '{0}={0}','{0}<>{0}','{0}={1}','{0}<>{1}','{0}<{1}','{0}>{1}','{0}<={0}','{0}<1','{0}&{0}','{0}+{0}','-{0}','not {0}','if {0} then 1 else 2','{0} is binary','{0} is text','{0} as binary','{0} as text',
             'Text.From({0})','Text.Length({0})','Number.From({0})','Logical.From({0})','Date.From({0})','Value.Type({0})','Value.Metadata({0})','Value.RemoveMetadata({0})','Binary.Buffer({0})',
             'Table.Buffer({0})','List.Buffer({0})','{{ {0}, {0} }}','List.Count({{ {0}, {0} }})','List.Distinct({{ {0}, {0}, {1} }})','List.Contains({{ {0} }},{0})','List.Sort({{ {0}, {1} }})','List.Max({{ {0}, {1} }})',
             'List.PositionOf({{ {0}, {1} }},{1})','List.Select({{ {0}, {1} }}, each _ = {1})','List.First({{ {0} }})','List.Sum({{ {0} }})','[a = {0}]','[a = {0}][a]','[a = {0}] = [a = {0}]',
             'Record.FieldValues([a = {0}])','Record.ToTable([a = {0}])','#table({{"a"}},{{{{{0}}}}})','Table.RowCount(#table({{"a"}},{{{{{0}}}}}))','Table.Column(#table({{"a"}},{{{{{0}}}}}),"a")',
             '#table({{"a"}},{{{{{0}}}}}) = #table({{"a"}},{{{{{0}}}}})','Table.Distinct(#table({{"a"}},{{{{{0}}}}}))','Table.Sort(#table({{"a"}},{{{{{0},{1}}}}}),"a")','Table.Group(#table({{"a"}},{{{{{0}}}}}),"a",{{}})',
             'Table.TransformColumnTypes(#table({{"a"}},{{{{{0}}}}}),{{{{"a",type text}}}})','Table.SelectRows(#table({{"a"}},{{{{{0}}}}}), each [a] = {0})','Text.Combine({{ {0} }})','Text.Format("#{{0}}",{{ {0} }})',
             'Number.IsNaN({0})','Function.Invoke({0},{{}})','{0}(1)','{0}{{0}}','{0}[a]','Record.Field({0},"a")','List.Transform({{1}}, each {0})','try {0} otherwise 1','try Binary.Length({0}) otherwise 1']:
    out.append(f.format(x,w))
  return out

 def test_binary_functions_match_python(self):
  cs=self.calls();used=self.check(cs);self.assertGreater(used,len(cs)*0.35,f'{used}/{len(cs)}')

 def test_names_are_ported(self):
  rs,_=self.both(['#binary({65})','Binary.FromText("QQ==")','Binary.Length(#binary({65}))','Text.FromBinary(#binary({65}))','Text.ToBinary("a")','Lines.FromBinary(#binary({65}))'])
  self.assertNotIn({'unsupported':True},rs)
  self.assertEqual(rs[0],{'ok':{'bin':'41'}})

 def test_common_inputs_are_answered_by_rust(self):
  """よくある形は Rust が自分で答える（Unsupported に逃げて Python と比べていない退行を見つける）。"""
  must=['Text.FromBinary(#binary({65,66}))','Text.FromBinary(#binary({227,129,130}))','Text.FromBinary(#binary({130,160}),932)','Text.FromBinary(#binary({130,160}))','Text.FromBinary(#binary({65,0}),1200)',
        'Text.FromBinary(#binary({0,65}),1201)','Text.FromBinary(#binary({65}),20127)','Text.FromBinary(#binary({233}),1252)','Text.FromBinary(#binary({239,187,191,65}))','Text.FromBinary(#binary({255,254,65,0}))',
        'Lines.FromBinary(#binary({65,13,10,66}))','Text.ToBinary("abc")','Text.ToBinary("あ")','Text.ToBinary("あ",1200)','Text.ToBinary("a",20127)','Binary.Length(#binary({1,2,3}))','Binary.Length(Binary.FromText("QUJD"))',
        '#binary("QUJD")','Text.From(#binary({65}))','#binary({1,2}) = #binary({1,2})']
  rs,_=self.both(must)
  self.assertEqual([must[i] for i,r in enumerate(rs) if r.get('unsupported')],[])

 def test_random_bytes_decode_like_python(self):
  """バイトの並びを乱数で作り、どの文字コードでも Python と同じに読めるか（読み替えの細部が決まらない場合は Rust が Unsupported）。"""
  rng=random.Random(20261206);cs=[]
  for _ in range(400):
   n=rng.randint(0,12);alpha=rng.choice([list(range(256)),[0,1,13,10,65,66,0x80,0xe3,0x81,0x82,0xff,0xfe,0xd8,0xdc,0xef,0xbb,0xbf],list(range(0x20,0x7f))])
   data='{'+','.join(str(rng.choice(alpha)) for _ in range(n))+'}'
   cp=rng.choice(['null','65001','932','1200','1201','20127','1252','12000','20932','50220'])
   cs.append(f'Text.FromBinary(#binary({data}),{cp})');cs.append(f'Lines.FromBinary(#binary({data}))')
  used=self.check(cs);self.assertGreater(used,len(cs)*0.4,f'{used}/{len(cs)}')


if __name__=='__main__':
 unittest.main()
