"""配る版を読み直す係の 2 ルート（GET /api/release/brief・POST /api/release/check。desktop/core/src/releasewatch.rs）が、
Python（lib/navi_web.py・lib/navi_release.py の Watch・app.py の release_check）と同じ結果になるか。

置き場に配る版・各 PC の名乗りを置き、同じ問い合わせ（まだ読んでいない brief → check → brief ほか）を Python と Rust に流して比べる。
比べるのは答えと、残った物（置き場の fleet\\ へ書いた自分の名乗り・config\\update.json の控え・知らせの一覧）。
読んだ時刻（checked）・名乗りの時刻（at・epoch）・知らせの id と時刻は、流した時刻で変わるので印にする。
実行役が Rust でなければ（知らせを積む先が無い）、Rust は答えずに Python へ回すことも確かめる。
実行: python -m unittest tests.test_rust_releasewatch -v
"""
import hashlib,json,os,re,sys,unittest
from pathlib import Path

sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import test_rust_releasestatus as RS  # noqa: E402

post,get=RS.SC.post,RS.get


def running_version(app):
 return re.search(r"APP_VERSION='([^']+)'",(Path(app)/'lib'/'navi_version.py').read_text(encoding='utf-8')).group(1)


class ReleaseWatchParityTest(RS.ReleaseStatusParityTest):
 test_status_full=test_variants=test_rel_root_follows_the_place_when_data_root_is_not_forced=test_unreachable_place=None
 test_dir_note_for_versions_folders=test_odd_fleet_goes_to_python=None

 def env(self,name):
  e=super().env(name)
  e['COMPUTERNAME']='_PC あ 1_'   # 名乗りのファイル名の直し方（連なる字を 1 つの _ にして前後の _ を落とす）を見る
  if getattr(self,'runner_off',False):e.pop('DATARELAY_RUNNER',None)
  return e

 def py_make(self,name,cfg=None,sql=()):
  if getattr(self,'shared_setting',False):cfg=dict(RS.SC.P.D.full_cfg(''),update_dir=str(self.t/name/'place'))
  return super().py_make(name,cfg=cfg,sql=sql)

 def mask(self,v,name,side):
  text=json.dumps(super().mask(v,name,side),ensure_ascii=False)
  text=re.sub(r'"checked": [0-9.]+','"checked": "<時刻>"',text)
  text=re.sub(r'"(id|at)": "[^"]*"',r'"\1": "<印>"',text)
  return json.loads(text)

 def tree_of(self,name,side):
  out=super().tree_of(name,side)
  top=self.t/(name+side)
  fl=top/'place'/'fleet'
  for f in sorted(fl.glob('*-tester*.json')) if fl.exists() else []:
   d=json.loads(f.read_text(encoding='utf-8'))
   d['at']=d['epoch']='<時刻>'
   out['announce/'+f.name]=json.loads(json.dumps(d,ensure_ascii=False).replace(str(top),'<top>').replace(str(top).replace('\\','\\\\'),'<top>').replace(top.as_posix(),'<top>'))
  mirror=top/'app'/'config'/'update.json'
  out['update.json']=mirror.read_text(encoding='utf-8').replace(str(top),'<top>').replace(str(top).replace('\\','\\\\'),'<top>').replace(top.as_posix(),'<top>') if mirror.is_file() else None
  return out

 def watch(self,name,reqs,fill=None,**kw):
  fill=self.fill if fill is None else fill
  def pre(shell,app,top):
   if fill is not False:fill(top/'place')
  return self.duel(name,reqs,pre=pre,**kw)

 def test_before_and_after_a_check(self):
  r=self.watch('wa',[get('/api/release/brief'),post('/api/release/check',{}),get('/api/release/brief'),post('/api/release/check',{}),get('/api/alerts')])
  self.assertIsNone(r[0]['reachable']);self.assertEqual((r[0]['want'],r[0]['dir'],r[0]['pending']),('','',False),'まだ確かめていなければ、印を出さない')
  self.assertEqual((r[1]['reachable'],r[1]['want'],r[1]['pending']),(True,'2.0.0',True));self.assertEqual(r[2]['want'],'2.0.0')
  self.assertEqual(r[2]['version'],running_version(self.t/'wapy'/'app'),'brief の版')
  titles=[a['title'] for a in r[4]['alerts']]
  self.assertEqual(titles,['新しい版 2.0.0 が配られました'],'同じ版は 2 回目の check で知らせない')

 def test_same_version_is_not_pending(self):
  def pre(shell,app,top):
   self.fill(top/'place');v=running_version(app);(top/'place'/'release.json').write_text(json.dumps({'version':v}),encoding='utf-8')
  r=self.duel('wb',[post('/api/release/check',{}),get('/api/release/brief'),get('/api/alerts')],pre=pre)
  self.assertFalse(r[0]['pending']);self.assertEqual(r[2]['alerts'],[],'同じ版なら知らせない')

 def test_no_release_and_unreachable_and_dev(self):
  def no_release(place):
   self.fill(place);(place/'release.json').unlink()
  r=self.watch('wc',[post('/api/release/check',{}),get('/api/release/brief')],fill=no_release);self.assertEqual((r[0]['want'],r[0]['pending'],r[0]['reachable']),('',False,True))
  def point(shell,app,top):(app/'config'/'local.json').write_text(json.dumps({'update_dir':str(top/'無い場所')}),encoding='utf-8')
  r=self.duel('wd',[post('/api/release/check',{}),get('/api/release/brief')],pre=point)
  self.assertFalse(r[0]['reachable']);self.assertIn('置き場',r[0]['why']);self.assertEqual(r[0]['want'],'')
  r=self.watch('we',[post('/api/release/check',{}),get('/api/release/brief')],kind='dev');self.assertEqual(r[0]['want'],'2.0.0')

 def test_dev_tree_does_not_announce(self):
  self.watch('wf',[post('/api/release/check',{})],kind='dev')
  self.assertEqual(list((self.t/'wfrs'/'place'/'fleet').glob('*-tester*.json')),[],'作る途中の木は名乗らない')

 def test_shared_setting_is_mirrored(self):
  """この PC で確かめた置き場（控え config\\update.json と同じ）なら、設定の値を控えへ写す。残る控えの字（区切りの空白まで）を Python と比べる。"""
  def pre(shell,app,top):
   self.fill(top/'place');(app/'config'/'local.json').unlink(missing_ok=True)
   (app/'config'/'update.json').write_text(json.dumps({'update_dir':str(top/'place')+os.sep}),encoding='utf-8')
  self.shared_setting=True
  try:r=self.duel('wg',[post('/api/release/check',{}),post('/api/release/check',{})],pre=pre)
  finally:self.shared_setting=False
  self.assertTrue(r[0]['reachable'])
  mirror=json.loads(self.tree_of('wg','rs')['update.json'])   # 控えの字の Python との一致は、上の duel が比べている（残った物の突き合わせ）
  self.assertTrue(mirror['update_dir'].endswith('place'))

 def test_a_setting_alone_does_not_move_the_place(self):
  """設定だけが別の置き場を指しても移らず、1 回だけ知らせる。利用者が確かめたら、控えへ写して移る（2.234.0。exe をそこから写して動かすため）。"""
  (self.t/'wk').mkdir();app,place=self.app_tree('wk',installed=True);self.fill(place);(app/'config'/'local.json').unlink(missing_ok=True)
  other=self.t/'wk'/'よそ';self.fill(other);(other/'release.json').write_text(json.dumps({'version':'66.6.6'}),encoding='utf-8')
  (app/'config'/'install.json').write_text(json.dumps({'from':str(place)}),encoding='utf-8')
  self.py_make('wk');mirror=app/'config'/'update.json'
  self.rust('wk',[post('/api/release/dir',{'value':str(other)})],app);mirror.unlink()   # 設定だけが「よそ」を指している形
  check,status=post('/api/release/check',{}),get('/api/release/status')
  r=[json.loads(x['body']) for x in self.rust('wk',[check,check,status,get('/api/alerts')],app)]
  self.assertEqual((r[0]['want'],Path(r[0]['dir']),Path(r[2]['dir']),Path(r[2]['dirAsked'])),('2.0.0',place,place,other))
  self.assertEqual([a['title'] for a in r[3]['alerts']],['配布の置き場の変更が届いています','新しい版 2.0.0 が配られました'],'知らせは 1 回')
  self.assertFalse(mirror.exists(),'確かめるまで、窓の読む控えへ写さない')
  r=[json.loads(x['body']) for x in self.rust('wk',[post('/api/release/dir',{'value':str(other)}),status],app)]
  self.assertEqual((r[0]['ok'],Path(r[1]['dir'])),(True,other));self.assertNotIn('dirAsked',r[1])
  # 控えは、自分のプロファイルの下なら %USERPROFILE%\\… と書く（読む側が展開する）。Windows の一時フォルダーはプロファイルの下にある
  home=os.environ.get('USERPROFILE') or os.path.expanduser('~');kept=json.loads(mirror.read_text(encoding='utf-8'))['update_dir']
  self.assertEqual(Path(kept.replace('%USERPROFILE%',home).replace('\\','/')),other)

 def test_without_the_rust_runner_goes_to_python(self):
  (self.t/'wh').mkdir();app,place=self.app_tree('wh',installed=True);self.py_make('wh');self.fill(place)
  self.runner_off=True
  try:out=self.rust('wh',[get('/api/release/brief'),post('/api/release/check',{})],app)
  finally:self.runner_off=False
  self.assertEqual([x['status'] for x in out],[0,0],'実行役が Rust でなければ、知らせを積む先が無いので Python が答える')

 def test_update_is_fetched_in_the_background_and_news_are_told(self):
  """新しい版の「変わること」・裏の取り込み・推奨（releaseupdate.rs。2.226.0）。Rust だけが答えるので、答えの形をここで決める。"""
  (self.t/'wu').mkdir();app,place=self.app_tree('wu',installed=True);self.py_make('wu');self.fill(place)
  v=place/'versions'/'99.0.0';(v/'lib').mkdir(parents=True)
  log=''.join(f'[[release]]\nversion = "{x}"\ntitle = "{x} の題名"\ndate = "2026-12-22"\nnotes = ["【変わること】あ"]\n' for x in ('99.1.0','99.0.0','98.0.0',running_version(app),'0.0.1'))
  files={'lib/changelog.toml':log,'lib/a.py':'a=1\n'}
  for rel,text in files.items():(v/rel).write_text(text,encoding='utf-8',newline='\n')
  listed=[{'path':k,'size':len(t.encode()),'sha256':hashlib.sha256(t.encode()).hexdigest()} for k,t in files.items()]
  (v/'manifest.json').write_text(json.dumps({'version':'99.0.0','payload':['lib'],'files':listed}),encoding='utf-8')
  (place/'release.json').write_text(json.dumps({'version':'99.0.0','previous':'2.0.0'}),encoding='utf-8')
  left=app/'.update'/'98.0.0.stage';left.mkdir(parents=True);(left/'x').write_text('前の写しかけ',encoding='utf-8')
  update=get('/api/release/update')
  out=self.rust('wu',[update,post('/api/release/check',{}),{'sleep':1.5},update,get('/api/release/titles'),
    post('/api/release/recommend',{'on':True,'note':' 出力の\n不具合を直しました '}),update,get('/api/release/status'),post('/api/release/recommend',{'on':False}),update],app)
  r=[json.loads(x['body']) for x in out if not x.get('slept')]
  self.assertEqual((r[0]['want'],r[0]['stage'],r[0]['news']),('','none',[]),'まだ確かめていなければ何も言わない')
  self.assertEqual((r[2]['want'],r[2]['stage'],r[2]['stageWhy'],r[2]['back']),('99.0.0','done','',False))
  self.assertEqual([n['version'] for n in r[2]['news']],['99.0.0','98.0.0'],'いまの版より新しく、配る版まで')
  self.assertEqual((app/'.update'/'99.0.0.stage'/'lib'/'a.py').read_text(encoding='utf-8'),'a=1\n','手元へ写してある')
  self.assertFalse(left.exists(),'ほかの版の写しかけは片付ける')
  self.assertEqual(r[3]['titles'].get('99.0.0'),'99.0.0 の題名');self.assertNotIn('98.0.0',r[3]['titles'],'置いていない版は言わない')
  self.assertEqual((r[4]['recommend'],r[5]['recommend'],r[6]['release']['recommend']),('出力の 不具合を直しました',)*3)
  self.assertEqual((r[6]['release']['version'],r[6]['release']['previous']),('99.0.0','2.0.0'),'配る版の記録はそのまま')
  self.assertEqual((r[7]['recommend'],r[8]['recommend']),('',''))


if __name__=='__main__':
 unittest.main()
