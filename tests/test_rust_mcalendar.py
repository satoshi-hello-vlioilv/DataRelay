"""M の日付・時刻・期間の部品の取り出しと暦の計算（desktop/core/src/mlang/calendar.rs・段 6-17）が、Python（lib/navi_mlib.py）と同じか。

Date.Year〜EndOfDay・Add*・DayOfWeek 系・StartOf/EndOfWeek・Time.*・Duration.*・ToRecord を、範囲の端・うるう年・月末・タイムゾーン付き・
型違い・数でない引数で総当たりに呼び、答え（値・誤りの文）を Python と比べる。Python が AttributeError を出す入力は、Rust は Unsupported（回す）。
実行: python -m unittest tests.test_rust_mcalendar -v
"""
import itertools,sys,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path.insert(0,str(ROOT/'tests'))
import test_rust_meval as me  # noqa: E402

DATES=['#date(2026,1,2)','#date(2024,2,29)','#date(1,1,1)','#date(9999,12,31)','#date(2026,12,31)','#date(2000,3,1)','#date(2100,2,28)','#date(1900,3,31)','#date(2026,6,30)','#date(9999,12,1)','#date(1,1,7)','#date(2026,3,1)']
DTS=['#datetime(2026,1,2,3,4,5)','#datetime(2026,1,2,3,4,5.25)','#datetime(1,1,1,0,0,0)','#datetime(9999,12,31,23,59,59.999999)','#datetime(2024,2,29,12,0,0)','#datetime(2026,11,30,23,0,0)','#datetime(2026,5,15,0,0,0)']
TZS=['#datetimezone(2026,1,2,3,4,5,9,0)','#datetimezone(2026,1,2,3,4,5,-5,30)','#datetimezone(2026,1,2,3,4,5,0,0)','#datetimezone(1,1,1,0,0,0,0,0)','#datetimezone(9999,12,31,23,59,59,-12,0)','#datetimezone(2026,3,31,10,20,30.5,5,45)','#datetimezone(2026,1,2,3,4,5,-0,-30)']
TIMES=['#time(0,0,0)','#time(12,30,45)','#time(23,59,59.999999)','#time(6,0,0.5)','#time(7,0,3)']
DURS=['#duration(0,0,0,0)','#duration(1,0,0,0)','#duration(0,1,30,0)','#duration(-1,0,0,0)','#duration(0,-5,0,0)','#duration(10,12,34,56)','#duration(0,0,0,1)','#duration(999999999,0,0,0)','#duration(-3,23,59,59)','#duration(0,0,0,0.5)','#duration(0,0,0,-0.25)','#duration(-1,-1,-1,-1.5)','#duration(0,0,-1,0)','#duration(400,0,0,1)','#duration(-400,0,0,-1)']
NS=['0','1','2','-1','7','12','13','-12','-13','100','10000','-10000','1.5','-1.5','0.5','1e10','999999999','1000000000','-999999999','-1000000000','#nan','#infinity','null','true','"3"','"x"','{1}','1e300']
FIRST=['0','1','2','6','7','-1','-8','1.9','null','true','"2"','#nan','{1}','1e30']
FRAC=['(#time(1,0,0.5)-#time(1,0,0))','(#time(1,0,0)-#time(1,0,0.25))','(#datetime(2026,1,1,0,0,1.5)-#datetime(2026,1,1,0,0,0))','(#datetime(1,1,1,0,0,0)-#datetime(9999,12,31,0,0,0.999999))','(#time(0,0,0.000001)-#time(0,0,0))','(#time(0,0,0)-#time(1,2,3.000004))','(#datetime(2026,1,1,0,0,0)-#datetime(2024,2,29,12,34,56.789012))']
BAD=['null','true','"x"','1','1.5','{1}','[a=1]','#duration(1,0,0,0)','#time(1,2,3)']
ALL=DATES+DTS+TZS+TIMES+DURS+FRAC+BAD


