"""「フォルダーから作る」の式の組み立て（POST /api/m-query/build）が、Python（navi_mrun.build_folder_query・navi_web）と
Rust（desktop/core の folderquery.rs）で同じ結果になるか（2.79.0）。

同じ問い合わせを Python（Flask の試験用の窓口）と Rust の答え口へ送り、答えの JSON を比べる。式は一字ずつ同じでなければならない。
フォルダー・シート・絞り込みの文字には、引用符・区切り・全角・空白・長い文字を入れ、旗は JSON の false と、false に似た値（0・null・"false"・空）を入れる。
実行: python -m unittest tests.test_rust_mfolder -v
"""
import itertools,json,os,re,sys,unittest
from pathlib import Path

sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import test_rust_save,test_rust_writes  # noqa: E402
from test_rust_writes import ASK,NOW,post  # noqa: E402
import test_rust_mxlsx as xl  # noqa: E402

BUILD='/api/m-query/build'
FOLDERS=['C:\\data\\受注','C:\\data\\受注\\','//server/share/月次/','D:/x y/','\\\\srv\\share\\a"b','C:\\a\'b','  C:\\前後  ','相対/パス','日本語　全角','x'*500]
SHEETS=['','Sheet1','受注"一覧"','  ','月 次','x'*100]
PATTERNS=['','202','~$','a"b','受注_','  ']
FLAGS=[True,False,0,None,'false','',1,'x']


def one_slash(stdin):
 """鍵だけ: 本文の区切りの続きを / 1 つにそろえる（場所の末尾や 2 つ続けた区切りが、Windows では \\\\ になり、Linux の写しの鍵と形が違うため）。"""
 return json.dumps([dict(q,body=re.sub(r'[\\/]+','/',q.get('body',''))) for q in json.loads(stdin)],ensure_ascii=False)


