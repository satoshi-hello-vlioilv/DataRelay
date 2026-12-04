"""文字から日付・日時・時刻を読む処理（desktop/core/src/mlang/datetext.rs・段 6-21）が、Python（lib/navi_mconv.py の parse_datetime_text）と同じか。

Date.FromText・DateTime.FromText・Time.FromText・Date.From・DateTime.From・Time.From に、いろいろな書き方の文（年月日の並び・区切り・全角・月の名前・時刻・午前午後・
範囲外・読めない文）と、文化圏・書式の指定（[Format=…, Culture=…]）を渡し、答え（値・誤りの文・種類・詳細）を Python と比べる。
「10月1日」（今年を使う）と、ASCII 以外の数字は Rust は Unsupported（回す）。
実行: python -m unittest tests.test_rust_mdatetext -v
"""
import itertools,sys,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path.insert(0,str(ROOT/'tests'))
import test_rust_meval as me  # noqa: E402

DATES=['2024-01-02','2024/1/2','2024.1.2','2024-1-2','2024年1月2日','2024年 1月 2日','2024年1月2日 3時4分','20240102','20240102 03:04','20240102T0304','1/2/2024','02/01/2024','25/12/2024','12/25/2024','1.2.2024','31-12-2024',
       '24/10/01','99/1/1','30/1/1','29/12/31','2024年10月','2024年10月 5','2024年10月5','2024-10','2024/10','2024.10','2024-10 12:30','2024/10x','2024-13-45','2024-02-30','2024-02-29','2023-02-29','0000-01-01','10000-01-01','2024-1-32',
       'January 2, 2024','Jan 2 2024','jan 2, 2024','JAN 2 2024','2 January 2024','2. Januar 2024','2 janv. 2024','2 März 2024','2 marz 2024','Sept 3, 2024','FEB 29, 2024','feb 30, 2024','March 3rd, 2024','May 5 2024','5 mai 2024','5 mai. 2024','5.May.2024','May. 5, 2024','Dec 31 2024 23:59',
       '２０２４／０１／０２','２０２４年１月２日','2024-01-02 ','  2024-01-02  ','\t2024-01-02\n','2024-01-02abc','2024-01-02T','10/1/2024 9:05',
       '2024-01-02 03:04','2024-01-02T03:04:05','2024-01-02 3:04 PM','2024-01-02 3:04 pm','2024-01-02 午後3時4分5秒','2024-01-02 午前3時','2024-01-02 03:04:05.123456789','2024-01-02 03:04:05,5','2024-01-02 25:00','2024-01-02 12:00 AM','2024-01-02 12:00 PM',
       '2024-01-02 3:04 p.m.','2024-01-02 3:04 a.m.','2024-01-02 PM 3:04','2024-01-02 AM 12:30','2024-01-02 11:59:60','2024-01-02 3:4','2024-01-02 3:4:5','2024-01-02 03:04:05 PM','2024-01-02   03:04','2024-01-02 03:04:','2024-01-02 03.04',
       '3:04','03:04:05','T03:04','午前9時30分','午後9時30分15秒','9:05:07,5','12:00 AM','12:30 PM','x 10:30','10:30 y 11:45','abc 10:30','10:30abc','1:2','24:00','23:59:59.9999999','00:00:00.000001','9時','9時30','3時4分5秒.5','9時30分15秒5','9:05:07秒,5','2024-13-45 10:00','2024-02-30 03:04','13/45/2024 10:00','2024／01／02','2024-01-02 3:04 ＰＭ','Ｊａｎ ２, 2024','２４/１０/０１','2024-01-02　03:04','AM 9:30 PM','PM 12:00','am 1:00 pm',
       '２０２４－０１－０２　０３：０４','10月1日','10月 1日','13月1日','2月30日','10月1日 9:00','',' ','abc','1','2024','-','2024-','x2024-01-02','0','٢٠٢٤-01-02','2024-01-02 ٣:٠٤','2024-01-02 03:04 extra 11:22']
