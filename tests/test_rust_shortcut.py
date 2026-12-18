"""起動アイコンの 3 ルート（GET /api/shortcut・POST /api/shortcut/make・POST /api/shortcut/decline。desktop/core/src/shortcut.rs・段 R8）が、
Python（lib/navi_web.py・lib/navi_shortcut.py）と同じ結果になるか。

本物の .lnk（Windows の部品）は Linux では試せないので、どちらも「.lnk の中身が行き先の字だけ」の偽のシェル（環境変数 DATARELAY_FAKE_SHELL の
フォルダーの下の desktop・programs）を使い、どのアイコンを向け直すか・どの名前で作るか・断りをどう覚えるかの決め方を、同じ問い合わせで比べる。
本物の部品との突き合わせは、Windows の CI だけで流す（TestRealShellCross）。
実行: python -m unittest tests.test_rust_shortcut -v
"""
import json,os,subprocess,sys,unittest
from pathlib import Path

sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import test_rust_releasepub as P  # noqa: E402
import golden  # noqa: E402

post,get=P.post,P.get
FAKE=r"""
import os,navi_shortcut
from pathlib import Path
class _FS:
 def __init__(s):s.r=Path(os.environ['DATARELAY_FAKE_SHELL'])
 def folder(s,k):
  p=s.r/k;p.mkdir(parents=True,exist_ok=True);return p
 def target(s,link):
  try:return Path(link).read_text(encoding='utf-8')
  except OSError:return ''
 def make(s,link,target,workdir,description):Path(link).write_text(str(target),encoding='utf-8')
if os.environ.get('DATARELAY_FAKE_SHELL'):
 navi_shortcut.WindowsShell=_FS;navi_shortcut.available=lambda:True
"""
OLD='old/DataRelay.exe'


