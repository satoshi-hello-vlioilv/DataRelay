"""ユーザーごとのデータの置き場（GET・POST /api/users-root。desktop/core/src/usersroot.rs・段 R1）が、Python（lib/navi_web.py）と同じ結果になるか。

書き込む（置き場の config\\install.json・ユーザーのフォルダーの写し）ので、リポジトリそのものではなく、試験ごとの小さなアプリの場所
（app.py・lib・templates・config の写し）と配布の置き場を作り、config\\local.json でその置き場を指す。片方を Python、片方を Rust が受け持ち、
同じ問い合わせを同じ順で流して、答えと、置き場に残った物（install.json の中身・写されたユーザーのフォルダー）を比べる。
実行: python -m unittest tests.test_rust_usersroot -v
"""
import json,os,shutil,subprocess,sys,unittest
from pathlib import Path

sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import test_rust_save  # noqa: E402
import test_rust_writes as W  # noqa: E402
from test_rust_config import MAKE,full_cfg  # noqa: E402
from test_rust_paths import ref_python  # noqa: E402

post,NOW,ASK,ROOT=W.post,W.NOW,W.ASK,test_rust_save.ROOT


def get(path):return {'method':'GET','path':path,'body':''}


class UsersRootParityTest(unittest.TestCase):
 setUpClass=classmethod(test_rust_save.SaveParityTest.setUpClass.__func__)
 tearDownClass=classmethod(test_rust_save.SaveParityTest.tearDownClass.__func__)
 paths,twin=(getattr(test_rust_save.SaveParityTest,k) for k in ('paths','twin'))

 def env(self,name):
  e=test_rust_save.SaveParityTest.env(self,name)
  me=getattr(self,'me','tester')
  e.update(USERNAME=me,USER=me);e.pop('NAVI_DATA_ROOT',None)
  if me=='tester':e['NAVI_DATA_ROOT']=str(self.t/name/'data')   # alice のときは環境で決めない（ユーザーごとのデータを使う形）
  return e

 def app_tree(self,name,installed=False):
  """小さなアプリの場所（Python の BASE にも Rust の --base にもなる）と、配布の置き場。"""
  top=self.t/name;app=top/'app';place=top/'place'
  app.mkdir(parents=True);place.mkdir(parents=True)
  shutil.copy2(ROOT/'app.py',app/'app.py')
  for d in ('lib','templates','static'):shutil.copytree(ROOT/d,app/d,ignore=shutil.ignore_patterns('__pycache__'))
  (app/'config').mkdir()
  for f in (ROOT/'config').iterdir():
   if f.is_file() and f.name not in ('update.json','local.json','install.json'):shutil.copy2(f,app/'config'/f.name)
  (app/'config'/'local.json').write_text(json.dumps({'update_dir':str(place)}),encoding='utf-8')
  if installed:(app/'config'/'install.json').write_text('{}',encoding='utf-8')   # 配布の置き場から写したアプリ
  users=place/'users'
  for u in ('alice','bob'):
   (users/u/'Config').mkdir(parents=True);(users/u/'data.json').write_text('{}',encoding='utf-8');(users/u/'Config'/'x.txt').write_text(u,encoding='utf-8')
  (users/'noise').mkdir()
  return app,place

 def py(self,name,reqs,app):
  r=subprocess.run([ref_python(),'-c',ASK,str(app),NOW],input=json.dumps(reqs,ensure_ascii=False),env=self.env(name),cwd=str(app),capture_output=True,text=True,encoding='utf-8',timeout=300)
  if r.returncode:raise AssertionError(r.stderr[-3000:])
  return json.loads(r.stdout.strip().split('\n')[-1])

 def rust(self,name,reqs,app):
  lines=''.join(json.dumps({'method':q['method'],'path':q['path'],'query':'','body':q.get('body',''),'headers':{'Content-Type':q.get('type','application/json')}},ensure_ascii=False)+'\n' for q in reqs)
  import time
  t0=time.time()
  r=subprocess.run([str(self.exe),'answer','--base',str(app)],input=lines,env=dict(self.env(name),DATARELAY_FIXED_NOW=NOW),cwd=str(app),capture_output=True,text=True,encoding='utf-8',timeout=120)
  # 失敗の文に添える手がかり（Rust の呼び出しの引数・終了コード・実行時間・標準出力の先頭と末尾。挙動は変えない）
  self.rust_trace=f'引数={[str(self.exe),"answer","--base",str(app)]} 終了コード={r.returncode} 時間={time.time()-t0:.2f}秒 問い={len(reqs)} 標準出力={len(r.stdout)}字 先頭={r.stdout[:200]!r} 末尾={r.stdout[-200:]!r}'
  self.rust_stderr=r.stderr   # これまで入れておらず、失敗の文の「rust stderr」は常に空だった
  if r.returncode:raise AssertionError(r.stderr[-3000:])
  return [json.loads(x) for x in r.stdout.split('\n') if x.strip()]

 def mask(self,v,name,side):
  text=json.dumps(v,ensure_ascii=False)
  for form in {str(self.t/(name+side)),str((self.t/(name+side)).resolve())}:
   for n in (2,4):text=text.replace(form.replace('\\','\\'*n),'<E>')
  # Windows では値が %USERPROFILE%\\… の形に直るので、側ごとのフォルダーの名前だけが残る。名前そのものも印にする
  text=text.replace(name+side,'<S>')
  return json.loads(text)

 def tree(self,place):
  """置き場に残った物（install.json の中身・ユーザーのフォルダーの名前と中身）。"""
  out={}
  for f in sorted(Path(place).rglob('*')):
   if f.is_file():
    out[f.relative_to(place).as_posix()]=json.loads(f.read_text(encoding='utf-8')) if f.name=='install.json' else f.read_text(encoding='utf-8')
  return out

 def run_both(self,reqs,name,extra_dirs=()):
  for side in ('py','rs'):
   (self.t/(name+side)).mkdir()
  apps={s:self.app_tree(name+s) for s in ('py','rs')}
  # Python は設定の DB が要る（受け口は設定を読む）。Rust も同じ写しを読む
  base=name+'base';self.t.joinpath(base).mkdir(exist_ok=True)
  for s in ('py','rs'):
   self.py_make(name+s)
  py=self.py(name+'py',reqs,apps['py'][0]);rs=self.rust(name+'rs',reqs,apps['rs'][0])
  return py,rs,apps

 def py_make(self,name):
  r=subprocess.run([ref_python(),'-c',MAKE,str(ROOT)],input=json.dumps({'cfg':full_cfg(''),'sql':[]},ensure_ascii=False),env=self.env(name),cwd=str(ROOT),capture_output=True,text=True,encoding='utf-8',timeout=300)
  if r.returncode:raise AssertionError(r.stderr[-3000:])

 def test_users_root(self):
  new=lambda s:str(self.t/('urS'.replace('S','')+s)/'newusers')
  reqs=[get('/api/users-root')]
  # 新しい置き場の名前は、試験の側ごとの場所の下にする（本文へ書く値なので、側ごとに組み立てる）
  def seq(side):
   n=str(self.t/('ur'+side)/'newusers');file_=str(self.t/('ur'+side)/'app'/'app.py')
   return [get('/api/users-root'),post('/api/users-root',{'value':n,'dry':True}),post('/api/users-root',{'value':'  '+n+'  ','dry':1}),
           post('/api/users-root',{'dry':True}),post('/api/users-root',{'value':''}),post('/api/users-root',{'value':file_,'dry':True}),
           post('/api/users-root',{'value':n}),get('/api/users-root'),post('/api/users-root',{'value':n}),
           post('/api/users-root',{'value':''}),get('/api/users-root'),post('/api/users-root','null'),
           post('/api/users-root',{'value':file_}),post('/api/users-root',{'value':str(Path.home()/'datarelay_users_probe'),'dry':True}),
           post('/api/users-root',{'value':n,'dry':0}),post('/api/users-root',{'value':n,'dry':False}),get('/api/users-root'),post('/api/users-root',{'value':''})]
  for side in ('py','rs'):(self.t/('ur'+side)).mkdir()
  apps={s:self.app_tree('ur'+s) for s in ('py','rs')}
  for s in ('py','rs'):self.py_make('ur'+s)
  py=self.py('urpy',seq('py'),apps['py'][0]);rs=self.rust('urrs',seq('rs'),apps['rs'][0])
  reqs=seq('py')
  for i,(q,p,x) in enumerate(zip(reqs,py,rs)):
   what=f'{i}: {q["method"]} {q["path"]} {q.get("body","")[:100]}'
   self.assertNotEqual(x['status'],0,f'Rust が答えなかった: {what}')
   a,b=[(r['status'],json.loads(r['body'])) for r in (x,p)]
   for r,side,v in ((x,'rs',a),(p,'py',b)):
    if isinstance(v[1],dict) and isinstance(v[1].get('copied'),list):v[1]['copied']=sorted(v[1]['copied'])
   self.assertEqual(self.mask(a,'ur','rs'),self.mask(b,'ur','py'),what)
  self.assertEqual(self.mask(self.tree(apps['rs'][1]),'ur','rs'),self.mask(self.tree(apps['py'][1]),'ur','py'),'置き場に残った物が違う')
  r=[json.loads(x['body']) for x in py]
  # 見本が中身を持っていること
  self.assertEqual((r[0]['ok'],r[0]['users'],r[0]['name'],r[0]['inUse']),(True,['alice','bob'],'tester',False));self.assertTrue(r[0]['mine'].endswith('tester'))
  self.assertEqual((r[1]['dry'],r[1]['reachable'],r[1]['same']),(True,True,False));self.assertFalse(r[5]['reachable']);self.assertTrue(r[3]['same'],'値なし＝既定の置き場のまま')
  self.assertEqual((r[6]['changed'],r[6]['copied'].__len__()),(True,2));self.assertEqual(r[8]['changed'],False,'同じ場所なら何もしない')
  self.assertEqual((py[12]['status'],r[12]['ok']),(400,False),'届かない置き場は保存しない');self.assertTrue(r[13]['dry']);self.assertEqual(r[14]['changed'],True,'dry が偽なら実際に変える');self.assertEqual(r[15]['changed'],False)
  self.assertEqual(r[7]['configured'].endswith('newusers'),True);self.assertEqual(r[10]['configured'],'','空にすると既定へ戻る')

 def test_in_use_and_restart(self):
  """ユーザーごとのデータを使っている写し（環境で決めていない）は、置き場を変えると開き直しが要る（restart）。"""
  self.me='alice'
  try:
   (self.t/'uipy').mkdir();(self.t/'uirs').mkdir()
   apps={s:self.app_tree('ui'+s,installed=True) for s in ('py','rs')}
   for s in ('py','rs'):self.py_make('ui'+s)
   seq=lambda side:[get('/api/users-root'),post('/api/users-root',{'value':str(self.t/('ui'+side)/'moved')})]
   py=self.py('uipy',seq('py'),apps['py'][0]);rs=self.rust('uirs',seq('rs'),apps['rs'][0])
   for i,(p,x) in enumerate(zip(py,rs)):
    self.assertNotEqual(x['status'],0);self.assertEqual(self.mask((x['status'],json.loads(x['body'])),'ui','rs'),self.mask((p['status'],json.loads(p['body'])),'ui','py'),str(i))
   r=[json.loads(x['body']) for x in py]
   self.assertEqual((r[0]['inUse'],r[0]['source']),(True,'user'));self.assertTrue(r[1]['restart'])
  finally:del self.me

 def test_python_only_bodies(self):
  """並び・辞書の値は、Python の字の書き方が決まらないので、Rust は書かずに回す（置き場にも触らない）。"""
  (self.t/'upy').mkdir();app,place=self.app_tree('up');self.py_make('up')
  before=self.tree(place)
  out=self.rust('up',[post('/api/users-root',{'value':['x']}),post('/api/users-root',{'value':{'a':1}}),post('/api/users-root',{'value':['x'],'dry':True})],app)
  self.assertEqual([x['status'] for x in out],[0,0,0]);self.assertEqual(self.tree(place),before)

 def test_non_dict_body_is_a_decided_failure(self):
  """段 6: 本文が辞書でない真の値（並び・字・数・真）は、Python が `.get` で落ちる（500）。Rust は回さず、決めた 500 の答えを返す。
  試験は「決めた答え」で固定する（Python の Flask の HTML の頁とは文が違う）。偽の値（空の並び・0・null）は空の辞書として扱うので、ここには入れない。"""
  qs=[post('/api/users-root',b) for b in ('[1]','"abc"','5','true')]
  py,rs,apps=self.run_both(qs,'nd')
  self.assertEqual([x['status'] for x in py],[500]*4,'前提: Python は辞書でない本文で落ちる（500）')
  self.assertEqual([x['status'] for x in rs],[500]*4)
  for x in rs:self.assertEqual(json.loads(x['body']),{'ok':False,'error':'問い合わせの本文が辞書ではありません'})
  self.assertEqual(self.mask(self.tree(apps['rs'][1]),'nd','rs'),self.mask(self.tree(apps['py'][1]),'nd','py'),'置き場にも触らない（Python と同じく何も変えない）')

if __name__=='__main__':
 unittest.main()
