"""サーバー版（desktop/server。DataRelayServer）を本物のまま起こし、HTTP で確かめる。

- 開けるのは、起動ごとの鍵を持つブラウザーだけ（宛先の名前・送り元も確かめる）
- 127.0.0.1 だけで待つ（ほかの PC からは届かない）
- 画面・設定・抽出（本物のワーカー）・ダウンロードが動く
- 窓だけができる操作は、使えないと答える
- 止めると、同じ置き場でまた起こせる。同じ置き場では 2 つ動かない
実行: python -m unittest tests.test_server -v
"""
import http.client,json,os,pathlib,re,signal,socket,subprocess,sys,tempfile,threading,time,unittest

ROOT=pathlib.Path(__file__).resolve().parent.parent
NAME='DataRelayServer'+('.exe' if os.name=='nt' else '')


def server_exe():
 """いちばん新しく作った物（debug／release）。"""
 found=[p for k in ('debug','release') for p in [ROOT/'desktop'/'target'/k/NAME] if p.is_file()]
 return max(found,key=lambda p:p.stat().st_mtime) if found else None


def free_port():
 with socket.socket() as s:
  s.bind(('127.0.0.1',0));return s.getsockname()[1]


class Server:
 def __init__(self,home,port=None):
  self.port=port or free_port()
  flags=subprocess.CREATE_NEW_PROCESS_GROUP if os.name=='nt' else 0
  self.p=subprocess.Popen([str(server_exe()),'--port',str(self.port),'--home',str(home),'--program',str(ROOT)],
   stdout=subprocess.PIPE,stderr=subprocess.STDOUT,creationflags=flags)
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
  self.cookie=f'datarelay_key_{self.port}={self.key}'

 def ask(self,method,path,body=None,**over):
  """over: host・origin・cookie（None なら付けない）。"""
  h={'Host':f'127.0.0.1:{self.port}','Origin':f'http://127.0.0.1:{self.port}','Cookie':self.cookie}
  h.update({k.title():v for k,v in over.items()})
  c=http.client.HTTPConnection('127.0.0.1',self.port,timeout=30)
  try:
   c.putrequest(method,path,skip_host=True)
   data=b'' if body is None else json.dumps(body).encode()
   for k,v in h.items():
    if v is not None:c.putheader(k,v)
   if data:c.putheader('Content-Type','application/json')
   c.putheader('Content-Length',str(len(data)));c.endheaders(data)
   r=c.getresponse();return r.status,dict((k.lower(),v) for k,v in r.getheaders()),r.read()
  finally:c.close()

 def json(self,method,path,body=None):
  s,_,b=self.ask(method,path,body);return s,json.loads(b)

 def stop(self):
  if self.p.poll() is None:
   self.p.send_signal(signal.CTRL_BREAK_EVENT if os.name=='nt' else signal.SIGINT)
   try:self.p.wait(40)
   except subprocess.TimeoutExpired:self.p.kill();self.p.wait()
  self.reader.join(5);self.p.stdout.close()
  return self.p.returncode


class ServerTest(unittest.TestCase):
 @classmethod
 def setUpClass(cls):
  if not server_exe():raise AssertionError(f'サーバー（desktop/target/debug/{NAME}）がありません。先に `cd desktop && cargo build --locked` を流してください')
  cls.tmp=tempfile.TemporaryDirectory(ignore_cleanup_errors=True);cls.home=pathlib.Path(cls.tmp.name)/'home'
  cls.s=Server(cls.home)

 @classmethod
 def tearDownClass(cls):
  cls.s.stop();cls.tmp.cleanup()

 def test_the_key_becomes_a_cookie_and_leaves_the_address(self):
  s,h,_=self.s.ask('GET',f'/?key={self.s.key}',cookie=None,origin=None)
  self.assertEqual((s,h['location']),(303,'/'))
  for word in (self.s.cookie,'HttpOnly','SameSite=Strict'):self.assertIn(word,h['set-cookie'])
  s,h,b=self.s.ask('GET','/',origin=None)
  self.assertEqual(s,200);self.assertIn('DataRelay',b.decode());self.assertIn("script-src 'self'",h['content-security-policy'])
  self.assertEqual(self.s.ask('GET','/static/app.js',origin=None)[0],200)

 def test_strangers_are_refused(self):
  for path in ('/','/api/config','/static/app.js','/?key=x'):
   self.assertEqual(self.s.ask('GET',path,cookie=None)[0],401,path)
  self.assertEqual(self.s.ask('GET','/api/config',host=f'evil.example:{self.s.port}')[0],421)
  for origin in (None,'http://evil.example','null'):
   self.assertEqual(self.s.ask('POST','/api/run',{'job_ids':[]},origin=origin)[0],403,origin)

 def test_only_this_machine_can_reach_it(self):
  """127.0.0.1 以外の自分の住所では、つながらない（0.0.0.0 で待っていない）。"""
  mine={a[4][0] for a in socket.getaddrinfo(socket.gethostname(),None,socket.AF_INET)}-{'127.0.0.1'}
  for ip in mine:
   if ip.startswith('127.') and os.name=='nt':continue
   with socket.socket() as c:
    c.settimeout(3)
    self.assertNotEqual(c.connect_ex((ip,self.s.port)),0,ip)

 def test_window_only_work_is_refused_in_words(self):
  for p in ('pick-file','pick-folder','open-path','shutdown-app','restart-app','stay-resident'):
   s,b=self.s.json('POST','/api/'+p,{})
   self.assertEqual((s,b['kind']),(501,'window_only'),p);self.assertIn('サーバー版',b['error'])
  s,b=self.s.json('GET','/api/desktop-status')
  self.assertEqual((s,b['shell'],b['place']),(200,'server','server'))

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


class ServerLifeTest(unittest.TestCase):
 def test_one_home_one_server_and_it_starts_again(self):
  with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as t:
   home=pathlib.Path(t)/'home';a=Server(home)
   try:
    with self.assertRaisesRegex(AssertionError,'すでに動いています'):Server(home)
    with self.assertRaisesRegex(AssertionError,'ポート .* を開けません'):Server(pathlib.Path(t)/'other',a.port)
    first=a.key
   finally:code=a.stop()
   self.assertEqual(code,0,''.join(a.lines))
   b=Server(home)
   try:self.assertNotEqual(b.key,first,'鍵は起動のたびに変わる')
   finally:b.stop()


if __name__=='__main__':unittest.main()