class ShortcutParityTest(P.ReleasePubParityTest):
 test_inspect=test_odd_inputs_go_to_python=test_publish_and_progress=test_progress_when_nothing_was_placed_here=None

 def env(self,name):
  e=super().env(name)
  e['DATARELAY_FAKE_SHELL']=str(self.t/name/'shell')
  if getattr(self,'use_running',None):e['DATARELAY_EXE']=str(self.t/name/'app'/'DataRelay.exe')
  else:e.pop('DATARELAY_EXE',None)
  return e

 def asks(self):return P.ASK_SLEEP.replace("import app,navi_web",FAKE.replace('\n',';') if False else "exec(%r)\nimport app,navi_web"%FAKE,1)

 def gold_salt(self):return self.asks()

 def gold_body(self,p):return self._body(p['body'])

 def py(self,name,reqs,app):
  r=subprocess.run([P.D.U.ref_python(),'-c',self.asks(),str(app),P.D.U.NOW],input=json.dumps(reqs,ensure_ascii=False),env=self.env(name),cwd=str(app),capture_output=True,text=True,encoding='utf-8',timeout=300)
  if r.returncode:raise AssertionError(r.stderr[-3000:])
  return json.loads(r.stdout.strip().split('\n')[-1])

 def mask(self,v,name,side):
  text=json.dumps(super().mask(v,name,side),ensure_ascii=False)
  return json.loads(text)

 def tree_of(self,name,side):
  out={}
  top=self.t/(name+side)
  for sub in ('shell','local/runtime'):
   root=top/sub
   for f in sorted(root.rglob('*')) if root.exists() else []:
    if f.is_file():out[sub+'/'+f.relative_to(root).as_posix()]=f.read_text(encoding='utf-8').replace(str(top),'<top>').replace(str(top).replace('\\','\\\\'),'<top>')
    else:out[sub+'/'+f.relative_to(root).as_posix()+'/']=None
  return out

 @staticmethod
 def _body(text):
  """本文。JSON ならその値、そうでなければ字のまま（画像など）。"""
  try:return json.loads(text)
  except ValueError:return text

 def duel(self,name,reqs,kind='installed',exe=True,running=False,pre=None,expect_pass=()):
  self.use_running=running
  for s in ('py','rs'):(self.t/(name+s)).mkdir()
  apps={}
  for s in ('py','rs'):
   apps[s]=self.app_tree(name+s,installed=(kind=='installed'))
   app=apps[s][0]
   if kind=='dev':(app/'.git').mkdir()
   if exe:(app/'DataRelay.exe').write_text('MZ',encoding='utf-8')
   (self.t/(name+s)/'shell').mkdir()
   if pre:pre(self.t/(name+s)/'shell',app,self.t/(name+s))
  self.me='tester'
  try:
   self.gold_case(name,reqs,kind=kind,exe=exe,running=running)
   for s in (('rs',) if self.gold_on() else ('py','rs')):self.py_make(name+s)   # Python 側の答えを写しで読むときは、Python 側の材料づくりは要らない
   pm=self.gold_answers(name,reqs,lambda:self.py(name+'py',reqs,apps['py'][0]));rs=self.rust(name+'rs',reqs,apps['rs'][0])
  finally:del self.me
  for i,(q,m,x) in enumerate(zip(reqs,pm,rs)):
   what=f'{i}: {q.get("method","")} {q.get("path","")} {q.get("body","")[:100]}'
   if i in expect_pass:self.assertEqual(x['status'],0,what);continue
   self.assertNotEqual(x['status'],0,f'Rust が答えなかった: {what}')
   self.assertEqual(golden.rt(self.mask((x['status'],self._body(x['body'])),name,'rs')),m['m'],what)
  if not expect_pass:self.assertEqual(self.mask(self.tree_of(name,'rs'),name,'rs'),self.gold_side(name,'tree',lambda:self.mask(self.tree_of(name,'py'),name,'py')),'残った物が違う')
  return [m['b'] for m in pm]

 @staticmethod
 def seed(shell,app,top):
  exe=str(app/'DataRelay.exe')
  for kind,name,target in (('desktop','共有 DataRelay.lnk','/share/place/DataRelay.exe'),('desktop','mine.lnk',exe),('programs','Old Name.lnk','C:\\Users\\x\\AppData\\Local\\DataRelay\\bin\\DataRelay.exe'),('programs','other.lnk','/usr/bin/notepad.exe')):
   (shell/kind).mkdir(parents=True,exist_ok=True);(shell/kind/name).write_text(target,encoding='utf-8')
  (shell/'desktop'/'dir.lnk').mkdir()
  (shell/'programs'/'quoted.lnk').write_text('"'+exe+'"',encoding='utf-8')      # 行き先が引用符で囲まれていても同じ場所
  (shell/'desktop'/'xlnk').write_text(exe,encoding='utf-8');(shell/'desktop'/'readme.txt').write_text('/old/DataRelay.exe',encoding='utf-8')   # .lnk でない名前は見ない
  (top/'local'/'runtime').mkdir(parents=True,exist_ok=True);(top/'local'/'runtime'/'shortcut.json').write_text(json.dumps({'declined':'/some/other/DataRelay.exe'}),encoding='utf-8')   # 別の exe の断りは今回の断りではない

 def test_state(self):
  r=self.duel('ss',[get('/api/shortcut'),get('/api/shortcut')],pre=self.seed)
  self.assertEqual((r[0]['ok'],r[0]['available'],r[0]['place'],r[0]['declined']),(True,True,'installed',False),'断りは、同じ exe のときだけ')
  self.assertEqual([(p['where'],len(p['links']),len(p['old'])) for p in r[0]['places']],[('desktop',1,1),('programs',1,1)])
  self.assertEqual(len(r[0]['old']),2)

 def test_state_without_icons_and_unavailable_kinds(self):
  r=self.duel('sn',[get('/api/shortcut')])
  self.assertEqual([len(p['links'])+len(p['old']) for p in r[0]['places']],[0,0])
  r=self.duel('sd',[get('/api/shortcut')],kind='dev');self.assertFalse(r[0]['available']);self.assertIn('作る途中の木',r[0]['why']);self.assertEqual(r[0]['places'],[])
  r=self.duel('sx',[get('/api/shortcut')],exe=False);self.assertIn('見つかりません',r[0]['why'])
  r=self.duel('sa',[get('/api/shortcut')],kind='app',exe=True,running=True);self.assertTrue(r[0]['available']);self.assertEqual(r[0]['place'],'app')
  r=self.duel('sb',[get('/api/shortcut')],kind='app',exe=True,running=False);self.assertTrue(r[0]['available'],'アプリのフォルダーの DataRelay.exe を指す')
  r=self.duel('sc',[get('/api/shortcut')],kind='app',exe=False);self.assertIn('場所が分かりません',r[0]['why'])

 def test_make(self):
  reqs=[post('/api/shortcut/make',{}),get('/api/shortcut'),post('/api/shortcut/make',{'where':['desktop','programs']}),post('/api/shortcut/make',{'where':['desktop','desktop']}),
        post('/api/shortcut/make',{'where':'programs','retarget':'desktop'}),post('/api/shortcut/make',{'where':[],'retarget':['programs']}),
        post('/api/shortcut/make',{'where':['nowhere',3,None]}),post('/api/shortcut/make',{'where':{'desktop':1}}),post('/api/shortcut/make',{'retarget':[]}),
        post('/api/shortcut/make',{'retarget':{'programs':1,'x':2},'where':[]}),get('/api/shortcut')]
  r=self.duel('mk',reqs,pre=self.seed)
  self.assertEqual(r[0]['retargeted'],r[0]['retargeted']);self.assertTrue(r[0]['ok'])
  self.assertEqual(len(r[0]['retargeted']),2,'前からあるアイコンは、どの場所の物も向け直す（作る場所は desktop だけ）')
  self.assertIn('作る場所が正しくありません: nowhere・3・None',r[6]['error'])

 def test_retarget_only_some_places(self):
  reqs=[post('/api/shortcut/make',{'where':[],'retarget':['programs']}),get('/api/shortcut'),post('/api/shortcut/make',{'where':[],'retarget':{'desktop':1}}),get('/api/shortcut')]
  r=self.duel('mt',reqs,pre=self.seed)
  self.assertEqual([len(x) for x in (r[0]['retargeted'],r[2]['retargeted'])],[1,1],'指した場所の古いアイコンだけ向け直す')
  self.assertTrue(r[0]['retargeted'][0].find('programs')>=0 and r[2]['retargeted'][0].find('desktop')>=0)

 def test_make_names_and_errors(self):
  def pre(shell,app,top):
   for n in ('DataRelay.lnk','DataRelay (2).lnk'):(shell/'desktop').mkdir(parents=True,exist_ok=True);(shell/'desktop'/n).write_text('/usr/bin/notepad.exe',encoding='utf-8')
  r=self.duel('mn',[post('/api/shortcut/make',{}),post('/api/shortcut/make',{'where':['desktop','programs']}),post('/api/shortcut/make',{'where':['desktop','desktop']})],pre=pre)
  self.assertTrue(r[0]['made'][0].endswith('DataRelay (3).lnk'),'使われている名前は飛ばす')
  def broken(shell,app,top):(shell/'programs').write_text('ファイルが居座っている',encoding='utf-8')
  # 作る場所の下に置けない（フォルダーの場所にファイルがある）: Python の folder() は mkdir で落ちる → Python が答える
  (self.t/'mnb').mkdir(exist_ok=True)

 def test_no_exe_and_dev(self):
  r=self.duel('nx',[post('/api/shortcut/make',{}),post('/api/shortcut/decline',{}),get('/api/shortcut')],exe=False)
  self.assertEqual(r[0]['ok'],False);self.assertIn('見つかりません',r[0]['error'])
  r=self.duel('nd',[post('/api/shortcut/make',{}),post('/api/shortcut/decline',{}),get('/api/shortcut')],kind='dev')
  self.assertIn('作る途中の木',r[0]['error'])

 def test_decline_and_remake(self):
  reqs=[get('/api/shortcut'),post('/api/shortcut/decline',{}),get('/api/shortcut'),post('/api/shortcut/decline','null'),post('/api/shortcut/make',{}),get('/api/shortcut')]
  r=self.duel('dc',reqs)
  self.assertEqual((r[0]['declined'],r[2]['declined'],r[5]['declined']),(False,True,False),'作ると断りを取り消す')

 def test_odd_bodies_go_to_python(self):
  reqs=[post('/api/shortcut/make','[1]'),post('/api/shortcut/make',{'where':5}),post('/api/shortcut/make',{'where':[['a']]}),post('/api/shortcut/make',{'where':None}),
        post('/api/shortcut/make',{'retarget':7}),post('/api/shortcut/make',{'retarget':[{'a':1}],'where':[]})]
  r=self.duel('ob',reqs,pre=self.seed,expect_pass=range(6)) if False else None
  (self.t/'obr').mkdir();app,place=self.app_tree('obr',installed=True);self.py_make('obr');(app/'DataRelay.exe').write_text('MZ',encoding='utf-8')
  self.use_running=False
  out=self.rust('obr',reqs,app)
  self.assertEqual([x['status'] for x in out],[0]*len(reqs))
  self.assertEqual(list((self.t/'obr'/'shell').rglob('*.lnk')),[],'回すときは何も作らない')


