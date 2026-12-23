"""置き場の「既定の設定」を書く 3 ルート（POST /api/defaults/save・remove-items・delete。desktop/core/src/defaultswrite.rs・段 R3）が、
Python（lib/navi_web.py・lib/navi_defaults.py）と同じ結果になるか。

tests/test_rust_defaults.py と同じく、試験ごとに小さなアプリの場所と配布の置き場を作り、同じ問い合わせを Python と Rust に流す。
比べるのは、答えと、置き場に残った `defaults\\`（JSON の中身・置いた RNE）と、手元の印（data.json）。
新しく振る id（manifest の id）・時刻（savedAt・exported_at・updatedAt・createdAt）は印にして比べる。
形が違う入力（並びでない選び方・辞書の名前）は、Rust は書かずに Python へ回すことも確かめる。
実行: python -m unittest tests.test_rust_defaultswrite -v
"""
import json,os,sys,unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import test_rust_defaults as D  # noqa: E402
from test_rust_config import full_cfg  # noqa: E402

post,get=D.U.post,D.get
VOLATILE=('id','ack','savedAt','exported_at','updatedAt','createdAt')


def cfg_with_rne(root):
 """RNE の実物を指す対象（同じ名前の別の場所・同じファイル・無い物）を持つ設定。"""
 c=full_cfg('')
 (Path(root)/'a').mkdir(parents=True);(Path(root)/'b').mkdir(parents=True)
 (Path(root)/'a'/'A.RNE').write_text('aaa',encoding='utf-8');(Path(root)/'b'/'A.RNE').write_text('bbb',encoding='utf-8')
 c['jobs'][0]['rne_path']=str(Path(root)/'a'/'A.RNE')
 # j2(text) は RNE を持たない。j5 を RNE にして別の場所の同じ名前、j3 を RNE にして同じファイル、j4 を RNE にして無いファイル
 c['jobs'][4]['source']='RNE';c['jobs'][4]['rne_path']=str(Path(root)/'b'/'A.RNE')
 c['jobs'][2]['source']='RNE';c['jobs'][2]['rne_path']=str(Path(root)/'a'/'A.RNE')
 c['jobs'][3]['source']='RNE';c['jobs'][3]['rne_path']=str(Path(root)/'none'/'Z.RNE')
 return c


