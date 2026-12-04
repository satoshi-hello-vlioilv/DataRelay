"""M の日付・時刻の書式（desktop/core/src/mlang/datefmt.rs・段 6-19）が、Python（lib/navi_mconv.py の format_datetime）と同じか。

Date.ToText・DateTime.ToText・DateTimeZone.ToText・Time.ToText・Date.DayOfWeekName・Date.MonthName・Text.From（日付・時刻・期間・文・真偽・null）を、
書式の字（.NET の書き方・標準の 1 字・引用・逃がし）・文化圏（名前・レコード・怪しい値）・値の種類で総当たりに呼び、Python と比べる。
数の書式は numfmt.rs（段 6-20）。
実行: python -m unittest tests.test_rust_mdatefmt -v
"""
import itertools,sys,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path.insert(0,str(ROOT/'tests'))
import test_rust_meval as me  # noqa: E402

DATES=['#date(2026,1,2)','#date(1,1,1)','#date(9999,12,31)','#date(2024,2,29)','#date(2026,12,7)']
DTS=['#datetime(2026,1,2,3,4,5)','#datetime(2026,1,2,15,4,5.25)','#datetime(1,1,1,0,0,0)','#datetime(9999,12,31,23,59,59.999999)','#datetime(2024,2,29,12,0,0.5)','#datetime(2026,7,4,0,30,0)','#datetime(2026,5,6,12,0,0.000001)']
TZS=['#datetimezone(2026,1,2,3,4,5,9,0)','#datetimezone(2026,1,2,15,4,5,-5,30)','#datetimezone(2026,1,2,3,4,5,0,0)','#datetimezone(1,1,1,0,0,0,-12,0)','#datetimezone(2026,1,2,3,4,5,5,45)','#datetimezone(2026,1,2,3,4,5,-0,-30)']
TIMES=['#time(0,0,0)','#time(12,30,45)','#time(23,59,59.999999)','#time(6,0,0.5)','#time(13,5,9)']
DURS=['(#time(1,0,0.5)-#time(1,0,0))','(#time(1,0,0)-#time(1,0,0.25))','(#time(0,0,0)-#time(0,0,0.000001))','#duration(0,0,0,0)','#duration(1,2,3,4)','#duration(-1,0,0,0)','#duration(0,0,0,1)','#duration(0,0,0,-1)','#duration(400,0,0,1)']
FMTS=['null','""','"yyyy/MM/dd"','"yyyy-MM-dd HH:mm:ss"','"yy/M/d"','"y"','"yyy"','"MMMM"','"MMM"','"dddd"','"ddd"','"h:mm tt"','"hh:mm:ss.fff"','"HH:mm:ss.FFFFFFF"','"ffffffff"','"FF"','"t"',
      '"tt"','"gg"','"g"','"zzz"','"zz"','"z"','"K"','"\'abc\' d"','"\\"q\\" d"','"\\\\d"','"d\\\\"','"\'"','"\'ab"','"\\""','"d/M"','"a-b:c.d"','"yyyyMMddHHmmss"','"d" ','"D"','"T"','"f"','"F"','"G"','"M"','"m"',
      '"Y"','"y"','"s"','"u"','"o"','"O"','"x"','"yyyy年M月d日(ddd)"','"dddd, MMMM d, yyyy"','"hh:mm tt"','"H h"','"HHH"','"ddddd"','"MMMMM"','"fffffff"','"f ff fff"','"zzzz"','"KK"','"\\n"','"é"','"日"']
CULTS=['null','"ja-JP"','"en-US"','"en-GB"','"de-DE"','"fr-FR"','"en"','"de"','"xx"','""','1','0','true','false','"JA-jp"','"fr"','{}','[Culture="de-DE"]','[Culture=null]']
RECS=['[Format="yyyy/MM/dd"]','[Culture="en-US"]','[Format="MMMM d", Culture="de-DE"]','[Format=null,Culture=null]','[Format=1]','[]','[Format="D",Culture="fr-FR"]','[Format="dddd",Culture=""]','[Format="dddd",Culture=0]']


