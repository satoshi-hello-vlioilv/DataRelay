"""Python を外す準備の 3 本（desktop/core/src/instance.rs・cleanup.rs・releaseset.rs の保存）が、Python と同じ答えになるか。

- GET /api/instance … 名乗りの鍵と値（instance_id・pid は起きるたびに変わるので値は比べず、形と「起きるたびに変わる・同じ中身の間は同じ」を見る）
- POST /api/app-cleanup … 終わる前の後始末。止める物が無い中身での答え（{ok, still_running}）と、待つ秒数・出どころの読み方の癖
- POST /api/release/dir の保存（dry でないとき）… 同じ入力で、答え・設定の置き場の値・窓の読む控え（config\\update.json）・その後の置き場の見え方が同じ
中身（Python）が居るあいだは Python が答える（Rust は Pass）。ここは Python が居ない中身（datarelay-core answer）で比べる。
実行: python -m unittest tests.test_rust_exit -v
"""
import json,os,re,sys,unittest
from pathlib import Path

sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import test_rust_releasepub as P  # noqa: E402

post,get=P.post,P.get


class ExitParityTest(P.ReleasePubParityTest):
 test_inspect=test_odd_inputs_go_to_python=test_publish_and_progress=test_progress_when_nothing_was_placed_here=None

 def mask(self,v,name,side):
  v=super().mask(v,name,side)
  if isinstance(v,(list,tuple)) and len(v)==2 and isinstance(v[1],dict):
   b=dict(v[1])
   for k,mark in (('instance_id','<id>'),('pid',0)):
    if k in b:b[k]=mark
   v=(v[0],b)
  return v

 def shared(self):
  s=self.t/'shared'
  for x in ('1.0.0','2.0.0'):(s/'versions'/x).mkdir(parents=True,exist_ok=True)
  return s

 def test_instance(self):
  r,_=self.go('in',[get('/api/instance'),get('/api/instance')])
  self.assertEqual(set(r[0]),{'app','instance_id','display_name','version','build_version','pid','path'})
  self.assertEqual((r[0]['app'],r[0]['display_name']),('DataRelay','DataRelay'))
  self.assertEqual(r[0]['build_version'],r[0]['version']+'-web')

 def test_instance_changes_each_start(self):
  """起きるたびに変わり、同じ中身の間は同じ（窓の自己診断が起こし直しを見分ける物差し）。"""
  app,_=self.app_tree('ins');self.py_make('ins')
  a=self.rust('ins',[get('/api/instance'),get('/api/instance')],app)
  b=self.rust('ins',[get('/api/instance')],app)
  ids=[json.loads(x['body'])['instance_id'] for x in a+b]
  self.assertEqual(ids[0],ids[1],'同じ中身の間は変わらない')
  self.assertNotEqual(ids[0],ids[2],'起こし直すと変わる')
  self.assertRegex(ids[0],r'^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$')
  heads={k.lower():v for k,v in a[0]['headers'].items()} if isinstance(a[0].get('headers'),dict) else {}
  if heads:self.assertEqual(heads.get('cache-control'),'no-store')

 def test_cleanup(self):
  reqs=[post('/api/app-cleanup',{}),post('/api/app-cleanup',{'source':'desktop-close','wait_seconds':0}),
        post('/api/app-cleanup',{'source':'x'*80,'wait_seconds':'abc'}),post('/api/app-cleanup',{'wait_seconds':-5}),
        post('/api/app-cleanup',{'wait_seconds':999,'source':None})]
  r,_=self.go('cl',reqs)
  for x in r:self.assertEqual(x,{'ok':True,'still_running':False})
  # 辞書でない本文は Python が 500 にするので、Rust は答えずに回す
  (self.t/'cx').mkdir();app,_p=self.app_tree('cx');self.py_make('cx')
  self.assertEqual([x['status'] for x in self.rust('cx',[post('/api/app-cleanup','[1]')],app)],[0])

 def test_dir_save(self):
  s=self.shared();t2=self.t/'shared2';(t2/'versions'/'3.0.0').mkdir(parents=True)
  reqs=[post('/api/release/dir',{'value':str(s)}),post('/api/release/dir',{'value':str(s)}),post('/api/release/dir',{'value':str(s/'versions')}),
        get('/api/release/status'),post('/api/release/dir',{'value':str(t2)}),post('/api/release/dir',{'value':str(self.t/'none')}),
        post('/api/release/dir',{'value':'  '+str(s)+'  ','dry':False}),post('/api/release/dir',{'value':''}),post('/api/release/dir',{'value':''}),
        get('/api/release/status')]
  r,_=self.go('sv',reqs)
  self.assertTrue(r[0]['ok'] and r[0]['changed'] and 'settings_revision' in r[0])
  self.assertFalse(r[1]['changed'],'同じ値なら書かない')
  self.assertEqual(r[5]['ok'],False,'届かない置き場は 400')
  self.assertTrue(r[7]['changed'] and r[7]['value']=='','空にすると既定へ戻る')
  self.assertFalse(r[8]['changed'])
  # 窓の読む控え（config\update.json）が、書いた値と同じ形で残る
  mirrors=[(self.t/('sv'+side)/'app'/'config'/'update.json') for side in ('py','rs')]
  texts=[m.read_text(encoding='utf-8') if m.exists() else None for m in mirrors]
  norm=[re.sub(r'sv(py|rs)','<S>',t.replace('\\\\','\\')) if t else t for t in texts]
  self.assertEqual(norm[0],norm[1],f'控えの中身が違う: py={texts[0]!r} rs={texts[1]!r}')

 def test_dir_save_odd_goes_to_python(self):
  s=self.shared()
  reqs=[post('/api/release/dir','[1]'),post('/api/release/dir',{'value':['x']}),post('/api/release/dir',{'value':{'a':1}})]
  (self.t/'sx').mkdir();app,place=self.app_tree('sx');self.py_make('sx')
  out=self.rust('sx',reqs,app)
  self.assertEqual([x['status'] for x in out],[0]*len(reqs),'決められない形は Python へ回す')


if __name__=='__main__':
 unittest.main()
