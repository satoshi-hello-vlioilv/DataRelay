"""読取マスタ・結合マスタの EXCEL の出し入れが、Python（lib/navi_book.py・navi_web）と Rust（desktop/core の book.rs）で同じか（2.174.0）。

書き出し … 同じ設定の写しから両方で作ったブックを openpyxl で読み直して比べる（シート名・並び・セルの値と型・見出しと太字の体裁・
            見出しの固定・絞り込みの範囲・列の幅・使っている範囲）。Content-Type・Content-Disposition・Cache-Control も比べる。
取り込み … 同じブックを両方へ送り、答え（番号・本文）と、取り込んだあとの一覧が同じか比べる。
            小数・真偽・日付のセル、見出しの重なり、指数や桁区切りの数も比べる。読めないブックは理由を返すことを確かめる。
実行: python -m unittest tests.test_rust_book -v
"""
import base64,json,os,re,subprocess,sys,tempfile,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path.insert(0,str(ROOT/'tests'))
from test_rust_parity import core_exe,EXE  # noqa: E402
from test_rust_paths import ref_python  # noqa: E402
from test_rust_config import MAKE,FIXED  # noqa: E402
import golden,materials,test_rust_save  # noqa: E402
from test_rust_writes import Masker  # noqa: E402

ASK=r"""
import base64,json,sys,time
sys.path[:0]=[sys.argv[1],sys.argv[1]+'/lib']
from datetime import datetime as _dt
import app,navi_web,navi_book
class Fixed(_dt):
 @classmethod
 def now(cls,tz=None):return _dt.fromisoformat(sys.argv[2])
for m in (navi_web,navi_book):m.datetime=Fixed
t=app.app.test_client();out=[]
for q in json.loads(sys.stdin.read()):
 r=t.open(q['path'],method=q['method'],data=base64.b64decode(q.get('body_b64','')),headers={'Content-Type':q.get('type','application/octet-stream')})
 out.append({'status':r.status_code,'body_b64':base64.b64encode(r.get_data()).decode(),'type':r.headers.get('Content-Type',''),
             'disposition':r.headers.get('Content-Disposition',''),'cache':r.headers.get('Cache-Control','')})
deadline=time.time()+60
while app.settings_flush_pending() and time.time()<deadline:time.sleep(0.05)
print(json.dumps(out))
"""

INSPECT=r"""
import base64,io,json,sys
from openpyxl import load_workbook
out=[]
for b in json.loads(sys.stdin.read()):
 wb=load_workbook(io.BytesIO(base64.b64decode(b)));sheets=[]
 for ws in wb.worksheets:
  cells=[]
  for row in ws.iter_rows():
   for c in row:
    if c.value is None:continue
    f=c.font;col=f.color.rgb if f.color is not None and f.color.type=='rgb' else None
    cells.append([c.coordinate,c.value,type(c.value).__name__,bool(f.b),col,c.fill.fill_type,c.fill.fgColor.rgb if c.fill.fill_type=='solid' else None,c.alignment.vertical])
  sheets.append({'title':ws.title,'dim':ws.dimensions,'freeze':ws.freeze_panes,'filter':ws.auto_filter.ref,
                 'widths':{k:v.width for k,v in sorted(ws.column_dimensions.items())},'cells':cells})
 out.append({'sheets':sheets})
print(json.dumps(out,ensure_ascii=False))
"""

