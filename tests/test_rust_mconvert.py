"""M の日付・日時・時刻・期間への変換（desktop/core/src/mlang/convert.rs・段 6-18）が、Python（lib/navi_mconv.py）と同じか。

Date.From・DateTime.From・Time.From・Duration.From・FromText・ToText・Date.FromRecord を、値・整数の通し番号・期間の文字・型違いで総当たりに呼び、
答え（値・誤りの文・誤りの種類と詳細）を Python と比べる。小数の通し番号は Rust は Unsupported（回す）。文字から読む処理は test_rust_mdatetext。
実行: python -m unittest tests.test_rust_mconvert -v
"""
import itertools,sys,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path.insert(0,str(ROOT/'tests'))
import test_rust_meval as me  # noqa: E402

TEMPORAL=['#date(2026,1,2)','#date(1,1,1)','#date(9999,12,31)','#datetime(2026,1,2,3,4,5)','#datetime(2026,1,2,3,4,5.25)','#datetime(1,1,1,0,0,0)','#datetime(9999,12,31,23,59,59.999999)',
          '#datetimezone(2026,1,2,3,4,5,9,0)','#datetimezone(1,1,1,0,0,0,0,0)','#datetimezone(9999,12,31,23,59,59,-12,0)','#time(0,0,0)','#time(12,30,45)','#time(23,59,59.999999)',
          '#duration(0,0,0,0)','#duration(1,2,3,4)','#duration(-1,0,0,0)','#duration(0,0,0,1)','#duration(0,0,0,-1)','#duration(999999999,0,0,0)']
NUMS=['0','1','-1','45000','45000.0','2958465','2958466','-693593','-693594','-1000000','1e10','1e300','0.5','45000.5','-0.5','1.0000001','#nan','#infinity','-#infinity','999999999','1000000000','-999999999','-1000000000','100000.0']
OTHERS=['null','true','false','{1}','[a=1]','"x"','""','Date.From','type number']
CULT=['null','"ja-JP"','"en-US"','[Culture="en-US"]','[Format="yyyy"]','1','true']
DURTEXT=['"1:02"','"01:02:03"','"1.02:03:04"','"1.02:03:04.5"','"-1:02"','"-1.02:03:04.5"','"12:30"','"0:0"','"0:0:0"','"99:99:99"','"1.2:3:4.1234567"','"1:2:3.123456789"','"  1:02  "',
         '"\t1:02\n"','"1:02\x0b"','"\x0c1:02"','"1:02\x1c"','"\x1d1:02\x1e"','"1:02\x1f"','"1:02\x85"','"1:02\u2003"','"1.02"','"1"','"abc"','""','" "','"1:2:3:4"','"1:234"','"123:4"','"1:02:03."','"1:02:03.x"','"+1:02"','"--1:02"','"1 .02:03"','"1.02:03.5"','"999999999.0:0"',
         '"999999999.23:59:59.999999"','"999999999.24:00:00"','"1000000000.0:0"','"0.0:0:0"','"00.00:00:00.000000"','"1.2.3:4"','"1.02:03:04.5 x"','"12:30:45.1"','"-0:0:0.000001"',
         '"1,02:03"','"１:02"','"1:０2"','"1:02\xa0"','"-"','"1."','".1:02"','"1.:02"','"1:02:"']
DURNUMS=['0','1','-1','2','100','999999999','1000000000','-999999999','1.5','0.5','#nan','1e300','2.0']


