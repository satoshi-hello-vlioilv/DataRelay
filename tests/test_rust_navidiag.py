"""Navigator API の診断のうち、DLL を読み込まない 4 つのルート（desktop/core/src/navidiag.rs・段 N2a-2）が、
Python（lib/navi_web.py）と同じ結果になるか。

比べるルート: GET /api/navigator-api/requirement・POST /api/navigator-api/search-roots・POST /api/navigator-api/scan・POST /api/navigator-api/select
tests/test_rust_save.py と同じく、同じ設定の写しを 2 つ用意し（片方を Python、片方を Rust が受け持つ）、同じ問い合わせを同じ順で流して、
答えと、写しの中身（設定）を比べる。DLL を置いた木は、両方が同じ物を読む（読むだけ。select は DLL の道を設定へ書く）。
Python でしか同じに決められない本文（並びでない roots・巨大な数・辞書でない本文）は、Rust は書かずに Python へ回すことも確かめる。
実行: python -m unittest tests.test_rust_navidiag -v
"""
import json,os,sys,unittest
from pathlib import Path

sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import test_rust_save  # noqa: E402
import test_rust_writes as W  # noqa: E402
from test_rust_config import MAKE,full_cfg  # noqa: E402
import materials  # noqa: E402
import test_rust_naviscan as NS  # noqa: E402

post,NOW,ASK,dump,Masker=W.post,W.NOW,W.ASK,W.dump,W.Masker


def get(path):return {'method':'GET','path':path,'body':''}


def checkout_times(v):
 """リポジトリの中の DLL（config/NAVIAP の実物。Windows だけが見つける）の更新時刻は、取り出した時刻で、写した PC と違う。印にする。"""
 if isinstance(v,dict):
  if 'modified' in v and str(v.get('path','')).lower().startswith(str(NS.ROOT).lower()+os.sep):v['modified']='<取り出した時刻>'
  for x in v.values():checkout_times(x)
 elif isinstance(v,list):
  for x in v:checkout_times(x)
 return v


