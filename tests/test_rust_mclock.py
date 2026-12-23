"""M の「いま」に依る関数（desktop/core/src/mlang/clock.rs・段 6-25）が、Python（lib/navi_mlib.py の _now）と同じか。

「いま」を固定して（Python は Host(now=…)、Rust は m_eval の now）、DateTime.LocalNow・DateTimeZone.LocalNow・UtcNow・From、Date.IsInCurrentMonth・IsInCurrentYear・
IsInPreviousMonth、DateTime.IsInPreviousNDays を、月・年の境・うるう日・夏時間の切り替えの前後で、いろいろな値と PC のタイムゾーン（TZ。POSIX の環境だけ）で呼び、Python と比べる。
実行: python -m unittest tests.test_rust_mclock -v
"""
import itertools,sys,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path.insert(0,str(ROOT/'tests'))
import test_rust_meval as me  # noqa: E402

NOWS=['2026-03-15T10:20:30','2026-03-15T10:20:30.987654','2026-01-01T00:00:00','2026-01-31T23:59:59','2026-12-31T23:59:59','2024-02-29T12:00:00','2026-03-01T00:00:00','2026-06-30T23:59:59','2000-01-01T00:00:00','2037-12-31T23:59:59','1971-01-01T12:00:00',
      '2026-03-08T02:30:00','2026-03-08T03:30:00','2026-11-01T01:30:00','2026-11-01T00:59:59','2026-11-01T02:00:00','2026-03-29T01:30:00','2026-10-25T02:30:00','2026-04-05T02:30:00','2026-10-04T02:15:00']
TZS=[None,'Asia/Tokyo','America/New_York','Europe/London','Asia/Kolkata','America/St_Johns','Australia/Lord_Howe','Pacific/Auckland','UTC','Asia/Kathmandu']
DATES=['#date(2026,3,15)','#date(2026,3,1)','#date(2026,3,31)','#date(2026,2,28)','#date(2026,4,1)','#date(2025,3,15)','#date(2027,3,15)','#date(2026,1,1)','#date(2025,12,31)','#date(2025,12,1)','#date(2026,12,31)','#date(2024,2,29)','#date(1,1,1)','#date(9999,12,31)',
       '#datetime(2026,3,15,0,0,0)','#datetime(2026,3,14,23,59,59)','#datetime(2026,3,31,23,59,59)','#datetime(2026,2,1,0,0,0)','#datetimezone(2026,3,15,10,0,0,9,0)','#datetimezone(2025,12,31,23,0,0,-5,0)']
BAD=['null','1','"x"','true','#time(1,2,3)','#duration(1,0,0,0)','{1}']
FROMS=['#datetime(2026,7,1,12,0,0)','#datetime(2026,1,1,0,0,0)','#datetime(2026,3,8,2,30,0)','#datetime(2026,11,1,1,30,0)','#datetime(2026,3,29,1,30,0)','#datetime(2026,10,25,1,30,0)','#datetime(2026,10,25,2,30,0)','#datetime(2037,12,31,23,59,59)','#datetime(2038,1,1,0,0,0)',
       '#datetime(1970,1,1,0,0,0)','#datetime(1971,6,1,0,0,0)','#datetime(1969,12,31,23,59,59)','#datetime(1,1,1,0,0,0)','#datetime(9999,12,31,23,59,59)','#date(2026,7,1)','#datetimezone(2026,7,1,12,0,0,3,0)','#datetimezone(2026,1,1,12,0,0,-8,0)','"2026-07-01 12:00"','"2026/1/2 3:04 PM"','"abc"','45000','45000.5','null','true','#time(1,2,3)','{1}']


