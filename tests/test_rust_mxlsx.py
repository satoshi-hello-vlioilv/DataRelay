"""M の Excel.Workbook・Excel.CurrentWorkbook（desktop/core/src/mlang/xlsx.rs・xmlmini.rs・zipmini.rs・段 6-36）が、Python（lib/navi_msource.py・lib/navi_mxlsx.py）と同じか。

実ブックを作って、Python と Rust の両方から同じ絶対パスで呼び、一覧（Name・Data・Item・Kind・Hidden）と、各 Data の表（セルの型・値・誤りのセル）を比べる。
ブックは、openpyxl で作った物（表・名前付き範囲・結合・隠しシート・書式つきの日付など）と、中の XML を 1 つずつ組んだ物
（数と書式の組み合わせ・日付の端・1904 年起点・共有文字・インライン文字・t="d"・順の乱れた行・名前空間の接頭辞・コメント・CDATA など）。
最後に、乱数で作ったブック（乱数の種は固定）を比べる。Python が openpyxl へ回す形・壊れた形は、Rust が Unsupported と答える
（Python が落ちるのに Rust が答えたら失敗にする）。
Rust が答えるべき、ふつうのブックは、答えていること（Unsupported へ逃げていないこと）も確かめる。
実行: python -m unittest tests.test_rust_mxlsx -v
"""
import base64,io,os,random,shutil,sys,tempfile,unittest,zipfile
from datetime import date,datetime,time,timedelta
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path.insert(0,str(ROOT/'tests'))
import golden  # noqa: E402
import test_rust_meval as me  # noqa: E402
from test_rust_mcsvjson import mt  # noqa: E402

MAIN='http://schemas.openxmlformats.org/spreadsheetml/2006/main'
RELNS='http://schemas.openxmlformats.org/officeDocument/2006/relationships'
PKG='http://schemas.openxmlformats.org/package/2006/relationships'
HEAD='<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n'

# 書式の番号 → 書式の文字（番号 164 以上は styles.xml の numFmts に書く）
CUSTOM={164:'yyyy-mm-dd',165:'[h]:mm:ss',166:'[hh]:mm',167:'[mm]:ss',168:'[s].000',169:'0.00_);\\(0.00\\)',170:'"d"0',171:'\\d0',172:'[Red]0',173:'@',174:'hh:mm;@',
        175:'yyyy"年"m"月"d"日"',176:'[$-411]ge.m.d',177:'[$-F800]dddd\\,\\ mmmm\\ dd\\,\\ yyyy',178:'[H]:MM',179:'0 "m"',180:'_h0',181:'General',182:'dd/mm/yyyy;"x"',183:'"abc\ndef" d',
        184:'[Blue]d',185:'[ss].0',186:'#,##0.00;[Red]-#,##0.00',187:'"a"d"b"',188:'yyyy-mm-dd hh:mm:ss.000'}
XF_IDS=[0,1,2,9,10,14,15,16,17,18,19,20,21,22,27,28,29,30,31,32,33,34,35,36,37,45,46,47,49,50,51,52,53,54,55,56,57,58,59,164,165,166,167,168,169,170,171,172,173,174,175,176,177,178,179,180,181,182,183,184,185,186,187,188]


class FZ(zipfile.ZipFile):
 """段 9k: 要素の時刻を決めた値にして書く ZipFile（writestr の既定は「いま」を書くので、同じブックでも流すたびにバイトが変わる。
 ブックのバイトが式の文字（base64）や写しの鍵に入る試験のため）。書いた OS の印（create_system。
 既定は Windows だけ 0）も Linux の 3 に決める。圧縮の種類・権限は writestr の既定のまま。"""
 def writestr(self,zinfo_or_arcname,data,compress_type=None,compresslevel=None):
  if not isinstance(zinfo_or_arcname,zipfile.ZipInfo):
   zi=zipfile.ZipInfo(zinfo_or_arcname,date_time=(2026,1,1,0,0,0));zi.compress_type=self.compression if compress_type is None else compress_type;zi.external_attr=0o600<<16;zi.create_system=3
   zinfo_or_arcname=zi
  return super().writestr(zinfo_or_arcname,data,compress_type,compresslevel)


def mp(p):
 """ブックの場所を M の文字の式に。その OS のふつうの書き方のまま（Windows の Rust は、/ の混ざる場所には答えない）。写しの鍵の側で区切りをそろえる（golden.key_sources）。"""
 return mt(str(p))