class NaviDiagParityTest(unittest.TestCase):
 gold_py=True   # 段 9f: 材料の設定の写し・Python の答え・Python が動いたあとの写しを、写し取った物から置く（tests/materials.py）
 def gold_calm(self,out):
  """写すとき、Python が測った時間（elapsed）を 0 にする（試験の比べでも elapsed は見ない）。"""
  def fn(b):
   checkout_times(b)
   if isinstance(b,dict) and 'elapsed' in b:b['elapsed']=0
  return materials.calm_bodies(out,fn)

 setUpClass=classmethod(test_rust_save.SaveParityTest.setUpClass.__func__)
 tearDownClass=classmethod(test_rust_save.SaveParityTest.tearDownClass.__func__)
 env,paths,py,rust,twin=(getattr(test_rust_save.SaveParityTest,k) for k in ('env','paths','py','rust','twin'))

 def make(self,name):
  self.py(MAKE,name,json.dumps({'cfg':full_cfg(''),'sql':[]},ensure_ascii=False))

 def mask(self,v,name,side):
  """環境ごとの置き場（<name>py・<name>rs）を印に置き換える。道は JSON の中で \\ が 2 重になる。"""
  text=json.dumps(v,ensure_ascii=False)
  for form in {str(self.t/(name+side)),str((self.t/(name+side)).resolve())}:text=text.replace(form.replace('\\','\\\\'),'<E>')
  return json.loads(text)

 def run_both(self,reqs,name):
  self.make(name);self.twin(name,name+'py',name+'rs')
  py=self.py(ASK,name+'py',json.dumps(reqs,ensure_ascii=False),NOW);rs=self.rust(name+'rs',reqs)
  return py,rs

 def settings(self,name):
  d=dump(self.paths(name)[0]);return [x for x in d['app_settings'] if x['key'].startswith('navigator_api')]

 def test_routes_match_python(self):
  t=self.t/'dlls';t.mkdir();NS.NaviScanTest().tree(t)
  A,B=str(t/'A'),str(t/'B');good=str(t/'A'/'dllVC14x64'/'SymNaviA.dll');d32=str(t/'A'/'dllVC14'/'SymNaviA.dll');broken=str(t/'A'/'other'/'SymNaviA.dll')
  reqs=[get('/api/navigator-api/requirement'),
        post('/api/navigator-api/search-roots',{'roots':[A,B,' '+B+' ','',None,0],'depth':'4'}),
        get('/api/navigator-api/requirement'),
        post('/api/navigator-api/search-roots',{}),
        post('/api/navigator-api/search-roots',{'roots':[A],'depth':99}),post('/api/navigator-api/search-roots',{'roots':[A],'depth':0}),
        post('/api/navigator-api/search-roots',{'roots':[A],'depth':'x'}),post('/api/navigator-api/search-roots',{'roots':[A],'depth':2.9}),
        post('/api/navigator-api/search-roots',{'roots':[A+'/.',A+'//',B],'depth':True}),
        post('/api/navigator-api/search-roots','null'),post('/api/navigator-api/search-roots',{'roots':[B]},type='text/plain'),
        post('/api/navigator-api/scan',{'roots':[A,B,str(t/'nowhere')],'depth':2}),post('/api/navigator-api/scan',{}),
        post('/api/navigator-api/scan',{'depth':1}),post('/api/navigator-api/scan',{'depth':'abc'}),post('/api/navigator-api/scan',{'roots':[A],'depth':0}),
        post('/api/navigator-api/scan',{'roots':[' ',''],'depth':9}),post('/api/navigator-api/scan',{'roots':[A+'/./',A]}),
        post('/api/navigator-api/select',{'path':good}),get('/api/navigator-api/requirement'),
        post('/api/navigator-api/select',{'path':str(t/'A'/'dllVC14x64')}),post('/api/navigator-api/select',{'path':d32}),
        post('/api/navigator-api/select',{'path':broken}),post('/api/navigator-api/select',{'path':''}),post('/api/navigator-api/select',{}),
        post('/api/navigator-api/select',{'path':str(t/'missing'/'SymNaviA.dll')}),post('/api/navigator-api/select',{'path':'  '+good+'  '}),
        post('/api/navigator-api/select',{'path':'SymNaviA.dll'}),post('/api/navigator-api/select',{'path':0})]
  py,rs=self.run_both(reqs,'nd')
  def norm(x,side):
   b=checkout_times(json.loads(x['body']))
   if isinstance(b,dict):b.pop('elapsed',None)
   return self.mask((x['status'],b),'nd',side)
  for q,p,x in zip(reqs,py,rs):
   what=f'{q["method"]} {q["path"]} {q.get("body","")[:100]}'
   self.assertNotEqual(x['status'],0,f'Rust が答えなかった: {what}')
   self.assertEqual(norm(x,'rs'),norm(p,'py'),what)
  self.assertEqual(self.mask(self.settings('ndrs'),'nd','rs'),self.mask(self.settings('ndpy'),'nd','py'),'写しの設定が違う')
  r=[self.mask(json.loads(x['body']),'nd','py') for x in py]
  # 見本が中身を持っていること（空どうしを比べて合格にしない）
  self.assertEqual(r[0]['depth'],3);self.assertEqual(r[2]['depth'],4);self.assertEqual(r[2]['search_roots'],[A,B],'空・重なり・数でない値は数えない')
  self.assertEqual(r[3]['roots'],['C:\\NAVIAP','.\\Config\\NAVIAP','.\\NAVIAP'],'空にすると既定の範囲');self.assertEqual((r[4]['depth'],r[5]['depth'],r[6]['depth'],r[7]['depth'],r[8]['depth']),(6,3,3,2,1))
  self.assertEqual(r[8]['resolved'],[A,B],'同じ道の書き方違いはまとめる')
  self.assertEqual(len(r[11]['found']),8,'A（深さ 2 まで 6 件）と B（2 件）');self.assertTrue(r[11]['recommended'].endswith('SymNaviA.dll'));self.assertEqual([x['exists'] for x in r[11]['roots']],[True,True,False])
  self.assertEqual(len(r[12]['roots']),3,'roots を省くと保存した範囲を探す（text/plain の本文は空と同じなので、既定の 3 か所へ戻っている。見つかる物は環境で違う: CI の作業フォルダーには実物の config/NAVIAP がある）')
  self.assertEqual((r[18]['ok'],r[18]['dll_bits'],r[18]['match'],r[18]['warning']),(True,64,True,''));self.assertEqual(r[19]['configured'],good,'選んだ DLL が設定に残る')
  self.assertEqual(r[20]['path'],good,'フォルダーを選ぶと、その中の SymNaviA.dll')
  self.assertEqual((r[21]['dll_bits'],r[21]['match']),(32,False));self.assertIn('32bit',r[21]['warning'])
  self.assertEqual((r[22]['dll_bits'],r[22]['match']),(None,False));self.assertIn('不明',r[22]['warning'])
  self.assertEqual((r[23]['ok'],py[23]['status']),(False,400));self.assertIn('指定されたファイルがありません',r[25]['error'])

 def test_python_only_bodies(self):
  """Python でしか同じに決められない本文は、Rust は書かずに Python へ回す。"""
  self.make('np');self.twin('np','npy','nrs')
  before=self.settings('nrs')
  reqs=[post('/api/navigator-api/search-roots',{'roots':'abc'}),post('/api/navigator-api/search-roots',{'roots':{'a':1}}),
        post('/api/navigator-api/search-roots',{'roots':[['x']]}),post('/api/navigator-api/search-roots',{'depth':10**30}),
        post('/api/navigator-api/scan',{'roots':'abc'}),
        post('/api/navigator-api/select',{'path':['x']}),post('/api/navigator-api/select',{'path':{'a':1}})]
  self.assertEqual([x['status'] for x in self.rust('nrs',reqs)],[0]*len(reqs))
  self.assertEqual(self.settings('nrs'),before,'回したときは何も書かない')


if __name__=='__main__':
 unittest.main()
