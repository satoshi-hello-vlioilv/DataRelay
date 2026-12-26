"""サーバー版（desktop/server。DataRelay）を本物のまま起こし、HTTP で確かめる。

- 開けるのは、ログインした利用者と、サーバー本体で鍵つきの URL から開いた人だけ（宛先の名前・送り元も確かめる）
- できることは役割で決まる。変える・止めると、次の問い合わせから効く。だれが何をしたかが残る
- はじめは 127.0.0.1 だけで待つ（ほかの PC からは届かない）。サーバーの PC で決めると、社内のほかの PC からも、ログインして使える
- 画面・設定・抽出（本物のワーカー）・ダウンロードが動く
- 窓だけができる操作は、使えないと答える
- できたファイルは「見る人」から受け取れる。渡すのは対象の出力だけ（サーバーの置き場の物・ほかの場所は渡さない）
- 窓で起こすと、閉じても動き続け、「サーバーを終える」で終わる
- 止めると、同じ置き場でまた起こせる。同じ置き場では 2 つ動かない
- 初めての置き場では、自動実行を止めた状態で始まる（デスクトップ版と二重に走らない）
- 配る zip を展開したフォルダーだけで動く
- 同じ PC のデスクトップ版から、登録内容と自動実行を移せる。同じ予定は、両方では動かない
- 新しい版へ替え、前の版へ戻せる。ほかの PC からは、公開されている版だけ。動かない版へは替えず、替えたあとで動かなければ、前の版が起きる
実行: python -m unittest tests.test_server -v
"""
import base64,contextlib,hashlib,http.client,http.server,io,ipaddress,json,os,pathlib,re,shlex,shutil,signal,socket,struct,subprocess,sys,tempfile,threading,time,unittest,urllib.parse,zipfile

ROOT=pathlib.Path(__file__).resolve().parent.parent
NAME='DataRelay'+('.exe' if os.name=='nt' else '')


def server_exe():
 """いちばん新しく作った物（debug／release＝配る設定）。"""
 found=[p for k in ('debug','release') for p in [ROOT/'desktop'/'target'/k/NAME] if p.is_file()]
 return max(found,key=lambda p:p.stat().st_mtime) if found else None


def free_port():
 with socket.socket() as s:
  s.bind(('127.0.0.1',0));return s.getsockname()[1]


def my_addresses():
 """この PC の、127.0.0.1 ではない番号（ほかの PC から来たのと同じ道で試すため）。"""
 found=[a[4][0] for a in socket.getaddrinfo(socket.gethostname(),None,socket.AF_INET)]
 if os.name!='nt':found+=subprocess.run(['hostname','-I'],capture_output=True,text=True).stdout.split()
 found+=filter(None,os.environ.get('DATARELAY_TEST_ADDRESS','').split(','))
 return sorted({ip for ip in found if ':' not in ip and not ip.startswith('127.')})


class Place:
 """試験の置き場。片づけは、できるだけ行い、できなくても試験は落とさない。
 窓を閉じたあとも、WebView2 の子のプロセスが少しのあいだファイルを書いている。Python 3.12 の TemporaryDirectory(ignore_cleanup_errors=True) は、
 そのときの Windows のエラー（権限を戻せない）を外へ出すので、使わない。"""
 def __init__(self):self.name=tempfile.mkdtemp()
 def __enter__(self):return self.name
 def __exit__(self,*_):self.cleanup()
 def cleanup(self):
  for _ in range(20):
   shutil.rmtree(self.name,ignore_errors=True)
   if not os.path.exists(self.name):return
   time.sleep(.1)


class Server:
 def __init__(self,home,port=None,exe=None,env=None):
  """exe を渡すと、それを使い、アプリのフォルダーも教えない（exe の場所から探させる）。"""
  self.port=port or free_port();self.cookie=None
  flags=subprocess.CREATE_NEW_PROCESS_GROUP if os.name=='nt' else 0
  self.p=subprocess.Popen([str(exe or server_exe()),'--headless','--port',str(self.port),'--home',str(home),*([] if exe else ['--program',str(ROOT)])],
   stdout=subprocess.PIPE,stderr=subprocess.STDOUT,creationflags=flags,env=env)
  self.lines=[];self.key=None;ready=threading.Event()
  def read():
   for raw in self.p.stdout:
    line=raw.decode('utf-8','replace');self.lines.append(line)
    m=re.search(r'\?key=(\w+)',line)
    if m:self.key=m[1];ready.set()
   ready.set()
  self.reader=threading.Thread(target=read,daemon=True);self.reader.start()
  ready.wait(30)
  if not self.key:
   self.stop();raise AssertionError('起動できません: '+''.join(self.lines))
  # 鍵つきの URL で開いた人（サーバー本体）の印
  self.cookie=self.token(self.ask('GET',f'/?key={self.key}',cookie=None,origin=None))

 def ask(self,method,path,body=None,**over):
  """over: host・origin・cookie（None なら付けない）・at（つなぐ番号）。"""
  at=over.pop('at','127.0.0.1')
  h={'Host':f'{at}:{self.port}','Origin':f'http://{at}:{self.port}','Cookie':self.cookie}
  h.update({k.title():v for k,v in over.items()})
  c=http.client.HTTPConnection(at,self.port,timeout=30)
  try:
   c.putrequest(method,path,skip_host=True)
   data=b'' if body is None else body if isinstance(body,bytes) else json.dumps(body).encode()
   for k,v in h.items():
    if v is not None:c.putheader(k,v)
   if data:c.putheader('Content-Type','application/x-www-form-urlencoded' if isinstance(body,bytes) else 'application/json')
   c.putheader('Content-Length',str(len(data)));c.endheaders(data)
   r=c.getresponse();got={}
   for k,v in r.getheaders():got[k.lower()]='\n'.join(filter(None,(got.get(k.lower()),v)))   # クッキーは 2 つ届くことがある
   return r.status,got,r.read()
  finally:c.close()

 def json(self,method,path,body=None,**over):
  s,_,b=self.ask(method,path,body,**over);return s,json.loads(b)

 @staticmethod
 def token(answer):
  """答えのクッキー（印）。渡されなければ None。"""
  m=re.match(r'(datarelay_login_\d+=\w+);',answer[1].get('set-cookie',''));return m and m[1]

 def login(self,name,password,**over):
  """ログインの頁から送る。(番号, 印)。"""
  r=self.ask('POST','/login',urllib.parse.urlencode({'name':name,'password':password}).encode(),cookie=None,**over);return r[0],self.token(r)

 def person(self,name,role,password='password-1'):
  """利用者を足してログインする。(番号, 印)。"""
  s,b=self.json('POST','/api/server/accounts',{'name':name,'role':role,'password':password})
  if s!=200:raise AssertionError(b)
  return b['account']['id'],self.login(name,password)[1]

 def stop(self):
  if self.p.poll() is None:
   # Windows の exe は黒い画面を持たないので、Ctrl+C が届かない。窓の「サーバーを終える」と同じ道で終える
   if os.name=='nt' and self.cookie:self.ask('POST','/api/shutdown-app')
   else:self.p.send_signal(signal.SIGTERM if os.name=='nt' else signal.SIGINT)
   try:self.p.wait(40)
   except subprocess.TimeoutExpired:self.p.kill();self.p.wait()
  self.reader.join(5)
  # Windows では、起こした子にも出力の管が渡る。子が残っていると読み終わらず、閉じるのを待つと固まるので、そのままにする
  if not self.reader.is_alive():self.p.stdout.close()
  return self.p.returncode


class ServerTest(unittest.TestCase):
 @classmethod
 def setUpClass(cls):
  if not server_exe():raise AssertionError(f'サーバー（desktop/target/debug/{NAME}）がありません。先に `cd desktop && cargo build --locked` を流してください')
  cls.tmp=Place();cls.home=pathlib.Path(cls.tmp.name)/'home'
  cls.s=Server(cls.home)

 @classmethod
 def tearDownClass(cls):
  cls.s.stop();cls.tmp.cleanup()

 def test_the_key_becomes_a_cookie_and_leaves_the_address(self):
  s,h,_=self.s.ask('GET',f'/?key={self.s.key}',cookie=None,origin=None)
  self.assertEqual((s,h['location']),(303,'/'))
  for word in ('HttpOnly','SameSite=Strict'):self.assertIn(word,h['set-cookie'])
  self.assertNotIn(self.s.key,h['set-cookie'])
  s,h,b=self.s.ask('GET','/',origin=None)
  self.assertEqual(s,200);self.assertIn('DataRelay',b.decode());self.assertIn("script-src 'self'",h['content-security-policy'])
  self.assertEqual(self.s.ask('GET','/static/app.js',origin=None)[0],200)

 def test_strangers_are_refused(self):
  for path in ('/','/api/config','/static/app.js','/?key=x'):
   self.assertEqual(self.s.ask('GET',path,cookie=None)[0],401,path)
  s,_,b=self.s.ask('GET','/',cookie=f'datarelay_login_{self.s.port}='+'0'*64)
  self.assertEqual((s,'app.js' in b.decode()),(401,False),'でたらめな印では、画面も出さない')
  self.assertEqual(self.s.ask('GET','/api/config',host=f'evil.example:{self.s.port}')[0],421)
  for origin in (None,'http://evil.example','null'):
   self.assertEqual(self.s.ask('POST','/api/run',{'job_ids':[]},origin=origin)[0],403,origin)

 def test_only_this_machine_can_reach_it(self):
  """127.0.0.1 以外の自分の住所では、つながらない（0.0.0.0 で待っていない）。"""
  for ip in my_addresses():
   with socket.socket() as c:
    c.settimeout(3)
    self.assertNotEqual(c.connect_ex((ip,self.s.port)),0,ip)

 def test_work_that_cannot_be_done_here_is_refused_in_words(self):
  for p in ('pick-file','pick-folder','open-path'):
   s,b=self.s.json('POST','/api/'+p,{});self.assertEqual((s,b['kind']),(501,'not_here'),p);self.assertTrue(b['error'],p)
  for m,p in (('POST','release/publish'),('POST','defaults/apply'),('GET','shortcut'),('GET','users-root'),('POST','restart-app')):
   self.assertEqual(self.s.json(m,'/api/'+p,*([{}] if m=='POST' else []))[0],404,'デスクトップ版だけの受け口は、もう無い: '+p)
  s,b=self.s.json('GET','/api/desktop-status')
  self.assertEqual((s,b['shell'],bool(b['exe'])),(200,'server',True))

 def test_only_the_server_itself_can_stop_it(self):
  """管理する人でも、ブラウザーからは終えられない。サーバー本体で開いた人（窓の前の人）は終えられる。"""
  with Place() as t:
   s=Server(pathlib.Path(t)/'home')
   try:
    _,boss=s.person('管理さん','manage')
    self.assertEqual(s.ask('POST','/api/shutdown-app',cookie=boss)[0],501)
    self.assertFalse(s.json('GET','/api/server/me')[1]['window'],'--headless は、窓を出していない')
    self.assertEqual(s.ask('POST','/api/shutdown-app')[0],200);self.assertEqual(s.p.wait(40),0)
   finally:s.stop()

 def test_a_job_runs_and_its_home_is_its_own(self):
  src=self.home.parent/'受注.csv';src.write_bytes('番号,品名\r\nA1,ボルト\r\nA2,ナット\r\n'.encode('cp932'))
  s,lay=self.s.json('POST','/api/text-layouts',{'name':'試験','mode':'delimited','delimiter':'comma','header_row':True,'encoding':'cp932',
   'columns':[{'name':'番号','field':1},{'name':'品名','field':2}]})
  self.assertEqual(s,200,lay)
  _,cfg=self.s.json('GET','/api/config')
  self.assertEqual(cfg['jobs'],[],'はじめは空（デスクトップ版の設定を持ち込まない）')
  cfg['jobs']=[{'id':'one','name':'試験','enabled':True,'source':'text','text_path':str(src),'layout_id':lay['layout']['id'],'rne':'','rne_path':'',
   'output_folder':str(self.home.parent/'out'),'output_format':'csv','output_file':'受注.csv','naming_mode':'fixed','schedules':[]}]
  self.assertEqual(self.s.json('PUT','/api/config',cfg)[0],200)
  s,q=self.s.json('POST','/api/run',{'job_ids':['one'],'parallel_lines':1});self.assertEqual((s,q['ok']),(200,True),q)
  out=self.home.parent/'out'/'受注.csv';end=time.time()+60
  while time.time()<end and not out.is_file():time.sleep(.2)
  self.assertTrue(out.is_file(),self.s.json('GET','/api/status')[1])
  self.assertIn('ボルト',out.read_bytes().decode('utf-8-sig','replace'))
  log=''.join(p.read_text('utf-8','replace') for p in (self.home/'logs').glob('*.log'))
  self.assertIn('SERVER_START',log);self.assertNotIn(self.s.key,log,'鍵を記録に残さない')

 def test_downloads_go_to_the_browser(self):
  s,h,b=self.s.ask('GET','/api/m-queries/export')
  self.assertEqual(s,200);self.assertTrue(h['content-disposition'].startswith('attachment'));self.assertTrue(b)


