"""配布と更新の画面の全部（GET /api/release/status。desktop/core/src/releasestatus.rs・段 R9）が、Python（lib/navi_web.py・lib/navi_release.py）と同じ結果になるか。

置き場に版を数個・各 PC の名乗り・入口・渡す設定・書きかけを置き、同じ問い合わせを Python と Rust に流して比べる。
名乗りの age は、流した時刻で変わるので印にする。起動アイコンを聞くかは、環境変数 DATARELAY_FAKE_SHELL の偽のシェルで比べる（test_rust_shortcut.py と同じ）。
実行: python -m unittest tests.test_rust_releasestatus -v
"""
import json,os,re,sys,time,unittest
from pathlib import Path

sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import test_rust_shortcut as SC  # noqa: E402

get=SC.get


class ReleaseStatusParityTest(SC.ShortcutParityTest):
 test_state=test_state_without_icons_and_unavailable_kinds=test_make=test_retarget_only_some_places=test_make_names_and_errors=None
 test_no_exe_and_dev=test_decline_and_remake=test_odd_bodies_go_to_python=None

 def env(self,name):
  e=super().env(name)
  if getattr(self,'free_data',False):e.pop('NAVI_DATA_ROOT',None)   # データの基準を環境で決めない（本番の形）。相対パスの基準は置き場になる
  return e

 def mask(self,v,name,side):
  text=json.dumps(super().mask(v,name,side),ensure_ascii=False)
  return json.loads(re.sub(r'"age": [0-9]+','"age": 0',text))

 @staticmethod
 def fill(place):
  now=int(time.time())
  def ver(v,**kw):
   d=place/'versions'/v;d.mkdir(parents=True)
   m={'version':v,'placedAt':'2026-12-01 10:00','placedBy':'u@pc','source':'/x/DataRelay.zip','files':[1,2,3],'bytes':123}
   m.update(kw);(d/'manifest.json').write_text(json.dumps(m,ensure_ascii=False),encoding='utf-8')
  ver('1.9.0');ver('1.10.0',source='C:\\dl\\DataRelay-2.zip',files=[]);ver('2.0.0-rc1',files='あいう');ver('2.0.0',placedBy='',files={'a':1});ver('1.9',bytes=None)
  ver('1.9.1',source='');ver('7.0.0',files=None,source=None);ver('01.0.0');ver('3.0.x1');ver('3.0.1')
  (place/'versions'/'3.0.0').mkdir();(place/'versions'/'4.0.0').mkdir();(place/'versions'/'4.0.0'/'manifest.json').write_text('{"version":"5.0.0"}',encoding='utf-8')
  (place/'versions'/'.h.1').mkdir();(place/'versions'/'.h.1'/'manifest.json').write_text('{"version":".h.1"}',encoding='utf-8');(place/'versions'/'.hidden').mkdir();(place/'versions'/'file.txt').write_text('x',encoding='utf-8')
  (place/'versions'/'2.0.0'/'versions'/'1.5.0').mkdir(parents=True);(place/'versions'/'1.9.0'/'versions'/'9.9.9').mkdir(parents=True);(place/'versions'/'1.9.0'/'versions'/'bad name').mkdir()
  (place/'release.json').write_text(json.dumps({'version':'2.0.0','setAt':'x','setBy':'y','previous':'1.9.0'}),encoding='utf-8')
  (place/'DataRelay.exe').write_text('MZ',encoding='utf-8')
  (place/'install.json').write_text(json.dumps({'data_root':'D:\\share\\data'}),encoding='utf-8')
  fl=place/'fleet';fl.mkdir()
  for name,pc,v,age in (('a','PC-A','2.0.0',100),('b','PC-B','1.9.0',5),('c','PC-C','1.9.0',9*86400),('d','PC-D','2.0.0',1000)):
   (fl/(name+'.json')).write_text(json.dumps({'pc':pc,'user':'u','version':v,'epoch':now-age,'at':'2026-12-01 10:00:00','place':'installed'}),encoding='utf-8')
  (fl/'x.json').write_text('[1]',encoding='utf-8');(fl/'y.json').write_text('{"pc":"Z"}',encoding='utf-8');(fl/'z.txt').write_text('x',encoding='utf-8')
  old=place/'versions'/'.0.0.1.1.tmp';old.mkdir();(old/'x').write_text('x',encoding='utf-8');os.utime(old,(now-7200,now-7200))
  fresh=place/'versions'/'.0.0.1.2.tmp';fresh.mkdir();os.utime(fresh,(now-10,now-10))

 def tree(self,place):
  return sorted(p.relative_to(place).as_posix() for p in Path(place).rglob('*') if 'fleet' not in p.parts or p.name=='fleet')

 def tree_of(self,name,side):
  out=super().tree_of(name,side)
  place=self.t/(name+side)/'place'
  out['place']=sorted(p.relative_to(place).as_posix() for p in place.rglob('*') if p.parts[len(place.parts):][0:1]!=('fleet',) and 'users' not in p.relative_to(place).parts)
  return out

 def status(self,name,fill=None,**kw):
  """置き場に fill で物を置いて、状態を 2 回聞く（Python と Rust の答えが同じことは duel が確かめる）。→ Python の 1 回目の答え。"""
  fill=self.fill if fill is None else fill
  def pre(shell,app,top):
   if fill is not False:fill(top/'place')
  return self.duel(name,[get('/api/release/status'),get('/api/release/status')],pre=pre,**kw)[0]

 def test_status_full(self):
  s=self.status('rf')
  self.assertEqual([v['version'] for v in s['versions']],['7.0.0','3.0.1','3.0.x1','2.0.0-rc1','2.0.0','1.10.0','1.9.1','1.9.0','1.9','01.0.0'],'数として新しい順（1.10.0 は 1.9.0 より新しい。-rc1 は 0 として数え、欠片が 1 つ多い 2.0.0-rc1 が先）。目録の無い版・名前と目録が合わない版・隠れた物は数えない')
  self.assertEqual([v['files'] for v in s['versions']],[0,3,3,3,1,0,3,3,3,3],'files は len(files or [])')
  self.assertTrue(s['reachable']);self.assertEqual(s['dirSource'],'local');self.assertEqual(s['place'],'installed');self.assertTrue(s['pending'],'配る版（2.0.0）がこのアプリの版と違えば、次の起動でそろえる')
  self.assertEqual([x['pc'] for x in s['fleet']],['PC-B','PC-A','PC-D','PC-C'],'名乗りの新しい順');self.assertEqual([x['stale'] for x in s['fleet']],[False,False,False,True])
  self.assertEqual([x['outdated'] for x in s['fleet']],[True,False,False,True],'配る版（2.0.0）と違えば印');self.assertEqual({v['version'] for v in s['nested']},{'1.5.0','9.9.9'},'版のフォルダーの中の版')
  self.assertEqual(s['entry']['dataRoot'],'D:\\share\\data');self.assertTrue(s['entry']['exists']);self.assertEqual(s['progress'],{'state':'idle'});self.assertFalse(s['publishing'])
  self.assertEqual(s['restartBlock'],'');self.assertTrue(s['shortcut']['available'])

 def test_variants(self):
  """アプリの形（installed でない）・作る途中の木・置き場に何も無い。"""
  s=self.status('ra',kind='app',exe=True);self.assertEqual(s['place'],'app');self.assertFalse(s['shortcut']['show'])
  s=self.status('rd',kind='dev');self.assertEqual(s['place'],'dev')
  def no_release(place):
   self.fill(place);(place/'release.json').unlink()
  s=self.status('rr',fill=no_release);self.assertIsNone(s['release']);self.assertFalse(s['pending']);self.assertEqual([x['outdated'] for x in s['fleet']],[False]*4,'配る版が無ければ「古い」印は付けない')
  s=self.status('rn',fill=False);self.assertTrue(s['reachable']);self.assertEqual(s['versions'],[]);self.assertIsNone(s['release']);self.assertEqual(s['fleet'],[])

 def test_rel_root_follows_the_place_when_data_root_is_not_forced(self):
  self.free_data=True
  try:s=self.status('rg')
  finally:self.free_data=False
  self.assertNotEqual(s['relRoot'],s['dataRoot'],'相対パスの基準は配布の置き場、データの基準は別')

 def test_unreachable_place(self):
  def point(shell,app,top):(app/'config'/'local.json').write_text(json.dumps({'update_dir':str(top/'無い場所')}),encoding='utf-8')
  r=self.duel('rx',[get('/api/release/status')],pre=point)
  self.assertFalse(r[0]['reachable']);self.assertIn('置き場',r[0]['why']);self.assertEqual((r[0]['versions'],r[0]['entry'],r[0]['fleet'],r[0]['release'],r[0]['nested']),([],None,[],None,[]))

 def test_dir_note_for_versions_folders(self):
  for tag,sub in (('v','versions'),('w','versions/1.0.0'),('x','VERSIONS')):
   def point(shell,app,top,sub=sub):
    (top/'place'/Path(sub)).mkdir(parents=True,exist_ok=True);(app/'config'/'local.json').write_text(json.dumps({'update_dir':str(top/'place'/Path(sub))}),encoding='utf-8')
   r=self.duel('rv'+tag,[get('/api/release/status')],pre=point)
   self.assertTrue(r[0]['dirNote'],sub)
   self.assertTrue(r[0]['reachable'])

 def test_odd_fleet_goes_to_python(self):
  (self.t/'rof').mkdir();app,place=self.app_tree('rof',installed=True);self.py_make('rof');(app/'DataRelay.exe').write_text('MZ',encoding='utf-8')
  self.fill(place);(place/'fleet'/'odd.json').write_text(json.dumps({'pc':'Z','version':'1.0.0','epoch':'12'}),encoding='utf-8')
  self.use_running=False
  out=self.rust('rof',[get('/api/release/status')],app)
  self.assertEqual(out[0]['status'],0)


if __name__=='__main__':
 unittest.main()
