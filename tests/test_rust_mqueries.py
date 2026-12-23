"""クエリ（Power Query の M の式）の一覧・保存・取り込みが、Python（navi_web・navi_mrun）と Rust（desktop/core の mqueries.rs）で
同じ結果になるか（2.76.0）。削除と書き出しは tests/test_rust_writes.py・test_rust_masters.py が比べている。

tests/test_rust_writes.py と同じく、同じ設定の写しを2つ用意し（片方を Python、片方を Rust が受け持つ）、同じ問い合わせを
同じ順で流して、答えと、写しの中身と、書き戻したマスターの中身を比べる。新しく振る id（uuid）は、出てきた順の印に置き換えて比べる。
Excel のブック・.odc からの取り込み（中の Power Query の式を 1 件にまとめる）も比べる。読めない物は、理由を添えて断ることを確かめる。
比べるルート: GET /api/m-queries・POST /api/m-queries・POST /api/m-queries/import
実行: python -m unittest tests.test_rust_mqueries -v
"""
import base64,html,io,json,os,struct,sys,unittest,zipfile

sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import test_rust_save,test_rust_writes  # noqa: E402
from test_rust_writes import ASK,NOW,Masker,delete,dump,post  # noqa: E402

KIND='datarelay-m-queries'
SEED=[('Q4','壊れた式','let a = (1 in a','',3),
      ('Q5','補助つき','// サンプル ファイル\nlet a = 1 in a\n\n// 本体\nlet b = 2 in b\n\n// 関数\n(x) => x + 1','本体',4),
      ('Q6','セクション','section Section1;\nshared A = 1;\nshared B = A + 1;\nshared C = 5;','',5),
      ('Q7','参照し合う','// 元\nlet a = 1 in a\n\n// 先\nlet b = 元 + 1 in b','',6),
      ('Q8','','let a = 1 in a','',7)]
INS='INSERT INTO m_queries (id,display_order,name,description,code,output_query,updated_at) VALUES(?,?,?,?,?,?,?)'


def imp(body,q='',**k):
 return post('/api/m-queries/import'+q,body if isinstance(body,str) else json.dumps(body,ensure_ascii=False),**dict({'type':'application/octet-stream'},**k))


def q(**k):
 return dict({'name':'月次','code':'let a = 1 in a'},**k)


PAIRS=[('サンプル ファイル','let a = 1 in a'),('計画の集約','let\r\n    元 = Table.FromRecords({[x = "a<b>&""c"""]})\r\nin\r\n    元'),('関数','(x) => x + 1')]
DM='http://schemas.microsoft.com/DataMashup'


def zipped(files):
 """決めた時刻の ZIP（流すたびに同じバイト）。"""
 buf=io.BytesIO()
 with zipfile.ZipFile(buf,'w',zipfile.ZIP_DEFLATED) as z:
  for n,b in files.items():
   i=zipfile.ZipInfo(n,(2026,1,1,0,0,0));i.create_system=3   # 「作った OS」の印も決める（Windows で作っても同じバイト。写しの鍵が合う）
   z.writestr(i,b)
 return buf.getvalue()


def package(pairs):
 """式の包み（MS-QDEFF）: 版・長さ・ZIP（Formulas/Section1.m）・残り。"""
 sec='section Section1;\r\n\r\n'+''.join(f'shared #"{n}" = {f};\r\n\r\n' for n,f in pairs)
 b=zipped({'[Content_Types].xml':'<Types/>','Formulas/Section1.m':sec});return struct.pack('<II',0,len(b))+b+struct.pack('<III',0,0,0)


