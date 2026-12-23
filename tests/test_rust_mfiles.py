"""M のファイルを読む口（desktop/core/src/mlang/files.rs・段 6-35）が、Python（lib/navi_msource.py）と同じか。

File.Contents・Folder.Files・Folder.Contents を、実ファイルの木（一時のフォルダーに作る）で、Python と Rust の両方から同じ絶対パスで呼んで比べる。
表の形（列名・並び・型）・並び順（大文字小文字を無視した名前順・下のフォルダーは深さ優先）・拡張子・属性・更新日時（os.utime で決めた時刻。現地時刻に直した字）・
リンク・隠しファイル・中身を読む関数（Binary.Length・Text.FromBinary・Csv.Document・Json.Document）・誤り（無いファイル・フォルダー・空の場所・型違い）。
時刻は、現地の時差が違う TZ でも比べる（Linux。Windows の Python は TZ の指定を見ない）。
中身を読むと、ファイルの最終アクセス時刻が動く。一覧の最終アクセス時刻を比べる試験と、中身を読む試験は、別にしてある。
場所の書き方が pathlib で整えられる物・1971 年より前・2038 年以降の時刻・大文字小文字だけが違う名前も、Rust が答える（2.230.0）。
実行: python -m unittest tests.test_rust_mfiles -v
"""
import calendar,os,shutil,sys,tempfile,time,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path.insert(0,str(ROOT/'tests'))
import test_rust_meval as me  # noqa: E402
from test_rust_mcsvjson import mt  # noqa: E402

NS=10**9
ZONES=[None,'Asia/Tokyo','America/New_York','Europe/London','Australia/Sydney','UTC'] if os.name!='nt' else [None]


def ts(y,mo,d,h=0,mi=0,s=0,ns=0):
 """UTC の瞬間 → ナノ秒。"""
 return calendar.timegm((y,mo,d,h,mi,s))*NS+ns


def put(p,data=b'x',when=None):
 p.parent.mkdir(parents=True,exist_ok=True)
 p.write_bytes(data if isinstance(data,bytes) else data.encode('utf-8'))
 if when:os.utime(p,ns=(when,when))
 return p