class MDateFmtTest(unittest.TestCase):
 setUpClass=classmethod(me.MEvalTest.setUpClass.__func__)
 both=me.MEvalTest.both
 check=me.MEvalTest.check

 def calls(self):
  out=[]
  tvals=DATES+DTS+TZS+TIMES
  for v,f in itertools.product(tvals,FMTS):out.append(f'Date.ToText({v},{f})')
  for v,c in itertools.product(tvals,CULTS):out.append(f'DateTime.ToText({v},null,{c})');out.append(f'Time.ToText({v},"dddd MMMM tt",{c})')
  for v,f,c in itertools.product(DTS[:3]+TZS[:2]+TIMES[:2]+DATES[:2],['"D"','"f"','"F"','"G"','"MMMM d"','"ddd, MMM tt h"','"gg y"','"M"','"Y"','null'],CULTS[:7]+['"fr"','"xx"']):out.append(f'DateTimeZone.ToText({v},{f},{c})')
  for v,r in itertools.product(DTS[:3]+TZS[:2]+TIMES[:2]+DATES[:2],RECS):out.append(f'Date.ToText({v},{r})');out.append(f'Date.ToText({v},{r},"de-DE")');out.append(f'Date.ToText({v},{r},"")');out.append(f'Date.ToText({v},{r},1)')
  for v in tvals+DURS+['null','1','1.5','"x"','true','{1}','[a=1]']:out.append(f'Date.ToText({v})');out.append(f'Text.From({v})')
  for v,c in itertools.product(tvals+DURS+['null','1','"x"','true','{1}','[a=1]','Date.From','type number','#table({"a"},{{1}})'],CULTS):out.append(f'Text.From({v},{c})')
  for v,c in itertools.product(tvals+DURS+['null','1','"x"'],CULTS):out.append(f'Date.DayOfWeekName({v},{c})');out.append(f'Date.MonthName({v},{c})')
  for v in tvals+['null','"x"','1']:out.append(f'Date.DayOfWeekName({v})');out.append(f'Date.MonthName({v})')
  # 曜日・月の全部（1 週・1 年）
  for d in range(7):
   for c in ('"ja-JP"','"en-US"','"de-DE"','"fr-FR"','"en-GB"'):out.append(f'Date.DayOfWeekName(#date(2026,1,{5+d}),{c})');out.append(f'Date.ToText(#date(2026,1,{5+d}),"ddd dddd",{c})')
  for m in range(1,13):
   for c in ('"ja-JP"','"en-US"','"de-DE"','"fr-FR"','"en-GB"'):out.append(f'Date.MonthName(#date(2026,{m},1),{c})');out.append(f'Date.ToText(#date(2026,{m},1),"MMM MMMM",{c})')
  for h in range(0,24):out.append(f'Time.ToText(#time({h},5,6),"h hh H HH t tt","en-US")');out.append(f'Time.ToText(#time({h},5,6),"t tt","ja-JP")')
  out+=['Date.ToText()','Date.ToText(#date(2026,1,2),"d","en-US",1)','Text.From()','Text.From(1,2,3)','Date.DayOfWeekName()','Text.From(error "x")','Date.ToText(#date(2026,1,2),error "f")',
        'Text.From(#date(2026,1,2),error "c")','Date.ToText(#date(2026,1,2),[Format=error "f"])','Date.ToText(#date(2026,1,2),[Culture=error "c"])']
  return out

 def test_formats_match_python(self):
  cs=self.calls();used=self.check(cs);self.assertGreater(used,len(cs)*0.55,f'{used}/{len(cs)}')

 def test_non_dates_go_to_python(self):
  rs,_=self.both(['Date.ToText(1)','Date.ToText(#date(2026,1,2),1)','Date.DayOfWeekName(#time(1,2,3))','Date.ToText(#duration(1,0,0,0))'])
  self.assertEqual(rs,[{'unsupported':True}]*4)
  rs,_=self.both(['Text.From(1)','Text.From(1.5,"de-DE")'])   # 数の書式は numfmt.rs（段 6-20）で動く
  self.assertEqual(rs,[{'ok':'1'},{'ok':'1,5'}])

 def test_the_names_are_ported(self):
  rs,_=self.both(['Date.ToText(#date(2026,1,2))','Date.MonthName(#date(2026,1,2),"en-US")','Text.From(#duration(1,2,3,4))','Text.From("a")','Text.From(null)','Text.From(true)'])
  self.assertNotIn({'unsupported':True},rs)


if __name__=='__main__':unittest.main()