class MCalendarTest(unittest.TestCase):
 setUpClass=classmethod(me.MEvalTest.setUpClass.__func__)
 both=me.MEvalTest.both
 check=me.MEvalTest.check

 def calls(self):
  out=[]
  one=['Date.Year','Date.Month','Date.Day','Date.DayOfYear','Date.QuarterOfYear','Date.DaysInMonth','Date.IsLeapYear','Date.StartOfMonth','Date.StartOfYear','Date.StartOfQuarter',
       'Date.StartOfDay','Date.EndOfMonth','Date.EndOfYear','Date.EndOfQuarter','Date.EndOfDay','DateTime.Date','DateTime.Time','DateTimeZone.RemoveZone','DateTimeZone.ZoneHours',
       'Time.Hour','Time.Minute','Time.Second','Time.StartOfHour','Date.ToRecord','DateTime.ToRecord','Time.ToRecord']+[f'Duration.{n}' for n in ('Days','Hours','Minutes','Seconds','TotalDays','TotalHours','TotalMinutes','TotalSeconds')]
  for f,v in itertools.product(one,ALL):out.append(f'{f}({v})')
  out+=[f'{f}()' for f in one[:3]]+[f'{f}(#date(2026,1,2),1)' for f in one[:3]]
  for f,v,n in itertools.product(['Date.AddDays','Date.AddWeeks','Date.AddMonths','Date.AddQuarters','Date.AddYears'],ALL,NS):out.append(f'{f}({v},{n})')
  out+=['Date.AddDays(null,1/0)','Date.AddDays(#date(2026,1,2))','Date.AddDays(#date(2026,1,2),1,2)']
  # 月末・うるう年・年の端
  for f,n in itertools.product(['Date.AddMonths','Date.AddQuarters','Date.AddYears'],['1','-1','12','-12','13','2','3','4','-3','120','-120','1000','-1000','8000','-8000']):
   for d in DATES+TZS[:2]+DTS[:3]:out.append(f'{f}({d},{n})')
  for f,v,fd in itertools.product(['Date.DayOfWeek','Date.WeekOfYear','Date.WeekOfMonth','Date.StartOfWeek','Date.EndOfWeek'],ALL,FIRST[:6]+['null']):out.append(f'{f}({v},{fd})')
  for f,v in itertools.product(['Date.DayOfWeek','Date.WeekOfYear','Date.WeekOfMonth','Date.StartOfWeek','Date.EndOfWeek'],ALL):out.append(f'{f}({v})')
  for f,fd in itertools.product(['Date.DayOfWeek','Date.WeekOfYear','Date.WeekOfMonth','Date.StartOfWeek','Date.EndOfWeek'],FIRST):
   for v in ('#date(2026,1,2)','#datetime(2026,1,2,3,4,5)','#date(1,1,1)','#date(9999,12,31)'):out.append(f'{f}({v},{fd})')
  # 週の初めの曜日を日付ごとに 0〜6 で（2026 年の 1 年ぶん）
  for day in range(1,60,3):
   for fd in range(7):out.append(f'Date.WeekOfYear(Date.AddDays(#date(2026,1,1),{day}),{fd})');out.append(f'Date.WeekOfMonth(Date.AddDays(#date(2026,1,1),{day}),{fd})');out.append(f'Date.DayOfWeek(Date.AddDays(#date(2026,1,1),{day}),{fd})')
  # 結果を次の関数へ（種類が保たれるか）
  out+=[f'Date.Year(Date.StartOfMonth({v}))' for v in DATES+DTS+TZS]+[f'DateTime.Date(Date.EndOfMonth({v}))' for v in DTS+TZS]
  out+=['Date.AddDays(#date(2026,1,2),1) = #date(2026,1,3)','Duration.Days(#datetime(2026,1,3,0,0,0)-#datetime(2026,1,1,0,0,0))','Duration.TotalSeconds(#time(2,0,0)-#time(1,0,0))']
  return out

 def test_calendar_parts_match_python(self):
  cs=self.calls();used=self.check(cs);self.assertGreater(used,len(cs)*0.4,f'{used}/{len(cs)}')

 def test_every_name_is_ported(self):
  names=['Date.Year','Date.AddMonths','Date.EndOfWeek','Time.Second','Duration.TotalDays','Date.ToRecord']
  rs,_=self.both([f'{n}({{}})' for n in names]);self.assertEqual(len(rs),len(names))
  rs,_=self.both(['Date.Year(#date(2026,1,2))','Duration.Days(#duration(2,0,0,0))','Time.Hour(#time(5,0,0))'])
  self.assertNotIn({'unsupported':True},rs)

 def test_unreproducible_inputs_go_to_python(self):
  rs,_=self.both(['Date.Year(#time(1,2,3))','Date.AddDays(#date(9999,12,31),1)','Date.AddMonths(#date(1,1,1),-1)','Duration.TotalDays(#duration(400000,0,0,0))','DateTime.ToRecord(#date(2026,1,2))'])
  self.assertEqual(rs,[{'unsupported':True}]*5)


if __name__=='__main__':unittest.main()