class DefaultsWriteParityTest(D.DefaultsParityTest):
 test_full_defaults=test_missing_and_broken_defaults=test_odd_shapes_go_to_python=test_unreachable_and_dev_tree=test_offer_in_installed_app=None

 def mask(self,v,name,side):
  """側ごとの置き場の印に加えて、新しく振る id と時刻も印にする。"""
  def vol(x):
   if isinstance(x,dict):return {k:('<v>' if k in VOLATILE and not isinstance(y,(dict,list)) else vol(y)) for k,y in x.items()}
   if isinstance(x,list):return [vol(y) for y in x]
   return x
  return vol(super().mask(v,name,side))

 def snap(self,place,data_root_marks=()):
  """置き場に残った defaults\\ と、手元の印。時刻と id は印にする。"""
  def mask(v):
   if isinstance(v,dict):return {k:('<v>' if k in VOLATILE and not isinstance(x,(dict,list)) else mask(x)) for k,x in v.items()}
   if isinstance(v,list):return [mask(x) for x in v]
   return v
  out={}
  d=Path(place)/'defaults'
  if d.exists():
   for f in sorted(d.rglob('*')):
    if f.is_file():
     text=f.read_text(encoding='utf-8')
     out[f.relative_to(place).as_posix()]=mask(json.loads(text)) if f.suffix=='.json' else text
    elif f.is_dir():out[f.relative_to(place).as_posix()+'/']=None
  out['<hidden>']=sorted(x.name for x in Path(place).iterdir() if x.name.startswith('.'))
  for m in data_root_marks:
   p=Path(m)
   if p.is_file():out['mark:'+p.name]=mask(json.loads(p.read_text(encoding='utf-8')))
  return out

 def go(self,name,reqs,defaults=None,installed=False,me='tester',cfg=None,expect_pass=(),local=True,git=False,pre=None):
  """二つの側で流し、答えと置き場の残りを比べる。→ Python 側の答え・Python 側の置き場の写し。"""
  with mock.patch.dict(os.environ,COMPUTERNAME='PCX'):   # 済んだら元の名前に戻す（消すと、後の試験がこの PC の名前を見失う）
   def setup(app,place,n):
    if defaults is not None:D.write_defaults(place,**defaults)
    if pre:pre(app,place,n)
   r=self.both(name,reqs,setup=setup,installed=installed,me=me,cfg=cfg,expect_pass=expect_pass,local=local,git=git)
  marks=lambda s:[self.t/(name+s)/'place'/'users'/'alice'/'data.json',self.t/(name+s)/'app'/'data'/'data.json']
  a=self.snap(self.t/(name+'rs')/'place',marks('rs'))
  b=self.gold_side(name,'snap',lambda:self.mask(self.snap(self.t/(name+'py')/'place',marks('py')),name,'py'))
  if not expect_pass:self.assertEqual(self.mask(a,name,'rs'),b,'置き場に残った物が違う')
  return r,b

 def test_save_everything_and_selected(self):
  root=self.t/'rnes';cfg=cfg_with_rne(root)
  r,tree=self.go('ws',[post('/api/defaults/save',{}),get('/api/defaults')],cfg=cfg)
  self.assertTrue(r[0]['ok']);m=r[0]['manifest']
  self.assertEqual((m['pc'],m['kind'],m['settings']),('PCX','datarelay-defaults',True));self.assertEqual(m['counts']['jobs'],5)
  self.assertEqual(sorted(x for x in tree if x.startswith('defaults/rne/') and not x.endswith('/')),['defaults/rne/A.RNE','defaults/rne/A_2.RNE'],'同じ名前の別の RNE は _2、同じファイルは 1 つ')
  self.assertEqual(tree['defaults/rne/A.RNE'],'aaa');self.assertEqual(tree['defaults/rne/A_2.RNE'],'bbb')
  self.assertEqual(len(r[0]['notes']),1);self.assertIn('RNE が見つからない',r[0]['notes'][0])
  jobs=tree['defaults/jobs.json']['jobs'];self.assertEqual(jobs[0]['rne_path'],'.\\rne\\A.RNE')
  self.assertTrue(r[1]['defaults']['exists'])
  # 選んで作る: 対象は名前、読取マスタは空、予定・共通設定は入れない、メモは 200 字まで
  r,tree=self.go('wt',[post('/api/defaults/save',{'jobs':['日次 仕掛','存在しない'],'layouts':[],'recipes':[],'queries':[],'schedules':False,'settings':False,'note':'あ'*300})],cfg=cfg_with_rne(self.t/'rnes2'))
  m=r[0]['manifest'];self.assertEqual((m['counts']['jobs'],m['counts']['schedules'],m['settings'],len(m['note'])),(1,0,False,200))
  self.assertNotIn('defaults/settings.json',tree)
  # 対象を 1 つも選ばない（空の並び）
  r,tree=self.go('wu',[post('/api/defaults/save',{'jobs':[]})],cfg=cfg_with_rne(self.t/'rnes3'))
  self.assertEqual((r[0]['manifest']['counts']['jobs'],r[0]['manifest']['counts']['schedules']),(0,0))

 def test_remove_items_and_delete(self):
  cfg=cfg_with_rne(self.t/'rnes4');state={}
  # まず保存して、取り外しを順に試す。部分ごと・名前なし・無い名前・分からない部分・既定が無いとき・消す
  reqs=[post('/api/defaults/save',{}),
        post('/api/defaults/remove-items',{'part':'rne','names':['A_2.RNE']}),post('/api/defaults/remove-items',{'part':'schedules','names':['日次 仕掛']}),
        post('/api/defaults/remove-items',{'part':'settings','names':[]}),post('/api/defaults/remove-items',{'part':'jobs','names':['日次 仕掛','存在しない',0]}),
        post('/api/defaults/remove-items',{'part':'layouts'}),post('/api/defaults/remove-items',{'part':'zzz','names':['a']}),post('/api/defaults/remove-items',{}),
        get('/api/defaults'),post('/api/defaults/delete',{}),post('/api/defaults/delete',{}),post('/api/defaults/remove-items',{'part':'jobs','names':['x']})]
  r,tree=self.go('wr',reqs,cfg=cfg)
  self.assertTrue(r[1]['ok']);self.assertEqual(r[1]['defaults']['parts']['rne'],['A.RNE'])
  self.assertNotIn('日次 仕掛',r[4]['defaults']['parts']['jobs'],'対象を外すと予定も外れる');self.assertEqual(r[4]['defaults']['parts']['schedules'],[])
  self.assertFalse(r[3]['defaults']['settings'])
  self.assertIn('部分が分かりません',r[6]['error']);self.assertTrue(r[9]['removed']);self.assertFalse(r[10]['removed'])
  self.assertEqual(r[11]['error'],'既定の設定がありません');self.assertEqual([x for x in tree if x.startswith('defaults')],[],'消したあとは何も残らない')

 def test_remove_keeps_used_rne(self):
  """対象を外すと、残った対象が使わなくなった RNE だけ外れる。"""
  cfg=cfg_with_rne(self.t/'rnes5')
  r,tree=self.go('wk',[post('/api/defaults/save',{}),post('/api/defaults/remove-items',{'part':'jobs','names':['値ごと']}),post('/api/defaults/remove-items',{'part':'jobs','names':['日次 仕掛','型だけ']})],cfg=cfg)
  self.assertEqual(r[1]['defaults']['parts']['rne'],['A.RNE'],'値ごと（A_2.RNE）を外した。日次・型だけが A.RNE を使う')
  self.assertEqual(r[2]['defaults']['parts']['rne'],[],'A.RNE を使う対象がなくなった')

 def test_blocked_and_marks(self):
  cfg=cfg_with_rne(self.t/'rnes6')
  # 作る途中の木で置き場を決めていない → 書かない（400）
  r,tree=self.go('wb',[post('/api/defaults/save',{}),post('/api/defaults/remove-items',{'part':'rne','names':[]}),post('/api/defaults/delete',{})],local=False,git=True,cfg=cfg)
  self.assertEqual([x.get('ok') for x in r],[False]*3);self.assertIn('作る途中の木',r[0]['error'])
  # 置き場に届かない
  def gone(app,place,n):(app/'config'/'local.json').write_text(json.dumps({'update_dir':str(self.t/n/'nowhere')}),encoding='utf-8')
  r,tree=self.go('wg',[post('/api/defaults/save',{}),post('/api/defaults/delete',{})],pre=gone,cfg=cfg)
  self.assertEqual([x.get('ok') for x in r],[False]*2)
  # 手元の形（ユーザーごとのデータ）では、作ったPCは自分の既定の答えを済みにする（印の ack）
  r,tree=self.go('wm',[post('/api/defaults/save',{}),get('/api/defaults/offer')],installed=True,me='alice',cfg=cfg,pre=lambda a,p,n:D.put(p/'users'/'alice'/'data.json',{'note':'x'}))
  self.assertEqual(tree['mark:data.json']['note'],'x');self.assertEqual(tree['mark:data.json']['ack'],'<v>')
  self.assertEqual(r[1],{'ok':True,'show':False,'kind':'update'},'自分で作った既定は、もう聞かない')

 def test_odd_bodies_go_to_python(self):
  """形が違う選び方・名前は、Python の扱いが決まらないので、Rust は書かずに回す（置き場にも触らない）。"""
  reqs=[post('/api/defaults/save',{'jobs':'abc'}),post('/api/defaults/save',{'layouts':[1]}),post('/api/defaults/save',{'queries':{'a':1}}),
        post('/api/defaults/remove-items',{'part':'jobs','names':'abc'}),post('/api/defaults/remove-items',{'part':'jobs','names':[['a']]}),post('/api/defaults/save','[1]')]
  (self.t/'wopy').mkdir();app,place=self.app_tree('wo');self.py_make('wo');D.write_defaults(place)
  before=self.snap(place)
  out=self.rust('wo',reqs,app)
  self.assertEqual([x['status'] for x in out],[0]*len(reqs),'Rust は答えない（Python へ回す）')
  self.assertEqual(self.snap(place),before,'置き場にも触らない')


if __name__=='__main__':
 unittest.main()