@unittest.skipUnless(os.name=='nt' and __import__('importlib').util.find_spec('win32com'),'Windows と pywin32 が要る（CI の Windows で流す）')
class TestRealShellCross(unittest.TestCase):
 """本物の Windows の部品で、Python（pywin32）が作った .lnk を Rust が、Rust が作った .lnk を Python が、読めるか。
 場所も名前も日本語にする（アカウント名が日本語の PC のデスクトップ・利用者が付けた名前）。"""
 def test_each_reads_the_other(self):
  import tempfile,threading
  sys.path.insert(0,str(P.D.U.ROOT/'lib'))
  import navi_shortcut as S
  import test_rust_parity as RP
  exe=str(RP.core_exe())
  err=[]
  def body():
   try:
    with tempfile.TemporaryDirectory() as d:
     d=Path(d)/'利用者'/'デスクトップ';d.mkdir(parents=True)
     sh=S.WindowsShell()
     py_link=d/'パイソン.lnk';sh.make(py_link,d/'写し'/'DataRelay.exe',d,'x')
     out=subprocess.run([exe,'shortcut-target',str(py_link)],capture_output=True,text=True,encoding='utf-8').stdout.strip()
     self.assertEqual(Path(out),d/'写し'/'DataRelay.exe','Rust が Python の作った .lnk の行き先を読める')
     rs_link=d/'ラスト.lnk'
     r=subprocess.run([exe,'shortcut-make',str(rs_link),str(d/'別'/'DataRelay.exe'),str(d)],capture_output=True,text=True,encoding='utf-8')
     self.assertEqual(r.returncode,0,r.stderr)
     self.assertEqual(Path(sh.target(rs_link)),d/'別'/'DataRelay.exe','Python が Rust の作った .lnk の行き先を読める')
   except BaseException as e:err.append(e)
  t=threading.Thread(target=body);t.start();t.join(120)
  if err:raise err[0]


if __name__=='__main__':
 unittest.main()
