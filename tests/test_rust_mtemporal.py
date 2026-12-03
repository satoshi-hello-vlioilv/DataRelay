"""M の日付・日時・タイムゾーン付き日時・時刻・期間の値（desktop/core/src/mlang/temporal.rs・段 6-11）が、Python（datetime・timedelta）と同じか。

コンストラクター（#date・#datetime・#datetimezone・#time・#duration）を、いろいろな値（範囲の端・うるう年・小数の秒・数でない値）で呼び、
できた値どうしの演算（+ - * / & と比べ）・並べ替え・等しいかを、総当たりで Python と比べる。評価の枠組みは test_rust_meval のものを借りる。
実行: python -m unittest tests.test_rust_mtemporal -v
"""
import itertools,sys,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path.insert(0,str(ROOT/'tests'))
import test_rust_meval as me  # noqa: E402

DATES=['#date(2026,1,2)','#date(2024,2,29)','#date(1,1,1)','#date(9999,12,31)','#date(2026,12,31)','#date(2000,3,1)']
DTS=['#datetime(2026,1,2,3,4,5)','#datetime(2026,1,2,3,4,5.25)','#datetime(1,1,1,0,0,0)','#datetime(9999,12,31,23,59,59.999999)','#datetime(2024,2,29,12,0,0)','#datetime(2026,1,2,0,0,0)']
TZS=['#datetimezone(2026,1,2,3,4,5,9,0)','#datetimezone(2026,1,2,3,4,5,-5,30)','#datetimezone(2026,1,2,3,4,5,0,0)','#datetimezone(2026,1,1,0,0,0,9,0)','#datetimezone(1,1,1,0,0,0,0,0)','#datetimezone(9999,12,31,23,59,59,-12,0)']
TIMES=['#time(0,0,0)','#time(12,30,45)','#time(23,59,59.999999)','#time(24,0,0)','#time(6,0,0.5)']
DURS=['#duration(0,0,0,0)','#duration(1,0,0,0)','#duration(0,1,30,0)','#duration(-1,0,0,0)','#duration(0,-5,0,0)','#duration(10,12,34,56)','#duration(0,0,0,1)','#duration(999999999,0,0,0)','#duration(0,0,0,86400)','#duration(-3,23,59,59)','#duration(1000000000,0,0,0)']
NUMS=['0','1','2','-1','3','1.5','0.5','-2.5','10','1e300','#nan','#infinity','0.1']
BAD=['null','true','"x"','{1}','[a=1]']