class PeopleTest(unittest.TestCase):
 """ログインと役割。"""
 @classmethod
 def setUpClass(cls):
  cls.tmp=Place();cls.home=pathlib.Path(cls.tmp.name)/'home'
  cls.s=Server(cls.home);cls.empty=cls.s.ask('GET','/',cookie=None)
  cls.who={r:cls.s.person(n,r) for r,n in (('view','見る 太郎'),('run','実行+次郎'),('edit','編集&三郎'),('manage','管理=四郎'))}

 @classmethod
 def tearDownClass(cls):
  cls.s.stop();cls.tmp.cleanup()

 def status(self,role,method,path,body=None):return self.s.ask(method,path,body,cookie=self.who[role][1])[0]

 def test_nobody_yet_says_how_to_begin(self):
  self.assertEqual(self.empty[0],401);self.assertIn('href="/first/name"',self.empty[2].decode(),'申し込みへ進める')

 def test_the_name_is_remembered_by_the_browser(self):
  h=self.s.ask('POST','/login',urllib.parse.urlencode({'name':'見る 太郎','password':'password-1'}).encode(),cookie=None)[1]
  name=re.search(r'datarelay_name_\d+=[^;]+',h['set-cookie'])[0]
  self.assertIn('value="見る 太郎"',self.s.ask('GET','/',cookie=name)[2].decode(),'次のログインで、名前を打たずに済む')

 def test_signing_in_and_out(self):
  s,_,b=self.s.ask('GET','/',cookie=None);self.assertEqual(s,401);self.assertIn('action="/login"',b.decode())
  for name,pw in (('見る 太郎','password-2'),('居ない人','password-1'),('','')):self.assertEqual(self.s.login(name,pw),(401,None),name)
  s,t=self.s.login('見る 太郎','password-1');self.assertEqual(s,303)
  s,b=self.s.json('GET','/api/server/me',cookie=t)
  self.assertEqual((s,b['name'],b['role'],b['local'],b['can']),(200,'見る 太郎','view',False,{'run':False,'edit':False,'manage':False}))
  self.assertEqual(self.s.ask('GET','/',cookie=t)[0],200)
  self.assertEqual(self.s.ask('POST','/login',b'name=x&password=y',cookie=None,origin='http://evil.example')[0],403,'よその頁からログインさせない')
  self.assertEqual(self.s.ask('POST','/logout',cookie=t)[0],303)
  self.assertEqual(self.s.ask('GET','/api/config',cookie=t)[0],401,'ログアウトのあとは、前の印を使えない')

 def test_guessing_is_made_to_wait(self):
  self.s.person('当てられる人','view')
  self.assertEqual([self.s.login('当てられる人','password-x')[0] for _ in range(6)],[401]*5+[429])
  self.assertEqual(self.s.login('当てられる人','password-1')[0],429,'正しくても、待つあいだは試さない')

 def test_each_role_reaches_only_its_own_work(self):
  asks=[('view','GET','/api/config',None),('view','GET','/api/status',None),('run','POST','/api/run',{'job_ids':['none']}),
   ('edit','GET','/api/bundle/info',None),('edit','GET','/api/m-queries/export',None),('manage','GET','/api/login',None),('manage','GET','/api/server/accounts',None),('manage','GET','/api/server/actions',None)]
  order=['view','run','edit','manage']
  for need,m,p,b in asks:
   for role in order:
    s=self.status(role,m,p,b);may=order.index(role)>=order.index(need)
    self.assertEqual(s!=403,may,(role,m,p,s))
  s,b=self.s.json('POST','/api/run',{},cookie=self.who['view'][1]);self.assertEqual((s,b['kind']),(403,'role'));self.assertIn('実行する人',b['error'])
  self.assertEqual(self.status('manage','GET','/api/no-such-thing'),404)

 def test_editors_change_jobs_but_not_the_common_settings(self):
  me=self.who['edit'][1];_,c=self.s.json('GET','/api/config',cookie=me)
  c['jobs']=[{'id':'e1','name':'編集の試し','enabled':False}]
  s,b=self.s.json('PUT','/api/config',c,cookie=me);self.assertEqual(s,200,b);c['settings_revision']=b['settings_revision']
  before=self.s.json('GET','/api/config')[1]
  s,b=self.s.json('PUT','/api/config',{**c,'navigator_api_dll':'D:\\x.dll'},cookie=me);self.assertEqual((s,b['kind']),(403,'role'))
  self.assertEqual(self.s.json('GET','/api/config')[1],before,'断った保存は、何も変えない')
  self.assertEqual(self.s.json('PUT','/api/config',{**c,'navigator_api_dll':'D:\\x.dll'},cookie=self.who['manage'][1])[0],200)

 def test_editors_hear_that_the_settings_moved_on(self):
  """直しているあいだに管理する人が共通設定を変えたら、「権限が無い」ではなく「版が違う」と断る（画面が合わせて送り直せる）"""
  me,boss=self.who['edit'][1],self.who['manage'][1];_,mine=self.s.json('GET','/api/config',cookie=me)
  s,_=self.s.json('PUT','/api/config',{**mine,'rne_folder':'D:\\rne'},cookie=boss);self.assertEqual(s,200)
  s,b=self.s.json('PUT','/api/config',mine,cookie=me);_,now=self.s.json('GET','/api/config')
  self.assertEqual((s,b.get('conflict'),b.get('settings_revision')),(409,True,now['settings_revision']),b)
  self.assertEqual(now['rne_folder'],'D:\\rne')
  # 版を偽っても・送らなくても、共通設定は変えられない
  for rev in (now['settings_revision']+1,None):
   self.assertEqual(self.s.json('PUT','/api/config',{**mine,'settings_revision':rev},cookie=me)[0],409,rev)
  self.assertEqual(self.s.json('GET','/api/config')[1],now)

 def test_the_status_tells_that_the_settings_moved_on(self):
  """画面が 1 秒おきに聞く状態に、設定の版が付く（開いたままの画面が、ほかの人の変更に気づく）"""
  rev=lambda:int(self.s.ask('GET','/api/status',cookie=self.who['view'][1])[1]['x-dr-config'])
  _,c=self.s.json('GET','/api/config');self.assertEqual(rev(),c['settings_revision'])
  _,b=self.s.json('PUT','/api/config',c);self.assertEqual(rev(),b['settings_revision'])
  self.assertNotIn('x-dr-config',self.s.ask('GET','/api/config')[1],'版を付けるのは状態の答えだけ')

 def test_editors_look_into_folders_of_the_server(self):
  _,edit=self.s.person('場所を選ぶ人','edit');_,run=self.s.person('場所は選べない人','run')
  with tempfile.TemporaryDirectory() as d:
   d=pathlib.Path(d);(d/'日次').mkdir()
   for i,n in enumerate(['古い.txt','新しい.txt','表.xlsx']):
    (d/n).write_text('x');os.utime(d/n,(1.7e9+i,1.7e9+i))
   look=lambda who,**b:self.s.json('POST','/api/server/files',b,cookie=who)
   st,b=look(edit,at=str(d),exts=['.TXT'])
   self.assertEqual((st,[x['name'] for x in b['dirs']],[x['name'] for x in b['files']],b['other']),(200,['日次'],['新しい.txt','古い.txt'],1))
   self.assertEqual((look(edit,at=str(d/'表.xlsx'))[1]['file'],look(edit,at=str(d),folder=True)[1]['files']),('表.xlsx',[]))
   st,b=look(edit,at=f'"{d/"無い"/"所"}"')
   self.assertEqual((st,b['there'],pathlib.Path(b['at'])),(200,False,d),'無い場所なら、近い所を開いて、無いことも伝える')
   self.assertEqual(look(run,at=str(d))[0],403)
   self.assertTrue(b['drives'] and look(edit)[0]==200,'場所を渡さなくても開ける')

 def test_changes_to_a_person_work_at_once(self):
  i,t=self.s.person('変わる人','view');put=lambda b:self.s.json('PUT','/api/server/accounts/'+i,b)
  self.assertEqual(put({'role':'run'})[0],200)
  self.assertEqual(self.s.json('GET','/api/server/me',cookie=t)[1]['role'],'run','ログインし直さなくても効く')
  self.assertEqual(put({'password':'password-9'})[0],200)
  self.assertEqual(self.s.ask('GET','/api/status',cookie=t)[0],401,'付け直すと、前のログインは切れる')
  _,t=self.s.login('変わる人','password-9');self.assertTrue(t)
  self.assertEqual(self.s.json('POST','/api/server/password',{'current':'ちがう','new':'password-10'},cookie=t)[0],400)
  self.assertEqual(self.s.json('POST','/api/server/password',{'current':'password-9','new':'password-10'},cookie=t)[0],200)
  self.assertEqual(self.s.ask('GET','/api/status',cookie=t)[0],200,'自分で変えた画面は、そのまま使える')
  self.assertEqual(put({'active':False})[0],200)
  self.assertEqual((self.s.ask('GET','/api/status',cookie=t)[0],self.s.login('変わる人','password-10')[0]),(401,401))
  self.assertEqual(self.s.json('DELETE','/api/server/accounts/'+i)[0],200)
  self.assertEqual(put({'active':True})[0],400,'消した人は直せない')

 def test_the_server_makes_the_password_and_tells_it_once(self):
  s,b=self.s.json('POST','/api/server/accounts',{'name':'任せる人','role':'view'});self.assertEqual(s,200,b)
  first,i=b['password'],b['account']['id'];self.assertRegex(first,r'^[a-z0-9]{4}(-[a-z0-9]{4}){2}$')
  self.assertEqual(b['account']['last_login'],'')
  s,t=self.s.login('任せる人',first);self.assertEqual(s,303)
  got=next(a for a in self.s.json('GET','/api/server/accounts')[1]['accounts'] if a['id']==i)
  self.assertRegex(got['last_login'],r'^\d{4}-\d\d-\d\d \d\d:\d\d');self.assertNotIn('password',got)
  s,b=self.s.json('PUT','/api/server/accounts/'+i,{'new_password':True});self.assertEqual(s,200,b);self.assertNotEqual(b['password'],first)
  self.assertEqual(self.s.ask('GET','/api/config',cookie=t)[0],401,'付け直したら、前のログインは切れる')
  self.assertEqual((self.s.login('任せる人',first)[0],self.s.login('任せる人',b['password'])[0]),(401,303))
  self.assertIsNone(self.s.json('PUT','/api/server/accounts/'+i,{'role':'run'})[1]['password'],'頼まれないときは作らない')
  self.assertNotIn(first,(self.home/'logs'/'actions.jsonl').read_text('utf-8'))

 def test_the_page_carries_the_role_and_the_server_parts(self):
  for role,(_,t) in self.who.items():
   s,_,b=self.s.ask('GET','/',cookie=t);h=b.decode();self.assertEqual(s,200)
   self.assertEqual(h.count(f'<body data-sv-role="{role}"'),1);self.assertLess(h.index('/static/app.js'),h.index('/server/ui.js'))
  for p,k in (('/server/ui.js','text/javascript'),('/server/ui.css','text/css')):
   s,h,_=self.s.ask('GET',p,cookie=self.who['view'][1]);self.assertEqual(s,200);self.assertIn(k,str(h))
   self.assertEqual(self.s.ask('GET',p,cookie=None)[0],401)

 def test_the_words_speak_of_the_server(self):
  t=self.who['manage'][1]
  for p in ('/','/static/app.js','/api/machine-paths'):
   s,_,b=self.s.ask('GET',p,cookie=t);h=b.decode();self.assertEqual(s,200);self.assertNotIn('このPC',h,p);self.assertIn('サーバー',h,p)

 def test_managers_cannot_shut_themselves_out(self):
  i,t=self.who['manage']
  for m,b in (('PUT',{'role':'view'}),('PUT',{'active':False}),('DELETE',None)):
   self.assertEqual(self.s.json(m,'/api/server/accounts/'+i,b,cookie=t)[0],400,(m,b))
  for b in ({'role':'root'},{'role':1},{'active':'no'},{'password':'short'},{'name':'見る 太郎'}):
   self.assertEqual(self.s.json('PUT','/api/server/accounts/'+i,b,cookie=t)[0],400,b)

 def test_who_did_what_is_kept_without_secrets(self):
  self.assertEqual(self.status('run','POST','/api/run',{'job_ids':['記録の試し']}),self.status('run','POST','/api/run',{'job_ids':['記録の試し']}))
  self.s.login('password-typed-here','x')
  _,b=self.s.json('GET','/api/server/actions');got=[(a['who'],a['act']) for a in b['actions']]
  self.assertIn(('実行+次郎','実行'),got);me=self.s.json('GET','/api/server/me')[1];self.assertIn((me['name'],'利用者を追加'),got);self.assertEqual(me['pc'].lower(),socket.gethostname().split('.')[0].lower())
  self.assertTrue(any('記録の試し' in a['target'] for a in b['actions']))
  kept=''.join(p.read_text('utf-8','replace') for p in self.home.rglob('*') if p.is_file() and p.suffix in ('.json','.jsonl','.log'))
  for word in ('password-1','password-typed-here',self.s.key,self.s.cookie.split('=')[1]):self.assertNotIn(word,kept,word)