class MFilesTest(unittest.TestCase):
 maxDiff=None
 @classmethod
 def setUpClass(cls):
  me.MEvalTest.setUpClass.__func__(cls)
  cls.tmp=Path(tempfile.mkdtemp(prefix='mfiles_'))
  main=cls.tmp/'main'
  put(main/'a.txt','abc',ts(2020,1,2,3,4,5))
  put(main/'B.csv','a,b\n1,2\n"x,y",z\n',ts(2020,3,8,7,0,0))                       # 米国の夏時間の始まりの瞬間
  put(main/'c.XLSX','PK',ts(2020,11,1,6,30,0))                                      # 米国の夏時間の終わり（曖昧な時刻）
  put(main/'d.xlsm','PK',ts(1999,12,31,23,59,59))
  put(main/'.hidden','h',ts(2021,6,1,12))
  put(main/'old.xls','x',ts(2010,1,1));put(main/'e.xlsb','x',ts(2011,1,1))             # 拡張子の種類（Excel File）
  put(main/'y1971','y',ts(1971,1,15));put(main/'y2035','y',ts(2035,6,1));put(main/'y2037','y',ts(2037,12,30))   # 時刻を読み替える範囲の内側の端
  put(main/'noext','n',ts(2022,2,2,2,2,2))
  put(main/'あ.json','{"a":[1,2,{"b":null}],"c":"d"}',ts(2023,7,7,7,7,7))
  put(main/'x y.tsv','a\tb\n',ts(2019,5,5,5,5,5))
  put(main/'dot.','d',ts(2018,1,1,0,0,0))
  put(main/'..double','d',ts(2018,1,1,0,0,1))
  put(main/'a.tar.gz','g',ts(2018,1,1,0,0,2))
  put(main/'sub'/'inner.txt','i',ts(2020,1,1,0,0,0))
  put(main/'sub'/'Z.txt','z',ts(2020,1,1,0,0,1))
  put(main/'Sub2'/'nested'/'deep.csv','p,q\n',ts(2020,1,1,0,0,2))
  put(main/'sub'/'a.b.c.d','d',ts(2020,1,1,0,0,3))
  (main/'empty').mkdir()
  put(main/'frac1','f',ts(2020,5,5,5,5,5,999_999_600))                              # 切り上がって次の秒になる
  put(main/'frac2','f',ts(2020,5,5,5,5,5,999_999_400))
  put(main/'frac3','f',ts(2020,5,5,5,5,5,500_000_000))
  put(main/'data.csv','名前,数\nあ,1\nい,2\n',ts(2024,1,1))
  put(main/'sjis.csv','名前,数\nあ,1\n'.encode('cp932'),ts(2024,1,2))
  put(main/'big.txt','x'*100000,ts(2024,1,3))
  for name,target,isdir in (('link_a',main/'a.txt',False),('link_dir',main/'sub',True),('broken',main/'nowhere',False)):
   try:os.symlink(target,main/name,target_is_directory=isdir)
   except (OSError,NotImplementedError):pass
  cls.main=main
  odd=cls.tmp/'odd'
  put(odd/'old.txt','o',ts(1970,1,2))
  put(odd/'future.txt','f',ts(2040,1,1))
  cls.odd=odd
  ties=cls.tmp/'ties'
  try:
   put(ties/'Tie.txt','1',ts(2020,1,1));put(ties/'tie.txt','2',ts(2020,1,1))
   cls.tie=len(os.listdir(ties))==2
  except OSError:cls.tie=False
  cls.ties=ties
  cls.gold_roots=(cls.tmp,)   # 段 9i: 作った入力の木（鍵に控えを入れる。場所は写しの中で <T>）
  # 最終アクセス時刻は、読むたびに動く（relatime では、変えた時刻より前なら、最初の読みで「いま」になる）。どの試験が先に読んでも同じ見え方になるよう、
  # 最初に「いま」にして、1 回読んで落ち着かせる（更新時刻はそのまま。写した答えの最終アクセス時刻は「いま」の印で比べる）
  now=time.time_ns()
  for p in cls.tmp.rglob('*'):
   if p.is_file() and not p.is_symlink():os.utime(p,ns=(now,p.stat().st_mtime_ns))
  for p in cls.tmp.rglob('*'):
   if p.is_file() and not p.is_symlink():p.read_bytes()

 @classmethod
 def tearDownClass(cls):
  shutil.rmtree(cls.tmp,ignore_errors=True)

 both=me.MEvalTest.both
 check=me.MEvalTest.check

 def m(self,p):
  """場所を M の文字の式に。"""
  return mt(str(p))

 def test_listing_matches_python(self):
  """中身を読まない一覧。最終アクセス時刻も含めて比べる。"""
  m=self.m(self.main);sub=self.m(self.main/'sub');a=self.m(self.main/'a.txt')
  cs=[f'Folder.Files({m})',f'Folder.Contents({m})',f'Table.ColumnNames(Folder.Files({m}))',f'Table.RowCount(Folder.Files({m}))',f'Table.Schema(Folder.Files({m}))[TypeName]',
      f'Table.Column(Folder.Files({m}),"Name")',f'Table.Column(Folder.Files({m}),"Extension")',f'Table.Column(Folder.Files({m}),"Folder Path")',f'Table.Column(Folder.Files({m}),"Date modified")',
      f'Table.Column(Folder.Files({m}),"Date accessed")',f'Table.Column(Folder.Files({m}),"Date created")',f'Table.SelectRows(Folder.Files({m}), each [Extension] = ".csv")',
      f'Table.SelectRows(Folder.Files({m}), each [Attributes]?[Hidden]? = true)',f'Table.SelectRows(Folder.Files({m}), each not Text.StartsWith([Name], "."))',
      f'Table.SelectRows(Folder.Files({m}), each [Attributes][Kind] = "Excel File")[Name]',f'Table.SelectRows(Folder.Files({m}), each [Attributes][Content Type] <> "")[Name]',
      f'List.Transform(Table.ToRecords(Folder.Files({m})), each [Attributes][Size])',f'Table.Sort(Folder.Files({m}), {{"Date modified", Order.Descending}})[Name]',
      f'Table.SelectRows(Folder.Contents({m}), each [Name] = "sub"){{0}}[Content]',f'Table.SelectRows(Folder.Contents({m}), each [Name] = "Sub2"){{0}}[Content]',
      f'Table.RowCount(Table.SelectRows(Folder.Contents({m}), each [Name] = "empty"){{0}}[Content])',f'Table.Column(Folder.Contents({m}),"Attributes")',
      f'Table.SelectRows(Folder.Contents({m}), each [Name] = "sub"){{0}}[Attributes][Directory]',f'Table.Column(Folder.Contents({m}),"Folder Path")',
      f'Folder.Files({m},[a=1])',f'Folder.Contents({m},null)',f'Folder.Files({sub})',f'Folder.Contents({self.m(self.main/"Sub2"/"nested")})',
      f'Folder.Files({self.m(self.main/"empty")})',f'Table.RowCount(Folder.Files({self.m(self.main/"empty")}))',
      f'Folder.Files({mt("  "+str(self.main)+"  ")})',
      f'File.Contents({a})',f'File.Contents({a},[a=1])',f'Value.Is(File.Contents({a}), type binary)',
      f'try File.Contents({self.m(self.main/"nowhere")}) otherwise "x"']
  for tz in ZONES:
   used=self.check(cs,tz=tz);self.assertGreater(used,len(cs)*0.9,f'{tz}: {used}/{len(cs)}')

 def test_reading_matches_python(self):
  """中身を読む式（最終アクセス時刻が動くので、時刻の列は含めない）。"""
  m=self.m(self.main);f=self.m(self.main/'a.txt');csv=self.m(self.main/'B.csv');sj=self.m(self.main/'sjis.csv');dc=self.m(self.main/'data.csv');js=self.m(self.main/'あ.json')
  drop='Table.RemoveColumns({0},{{"Date accessed","Content"}})'    # 入れ子の表の中の最終アクセス時刻も、読んだあとでは動いている（Content を除く）
  cs=[drop.format(f'Folder.Files({m})'),drop.format(f'Folder.Contents({m})'),
      f'File.Contents({f}) = File.Contents({csv})',f'File.Contents({f}) = File.Contents({f})',f'Folder.Files({m}) = Folder.Files({m})',f'Binary.Length(File.Contents({f}))',f'Binary.Length(File.Contents({self.m(self.main/"big.txt")}))',f'Text.FromBinary(File.Contents({f}))',
      f'Text.FromBinary(File.Contents({sj}))',f'Text.FromBinary(File.Contents({sj}),932)',f'Text.FromBinary(File.Contents({dc}),65001)',f'Lines.FromBinary(File.Contents({csv}))',
      f'Csv.Document(File.Contents({csv}))',f'Csv.Document(File.Contents({dc}),[Delimiter=",",Encoding=65001])',f'Csv.Document(File.Contents({sj}),[Encoding=932])',f'Csv.Document(File.Contents({sj}))',
      f'Table.PromoteHeaders(Csv.Document(File.Contents({dc})))',f'Json.Document(File.Contents({js}))',f'Json.Document(File.Contents({js}))[c]',
      f'Binary.Length(Table.SelectRows(Folder.Files({m}), each [Name] = "a.txt"){{0}}[Content])',f'Text.FromBinary(Table.SelectRows(Folder.Files({m}), each [Name] = "a.txt"){{0}}[Content])',
      f'Table.RowCount(Csv.Document(Table.SelectRows(Folder.Files({m}), each [Name] = "B.csv"){{0}}[Content]))',f'Text.From(File.Contents({f}))',
      f'List.Transform({{File.Contents({f})}}, each Binary.Length(_))',f'Binary.Buffer(File.Contents({f}))',f'try Binary.Length(File.Contents({self.m(self.main/"nowhere")})) otherwise -1',
      f'Table.RowCount(Table.Combine(List.Transform(Table.SelectRows(Folder.Files({m}), each [Extension] = ".csv")[Content], each Csv.Document(_))))']
  for tz in ZONES[:2]:
   used=self.check(cs,tz=tz);self.assertGreater(used,len(cs)*0.9,f'{tz}: {used}/{len(cs)}')

 def test_errors_match_python(self):
  """場所の誤り（無いファイル・フォルダー・空の場所・型違い・ファイルとフォルダーの取り違え）。"""
  m=self.m(self.main);f=self.m(self.main/'a.txt');nf=self.m(self.main/'nowhere')
  cs=[f'File.Contents({nf})',f'File.Contents({m})',f'File.Contents({self.m(self.main/"sub")})',f'Folder.Files({nf})',f'Folder.Files({f})',f'Folder.Contents({nf})',f'Folder.Contents({f})',
      'File.Contents("")','File.Contents("   ")','File.Contents(null)','File.Contents(1)','File.Contents({"a"})','File.Contents()','File.Contents("a","b","c")','Folder.Files("")','Folder.Files(null)',
      'Folder.Files(1)','Folder.Contents("")','Folder.Contents(null)','File.Contents(error "e")','Folder.Files(error "e")','try File.Contents(null) otherwise "x"',
      'File.Contents("nowhere.txt")','Folder.Files("nowhere")','File.Contents("a/b/c.txt")','Folder.Files("x")','try File.Contents(1) catch (e) => e[Message]',
      f'try File.Contents({nf}) catch (e) => [r = e[Reason], d = e[Detail], m = e[Message]]',f'try Folder.Files({nf}) catch (e) => [r = e[Reason], d = e[Detail], m = e[Message]]']
  used=self.check(cs);self.assertGreater(used,len(cs)*0.8,f'{used}/{len(cs)}')

 def test_names_are_ported(self):
  rs,_=self.both([f'File.Contents({self.m(self.main/"a.txt")})',f'Folder.Files({self.m(self.main)})',f'Folder.Contents({self.m(self.main)})'])
  self.assertNotIn({'unsupported':True},rs)

 def test_common_inputs_are_answered_by_rust(self):
  """よくある形は Rust が自分で答える（Unsupported に逃げて Python と比べていない退行を見つける）。"""
  m=self.m(self.main)
  src=[f'Folder.Files({m})',f'Folder.Contents({m})',f'Folder.Files({self.m(self.main/"sub")})',f'File.Contents({self.m(self.main/"a.txt")})',
       f'Binary.Length(File.Contents({self.m(self.main/"a.txt")}))',f'Csv.Document(File.Contents({self.m(self.main/"B.csv")}))',f'Json.Document(File.Contents({self.m(self.main/"あ.json")}))',
       f'Table.SelectRows(Folder.Contents({m}), each [Name] = "sub"){{0}}[Content]']
  rs,_=self.both(src)
  self.assertEqual([src[i] for i,r in enumerate(rs) if r.get('unsupported')],[])
  names=[r[1] for r in rs[0]['ok']['tbl']['rows']]
  # リンクの先のフォルダー（link_dir → sub）の中のファイルは、sub の中の 1 回だけ（link_dir 経由では入らない）
  self.assertEqual(sum(1 for n in names if n=='inner.txt'),1)

 def test_odd_places_and_dates_are_answered(self):
  """場所の書き方が整えられる物（区切りの重なり・「.」・末尾の区切り・Windows の「/」）と、1971 年より前・2038 年以降の時刻のファイル。
  以前は Rust が答えず Python へ回していた。Python を外した製品では、1 件あるだけで一覧ごと失敗していた。"""
  odd=self.m(self.odd);s=str(self.main);sep='\\' if os.name=='nt' else '/'
  odd_forms=[s+sep,s+sep+sep+'a.txt',s+sep+'.'+sep+'a.txt',s+sep+'sub'+sep,'.'+sep+'x','a'+sep+sep+'b']
  if os.name=='nt':odd_forms+=[s.replace('\\','/')+'/a.txt']
  cs=[f'Folder.Files({odd})',f'Folder.Contents({odd})',f'Table.RowCount(Folder.Files({odd}))']+[f'File.Contents({mt(u)})' for u in odd_forms]+[f'Folder.Files({mt(u)})' for u in odd_forms]
  self.assertEqual(self.check(cs),len(cs))

 def test_names_that_differ_only_in_case(self):
  """大文字小文字だけが違う名前は、字の順に並べる（Python の並びは OS の返す順に依って決まらなかったので、Rust だけで見る）。"""
  if not self.tie:self.skipTest('この OS のフォルダーは、大文字小文字だけが違う名前を並べて置けない')
  rs,_=self.both([f'Folder.Files({self.m(self.ties)})[Name]',f'Folder.Contents({self.m(self.ties)})[Name]'])
  self.assertEqual([r['ok'] for r in rs],[['Tie.txt','tie.txt']]*2,rs)

 def test_modified_times_match_python_in_other_zones(self):
  """更新日時を、時差の違う場所・夏時間の境目で、Python と同じ字にする（中身を読まない）。"""
  if os.name=='nt':self.skipTest('Windows の Python は TZ の指定を見ない')
  m=self.m(self.main)
  cs=[f'Table.SelectRows(Folder.Files({m}), each [Name] = "{n}"){{0}}[Date modified]' for n in ('a.txt','B.csv','c.XLSX','d.xlsm','frac1','frac2','frac3','.hidden','y1971','y2035','y2037')]
  cs+=[f'Table.SelectRows(Folder.Files({m}), each [Name] = "{n}"){{0}}[Date accessed]' for n in ('a.txt','frac3')]
  for tz in ('Asia/Tokyo','America/New_York','America/Los_Angeles','Europe/London','Australia/Lord_Howe','Asia/Kolkata','Pacific/Auckland','UTC'):
   used=self.check(cs,tz=tz);self.assertEqual(used,len(cs),tz)

 def test_files_read_is_recorded(self):
  """Folder.Files が読んだフォルダーの記録（Host.files_read）。Folder.Contents・File.Contents は記録しない。"""
  m=self.m(self.main);sub=self.m(self.main/'sub')
  cs=[f'Folder.Files({m})',f'Folder.Files({sub})',f'Folder.Contents({m})',f'File.Contents({self.m(self.main/"a.txt")})',f'{{Folder.Files({m}), Folder.Files({sub})}}',f'Folder.Files({self.m(self.main/"nowhere")})',f'Table.RowCount(Folder.Files({m}))']
  rs,_=self.both(cs)
  self.assertGreaterEqual(sum(1 for r in rs if r.get('files')),4)
  self.assertEqual(self.check(cs),len(cs))


if __name__=='__main__':
 unittest.main()