class MClockTest(unittest.TestCase):
 setUpClass=classmethod(me.MEvalTest.setUpClass.__func__)
 both=me.MEvalTest.both
 def check(self,cs,now=None,tz=None,row_cap=None):
  """Windows の Python は、1970 年の前後・3001 年より後の時刻を現地の時差へ直せずに落ちる（C の localtime の制限。OSError）。Rust は答える。
  そこで、Windows で生の Python と比べるときだけ、その式を比べる物から外す（その式の答えが正しいことは、Linux の Python の答えの写しと比べて確かめている）。"""
  rs,py=self.both(cs,now,tz,row_cap)
  if sys.platform=='win32':
   keep=[i for i,(s,p) in enumerate(zip(cs,py)) if not (p.get('raises')=='OSError' and s.startswith('DateTimeZone.From('))]
   cs,rs,py=([v[i] for i in keep] for v in (cs,rs,py))
  return me.compare(self,cs,rs,py)

 def now_calls(self):
  out=['DateTime.LocalNow()','DateTime.FixedLocalNow()','DateTimeZone.LocalNow()','DateTimeZone.FixedLocalNow()','DateTimeZone.UtcNow()','DateTimeZone.FixedUtcNow()','DateTime.LocalNow(1)','DateTime.LocalNow()=DateTime.LocalNow()']
  for v in DATES+BAD:
   out+=[f'Date.IsInCurrentMonth({v})',f'Date.IsInCurrentYear({v})',f'Date.IsInPreviousMonth({v})']
   for n in ['0','1','2','7','30','365','-1','0.5','1.9','null','"3"','true','1000000000','-1000000000','#nan','1e30']:out.append(f'DateTime.IsInPreviousNDays({v},{n})')
  out+=['Date.IsInCurrentMonth()','Date.IsInCurrentMonth(#date(2026,3,1),1)','DateTime.IsInPreviousNDays(#date(2026,3,1))']
  for v in FROMS:out.append(f'DateTimeZone.From({v})');out.append(f'DateTimeZone.From({v},"ja-JP")')
  out+=['DateTimeZone.From(DateTimeZone.LocalNow())','DateTimeZone.From(error "x")','DateTimeZone.From(1,error "c")']
  return out

 def test_clock_functions_match_python(self):
  cs=self.now_calls();total=used=0
  for now in NOWS:
   for tz in (TZS if sys.platform!='win32' else [None]):
    # 組み合わせが多いので、時計と時差の組ごとに全部は回さない（時計 ×（先頭の組）と、時差 ×（先頭の時計）に分ける）
    if tz is not None and now not in NOWS[:4]+NOWS[11:]:continue
    if tz is None and now in NOWS[11:]:pass
    n=self.check(cs,now,tz);used+=n;total+=len(cs)
  self.assertGreater(used,total*0.5,f'{used}/{total}')

 def test_names_are_ported(self):
  rs,_=self.both(['DateTime.LocalNow()','DateTimeZone.UtcNow()','Date.IsInCurrentYear(#date(2026,1,1))','DateTimeZone.From(#datetime(2026,7,1,12,0,0))','DateTime.IsInPreviousNDays(#date(2026,3,1),3)'],'2026-03-15T10:20:30')
  self.assertNotIn({'unsupported':True},rs)

 def test_unreproducible_goes_to_python(self):
  rs,_=self.both(['DateTimeZone.From(#datetime(1,1,1,0,0,0))','DateTimeZone.From(#datetime(9999,12,31,23,59,59))','DateTime.IsInPreviousNDays(#date(2026,3,1),1000000000)','Date.IsInCurrentMonth(#time(1,2,3))'],'2026-03-15T10:20:30')
  self.assertEqual(rs,[{'unsupported':True}]*4)

 def test_years_outside_1971_to_2037_are_answered(self):
  """1970 年より前・2038 年より後も、現地の時差で答える（以前は、評価できないと返していた。Python との突き合わせは上の試験）。"""
  rs,_=self.both(['DateTimeZone.From(#datetime(1969,12,31,23,59,59))','DateTimeZone.From(#datetime(2038,1,1,0,0,0))'],'2026-03-15T10:20:30')
  self.assertTrue(all('ok' in r for r in rs),rs)

 def test_without_a_pinned_clock_it_is_the_pc_clock(self):
  import datetime
  rs,_=self.both(['DateTime.LocalNow()'])
  got=datetime.datetime.fromisoformat(rs[0]['ok']['dt']);self.assertLess(abs((datetime.datetime.now()-got).total_seconds()),120)


if __name__=='__main__':unittest.main()
