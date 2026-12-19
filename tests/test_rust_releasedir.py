"""置き場を変える前の確かめ（POST /api/release/dir の dry。desktop/core/src/releaseset.rs・段 R8）が、
Python（lib/navi_web.py の release_dir・lib/navi_release.py の release_root・reachable）と同じ答えになるか。

保存（dry でないとき）は、中身（Python）が居るあいだは Python が答える（Python のメモリにある相対パスの基準 navi_paths.PLACE_ROOT を書き換えるため）。
Python が居ない中身の保存は tests/test_rust_exit.py。ここでは、dry の答え（置き場の根への直し方・直した理由・届くか・既定へ戻したときの置き場・versions の場所）と、
Rust が答えずに Python へ回す形（辞書でない本文・文字でない値）を比べる。
配る版を読み直す状態（Watch。brief・check）は知らせ（add_alert）と一緒に Python のメモリにあるので、Python が答えるまま。
実行: python -m unittest tests.test_rust_releasedir -v
"""
import json,os,sys,unittest
from pathlib import Path

sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import test_rust_releasepub as P  # noqa: E402

post=P.post


def mask_users(text,platform=None):
 """写し（Linux で取る）に /Users/ を残さないための印。写しは Linux だけで使うので、Linux のときだけ当てる。
 Windows は生の Python と比べる道で、本物の C:\\Users\\… の Users を印にすると、答えと試験の値が食い違う（#251 の Windows CI）。"""
 if not (platform or sys.platform).startswith('linux'):return text
 return text.replace('/Users/','/<Users>/').replace('\\\\Users\\\\','\\\\<Users>\\\\')


class ReleaseDirParityTest(P.ReleasePubParityTest):
 test_inspect=test_odd_inputs_go_to_python=test_publish_and_progress=test_progress_when_nothing_was_placed_here=None

 def env(self,name):
  """fake_home のときだけ、利用者のプロファイルを試験用の場所にそろえる（プロファイルの下を %USERPROFILE% へ直す動きを見る）。
  Windows の一時フォルダーは実際のプロファイル（C:\\Users\\名前）の下にあり、偽のホームもその下になるので、一時フォルダー全体が「自分のプロファイルの下」になる。
  そのため、ほかの確かめは差し替えない（実際のプロファイルのまま。直した値も同じ場所へ展開される）。"""
  e=super().env(name)
  if getattr(self,'fake_home',False):
   home=str(self.t/'Users'/'me');e.update(HOME=home,USERPROFILE=home)
  return e

 def mask(self,v,name,side):
  """偽のホームの下の名前（Users）は、写しに「ほかの PC の利用者の置き場」の目印（/Users/）を残さないよう、印にする（両側に同じに当てる）。"""
  return json.loads(mask_users(json.dumps(super().mask(v,name,side),ensure_ascii=False)))

 def shared(self):
  """両方の側が同じ道で見る置き場（versions の下に版が並ぶ）。"""
  s=self.t/'shared'
  for v in ('1.0.0','2.0.0'):(s/'versions'/v).mkdir(parents=True,exist_ok=True)
  return s

 def test_dry(self):
  s=self.shared()
  dry=lambda v:post('/api/release/dir',{'value':v,'dry':True})
  vals=[str(s),str(s)+os.sep,str(s/'versions'),str(s/'versions')+os.sep,str(s/'versions'/'1.0.0'),str(s/'versions'/'2.0.0'/''),
        str(s/'versions'/'x y'),str(s/'versions'/'1.0.0'/'sub'),str(s/'none'),str(s/'none'/'versions'),str(s/'none'/'versions'/'3.0.0'),
        '  '+str(s)+'  ','',' ','%USERPROFILE%\\no-such-place-xyz','.',str(s/'a'/'..'/'versions'),str(s/'VERSIONS')]
  reqs=[dry(v) for v in vals]
  reqs+=[post('/api/release/dir',{'value':str(s),'dry':1}),post('/api/release/dir',{'dry':True}),post('/api/release/dir',{'value':None,'dry':'yes'})]
  r,_=self.go('rd',reqs)
  by=dict(zip(vals,r[:len(vals)]));n0=len(vals)
  self.assertTrue(by[str(s)]['reachable'] and by[str(s)]['why']=='' and by[str(s)]['note']=='',f'置き場 {s} の答え: {by[str(s)]!r}')
  self.assertEqual(by[str(s/'versions')]['dir'],str(s));self.assertIn('その親',by[str(s/'versions')]['note'])
  self.assertEqual(by[str(s/'versions'/'1.0.0')]['dir'],str(s));self.assertIn('2つ上',by[str(s/'versions'/'1.0.0')]['note'])
  self.assertFalse(by[str(s/'none')]['reachable']);self.assertIn('置き場を開けません',by[str(s/'none')]['why'])
  self.assertEqual(by['']['value'],'');self.assertTrue(by['']['dir'])
  last=r[n0+2];self.assertTrue(last['dry'] and last['value']=='')

 def test_dry_profile(self):
  """プロファイルの下の置き場は %USERPROFILE% へ直す。偽のホームを使うので、一時フォルダーが実際のプロファイルの下にある環境（Windows の CI）では確かめない。"""
  import ntpath
  tmp=str(self.t).replace('/','\\')
  if os.name=='nt' and ntpath.splitdrive(tmp)[1].lower().startswith('\\users\\'):self.skipTest('一時フォルダーが実際のプロファイルの下にあり、偽のホームと区別できない')
  self.fake_home=True
  home=self.t/'Users'/'me';(home/'Box'/'place'/'versions').mkdir(parents=True,exist_ok=True)
  vals=[str(home/'Box'/'place'),str(home/'Box'/'place'/'versions'),str(home/'Box'/'none'),'%USERPROFILE%\\Box\\place','%USERPROFILE%/Box/place/versions/1.0.0',str(self.t/'Users'/'other'/'Box')]
  r,_=self.go('rdp',[post('/api/release/dir',{'value':v,'dry':True}) for v in vals])
  by=dict(zip(vals,r))
  self.assertEqual(by[str(home/'Box'/'place')]['value'],'%USERPROFILE%\\Box\\place','自分のプロファイルの下は %USERPROFILE% へ直す')
  other=str(self.t/'Users'/'other'/'Box')
  self.assertEqual(by[other]['value'],self.mask(other,'rdp','py'),'ほかの人のプロファイルは直さない')

 def test_default_ignores_the_shared_setting(self):
  """空にしたときの置き場は、共有の設定を見ない（local → このPCを入れた元 → アプリのフォルダー）。控え（update.json）があっても同じ。"""
  def pre(place):
   conf=place.parent/'app'/'config';(conf/'local.json').unlink()
   (conf/'update.json').write_text(json.dumps({'update_dir':str(self.shared())}),encoding='utf-8')
  r,_=self.go('rd3',[post('/api/release/dir',{'value':'','dry':True})],pre=pre)
  self.assertNotEqual(Path(r[0]['dir']),self.shared())

 def test_odd_go_to_python(self):
  reqs=[post('/api/release/dir',{'value':['x'],'dry':True}),post('/api/release/dir',{'value':{'a':1},'dry':True})]
  (self.t/'rdo').mkdir();app,place=self.app_tree('rdo');self.py_make('rdo')
  out=self.rust('rdo',reqs,app)
  self.assertEqual([x['status'] for x in out],[0]*len(reqs),'決められない形は、Python へ回す')


if __name__=='__main__':
 unittest.main()