class ServerLifeTest(unittest.TestCase):
 def test_one_home_one_server_and_it_starts_again(self):
  with Place() as t:
   home=pathlib.Path(t)/'home';a=Server(home)
   try:
    with self.assertRaisesRegex(AssertionError,'すでに動いています'):Server(home)
    with self.assertRaisesRegex(AssertionError,'ポート .* を開けません'):Server(pathlib.Path(t)/'other',a.port)
    first=a.key;_,old=a.person('残る人','view')
   finally:code=a.stop()
   self.assertEqual(code,0,''.join(a.lines))
   b=Server(home)
   try:
    self.assertNotEqual(b.key,first,'鍵は起動のたびに変わる')
    self.assertEqual(b.ask('GET',f'/?key={first}',cookie=None)[0],401)
    self.assertEqual(b.ask('GET','/api/status',cookie=old)[0],401,'前のログインも、起こし直すと切れる')
    self.assertEqual(b.login('残る人','password-1')[0],303,'利用者は残る')
   finally:b.stop()


 def test_a_new_home_starts_with_schedules_stopped(self):
  """初めてのときだけ止める。再開した後は、起こし直しても止めない。"""
  paused=lambda s:s.json('GET','/api/schedule-preview')[1]['pause']['paused']
  with Place() as t:
   s=Server(pathlib.Path(t)/'home')
   try:
    self.assertTrue(paused(s));self.assertIn('自動実行は、止めた状態',''.join(s.lines))
    self.assertEqual(s.json('POST','/api/schedule-pause',{'paused':False})[0],200)
   finally:s.stop()
   s=Server(pathlib.Path(t)/'home')
   try:self.assertFalse(paused(s))
   finally:s.stop()

 @unittest.skipUnless((ROOT/'.git').exists(),'git の作業場所でないので zip を作れない')
 def test_the_zip_runs_by_itself(self):
  sys.path.insert(0,str(ROOT/'.github'/'scripts'));import release
  with Place() as t:
   t=pathlib.Path(t);exe=t/'DataRelay.exe';shutil.copy(server_exe(),exe)
   v,_=release.package(exe,t/'out')
   with zipfile.ZipFile(t/'out'/release.zip_name(v)) as z:z.extractall(t/'app')
   exe=t/'app'/'DataRelay'/'DataRelay.exe';exe.chmod(0o755)
   s=Server(t/'home',exe=exe)
   try:
    for p in ('/','/static/app.js','/server/ui.js','/api/config','/api/status','/api/docs'):self.assertEqual(s.ask('GET',p)[0],200,p)
    self.assertEqual(s.json('GET','/api/version')[1]['version'],v)
   finally:self.assertEqual(s.stop(),0,''.join(s.lines))


class WindowTest(unittest.TestCase):
 """窓（本物の WebView）で起こす。閉じても隠れるだけで動き続け、「タスクトレイへ」でも隠れる。「終了」で終わる。"""
 WRAP=[] if os.name=='nt' else ['dbus-run-session','--','xvfb-run','-a']

 def test_closing_hides_and_quitting_ends(self):
  with Place() as t:
   t=pathlib.Path(t);home=t/'home';got=t/'got.json'
   p=subprocess.run([*self.WRAP,str(server_exe()),'--port',str(free_port()),'--home',str(home),'--program',str(ROOT)],
    env={**os.environ,'DATARELAY_SERVER_SELFTEST':str(got)},stdout=subprocess.PIPE,stderr=subprocess.STDOUT,timeout=170)
   self.assertTrue(got.is_file(),p.stdout.decode('utf-8','replace'))
   self.assertEqual(json.loads(got.read_text(encoding='utf-8')),{'opened':True,'first':True,'hidden':True,'back':True,'tray':True,'screen':None})
   self.assertEqual(p.returncode,0)
   log=(home/'logs'/'app.log').read_text(encoding='utf-8');self.assertIn('window=true',log);self.assertIn('SERVER_STOP',log)
   self.assertTrue((home/'webview').is_dir(),'窓の作業用のファイルも、置き場の中に置く（片づけるのが 1 か所で済む）')

 def test_the_screen_works_in_the_window(self):
  """本物の WebView の中で、画面を押して確かめる（台本は tests/window_check.js）: 接続情報・同時の変更・集計表・後処理・一覧・読取マスタ・実行。"""
  with Place() as t:
   t=pathlib.Path(t);got=t/'got.json';seen=t/'見本'/'受注明細.csv';seen.parent.mkdir();shutil.copy(ROOT/'samples'/'text'/seen.name,seen)
   play=t/'play.js';play.write_text((ROOT/'tests'/'window_check.js').read_text(encoding='utf-8').replace("'@INPUT@'",json.dumps(str(seen))),encoding='utf-8')
   p=subprocess.run([*self.WRAP,str(server_exe()),'--port',str(free_port()),'--home',str(t/'home'),'--program',str(ROOT)],
    env={**os.environ,'DATARELAY_SERVER_SELFTEST':str(got),'DATARELAY_SERVER_SELFTEST_SCRIPT':str(play),'NAVI_SECRET_FILE':str(t/'secret.json')},
    stdout=subprocess.PIPE,stderr=subprocess.STDOUT,timeout=300)
   self.assertTrue(got.is_file(),p.stdout.decode('utf-8','replace'))
   checks=json.loads(got.read_text(encoding='utf-8'))['screen'] or []
   self.assertEqual([c for c in checks if not c['ok']],[]);self.assertGreaterEqual(len(checks),14)
   made=(seen.parent/'出力.csv').read_text(encoding='utf-8-sig').splitlines();self.assertEqual((made[0],len(made)>1),('番号',True))

 def test_a_failure_is_told_and_ends(self):
  """始められないときは、理由を伝えて、失敗として終わる。"""
  with Place() as t,socket.socket() as busy:
   t=pathlib.Path(t);got=t/'got.json';busy.bind(('127.0.0.1',0));busy.listen()
   p=subprocess.run([*self.WRAP,str(server_exe()),'--port',str(busy.getsockname()[1]),'--home',str(t/'home'),'--program',str(ROOT)],
    env={**os.environ,'DATARELAY_SERVER_SELFTEST':str(got)},stdout=subprocess.PIPE,stderr=subprocess.STDOUT,timeout=60)
   self.assertIn('ポート',json.loads(got.read_text(encoding='utf-8'))['error']);self.assertEqual(p.returncode,1)


class RunTable:
 """サインインしたとき起こす物の表。Windows は本物（いまの利用者の分）、ほかは環境変数で渡すフォルダー。"""
 RUN='Software\\Microsoft\\Windows\\CurrentVersion\\Run';OFF='Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run';NAME='DataRelayServer'
 def __init__(self,at):self.f=pathlib.Path(at)/self.NAME;self.env={**os.environ,'DATARELAY_FAKE_STARTUP':str(at)}
 def read(self):
  if os.name!='nt':return self.f.read_text('utf-8') if self.f.exists() else None
  import winreg
  try:
   with winreg.OpenKey(winreg.HKEY_CURRENT_USER,self.RUN) as k:return winreg.QueryValueEx(k,self.NAME)[0]
  except FileNotFoundError:return None
 def write(self,line):
  if os.name!='nt':self.f.write_text(line,'utf-8');return
  import winreg
  with winreg.CreateKey(winreg.HKEY_CURRENT_USER,self.RUN) as k:winreg.SetValueEx(k,self.NAME,0,winreg.REG_SZ,line)
 def stop(self):
  """設定やタスク マネージャーで止めたのと同じ印を付ける。"""
  if os.name!='nt':self.f.with_suffix('.stopped').write_text('');return
  import winreg
  with winreg.CreateKey(winreg.HKEY_CURRENT_USER,self.OFF) as k:winreg.SetValueEx(k,self.NAME,0,winreg.REG_BINARY,b'\x03'+bytes(11))
 def clear(self):
  if os.name!='nt':return
  import winreg
  for key in (self.RUN,self.OFF):
   try:
    with winreg.OpenKey(winreg.HKEY_CURRENT_USER,key,0,winreg.KEY_SET_VALUE) as k:winreg.DeleteValue(k,self.NAME)
   except FileNotFoundError:pass


class StartupTest(unittest.TestCase):
 """サーバーの PC にサインインしたとき、自動で起動する。"""
 def setUp(self):
  t=Place();self.addCleanup(t.cleanup);self.top=pathlib.Path(t.name);self.home=self.top/'置き 場'
  self.run_=RunTable(self.top);self.addCleanup(self.run_.clear)
  if self.run_.read() is not None:self.skipTest('この PC では、もう自動で起動するようにしてある（登録を壊さない）')

 def points_here(self,end):
  exe,rest=re.fullmatch(r'"([^"]+)"(.*)',self.run_.read() or '').groups()
  self.assertTrue(os.path.samefile(exe,server_exe()),exe);self.assertEqual(rest,end)

 def test_it_is_registered_and_removed(self):
  s=Server(self.home,env=self.run_.env)
  try:
   get=lambda **k:s.json('GET','/api/server/network',**k);put=lambda on,**k:s.json('PUT','/api/server/startup',{'on':on},**k)
   st,b=get();self.assertEqual((st,b['startup']),(200,{'able':True,'on':False,'stopped':False}),b)
   st,b=put(True);self.assertEqual((st,b['startup']['on']),(200,True),b)
   self.points_here(f' --tray --home "{self.home}" --port {s.port}')
   self.run_.stop();self.assertEqual(get()[1]['startup'],{'able':True,'on':True,'stopped':True},'Windows の側で止めたことが分かる')
   self.assertEqual(put(True)[1]['startup']['stopped'],False,'もう一度入れると、止めた印も消える')
   _,view=s.person('見る人','view');self.assertEqual((get(cookie=view)[0],put(False,cookie=view)[0]),(403,403))
   self.assertEqual((put(False)[1]['startup']['on'],self.run_.read(),put(False)[0]),(False,None,200))
   self.assertEqual(put('x')[0],400)
  finally:s.stop()

 def test_it_starts_in_the_tray_and_the_entry_follows_the_program(self):
  """窓を出さずに始まる。前の版の場所を指す登録は、起こした exe へ向け直す。"""
  got=self.top/'got.json';port=free_port();end=f' --tray --home "{self.home}" --port {port}';old=self.top/'前の版'/'DataRelayServer.exe'
  self.run_.write(f'"{old}"{end}')
  p=subprocess.run([*WindowTest.WRAP,str(server_exe()),'--tray','--port',str(port),'--home',str(self.home),'--program',str(ROOT)],
   env={**self.run_.env,'DATARELAY_SERVER_SELFTEST':str(got)},stdout=subprocess.PIPE,stderr=subprocess.STDOUT,timeout=170)
  self.assertTrue(got.is_file(),p.stdout.decode('utf-8','replace'))
  self.assertEqual(json.loads(got.read_text(encoding='utf-8')),{'opened':True,'first':True,'hidden':True,'back':True,'tray':True,'screen':None})
  self.points_here(end)
  self.assertIn('SERVER_STARTUP_MOVED',(self.home/'logs'/'app.log').read_text(encoding='utf-8'))


