"""ユーザーごとのデータの置き場（GET・POST /api/users-root。desktop/core/src/usersroot.rs・段 R1）が、Python（lib/navi_web.py）と同じ結果になるか。

書き込む（置き場の config\\install.json・ユーザーのフォルダーの写し）ので、リポジトリそのものではなく、試験ごとの小さなアプリの場所
（app.py・lib・templates・config の写し）と配布の置き場を作り、config\\local.json でその置き場を指す。片方を Python、片方を Rust が受け持ち、
同じ問い合わせを同じ順で流して、答えと、置き場に残った物（install.json の中身・写されたユーザーのフォルダー）を比べる。
実行: python -m unittest tests.test_rust_usersroot -v
"""
import hashlib,json,os,re,shutil,subprocess,sys,time,unittest
from pathlib import Path

sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import test_rust_save  # noqa: E402
import test_rust_writes as W  # noqa: E402
from test_rust_config import MAKE,full_cfg  # noqa: E402
from test_rust_paths import ref_python  # noqa: E402
import golden  # noqa: E402
import materials  # noqa: E402

post,NOW,ASK,ROOT=W.post,W.NOW,W.ASK,test_rust_save.ROOT


def get(path):return {'method':'GET','path':path,'body':''}


class UsersRootParityTest(unittest.TestCase):
 setUpClass=classmethod(test_rust_save.SaveParityTest.setUpClass.__func__)
 tearDownClass=classmethod(test_rust_save.SaveParityTest.tearDownClass.__func__)
 paths,twin=(getattr(test_rust_save.SaveParityTest,k) for k in ('paths','twin'))

 # --- 段 9e: Python 側の答え・置き場の残りを、写し取った答えで置き換える道具（この群の継ぎ先の試験すべてが借りる） ---
 # 写しの置き場は、継いだ試験ファイルごと（tests/parity/expected/<試験ファイル名>.json.gz）。鍵は、Python の答えを決める頼みの全部:
 # 問い合わせの並び・環境変数（置き場の指し方・利用者名など）・Python が動く前の置き場の中身・設定の材料（cfg・sql・旗）・流す台本。
 # 材料の設定の写し（SQLite）は Python が作る（py_make）が、Python 側の答えは写しを読むので、Python 側の材料づくりは写しを使うときは省く（Rust 側は作る）。
 GOLD_CODE=('app.py','lib','templates','static')   # 置き場の外の、アプリの写し（コードは頼みに入れない。変えたら取り直す）
 GOLD_ENV=('DATARELAY_RUNNER','DATARELAY_FAKE_SHELL','DATARELAY_EXE','NAVI_LOCAL_ROOT','NAVI_DATA_ROOT','NAVI_CONFIG_DIR','NAVI_SECRET_FILE','USERNAME','USER','COMPUTERNAME')

 def gmod(self):return type(self).__module__.split('.')[-1]

 def gold_on(self):return golden.use_gold(self.gmod())

 def gold_salt(self):return ASK

 def gold_body(self,p):
  """Python の答えの本文（JSON ならその値。読めなければ状態だけ）。"""
  try:return json.loads(p['body'])
  except ValueError:return {'_status':p['status']}

 def gold_env(self,name):
  e=self.env(name+'py');keep={k:e[k] for k in self.GOLD_ENV if k in e and not golden.inherited_env(k,e[k])}
  for k in ('HOME','USERPROFILE'):
   if str(e.get(k,'')).startswith(str(self.t)):keep[k]=e[k]
  return keep

 def gold_sha(self,p,top):
  """ファイルの中身の控え。一時フォルダーの道は <T> に直し、いまに近い数（名乗りの時刻など）は、いまからの時間数に直す（流すたびに鍵が変わらないように）。"""
  b=p.read_bytes()
  try:text=b.decode('utf-8')
  except UnicodeDecodeError:return golden.bytes_sha(b)
  text=golden.tok(text,top,self.t)
  if p.suffix=='.json':
   now=time.time()
   def near(x):
    if isinstance(x,dict):return {k:near(v) for k,v in x.items()}
    if isinstance(x,list):return [near(v) for v in x]
    if isinstance(x,(int,float)) and not isinstance(x,bool) and abs(x-now)<40*86400:return f'<now{round((x-now)/3600)}h>'
    if isinstance(x,str):   # 持ち出しのたびに変わる書き出しの時刻と、振り直す id（乱数）
     return re.sub(r'[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}|[0-9a-f]{32}','<id>',re.sub(r'\d{4}-\d\d-\d\d[T ]\d\d:\d\d:\d\d(\.\d+)?','<time>',x))
    return x
   try:text=json.dumps(near(json.loads(text)),ensure_ascii=False,sort_keys=True)
   except ValueError:pass
  return golden.text_sha(text)

 def gold_fs(self,top):
  """Python が動く前の置き場の中身の控え（相対の名前と中身。設定の写し・コード・Python が自分で書く置き場は数えない）。"""
  top=Path(top);out=[]
  for p in sorted(top.rglob('*'),key=lambda q:q.relative_to(top).parts):   # 大小文字を区別して部品で並べる（Windows の Path の並びは区別しない）
   rel=p.relative_to(top);parts=rel.parts
   if parts[0] in ('local','data','s.json'):continue
   if parts[0]=='app' and len(parts)>1 and (parts[1] in self.GOLD_CODE or (parts[1]=='config' and parts[-1] not in ('local.json','install.json'))):continue
   if p.suffix=='.sqlite3' or p.name.endswith(('-wal','-shm','-journal')):continue
   name=rel.as_posix().replace(f'.{os.getpid()}.','.<pid>.')   # 書きかけの名前に入る、この試験のプロセス番号
   if p.is_dir():out.append([name+'/',''])
   elif p.is_file():out.append([name,self.gold_sha(p,top)])
  return out

 def gold_inputs(self,reqs):
  """問い合わせが指す、置き場の外のファイル（配布の zip など）の中身の控え。zip は、中の名前と中身（zip の中の時刻は流すたびに変わる）で控える。"""
  seen={}
  def walk(v):
   if isinstance(v,dict):[walk(x) for x in v.values()]
   elif isinstance(v,list):[walk(x) for x in v]
   elif isinstance(v,str) and len(v)<500:
    try:p=Path(v)
    except (OSError,ValueError):return
    try:ok=p.is_absolute() and p.is_file()
    except OSError:return
    if ok and str(self.t) in str(p) and p.parent.name.startswith(('zips','zips2','zips3')):seen[v]=p
  for q in reqs:
   try:walk(json.loads(q.get('body') or 'null'))
   except ValueError:pass
  out=[]
  for v,p in sorted(seen.items()):
   import zipfile
   if zipfile.is_zipfile(p):
    with zipfile.ZipFile(p) as z:h=hashlib.sha256(json.dumps([[i.filename,hashlib.sha256(z.read(i)).hexdigest()] for i in z.infolist()]).encode()).hexdigest()[:16]
   else:h=hashlib.sha256(p.read_bytes()).hexdigest()[:16]
   out.append([golden.tok(v,self.t),h])
  return out

 def gold_case(self,name,reqs,**mat):
  """Python の答えを決める頼み。Python が動く前（py_make の前でも後でも、同じ中身になる）に呼ぶ。"""
  case={'reqs':reqs,'env':self.gold_env(name),'fs':self.gold_fs(self.t/(name+'py')),'inputs':self.gold_inputs(reqs),'mat':mat,'flags':{k:getattr(self,k,None) for k in ('use_running','free_data','runner_off','fake_home','shared_setting')}}
  self.__dict__.setdefault('gcases',{})[name]=case
  return case

 def gold_side(self,name,tag,live):
  """Python 側で流したあとの値（答え・置き場の残り・設定の中身）。写しが使えるときは Python を流さずに写しを返す。live は、比べる形に直した値を返す。"""
  return golden.answer(self.gmod(),tag,self.gcases[name],self.t,live,salt=self.gold_salt())

 def gold_answers(self,name,reqs,live):
  """Python の答えの並び。1 件ずつ {'m': 比べる形（印〈mask〉を当てた値）, 'b': 試験が中身を確かめるときの本文}。
  mask が [状態, 本文] の形を返す試験は、本文も印を当てた物（流すたびに変わる値を含まない）。ほかの形を返す試験（accdb）は、素の本文。"""
  def one(p):
   body=self.gold_body(p);m=self.mask((p['status'],body),name,'py')
   pair=isinstance(m,(list,tuple)) and len(m)==2 and m[0]==p['status']
   return {'m':m,'b':m[1] if pair else body}
  return self.gold_side(name,'ans',lambda:[one(p) for p in live()])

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
  live=not self.gold_on()   # 写しを使うときは Python を流さないので、Python のソースは要らない。配る zip と同じ形（中身の無い app.py と、版の印の lib/navi_version.py）を置く
  if live:shutil.copy2(ROOT/'app.py',app/'app.py')
  else:(app/'app.py').write_text('# 目印\n',encoding='utf-8')
  skip=lambda d,names:[n for n in names if n=='__pycache__' or (not live and n.endswith('.py') and n!='navi_version.py')]
  for d in ('lib','templates','static'):shutil.copytree(ROOT/d,app/d,ignore=skip)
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

 def py_root(self,name,reqs,app,place):
  """この試験の Python 側: 答えの並びと、置き場に残った物（印つき）。写しがあれば Python を起こさない（段 9l。鍵は問い合わせと、置き場の名前・利用者）。
  この PC のホームの場所は、流す人で違うので <HOME> にして写す。"""
  home=json.dumps(str(Path.home()))[1:-1]
  out=lambda v:json.loads(json.dumps(v,ensure_ascii=False).replace(home,'<HOME>'));back=lambda v:json.loads(json.dumps(v,ensure_ascii=False).replace('<HOME>',home))
  nest=lambda ps,f:[dict(p,body=json.dumps(f(json.loads(p['body'])),ensure_ascii=False)) if p['status']!=500 else {'status':500,'body':''} for p in ps]
  inner=[dict(q,body=json.dumps(out(json.loads(q['body'])),ensure_ascii=False)) if q.get('body') else q for q in reqs]
  def live():
   ans=self.py(name,reqs,app);return {'ans':nest(ans,out),'tree':out(self.mask(self.tree(place),name[:-2],'py'))}
  v=golden.answer(self.gmod(),'root',{'name':name,'reqs':inner,'me':getattr(self,'me','tester')},self.t,live,salt=ASK)
  return nest(v['ans'],back),back(v['tree'])

 def run_both(self,reqs,name,extra_dirs=()):
  for side in ('py','rs'):
   (self.t/(name+side)).mkdir()
  apps={s:self.app_tree(name+s) for s in ('py','rs')}
  # Python は設定の DB が要る（受け口は設定を読む）。Rust も同じ写しを読む
  base=name+'base';self.t.joinpath(base).mkdir(exist_ok=True)
  for s in ('py','rs'):
   self.py_make(name+s)
  (py,left),rs=self.py_root(name+'py',reqs,*apps['py']),self.rust(name+'rs',reqs,apps['rs'][0])
  return py,rs,apps,left

 def py_make(self,name,cfg=None,sql=()):
  """材料の設定の写し（基本の設定）。段 9f: 写し取った材料が使える Linux では、Python を起こさず標準の sqlite3 で置く（tests/materials.py）。"""
  def live(code,n,stdin,*args):
   r=subprocess.run([ref_python(),'-c',code,str(ROOT)],input=stdin,env=self.env(n),cwd=str(ROOT),capture_output=True,text=True,encoding='utf-8',timeout=300)
   if r.returncode:raise AssertionError(r.stderr[-3000:])
   return json.loads(r.stdout.strip().splitlines()[-1]) if r.stdout.strip() else None
  materials.gold_py(self,MAKE,name,json.dumps({'cfg':cfg or full_cfg(''),'sql':list(sql)},ensure_ascii=False),(),True,live)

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
  py,left=self.py_root('urpy',seq('py'),*apps['py']);rs=self.rust('urrs',seq('rs'),apps['rs'][0])
  reqs=seq('py')
  for i,(q,p,x) in enumerate(zip(reqs,py,rs)):
   what=f'{i}: {q["method"]} {q["path"]} {q.get("body","")[:100]}'
   self.assertNotEqual(x['status'],0,f'Rust が答えなかった: {what}')
   a,b=[(r['status'],json.loads(r['body'])) for r in (x,p)]
   for r,side,v in ((x,'rs',a),(p,'py',b)):
    if isinstance(v[1],dict) and isinstance(v[1].get('copied'),list):v[1]['copied']=sorted(v[1]['copied'])
   self.assertEqual(self.mask(a,'ur','rs'),self.mask(b,'ur','py'),what)
  self.assertEqual(self.mask(self.tree(apps['rs'][1]),'ur','rs'),left,'置き場に残った物が違う')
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
   py,_=self.py_root('uipy',seq('py'),*apps['py']);rs=self.rust('uirs',seq('rs'),apps['rs'][0])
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
  py,rs,apps,left=self.run_both(qs,'nd')
  self.assertEqual([x['status'] for x in py],[500]*4,'前提: Python は辞書でない本文で落ちる（500）')
  self.assertEqual([x['status'] for x in rs],[500]*4)
  for x in rs:self.assertEqual(json.loads(x['body']),{'ok':False,'error':'問い合わせの本文が辞書ではありません'})
  self.assertEqual(self.mask(self.tree(apps['rs'][1]),'nd','rs'),left,'置き場にも触らない（Python と同じく何も変えない）')

if __name__=='__main__':
 unittest.main()