# 取り込みに送るブック。openpyxl で作る（Python の書き方・手で直した形・文字でないセルや読めない形）
GEN=r"""
import base64,datetime,io,json,re,sys,tempfile,zipfile
sys.path[:0]=[sys.argv[1]+'/lib']
import navi_book
from openpyxl import Workbook
LH=['マスタ名','用途メモ','文字コード','単位','空白の扱い','先頭を読み飛ばす','末尾を読み飛ばす','空行を飛ばす','1行目は見出し','テーブル名','読み方','区切り','区切りの文字','囲み文字','続いた区切りは1つ']
CH=['マスタ名','順','列名','開始位置','長さ','項目番号','型','小数桁','書式','メモ']
def book(sheets):
 wb=Workbook();first=True
 for title,rows in sheets:
  ws=wb.active if first else wb.create_sheet();first=False
  ws.title=title
  for r in rows:ws.append(list(r))
 b=io.BytesIO();wb.save(b);return b.getvalue()
def lay(name='受注',**kw):
 d=dict(zip(LH,[name,'メモ','Shift-JIS（cp932）','バイト数で数える（全角は2）','前後の空白を取る',1,0,'はい','いいえ','','固定長（位置で切る）','カンマ（,）','','ダブルクォート（"）','いいえ']));d.update(kw);return [d[h] for h in LH]
def col(name,n,**kw):
 d=dict(zip(CH,[name,n,'日付',1,8,'','日付',0,'YYYYMMDD','']));d.update(kw);return [d[h] for h in CH]
shown=[{'name':'受注 & 明細','description':'a\nb','encoding':'Shift-JIS（cp932）','unit':'文字数で数える','trim':'そのまま','skip_head':2,'skip_tail':1,'skip_blank':True,'header_row':False,
        'table':'T','mode':'固定長（位置で切る）','delimiter':'カンマ（,）','delimiter_text':'','quote':'ダブルクォート（"）','collapse':False,
        'columns':[{'name':'日付','start':1,'length':8,'field':1,'type':'日付','scale':0,'format':'YYYYMMDD','note':'n'},{'name':'金額','start':9,'length':10,'field':2,'type':'整数','scale':0,'format':'','note':''}]},
       {'name':'区切り','description':'','encoding':'UTF-8','unit':'文字数で数える','trim':'前後の空白を取る','skip_head':0,'skip_tail':0,'skip_blank':True,'header_row':True,
        'table':'','mode':'区切り（記号で分ける）','delimiter':'文字を指定','delimiter_text':' | ','quote':'シングルクォート（\'）','collapse':True,
        'columns':[{'name':'a','start':1,'length':1,'field':1,'type':'文字','scale':0,'format':'','note':''},{'name':'b','start':1,'length':1,'field':2,'type':'数値','scale':0,'format':'','note':''}]}]
out={}
def py_book(fn,*a,**k):
 p=tempfile.mktemp(suffix='.xlsx');fn(*a,p,**k);return open(p,'rb').read()
out['roundtrip']=py_book(navi_book.layouts_to_xlsx,shown)
out['keys']=book([('読取マスタ',[LH,lay('キー',文字コード='utf-8',単位='char',空白の扱い='right',読み方='delimited',区切り='semicolon',囲み文字='none',空行を飛ばす='true',**{'1行目は見出し':'YES','続いた区切りは1つ':'o'}),
                               lay('混在',文字コード='UTF',単位='文字',空白の扱い='後ろ',読み方='区切り',区切り='縦線',区切りの文字=' | ',囲み文字='シングル',**{'先頭を読み飛ばす':' 3 ','末尾を読み飛ばす':'2.7'})]),
                  ('列',[CH,col('キー',3,列名='c3',型='int',開始位置=' 5 ',長さ='2.0',項目番号=None,小数桁='x'),col('キー',1,列名='c1',型='decimal',開始位置='',長さ=None),col('キー',2,列名='c2',型='小数',小数桁=2),
                         col('混在',1,列名='m1',型='time'),col('混在',2,列名='',型='文字'),col('混在',3,列名='m3',型='未知の型',順='abc')]),
                  ('メモ',[['無視されるシート']])])
out['prefixed']=book([('読取マスタ',[LH,lay('先頭一致',文字コード='Shift-JIS',単位='バイト',空白の扱い='前の',読み方='固定',区切り='タブ')]),('列',[CH,col('先頭一致',1)])])
out['noorder']=book([('読取マスタ',[['マスタ名','用途メモ'],['順なし','']]),('列',[['マスタ名','列名','開始位置','長さ'],['順なし','z',1,2],['順なし','y',3,2],['順なし','x',5,2],['無関係','q',1,1]])])
out['extra']=book([('読取マスタ',[LH+['覚え書き'],lay('余り')+['x'],[None]*16,[' ',None,'  '],lay('余り2')+[None]]),('列',[CH+['覚え書き'],col('余り',1)+['x'],[None]*11,col('余り2',1),col('余り2',2)])])
out['dupname']=book([('読取マスタ',[LH,lay('同じ',用途メモ='一つ目'),lay('同じ',用途メモ='二つ目')]),('列',[CH,col('同じ',1),col('同じ',2,列名='二')])])
out['nocols']=book([('読取マスタ',[LH,lay('列なし'),lay('あり')]),('列',[CH,col('あり',1)])])
out['nosheet']=book([('Sheet1',[['a','b'],[1,2]])])
out['emptysheet']=book([('読取マスタ',[LH]),('列',[CH])])
out['badvalues']=book([('読取マスタ',[LH,lay('不正',読み方='xxx',文字コード='???',**{'先頭を読み飛ばす':'-3'}),lay('',用途メモ='名前なし')]),('列',[CH,col('不正',1,開始位置='-3',長さ='0'),col('不正',2,列名='重なり',開始位置=1,長さ=3)])])
out['regex']=book([('読取マスタ',[LH,lay('正規',読み方='delimited',区切り='regex',区切りの文字='\\s+')]),('列',[CH,col('正規',1,型='text',開始位置='',長さ='')])])
out['bignum']=book([('読取マスタ',[LH,lay('大',**{'先頭を読み飛ばす':'12345678901234567890'})]),('列',[CH,col('大',1)])])
out['float']=book([('読取マスタ',[LH,lay('小数')]),('列',[CH,col('小数',1,開始位置=1.5)])])
out['bool']=book([('読取マスタ',[LH,lay('真偽',空行を飛ばす=True)]),('列',[CH,col('真偽',1)])])
out['date']=book([('読取マスタ',[LH,lay('日付',用途メモ=datetime.datetime(2026,1,2,3,4,5))]),('列',[CH,col('日付',1)])])
out['dupheader']=book([('読取マスタ',[LH+['マスタ名'],lay('重複見出し')+['別']]),('列',[CH,col('重複見出し',1)])])
out['expnum']=book([('読取マスタ',[LH,lay('指数',**{'先頭を読み飛ばす':'1e1'})]),('列',[CH,col('指数',1)])])
out['underscore']=book([('読取マスタ',[LH,lay('下線',**{'先頭を読み飛ばす':'1_0'})]),('列',[CH,col('下線',1)])])
out['notxlsx']=b'PK\x03\x04dummy'
# 結合マスタ
RH=['結合マスタ名','用途メモ'];SH=['結合マスタ名','記号','表示名','場所','形式','テーブル','シート','読取マスタ'];JH=['結合マスタ名','つなぎ目','繋ぎ方','左の列','右の列'];KH=['結合マスタ名','元','列名','別名']
def rbook(heads,srcs,joins,cols):return book([('結合マスタ',[RH]+heads),('ファイル',[SH]+srcs),('つなぎ目',[JH]+joins),('出す列',[KH]+cols)])
rshown=[{'name':'結合A','description':'d','sources':[{'alias':'A','name':'受注','path':'a.csv','format':'csv','table':'','sheet':'','_layout_name':''},{'alias':'B','name':'明細','path':'b.txt','format':'fixed','table':'','sheet':'','_layout_name':'受注 & 明細'}],
         'joins':[{'type':'left','keys':[{'left':'k','right':'k'},{'left':'d','right':'d'}]}],'columns':[{'source':'A','name':'k','as':''},{'source':'B','name':'v','as':'値'}]}]
out['r_roundtrip']=py_book(navi_book.recipes_to_xlsx,rshown,join_label=lambda t:{'left':'左を全部残す'}.get(t,t))
out['r_keys']=rbook([['キー','m1'],['  ',None],['別','m2']],
 [['キー','A','a','C:\\a.CSV','CSV','','',''],['キー','B','b','b.db','SQLite3','T','','重複'],['キー','C','c','c.xlsx','xlsx','','シート1','存在しない'],['別','A','x','x.csv','csv','','',''],['別','B','y','','csv','','',''],['別','B','z','z.csv','','','',' 受注 & 明細 ']],
 [['キー',' 2 ','全部','a','a'],['キー',1,'左','k','k'],['キー',1,'左','j',None],['キー',1,'',None,None],['キー',3,'right','x','y'],['別',1,'left','k','k'],['キー',2,'zzz','z','z']],
 [['キー','A','k','K'],['キー','B','',''],['キー','B','v',None],['別','A','k','']])
out['r_one']=rbook([['一つ',''],['二つ','']],[['一つ','A','a','a.csv','csv','','',''],['二つ','A','a','a.csv','csv','','',''],['二つ','B','b','b.csv','csv','','','']],[['二つ',1,'inner','k','k']],[])
out['r_nosheet']=book([('Sheet1',[['a']])])
out['r_empty']=rbook([],[],[],[])
out['r_dupe']=rbook([['同','一'],['同','二']],[['同','A','a','a.csv','csv','','',''],['同','B','b','b.csv','csv','','','']],[['同',1,'inner','k','k']],[])
out['r_full']=rbook([['全']],[['全','A','a','a.csv','csv','','',''],['全','B','b','b.csv','csv','','','']],[['全',1,'full','k','k']],[])
out['r_float']=rbook([['浮']],[['浮','A','a','a.csv','csv','','',''],['浮','B','b','b.csv','csv','','','']],[['浮',1.5,'inner','k','k']],[])
out['r_bool']=rbook([['真']],[['真','A','a','a.csv','csv','','',''],['真','B','b','b.csv',True,'','','']],[['真',1,'inner','k','k']],[])
# Excel が書く形（共有文字列・使っている範囲の書き違い・空の文字のセル・見出しの行が無い）
def rewrite(b,fn):
 zin=zipfile.ZipFile(io.BytesIO(b));buf=io.BytesIO()
 with zipfile.ZipFile(buf,'w',zipfile.ZIP_DEFLATED) as zout:
  files={n:zin.read(n) for n in zin.namelist()};files=fn(files)
  for n,v in files.items():zout.writestr(n,v)
 return buf.getvalue()
def to_shared(b):
 def go(files):
  strings=[];pat=re.compile(r'<c ([^>]*?) t="inlineStr"><is><t(?: xml:space="preserve")?>(.*?)</t></is></c>',re.S)
  def sub(m):
   strings.append(m.group(2));return f'<c {m.group(1)} t="s"><v>{len(strings)-1}</v></c>'
  for n in [n for n in files if n.startswith('xl/worksheets/')]:files[n]=pat.sub(sub,files[n].decode()).encode()
  files['xl/sharedStrings.xml']=('<?xml version="1.0" encoding="UTF-8"?><sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" count="%d" uniqueCount="%d">%s</sst>'%(len(strings),len(strings),''.join(f'<si><t xml:space="preserve">{t}</t></si>' for t in strings))).encode()
  files['xl/_rels/workbook.xml.rels']=files['xl/_rels/workbook.xml.rels'].decode().replace('</Relationships>','<Relationship Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings" Target="sharedStrings.xml" Id="rIdSS" /></Relationships>').encode()
  files['[Content_Types].xml']=files['[Content_Types].xml'].decode().replace('</Types>','<Override PartName="/xl/sharedStrings.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml" /></Types>').encode()
  return files
 return rewrite(b,go)
def patch(b,sheet,old,new,count=1):
 def go(files):
  t=files[sheet].decode();assert old in t,old;files[sheet]=t.replace(old,new,count).encode();return files
 return rewrite(b,go)
for k in ('roundtrip','keys','r_roundtrip','r_keys'):out[k+'_ss']=to_shared(out[k])
out['keys_dim']=patch(out['keys'],'xl/worksheets/sheet1.xml','<dimension ref="A1:O3" />','<dimension ref="A1:B1" />')
out['keys_nodim']=patch(out['keys'],'xl/worksheets/sheet1.xml','<dimension ref="A1:O3" />','')
out['keys_emptystr']=patch(out['keys'],'xl/worksheets/sheet1.xml','<c r="B2" t="inlineStr"><is><t>メモ</t></is></c>','<c r="B2" t="inlineStr"><is><t></t></is></c>')
out['keys_noheader']=patch(out['keys'],'xl/worksheets/sheet1.xml','<row r="1">','<row r="1" hidden="0">',1)
out['keys_row2']=rewrite(out['keys'],lambda f:{**f,'xl/worksheets/sheet1.xml':re.sub(r'<row r="1">.*?</row>','',f['xl/worksheets/sheet1.xml'].decode(),count=1,flags=re.S).encode()})
print(json.dumps({k:base64.b64encode(v).decode() for k,v in out.items()}))
"""