class TakeTest(unittest.TestCase):
 """できたファイルを受け取る。"""
 @classmethod
 def setUpClass(cls):
  cls.tmp=Place();top=pathlib.Path(cls.tmp.name);cls.home=top/'home';cls.out=top/'出力';cls.out.mkdir()
  cls.s=Server(cls.home);_,cls.view=cls.s.person('受け取る人','view')
  cls.big=os.urandom(1<<20)*9;put=lambda n,b:(cls.out/n).write_bytes(b)
  put('仕掛 A+B.csv',b'a,b');put('仕掛 A+B.xlsx',b'PK-x');put('大きい.csv',cls.big);put('秘密.csv',b'no');put('値_東 1.csv',b'e');put('値_西.csv',b'w')
  job=lambda i,f,**k:{'id':i,'name':i,'enabled':True,'source':'text','text_path':str(top/'x.csv'),'layout_id':'','rne':'','rne_path':'','output_folder':str(cls.out),
   'output_format':'csv','output_file':f,'naming_mode':'fixed','schedules':[],**k}
  _,c=cls.s.json('GET','/api/config')
  c['jobs']=[job('仕掛/日次','仕掛 A+B.csv',extra_formats=['xlsx','parquet']),job('big','大きい.csv'),job('まだ','無い.csv'),
   job('値','値.csv',variants={'enabled':True,'item':'所','pattern':'値_{値}','values':['東 1','西','南']})]
  st,b=cls.s.json('PUT','/api/config',c)
  if st!=200:raise AssertionError(b)

 @classmethod
 def tearDownClass(cls):
  cls.s.stop();cls.tmp.cleanup()

 def get(self,cookie=None,**q):return self.s.ask('GET','/api/server/take?'+urllib.parse.urlencode(q),cookie=cookie or self.view)

 def test_the_list_tells_what_is_ready(self):
  st,b=self.s.json('GET','/api/server/outputs',cookie=self.view);self.assertEqual(st,200,b);j=b['jobs']
  self.assertEqual([(f['format'],f['name'],f['size']) for f in j['仕掛/日次']],[('csv','仕掛 A+B.csv',3),('xlsx','仕掛 A+B.xlsx',4)],'まだ無い形式は数えない')
  self.assertEqual([(f['value'],f['name']) for f in j['値']],[('東 1','値_東 1.csv'),('西','値_西.csv')])
  self.assertEqual(j['まだ'],[])
  self.assertNotIn(pathlib.Path(self.tmp.name).name,json.dumps(b,ensure_ascii=False),'サーバーの中の場所は伝えない')

 def test_one_file_arrives_whole(self):
  st,h,b=self.get(job='big');self.assertEqual((st,int(h['content-length']),b==self.big),(200,len(self.big),True))
  st,h,b=self.get(job='仕掛/日次',value='',format='csv')
  self.assertEqual((st,b,h['content-disposition']),(200,b'a,b',"attachment; filename*=UTF-8''"+urllib.parse.quote('仕掛 A+B.csv',safe='')))
  self.assertEqual(self.get(job='値',value='東 1',format='csv')[2],b'e')

 def test_several_files_arrive_as_a_zip(self):
  st,h,b=self.get(job='仕掛/日次');self.assertEqual(st,200)
  self.assertIn(urllib.parse.quote('仕掛_日次.zip'),h['content-disposition'])
  z=zipfile.ZipFile(io.BytesIO(b));self.assertIsNone(z.testzip())
  self.assertEqual({n:z.read(n) for n in z.namelist()},{'仕掛 A+B.csv':b'a,b','仕掛 A+B.xlsx':b'PK-x'})
  self.assertGreater(z.infolist()[0].date_time[0],2020,'中の日付は、できた時刻')
  end=time.time()+10;left=lambda:list((self.home/'work').rglob('take-*'))
  while left() and time.time()<end:time.sleep(.1)
  self.assertEqual(left(),[],'固めた ZIP は、送り終えたら残さない')

 def test_nothing_else_is_handed_out(self):
  for q in ({'job':'まだ'},{'job':'無い対象'},{'job':'値','value':'南','format':'csv'},{'job':'big','value':'../秘密','format':'csv'},{}):
   st,h,b=self.get(**q);self.assertEqual((st,'content-disposition' in h),(404,False),q);self.assertTrue(json.loads(b)['error'],q)
  st,b=self.s.json('POST','/api/server/take',{'job':'まだ'},cookie=self.view);self.assertEqual(st,400);self.assertIn('いまはありません',b['error'])
  self.assertEqual(self.get(cookie='x=1',job='big')[0],401)

 def test_who_took_what_is_kept(self):
  self.assertEqual(self.s.json('POST','/api/server/take',{'job':'値','value':'西','format':'csv'},cookie=self.view),(200,{'ok':True,'name':'値_西.csv'}))
  self.get(job='値',value='西',format='csv')
  a=self.s.json('GET','/api/server/actions')[1]['actions']
  self.assertEqual(sum(x['act']=='ファイルを受け取る' and x['target']=='値_西.csv' and x['who']=='受け取る人' for x in a),1,'用意だけでは残さない')


class NetworkTest(unittest.TestCase):
 """ほかの PC から開けるようにする。この PC の番号（127.0.0.1 ではない物）でつなぐと、サーバーからは、ほかの PC と同じに見える。"""
 @classmethod
 def setUpClass(cls):
  mine=my_addresses();inside=[ip for ip in mine if ipaddress.ip_address(ip).is_private and not ip.startswith(('192.0.2.','169.254.'))]
  cls.far=inside[0] if inside else None;cls.outside=[ip for ip in mine if ip not in inside and not ip.startswith('169.254.')]
  cls.tmp=Place();cls.home=pathlib.Path(cls.tmp.name)/'home';cls.share=pathlib.Path(cls.tmp.name)/'共有';cls.share.mkdir()
  cls.s=Server(cls.home);cls.s.person('管理する人','manage');cls.s.person('見る人','view')

 @classmethod
 def tearDownClass(cls):
  cls.s.stop();cls.tmp.cleanup()

 def setUp(self):
  self.assertEqual(self.places([self.share]),200);self.turn(False)
 def places(self,folders):return self.s.json('PUT','/api/server/places',{'folders':[str(f) for f in folders]})[0]
 def turn(self,on,**k):return self.s.json('PUT','/api/server/network',{'open':on},**k)
 def reached(self,ip):
  with socket.socket() as c:c.settimeout(3);return c.connect_ex((ip,self.s.port))==0
 def need_far(self):
  if not self.far:self.skipTest('この PC に、社内で使う番号（プライベート アドレス）が無い')

 def test_it_opens_and_closes_without_a_restart(self):
  self.need_far();self.assertFalse(self.reached(self.far))
  st,b=self.turn(True);self.assertEqual((st,b['open'],b['here'],b['people'],b['places']),(200,True,True,2,1),b)
  self.assertEqual(self.s.ask('GET','/',cookie=None,at=self.far)[0],303,'申し込みの頁へ送る')
  self.assertEqual(self.s.json('GET','/api/server/network')[1]['came']['ip'],self.far)
  self.assertEqual(self.s.ask('GET','/',origin=None)[0],200,'サーバーの中からも、続けて使える')
  # つないだままの通信も、閉じたら止まる
  c=http.client.HTTPConnection(self.far,self.s.port,timeout=30)
  try:
   c.request('GET','/');r=c.getresponse();r.read();self.assertIn(r.status,(303,401))
   self.assertEqual(self.turn(False)[0],200)
   try:c.request('GET','/');r=c.getresponse();r.read();self.assertEqual(r.status,403)
   except OSError:pass
  finally:c.close()
  self.assertFalse(self.reached(self.far));self.assertTrue(self.reached('127.0.0.1'))

 def test_people_sign_in_from_another_pc(self):
  self.need_far();self.turn(True)
  st,who=self.s.login('見る人','password-1',at=self.far);self.assertEqual(st,303);self.assertTrue(who)
  st,me=self.s.json('GET','/api/server/me',cookie=who,at=self.far);self.assertEqual((st,me['name'],me['local'],me['far']),(200,'見る人',False,True))
  html=self.s.ask('GET','/',cookie=who,at=self.far)[2].decode();self.assertIn('data-sv-far',html)
  self.assertNotIn('data-sv-far',self.s.ask('GET','/')[2].decode())
  self.assertIn(self.far,[a['from'] for a in self.s.json('GET','/api/server/actions')[1]['actions'] if a['act']=='ログイン'],'どこから入ったかも残す')

 def test_what_only_the_server_pc_may_do(self):
  self.need_far();self.turn(True);_,boss=self.s.login('管理する人','password-1',at=self.far);far=dict(cookie=boss,at=self.far)
  self.assertEqual(self.s.ask('GET',f'/?key={self.s.key}',cookie=None,origin=None,at=self.far)[0],401,'鍵を知っていても、離れた所からは入れない')
  self.assertEqual(self.s.ask('GET','/api/config',at=self.far)[0],401,'サーバー本体の印も、離れた所では効かない')
  st,b=self.s.json('POST','/api/login',{'server':'x','user':'y','password':'z'},**far);self.assertEqual((st,b['kind']),(403,'only_here'),b)
  st,b=self.turn(False,**far);self.assertEqual(st,400);self.assertIn('サーバーの PC',b['error'])
  # DLL はサーバーと同じ権限で動くので、選ぶ口も、設定の丸ごとの保存も、離れた所からは通さない。ほかの共通設定は変えられる
  for path in ('select','search-roots','scan'):st,b=self.s.json('POST','/api/navigator-api/'+path,{'path':'C:\\x.dll','roots':['C:\\x']},**far);self.assertEqual((st,b['kind']),(403,'only_here'),path)
  was=self.s.json('GET','/api/config',**far)[1]
  st,b=self.s.json('PUT','/api/config',{**was,'navigator_api_dll':'C:\\x\\SymNaviA.dll'},**far);self.assertEqual((st,b['kind']),(403,'only_here'),b)
  st,b=self.s.json('PUT','/api/config',{**was,'text_folder':'.\\text2'},**far);self.assertEqual(st,200,b)
  st,b=self.s.json('PUT','/api/config',{**was,'navigator_api_dll':'C:\\x\\SymNaviA.dll'},**far);self.assertEqual(st,409,'古い画面からの保存は、いつもの「先に変わっていた」で返す')
  now=self.s.json('GET','/api/config')[1];self.assertEqual((now.get('navigator_api_dll'),now['text_folder']),(was.get('navigator_api_dll'),'.\\text2'))
  self.assertEqual(self.s.json('PUT','/api/server/startup',{'on':True},**far)[0],400,'自動の起動は、離れた所から変えられない')
  for path in ('update','update-look'):self.assertEqual(self.s.json('POST','/api/server/'+path,{'file':'x.zip'},**far)[0],400,'サーバーの中のファイルは、離れた所から版として選べない')
  self.assertEqual(self.s.json('POST','/api/server/network-settings',{},**far)[0],404,'サーバーの PC の Windows の設定は、離れた所から開けない')
  self.assertEqual(self.s.json('GET','/api/server/network',**far)[1]['open'],True)
  self.assertEqual(self.s.ask('GET','/',cookie=boss,at=self.far,host=f'evil.example:{self.s.port}')[0],421)

 def test_a_flood_of_logins_does_not_hold_up_the_others(self):
  """名前を替えながら送りつけられても、断ったあとはパスワードの計算も記録もしない。ログイン済みの人は、そのまま使える。"""
  with Place() as t:
   s=Server(pathlib.Path(t)/'home')
   try:
    _,who=s.person('見る人','view')
    got=[s.login(f'知らない人{i}','password-1')[0] for i in range(30)]
    self.assertEqual(got,[401]*20+[429]*10);self.assertEqual(s.login('見る人','password-1')[0],429,'同じ番号からは、しばらく試せない')
    self.assertEqual(s.json('GET','/api/status',cookie=who)[0],200)
    a=s.json('GET','/api/server/actions')[1]['actions'];self.assertEqual(sum(x['act']=='ログイン' and x['status']==401 for x in a),20,'断った分で、記録を押し流さない')
   finally:s.stop()

 def test_addresses_from_outside_are_turned_away(self):
  if not self.outside:self.skipTest('この PC に、社内の番号ではない番号が無い')
  self.turn(True);ip=self.outside[0]
  self.assertEqual(self.s.ask('GET','/',cookie=None,at=ip)[0],403);self.assertEqual(self.s.login('見る人','password-1',at=ip)[0],403)
  self.assertEqual(self.s.json('GET','/api/server/network')[1]['turned_away']['ip'],ip)
  # VPN などの、通す範囲に無い番号は、サーバーの PC の画面で足すと通る。やめると、また断る
  let=lambda on,**k:self.s.json('PUT','/api/server/network-range',{'at':ip,'on':on},**k);area=ip.rsplit('.',1)[0]+'.0/24'
  st,b=self.s.json('POST','/api/server/network-look',{'at':ip});self.assertEqual((st,b['range'],b['passes']),(200,area,False),b)
  st,b=let(True);self.assertEqual((st,b['also'],b['turned_away']),(200,[area],None),b)
  self.assertEqual(self.s.ask('GET','/',cookie=None,at=ip)[0],303,'申し込みの頁へ送る');self.assertEqual(self.s.login('見る人','password-1',at=ip)[0],303)
  _,boss=self.s.login('管理する人','password-1',at=ip);self.assertEqual(let(False,cookie=boss,at=ip)[0],400,'範囲は、離れた所から変えられない')
  self.turn(False);self.turn(True);self.assertEqual(self.s.ask('GET','/',cookie=None,at=ip)[0],401,'開け閉めしても残る')
  self.assertEqual((let(False)[1]['also'],self.s.ask('GET','/',cookie=boss,at=ip)[0]),([],403),'やめたら、入っていた人も止まる')


 def join(self,s,name,password='password-9',**k):
  r=s.ask('POST','/join',urllib.parse.urlencode({'name':name,'password':password}).encode(),cookie=None,**k);return r[0],s.token(r),r[2].decode()

 def test_a_new_pc_asks_to_be_let_in(self):
  self.need_far()
  with Place() as t:
   s=Server(pathlib.Path(t)/'home')
   try:
    s.json('PUT','/api/server/places',{'folders':[t]});self.assertEqual(s.json('PUT','/api/server/network',{'open':True})[0],200)
    top=lambda c=None:s.ask('GET','/',cookie=c,at=self.far)
    r=top();self.assertEqual((r[0],r[1].get('location')),(303,'/first/name'),'はじめての PC は、申し込みから')
    self.assertIn('action="/login"',s.ask('GET','/?login',cookie=None,at=self.far)[2].decode());page=s.ask('GET','/first/name',cookie=None,at=self.far);self.assertEqual(page[0],200);self.assertIn('action="/join"',page[2].decode())
    self.assertEqual(self.join(s,'田中','short',at=self.far)[:2],(400,None))
    st,mine,_=self.join(s,'tanaka.k',at=self.far);self.assertEqual(st,303)
    self.assertIn('data-waiting',top(mine)[2].decode());self.assertEqual(s.ask('GET','/api/config',cookie=mine,at=self.far)[0],401,'許可されるまで、何も見られない')
    self.assertEqual(self.join(s,'TANAKA.K',at=self.far)[0],400,'同じ名前では申し込めない')
    self.assertEqual(s.ask('GET','/api/status')[1].get('x-dr-waiting'),'1')
    a=s.json('GET','/api/server/accounts')[1]['accounts'][0];self.assertEqual((a['waiting'],a['active'],a['login'],a['last_from']),(True,False,'tanaka.k',self.far))
    self.assertEqual(s.json('PUT','/api/server/accounts/'+a['id'],{'name':'田中 圭','role':'run','active':True})[1]['account']['waiting'],False)
    self.assertIn('data-sv-role="run"',top(mine)[2].decode(),'許可されたら、同じ画面のまま始まる');self.assertIsNone(s.ask('GET','/api/status',cookie=mine)[1].get('x-dr-waiting'),'ほかの人には数を見せない')
    self.assertEqual([s.login(n,'password-9',at=self.far)[0] for n in ('田中 圭','tanaka.k')],[303,303],'一覧の名前を直しても、本人が申し込んだ名前でも入れる');self.assertEqual(self.join(s,'tanaka.k',at=self.far)[0],400);self.assertEqual(top()[0],401,'一度入った PC は、ログインから')
    # 断る・本人がやめる
    _,no,_=self.join(s,'伊藤',at=self.far);i=[a['id'] for a in s.json('GET','/api/server/accounts')[1]['accounts'] if a['waiting']][0]
    s.ask('DELETE','/api/server/accounts/'+i);self.assertIn('許可されませんでした',top(no)[2].decode())
    _,quit_,_=self.join(s,'鈴木',at=self.far);self.assertEqual(s.ask('POST','/join/cancel',cookie=quit_,at=self.far)[0],303);self.assertEqual(len(s.json('GET','/api/server/accounts')[1]['accounts']),1)
    acts=[x['act'] for x in s.json('GET','/api/server/actions')[1]['actions']]
    for x in ('利用を申し込む','申し込みを許可','申し込みを断る','申し込みをやめる'):self.assertIn(x,acts)
    # 入っている人の印では、申し込みを取り消す道から自分を消せない
    s.ask('POST','/join/cancel',cookie=mine,at=self.far);self.assertEqual(len(s.json('GET','/api/server/accounts')[1]['accounts']),1)
    self.assertEqual({self.join(s,f'だれか{n}',at=self.far)[0] for n in range(25)}-{303},{429},'続けて送りつけられない')
   finally:s.stop()

 def test_the_windows_name_is_read_from_the_browser(self):
  """点の無い名前で開いた Edge・Chrome には、Windows の確認で名前を聞き、欄に入れておく。"""
  self.need_far();self.turn(True)
  name=socket.gethostname().split('.')[0];chrome={'user-agent':'Mozilla/5.0 (Windows NT 10.0; Win64; x64) Chrome/140.0.0.0 Safari/537.36'}
  def ask(said=None,host=name):return self.s.ask('GET','/first/name',cookie=None,at=self.far,host=f'{host}:{self.s.port}',**chrome,**({'authorization':'NTLM '+base64.b64encode(said).decode()} if said else {}))
  self.assertEqual(ask(host=self.far)[0],200,'番号で開いた PC には聞かない（小窓が出てしまうため）')
  r=ask();self.assertEqual((r[0],r[1]['www-authenticate']),(401,'NTLM'));self.assertIn('action="/join"',r[2].decode(),'答えないブラウザーにも、頁は出る')
  r=ask(b'NTLMSSP\0'+struct.pack('<II',1,0xa2088207)+bytes(16));self.assertEqual(r[0],401);self.assertTrue(r[1]['www-authenticate'].startswith('NTLM TlRMTVNTUAAC'))
  user,pc='tanaka.k'.encode('utf-16-le'),'PC-0412'.encode('utf-16-le')
  last=b'NTLMSSP\0'+struct.pack('<I',3)+bytes(24)+struct.pack('<HHI',len(user),len(user),64)+struct.pack('<HHI',len(pc),len(pc),64+len(user))+bytes(8)+struct.pack('<I',1)+user+pc
  r=ask(last);self.assertEqual(r[0],200);self.assertIn('value="tanaka.k"',r[2].decode());self.assertIn('PC-0412',r[2].decode())

 @unittest.skipUnless(os.name=='nt','Windows の確認に答えられるのは Windows だけ')
 def test_windows_itself_answers_with_the_name(self):
  """本物の Windows（SSPI）が、こちらの 2 通目を受け取って、ログイン名を返す。"""
  ps=f"$r=[Net.HttpWebRequest]::Create('http://{socket.gethostname()}:{self.s.port}/first/name');$r.UseDefaultCredentials=$true;$r.Proxy=$null;$r.UserAgent='Windows NT 10.0 Chrome/140';$s=(New-Object IO.StreamReader($r.GetResponse().GetResponseStream(),[Text.Encoding]::UTF8)).ReadToEnd();if($s -match 'name=\"name\" value=\"([^\"]*)\"'){{$matches[1]}}"
  self.need_far();self.turn(True);p=subprocess.run(['powershell','-NoProfile','-Command',ps],capture_output=True,text=True,timeout=100);self.assertEqual(p.stdout.strip().lower(),os.environ['USERNAME'].lower(),p.stderr)

 def test_only_sensible_ranges_are_let_in(self):
  put=lambda at:self.s.json('PUT','/api/server/network-range',{'at':at,'on':True})
  for bad in ('','x','0.0.0.0/0','133.0.0.0/8','127.0.0.1','239.1.1.1'):self.assertEqual(put(bad)[0],400,bad)
  self.assertEqual(put('10.1.2.3')[1]['also'],[],'いつも通す番号は、重ねて足さない')
  self.assertTrue(self.s.json('POST','/api/server/network-look',{'at':'100.64.1.2'})[1]['passes'],'VPN がよく付ける番号は、はじめから通す')
  _,view=self.s.login('見る人','password-1');self.assertEqual(self.s.json('PUT','/api/server/network-range',{'at':'133.1.2.3','on':True},cookie=view)[0],403)

 def test_places_come_first(self):
  self.assertEqual(self.places([]),200)
  st,b=self.turn(True);self.assertEqual(st,400);self.assertIn('読み書きできる場所',b['error'])
  self.places([self.share]);self.assertEqual(self.turn(True)[0],200)
  self.assertEqual((self.places([]),self.places([self.share])),(400,200),'開けているあいだは、どこでも使える形へ戻せない')

 def test_only_managers_see_it_and_it_lasts(self):
  _,view=self.s.login('見る人','password-1');self.assertEqual(self.s.json('GET','/api/server/network',cookie=view)[0],403);self.assertEqual(self.turn(True,cookie=view)[0],403)
  with Place() as t:
   home=pathlib.Path(t)/'home';home.mkdir();(home/'network.json').write_text('{"open": true}','utf-8');s=Server(home)
   try:
    self.assertTrue(s.json('GET','/api/server/network')[1]['open'],'起こし直しても、決めたとおりに開く')
    if self.far:self.assertEqual(s.ask('GET','/',cookie=None,at=self.far)[0],303)
   finally:s.stop()