class MFolderParityTest(unittest.TestCase):
 gold_stdin=staticmethod(one_slash)
 gold_dirs=('mfolderq',)   # 調べるフォルダーの中身も、Python の答えを決める頼み
 gold_py=True   # 段 9l: 材料の設定の写し・Python の答えを、写し取った答えで比べる（tests/materials.py）
 setUpClass=classmethod(test_rust_save.SaveParityTest.setUpClass.__func__)
 tearDownClass=classmethod(test_rust_save.SaveParityTest.tearDownClass.__func__)
 env,paths,py,rust,twin=(getattr(test_rust_save.SaveParityTest,k) for k in ('env','paths','py','rust','twin'))
 exe=property(lambda self:test_rust_save.SaveParityTest.exe)
 make=test_rust_writes.WritesParityTest.make
 rust_q=test_rust_writes.WritesParityTest.rust_q

 def both(self,tag,reqs):
  self.make(tag);self.twin(tag,tag+'py',tag+'rs')
  py=self.py(ASK,tag+'py',json.dumps(reqs,ensure_ascii=False),NOW)
  rs=self.rust_q(tag+'rs',reqs)
  for r,p,x in zip(reqs,py,rs):
   what=f'{r["path"]} {r.get("body","")[:200]}'
   self.assertNotEqual(x['status'],0,f'Rust が答えなかった: {what}')
   self.assertEqual((x['status'],json.loads(x['body'])),(p['status'],json.loads(p['body'])),what)
  return py

 def lenient(self,tag,reqs):
  """Rust が答えた物だけを Python と比べる（Python と同じと言い切れない物は、Rust が Pass して Python へ回る）。答えた数を返す。"""
  self.make(tag);self.twin(tag,tag+'py',tag+'rs')
  py=self.py(ASK,tag+'py',json.dumps(reqs,ensure_ascii=False),NOW)
  rs=self.rust_q(tag+'rs',reqs);used=0
  for r,p,x in zip(reqs,py,rs):
   if x['status']==0:continue
   a,b=(json.loads(v['body']) for v in (p,x))
   # 読めないブックの理由の文は、読む道具（openpyxl・calamine）で違う。どのブックが読めないかを比べる
   for v in (a,b):
    if isinstance(v,dict) and v.get('unreadable'):v['unreadable']=[t.split('（')[0].split(':')[0].strip() for t in v['unreadable']]
   self.assertEqual((x['status'],b),(p['status'],a),f'{r["path"]} {r.get("body","")[:300]}');used+=1
  return used,py,rs

 def test_build(self):
  reqs=[post(BUILD,{'folder':f,'sheet':s,'pattern':p}) for f in FOLDERS for s in SHEETS[:3] for p in PATTERNS[:3]]
  reqs+=[post(BUILD,{'folder':'C:\\d','sheet':s,'pattern':p,'header':h,'file_column':c,'subfolders':u})
         for s,p in (('',''),('S','x')) for h,c,u in itertools.product((True,False,0,None),(True,False,'false'),(True,False,''))]
  reqs+=[post(BUILD,{'folder':'C:\\d','header':a,'file_column':b,'subfolders':c}) for a in FLAGS for b in FLAGS[:4] for c in FLAGS[:3]]
  reqs+=[post(BUILD,{'folder':f,'subfolders':False}) for f in FOLDERS]                          # 直下のファイル（末尾の区切りの有無）
  reqs+=[post(BUILD,{'folder':'C:\\d'}),post(BUILD,{'folder':'C:\\d','sheet':'S'}),post(BUILD,{'folder':'C:\\d','pattern':PATTERNS[-1]})]
  reqs+=[post(BUILD,{'folder':'C:\\d','sheet':s,'pattern':PATTERNS[3]}) for s in SHEETS]
  reqs+=[post(BUILD,{'folder':v}) for v in (5,['C:\\d'],{'a':1},True,3.5,' \t ')]
  reqs+=[post(BUILD,{'folder':'C:\\d','sheet':v,'pattern':v}) for v in (5,['x'],None,False,{'a':1})]
  reqs+=[post(BUILD,{}),post(BUILD,'null'),post(BUILD,{'folder':''}),post(BUILD,{'sheet':'S'}),post(BUILD,{'folder':'C:\\d'},type='text/plain')]
  py=self.both('mb',reqs)
  st=[p['status'] for p in py]
  self.assertGreater(st.count(200),250);self.assertGreaterEqual(st.count(400),5)
  codes={json.loads(p['body'])['code'] for p in py if p['status']==200}
  self.assertGreater(len(codes),100,'式が場合ごとに違うこと')

 def tree(self):
  """フォルダーの中の Excel を調べる試験の木（一時のフォルダーに作る）。"""
  tmp=self.t/f'mfolderq{self._testMethodName}';tmp.mkdir()
  def book(p,sheets,**kw):
   p.parent.mkdir(parents=True,exist_ok=True)
   xl.raw_book(p,{n:xl.sheet_xml([(1,[xl.cell('A1',1)])],dim='A1:A1') for n in sheets},package=True,**kw)
  main=tmp/'main'
  book(main/'a.xlsx',['売上','マスタ']);book(main/'B.xlsm',['売上','集計']);book(main/'sub'/'c.xlsx',['月次','売上']);book(main/'~$tmp.xlsx',['隠']);book(main/'D.XLSX',['大文字'])
  book(main/'.hidden'/'e.xlsx',['隠しの中']);book(main/'Sub2'/'x'/'deep.xlsx',['深い']);book(main/'f.xlsx',['f1']);book(main/'g.xlsx',['g1']);book(main/'h.xlsx',['h1'])
  (main/'notes.txt').write_text('x');(main/'old.xls').write_text('x');(main/'bad.xlsx').write_text('not a zip');(main/'empty.xlsx').write_bytes(b'')
  (main/'日本語.xlsx').parent.mkdir(exist_ok=True);book(main/'日本語.xlsx',['日本語のシート'])
  small=tmp/'small';book(small/'only.xlsx',['S1','S2']);book(small/'hid.xlsx',['H1','H2'],states={'H2':'hidden'})
  clean=tmp/'clean'
  for rel,sh in (('a.xlsx',['売上','マスタ']),('B.xlsm',['売上','集計']),('sub/c.xlsx',['月次','売上']),('~$tmp.xlsx',['隠']),('D.XLSX',['大文字']),('.hidden/e.xlsx',['隠しの中']),('Sub2/x/deep.xlsx',['深い']),('f.xlsx',['f1']),('g.xlsx',['g1']),('日本語.xlsx',['日本語のシート'])):book(clean/rel,sh)
  (clean/'notes.txt').write_text('x');(clean/'old.xls').write_text('x');(clean/'empty').mkdir()
  try:os.symlink(clean/'sub',clean/'link_dir',target_is_directory=True);os.symlink(clean/'a.xlsx',clean/'link_a.xlsx')
  except (OSError,NotImplementedError):pass
  many=tmp/'many'
  for i in range(205):book(many/f'f{i:03d}.xlsx',[f'S{i}'])
  big=tmp/'big';big.mkdir()
  for i in range(520):(big/f'f{i:03d}.txt').write_text('')
  (tmp/'none').mkdir();(tmp/'bad').mkdir();(tmp/'bad'/'zzz.xlsx').write_text('not a zip')
  try:os.symlink(main/'sub',main/'link_dir',target_is_directory=True);os.symlink(main/'a.xlsx',main/'link_a.xlsx')
  except (OSError,NotImplementedError):pass
  return tmp

 def test_folder(self):
  tmp=self.tree();F='/api/m-query/folder'
  dirs=[tmp/'main',tmp/'small',tmp/'clean',tmp/'many',tmp/'clean'/'sub',tmp/'clean'/'empty',tmp/'none',tmp/'bad',tmp/'nowhere',tmp/'main'/'sub',tmp/'main'/'notes.txt']
  reqs=[post(F,{'folder':str(d)}) for d in dirs]
  reqs+=[post(F,{'folder':'  '+str(tmp/'small')+'  '}),post(F,{'folder':str(tmp/'small')+os.sep}),post(F,{'folder':str(tmp/'small')+os.sep+os.sep}),post(F,{'folder':str(tmp/'small'/'..'/'small')}),post(F,{'folder':str(tmp/'small'/'.')}),
         post(F,{'folder':''}),post(F,{'folder':'   '}),post(F,{}),post(F,'null'),post(F,{'folder':None})]    # 相対の場所は、窓口ごとの置き場の中で読まれる（Python・Rust の置き場が別なので、ここでは比べない）
  used,py,rs=self.lenient('mfo',reqs)
  by=[json.loads(p['body']) for p in py]
  self.assertTrue(by[0]['ok'] and by[0]['total']>=9,by[0])
  self.assertEqual(by[1]['sheets'],['H1','H2','S1','S2']);self.assertEqual((by[3]['total'],len(by[3]['files']),by[3]['sheets']),(205,200,[f'S{i}' for i in range(5)]))
  self.assertTrue(by[2]['ok'] and by[2]['total']>=8,by[2]);self.assertEqual(used,len(reqs))
  # 読めないブックがあっても、残りは数えて答える（main の bad.xlsx、bad の zzz.xlsx。empty.xlsx は調べるブックの数に入らない）
  rb=[json.loads(x['body']) for x in rs]
  self.assertEqual([len(rb[i].get('unreadable',[])) for i in (0,2,7)],[1,0,1]);self.assertIn('bad.xlsx',str(rb[0]['unreadable']))

 def test_samples(self):
  tmp=self.tree();S='/api/m-query/samples';d=str(tmp/'main').replace('"','""');sm=str(tmp/'small').replace('"','""')
  q1=f'let\n    ソース = Folder.Files("{d}"),\n    フィルター = Table.SelectRows(ソース, each [Extension] = ".xlsx"),\n    サンプル = フィルター{{0}}[Content]\nin\n    サンプル'
  q2=f'let\n    ソース = Folder.Files("{sm}"),\n    #"フィルター ファイル" = Table.SelectRows(ソース, each [Extension] = ".xlsx"),\n    サンプル = #"フィルター ファイル"{{ 1 }} [ Content ]\nin\n    サンプル'
  q3='// サンプル ファイル\n'+q1+'\n// 他\n1 + 1'
  q4='// 他\nlet a = 1 in a\n// サンプル ファイル\n'+q2
  q5=q1.replace('サンプル = フィルター{0}[Content]','サンプル = ソース{0}[Content]')
  q6=q1.replace('フィルター{0}[Content]','フィルター{0}[Name]')
  q7=q1.replace('フィルター{0}[Content]','フィルター{99}[Content]')
  q8=q1.replace('フィルター{0}[Content]','フィルター{0}[Content]\n')
  q9=q1.replace('\n','\r\n')
  q10=f'let\n    ソース = Folder.Files("{d}"),\n    サンプル = ソース{{0}}[Content]\nin\n    サンプル'
  q11=f'let a = Folder.Files("{d}"), b = a{{0}}[Content] in b'
  q12=f'let\n    ソース = Folder.Files("{d}"),\n    サンプル = ソース{{0}}[Content],\n    x = サンプル\nin\n    x'
  q13=f'let\n    #"x y" = Folder.Files("{d}"),\n    サンプル = #"x y"{{0}}[Content]\nin\n    サンプル'
  q14=f'let\n    ソース = Table.FromRows({{{{1}}}},{{"Content"}}),\n    サンプル = ソース{{0}}[Content]\nin\n    サンプル'
  q15=f'let\n    ソース = Folder.Contents("{d}"),\n    サンプル = ソース{{0}}[Content]\nin\n    サンプル'
  q16=f'let\n    ソース = Folder.Files("{tmp/"nowhere"}"),\n    サンプル = ソース{{0}}[Content]\nin\n    サンプル'
  q17='let\n    サンプル = サンプル{0}[Content]\nin\n    サンプル'
  q18=f'let\n    #"a""b" = Folder.Files("{d}"),\n    サンプル = #"a""b"{{0}}[Content]\nin\n    サンプル'
  bg=str(tmp/'big').replace('"','""')
  q19=f'let\n    ソース = Folder.Files("{bg}"),\n    サンプル = ソース{{0}}[Content]\nin\n    サンプル'
  q20='// 他\nlet a = 1 in a\n// Sample File\n'+q2
  q21='// サンプル ファイル2\n'+q2+'\n// Sample File\n'+q1
  q22='// 通常\n'+q2+'\n// Sample File\n'+q1
  codes=[q22,q17,q18,q19,q20,q21,q1,q2,q3,q4,q5,q6,q7,q8,q9,q10,q11,q12,q13,q14,q15,q16,'','1','let a =','let a = 1 in a','x{0}[Content]']
  reqs=[post(S,{'code':c}) for c in codes]
  reqs+=[post(S,{'code':q3,'query':'他'}),post(S,{'code':q3,'query':'サンプル ファイル'}),post(S,{'code':q4,'query':'nope'}),post(S,{'code':q4,'name':'メイン'}),post(S,{'code':q1,'name':''}),
         post(S,{'code':q1,'query':''}),post(S,{'code':q1,'query':None}),post(S,{'code':5}),post(S,{}),post(S,'null'),post(S,{'code':q1,'query':['a']}),post(S,{'code':q1,'query':0})]
  used,py,rs=self.lenient('msa',reqs)
  by=[json.loads(p['body']) for p in py]
  self.assertTrue(by[6]['ok'] and by[6]['files'],by[6]);self.assertTrue(by[7]['ok']);self.assertEqual((by[3]['total'],len(by[3]['files'])),(520,500));self.assertEqual(by[2]['base'],'a"b');self.assertEqual(by[4]['query'],'Sample File');self.assertEqual(by[0]['query'],'Sample File')
  self.assertGreaterEqual(sum(1 for b in by if b.get('ok')),8);self.assertGreater(used,len(reqs)*0.7,f'{used}/{len(reqs)}')
  self.assertNotEqual(rs[6]['status'],0);self.assertNotEqual(rs[7]['status'],0)

 def test_python_only_cases(self):
  reqs=[post(BUILD,'{bad')]
  self.make('mo');self.twin('mo','mopy','mors')
  self.assertEqual([x['status'] for x in self.rust_q('mors',reqs)],[0]*len(reqs))


if __name__=='__main__':
 unittest.main()
