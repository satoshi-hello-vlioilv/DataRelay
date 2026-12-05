"""「フォルダーから作る」の式の組み立て（POST /api/m-query/build）が、Python（navi_mrun.build_folder_query・navi_web）と
Rust（desktop/core の folderquery.rs）で同じ結果になるか（2.79.0）。

同じ問い合わせを Python（Flask の試験用の窓口）と Rust の答え口へ送り、答えの JSON を比べる。式は一字ずつ同じでなければならない。
フォルダー・シート・絞り込みの文字には、引用符・区切り・全角・空白・長い文字を入れ、旗は JSON の false と、false に似た値（0・null・"false"・空）を入れる。
実行: python -m unittest tests.test_rust_mfolder -v
"""
import itertools,json,os,sys,unittest

sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import test_rust_save,test_rust_writes  # noqa: E402
from test_rust_writes import ASK,NOW,post  # noqa: E402

BUILD='/api/m-query/build'
FOLDERS=['C:\\data\\受注','C:\\data\\受注\\','//server/share/月次/','D:/x y/','\\\\srv\\share\\a"b','C:\\a\'b','  C:\\前後  ','相対/パス','日本語　全角','x'*500]
SHEETS=['','Sheet1','受注"一覧"','  ','月 次','x'*100]
PATTERNS=['','202','~$','a"b','受注_','  ']
FLAGS=[True,False,0,None,'false','',1,'x']


class MFolderParityTest(unittest.TestCase):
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

 def test_python_only_cases(self):
  reqs=[post(BUILD,'[1]'),post(BUILD,'{bad'),post(BUILD,'"x"')]
  self.make('mo');self.twin('mo','mopy','mors')
  self.assertEqual([x['status'] for x in self.rust_q('mors',reqs)],[0]*len(reqs))


if __name__=='__main__':
 unittest.main()