def colname(n):
 return (colname((n-1)//26)+chr(65+(n-1)%26)) if n>26 else chr(64+n)


def q(p):
 return str(p).replace('"','""')


def esc(s):
 return s.replace('&','&amp;').replace('<','&lt;').replace('>','&gt;')


def styles_xml(xf_ids=XF_IDS,custom=CUSTOM,extra=''):
 used=sorted({i for i in xf_ids if i in custom})
 nf=''.join(f'<numFmt numFmtId="{i}" formatCode="{esc(custom[i]).replace(chr(34),"&quot;").replace(chr(10),"&#10;")}"/>' for i in used)
 xfs=''.join(f'<xf numFmtId="{i}" fontId="0" fillId="0" borderId="0" xfId="0"/>' for i in xf_ids)
 return (HEAD+f'<styleSheet xmlns="{MAIN}">'+(f'<numFmts count="{len(used)}">{nf}</numFmts>' if used else '')+
         '<fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts><fills count="1"><fill><patternFill patternType="none"/></fill></fills>'
         '<borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs>'
         f'<cellXfs count="{len(xf_ids)}">{xfs}</cellXfs>{extra}</styleSheet>')


def cell(ref,v=None,t=None,s=None,inner=None):
 a=f' r="{ref}"' if ref is not None else ''
 if t is not None:a+=f' t="{t}"'
 if s is not None:a+=f' s="{s}"'
 if inner is not None:return f'<c{a}>{inner}</c>'
 return f'<c{a}><v>{v}</v></c>' if v is not None else f'<c{a}/>'


def sheet_xml(rows,dim=None,extra='',prefix=None,decl=True):
 """rows: [(行番号か None, [セルの XML])]。dim: <dimension> の ref（None なら書かない）。"""
 body=''.join((f'<row r="{r}">' if r is not None else '<row>')+''.join(cs)+'</row>' for r,cs in rows)
 d=f'<dimension ref="{dim}"/>' if dim else ''
 if prefix:
  body=body.replace('<row','<x:row').replace('</row','</x:row').replace('<c ','<x:c ').replace('<c>','<x:c>').replace('<c/>','<x:c/>').replace('</c>','</x:c>').replace('<v>','<x:v>').replace('</v>','</x:v>').replace('<is>','<x:is>').replace('</is>','</x:is>').replace('<t>','<x:t>').replace('</t>','</x:t>')
  return (HEAD if decl else '')+f'<x:worksheet xmlns:x="{MAIN}">'+d.replace('<dim','<x:dim')+f'<x:sheetData>{body}</x:sheetData>{extra}</x:worksheet>'
 return (HEAD if decl else '')+f'<worksheet xmlns="{MAIN}">{d}<sheetData>{body}</sheetData>{extra}</worksheet>'


def shared_xml(items,raw=False):
 body=''.join(i if raw else f'<si><t xml:space="preserve">{esc(i)}</t></si>' for i in items)
 return HEAD+f'<sst xmlns="{MAIN}" count="{len(items)}" uniqueCount="{len(items)}">{body}</sst>'


def raw_book(path,sheets,styles=None,shared=None,date1904=False,defined='',tables=None,compress=zipfile.ZIP_DEFLATED,parts=None,states=None,comment=b'',wb_extra='',rels_extra='',sheet_prefix=None,package=False,ct_type=None):
 """sheets: {名前: シートの XML}。tables: {シート名: [(表の部品の名前, XML)]}。"""
 names=list(sheets)
 wb=HEAD+f'<workbook xmlns="{MAIN}" xmlns:r="{RELNS}"><workbookPr'+(' date1904="1"' if date1904 else '')+'/><sheets>'
 rels=HEAD+f'<Relationships xmlns="{PKG}">'
 for i,n in enumerate(names,1):
  st=(states or {}).get(n)
  wb+=f'<sheet name="{esc(n)}" sheetId="{i}"'+(f' state="{st}"' if st else '')+f' r:id="rId{i}"/>'
  rels+=f'<Relationship Id="rId{i}" Type="{RELNS}/worksheet" Target="worksheets/sheet{i}.xml"/>'
 wb+='</sheets>'+(f'<definedNames>{defined}</definedNames>' if defined else '')+wb_extra+'</workbook>'
 k=len(names)+1
 if styles is not None:rels+=f'<Relationship Id="rId{k}" Type="{RELNS}/styles" Target="styles.xml"/>';k+=1
 if shared is not None:rels+=f'<Relationship Id="rId{k}" Type="{RELNS}/sharedStrings" Target="sharedStrings.xml"/>';k+=1
 rels+=rels_extra+'</Relationships>'
 with FZ(path,'w',compress) as z:
  CT='http://schemas.openxmlformats.org/package/2006/content-types'
  if package:
   typ=ct_type or 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml'
   z.writestr('[Content_Types].xml',HEAD+f'<Types xmlns="{CT}"><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="{typ}"/></Types>')
   z.writestr('_rels/.rels',HEAD+f'<Relationships xmlns="{PKG}"><Relationship Id="rId1" Type="{RELNS}/officeDocument" Target="xl/workbook.xml"/></Relationships>')
  else:
   z.writestr('[Content_Types].xml',HEAD+f'<Types xmlns="{CT}"/>')
  z.writestr('xl/workbook.xml',wb);z.writestr('xl/_rels/workbook.xml.rels',rels)
  for i,n in enumerate(names,1):
   z.writestr(f'xl/worksheets/sheet{i}.xml',sheets[n])
   for tn,tx in (tables or {}).get(n,[]):
    z.writestr(f'xl/tables/{tn}',tx)
   tl=(tables or {}).get(n,[])
   if tl:
    z.writestr(f'xl/worksheets/_rels/sheet{i}.xml.rels',HEAD+f'<Relationships xmlns="{PKG}">'+''.join(f'<Relationship Id="t{j}" Type="{RELNS}/table" Target="../tables/{tn}"/>' for j,(tn,_) in enumerate(tl))+'</Relationships>')
  if styles is not None:z.writestr('xl/styles.xml',styles)
  if shared is not None:z.writestr('xl/sharedStrings.xml',shared)
  for k2,v in (parts or {}).items():z.writestr(k2,v)
  z.comment=comment
 return path


def table_xml(name,ref,display=None,root='table'):
 d=f' displayName="{display}"' if display else ''
 return HEAD+f'<{root} xmlns="{MAIN}" id="1" name="{name}"{d} ref="{ref}"><tableColumns count="1"><tableColumn id="1" name="a"/></tableColumns></{root}>'


class MXlsxTest(unittest.TestCase):
 @classmethod
 def setUpClass(cls):
  me.MEvalTest.setUpClass.__func__(cls)
  cls.tmp=Path(tempfile.mkdtemp(prefix='mxlsx_'))
  cls.n=0
  cls.gold_tree={'mtime':False,'zipmode':True}   # 段 9k: ブックは「いま」を書く（zip の要素の時刻・作成日時）ので、バイトでなく要素の中身で鍵に入れる（更新時刻も入れない）

 def setUp(self):
  # 段 9k: 試験ごとの置き場・ブックの番号（鍵に入る名前が、試験の流す順や、飛ばされた試験で変わらないように）
  self.sub=self.tmp/self._testMethodName;self.sub.mkdir(exist_ok=True);type(self).n=0
  self.gold_roots=(self.sub,)

 @classmethod
 def tearDownClass(cls):
  shutil.rmtree(cls.tmp,ignore_errors=True)

 both=me.MEvalTest.both
 check=me.MEvalTest.check

 def path(self,name=None):
  type(self).n+=1
  return self.sub/(name or f'b{type(self).n}.xlsx')

 @staticmethod
 def forms(p):
  m=mp(p);b=f'File.Contents({m})'
  return [f'Excel.Workbook({b})',f'Excel.Workbook({b},true)',f'Excel.Workbook({b},null,true)',f'Excel.Workbook({b},[UseHeaders=true])',f'Excel.Workbook({b},[UseHeaders=false])',f'Excel.Workbook({b},[a=1])',f'Excel.Workbook({b},false,false)']

 def compare(self,paths,need=0.9,extra=None):
  srcs=[];
  for p in paths:srcs+=self.forms(p)
  srcs+=extra or []
  used=self.check(srcs)
  self.assertGreaterEqual(used,len(srcs)*need,f'Rust が答えたのは {used}/{len(srcs)}')
  return used

 # ---- openpyxl で作ったブック -----------------------------------------------------
 def rich_books(self,with_hard=True):
  import openpyxl
  from openpyxl.styles import numbers
  from openpyxl.workbook.defined_name import DefinedName
  from openpyxl.worksheet.table import Table,TableStyleInfo
  out=[]
  wb=openpyxl.Workbook();ws=wb.active;ws.title='売上'
  ws.append(['日付','品名','数量','単価','完了','時刻','所要','率'])
  rows=[(datetime(2024,1,5,10,30,15),'りんご',3,120.5,True,time(9,5,7),timedelta(hours=26,minutes=3,seconds=4),0.125),
        (datetime(2024,2,6),'みかん',10,80,False,time(23,59,59),timedelta(minutes=90),0.5),
        (date(2024,3,7),'a&b <c> "d"',-1,1e20,True,time(0,0),timedelta(0),1),
        (None,'',0,-0.5,None,None,None,None),
        (datetime(1900,1,1),'  spaced  ',2**60,0.1+0.2,False,time(12),timedelta(seconds=1.5),0.333333333)]
  for r in rows:ws.append(list(r))
  for c in ws['A'][1:]:c.number_format='yyyy-mm-dd hh:mm:ss'
  for c in ws['F'][1:]:c.number_format='h:mm:ss'
  for c in ws['G'][1:]:c.number_format='[h]:mm:ss'
  for c in ws['H'][1:]:c.number_format='0.0%'
  ws['J1']='#N/A';ws['J2']='#DIV/0!';ws['J3']='=1+1';ws['J4']='line1\nline2'
  ws.merge_cells('L1:M2');ws['L1']='merged'
  tab=Table(displayName='売上表',ref='A1:H6');tab.tableStyleInfo=TableStyleInfo(name='TableStyleMedium9',showRowStripes=True);ws.add_table(tab)
  ws2=wb.create_sheet('My Sheet');ws2['A1']='x';ws2['B2']=2;ws2['C3']=3.5
  ws3=wb.create_sheet('hidden');ws3['A1']='h';ws3.sheet_state='hidden'
  ws4=wb.create_sheet('veryhidden');ws4['A1']=1;ws4.sheet_state='veryHidden'
  wb.create_sheet('空')
  ws6=wb.create_sheet('one');ws6['A1']='only'
  ws7=wb.create_sheet('offset');ws7['C3']='c3';ws7['F9']=9;ws7['D5']=''
  ws8=wb.create_sheet("it's");ws8['A1']='q'
  simple=(('Rng',"'売上'!$A$1:$C$3"),('Cell',"'My Sheet'!$B$2"),('Two',"'My Sheet'!$A$1:$C$3"),('Plain','one!A1'),('Const','5'),('Quoted',"'it''s'!A1"),('Row',"one!$1:$1"),('Col',"one!$A:$A"),('Missing','nowhere!A1:B2'))
  hard=(('Func','SUM(one!A1:A2)'),('Multi',"('My Sheet'!A1,one!A1)"),('Bad','#REF!'),('Txt','"hello"'),('Neg','-1'))
  for n,v in simple+(hard if with_hard else ()):
   wb.defined_names[n]=DefinedName(n,attr_text=v)
  hid=DefinedName('Hid',attr_text='one!A1',hidden=True);wb.defined_names['Hid']=hid
  wsloc=ws7;wsloc.defined_names['Local']=DefinedName('Local',attr_text='offset!C3')
  p=self.path();wb.save(p);out.append(p)
  # 1904 年起点
  wb=openpyxl.Workbook();wb.epoch=openpyxl.utils.datetime.CALENDAR_MAC_1904;ws=wb.active;ws.append([datetime(2024,1,5,3,4,5),date(2000,2,29),time(1,2,3),timedelta(hours=40)])
  ws['C1'].number_format='h:mm:ss';ws['D1'].number_format='[h]:mm'
  p=self.path();wb.save(p);out.append(p)
  # 空のブック・1 シートだけ
  wb=openpyxl.Workbook();p=self.path();wb.save(p);out.append(p)
  # 大きめの表
  wb=openpyxl.Workbook();ws=wb.active;ws.append(['id','名前','値','日'])
  for i in range(1,501):ws.append([i,f'名前{i}',i*1.25 if i%3 else None,date(2020,1,1)+timedelta(days=i)])
  tab=Table(displayName='T1',ref='A1:D501');ws.add_table(tab);ws2=wb.create_sheet('S2');ws2.append([1,2,3])
  p=self.path();wb.save(p);out.append(p)
  # 見出しの行に数・日付・空・重なる名前
  wb=openpyxl.Workbook();ws=wb.active;ws.append([2024,'a','a',None,date(2024,1,1),True,1.5,'',datetime(2024,1,1,1,1,1)]);ws.append([1,2,3,4,5,6,7,8,9]);ws.append(['x']);ws['A5']='end'
  p=self.path();wb.save(p);out.append(p)
  return out

 def test_openpyxl_books(self):
  paths=self.rich_books(False);self.compare(paths)
  self.compare(self.rich_books(True)[:1],need=0.0)
  m=mp(paths[0]);b=f'File.Contents({m})'
  cs=[f'Excel.Workbook({b}){{[Item="売上",Kind="Sheet"]}}[Data]',f'Excel.Workbook({b},true){{[Item="売上",Kind="Sheet"]}}[Data]',f'Excel.Workbook({b}){{[Item="売上表",Kind="Table"]}}[Data]',
      f'Excel.Workbook({b}){{[Item="Rng"]}}[Data]',f'Excel.Workbook({b},true){{[Item="Rng"]}}[Data]',f'Table.ColumnNames(Excel.Workbook({b},true){{[Item="売上"]}}[Data])',
      f'Table.SelectRows(Excel.Workbook({b}), each [Kind] = "Sheet")[Name]',f'Table.SelectRows(Excel.Workbook({b}), each [Hidden])[Name]',f'Excel.Workbook({b}){{[Item="nowhere"]}}[Data]',
      f'try Excel.Workbook({b}){{[Item="Missing"]}}[Data] otherwise "x"',f'Excel.Workbook({b}){{[Item="Missing"]}}[Data]',f'Excel.Workbook({b}){{[Item="Quoted"]}}[Data]',
      f'Excel.Workbook({b}){{[Item="Cell"]}}[Data]',f'Excel.Workbook({b}){{[Item="Local"]}}[Data]',f'Table.RowCount(Excel.Workbook({b}){{[Item="売上"]}}[Data])',
      f'Excel.Workbook({b}){{0}}[Data]',f'Excel.Workbook({b}){{[Item="空"]}}[Data]',f'Excel.Workbook({b}){{[Item="one"]}}[Data]',f'Excel.Workbook({b}){{[Item="offset"]}}[Data]']
  self.assertGreater(self.check(cs),len(cs)*0.9)

 def test_ordinary_books_are_answered_by_rust(self):
  """ふつうのブックは、Unsupported へ逃げず Rust が答える。"""
  paths=self.rich_books(False)
  rs,_=self.both(sum((self.forms(p) for p in paths),[]))
  self.assertNotIn({'unsupported':True},rs)
  # 式の名前付き範囲（Func・Multi など）を持つブックは、Python へ回す
  rs,_=self.both([f'Excel.Workbook(File.Contents({mp(self.rich_books(True)[0])}))'])
  self.assertEqual(rs,[{'unsupported':True}])

 def test_defined_names_forms(self):
  """名前付き範囲の中身の形ごと（式・複数・引用・空の名前など）。"""
  import itertools
  texts=["one!A1","one!$A$1:$C$3","'one'!A1:B2","'a b'!A1","'a''b'!A1","'a''b'!A1:C3","''!A1","!A1","one!","one!A","one!1","one!A1:","one!A1:B","one!$A:$B","one!1:3","one!A1B2","Sheet1!A1:B2:C3","one!a1:b2","one!ABCD1:XFD9","one!$$A1","売上!A1","'売上 2'!B2:C3","one!A1!B2","5","TRUE","abc","#REF!","#N/A","one!#REF!","\"s\"","'one'","'one","'one'x!A1","'o'!'A1'","one!A1,one!B1","(one!A1)","one!A1+1","SUM(one!A1)","one!A1 one!B1","one!A1 ",
         " one!A1","'a'!A1","'x'!A1:B2","''''!A1","'''a'!A1","'a'''!A1","one!ＡＢ1","one!A１","\tone!A1","one!A1\n","1!A1","1.5!A1","one!$A$1:$B$2","ONE!A1","one!A1:B2,","[1]one!A1","one!A1%","one!A1^2"]
  paths=[]
  for n,t in enumerate(texts):
   # 1 つの名前ごとに別のブックにする（1 つでも Rust が答えない形があると、そのブックの比べが空になるため）
   names=f'<definedName name="N{n}">{esc(t)}</definedName><definedName name="_xlnm.Print_Area" localSheetId="0">one!A1</definedName><definedName name="_xlnm.Other">one!A1</definedName><definedName name="L1" localSheetId="0">one!A1</definedName><definedName name="H1" hidden="1">one!A1</definedName><definedName name="H2" hidden="true">one!A1</definedName><definedName name="H0" hidden="0">one!B1</definedName><definedName name="E"></definedName>'
   sh={'one':sheet_xml([(1,[cell('A1','a',t='inlineStr',inner='<is><t>a</t></is>'),cell('B1',2),cell('C1',3)]),(2,[cell('A2',4),cell('B2',5)]),(3,[cell('C3',6)])],dim='A1:C3')}
   paths.append(raw_book(self.path(),sh,defined=names))
  srcs=[f'Excel.Workbook(File.Contents({mp(p)}))' for p in paths]
  used=self.check(srcs);self.assertGreater(used,len(srcs)*0.4,f'{used}/{len(srcs)}')
  # 答えるべき形（単純な「シート!範囲」）は Rust が答える
  good=["one!A1","one!$A$1:$C$3","'one'!A1:B2","'a b'!A1","one!A","one!A1:","one!$A:$B","one!1:3","one!A1B2","売上!A1","'売上 2'!B2:C3","ONE!A1","one!ABCD1:XFD9","5","TRUE","abc","one!"]
  for t in good:
   p=raw_book(self.path(),{'one':sheet_xml([(1,[cell('A1',1)])],dim='A1:B2')},defined=f'<definedName name="N">{esc(t)}</definedName>')
   rs,_=self.both([f'Excel.Workbook(File.Contents({mp(p)}))'])
   self.assertNotEqual(rs,[{'unsupported':True}],t)

 # ---- 数と書式の組み合わせ ----------------------------------------------------------
 def test_serial_numbers_with_every_format(self):
  vals=['0','0.5','1','1.5','2','59','59.5','59.999999','60','60.5','61','100','0.25','0.75','0.999','0.9999999','0.99999999','0.00001157407407','0.000005','0.0000004','44927','44927.75','45000.123456789','1E5','1e5',
        '-1','-0.5','-0.1','-0.0000001','-2.5','-0.0','-693593','-693593.5','-693594','-700000','-1e6','2958465','2958465.5','2958465.99999','2958465.9999999','2958466','3000000','3000001','4e6','1e10','1e18','1e19','1e300','1e999','-1e999','5.5E-5',
        '12345678901234567890','000012','+5','1.','.5','-.5','1.5e+3','1.5E-3','99999999999','2958465.4999999','4.5','0.5E0','86400','1e-10','17','43831.00000001','40000.5000000001','0.00146484375','44927.00146484375','-0.00146484375','0.9999999999','0.99999999999','1.9999999999','44926.9999999999','0.5000000057870371','0.0000005787037037','0.00000057870371','60.0','59.0','0.0','1.0','200000000','200000000.5','500000000.25','999999999','999999999.5','1000000000','-200000000.5']
  for d1904 in (False,True):
   cells=[]
   for si in range(len(XF_IDS)):
    cells.append((si+1,[cell(f'{colname(j+1)}{si+1}',v,s=si) for j,v in enumerate(vals)]))
   p=raw_book(self.path(),{'s':sheet_xml(cells)},styles=styles_xml(),date1904=d1904)
   self.compare([p])
   used=self.check([f'Excel.Workbook(File.Contents({mp(p)})){{0}}[Data]'])
   self.assertEqual(used,1)

 def test_cell_types(self):
  strings=['共有A','','  space ','a&b','x_x005F_y','line1\nline2','<tag>','日本語',"it's",'"q"']
  shared=shared_xml(strings)
  rows=[(1,[cell('A1',0,t='s'),cell('B1',1,t='s'),cell('C1',2,t='s'),cell('D1',3,t='s'),cell('E1',4,t='s'),cell('F1',5,t='s'),cell('G1',6,t='s'),cell('H1',7,t='s'),cell('I1',8,t='s'),cell('J1',9,t='s')]),
        (2,[cell('A2','abc',t='str'),cell('B2','',t='str'),cell('C2','1.5',t='str'),cell('D2',None,t='inlineStr',inner='<is><t>inline</t></is>'),cell('E2',None,t='inlineStr',inner='<is><r><t>ri</t></r><r><rPr><b/></rPr><t>ch</t></r><rPh><t>ふり</t></rPh></is>'),
              cell('F2',None,t='inlineStr',inner='<is><t></t></is>'),cell('G2',None,t='inlineStr'),cell('H2',None,t='inlineStr',inner='<is/>'),cell('I2',None,t='inlineStr',inner='<is><t>a</t><t>b</t></is>'),cell('J2',None,t='inlineStr',inner='<is><r><t>x_x005F_y</t></r></is>')]),
        (3,[cell('A3',1,t='b'),cell('B3',0,t='b'),cell('C3',2,t='b'),cell('D3',-1,t='b'),cell('E3','#N/A',t='e'),cell('F3','#DIV/0!',t='e'),cell('G3','#VALUE!',t='e'),cell('H3','#REF!',t='e'),cell('I3','#NAME?',t='e'),cell('J3','weird',t='e')]),
        (4,[cell('A4','2024-01-05',t='d'),cell('B4','2024-01-05T10:30:15',t='d'),cell('C4','2024-01-05T10:30:15.25Z',t='d'),cell('D4','10:30:15',t='d'),cell('E4','10:30',t='d'),cell('F4','2024-01-05T10:30:15.123456',t='d'),
              cell('G4','PT1H30M',t='d'),cell('H4','PT36H',t='d'),cell('I4','PT0.5S',t='d'),cell('J4','PT1M2.125S',t='d')]),
        (5,[cell('A5','12',t='n'),cell('B5','1.5',t='n'),cell('C5','x',t='str'),cell('D5',None),cell('E5','7',t='z'),cell('F5','8',t='unknown'),cell('G5','',t='n'),cell('H5',None,inner='<f>1+1</f>'),cell('I5',None,inner='<f>A1</f><v>9</v>'),cell('J5',None,inner='<v></v>')]),
        (6,[cell('A6',None,inner='<v>5</v><v>6</v>'),cell('B6',None,inner='<f>x</f><v>5.5</v>'),cell('C6',None,inner='<v>   </v>',t='str'),cell('D6',None,inner='<v>0</v>',t='b')])]
  p=raw_book(self.path(),{'s':sheet_xml(rows,dim='A1:J6')},shared=shared,styles=styles_xml())
  self.compare([p],need=0.0)
  used=self.check([f'Excel.Workbook(File.Contents({mp(p)})){{0}}[Data]'])
  # 範囲の外の共有文字・数でない v などは Python が落ちる（Rust は答えない）
  bad=[cell('A1',99,t='s'),cell('A1','x',t='s'),cell('A1','-1',t='s'),cell('A1','x',t='b'),cell('A1','1_0'),cell('A1','1e'),cell('A1','nan'),cell('A1','0x10'),cell('A1',' 5 '),cell('A1','１２'),cell('A1','2024-13-01',t='d'),cell('A1','garbage',t='d'),cell('A1','T',t='d'),cell('A1','PT',t='d'),cell('A1','25:00',t='d')]
  for b in bad:
   p=raw_book(self.path(),{'s':sheet_xml([(1,[b])],dim='A1:B2')},shared=shared)
   self.compare([p],need=0.0)

 def test_rows_and_dimensions(self):
  books=[]
  def add(rows,dim,**kw):
   books.append(raw_book(self.path(),{'s':sheet_xml(rows,dim=dim)},**kw))
  r=lambda i,*vs:(i,[cell(f'{chr(65+k)}{i}',v) for k,v in enumerate(vs)])
  add([r(1,1,2,3),r(2,4,5,6)],'A1:C2')
  add([r(1,1,2,3),r(2,4,5,6)],None)
  add([r(1,1,2,3),r(2,4,5,6)],'A1')
  add([r(1,1)],'A1:A1')
  add([r(1,1,2,3),r(5,4,5,6)],'A1:C5')                      # 間の抜けた行
  add([r(3,1,2),r(4,3,4)],'B2:D6')                           # 範囲が内容より広い
  add([r(1,1,2,3),r(2,4,5,6),r(3,7,8,9)],'A1:B2')            # 範囲が内容より狭い
  add([r(1,1,2,3),r(2,4,5,6),r(3,7,8,9)],'$A$1:$C$3')
  add([r(1,1,2,3),r(2,4,5,6)],'C3:A1')                       # 逆
  add([r(1,1,2,3)],'A0:C0');add([r(1,1,2,3)],'1:2');add([r(1,1,2,3)],'A1:C');add([r(1,1,2,3)],':');add([r(1,1,2,3)],'A1:B2:C3');add([r(1,1,2,3)],'a1:c1');add([r(1,1,2,3)],'');add([r(1,1,2,3)],'A1:C1 ')
  add([r(2,5,6),r(1,3,4)],'A1:B2')                           # 順が逆
  add([r(1,1,2),r(1,3,4),r(2,5,6)],'A1:B2')                  # 同じ行が重なる
  add([(None,[cell('A1',1)]),(None,[cell('A2',2)]),(5,[cell('A5',5)]),(None,[cell('A6',6)])],'A1:A6')   # 行番号が無い
  add([(1,[cell(None,1),cell(None,2),cell('E1',3),cell(None,4)])],'A1:F1')                              # 列の場所が無い
  add([(1,[cell('B1',1),cell('A1',2),cell('A1',3)])],'A1:B1')                                           # 列の順が逆・重なる
  add([r(1,'','',''),r(2,'','','')],'A1:C2');add([r(1,'')],None);add([r(1,None,None)],None)
  add([(1,[cell('C3',None,t='inlineStr',inner='<is><t></t></is>'),cell('D4',5)])],None)
  add([(1,[cell('B2','x',t='str')]),(2,[cell('C3',0)])],None);add([(1,[cell('B2',False and 1 or 0,t='b')])],None);add([r(1)],None);add([],None)
  add([r(1,0,0)],None);add([r(1,'0')],'A1')
  add([(2,[cell('B2',1),cell('D2',2)]),(4,[cell('C4',3)])],None)
  add([r(1,1,2,3),r(2,4,5,6),r(3,7,8,9)],'A1:C3',date1904=True)
  add([(1,[cell('AA1',1),cell('AB1',2),cell('ZZ1',3),cell('AAA1',4)])],'A1:AAA1')
  add([(1,[cell('a1',1),cell('b1',2)])],'A1:B1')
  add([(1,[cell('A1',1),cell('$B$1',2)])],'A1:B1')
  self.compare(books,need=0.0)
  # ふつうの形は Rust が答える
  rs,_=self.both(self.forms(books[0])+self.forms(books[4])+self.forms(books[5])+self.forms(books[9]))
  self.assertNotIn({'unsupported':True},rs)

 def test_huge_dimensions(self):
  """書いてある範囲が巨大なとき（Python は巨大な表を作る。Rust は上限を超えると Python へ回す）。時間がかかるので、変異の試験では除く。"""
  books=[raw_book(self.path(),{'s':sheet_xml([(1,[cell('A1',1)]),(1048576,[cell('A1048576',2)])],dim='A1:A1048576')}),
         raw_book(self.path(),{'s':sheet_xml([(1,[cell('A1',1)])],dim='A1:XFD1048576')}),
         raw_book(self.path(),{'s':sheet_xml([(1,[cell('A1',1)]),(30000,[cell('B30000',2)])],dim='A1:B30000')})]
  self.compare(books,need=0.0)

 def test_range_tables(self):
  """表（Table）・名前付き範囲の範囲の書き方。"""
  rows=[(i,[cell(f'{c}{i}',i*10+k) for k,c in enumerate('ABCDEF')]) for i in range(1,9)]
  refs=['A1:C3','$A$1:$C$3','B2','$B$2','a1:b2','A1:F8','C3:A1','B2:B2','A1:A8','F8','A1:','A1:B','A:B','1:3','A1B2','ZZ99:ZZ100','A0:B1','AAAA1','A 1','A1:B2 ','A1:B2\n','１:２','A1:B999999999999','A99999999999']
  tables={'s':[(f't{i}.xml',table_xml(f'T{i}',ref,display=f'D{i}' if i%2 else None)) for i,ref in enumerate(refs)]}
  p=raw_book(self.path(),{'s':sheet_xml(rows,dim='A1:F8')},tables=tables)
  self.compare([p],need=0.0)
  for i,ref in enumerate(refs):
   p=raw_book(self.path(),{'s':sheet_xml(rows,dim='A1:F8')},tables={'s':[('t.xml',table_xml('T',ref))]})
   self.compare([p],need=0.0)

 def test_tables_forms(self):
  rows=[(1,[cell('A1','h',t='str'),cell('B1','i',t='str')]),(2,[cell('A2',1),cell('B2',2)])]
  tx=table_xml('T','A1:B2')
  cases=[{'s':[('t.xml',tx)]},{'s':[('t1.xml',tx),('t2.xml',table_xml('U','A1:A2'))]},{'s':[('t.xml',table_xml('T','A1:B2',display='Disp'))]},{'s':[('t.xml',table_xml('T','A1:B2',root='other'))]},
         {'s':[('t.xml',HEAD+f'<table xmlns="{MAIN}" ref="A1:B2"/>')]},{'s':[('t.xml',HEAD+f'<table xmlns="{MAIN}" name="N"/>')]},{'s':[('t.xml',HEAD+f'<table xmlns="{MAIN}" name="" displayName="" ref="A1:B2"/>')]},
         {'s':[('t.xml','<table ref="A1:B2" name="NoNs"/>')]},{'s':[('t.xml','not xml')]},{'s':[('t.xml','')]}]
  for t in cases:
   p=raw_book(self.path(),{'s':sheet_xml(rows,dim='A1:B2'),'s2':sheet_xml(rows)},tables=t)
   self.compare([p],need=0.0)
  # 表の関係の部品が指す先が無い・別の場所・絶対の場所
  for target in ('../tables/missing.xml','/xl/tables/t.xml','../tables/t.xml','tables/t.xml','','../../tables/t.xml'):
   p=raw_book(self.path(),{'s':sheet_xml(rows,dim='A1:B2')},tables={'s':[('t.xml',tx)]})
   zin=zipfile.ZipFile(p);items={n:zin.read(n) for n in zin.namelist()};zin.close()
   items['xl/worksheets/_rels/sheet1.xml.rels']=(HEAD+f'<Relationships xmlns="{PKG}"><Relationship Id="t" Type="{RELNS}/table" Target="{target}"/></Relationships>').encode()
   with FZ(p,'w') as z:
    for k,v in items.items():z.writestr(k,v)
   self.compare([p],need=0.0)

 # ---- XML・ZIP の書き方の違い ---------------------------------------------------------
 def test_xml_syntax_variants(self):
  rows=[(1,[cell('A1','a',t='inlineStr',inner='<is><t>x</t></is>'),cell('B1',5)]),(2,[cell('A2',1.5),cell('B2','t',t='str')])]
  base=sheet_xml(rows,dim='A1:B2')
  variants=[base,base.replace('"','\''),base.replace('><','>\n<'),base.replace('><','>\r\n  <'),'﻿'+base,base.replace(HEAD,''),base.replace('UTF-8','utf-8'),base.replace(' standalone="yes"',''),base.replace('<sheetData>','<!-- c --><sheetData>'),
            base.replace('<v>5</v>','<v><!--x-->5</v>'),base.replace('<v>5</v>','<v>5<!--x--></v>'),base.replace('<v>5</v>','<v><![CDATA[5]]></v>'),base.replace('<v>5</v>','<v>&#53;</v>'),base.replace('<v>5</v>','<v>&#x35;</v>'),base.replace('<t>x</t>','<t>&lt;&amp;&gt;&quot;&apos;</t>'),
            base.replace('<t>x</t>','<t>a\r\nb\rc</t>'),base.replace('<t>x</t>','<t><![CDATA[<raw>]]]]><![CDATA[>]]></t>'),base.replace('<c r="A1"','<c  r = "A1" '),base.replace('<c r="B1">','<c r="B1" ></c><c r="B1">'),sheet_xml(rows,dim='A1:B2',prefix='x'),
            base.replace('<worksheet','<ns:worksheet').replace('</worksheet>','</ns:worksheet>').replace('xmlns=','xmlns:ns=') ,base.replace('<c r="B1"><v>5</v></c>','<c r="B1"><v>5</v></c><x:foo xmlns:x="urn:x"><x:c r="Z9"><v>1</v></x:c></x:foo>'),
            base+'\n<!-- tail -->\n',base+'junk',base.replace('<worksheet','<!DOCTYPE worksheet [<!ENTITY e "5">]><worksheet'),base.replace('<v>5</v>','<v>&e;</v>'),base.replace('<v>5</v>','<v>&nbsp;</v>'),base.replace('<v>5</v>','<v>5&</v>'),
            base.replace('<v>5</v>','<v>5]]></v>'),base.replace('<v>5</v>','<v>\x01</v>'),base.replace('<v>5</v>','<v>&#1;</v>'),base.replace('</row>','</row></row>',1),base.replace('<row r="2">','<row r="2"><row r="9"><c r="A9"><v>1</v></c></row>'),
            base.replace('<sheetData>','<sheetData><row r="1" r="2"/>'),base.replace('<dimension ref="A1:B2"/>','<dimension ref="A1:B2"></dimension>'),base.replace('<dimension ref="A1:B2"/>','<dimension ref="A1:B2"/><dimension ref="A1:Z9"/>'),
            base.replace(HEAD,'<?xml version="1.1"?>\n'),base.replace(HEAD,'<?xml version="1.0" encoding="shift_jis"?>\n'),base.replace(HEAD,'<?xml version="1.0" encoding="UTF-16"?>\n'),'  '+base,base.replace('<worksheet xmlns','<worksheet foo:bar="1" xmlns'),
            base.replace('<c r="A1"','<c xml:space="preserve" r="A1"'),base.replace('<worksheet xmlns="%s">'%MAIN,'<worksheet xmlns="%s" xmlns="%s">'%(MAIN,MAIN)),base.replace('<worksheet xmlns="%s">'%MAIN,'<worksheet xmlns="">'),
            base.replace('<v>5</v>','<v>5</v ></c><c r="C1"><v>6</v>'),base.replace('<v>5</v>','<v>5</w>'),base[:len(base)//2],base.replace('<row r="1">','<row r="1" extra="a&lt;b">'),base.replace('<row r="1">','<row r="1" extra="a<b">'),
            base.replace('<row r="1">','<row r="1" extra=a>'),base.replace('<row r="1">','<row r="1"extra="a">'),base.replace('<c r="B1">','<c r="B1" t="n" s="0" cm="1">')]
  books=[raw_book(self.path(),{'s':v}) for v in variants]
  self.compare(books,need=0.0)
  rs,_=self.both(self.forms(books[0])+self.forms(books[2])+self.forms(books[4])+self.forms(books[19]))
  self.assertNotIn({'unsupported':True},rs)

 def test_shared_strings_and_styles_variants(self):
  rows=[(1,[cell('A1',0,t='s'),cell('B1',1,t='s'),cell('C1',2,t='s'),cell('D1',3,t='s'),cell('E1',4,t='s'),cell('F1',5,t='s'),cell('G1',44927.5,s=0),cell('H1',44927.5,s=1)])]
  sheet=sheet_xml(rows,dim='A1:H1')
  si=['<si><t>plain</t></si>','<si><r><t>rich </t></r><r><rPr><b/></rPr><t>text</t></r></si>','<si><t>with</t><rPh sb="0" eb="1"><t>ふりがな</t></rPh><phoneticPr fontId="1"/></si>','<si/>','<si><t></t></si>','<si><t>x_x005F_y_x005F_</t></si>']
  styles=[styles_xml([0,14]),styles_xml([164,165],extra=''),styles_xml([0,14]).replace('<cellXfs','<cellXfsX').replace('</cellXfs>','</cellXfsX>'),styles_xml([0,14]).replace('numFmtId="14"','numFmtId="abc"'),styles_xml([0,14]).replace('numFmtId="14"','numFmtId=" 14 "'),
          styles_xml([0,14]).replace('numFmtId="14"','numFmtId="1_4"'),styles_xml([0,14]).replace('numFmtId="14"','numFmtId=""'),styles_xml([0,14]).replace('<xf numFmtId="14"','<xf'),'<notxml',styles_xml([0,164],custom={164:None}) if False else styles_xml([0,164]).replace(' formatCode="yyyy-mm-dd"',''),
          styles_xml([0,164]).replace('<numFmt numFmtId="164"','<numFmt'),styles_xml([0,164]).replace('<numFmt numFmtId="164"','<numFmt numFmtId="x"'),styles_xml([0,164]).replace('<numFmts count="1">','<numFmts count="1"><other/>'),
          styles_xml([0,14]).replace('<cellXfs count="2">','<cellXfs count="2"><other/>'),styles_xml([0,27]),styles_xml([0,27],custom={27:'0'}) if False else styles_xml([0,27]).replace('<styleSheet xmlns="%s">'%MAIN,'<styleSheet xmlns="%s"><numFmts count="1"><numFmt numFmtId="27" formatCode="0"/></numFmts>'%MAIN),
          styles_xml([0,14]).replace(MAIN,'http://other')]
  books=[]
  for s in styles:books.append(raw_book(self.path(),{'s':sheet},shared=shared_xml(si,raw=True),styles=s))
  books.append(raw_book(self.path(),{'s':sheet},shared=shared_xml(si,raw=True)))
  books.append(raw_book(self.path(),{'s':sheet},styles=styles_xml([0,14])))
  books.append(raw_book(self.path(),{'s':sheet},shared='<notxml'))
  books.append(raw_book(self.path(),{'s':sheet},shared=shared_xml(si,raw=True).replace('<si><t>plain</t></si>','<si><t>plain</t><si><t>nested</t></si></si>')))
  self.compare(books,need=0.0)
  rs,_=self.both(self.forms(books[0])+self.forms(books[1]))
  self.assertNotIn({'unsupported':True},rs)

 def test_workbook_structure_variants(self):
  rows=[(1,[cell('A1',1),cell('B1','x',t='str')])];sh=sheet_xml(rows,dim='A1:B2')
  books=[]
  def mk(wb=None,rels=None,sheets=None,drop=(),**kw):
   p=raw_book(self.path(),sheets or {'s':sh,'t':sh},**kw)
   if wb or rels or drop:
    zin=zipfile.ZipFile(p);items={n:zin.read(n) for n in zin.namelist()};zin.close()
    if wb:items['xl/workbook.xml']=wb(items['xl/workbook.xml'].decode()).encode()
    if rels:items['xl/_rels/workbook.xml.rels']=rels(items['xl/_rels/workbook.xml.rels'].decode()).encode()
    for d in drop:items.pop(d,None)
    with FZ(p,'w') as z:
     for k,v in items.items():z.writestr(k,v)
   books.append(p)
  mk();mk(states={'s':'hidden','t':'veryHidden'});mk(states={'s':'visible','t':''})
  mk(wb=lambda s:s.replace('<workbookPr/>','<workbookPr date1904="true"/>'));mk(wb=lambda s:s.replace('<workbookPr/>','<workbookPr date1904="0"/>'));mk(wb=lambda s:s.replace('<workbookPr/>',''))
  mk(wb=lambda s:s.replace(MAIN,'http://purl.oclc.org/ooxml/spreadsheetml/main'));mk(wb=lambda s:s.replace('<workbook','<book').replace('</workbook>','</book>'))
  mk(wb=lambda s:s.replace('r:id="rId1"','r:id="rId9"'));mk(wb=lambda s:s.replace('name="t"','name="s"'));mk(wb=lambda s:s.replace('<sheet name="t"','<sheet'))
  mk(rels=lambda s:s.replace('worksheets/sheet1.xml','/xl/worksheets/sheet1.xml'));mk(rels=lambda s:s.replace('worksheets/sheet1.xml','missing.xml'));mk(rels=lambda s:s.replace('/worksheet"','/chartsheet"',1))
  mk(rels=lambda s:s.replace('Id="rId1"','Id="rId2"'));mk(rels=lambda s:s.replace('<Relationship ','<Relationship Id="rId1" Target="x"/><Relationship ',1))
  mk(drop=['xl/_rels/workbook.xml.rels']);mk(drop=['xl/workbook.xml']);mk(drop=['xl/worksheets/sheet2.xml'])
  mk(wb=lambda s:s.replace('</sheets>','</sheets><sheets><sheet name="u" sheetId="9" r:id="rId1"/></sheets>'))
  mk(wb=lambda s:s.replace('<sheet ','<sheet name="dup" ',1)) if False else None
  mk(sheets={'a':sh}); mk(sheets={}) ; mk(sheets={'日本語の名前':sh,'it\'s':sh,'a&b':sh,'q"q':sh,'<x>':sh})
  mk(defined='<definedName name="N">s!A1:B2</definedName><definedName name="N">t!A1</definedName>')
  mk(parts={'xl/tables/orphan.xml':'x'})
  mk(compress=zipfile.ZIP_STORED);mk(comment=b'zip comment');mk(comment=b'PK\x05\x06' * 3)
  self.compare(books,need=0.0)
  rs,_=self.both(self.forms(books[0])+self.forms(books[1])+self.forms(books[-3]))
  self.assertNotIn({'unsupported':True},rs)

 def test_zip_variants(self):
  p=raw_book(self.path(),{'s':sheet_xml([(1,[cell('A1',1)])],dim='A1:B2')})
  good=p.read_bytes()
  books=[]
  def put(data,name=None):
   q=self.path(name);q.write_bytes(data);books.append(q)
  put(good);put(b'garbage');put(b'');put(b'PK\x05\x06'+b'\0'*18);put(good[:len(good)//2]);put(good+b'trailing junk');put(b'prefix'+good)
  put(good[:-2]);put(good.replace(b'sheet1.xml',b'sheet9.xml'));put(good.replace(b'<v>1</v>',b'<v>2</v>',1))        # 名前の食い違い・CRC の食い違い（deflate は壊れる）
  stored=io.BytesIO()
  with FZ(stored,'w',zipfile.ZIP_STORED) as z:
   z.writestr('xl/workbook.xml',zipfile.ZipFile(p).read('xl/workbook.xml'));z.writestr('xl/_rels/workbook.xml.rels',zipfile.ZipFile(p).read('xl/_rels/workbook.xml.rels'));z.writestr('xl/worksheets/sheet1.xml',zipfile.ZipFile(p).read('xl/worksheets/sheet1.xml'))
  put(stored.getvalue())
  sd=stored.getvalue().replace(b'<v>1</v>',b'<v>7</v>');put(sd)        # 保存の形で CRC が食い違う
  bz=io.BytesIO()
  with FZ(bz,'w',zipfile.ZIP_BZIP2) as z:
   for n in zipfile.ZipFile(p).namelist():z.writestr(n,zipfile.ZipFile(p).read(n))
  put(bz.getvalue())
  dup=io.BytesIO()
  import warnings
  with warnings.catch_warnings():
   warnings.simplefilter('ignore')
   with FZ(dup,'w') as z:
    for n in zipfile.ZipFile(p).namelist():z.writestr(n,zipfile.ZipFile(p).read(n))
    z.writestr('xl/worksheets/sheet1.xml',sheet_xml([(1,[cell('A1',2)])],dim='A1:B2'))
  put(dup.getvalue())
  nonascii=io.BytesIO()
  with FZ(nonascii,'w') as z:
   for n in zipfile.ZipFile(p).namelist():z.writestr(n,zipfile.ZipFile(p).read(n))
   z.writestr('xl/media/画像.png',b'x')
  put(nonascii.getvalue())
  put(good,'upper.XLSX');put(good,'macro.xlsm');put(good,'old.xls');put(good,'noext');put(good,'日本語.xlsx')
  self.compare(books,need=0.0)
  rs,_=self.both(self.forms(books[0])+self.forms(books[-6]))
  self.assertNotIn({'unsupported':True},rs)

 def test_books_have_the_same_bytes_on_every_os(self):
  """手で組むブックのバイトが、流す OS で変わらない（写しは Linux で録り、Windows でも同じ鍵で引く。zipfile は Windows でだけ違う印を書く）。"""
  from unittest import mock
  def book(platform):
   with mock.patch.object(sys,'platform',platform):return raw_book(self.path('os.xlsx'),{'s':sheet_xml([(1,[cell('A1',1)])])}).read_bytes()
  self.assertEqual(book('linux'),book('win32'))

 def test_keys_do_not_depend_on_the_os(self):
  """写しの鍵の材料が、Windows の書き方（場所の区切り・短い名前・openpyxl の書く CRLF）でも Linux と同じになる。"""
  import et_xmlfile.incremental_tree as it
  from unittest import mock
  from pathlib import PureWindowsPath
  import openpyxl
  root=PureWindowsPath(r'C:\Users\RUNNER~1\AppData\Local\Temp\mxlsx_x\t')
  nt=mock.Mock(wraps=os,path=mock.Mock(realpath=lambda s:s.replace('RUNNER~1','runneradmin')));nt.name='nt'
  with mock.patch.object(golden,'os',nt):
   for r in (root,PureWindowsPath(str(root).replace('RUNNER~1','runneradmin'))):
    self.assertEqual(golden.key_sources([f'Excel.Workbook(File.Contents({mp(r/"a"/"b1.xlsx")}),[x="\\"])'],root),['Excel.Workbook(File.Contents("<T>/a/b1.xlsx"),[x="\\"])'])
  def parts(name,eol):
   d=self.sub/name;d.mkdir();wb=openpyxl.Workbook();wb.active['A1']='1\n2'
   with mock.patch.object(it,'open',lambda f,m,newline=None,**k:open(f,m,newline=newline or eol,**k),create=True):wb.save(d/'b.xlsx')
   with zipfile.ZipFile(d/'b.xlsx') as z:raw=z.read('xl/worksheets/sheet1.xml')
   return raw,golden.tree_state(d,**self.gold_tree)
  (lf,a),(crlf,b)=parts('lf','\n'),parts('crlf','\r\n')
  self.assertNotEqual(lf,crlf);self.assertEqual(a,b)

 def test_in_memory_and_errors(self):
  p=raw_book(self.path(),{'s':sheet_xml([(1,[cell('A1',1),cell('B1','x',t='str')])],dim='A1:B1')},compress=zipfile.ZIP_STORED)   # 段 9k: 式の文字（base64）に入るバイトは、zlib の版・OS で変わる圧縮を使わない（写しの鍵が OS で変わらない）
  b64=base64.b64encode(p.read_bytes()).decode()
  m=mp(p);fc=f'File.Contents({m})'
  cs=[f'Excel.Workbook(Binary.FromText("{b64}"))',f'Excel.Workbook(Binary.FromText("{b64}"),true)',f'Excel.Workbook(#binary({{0,1,2}}))',f'Excel.Workbook(Binary.FromText(""))',f'Excel.Workbook(Binary.FromText("QUJD"))',
      'Excel.Workbook(1)','Excel.Workbook("a")','Excel.Workbook(null)','Excel.Workbook({1})','Excel.Workbook([a=1])','Excel.Workbook()','Excel.Workbook(null,null,null,null)','Excel.Workbook(error "e")',
      f'Excel.Workbook({fc},error "e")',f'Excel.Workbook({fc},1)',f'Excel.Workbook({fc},"x")',f'Excel.Workbook({fc},"")',f'Excel.Workbook({fc},0)',f'Excel.Workbook({fc},{{}})',f'Excel.Workbook({fc},[UseHeaders=1])',f'Excel.Workbook({fc},[UseHeaders="x"])',
      f'Excel.Workbook({fc},[UseHeaders=null])',f'Excel.Workbook({fc},[UseHeaders={{}}])',f'Excel.Workbook({fc},[UseHeaders=error "e"])',f'Excel.Workbook({fc},[usehelders=true])',f'Excel.Workbook({fc},null,error "e")',
      f'Excel.Workbook({fc},true,1,2)','Excel.CurrentWorkbook()','Excel.CurrentWorkbook(1)','Excel.CurrentWorkbook(){[Name="t"]}[Content]','try Excel.CurrentWorkbook() otherwise "x"','try Excel.CurrentWorkbook() catch (e) => [r=e[Reason],d=e[Detail],m=e[Message]]',
      f'try Excel.Workbook(1) catch (e) => [r=e[Reason],d=e[Detail],m=e[Message]]',f'try Excel.Workbook(File.Contents({mp(self.sub/"nowhere.xlsx")})) catch (e) => [r=e[Reason],d=e[Detail],m=e[Message]]',
      f'Table.RowCount(Excel.Workbook({fc}))',f'Excel.Workbook({fc}){{[Item="s"]}}[Data]{{0}}[Column1]',f'Excel.Workbook({fc}){{[Item="s"]}}[Data]{{0}}',f'Excel.Workbook({fc}){{[Kind="Table"]}}[Data]']
  self.assertGreater(self.check(cs),len(cs)*0.5)
  rs,_=self.both(cs[:3]+[cs[27]])
  self.assertNotIn({'unsupported':True},[rs[0],rs[1],rs[3]])

 def test_xls_names(self):
  p=raw_book(self.path('data.xls'),{'s':sheet_xml([(1,[cell('A1',1)])])})
  q2=raw_book(self.path('DATA2.XLS'),{'s':sheet_xml([(1,[cell('A1',1)])])})
  q3=raw_book(self.path('a.xlsx.xls'),{'s':sheet_xml([(1,[cell('A1',1)])])})
  q4=raw_book(self.path('a.xl'),{'s':sheet_xml([(1,[cell('A1',1)])])})
  q5=raw_book(self.path('日本.XLs'),{'s':sheet_xml([(1,[cell('A1',1)])])})
  self.compare([p,q2,q3,q4,q5],need=0.0)
  rs,_=self.both(self.forms(p)[:2])
  self.assertTrue(all('error' in r for r in rs),rs)

 def test_parity_with_values_used_by_queries(self):
  """Table.* に渡した後の形（型・列名・誤りのセル）も同じ。"""
  p=self.rich_books(False)[0];m=mp(p);b=f'Excel.Workbook(File.Contents({m}),true){{[Item="売上"]}}[Data]'
  cs=[f'Table.ColumnNames({b})',f'Table.Schema({b})[TypeName]',f'Table.TransformColumnTypes({b},{{{{"数量",type number}}}})',f'Table.SelectRows({b}, each [数量] > 1)',f'Table.AddColumn({b}, "x", each [数量] * 2)',
      f'Table.Column({b},"日付")',f'Table.Column({b},"所要")',f'Table.Column({b},"時刻")',f'List.Sum(Table.Column({b},"数量"))',f'Table.Distinct({b})',f'Table.Sort({b},{{"数量",Order.Descending}})',f'Table.RowCount({b})',
      f'Table.Group({b},{{"完了"}},{{{{"n",each Table.RowCount(_),type number}}}})',f'Table.ColumnNames(Excel.Workbook(File.Contents({m}),null,true){{[Item="売上"]}}[Data])',f'Table.PromoteHeaders(Excel.Workbook(File.Contents({m})){{[Item="売上"]}}[Data])',
      f'Table.PromoteHeaders(Excel.Workbook(File.Contents({m})){{[Item="売上"]}}[Data],[PromoteAllScalars=true])',f'Table.DemoteHeaders({b})',f'Table.Transpose({b})',f'Table.FromRows({{{{1}}}})']
  self.assertGreater(self.check(cs),len(cs)*0.9)

 # ---- 乱数で作ったブック ---------------------------------------------------------------
 def random_book(self,rnd):
  fmts=rnd.sample(XF_IDS,rnd.randint(2,18));fmts=[0]+fmts
  strings=[rnd.choice(['a','','日本語','x y','<&>','1.5','2024-01-01','#N/A','x_x005F_y','line\nbreak']) for _ in range(rnd.randint(0,8))]
  nums=['0','1','2','0.5','0.25','59','60','61','44927','44927.75','-1','-0.5','2958466','1e5','1.5e-5','12','99.99','0.9999999','1e999','100000','36526.4999999']
  sheets={};defined=''
  for si in range(rnd.randint(1,3)):
   rows=[];nr=rnd.randint(0,8)
   rn=0
   for _ in range(nr):
    rn+=rnd.choice([1,1,1,2,3]);cs=[];cn=0
    for _ in range(rnd.randint(0,7)):
     cn+=rnd.choice([1,1,1,2]);ref=f'{chr(64+cn)}{rn}' if cn<=26 else f'A{chr(64+cn-26)}{rn}'
     if rnd.random()<0.05:ref=None
     k=rnd.random();s=rnd.randrange(len(fmts)) if rnd.random()<0.6 else None
     if k<0.45:cs.append(cell(ref,rnd.choice(nums),s=s))
     elif k<0.6 and strings:cs.append(cell(ref,rnd.randrange(len(strings)),t='s',s=s))
     elif k<0.67:cs.append(cell(ref,rnd.choice(['1','0']),t='b'))
     elif k<0.72:cs.append(cell(ref,rnd.choice(['#N/A','#DIV/0!','#REF!']),t='e'))
     elif k<0.8:cs.append(cell(ref,None,t='inlineStr',inner=f'<is><t>{esc(rnd.choice(["i","","日本","a b"]))}</t></is>'))
     elif k<0.85:cs.append(cell(ref,rnd.choice(['2024-01-05','2024-01-05T10:20:30','10:20:30','PT1H','PT30M15.5S']),t='d'))
     elif k<0.9:cs.append(cell(ref,rnd.choice(['x','','日本']),t='str'))
     else:cs.append(cell(ref,None))
    rows.append((rn if rnd.random()>0.05 else None,cs))
   if rnd.random()<0.1:rnd.shuffle(rows)
   dim=rnd.choice([None,None,'A1','A1:A1',f'A1:{chr(64+rnd.randint(1,8))}{rnd.randint(1,10)}',f'B2:{chr(64+rnd.randint(2,9))}{rnd.randint(2,12)}'])
   sheets[f's{si}']=sheet_xml(rows,dim=dim)
  names=list(sheets)
  for k in range(rnd.randint(0,3)):
   defined+=f'<definedName name="N{k}">{rnd.choice(names)}!{rnd.choice(["A1","$A$1:$C$3","B2:D5","A1:A1","C3"])}</definedName>'
  tables={}
  if rnd.random()<0.4:tables={names[0]:[('t.xml',table_xml('T',rnd.choice(['A1:C3','B2:D5','A1:A1','A1:E9'])))]}
  return raw_book(self.path(),sheets,styles=styles_xml(fmts),shared=shared_xml(strings) if strings or rnd.random()<0.5 else None,date1904=rnd.random()<0.25,defined=defined,tables=tables,
                  states={names[0]:rnd.choice([None,'hidden','visible'])} if rnd.random()<0.3 else None)

 def test_random_books(self):
  rnd=random.Random(20261206)
  paths=[self.random_book(rnd) for _ in range(250)]
  srcs=[]
  for p in paths:srcs+=self.forms(p)[:4]
  used=self.check(srcs)
  self.assertGreater(used,len(srcs)*0.85,f'Rust が答えたのは {used}/{len(srcs)}')


 def test_random_number_formats(self):
  """書式の文字を乱数で作り、日付・時間の長さと見なすかを、openpyxl の関数と同じにする。"""
  rnd=random.Random(20261207)
  atoms=['d','dd','ddd','m','mm','mmm','h','hh','s','ss','y','yy','yyyy','D','M','H','Y','S','e','g','b','AM/PM','A/P','0','#','?','.','0.00',',','_','\\\\','_d','\\\\d','_(','_)','@','General','E+0','%',
         '"d"','"m"','"yyyy年"','"a;b"','""','"','[Red]','[Blue]','[$-411]','[$-F800]','[$$-409]','[h]','[hh]','[m]','[mm]','[s]','[ss]','[H]','[MM]','[SS]','[ ]','[x]','[','[]]',']','[h','[hh]:mm:ss','[mm]:ss.0','[s].000',
         ';','; ',';0',';;',':','-','/',' ','(',')','$','*','x','N','\n','"\n"','[Red]\n','日','年月日','ge.m.d','上午/下午','\u00e9','[DBNum1]','[$¥-411]']
  formats=[]
  for _ in range(500):
   formats.append(''.join(rnd.choice(atoms) for _ in range(rnd.randint(0,7))))
  formats+=['yyyy-mm-dd','h:mm','[h]:mm:ss','mm:ss','0.00','General','@','"d"0','\\\\d0','_d','d_','[Red]d','[hh]','[HH]:MM','[mm]','[ss]','[s]','[h]d','d;[h]','0;d','"a"d"b"','"x;"d','"x\n"d','[$-411]d','[$-F800]','[Red][h]','[Red]"x"[h]']
  ids=list(range(164,164+len(formats)))
  custom=dict(zip(ids,formats))
  paths=[]
  for chunk in range(0,len(ids),60):
   sel=ids[chunk:chunk+60]
   xf=sel
   cells=[(1,[cell(f'{colname(j+1)}1',v,s=j) for j,_ in enumerate(xf)]) for v in ('44927.5',)]
   cells+=[(2,[cell(f'{colname(j+1)}2','1.75',s=j) for j,_ in enumerate(xf)])]
   cells+=[(3,[cell(f'{colname(j+1)}3','0.3',s=j) for j,_ in enumerate(xf)])]
   for d1904 in (False,True):
    paths.append(raw_book(self.path(),{'s':sheet_xml(cells)},styles=styles_xml(xf,custom),date1904=d1904))
  srcs=[f'Excel.Workbook(File.Contents({mp(p)})){{0}}[Data]' for p in paths]
  used=self.check(srcs);self.assertEqual(used,len(srcs))

 def realistic_books(self):
  """Excel 風に書く道具（xlsxwriter）で作ったブック。共有文字・書式・テーブル・名前付き範囲・結合・隠しシートなど。"""
  import xlsxwriter
  out=[]
  for d1904 in (False,True):
   p=self.path()
   wb=xlsxwriter.Workbook(str(p),{'date_1904':d1904})
   ws=wb.add_worksheet('売上');ws2=wb.add_worksheet('My Sheet');ws3=wb.add_worksheet('hidden');ws3.hide()
   fd=wb.add_format({'num_format':'yyyy/m/d'});fdt=wb.add_format({'num_format':'yyyy-mm-dd hh:mm:ss'});ft=wb.add_format({'num_format':'h:mm:ss'});fh=wb.add_format({'num_format':'[h]:mm:ss'})
   fj=wb.add_format({'num_format':'[$-411]ggge"年"m"月"d"日"'});fp=wb.add_format({'num_format':'0.0%'});fc=wb.add_format({'num_format':'¥#,##0'});fb=wb.add_format({'bold':True})
   ws.write_row(0,0,['日付','日時','時刻','経過','和暦','率','金額','品名','真偽'],fb)
   for i in range(1,40):
    ws.write_datetime(i,0,datetime(2024,1,1)+timedelta(days=i*9),fd);ws.write_datetime(i,1,datetime(2024,1,1,i%24,i%60,i%60),fdt);ws.write_datetime(i,2,datetime(1900,1,1,i%24,i%60,i%60),ft)
    ws.write_number(i,3,i*0.4375,fh);ws.write_datetime(i,4,datetime(2020,1,1)+timedelta(days=i),fj);ws.write_number(i,5,i/37,fp);ws.write_number(i,6,i*1234.5,fc)
    ws.write_string(i,7,f'品{i}<&>' if i%5 else '');ws.write_boolean(i,8,i%2==0)
   ws.write_formula(1,10,'=A2+1',fd,44000);ws.write_formula(2,10,'=1/0',None,'#DIV/0!');ws.write_formula(3,10,'="x"',None,'x');ws.write_formula(4,10,'=1+1')
   ws.merge_range('M1:N2','結合',fb);ws.write_rich_string('P1','a ',fb,'bold',' c');ws.write_url('Q1','https://example.com','',None,'リンク')
   ws.add_table('A1:I40',{'name':'売上表','columns':[{'header':h} for h in ['日付','日時','時刻','経過','和暦','率','金額','品名','真偽']]})
   ws2.write_row(0,0,['a','b']);ws2.write_row(1,0,[1,2]);ws2.write_row(2,0,[3,4])
   wb.define_name('Rng','=売上!$A$1:$C$3');wb.define_name('Cell',"='My Sheet'!$A$2");wb.define_name('Two',"='My Sheet'!$A$1:$B$3");wb.define_name('Const','=5')
   wb.define_name('Local','売上!$A$1') if False else None
   wb.close();out.append(p)
  return out

 def test_realistic_books(self):
  try:import xlsxwriter  # noqa: F401
  except ImportError:self.skipTest('xlsxwriter が無い')
  paths=self.realistic_books()
  self.compare(paths)
  m=mp(paths[0]);b=f'Excel.Workbook(File.Contents({m}),true)'
  cs=[f'{b}{{[Item="売上"]}}[Data]',f'{b}{{[Item="売上表"]}}[Data]',f'{b}{{[Item="Rng"]}}[Data]',f'{b}{{[Item="Two"]}}[Data]',f'{b}{{[Item="hidden"]}}[Data]',f'Table.Schema({b}{{[Item="売上"]}}[Data])[Name]']
  self.assertEqual(self.check(cs),len(cs))

 def test_libreoffice_round_trip(self):
  """LibreOffice が書き直したブック（Excel とは別の書き方の XML）も、同じに読む。"""
  import subprocess
  exe=shutil.which('soffice') or shutil.which('libreoffice')
  if not exe:self.skipTest('LibreOffice が無い')
  if golden.RECORD or golden.use_gold('test_rust_mxlsx',me.GOLDEN_DIR):self.skipTest('LibreOffice が書くブックは流すたびに中身が変わる（写しの鍵に入らない）。生の Python の道（DATARELAY_GOLDEN_USE=live）で流す')
  out=[]
  work=self.sub/'lo';work.mkdir(exist_ok=True)
  try:import xlsxwriter  # noqa: F401
  except ImportError:extra=[]
  else:extra=self.realistic_books()
  for p in extra+self.rich_books(False)[:2]:
   src=work/f'in_{p.name}';shutil.copy(p,src);dst=work/'out';dst.mkdir(exist_ok=True)
   r=subprocess.run([exe,'--headless','--convert-to','xlsx','--outdir',str(dst),str(src)],capture_output=True,text=True,timeout=180,env=dict(os.environ,HOME=str(work)))
   got=dst/src.name
   if r.returncode==0 and got.is_file():out.append(got)
  if not out:self.skipTest('LibreOffice で書き直せなかった')
  self.compare(out,need=0.0)

 def test_random_serial_numbers(self):
  """乱数のシリアル値を、日付・時間の長さ・ふつうの書式で、2 つの起点から読む（丸め・負の数・桁の端）。"""
  rnd=random.Random(20261208)
  vals=[]
  for _ in range(1500):
   e=rnd.choice([-9,-6,-3,-1,0,0,1,2,3,4,5,6,7,8,9])
   v=rnd.random()*10**e*rnd.choice([1,1,-1])
   vals.append(rnd.choice([repr(v),f'{v:.{rnd.randint(0,10)}f}',f'{rnd.randint(-10**rnd.randint(1,9),10**rnd.randint(1,9))}']))
  ids=[14,21,46,164,165]
  paths=[]
  for d1904 in (False,True):
   for chunk in range(0,len(vals),150):
    rows=[(i+1,[cell(f'{colname(j+1)}{i+1}',v,s=j) for j in range(len(ids))]) for i,v in enumerate(vals[chunk:chunk+150])]
    paths.append(raw_book(self.path(),{'s':sheet_xml(rows)},styles=styles_xml(ids),date1904=d1904))
  srcs=[f'Excel.Workbook(File.Contents({mp(p)})){{0}}[Data]' for p in paths]
  used=self.check(srcs);self.assertEqual(used,len(srcs))

 def test_attribute_and_part_edge_cases_are_answered(self):
  """Python と同じ答えを Rust が出す（Unsupported へ逃げない）べき、細かい形。"""
  rows=[(1,[cell('A1',44927.5,s=1),cell('B1',44927.5,s=0)])]
  base=lambda **kw:raw_book(self.path(),{'s':sheet_xml(rows,dim=kw.pop('dim','A1:B1'))},styles=styles_xml([0,14]),**kw)
  books=[base(dim='$A$1:$B$1')]
  p=raw_book(self.path(),{'s':sheet_xml([(1,[cell('A1',44927.5,s=1),cell('B1',3).replace('<c ','<c s="" ')])],dim='A1:B1')},styles=styles_xml([0,14]));books.append(p)
  p=raw_book(self.path(),{'s':sheet_xml(rows),'t':sheet_xml([(1,[cell('A1',99)])])})
  zin=zipfile.ZipFile(p);items={n:zin.read(n) for n in zin.namelist()};zin.close()
  items['xl/workbook.xml']=items['xl/workbook.xml'].replace(b'<sheet name="t"',b'<sheet state="" name="s"').replace(b'r:id="rId1"',b'r:id="rId1"')
  with FZ(p,'w') as z:
   for k,v in items.items():z.writestr(k,v)
  books.append(p)
  p=raw_book(self.path(),{'s':sheet_xml(rows),'t':sheet_xml([(1,[cell('A1',99)])])})
  zin=zipfile.ZipFile(p);items={n:zin.read(n) for n in zin.namelist()};zin.close()
  items['xl/workbook.xml']=items['xl/workbook.xml'].replace(b'<sheet name="t"',b'<sheet name="s"',1)
  with FZ(p,'w') as z:
   for k,v in items.items():z.writestr(k,v)
  books.append(p)
  for flag in ('1','true'):
   p=base()
   zin=zipfile.ZipFile(p);items={n:zin.read(n) for n in zin.namelist()};zin.close()
   items['xl/workbook.xml']=items['xl/workbook.xml'].replace(b'<workbookPr/>',f'<workbookPr date1904="{flag}"/>'.encode())
   with FZ(p,'w') as z:
    for k,v in items.items():z.writestr(k,v)
   books.append(p)
  # 同じ種類の部品が 2 つ（あとの物が使われる）
  p=base()
  zin=zipfile.ZipFile(p);items={n:zin.read(n) for n in zin.namelist()};zin.close()
  items['xl/styles2.xml']=styles_xml([0,0]).encode()
  items['xl/_rels/workbook.xml.rels']=items['xl/_rels/workbook.xml.rels'].replace(b'</Relationships>',f'<Relationship Id="rId99" Type="{RELNS}/styles" Target="styles2.xml"/></Relationships>'.encode())
  with FZ(p,'w') as z:
   for k,v in items.items():z.writestr(k,v)
  books.append(p)
  # 表でない関係は読まない
  p=raw_book(self.path(),{'s':sheet_xml(rows,dim='A1:B1')},tables={'s':[('t.xml',table_xml('T','A1:B1'))]})
  zin=zipfile.ZipFile(p);items={n:zin.read(n) for n in zin.namelist()};zin.close()
  items['xl/worksheets/_rels/sheet1.xml.rels']=items['xl/worksheets/_rels/sheet1.xml.rels'].replace(b'/table"',b'/hyperlink"')
  with FZ(p,'w') as z:
   for k,v in items.items():z.writestr(k,v)
  books.append(p)
  self.compare(books,need=1.0)
 def test_preview_row_cap(self):
  """下読みの行数の上限（Host.row_cap）。シート・テーブル・名前付き範囲で、上限で止めること・書き留めた注意が同じ。"""
  rows=[(i,[cell(f'A{i}',i),cell(f'B{i}',i*2.5)]) for i in range(1,21)]
  sparse=[(1,[cell('A1',1)]),(4,[cell('A4',4)]),(9,[cell('A9',9)]),(15,[cell('B15',15)])]
  books=[raw_book(self.path(),{'s':sheet_xml(rows,dim='A1:B20'),'t':sheet_xml(sparse,dim='A1:B15')},tables={'s':[('t.xml',table_xml('T','A2:B12'))]},
                  defined='<definedName name="N">s!A3:B18</definedName><definedName name="M">t!A1:B15</definedName>'),
         raw_book(self.path(),{'s':sheet_xml(rows)}),raw_book(self.path(),{'s':sheet_xml(sparse)})]
  for cap in (1,2,3,5,9,10,14,15,19,20,21,100):
   srcs=[]
   for p in books:srcs+=self.forms(p)[:4]
   used=self.check(srcs,row_cap=cap);self.assertEqual(used,len(srcs),cap)
  rs,py=self.both(self.forms(books[0])[:1],row_cap=5)
  self.assertTrue(rs[0].get('notes'),rs[0].keys())


if __name__=='__main__':unittest.main()
