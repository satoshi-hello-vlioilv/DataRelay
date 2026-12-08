"""配る版を決める・置いた版を消す 2 ルート（POST /api/release/set・remove-version。desktop/core/src/releaseset.rs・段 R7）が、
Python（lib/navi_web.py・lib/navi_release.py）と同じ結果になるか。

試験ごとに小さなアプリの場所と配布の置き場（版を数個置いてある）を作り、同じ問い合わせを Python と Rust に流す。
比べるのは、答えと、置き場に残った物（release.json・入口の exe・新しい PC へ渡す設定・versions）。
Python は「配る版を読み直す」（fleet への名乗り・控えの update.json）も同じ問い合わせの中でするが、Rust はそれを中身（Python）へ頼む作りなので、
その 2 つ（fleet\\ の自分の名乗り・config\\update.json）は比べない。
実行: python -m unittest tests.test_rust_releaseset -v
"""
import json,os,re,sys,time,unittest
from pathlib import Path

sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import test_rust_releasepub as P  # noqa: E402

post,get=P.post,P.get


class ReleaseSetParityTest(P.ReleasePubParityTest):
 test_inspect=test_odd_inputs_go_to_python=test_publish_and_progress=test_progress_when_nothing_was_placed_here=None

 def mask(self,v,name,side):
  text=json.dumps(super().mask(v,name,side),ensure_ascii=False)
  return json.loads(re.sub(r'"setAt": "[0-9: -]+"','"setAt": "<時刻>"',text))

 def tree(self,place):
  out={}
  place=Path(place)
  for f in sorted(place.rglob('*')):
   rel=f.relative_to(place).as_posix()
   if rel.startswith('config/') or rel=='config' or (rel.startswith('fleet/') and rel.endswith('-tester.json')):continue
   if f.is_dir():out[rel+'/']=None
   elif f.name=='release.json':
    m=json.loads(f.read_text(encoding='utf-8'));m['setAt']='<時刻>';m['setBy']='<人>';out[rel]=m
   else:out[rel]=f.read_bytes().hex()[:60]
  return out

 @staticmethod
 def pre_for(extra=None):
  def pre(place):
   for v,exe in (('1.0.0','one'),('2.0.0','two'),('3.0.0',None)):
    d=place/'versions'/v;d.mkdir(parents=True)
    (d/'manifest.json').write_text(json.dumps({'version':v,'placedAt':'x','placedBy':'y','source':'z.zip','files':[],'bytes':0}),encoding='utf-8')
    if exe:(d/'DataRelay.exe').write_text(exe,encoding='utf-8')
   (place/'versions'/'6.0.0').mkdir();(place/'versions'/'6.0.0'/'manifest.json').write_text('{"version":"7.0.0"}',encoding='utf-8')   # 名前と合わない目録の物も数えない
   (place/'versions'/'4.0.0').mkdir();(place/'versions'/'.5.0.0.del').mkdir()   # manifest の無い物・隠れた物は数えない
   fl=place/'fleet';fl.mkdir()
   now=int(time.time())
   for name,pc,ver,age in (('a','PC-A','1.0.0',100),('b','PC-B','1.0.0',5),('c','PC-C','2.0.0',50),('d','PC-D','1.0.0',1000)):
    (fl/(name+'.json')).write_text(json.dumps({'pc':pc,'user':'u','version':ver,'epoch':now-age,'at':'x','place':'p'}),encoding='utf-8')
   (fl/'junk.json').write_text('[1]',encoding='utf-8');(fl/'nover.json').write_text('{"pc":"X","epoch":"odd"}',encoding='utf-8')   # 版の無い名乗りは、epoch が変でも読み飛ばす
   if extra:extra(place)
  return pre

 def test_set(self):
  reqs=[post('/api/release/set',{'version':'../x'}),post('/api/release/set',{'version':'9.9.9'}),post('/api/release/set',{}),post('/api/release/set',{'version':' 4.0.0 '}),post('/api/release/set',{'version':'6.0.0'}),
        post('/api/release/set',{'version':'1.0.0'}),post('/api/release/set',{'version':'2.0.0'}),post('/api/release/set',{'version':'2.0.0'}),
        post('/api/release/set',{'version':'3.0.0'}),post('/api/release/set',{'version':'1.0.0'})]
  r,tree=self.go('rs',reqs,pre=self.pre_for())
  self.assertEqual([x.get('error','')[:7] for x in r[:5]],['版の字が正しく','版 9.9.9','版の字が正しく','版 4.0.0','版 6.0.0'])
  self.assertEqual((r[5]['ok'],r[5]['previous'],r[5]['notes']),(True,'',[]))
  self.assertEqual((r[6]['previous'],r[7]['previous'],r[9]['previous']),('1.0.0','2.0.0','3.0.0'))
  self.assertEqual(len(r[8]['notes']),1,'入口の exe が無い版は、入口を置けなかった知らせが付く（配る版は決まる）');self.assertIn('配る入口',r[8]['notes'][0])
  self.assertEqual(tree['DataRelay.exe'],'6f6e65','最後に配った 1.0.0 の入口（3.0.0 には exe が無く、前の入口のまま）');self.assertEqual(tree['install.json'],'7b7d')

 def test_set_odd_inputs_go_to_python(self):
  (self.t/'rso').mkdir();app,place=self.app_tree('rso');self.py_make('rso');self.pre_for()(place)
  reqs=[post('/api/release/set','[1]'),post('/api/release/set',{'version':['1.0.0']}),post('/api/release/remove-version','[1]'),post('/api/release/remove-version',{'version':{'a':1}})]
  out=self.rust('rso',reqs,app)
  self.assertEqual([x['status'] for x in out],[0]*len(reqs))
  self.assertFalse((place/'release.json').exists(),'置き場にも触らない')

 def test_remove_version(self):
  reqs=[post('/api/release/remove-version',{'version':'../x'}),post('/api/release/remove-version',{}),post('/api/release/remove-version',{'version':'8.0.0'}),
        post('/api/release/set',{'version':'2.0.0'}),post('/api/release/remove-version',{'version':'2.0.0'}),
        post('/api/release/remove-version',{'version':'1.0.0'}),post('/api/release/remove-version',{'version':'1.0.0'}),
        post('/api/release/remove-version',{'version':'3.0.0'}),post('/api/release/remove-version',{'version':' 4.0.0 '})]
  r,tree=self.go('rr',reqs,pre=self.pre_for())
  self.assertEqual(r[5]['pcs'],['PC-B','PC-A','PC-D'],'この版で動いている PC を、名乗りの新しい順で返す')
  self.assertIn('いま配っている版',r[4]['error']);self.assertEqual(r[7]['pcs'],[])
  self.assertNotIn('versions/1.0.0/',tree);self.assertNotIn('versions/3.0.0/',tree);self.assertNotIn('versions/4.0.0/',tree);self.assertIn('versions/2.0.0/',tree)

 def test_remove_with_odd_fleet_goes_to_python(self):
  (self.t/'rrf').mkdir();app,place=self.app_tree('rrf');self.py_make('rrf')
  def extra(p):(p/'fleet'/'odd.json').write_text(json.dumps({'pc':'Z','version':'1.0.0','epoch':'12'}),encoding='utf-8')
  self.pre_for(extra)(place)
  out=self.rust('rrf',[post('/api/release/remove-version',{'version':'1.0.0'})],app)
  self.assertEqual(out[0]['status'],0);self.assertTrue((place/'versions'/'1.0.0').is_dir(),'消さずに回す')


if __name__=='__main__':
 unittest.main()