LAYOUT_SQL='INSERT INTO text_layouts (id,display_order,name,description,encoding,unit,trim,skip_head,skip_tail,skip_blank,header_row,columns_json,sample_path,updated_at,parse_json) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)'
RECIPE_SQL='INSERT INTO join_recipes (id,display_order,name,description,sources_json,joins_json,columns_json,updated_at) VALUES(?,?,?,?,?,?,?,?)'
NOW0='2026-11-01T00:00:00'
def lay(i,n,name,desc,enc,unit,trim,sh,st,sb,hr,cols,parse):
 return [LAYOUT_SQL,[i,n,name,desc,enc,unit,trim,sh,st,sb,hr,json.dumps(cols,ensure_ascii=False),'',NOW0,json.dumps(parse,ensure_ascii=False)]]
SEED=[
 lay('L1',0,'受注 & <明細>','メモ\n二行目','cp932','byte','both',1,0,1,0,
     [{'name':'日付','start':1,'length':8,'type':'date','format':'YYYYMMDD'},{'name':'金額','start':9,'length':10,'type':'integer'},{'name':'単価','start':19,'length':7,'type':'real','scale':2,'note':'末尾2桁が小数'}],{}),
 lay('L2',1,'カンマ区切り','','utf-8-sig','char','right',0,2,0,1,
     [{'name':'a','field':1,'type':'text'},{'name':'b','field':2,'type':'numeric'},{'name':'c','field':3,'type':'datetime','format':'YYYY/MM/DD HH:MM:SS'}],{'mode':'delimited','delimiter':'comma','quote':'double','table':'T'}),
 lay('L3',2,'正規表現','説明','utf-8','char','both',0,0,1,0,[{'name':'a','field':1},{'name':'b','field':3}],{'mode':'delimited','delimiter':'regex','delimiter_text':'\\s+','collapse':1}),
 lay('L4',3,'タブと文字','','euc_jp','char','none',0,0,1,0,[{'name':'x','field':1}],{'mode':'delimited','delimiter':'custom','delimiter_text':' | ','quote':'single'}),
 lay('L5',4,'重複','一つ目','cp932','byte','both',0,0,1,0,[{'name':'a','start':1,'length':1}],{}),
 lay('L6',5,'重複','二つ目','cp932','byte','both',0,0,1,0,[{'name':'a','start':1,'length':1}],{}),
 ['INSERT INTO join_recipes (id,display_order,name,description,sources_json,joins_json,columns_json,updated_at) VALUES(?,?,?,?,?,?,?,?)',
  ['R1',0,'受注×明細','結合のメモ',json.dumps([{'alias':'A','name':'受注','path':'C:\\data\\a.csv','format':'csv'},{'alias':'B','name':'明細','path':'x.txt','format':'fixed','layout_id':'L1'}]),
   json.dumps([{'type':'left','keys':[{'left':'k','right':'k'},{'left':'d','right':'d'}]}]),json.dumps([{'source':'A','name':'k','as':''},{'source':'B','name':'v','as':'値'}]),NOW0]],
 ['INSERT INTO join_recipes (id,display_order,name,description,sources_json,joins_json,columns_json,updated_at) VALUES(?,?,?,?,?,?,?,?)',
  ['R2',1,'三つ','',json.dumps([{'alias':'A','path':'a.xlsx','format':'xlsx','sheet':'Sheet1'},{'alias':'B','path':'b.db','format':'sqlite3','table':'T'},{'alias':'C','path':'c.txt','format':'fixed','layout_id':'L2'}]),
   json.dumps([{'type':'inner','keys':[]},{'type':'full','keys':[{'left':'a','right':'b'}]},{'type':'right','keys':[{'left':'x','right':'y'}]}]),json.dumps([{'source':'A','name':'a'}]),NOW0]],
]
VARIANTS=['roundtrip_ss','keys_ss','r_roundtrip_ss','r_keys_ss']
EDGES=['keys_nodim','keys_emptystr','keys_noheader','keys_row2']
ODD=['float','bool','date','dupheader','expnum','underscore','r_float','r_bool']   # 小数・真偽・日付・見出しの重なり・指数・桁区切り
LAYOUT_CASES=['roundtrip','keys','prefixed','noorder','extra','dupname','nocols','nosheet','emptysheet','badvalues','regex']
RECIPE_CASES=['r_roundtrip','r_full','r_keys','r_one','r_nosheet','r_empty','r_dupe']