class MConvertTest(unittest.TestCase):
 setUpClass=classmethod(me.MEvalTest.setUpClass.__func__)
 both=me.MEvalTest.both
 check=me.MEvalTest.check

 def calls(self):
  out=[]
  for f,v in itertools.product(['Date.From','DateTime.From','Time.From','Duration.From','Duration.ToText','Duration.FromText'],TEMPORAL+NUMS+OTHERS+DURTEXT[:8]):out.append(f'{f}({v})')
  for f,v,c in itertools.product(['Date.From','DateTime.From','Time.From'],TEMPORAL[:8]+NUMS[:6]+['null','"x"','true'],CULT):out.append(f'{f}({v},{c})')
  for t in DURTEXT:out.append(f'Duration.From({t})');out.append(f'Duration.FromText({t})')
  for n in DURNUMS:out.append(f'Duration.From({n})')
  for v in TEMPORAL+['null','1','"1:02"']:out.append(f'Duration.ToText({v},"c")')
  out+=['Duration.ToText(#duration(0,0,0,0.5)-#duration(0,0,0,0))','Duration.ToText(#time(1,0,0.5)-#time(0,0,0))','Duration.ToText(#time(0,0,0)-#time(0,0,0.000001))','Duration.ToText(#time(0,0,0)-#time(1,2,3.5))',
        'Duration.ToText(#datetime(2026,1,1,0,0,0)-#datetime(2024,2,29,12,34,56.789012))','Duration.ToText(#datetime(1,1,1,0,0,0)-#datetime(9999,12,31,0,0,0.999999))',
        'Duration.From(Duration.ToText(#duration(3,4,5,6)))=#duration(3,4,5,6)','Duration.FromText(Duration.ToText(#duration(-3,-4,-5,-6)))=#duration(-3,-4,-5,-6)',
        'Duration.From()','Duration.From(1,2)','Date.From()','Date.From(1,2,3)','Duration.FromText()']
  # 文化圏の引数が先に評価される
  out+=['Date.From(error "v",error "c")','Date.From(null,error "c")','Date.From(error "v")','Date.From(45000,error "c")','Time.From(#time(1,2,3),error "c")','DateTime.From(1,error "c")','Date.From(error "v",1)']
  # 引数を渡さない ToText の細部
  parts=['2026','2024','0','1','10000','-1','null','"2026"','1.5','1e30','true','#nan','12','13']
  for y,m,d in itertools.product(parts,['1','2','12','0','13','null','1.5'],['1','29','30','31','32','0','null']):out.append(f'Date.FromRecord([Year={y},Month={m},Day={d}])')
  out+=['Date.FromRecord([Year=2026,Month=1])','Date.FromRecord([Year=2026])','Date.FromRecord([])','Date.FromRecord([Month=1,Day=1,Year=2026])','Date.FromRecord(1)','Date.FromRecord(null)','Date.FromRecord({1})',
        'Date.FromRecord([Year=2026,Month=1,Day=2,Extra=1/0])','Date.FromRecord([Year=1/0,Month=1,Day=2])','Date.FromRecord([Year="2026",Month="1",Day="2"])','Date.FromRecord([Year="x",Month=1,Day=2])',
        'Date.FromRecord([Year=2026,Month=1,Day=2],1)','Date.FromRecord()']
  return out

 def test_conversions_match_python(self):
  cs=self.calls();used=self.check(cs);self.assertGreater(used,len(cs)*0.5,f'{used}/{len(cs)}')

 def test_texts_to_dates_go_to_python(self):
  rs,_=self.both(['Date.From(45000.5)','Duration.From(1.5)','Duration.ToText(1)'])
  self.assertEqual(rs,[{'unsupported':True}]*3)
  rs,_=self.both(['Date.From("2026-01-02")','DateTime.From("2026/1/2 3:04")','Time.From("3:04")'])   # 文字から読む処理は datetext.rs（段 6-21）で動く
  self.assertEqual(rs,[{'ok':{'d':'2026-01-02'}},{'ok':{'dt':'2026-01-02T03:04:00'}},{'ok':{'t':'03:04:00'}}])

 def test_the_names_are_ported(self):
  rs,_=self.both(['Date.From(#datetime(2026,1,2,3,4,5))','Duration.From("1:02")','Duration.ToText(#duration(1,2,3,4))','Date.FromRecord([Year=2026,Month=1,Day=2])','Time.From(#datetime(2026,1,2,3,4,5))'])
  self.assertNotIn({'unsupported':True},rs)


if __name__=='__main__':unittest.main()