def odc(pairs,main,old=False,charset='utf-8',mash=None):
 """「接続ファイルのエクスポート」と同じ作りの .odc。old は、式を接続文字列に包む古い形。main は接続文字列に書く形のまま。"""
 items=''.join(f'<Query Name="{html.escape(n)}"><Formula><![CDATA[{f}]]></Formula><IsParameterQuery xsi:nil="true" /></Query>' for n,f in pairs)
 mash=f'<Mashup xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xmlns="{DM}"><Client>EXCEL</Client><Items>{items}</Items></Mashup>' if mash is None else mash
 ext=base64.b64encode(package(pairs)).decode() if old else ''
 return ('<html xmlns:o="urn:schemas-microsoft-com:office:office">\r\n<head>\r\n'
         f'<meta http-equiv=Content-Type content="text/x-ms-odc; charset={charset}">\r\n<title>クエリ</title>\r\n<xml id=msodc><odc:OfficeDataConnection xmlns:odc="urn:schemas-microsoft-com:office:odc">'
         f'<odc:PowerQueryConnection odc:Type="OLEDB"><odc:ConnectionString>Provider=Microsoft.Mashup.OleDb.1;Data Source=$Workbook$;Location={main};Extended Properties=&quot;{ext}&quot;</odc:ConnectionString></odc:PowerQueryConnection>'
         +('' if old else f'<odc:PowerQueryMashupData>{html.escape(mash)}</odc:PowerQueryMashupData>')+'</odc:OfficeDataConnection></xml></head></html>').encode(charset)


def workbook(pairs,loaded='',enc='utf-16',extra=None):
 """Power Query の式を持つブック。loaded は、シートに読み込んでいるクエリの名前。"""
 ns='xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"'
 files={'xl/workbook.xml':f'<workbook {ns}/>','customXml/item1.xml':'<other/>',
        'customXml/item2.xml':f'<?xml version="1.0" encoding="{enc}"?><DataMashup xmlns="{DM}">{base64.b64encode(package(pairs)).decode()}</DataMashup>'.encode(enc)}
 if loaded:
  files['xl/connections.xml']=f'<connections {ns}>'+''.join(f'<connection id="{i}" type="5"><dbPr connection="Provider=Microsoft.Mashup.OleDb.1;Location=&quot;{n}&quot;;Extended Properties=&quot;&quot;"/></connection>' for i,(n,_) in enumerate(pairs,1))+'</connections>'
  files['xl/queryTables/queryTable1.xml']=f'<queryTable {ns} name="E" connectionId="{[n for n,_ in pairs].index(loaded)+1}"/>'
 return zipped(dict(files,**(extra or {})))


def raw(blob,name):return {'method':'POST','path':'/api/m-queries/import?filename='+name,'body_b64':base64.b64encode(blob).decode(),'type':'application/octet-stream'}