class MTemporalTest(unittest.TestCase):
 setUpClass=classmethod(me.MEvalTest.setUpClass.__func__)
 both=me.MEvalTest.both
 check=me.MEvalTest.check

 def calls(self):
  out=[]
  ys=['2026','2024','1','9999','0','10000','-1','1.5','null','"2026"','true','100000000000000000000']
  ms=['1','2','12','0','13','-1','1.5']
  ds=['1','28','29','30','31','32','0','-1']
  for y,m,d in itertools.product(ys,ms[:3]+['0','13'],ds[:5]+['0']):out.append(f'#date({y},{m},{d})')
  for y,m,d in itertools.product(['2026','2024','2100','1900'],['2','4','12'],ds):out.append(f'#date({y},{m},{d})')
  out+=['#date()','#date(1,2)','#date(1,2,3,4)']
  hs=['0','1','23','24','25','-1','1.5','null','"3"']
  ss=['0','5','59','60','5.25','5.9999995','5.9999994','-1','0.0000005','59.9999996','null','"5"','true','#nan','#infinity','1e300']
  for h,mi,s in itertools.product(hs,['0','59','60','-1'],ss):out.append(f'#datetime(2026,1,2,{h},{mi},{s})');out.append(f'#time({h},{mi},{s})')
  for y,m,d in itertools.product(['2026','0','10000'],['1','13'],['1','32']):out.append(f'#datetime({y},{m},{d},0,0,0)')
  out+=['#datetime()','#datetime(1,2,3,4,5)']
  for oh,om in itertools.product(['0','9','-5','23','24','-24','1.5','null','"9"'],['0','30','59','60','-30','90','-90','null']):out.append(f'#datetimezone(2026,1,2,3,4,5,{oh},{om})')
  out+=['#datetimezone(2026,13,2,3,4,5,0,0)','#datetimezone()']
  for d,h,mi,s in itertools.product(['0','1','-1','2.0','999999999','1000000000','-999999999','-1000000000','null','"1"','true','1.5'],['0','24','-25','1'],['0','60'],['0','86400','-1']):out.append(f'#duration({d},{h},{mi},{s})')
  out+=['#duration(1,0,0,0.5)','#duration(0,0,0,0.0000004)','#duration(1)']
  vals=DATES+DTS+TZS+TIMES+DURS[:10]
  for v in vals:
   out.append(v);out.append(f'-({v})');out.append(f'{v} = {v}');out.append(f'{v} <> {v}')
  for a,b in itertools.product(vals,vals):
   for op in ('+','-','*','/','&','=','<','>','<=','>=','<>'):out.append(f'{a} {op} {b}')
  for a,n in itertools.product(DURS+DATES[:2]+DTS[:2]+TIMES[:2],NUMS+BAD):
   for op in ('+','-','*','/','&','=','<'):out.append(f'{a} {op} ({n})');out.append(f'({n}) {op} {a}')
  for a in DATES+DTS+TZS+TIMES:out.append(f'{a} & null');out.append(f'null & {a}')
  # 割り算の丸め（ちょうど半分は偶数へ。1 秒 ÷ 128 は 7812.5 マイクロ秒）
  for k,n in itertools.product(('1','3','5','7','9','-1','-3'),('128','-128','256','64','3','7','1','0','1.5','-0.5','0.25','0.1')):out.append(f'#duration(0,0,0,{k}) / ({n})');out.append(f'#duration(0,0,0,{k}) * ({n})')
  # 並べ替え・最大・最小・等しさ（遠い年のタイムゾーン付きは、秒の浮動小数で比べる）
  out.append('List.Sort({'+','.join(DATES)+'})');out.append('List.Sort({'+','.join(DTS)+'})');out.append('List.Sort({'+','.join(TZS)+'})')
  out.append('List.Sort({'+','.join(TIMES)+'})');out.append('List.Sort({'+','.join(DURS[:10])+'})');out.append('List.Sort({'+','.join(DATES+DTS+TZS+TIMES+DURS[:5]+['"b"','null','1','true'])+'})')
  out.append('List.Max({'+','.join(DTS)+'})');out.append('List.Min({'+','.join(TZS)+'})');out.append('List.Max({'+','.join(DURS[:10])+'})')
  out.append('List.Sort({#datetimezone(1,1,1,0,0,0,0,0),#datetimezone(1,1,1,0,0,0.000001,0,0)})')
  out.append('List.Sort({#datetimezone(9999,12,31,0,0,0.000001,0,0),#datetimezone(9999,12,31,0,0,0,0,0)})')
  out+=['{#date(2026,1,2)} = {#date(2026,1,2)}','[a=#date(2026,1,2)] = [a=#date(2026,1,2)]','#date(2026,1,2) is date','#date(2026,1,2) is datetime','#duration(1,0,0,0) is duration','#time(1,0,0) is time',
        '#datetimezone(2026,1,2,3,4,5,9,0) is datetimezone','#datetime(2026,1,2,3,4,5) is datetimezone','#date(2026,1,2) as date','#date(2026,1,2) as text','#date(2026,1,2) is nullable date']
  return out

 def test_temporal_values_match_python(self):
  cs=self.calls();used=self.check(cs);self.assertGreater(used,len(cs)*0.55,f'{used}/{len(cs)}')

 def test_the_names_are_ported(self):
  rs,_=self.both(['#date(2026,1,2)','#time(1,2,3)','#duration(1,2,3,4)'])
  self.assertNotIn({'unsupported':True},rs)


if __name__=='__main__':unittest.main()
