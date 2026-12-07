"""Navigator API を呼ぶ層（desktop/core/src/navi.rs・段 N1a）が、Python（lib/navigator_api.py の NavigatorApi）と同じか。

実機の Navigator サーバーへは、ここではつながらない。SymNaviA.dll の代わりに、同じ名前の関数を公開する偽の DLL（desktop/fakenavi）を作り、
Python（ctypes）と Rust（libloading）へ同じ操作の並びを流して、次を比べる。
  - 偽の DLL が記録した、呼び出しの順序と引数（FAKENAVI_TRACE。パスワードは伏せてある）
  - 操作ごとの結果（行数・列数・ダウンロードした行数）と、失敗の文（rc・名前・サーバーのメッセージまで同じ）
  - 保存したファイルの中身
文字コードは cp932 にして比べる（日本語の Windows と同じ形。CI の英語版 Windows は cp1252 で日本語の名前を扱えない）。
管理ポイント・期間・データ項目・列分割・行の条件は、次の段（N1b・N1c）で足す。
実機の確認は、この層を使う窓を DATARELAY_SHADOW=1 で起動して、Python の答えと並べて比べる。
実行: python -m unittest tests.test_rust_navi -v
"""
import ctypes,json,os,subprocess,sys,tempfile,types,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path[:0]=[str(ROOT),str(ROOT/'lib'),str(ROOT/'tests')]
from test_rust_parity import core_exe  # noqa: E402
import navigator_api as N  # noqa: E402


def fake_dll():
 """偽の DLL（desktop/target/debug の libfakenavi.so・fakenavi.dll）。無ければ、先に cargo build を流してもらう。"""
 names=('fakenavi.dll',) if os.name=='nt' else ('libfakenavi.so',)
 found=[p for k in ('debug','release') for n in names for p in [ROOT/'desktop'/'target'/k/n] if p.is_file()]
 if not found:raise AssertionError('偽の DLL（desktop/fakenavi）がありません。先に `cd desktop && cargo build --locked` を流してください')
 return max(found,key=lambda p:p.stat().st_mtime)


def py_api(dll):
 """Python の NavigatorApi を、偽の DLL へつないで作る（本物の __init__ は Windows とパスの探索が前提なので通さず、読み込みのあとの形だけ作る）。"""
 N._ansi=lambda v:str(v).encode('cp932')           # mbcs は Windows にしか無い。日本語の Windows と同じ形で比べる
 N.ANSI='cp932'
 # Linux の c_long は 64 ビット。本物の DLL の引数（32 ビット）に合わせた幅へ（Windows の c_long は 32 ビットで、同じ）
 shim=types.SimpleNamespace(**{k:getattr(ctypes,k) for k in dir(ctypes) if not k.startswith('__')});shim.c_long=ctypes.c_int32
 N.ctypes=shim
 a=object.__new__(N.NavigatorApi)
 a.dll=(ctypes.WinDLL if os.name=='nt' else ctypes.CDLL)(str(dll));a.dll_path=str(dll);a.log=None;a.opened=False;a.catalog=0
 a._bind()
 return a


PY_RUNNER=r"""
import json,sys
sys.path[:0]=[sys.argv[1],sys.argv[1]+'/lib',sys.argv[1]+'/tests']
import test_rust_navi as T
print(json.dumps(T.run_python_here(sys.argv[2],json.loads(sys.stdin.read())),ensure_ascii=False))
"""


def run_python(dll,ops):
 """Python の NavigatorApi で流す。偽の DLL の世界はプロセスごとに新しい（読み込んだ DLL の中に状態があるため）ので、毎回新しいプロセスで。"""
 r=subprocess.run([sys.executable,'-c',PY_RUNNER,str(ROOT),str(dll)],input=json.dumps(ops,ensure_ascii=False),capture_output=True,text=True,
                  encoding='utf-8',timeout=120,env=dict(os.environ,PYTHONIOENCODING='utf-8'))
 if r.returncode:raise AssertionError(r.stderr[-2000:])
 return json.loads(r.stdout.strip().splitlines()[-1])