class Shelf:
 """手元の GitHub の代わり: 公開されている版の一覧と、その ZIP を答える。"""
 def __init__(self):
  self.zips={};self.asked=[];me=self
  class H(http.server.BaseHTTPRequestHandler):
   def do_GET(self):
    me.asked.append(self.path);got=me.zips.get(self.path.rsplit('/',1)[-1]);b=json.dumps(me.list()).encode() if self.path=='/releases' else got and got[0]
    self.send_response(200 if b else 404);self.send_header('Content-Length',str(len(b or b'')));self.end_headers();self.wfile.write(b or b'')
   def log_message(self,*_):pass
  self.web=http.server.ThreadingHTTPServer(('127.0.0.1',0),H);self.url=f'http://127.0.0.1:{self.web.server_port}/releases';threading.Thread(target=self.web.serve_forever,daemon=True).start()
 def put(self,version,data,said=None):
  """said … 一覧に書く指紋（渡さなければ、本当の物）。名前は、2.260.0 までの物（DataRelay_v….zip は、2.261.0 からの版だけを見る）"""
  self.zips[f'DataRelayServer_v{version}.zip']=(data,said or hashlib.sha256(data).hexdigest())
 def list(self):
  return [{'tag_name':'v'+n[17:-4],'draft':False,'prerelease':False,'published_at':'2026-12-26T00:00:00Z','body':f'## {n[17:-4]} {n[17:-4]} の題\n',
   'assets':[{'name':n,'size':len(b),'digest':'sha256:'+d,'browser_download_url':self.url.replace('/releases','/'+n)}]} for n,(b,d) in self.zips.items()]
 def close(self):self.web.shutdown();self.web.server_close()