CULTS=['null','"ja-JP"','"en-US"','"en-GB"','"de-DE"','"fr-FR"','"en"','"xx"','""','1','[Culture="en-US"]','[Culture="de-DE"]','[Culture=null]','[]']
FMTRECS=['[Format="yyyyMMdd"]','[Format="dd/MM/yyyy"]','[Format="yy-M-d H:m"]','[Format="yyyy\'年\'M\'月\'d\'日\'"]','[Format="MMMM d yyyy"]','[Format="hh:mm tt"]','[Format="yyyy-MM-dd HH:mm:ss"]','[Format="d.M.yyyy",Culture="de-DE"]','[Format="yyyy/MM/dd",Culture="en-US"]',
         '[Format="M/d/yy"]','[Format="yyyy-MM-dd\'T\'HH:mm"]','[Format="\\\\y"]','[Format=""]','[Format=null]','[Format=1]','[Format="d"]','[Format="yyyy"]','[Format="MM"]','[Format="H:mm"]','[Format="yyyy MMM d"]','[Format="\'"]','[Format="hh"]','[Format="dM"]','[Format="dMyyyy"]','[Format="Hm"]','[Format="yy-M-d"]','[Format="d-M"]']
FMTTEXTS=['20240102','02/01/2024','2/1/2024','24-1-2 3:4','24-10-1 12:30','2024年1月2日','January 2 2024','03:04 PM','2024-01-02 03:04:05','2.1.2024','01/02/24','2024-01-02T03:04','2024','12','3:04','abc','','2024 Jan 2','2024-13-01','30-02-2024','2024-01-02 25:00','x','2024 ','  20240102  ','\'','y2024','٢٠٢٤','123','1234','1122024','112024','29-1-1','30-1-1','28-1-1','1015','10-1']


class MDateTextTest(unittest.TestCase):
 setUpClass=classmethod(me.MEvalTest.setUpClass.__func__)
 both=me.MEvalTest.both
 check=me.MEvalTest.check

 @staticmethod
 def q(s):return '"'+s.replace('\\','\\\\').replace('"','\\"').replace('\n','#(lf)').replace('\t','#(tab)').replace('\r','#(cr)')+'"'

 def calls(self):
  out=[]
  fns=['Date.FromText','DateTime.FromText','Date.From','DateTime.From','Time.From','Time.FromText']
  for f,t in itertools.product(fns,DATES):out.append(f'{f}({self.q(t)})')
  for f,t,c in itertools.product(fns,DATES[:45]+DATES[60:75],CULTS):out.append(f'{f}({self.q(t)},{c})')
  for f,t,r in itertools.product(['Date.FromText','DateTime.FromText'],FMTTEXTS,FMTRECS):out.append(f'{f}({self.q(t)},{r})')
  for t in FMTTEXTS:out.append(f'Date.From({self.q(t)},[Format="yyyyMMdd"])');out.append(f'Time.FromText({self.q(t)},[Format="HH:mm"])')
  out+=['Date.FromText(null)','Date.FromText(1)','Date.FromText(true)','Date.FromText({1})','Date.FromText()','Date.FromText("2024-01-02",1,2)','Time.FromText(null)','Time.FromText(1)','Time.FromText({1})','DateTime.FromText(null,"ja-JP")',
        'Date.FromText(error "t")','Date.FromText("2024-01-02",error "c")','Date.FromText("2024-01-02",[Format=error "f"])','Date.From("2024-01-02",error "c")','Time.From("3:04",error "c")',
        'Date.From(null)','Date.From(#date(2026,1,2))','Date.From(45000)','Time.From("3:04")+#duration(0,1,0,0)','Date.FromText("2024-01-02")=#date(2024,1,2)','DateTime.FromText("2024-01-02 03:04")=#datetime(2024,1,2,3,4,0)']
  return out

 def test_text_to_dates_match_python(self):
  cs=self.calls();used=self.check(cs);self.assertGreater(used,len(cs)*0.7,f'{used}/{len(cs)}')

 def test_clock_and_foreign_digits_go_to_python(self):
  rs,_=self.both(['Date.FromText("10月1日")','Date.FromText("٢٠٢٤-01-02")','Time.From("10月1日 9:00")','DateTime.FromText("2024-01-02 ٣:٠٤")','Date.FromText("2024-01-02",[Format=1])'])
  self.assertEqual(rs,[{'unsupported':True}]*5)

 def test_the_names_are_ported(self):
  rs,_=self.both(['Date.FromText("2024-01-02")','DateTime.FromText("2024/1/2 3:04 PM")','Time.FromText("午後3時4分")','Date.From("January 2, 2024")','Date.FromText("20240102",[Format="yyyyMMdd"])'])
  self.assertNotIn({'unsupported':True},rs)


if __name__=='__main__':unittest.main()