def run_python_here(dll,ops):
 """操作の並び（navi_run と同じ書式）を、Python の NavigatorApi で流す。→ 操作ごとの {"ok":…} か {"error":…}"""
 a=py_api(dll);out=[]
 for step in ops:
  op=step['op'];h=step.get('h',a.catalog)
  try:
   if op=='open_session':a.open_session(step['user'],step['password'],step.get('server',''));r=None
   elif op=='open_catalog':r=a.open_catalog(step['path'])[0]
   elif op=='execute':r=a.execute(h)[0]
   elif op=='execute_deferred':r=a.execute_deferred(h)[0]
   elif op=='execute_header_only':_t,got,n=a.execute_header_only(h,step['path'],step.get('rows',1));r=[got,n]
   elif op=='terminate_download':r=bool(a.terminate_download(h))
   elif op=='dimensions':r=list(a.dimensions(h))
   elif op=='save_csv':a.save_csv(h,Path(step['path']),step.get('repeat',False));r=None
   elif op=='save_txt':a.save_txt(h,Path(step['path']));r=None
   elif op=='save_xlsx':a.save_xlsx(h,Path(step['path']));r=None
   elif op=='save_xls':a.save_xls(h,Path(step['path']));r=None
   elif op=='close_catalog':a.dll.NaviCloseCatalog(a.catalog);a.catalog=0;r=None
   elif op=='close_session':a.dll.NaviCloseSession();r=None
   else:raise KeyError(op)
   out.append({'ok':r})
  except N.NavigatorApiError as e:out.append({'error':str(e)})
  except (RuntimeError,FileNotFoundError,UnicodeError) as e:out.append({'error':str(e)})
 return out


def run_rust(dll,ops):
 q=json.dumps({'fn':'navi_run','args':{'dll':str(dll),'ops':ops}},ensure_ascii=False)+'\n'
 r=subprocess.run([str(core_exe()),'call'],input=q,capture_output=True,text=True,encoding='utf-8',timeout=120)
 if r.returncode:raise AssertionError(r.stderr[-2000:])
 a=json.loads(r.stdout.strip().splitlines()[-1])
 if not a['ok']:raise AssertionError(a['error'])
 return a['result']


def read_trace(path):
 try:return [json.loads(x) for x in Path(path).read_text(encoding='utf-8').splitlines() if x.strip()]
 except FileNotFoundError:return []