class UpdateTest(unittest.TestCase):
 """新しい版へ替える・前の版へ戻す。本物の exe を、版だけを書き換えたフォルダーに入れて試す。"""
 def setUp(self):
  self.shelf=Shelf();self.addCleanup(self.shelf.close)
  t=Place();self.addCleanup(t.cleanup);self.top=pathlib.Path(t.name);self.home=self.top/'置き 場'
  self.down=self.top/'user'/'Downloads';self.down.mkdir(parents=True);self.addCleanup(self.end)
  self.env={**os.environ,'HOME':str(self.down.parent),'USERPROFILE':str(self.down.parent),'DATARELAY_RELEASES':self.shelf.url}
  self.s=Server(self.home,exe=self.app('1.0.0',self.top/'はじめ'),env=self.env)
  self.s.person('管理','manage');self.s.person('編集','edit')

 def app(self,version,to,exe=None):
  """版だけを書き換えたアプリのフォルダー。exe を渡すと、その中身を exe にする。"""
  for d in ('lib','static','templates','config','assets'):shutil.copytree(ROOT/d,to/d,ignore=shutil.ignore_patterns('__pycache__'))
  f=to/'lib'/'navi_version.py';f.write_text(re.sub(r"(?m)^APP_VERSION='[^']*'; APP_VERSION_TITLE='[^']*'",f"APP_VERSION='{version}'; APP_VERSION_TITLE='{version} の題'",f.read_text('utf-8')),'utf-8')
  (to/'lib'/'changelog.toml').unlink()   # 配る ZIP には入れていない（.gitattributes の release-ignore）
  if exe is None:shutil.copy2(server_exe(),to/NAME)
  else:(to/NAME).write_bytes(exe);(to/NAME).chmod(0o755)
  return to/NAME

 def zip(self,version,exe=None,name=None,method=zipfile.ZIP_STORED):
  src=self.top/f'作る{version}';self.app(version,src,exe);out=self.down/(name or f'DataRelay_v{version}.zip')
  with zipfile.ZipFile(out,'w',method,compresslevel=1) as z:
   for f in src.rglob('*'):
    if f.is_file():z.write(f,f'DataRelay/{f.relative_to(src).as_posix()}')
  shutil.rmtree(src);return str(out)

 def running(self):
  try:return json.loads((self.home/'versions.json').read_text('utf-8'))[0]
  except (OSError,ValueError,IndexError):return {}

 def end(self):
  """替えたあとのサーバーは、この試験の子ではないので、番号で止める。"""
  r=self.running()
  if r.get('pid') and r['pid']!=self.s.p.pid:self.kill(r['pid'])   # 先に止める（出力の管をつかんでいるため）
  if self.s.p.poll() is not None:self.s.cookie=None
  self.s.stop()

 def stopped(self):
  """口が閉じるまで待つ。"""
  end=time.monotonic()+20
  while time.monotonic()<end:
   with socket.socket() as k:
    if k.connect_ex(('127.0.0.1',self.s.port)):return
   time.sleep(.1)

 @staticmethod
 def kill(pid):
  if os.name=='nt':subprocess.run(['taskkill','/F','/PID',str(pid)],capture_output=True)
  else:
   try:os.kill(pid,signal.SIGKILL)
   except (ProcessLookupError,TypeError):pass

 def change(self,**what):
  """替えるよう頼み、切り替えが終わる（結果が書かれる）まで待って、管理する人で入り直す。→ 結果"""
  return self.change_from({},**what)

 def change_from(self,who,**what):
  """who … だれが・どこから（cookie・at）"""
  last=self.home/'update.json';last.unlink(missing_ok=True)
  st,b=self.s.json('POST','/api/server/update',what,**who);self.assertEqual(st,200,b);self.s.p.wait(60)
  end=time.monotonic()+100
  while not (last.is_file() and not (self.home/'switch.json').exists()):
   self.assertLess(time.monotonic(),end,'切り替えが終わらない');time.sleep(.2)
  self.s.cookie=self.s.login('管理','password-1')[1];self.assertTrue(self.s.cookie,'利用者は、版を替えても残る')
  return json.loads(last.read_text('utf-8'))

 def test_change_and_go_back(self):
  look=lambda:self.s.json('GET','/api/server/update')[1]
  self.zip('0.9.0');new=self.zip('1.10.0',name='DataRelay_v1.10.0 (1).zip');self.zip('1.9.0')
  b=look();self.assertEqual((b['version'],b['here'],b['kept'],b['last'],b['found']['version'],b['found']['newer'],b['found']['title']),('1.0.0',True,[],None,'1.10.0',1,'1.10.0 の題'))
  r=self.change(file=b['found']['file']);self.assertEqual((r['from'],r['to'],r['ok']),('1.0.0','1.10.0',True),r)
  b=look();self.assertEqual((b['version'],[k['version'] for k in b['kept']],b['found']),('1.10.0',['1.0.0'],None));self.assertTrue(b['kept'][0]['until'],'いつまで使った版か')
  copies=list((self.home/'backup').iterdir());self.assertEqual(len(copies),1);self.assertTrue((copies[0]/'accounts.json').is_file() and (copies[0]/'Config').is_dir())
  self.assertFalse((self.home/'trial').exists());pathlib.Path(new).unlink()
  r=self.change(version='1.0.0');self.assertEqual((r['to'],r['ok'],look()['version'],[k['version'] for k in look()['kept']]),('1.0.0',True,'1.0.0',['1.10.0']),r)
  acts=[a['act'] for a in self.s.json('GET','/api/server/actions')[1]['actions']];self.assertIn('新しい版へ替える',acts);self.assertIn('前の版へ戻す',acts)

 @unittest.skipUnless((ROOT/'.git').exists(),'git の作業場所でないので zip を作れない')
 def test_the_zip_we_really_ship_is_accepted(self):
  """Release に置く形のまま（release.py が作る ZIP）で、版を替えられる。試験だけに在るファイルを頼りにしない。"""
  out=self.top/'配る';done=subprocess.run([sys.executable,str(ROOT/'.github'/'scripts'/'release.py'),'package','--exe',str(server_exe()),'--out',str(out)],capture_output=True,text=True,encoding='utf-8')
  self.assertEqual(done.returncode,0,done.stderr);z=next(out.glob('*.zip'));sys.path.insert(0,str(ROOT/'lib'));import navi_version
  s,b=self.s.json('POST','/api/server/update-look',{'file':str(z)});self.assertEqual((s,b['version'],b['title']),(200,navi_version.APP_VERSION,navi_version.APP_VERSION_TITLE),b)
  r=self.change(file=str(z));self.assertEqual((r['ok'],r['to']),(True,navi_version.APP_VERSION),r)

 def test_the_window_is_handed_over(self):
  """窓を出しているときも、新しい版の窓が続きをする（前の窓が残っていて、2 つめの起動として引っ込むことが無い）。"""
  with self.windowed() as again:
   r=self.change(file=self.zip('1.10.0'));self.assertTrue(r['ok'],r)
   me=self.s.json('GET','/api/server/me')[1];self.assertEqual((self.s.json('GET','/api/server/update')[1]['version'],me['window']),('1.10.0',True))
   log=(self.home/'logs'/'app.log').read_text('utf-8');self.assertIn('SERVER_SWITCH to=1.10.0',log);self.assertIn('version=1.10.0 window=true',log)
   # いつもの場所にある古い exe を起こしても、替えた先の版で始まる
   old=self.running()['pid'];self.kill(old);self.stopped();again(self.top/'はじめ'/NAME);end=time.monotonic()+60
   while self.running().get('pid')==old:self.assertLess(time.monotonic(),end,'起きない');time.sleep(.2)
   self.assertEqual(self.running()['version'],'1.10.0')

 def test_starting_a_newer_folder_takes_over(self):
  """終えないまま、別の場所に展開した新しい版の exe を起こしても、替えられる（元のフォルダーは、あとで消してもよい）。古い版の exe では替わらない。"""
  wait=self.top/'待つ.js';wait.write_text('0','utf-8')
  with self.windowed(DATARELAY_SERVER_SELFTEST=str(self.top/'got.json'),DATARELAY_SERVER_SELFTEST_SCRIPT=str(wait)) as again:
   again(self.app('0.9.0',self.top/'古い'));time.sleep(3);self.assertEqual(self.running()['version'],'1.0.0')
   new=self.top/'展開した所';again(self.app('1.10.0',new));end=time.monotonic()+100
   while self.running()['version']!='1.10.0':self.assertLess(time.monotonic(),end,'替わらない');time.sleep(.2)
   self.assertTrue(pathlib.Path(self.running()['exe']).is_relative_to(self.home/'app'),self.running());self.assertTrue((new/NAME).is_file())

 @contextlib.contextmanager
 def windowed(self,**env):
  """窓を出して起こし、管理する人で入る。→ 同じ画面の中で、別の exe を起こす手"""
  self.s.stop();done=self.top/'終わり';env={**self.env,**env};call=lambda exe:[str(exe),'--port',str(self.s.port),'--home',str(self.home)];args=call(self.top/'はじめ'/NAME)
  # Linux では、前の窓が終わっても、画面（Xvfb）と通知の道（D-Bus）を残しておく
  if os.name!='nt':args=['dbus-run-session','--','xvfb-run','-a','sh','-c','"$@" & while [ ! -e "$0" ]; do [ -e "$0-2" ] && { mv "$0-2" "$0-3"; sh "$0-3" & }; sleep .2; done',str(done),*args]
  def again(exe):
   if os.name=='nt':subprocess.Popen(call(exe),env=env);return
   (self.top/'次').write_text(shlex.join(call(exe)),'utf-8');(self.top/'次').rename(f'{done}-2')
  p=subprocess.Popen(args,env=env,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
  try:
   end=time.monotonic()+60
   while True:
    try:self.s.cookie=self.s.login('管理','password-1')[1];break
    except OSError:self.assertLess(time.monotonic(),end,'窓の版が起きない');time.sleep(.3)
   yield again
  finally:
   os.name=='nt' or (self.kill(self.running().get('pid')),done.touch());p.wait(30)

 def small(self,version):
  """配る ZIP と同じくらいの大きさの ZIP の中身。試験の exe は大きく、受け取れる大きさ（64 MB。配る ZIP は 15 MB ほど）を超える。"""
  exe=self.top/'小さい'
  if not exe.exists():
   shutil.copy2(server_exe(),exe)
   if os.name!='nt':subprocess.run(['strip',str(exe)],check=True)
  z=pathlib.Path(self.zip(version,exe=exe.read_bytes(),method=zipfile.ZIP_DEFLATED));raw=z.read_bytes();z.unlink();return raw

 def test_a_released_version_is_brought_from_another_pc(self):
  """ほかの PC のブラウザーから、公開されている版へ替える・戻す。公開されていない物は、どの道でも動かさない。"""
  far=next((ip for ip in my_addresses() if ipaddress.ip_address(ip).is_private and not ip.startswith(('192.0.2.','169.254.'))),None)
  if not far:self.skipTest('この PC に、社内で使う番号（プライベート アドレス）が無い')
  self.assertEqual(self.s.json('PUT','/api/server/places',{'folders':[str(self.top)]})[0],200);self.assertEqual(self.s.json('PUT','/api/server/network',{'open':True})[0],200)
  raw=self.small('1.10.0');self.shelf.put('1.10.0',raw);self.shelf.put('1.9.0',b'nakami'*99);self.shelf.put('1.11.0',raw,'0'*64);self.shelf.put('1.12.0',raw)
  boss=dict(cookie=self.s.login('管理','password-1',at=far)[1],at=far);edit=dict(cookie=self.s.login('編集','password-1',at=far)[1],at=far)
  s,b=self.s.json('GET','/api/server/update-releases',**boss);self.assertEqual((s,[r['version'] for r in b['releases']],b['releases'][0]['title']),(200,['1.12.0','1.11.0','1.10.0','1.9.0'],'1.12.0 の題'),b)
  self.s.json('GET','/api/server/update-releases',**boss);self.assertEqual(self.shelf.asked,['/releases'],'開くたびに、外へは聞かない')
  self.assertEqual([self.s.json(m,'/api/server/'+p,c,**edit)[0] for m,p,c in (('GET','update-releases',None),('POST','update',{'release':'1.10.0'}),('POST','doc?navigator-api',{}))],[403]*3,'管理する人だけ')
  ask=lambda c:self.s.json('POST','/api/server/update',c,**boss)
  for want,why in ((dict(release='1.11.0'),'同じになりませんでした'),(dict(release='1.12.0'),'選んだ版'),(dict(release='1.9.0'),'ZIP'),(dict(release='3.0.0'),'公開されていません'),(dict(file='x.zip'),'サーバーの PC')):
   s,b=ask(want);self.assertEqual((s,why in b['error']),(400,True),(want,b))
  drop=lambda z,**k:(lambda s,_,b:(s,json.loads(b)))(*self.s.ask('POST','/api/server/update-drop',z,**k));kept=self.home/'dropped.zip'
  s,b=drop(raw+b'x',**boss);self.assertEqual((s,'公開されている ZIP と中身が違う' in b['error'],kept.exists()),(400,True,False),b)
  s,b=drop(raw,**boss);self.assertEqual((s,b['version'],b['newer']),(200,'1.10.0',1),b)
  kept.write_bytes(raw+b'x');s,no=ask({'file':b['file']});self.assertEqual((s,'中身が違う' in no['error']),(400,True),no)
  self.assertEqual(self.s.json('GET','/api/server/update',**boss)[1]['version'],'1.0.0','断ったあとも、いまの版のまま')
  # 仕様書: 同梱の物が無ければ入れられ、版を替えても残る
  for d in self.top.rglob('Navigator_API.md'):d.unlink()
  doc=lambda:self.s.json('GET','/api/docs')[1]['docs'][0]['available'];self.assertFalse(doc())
  put=lambda i,z:(lambda s,_,b:(s,json.loads(b)))(*self.s.ask('POST','/api/server/doc?'+i,z,**boss))
  self.assertEqual([put('navigator-api',b'')[0],put('navigator-api',b'\0\xff\xfe')[0],put('../x',b'# x')[0]],[400]*3);self.assertEqual(put('navigator-api','# 見出し\r\n'.encode('cp932'))[0],200);self.assertTrue(doc())
  self.change_from(boss,release='1.10.0');b=self.s.json('GET','/api/server/update')[1];self.assertEqual((b['version'],[k['version'] for k in b['kept']]),('1.10.0',['1.0.0']))
  self.assertEqual(self.s.json('GET','/api/docs/navigator-api')[1]['text'],'# 見出し\n');self.assertFalse(kept.exists())
  boss=dict(cookie=self.s.login('管理','password-1',at=far)[1],at=far);self.change_from(boss,version='1.0.0');self.assertEqual(self.s.json('GET','/api/server/update')[1]['version'],'1.0.0')

 def test_a_dropped_zip_is_read_and_used(self):
  """画面へ落とした ZIP。受け取っただけでは替わらない。"""
  drop=lambda b,**k:(lambda s,_,b:(s,json.loads(b)))(*self.s.ask('POST','/api/server/update-drop',b,**k))
  raw=self.small('1.10.0');s,b=drop(raw);self.assertEqual((s,b['version'],b['newer']),(200,'1.10.0',1),b)
  self.assertEqual(self.s.json('GET','/api/server/update')[1]['version'],'1.0.0')
  s,no=drop(b'x'*2000);self.assertEqual((s,'ZIP' in no['error'],pathlib.Path(b['file']).exists()),(400,True,False),no)
  edit=self.s.login('編集','password-1')[1];self.assertEqual(drop(raw,cookie=edit)[0],403)
  r=self.change(file=drop(raw)[1]['file']);self.assertEqual((r['to'],r['ok']),('1.10.0',True),r);self.assertFalse(pathlib.Path(b['file']).exists(),'替わったら、受け取った物は片づける')

 def test_nothing_changes_while_a_job_runs(self):
  """途中の実行を、版を替えるために止めない。"""
  new=self.zip('1.10.0');src=self.top/'大きい.csv';src.write_bytes('番号,品名\r\n'.encode('cp932')+b''.join(b'%d,abc\r\n'%i for i in range(400000)))
  s,lay=self.s.json('POST','/api/text-layouts',{'name':'試験','mode':'delimited','delimiter':'comma','header_row':True,'encoding':'cp932','columns':[{'name':'番号','field':1},{'name':'品名','field':2}]});self.assertEqual(s,200,lay)
  c=self.s.json('GET','/api/config')[1];c['jobs']=[{'id':'長い','name':'長い','enabled':True,'source':'text','text_path':str(src),'layout_id':lay['layout']['id'],'rne':'','rne_path':'','output_folder':str(self.top/'出力'),'output_format':'csv','output_file':'a.csv','naming_mode':'fixed','schedules':[]}]
  s,b=self.s.json('PUT','/api/config',c);self.assertEqual(s,200,b)
  s,b=self.s.json('POST','/api/run',{'job_ids':['長い']});self.assertEqual(s,200,b)
  s,b=self.s.json('POST','/api/server/update',{'file':new});self.assertEqual((s,'実行中' in b['error']),(400,True),b)
  self.assertIsNone(self.s.p.poll());self.assertFalse((self.home/'switch.json').exists())

 def test_a_version_that_does_not_start_is_refused_and_nothing_stops(self):
  bad=self.zip('2.0.0',exe=b'#!/bin/sh\necho kowareta >&2\nexit 3\n')
  st,b=self.s.json('POST','/api/server/update',{'file':bad});self.assertEqual((st,'動きませんでした' in b['error'] or '起動できませんでした' in b['error']),(400,True),b)
  self.assertEqual((self.s.json('GET','/api/server/update')[1]['version'],(self.home/'app'/'2.0.0').exists()),('1.0.0',False))
  for what in ({'file':str(self.top/'無い.zip')},{'version':'2.0.0'},{'version':'../x'},{'file':self.zip('1.0.0')},{}):
   self.assertEqual(self.s.json('POST','/api/server/update',what)[0],400,what)
  edit=self.s.login('編集','password-1')[1]
  for method,path in (('GET','/api/server/update'),('POST','/api/server/update'),('POST','/api/server/update-look')):self.assertEqual(self.s.json(method,path,{'file':bad} if method=='POST' else None,cookie=edit)[0],403,path)

 @unittest.skipIf(os.name=='nt','途中で動かなくなる exe を、手軽に作れない')
 def test_a_version_that_fails_after_the_trial_hands_back(self):
  real=self.app('2.0.0',self.top/'本物')
  r=self.change(file=self.zip('2.0.0',exe=f'#!/bin/sh\ncase "$*" in *trial*) exec "{real}" "$@";; esac\nexit 3\n'.encode()))
  self.assertEqual((r['ok'],r['to'],'途中で終わりました' in r['why']),(False,'2.0.0',True),r)
  b=self.s.json('GET','/api/server/update')[1];self.assertEqual((b['version'],b['last']['ok']),('1.0.0',False))


class HandoverTest(unittest.TestCase):
 """同じ PC のデスクトップ版から移す。デスクトップ版の代わりに、別の置き場で動く本物の中身を使う（設定の写しの形は同じ）。"""
 RULE={'enabled':True,'name':'毎日','type':'daily','time':'06:00'}
 def setUp(self):
  t=Place();self.addCleanup(t.cleanup);self.top=pathlib.Path(t.name);self.old=self.top/'デスク トップ';self.home=self.top/'サーバー'
  self.desk=Server(self.old);self.addCleanup(self.desk.stop)
  (self.old/'data'/'取込').mkdir(parents=True);(self.old/'data'/'取込'/'a.csv').write_bytes('番号,品名\r\n1,x\r\n'.encode('cp932'))
  s,lay=self.desk.json('POST','/api/text-layouts',{'name':'読み方','mode':'delimited','delimiter':'comma','header_row':True,'encoding':'cp932','columns':[{'name':'番号','field':1},{'name':'品名','field':2}]});self.assertEqual(s,200,lay)
  c=self.desk.json('GET','/api/config')[1];job=lambda n,**k:{'id':n,'name':n,'enabled':True,'source':'text','text_path':'.\\取込\\a.csv','layout_id':lay['layout']['id'],'rne':'','rne_path':'','output_folder':'.\\出す','output_format':'csv','output_file':n+'.csv','naming_mode':'fixed','schedules':[],**k}
  c['jobs']=[job('日次',schedules=[self.RULE,{**self.RULE,'name':'一定','type':'interval','interval_minutes':60}]),job('手動'),job('休み',enabled=False,schedules=[self.RULE])]
  c['rne_folder']=str(self.top/'共有'/'rne');c['settings']['retry_max']=4
  s,b=self.desk.json('PUT','/api/config',c);self.assertEqual(s,200,b);self.pause(self.desk,False)
  self.s=Server(self.home,env={**os.environ,'DATARELAY_DESKTOP_HOME':str(self.old)});self.addCleanup(self.s.stop)
  lock=self.old/'runtime'/'window.lock';lock.parent.mkdir(exist_ok=True);self.lock=open(lock,'wb');self.addCleanup(self.lock.close)
  if os.name=='nt':import msvcrt;msvcrt.locking(self.lock.fileno(),msvcrt.LK_NBLCK,1)
  else:import fcntl;fcntl.flock(self.lock,fcntl.LOCK_EX|fcntl.LOCK_NB)

 @staticmethod
 def pause(server,on,**k):return server.json('POST','/api/schedule-pause',{'paused':on,**k})
 def look(self):
  s,b=self.s.json('GET','/api/server/handover');self.assertEqual(s,200,b);return b
 def bring(self,**k):return self.s.json('POST','/api/server/handover',{},**k)
 def config(self):return self.s.json('GET','/api/config')[1]
 def job(self,name):return next(j for j in self.config()['jobs'] if j['name']==name)

 def test_bring_try_switch(self):
  files=lambda:{f:f.read_bytes() for d in ('cache','data','runtime') for f in (self.old/d).rglob('*') if f.is_file() and f.name!='window.lock'}
  b=self.look();self.assertEqual((b['step'],b['missing'],b['desktop']['jobs'],b['desktop']['rules'],b['desktop']['runs'],b['desktop']['open'],b['server']['paused'],b['at']),('first',3,3,2,True,True,True,None),b)
  self.assertEqual(self.pause(self.desk,False)[0],200);time.sleep(2);before=files()
  s,b=self.bring();self.assertEqual(files(),before,'デスクトップ版には、何も書かない');self.assertEqual((s,b['added'],b['replaced'],b['notes']),(200,['日次','手動','休み'],[],[]),b)
  c=self.config();j=self.job('日次');data=os.path.realpath(self.old/'data')
  self.assertEqual([os.path.normcase(j[k].replace('\\',os.sep)) for k in ('text_path','output_folder')],[os.path.normcase(os.path.join(data,*p)) for p in (('取込','a.csv'),('出す',))],'相対の道は、デスクトップ版で指していた所へ')
  self.assertEqual((c['rne_folder'],c['settings']['retry_max'],c['backup_folder']),(str(self.top/'共有'/'rne'),4,'<PC>\\backup'))
  self.assertEqual(j['layout_id'],c['text_layouts'][0]['id']);self.assertEqual([r['type'] for r in j['schedules']],['daily','interval']);self.assertFalse(self.job('休み')['enabled'])
  # デスクトップ版で動いているあいだは、始められない
  self.assertEqual(self.look()['step'],'try');s,b=self.pause(self.s,False);self.assertEqual((s,'デスクトップ版' in b['error']),(409,True),b)
  until=time.strftime('%Y-%m-%dT%H:%M',time.localtime(time.time()+3600));self.assertEqual(self.pause(self.desk,True,until=until)[0],200)
  b=self.look();self.assertEqual((b['step'],b['desktop']['until']),('try',until),'1 時間だけ止めたのは、止めたことにならない');self.assertEqual(self.pause(self.s,False)[0],409)
  self.assertEqual((self.pause(self.s,True,until=until)[0],self.pause(self.s,True)[0]),(409,200),'時刻を決めて、あとで始めるのも同じ')
  self.assertEqual(self.pause(self.desk,True)[0],200);self.assertEqual(self.look()['step'],'go')
  s,b=self.pause(self.s,False);self.assertEqual(s,200,b);b=self.look();self.assertEqual((b['step'],b['server']['rules'],b['changed']),('done',2,False),b)
  # あとからデスクトップ版が動き出したら、分かる
  self.assertEqual(self.pause(self.desk,False)[0],200);b=self.look();self.assertEqual((b['step'],b['both']),('both',1),b)
  self.assertEqual(self.pause(self.s,True,until=until)[0],200,'動いている物を止めるのは、妨げない')
  self.assertEqual(self.pause(self.s,True)[0],200);self.assertEqual(self.look()['step'],'try')
  self.assertIn('デスクトップ版から持ってくる',[a['act'] for a in self.s.json('GET','/api/server/actions')[1]['actions']])

 def test_bringing_again_follows_the_desktop(self):
  self.assertEqual(self.bring()[0],200);c=self.config();mine={**c['jobs'][0],'id':'x','name':'サーバーだけ','schedules':[]};c['jobs']=[{**c['jobs'][0],'comment':'直した'},*c['jobs'][1:],mine];self.assertEqual(self.s.json('PUT','/api/config',c)[0],200)
  d=self.desk.json('GET','/api/config')[1];d['jobs'][0]['schedules']=[];d['jobs'][1]['comment']='新しい';self.assertEqual(self.desk.json('PUT','/api/config',d)[0],200);self.assertTrue(self.look()['changed'])
  s,b=self.bring();self.assertEqual((s,b['added'],len(b['replaced'])),(200,[],3),b)
  self.assertEqual([(j['name'],j['comment'],len(j['schedules'])) for j in self.config()['jobs']],[('日次','',0),('手動','新しい',0),('休み','',1),('サーバーだけ','',0)],'予定を外した対象は、予定も外れる')
  self.assertFalse(self.look()['changed'])

 def test_the_same_turn_does_not_run_twice(self):
  """デスクトップ版が済ませた回を、切り替えた直後のサーバー版が、猶予のあいだにもう一度動かさない。"""
  now=time.localtime();d=self.desk.json('GET','/api/config')[1];d['jobs'][0]['schedules']=[{**self.RULE,'time':time.strftime('%H:%M',now)}];self.assertEqual(self.desk.json('PUT','/api/config',d)[0],200)
  self.assertEqual(self.pause(self.desk,True)[0],200);self.assertEqual(self.pause(self.s,False)[0],200,'重なる予定が無ければ、止めない')
  self.assertEqual(self.bring()[0],200);self.assertEqual(self.look()['step'],'done');time.sleep(6)
  self.assertNotIn('SCHEDULE_BATCH_READY',(self.home/'logs'/'app.log').read_text('utf-8'))

 def test_a_closed_desktop_does_not_block_but_is_told(self):
  self.assertEqual(self.bring()[0],200);self.lock.close();b=self.look();self.assertEqual((b['step'],b['desktop']['runs'],b['desktop']['open']),('go',True,False),b)
  self.assertEqual(self.pause(self.s,False)[0],200);self.assertEqual(self.look()['step'],'done')

 def test_only_the_manager_and_only_when_it_can_be_read(self):
  edit=self.s.person('編集','edit')[1]
  for m in ('GET','POST'):self.assertEqual(self.s.json(m,'/api/server/handover',cookie=edit)[0],403)
  self.desk.stop();db=self.old/'cache'/'app_settings.sqlite3';kept=db.read_bytes();db.write_bytes(b'broken'*200)
  b=self.look();self.assertTrue(b['found'] and '読めませんでした' in b['problem'],b);self.assertEqual(self.bring()[0],400);self.assertEqual(self.config()['jobs'],[])
  self.assertEqual(self.pause(self.s,False)[0],200,'読めないときに、サーバー版まで止めない')
  db.unlink();self.assertEqual(self.look(),{'ok':True,'found':False});db.write_bytes(kept)


class PlacesTest(unittest.TestCase):
 """対象が読み書きできる場所を絞る。外の物は、中身も、在るかどうかも、どの口からも出てこない。"""
 MARK='SECRET7731'
 @classmethod
 def setUpClass(cls):
  cls.tmp=Place();cls.top=pathlib.Path(cls.tmp.name);cls.home=cls.top/'home'
  cls.open,cls.shut=cls.top/'共有',cls.top/'よそ'
  for d in (cls.open,cls.shut):
   d.mkdir();text=cls.MARK if d==cls.shut else 'A1'
   (d/'a.csv').write_bytes(f'番号,品名\r\n{text},x\r\n'.encode('cp932'))
   (d/'a.RNE').write_bytes(f'NAVI>\r\nLWT\r\n{text}\r\n'.encode('cp932'))
  cls.s=Server(cls.home);_,cls.edit=cls.s.person('編集する人','edit');_,cls.view=cls.s.person('見る人','view')
  st,b=cls.s.json('POST','/api/text-layouts',{'name':'読み方','mode':'delimited','delimiter':'comma','header_row':True,'encoding':'cp932','columns':[{'name':'番号','field':1},{'name':'品名','field':2}]},cookie=cls.edit)
  if st!=200:raise AssertionError(b)
  cls.lid=cls.config()['text_layouts'][0]['id']

 @classmethod
 def tearDownClass(cls):
  cls.s.stop();cls.tmp.cleanup()

 @classmethod
 def config(cls):return cls.s.json('GET','/api/config')[1]
 def setUp(self):self.decide([]);self.save([])
 def decide(self,folders,**k):return self.s.json('PUT','/api/server/places',{'folders':[str(f) for f in folders]},**k)
 def job(self,i,src=None,out=None,**k):
  return {'id':i,'name':i,'enabled':True,'source':'text','text_path':str(src or self.open/'a.csv'),'layout_id':self.lid,'rne':'','rne_path':'','output_folder':str(out or self.open),
   'output_format':'csv','output_file':i+'.csv','naming_mode':'fixed','schedules':[],**k}
 def save(self,jobs,**k):
  c=self.config();c['jobs']=jobs;return self.s.json('PUT','/api/config',c,**k)
 def run_job(self,i):
  """流して、終わりまで待つ。その対象の記録を返す。"""
  log=self.home/'logs'/'app.log';had=log.stat().st_size
  st,b=self.s.json('POST','/api/run',{'job_ids':[i]},cookie=self.edit);self.assertEqual(st,200,b);end=time.time()+60;new=''
  while time.time()<end:
   time.sleep(.2)
   with open(log,'rb') as f:f.seek(had);new=f.read().decode('utf-8','replace')
   if 'COMMAND_QUEUE_END' in new:return new
  self.fail('終わらない: '+new[-1500:])

 def test_the_servers_own_place_is_kept_from_every_job(self):
  db=self.home/'data'/'Config'/'app_settings.sqlite3'
  for out,f,fmt in ((db.parent,'app_settings.sqlite3','sqlite3'),(self.home,'a.csv','csv'),(self.home/'data'/'output'/'..'/'Config','a.csv','csv')):
   st,b=self.save([self.job('壊す',out=out,output_file=f,output_format=fmt)],cookie=self.edit)
   self.assertEqual((st,'アプリ自身の置き場' in b['error'],'壊す' in b['error']),(400,True,True),b)
  st,b=self.save([self.job('のぞく',src=self.home/'accounts.json')]);self.assertEqual(st,400,'管理する人でも、対象には使えない')
  self.assertEqual(self.save([self.job('既定',out=self.home/'data'/'output')],cookie=self.edit)[0],200,'出力先の既定は使える')
  self.assertIn('ok=True',self.run_job('既定'))
  look=lambda who,at:self.s.json('POST','/api/server/files',{'at':str(at)},cookie=who)
  for who in (self.edit,self.s.cookie):self.assertEqual(look(who,self.home)[0],400)
  self.assertEqual(look(self.edit,self.home/'data')[0],200)

 def test_jobs_stay_inside_the_chosen_places(self):
  self.assertEqual(self.save([self.job('中'),self.job('前からの外',src=self.shut/'a.csv',out=self.shut)])[0],200,'決める前は、どこでも使える')
  self.assertIn('ok=True',self.run_job('前からの外'));(self.shut/'前からの外.csv').unlink()
  self.assertEqual(len(self.s.json('GET','/api/server/outputs',cookie=self.view)[1]['jobs']['前からの外']),0)
  st,b=self.decide([self.open]);self.assertEqual(st,200,b)
  self.assertEqual([(f['path'],f['there'],f['jobs']) for f in b['folders']],[(str(self.open),True,['中'])])
  self.assertEqual([(o['path'],o['jobs']) for o in b['outside']],[(str(self.shut),['前からの外'])],'外に出る対象が分かる')
  self.assertIn('ok=True',self.run_job('中'))
  t=self.run_job('前からの外');self.assertIn('ok=False',t);self.assertIn('使ってよい場所の外',t);self.assertFalse((self.shut/'前からの外.csv').exists())
  # 前からの対象が外にあっても、ほかの対象は直せる。外を新しく足すのは断る
  jobs=self.config()['jobs'];jobs[0]['name']='中・改';self.assertEqual(self.save(jobs,cookie=self.edit)[0],200)
  for k in ({'src':self.shut/'a.csv'},{'out':self.shut/'新'},{'src':self.open/'..'/'よそ'/'b.csv'}):
   for who in (self.edit,self.s.cookie):
    st,b=self.save([*jobs,self.job('足す',**k)],cookie=who);self.assertEqual((st,'使ってよい場所の外' in b.get('error','')),(400,True),b)
  (self.shut/'前からの外.csv').write_text(self.MARK)
  self.assertEqual(self.s.json('GET','/api/server/outputs',cookie=self.view)[1]['jobs']['前からの外'],[],'外の物は受け取れない')
  s,_,b=self.s.ask('GET','/api/data-viewer/'+urllib.parse.quote('前からの外'),cookie=self.view);self.assertNotIn(self.MARK,b.decode())
  (self.shut/'前からの外.csv').unlink()

 def test_a_query_cannot_make_its_way_out(self):
  self.decide([self.open]);half=str(self.shut);cut=len(half)//2
  q='let p = "%s" & "%s", s = Csv.Document(File.Contents(p), [Delimiter=",", Encoding=932]), h = Table.PromoteHeaders(s) in h'%(half[:cut],half[cut:]+os.sep+'a.csv')
  st,b=self.s.json('POST','/api/m-queries',{'name':'計算した道','code':q},cookie=self.edit);self.assertEqual(st,200,b)
  c=self.config();qid=next(x['id'] for x in c['m_queries'] if x['name']=='計算した道')
  self.assertEqual(self.save([self.job('式',source='mquery',query_id=qid,text_path='',layout_id='')],cookie=self.edit)[0],200)
  t=self.run_job('式');self.assertIn('ok=False',t);self.assertIn('使ってよい場所の外',t)
  self.assertFalse((self.open/'式.csv').exists())
  for code in (q,'let s = Folder.Files("%s"){0}[Content] in Csv.Document(s)'%half):
   s,_,b=self.s.ask('POST','/api/m-query/preview',{'code':code,'name':''},cookie=self.edit);self.assertNotIn(self.MARK,b.decode())

 @staticmethod
 def same(text,folder):
  """答えから、違ってよい所だけを消す: 送ったフォルダーの名前（道の残りは 2 つとも同じなので、区切りの書き方に左右されない）と、測った時間。"""
  return re.sub(r'"timing":\s*\{[^}]*\}|"(?:elapsed|seconds|at|now|time|updated_at)":\s*[^,}]+','',text.replace(folder,'所'))

 def test_only_the_name_and_the_clock_are_ignored(self):
  a,b=(r"""{"m":"File.Contents(\\"D:\\\\\\\\t\\\\\\\\%s\\")","timing":{"parse":%s,"show":0.0},"elapsed":%s}"""%x for x in (('よそ','0.0','0.1'),('虚空','0.001','0.2')))
  self.assertEqual(self.same(a,'よそ'),self.same(b,'虚空'))
  self.assertNotEqual(self.same('{"error":"ありません: よそ"}','よそ'),self.same('{"error":"使えません: 虚空"}','虚空'),'答えの違いは残る')

 def test_nothing_outside_comes_back_from_any_question(self):
  """編集する人が送れる口のすべてに、外の道をあらゆる項目で送る。外に在る物と無い物で、答えが変わらない（道の長さはそろえる）。"""
  self.decide([self.open]);self.assertEqual(self.save([self.job('中')])[0],200)
  rows=re.findall(r'\("(\w+)", "(/api/[^"]+)", (VIEW|RUN|EDIT), "([^"]*)"\)',(ROOT/'desktop/server/src/roles.rs').read_text('utf-8'))
  asks=[p.replace('<kind>','columns') for m,p,_,act in rows if m=='POST' and not act and '<' not in p.replace('<kind>','')]
  self.assertGreater(len(asks),25)
  def body(p,folder):
   lay={'name':'x','mode':'delimited','delimiter':'comma','header_row':True,'encoding':'cp932','sample_path':p,'columns':[{'name':'番号','field':1}]}
   src=[{'alias':'A','path':p,'format':'csv'},{'alias':'B','path':str(self.open/'a.csv'),'format':'csv'}]
   rec={'name':'x','sources':src,'joins':[{'type':'left','keys':[{'left':'番号','right':'番号'}]}],'columns':[{'from':'A','column':'番号'}]}
   return {'path':p,'value':p,'rne_path':p,'rne':p,'text_path':p,'sample_path':p,'format':'csv','layout':lay,'layout_id':self.lid,'recipe':rec,**rec,'item':'rne','job_id':'中','index':0,
    'code':'let s = Csv.Document(File.Contents("%s")) in s'%p,'folder':{'path':folder},'job':self.job('中',src=p,out=folder,rne_path=p),'output_folder':folder,'lines':5}
  def answer(path,p,folder,flat):
   b=body(str(p),str(folder))
   if flat:b['folder']=str(folder)
   s,_,r=self.s.ask('POST',path,b,cookie=self.edit)
   return s,self.same(r.decode('utf-8','replace'),folder.name)
  for path in asks:
   for flat in (False,True):
    for name in ('a.csv','a.RNE'):
     there=answer(path,self.shut/name,self.shut,flat);none=answer(path,self.top/'虚空'/name,self.top/'虚空',flat)
     with self.subTest(path=path,name=name,flat=flat):self.assertNotIn(self.MARK,there[1]);self.assertEqual(there,none)

 def test_choosing_shows_only_the_chosen_places(self):
  self.decide([self.open]);look=lambda who,**b:self.s.json('POST','/api/server/files',b,cookie=who)
  st,b=look(self.edit);self.assertEqual((st,b['at'],b['roots'],b['drives'],len(b['trail'])),(200,str(self.open),[str(self.open)],[],1))
  st,b=look(self.edit,at=str(self.shut));self.assertEqual((st,'使ってよい場所の外' in b['error']),(400,True))
  self.assertEqual(look(self.edit,places=[str(self.shut),str(self.open)])[1]['places'],[None,str(self.open)])
  st,b=look(self.s.cookie,at=str(self.shut));self.assertEqual((st,[f['name'] for f in b['files']]),(200,['a.csv','a.RNE'][::1] if b['files'][0]['name']=='a.csv' else ['a.RNE','a.csv']),'管理する人は、決めるために外も見られる')

 def test_only_managers_decide(self):
  for who in (self.edit,self.view):
   self.assertEqual((self.s.json('GET','/api/server/places',cookie=who)[0],self.decide([],cookie=who)[0]),(403,403))
  for bad in ('output','..',str(self.home),str(self.home/'data'),''):self.assertEqual(self.decide([bad])[0],400,bad)
  self.assertEqual(self.s.json('PUT','/api/server/places',{})[0],400)
  self.assertEqual([f['path'] for f in self.decide([self.open,f'"{self.open}"'])[1]['folders']],[str(self.open)],'同じ場所は 1 つにする')
  self.assertTrue(any(a['act']=='読み書きできる場所を決める' and a['target']==str(self.open) for a in self.s.json('GET','/api/server/actions')[1]['actions']))

 def test_a_broken_list_closes_everything(self):
  self.assertEqual(self.save([self.job('中')])[0],200);(self.home/'places.json').write_text('{')
  try:
   self.assertTrue(self.s.json('GET','/api/server/places')[1]['broken'])
   self.assertEqual(self.s.json('POST','/api/server/files',{'at':str(self.open)},cookie=self.edit)[0],400)
   t=self.run_job('中');self.assertIn('ok=False',t);self.assertIn('places.json',t)
  finally:self.decide([])


if __name__=='__main__':unittest.main()