class MQueriesParityTest(unittest.TestCase):
 gold_py=True   # 段 9f: 材料の設定の写し・Python の答え・Python が動いたあとの写しを、写し取った物から置く（tests/materials.py）
 setUpClass=classmethod(test_rust_save.SaveParityTest.setUpClass.__func__)
 tearDownClass=classmethod(test_rust_save.SaveParityTest.tearDownClass.__func__)
 env,paths,py,rust,twin=(getattr(test_rust_save.SaveParityTest,k) for k in ('env','paths','py','rust','twin'))
 exe=property(lambda self:test_rust_save.SaveParityTest.exe)
 make=test_rust_writes.WritesParityTest.make
 rust_q=test_rust_writes.WritesParityTest.rust_q

 def seeded(self,name):
  self.make(name,extra=[[INS,[i,o,n,'説明',c,out,'2026-11-01T00:00:00']] for i,n,c,out,o in SEED])

 def compare(self,tag,reqs):
  """同じ手順を Python と Rust に流して、答えと写しの中身を比べる。→ Python の答えの並び。"""
  py=self.py(ASK,tag+'py',json.dumps(reqs,ensure_ascii=False),NOW)
  rs=self.rust_q(tag+'rs',reqs)
  mp,mr=Masker(),Masker()
  for r,p,x in zip(reqs,py,rs):
   what=f'{r["method"]} {r["path"]} {r.get("body","")[:100]}'
   self.assertNotEqual(x['status'],0,f'Rust が答えなかった: {what}')
   self.assertEqual((x['status'],mr(json.loads(x['body']))),(p['status'],mp(json.loads(p['body']))),what)
  a,b=mp(dump(self.paths(tag+'py')[0])),mr(dump(self.paths(tag+'rs')[0]))
  for k in a:self.assertEqual(a[k],b[k],f'写しの {k} が違う')
  for n,m in ((tag+'py',mp),(tag+'rs',mr)):
   local,master=self.paths(n)
   self.assertEqual(m(dump(master)),m(dump(local)),f'{n}: マスターが写しと同じでない')
  return py,a

 def test_list(self):
  """一覧: 使っている対象（入力・後処理）・中のクエリ名・出す既定のクエリ・読めない式の理由。"""
  self.seeded('lbase');self.twin('lbase','lpy','lrs')
  py,_=self.compare('l',[{'method':'GET','path':'/api/m-queries'}])
  items={x['id']:x for x in json.loads(py[0]['body'])['items']}
  self.assertEqual(len(items),8)
  self.assertTrue(items['Q4']['broken'] and items['Q4']['queries']==[] and items['Q4']['main']=='')
  self.assertEqual((items['Q5']['queries'],items['Q5']['main']),(['サンプル ファイル','本体','関数'],'本体'))
  self.assertEqual((items['Q6']['queries'],items['Q6']['main']),(['A','B','C'],'C'))
  self.assertEqual(items['Q7']['main'],'先')
  self.assertTrue(items['Q1']['used_by'] and items['Q3']['used_by'] and items['Q2']['used_by']==[],'入力にも後処理にも使っていない物は空')

 def test_save(self):
  self.seeded('sbase');self.twin('sbase','spy','srs')
  long_code='x'*2_000_001
  reqs=[post('/api/m-queries',q()),
        post('/api/m-queries',q(name=' 月次の更新 ',description=' 説明 ',code='let\r\n a = 1\r\nin a\r\n',output='')),
        post('/api/m-queries',q(name='複数',code='// 補助\nlet a = 1 in a\n\n// 本体\nlet b = 補助 + 1 in b',output='本体')),
        post('/api/m-queries',q(name='複数',code='let a = 1 in a')),                       # 同じ名前（別の id）
        post('/api/m-queries',q(id=' Q1 ',name='更新した',code='let a = 2 in a',output='')),   # id で更新（並びは元のまま）
        post('/api/m-queries',q(id='Q2',name='更新した')),                                  # 別の id が同じ名前を持つ
        post('/api/m-queries',q(id='Q2',name='使わない')),                                  # 自分の名前は重ならない
        post('/api/m-queries',q(id='無い id',name='指定した id で新規')),
        post('/api/m-queries',q(name='')),
        post('/api/m-queries',q(code='')),
        post('/api/m-queries',q(name='',code='  \n\t ')),
        post('/api/m-queries',q(name='ちょうど上限',code='x'*2_000_000)),                  # 上限ちょうどは保存できる
        post('/api/m-queries',q(code=long_code)),
        post('/api/m-queries',q(name='',code=long_code)),
        post('/api/m-queries',q(code='let a = (1 in a')),
        post('/api/m-queries',q(code='let a = "閉じない in a')),
        post('/api/m-queries',q(code='// 一\nlet a = 1 in a\n\n// 一\nlet b = 2 in b')),
        post('/api/m-queries',q(code='section Section1;\nshared A = 1;\nshared A = 2;')),
        post('/api/m-queries',q(output='どこにも無い')),
        post('/api/m-queries',q(name='複数の出す先',code='// 補助\nlet a = 1 in a\n\n// 本体\nlet b = 2 in b',output='無い')),   # 「あるのは 補助・本体」
        post('/api/m-queries',q(name='',output='クエリ1')),                                    # 名前が無いときの仮の名前は「クエリ1」
        post('/api/m-queries',q(name='数の名前',code='1',description={'a':1},output=None)),
        post('/api/m-queries',{'name':5,'code':'1+1','description':[1,'あ'],'output':0}),
        post('/api/m-queries',q(name='テキスト扱い'),type='text/plain'),
        post('/api/m-queries','null'),
        post('/api/m-queries','{}'),
        {'method':'GET','path':'/api/m-queries'}]
  py,state=self.compare('s',reqs)
  self.assertEqual([p['status'] for p in py],[200,200,200,400,200,400,200,200,400,400,400,200,400,400,400,400,400,400,400,400,400,200,200,200,400,400,200])
  body=json.loads(py[0]['body'])
  self.assertEqual(body['query']['name'],'月次');self.assertEqual(body['used_by'],[])
  self.assertTrue(json.loads(py[4]['body'])['used_by'],'使っている対象の名前が答えに入る')
  self.assertEqual(len(json.loads(py[-1]['body'])['items']),16)
  self.assertEqual([x['id'] for x in state['m_queries']][:3],['Q1','Q2','Q3'],'更新は並び順を動かさない')
  crlf=next(x for x in state['m_queries'] if x['name']=='月次の更新')
  self.assertEqual(crlf['code'],'let\n a = 1\nin a\n');self.assertNotIn('\\r',json.dumps(state['m_queries']))

 def test_import(self):
  self.seeded('ibase');self.twin('ibase','ipy','irs')
  QS=[q(name='新しい',description='d',output=''),q(name='使わない',code='let z = 9 in z'),q(name='壊れた',code='let (1'),q(name=''),
      q(name='出す先無し',output='ここに無い'),{},None]
  reqs=[imp({'kind':KIND,'queries':QS}),
        imp([q(name='裸の並び'),q(name='裸の並び 2')],q='?filename=a.JSON'),
        imp('﻿'+json.dumps({'kind':KIND,'queries':[q(name='BOM 付き')]},ensure_ascii=False)),
        imp({'kind':'other','queries':[q()]}),imp({'queries':[q()]}),imp({'kind':5,'queries':[q()]}),imp({'kind':'','queries':[q()]}),
        imp({'kind':None}),imp({'kind':True}),imp({'kind':['a',1]}),imp({}),imp([]),
        imp({'kind':KIND,'queries':[]}),imp({'kind':KIND,'queries':None}),imp({'kind':KIND}),
        imp({'kind':KIND,'queries':[q(name='',code=''),q(name='b',code=''),q(name='c',code='let (')]}),
        imp({'kind':KIND,'queries':[q(name='同じ'),q(name='使わない',code='1')]}),
        # 式そのもののテキスト（名前はファイル名から）
        imp('let x = 1 in x',q='?filename=別の式.pq'),imp('let y = 2 in y',q='?filename=a.b.c.m'),imp('let z = 3 in z'),
        imp('let w = 4 in w',q='?filename=.pq'),imp('let v = 5 in v',q='?filename=名前だけ'),imp('let u = 6 in u',q='?filename=x.'),
        imp('let t = 7 in t',q='?filename=%E4%BD%BF%E3%81%BE%E3%81%AA%E3%81%84.txt'),         # 同じ名前（使わない）は置き換え
        imp('let (',q='?filename=壊れた.pq'),imp('   \n ',q='?filename=空.pq'),imp('// 一\nlet a = 1 in a\n\n// 二\n一',q='?filename=複数.pq'),
        imp('hello',q='?filename=読めない.txt'),
        imp('  \n\t'+json.dumps({'kind':KIND,'queries':[q(name='空白つき JSON')]},ensure_ascii=False)),
        imp('let a = 1 in a // '+'a'*4200+' x-ms-odc',q='?filename=遠い印.pq'),                         # 先頭 4000 バイトの外（5000 の内）の印は .odc と見なさないimp('﻿let s = 1 in s',q='?filename=bom.pq'),
        {'method':'GET','path':'/api/m-queries'}]
  py,state=self.compare('i',reqs)
  self.assertEqual([p['status'] for p in py],[200,200,200]+[400]*13+[200]*8+[400,400]+[200]*5)
  b=[json.loads(p['body']) for p in py]
  self.assertEqual((b[0]['added'],b[0]['replaced'],len(b[0]['skipped'])),(['新しい'],['使わない'],5))
  self.assertEqual(b[1]['added'],['裸の並び','裸の並び 2'])
  self.assertGreater(len(state['m_queries']),12)

 def test_import_excel_files(self):
  """Excel のブック・.odc: 中の式を「// 名前」で区切った 1 件にまとめ、シートに読み込んでいるクエリを出すクエリにする。"""
  self.seeded('xbase');self.twin('xbase','xpy','xrs')
  reqs=[raw(odc(PAIRS,'計画の集約'),'a.odc'),raw(odc(PAIRS,'計画の集約',old=True),'b.odc'),raw(odc(PAIRS,'無いクエリ',charset='cp932'),'c.odc'),raw(odc(PAIRS[:1],''),'d.odc'),
        raw(workbook(PAIRS),'ブック1.xlsx'),raw(workbook(PAIRS,'計画の集約'),'ブック2.xlsm'),raw(workbook(PAIRS,'計画の集約',enc='utf-8'),'名前だけ'),
        raw(zipped({'xl/workbook.xml':'<a/>'}),'式なし.xlsx'),raw(odc([],'x'),'空.odc'),raw(odc(PAIRS,'x').replace('PowerQueryMashupData'.encode(),b'Other'),'別.odc'),
        {'method':'GET','path':'/api/m-queries'}]
  py,state=self.compare('x',reqs)
  self.assertEqual([p['status'] for p in py],[200]*7+[400]*3+[200])
  by={x['name']:x for x in state['m_queries']}
  self.assertEqual((by['計画の集約']['output_query'],by['計画の集約']['description']),('計画の集約','b.odc から取り込み（クエリ 3本）'))
  self.assertTrue(by['ブック2']['code'].startswith('// 計画の集約\nlet'),by['ブック2']);self.assertEqual((by['ブック1']['output_query'],by['ブック2']['output_query']),('','計画の集約'))

 def test_import_with_reasons(self):
  """読めない物は、何も書かずに理由を返す。名前が重なる物・場所つきの名前・引用符つきの接続名も読む（旧 Python は落ちるか、名前を取れなかった）。"""
  self.seeded('obase');self.twin('obase','opy','ors')
  before=dump(self.paths('ors')[0]);pk=package(PAIRS)
  bad=[raw(b'PK\x03\x04','a.xlsx'),raw(b'PK','a.xlsx'),raw(workbook(PAIRS,extra={'customXml/item2.xml':f'<DataMashup xmlns="{DM}">あ</DataMashup>'}),'b.xlsx'),
       raw(workbook(PAIRS,extra={'customXml/item2.xml':f'<DataMashup xmlns="{DM}">{base64.b64encode(pk[:60]).decode()}</DataMashup>'}),'c.xlsx'),
       raw(odc(PAIRS,'x',mash='<Mashup'),'d.odc'),imp('<html x-ms-odc>\n<body>x</body>'),imp('let a = 1 in a // Microsoft.Mashup'),
       imp('{bad'),imp(json.dumps({'kind':KIND,'queries':'abc'})),imp(json.dumps({'kind':KIND,'queries':[1]})),imp('[a = 1]',q='?filename=記録.pq')]
  rs=self.rust_q('ors',bad);why=[json.loads(x['body'])['error'] for x in rs]
  self.assertEqual([x['status'] for x in rs],[400]*len(bad),why)
  for w,want in zip(why,['開けません','開けません','式の入れ物を読めません','式の入れ物を読めません','式の入れ物を読めません','Power Query の式が入っていません','Power Query の式が入っていません',
                         'JSONとして読めません: 1行2文字目','並びになっていません','1件目: 登録の形になっていません','JSONとして読めません']):self.assertIn(want,w)
  self.assertEqual(dump(self.paths('ors')[0]),before,'断ったときは何も書かない')
  good=[imp(json.dumps({'kind':KIND,'queries':[q(name='重なる'),q(name='重なる',code='2')]},ensure_ascii=False)),imp(json.dumps({'kind':KIND,'queries':[q(name='大きい数',code='let a = 12345678901234567890 in a')]},ensure_ascii=False)),
        imp('let a = 1 in a',q='?filename=a/%E5%BC%8F1.pq'),imp('let a = 1 in a',q='?filename=C:%5Cx%5C%E5%BC%8F2.pq'),imp('let a = 1 in a',q='?filename=.'),
        raw(odc(PAIRS,'&quot;計画の集約&quot;'),'q.odc'),{'method':'GET','path':'/api/m-queries'}]
  rs=self.rust_q('ors',good);self.assertEqual([x['status'] for x in rs],[200]*len(good),[x['body'][:200] for x in rs]);b=[json.loads(x['body']) for x in rs]
  self.assertEqual((b[0]['added'],b[0]['replaced']),(['重なる'],['重なる']))
  self.assertEqual([x['added']+x['replaced'] for x in b[1:6]],[['大きい数'],['式1'],['式2'],['クエリ'],['計画の集約']])
  items={x['name']:x for x in b[-1]['items']};self.assertEqual((items['重なる']['code'],items['計画の集約']['main']),('2','計画の集約'))
  for body in ('[1]','{bad','"x"'):self.assertNotEqual(self.rust_q('ors',[post('/api/m-queries',body)])[0]['status'],200,body)


if __name__=='__main__':
 unittest.main()