class NaviParityTest(unittest.TestCase):
 maxDiff=None

 def both(self,ops_for,tmp):
  """同じ操作の並びを Python と Rust へ流す。→ (結果, 呼び出しの記録) の組を 2 つ。ops_for(side) は、その側に書き出すファイルの置き場を使った並び。"""
  dll=fake_dll();res={}
  for side,runner in (('py',run_python),('rs',run_rust)):
   # Windows の一時フォルダーは短い名前（RUNNER~1）で来る。RNE を開くときの道は、両方とも長い名前へ正規化されるので、置き場を先に長い名前へそろえる
   d=Path(tmp).resolve()/side;d.mkdir()
   trace=d/'trace.jsonl';os.environ['FAKENAVI_TRACE']=str(trace)
   try:res[side]=(runner(dll,ops_for(d)),read_trace(trace),d)
   finally:os.environ.pop('FAKENAVI_TRACE',None)
  return res

 def run_case(self,ops_for):
  with tempfile.TemporaryDirectory() as tmp:
   r=self.both(ops_for,tmp)
   (py_res,py_trace,py_dir),(rs_res,rs_trace,rs_dir)=r['py'],r['rs']
   # 保存先の道は、側ごとの置き場が違うので、置き場より下だけを残して比べる
   def norm(v,d):
    # 置き場（長い名前に直した形・短い名前のままの形のどちらでも）を <D> に置き換える。Windows の道は \\ が JSON で 2 重になる
    text=json.dumps(v,ensure_ascii=False)
    for form in {str(d),str(Path(tmp)/d.name),str(d.resolve())}:text=text.replace(form.replace('\\','\\\\'),'<D>')
    return json.loads(text)
   self.assertEqual(norm(rs_res,rs_dir),norm(py_res,py_dir),'操作ごとの結果と失敗の文')
   self.assertEqual(norm(rs_trace,rs_dir),norm(py_trace,py_dir),'呼び出しの順序と引数')
   files=lambda d:{p.name:p.read_text(encoding='utf-8') for p in sorted(d.iterdir()) if p.name!='trace.jsonl'}
   self.assertEqual(files(rs_dir),files(py_dir),'保存したファイルの中身')
   return py_res,py_trace,files(py_dir)

 def rne(self,d,name='受注.RNE'):
  p=d/name;p.write_text('x',encoding='utf-8');return p

 def test_basic_extraction(self):
  def ops(d):
   rne=self.rne(d)
   return [{'op':'open_session','user':'ok','password':'pw','server':'srv'},{'op':'open_catalog','path':str(rne)},{'op':'execute'},
           {'op':'dimensions'},{'op':'save_csv','path':str(d/'out.csv')},{'op':'save_csv','path':str(d/'rep.csv'),'repeat':True},
           {'op':'save_txt','path':str(d/'out.txt')},{'op':'save_xlsx','path':str(d/'out.xlsx')},{'op':'save_xls','path':str(d/'out.xls')},
           {'op':'close_catalog'},{'op':'close_session'}]
  res,trace,files=self.run_case(ops)
  self.assertTrue(all('error' not in x for x in res),res)
  self.assertEqual(res[3]['ok'],[3,2]);self.assertEqual(res[2]['ok'],3)
  self.assertEqual([t['fn'] for t in trace],['NaviOpenSession','NaviIsSessionOpened','NaviOpenCatalog','NaviExecuteCatalog','NaviGetRecordNumber','NaviGetFieldNumber']+['NaviSaveData']*5+['NaviCloseCatalog','NaviCloseSession'])
  self.assertEqual(files['out.csv'],'a,b\n1,10\n2,20\n3,30\n')
  # 保存の指定（種類・ラベルを繰り返すか）: CSV=1・TXT=2・XLSX=5・XLS=9 / RNE の設定のまま=16・繰り返す=4
  self.assertEqual([t['args'][2:] for t in trace if t['fn']=='NaviSaveData'],[[1,16],[1,4],[2,16],[5,16],[9,16]])

 def test_header_only_and_deferred(self):
  def ops(d):
   rne=self.rne(d)
   return [{'op':'open_session','user':'ok','password':'pw'},{'op':'open_catalog','path':str(rne)},
           {'op':'execute_header_only','path':str(d/'head.csv'),'rows':1},{'op':'execute_header_only','path':str(d/'head2.csv'),'rows':99},
           {'op':'execute_deferred'},{'op':'terminate_download'}]
  res,trace,files=self.run_case(ops)
  self.assertEqual(res[2]['ok'],[1,3],'1 行だけ受け取って打ち切る');self.assertEqual(res[3]['ok'],[3,3],'全件受け取れば（EOD）正常扱い')
  self.assertEqual(files['head.csv'],'a,b\n1,10\n');self.assertEqual(files['head2.csv'],'a,b\n1,10\n2,20\n3,30\n')
  self.assertEqual(res[4]['ok'],3);self.assertEqual(res[5]['ok'],True)

 def test_failures_have_the_same_text(self):
  def ops(d):
   rne=self.rne(d);broken=self.rne(d,'broken.RNE');silent=self.rne(d,'silent.RNE')
   return [{'op':'open_session','user':'ng','password':'x','server':'s'},               # ログオン失敗（NAVI_ERROR_LOGON）
           {'op':'open_session','user':'ok','password':'pw','server':'s'},
           {'op':'open_catalog','path':str(d/'無い.RNE')},                               # 道が無い（呼ぶ前に Python の側で断る）
           {'op':'open_catalog','path':str(broken)},                                      # NAVI_ERROR_CATALOG
           {'op':'open_catalog','path':str(silent)},                                      # サーバーのメッセージが空
           {'op':'open_catalog','path':str(rne)},
           {'op':'save_csv','path':str(d/'無い'/'out.csv')}]                              # 保存先が無い（NAVI_ERROR_SAVEDATA）
  res,trace,files=self.run_case(ops)
  self.assertIn('NaviOpenSession失敗 rc=0x6 name=NAVI_ERROR_LOGON api_rc=0x1 detail_code=0x6 detail_name=NAVI_ERROR_LOGON server_message_rc=0x0 server_message=ログオンに失敗しました',res[0]['error'])
  self.assertIn('RNEカタログがありません',res[2]['error'])
  self.assertIn('name=NAVI_ERROR_CATALOG',res[3]['error']);self.assertIn('name=NAVI_ERROR_SAVEDATA',res[6]['error'])
  self.assertIn('server_message_rc=0x0 server_message=(なし)',res[4]['error'],'メッセージが空のときは「(なし)」と書く')
  self.assertEqual([t['fn'] for t in trace if t['fn']=='NaviOpenCatalog'],['NaviOpenCatalog']*3,'道が無いときは DLL を呼ばない（broken・silent・正常の 3 回だけが届く）')
  # パスワードは記録に残さない
  self.assertTrue(all('pw' not in json.dumps(t) for t in trace))

 def test_japanese_names_are_sent_as_cp932(self):
  def ops(d):
   rne=self.rne(d,'受注データ.RNE')
   return [{'op':'open_session','user':'ok','password':'pw','server':'サーバー'},{'op':'open_catalog','path':str(rne)},{'op':'save_csv','path':str(d/'出力ファイル.csv')}]
  res,trace,files=self.run_case(ops)
  self.assertTrue(all('error' not in x for x in res),res)
  self.assertIn('出力ファイル.csv',files)


if __name__=='__main__':
 unittest.main()