def drop_volatile(v):
 if isinstance(v,dict):return {k:drop_volatile(x) for k,x in v.items() if k not in ('updated_at',)}
 if isinstance(v,list):return [drop_volatile(x) for x in v]
 return v


def calm(b64):
 """ブックを書いた時刻（ZIP の中の時刻・docProps の作成日時）を決めた値にする。"""
 return materials.calm_zip(b64,lambda n,b:re.sub(rb'\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ',b'2026-01-01T00:00:00Z',b) if n=='docProps/core.xml' else b)


class BookParityTest(unittest.TestCase):
 @classmethod
 def setUpClass(cls):
  cls.exe=core_exe()
  if not cls.exe:raise AssertionError(f'Rust の答え口（desktop/target/debug/{EXE}）がありません。先に `cd desktop && cargo build --locked` を流してください')
  cls.tmp=tempfile.TemporaryDirectory();cls.t=Path(cls.tmp.name).resolve()
  cls.books=golden.answer(__name__,'books',{},None,lambda:{k:calm(b) for k,b in cls.live_py(GEN,'gen','').items()},salt=GEN)  # ブック（base64）

 @classmethod
 def tearDownClass(cls):cls.tmp.cleanup()

 @classmethod
 def env(cls,name):
  d=cls.t/name
  return dict(os.environ,DATARELAY_NO_BOOT='1',PYTHONIOENCODING='utf-8',NAVI_LOCAL_ROOT=str(d/'local'),NAVI_DATA_ROOT=str(d/'data'),
              NAVI_CONFIG_DIR=str(d/'data'/'Config'),NAVI_SECRET_FILE=str(d/'s.json'))

 gold_py=True   # Python の答えと材料は、写しから置く（段 9l）
 gold_now=True  # 登録の更新日時（比べるときは外す）に「いま」が入る
 gold_calm=staticmethod(lambda out:[dict(p,body_b64=calm(p['body_b64'])) for p in out])
 paths=test_rust_save.SaveParityTest.paths;py=test_rust_save.SaveParityTest.py

 @classmethod
 def live_py(cls,code,name,stdin,*args):
  r=subprocess.run([ref_python(),'-c',code,str(ROOT),*args],input=stdin,env=dict(cls.env(name),**golden.py_env(__name__)),cwd=str(ROOT),capture_output=True,text=True,encoding='utf-8',timeout=300)
  if r.returncode:raise AssertionError(r.stderr[-3000:])
  return json.loads(r.stdout.strip().split('\n')[-1])

 def rust(self,name,reqs):
  lines=''.join(json.dumps({'method':q['method'],'path':q['path'].split('?')[0],'query':q['path'].split('?',1)[1] if '?' in q['path'] else '',
                            'body':'','body_b64':q.get('body_b64',''),'headers':{'Content-Type':q.get('type','application/octet-stream')}},ensure_ascii=False)+'\n' for q in reqs)
  r=subprocess.run([str(self.exe),'answer','--base',str(ROOT)],input=lines,env=dict(self.env(name),DATARELAY_FIXED_NOW=FIXED),cwd=str(ROOT),
                   capture_output=True,text=True,encoding='utf-8',timeout=300)
  if r.returncode:raise AssertionError(r.stderr[-3000:])
  out=[json.loads(x) for x in r.stdout.split('\n') if x.strip()]
  for x in out:x['head']=dict(x['headers']) if isinstance(x.get('headers'),list) else {}
  return out

 def seed(self,name):
  self.py(MAKE,name,json.dumps({'cfg':{'jobs':[]},'sql':SEED},ensure_ascii=False))

 def inspect(self,blobs):
  return self.live_py(INSPECT,'insp',json.dumps(blobs))   # openpyxl で読むだけ（アプリの Python は使わない）

 def post(self,which,case,names=None):
  return {'method':'POST','path':f'/api/{which}/import?filename={case}.xlsx','body_b64':self.books[case]}

 # ---- 書き出し ----
 def test_export(self):
  self.seed('ex_py');self.seed('ex_rs')
  paths=['/api/text-layouts/export?format=xlsx','/api/text-layouts/export?format=XLSX&ids=L1','/api/text-layouts/export?format=xlsx&ids=L2,L4',
         '/api/text-layouts/export?format=xlsx&ids=none','/api/join-recipes/export?format=xlsx','/api/join-recipes/export?format=xlsx&ids=R2',
         '/api/join-recipes/export?format=xlsx&ids=none']
  reqs=[{'method':'GET','path':p} for p in paths]
  py=self.py(ASK,'ex_py',json.dumps(reqs),FIXED);rs=self.rust('ex_rs',reqs)
  bad=[]
  for p,a,b in zip(paths,py,rs):
   if a['status']!=200 or b['status']!=200:bad.append(f'{p}: 番号 Python={a["status"]} Rust={b["status"]}');continue
   for k,pk,rk in (('Content-Type','type',None),('Content-Disposition','disposition',None),('Cache-Control','cache',None)):
    if b['head'].get(k)!=a[pk]:bad.append(f'{p}: {k} Python={a[pk]!r} Rust={b["head"].get(k)!r}')
  self.assertEqual(bad,[],'\n'.join(bad))
  both=self.inspect([x['body_b64'] for x in py]+[x['body_b64'] for x in rs])
  n=len(paths)
  for p,a,b in zip(paths,both[:n],both[n:]):
   if a!=b:
    for sa,sb in zip(a['sheets'],b['sheets']):
     if sa!=sb:bad.append(f'{p}: シート「{sa["title"]}」が違う\n  PY={json.dumps(sa,ensure_ascii=False)[:1500]}\n  RS={json.dumps(sb,ensure_ascii=False)[:1500]}')
    if len(a['sheets'])!=len(b['sheets']):bad.append(f'{p}: シートの数 Python={len(a["sheets"])} Rust={len(b["sheets"])}')
  self.assertEqual(bad,[],'\n'.join(bad))
  import zipfile,io
  raw=zipfile.ZipFile(io.BytesIO(base64.b64decode(rs[2]['body_b64']))).read('xl/worksheets/sheet1.xml').decode()
  self.assertIn('xml:space="preserve"> | <',raw,'前後の空白を持つ文字は、Excel でも削られないよう印をつける')
  # 見本が中身を持っていること
  first=both[0]['sheets']
  self.assertEqual([s['title'] for s in first],['読取マスタ','列','このファイルについて'])
  self.assertGreater(len(first[1]['cells']),30)
  self.assertEqual(both[4]['sheets'][4]['cells'][1][1],'結合マスタ')

 def test_export_odd_letters(self):
  """数式に化ける「=」始まり・`_x` は文字のまま書き、XML に書けない制御文字は外す（旧 Python は落ちるか、数式として書いた）。読み戻すと同じ取り決めになる。"""
  sql=[lay('X1',0,'=SUM(A1)','','cp932','byte','both',0,0,1,0,[{'name':'a','start':1,'length':1}],{}),
       lay('X2',1,'名前_x0041_','','cp932','byte','both',0,0,1,0,[{'name':'a','start':1,'length':1}],{}),
       lay('X3',2,'ふつう','メモ\x01','cp932','byte','both',0,0,1,0,[{'name':'a','start':1,'length':1}],{})]
  self.py(MAKE,'un',json.dumps({'cfg':{'jobs':[]},'sql':sql},ensure_ascii=False))
  out=self.rust('un',[{'method':'GET','path':'/api/text-layouts/export?format=xlsx'}])[0];self.assertEqual(out['status'],200)
  import openpyxl,io
  ws=openpyxl.load_workbook(io.BytesIO(base64.b64decode(out['body_b64'])))['読取マスタ']
  self.assertEqual([(ws.cell(r,1).value,ws.cell(r,1).data_type) for r in (2,3,4)],[('=SUM(A1)','s'),('名前_x0041_','s'),('ふつう','s')]);self.assertEqual(ws.cell(4,2).value,'メモ')
  back=self.rust('un',[{'method':'POST','path':'/api/text-layouts/import?filename=a.xlsx','body_b64':out['body_b64']}])[0]
  self.assertEqual(json.loads(back['body'])['replaced'],['=SUM(A1)','名前_x0041_','ふつう'],back['body'])

 # ---- 取り込み ----
 def run_import(self,which,cases,name):
  self.seed(name+'_py');self.seed(name+'_rs')
  reqs=[]
  for c in cases:
   reqs+= [self.post(which,c),{'method':'GET','path':'/api/text-layouts'},{'method':'GET','path':'/api/join-recipes'}]
  py=self.py(ASK,name+'_py',json.dumps(reqs),FIXED);rs=self.rust(name+'_rs',reqs)
  mp,mr=Masker(),Masker();bad=[]
  for i,(rq,a,b) in enumerate(zip(reqs,py,rs)):
   what=rq['path']+(' ' if 'filename' in rq['path'] else '')
   if a['status']!=b['status']:bad.append(f'{what}: 番号 Python={a["status"]} Rust={b["status"]}\n  PY={base64.b64decode(a["body_b64"]).decode()[:400]}\n  RS={b["body"][:400]}');continue
   pa=mp(drop_volatile(json.loads(base64.b64decode(a['body_b64']))));pb=mr(drop_volatile(json.loads(b['body'])))
   if pa!=pb:bad.append(f'{what}(#{i}): 本文が違う\n  PY={json.dumps(pa,ensure_ascii=False)[:1200]}\n  RS={json.dumps(pb,ensure_ascii=False)[:1200]}')
  self.assertEqual(bad,[],'\n'.join(bad))
  return py

 def test_import_layouts(self):
  py=self.run_import('text-layouts',LAYOUT_CASES,'il')
  statuses=[py[i*3]['status'] for i in range(len(LAYOUT_CASES))]
  self.assertIn(200,statuses);self.assertIn(400,statuses)

 def test_import_recipes(self):
  py=self.run_import('join-recipes',RECIPE_CASES,'ir')
  statuses=[py[i*3]['status'] for i in range(len(RECIPE_CASES))]
  self.assertIn(200,statuses);self.assertIn(400,statuses)

 def one(self,case):
  which='join-recipes' if case.startswith('r_') else 'text-layouts'
  tag='v_'+case
  self.seed(tag+'_py');self.seed(tag+'_rs')
  reqs=[self.post(which,case),{'method':'GET','path':'/api/text-layouts'},{'method':'GET','path':'/api/join-recipes'}]
  py=self.py(ASK,tag+'_py',json.dumps(reqs),FIXED);rs=self.rust(tag+'_rs',reqs)
  mp,mr=Masker(),Masker()
  self.assertEqual(py[0]['status'],rs[0]['status'],case)
  for a,b in zip(py,rs):
   self.assertEqual(mp(drop_volatile(json.loads(base64.b64decode(a['body_b64'])))),mr(drop_volatile(json.loads(b['body']))),case)
  return py

 def test_import_excel_forms(self):
  """Excel が書く形（共有文字列・使っている範囲の書き違い・空の文字のセル・見出しの行が無い）と、文字でないセルの読み方。"""
  for c in VARIANTS+EDGES+ODD:
   py=self.one(c);self.assertIn(py[0]['status'],(200,400),c)

 def test_import_unreadable(self):
  """読めないブックは理由を返す。桁の大きすぎる数は、検査で断るか端の値になる。"""
  self.seed('dim');self.seed('nor');a,b=(json.loads(self.rust(n,[self.post('text-layouts',c)])[0]['body']) for n,c in (('dim','keys_dim'),('nor','keys')))
  self.assertEqual(a,b,'使っている範囲の書き違いに惑わされず、書いてあるセルを全部読む（旧 Python は範囲の外を落とした）');self.assertTrue(a['added'])
  self.seed('up_rs')
  rs=self.rust('up_rs',[self.post('text-layouts',c) for c in ('notxlsx','bignum')])
  self.assertEqual(rs[0]['status'],400);self.assertIn('EXCEL のブックとして読めません',rs[0]['body']);self.assertIn(rs[1]['status'],(200,400))


if __name__=='__main__':unittest.main()
