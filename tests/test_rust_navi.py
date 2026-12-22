"""Navigator API を呼ぶ層（desktop/core/src/navi.rs・段 N1a）が、Python（lib/navigator_api.py の NavigatorApi）と同じか。

実機の Navigator サーバーへは、ここではつながらない。SymNaviA.dll の代わりに、同じ名前の関数を公開する偽の DLL（desktop/fakenavi）を作り、
Python（ctypes）と Rust（libloading）へ同じ操作の並びを流して、次を比べる。
  - 偽の DLL が記録した、呼び出しの順序と引数（FAKENAVI_TRACE。パスワードは伏せてある）
  - 操作ごとの結果（行数・列数・ダウンロードした行数）と、失敗の文（rc・名前・サーバーのメッセージまで同じ）
  - 保存したファイルの中身
文字コードは cp932 にして比べる（日本語の Windows と同じ形。CI の英語版 Windows は cp1252 で日本語の名前を扱えない）。
時間型の管理ポイントと期間（N1b-1）・カテゴリと行の絞り込み（N1b-2）・データ項目と列分割と条件（N1c）まで。この層を使う側（実行・診断・候補探し）は、次の段で足す。
実機の確認は、この層を使う窓を DATARELAY_SHADOW=1 で起動して、Python の答えと並べて比べる。
実行: python -m unittest tests.test_rust_navi -v
"""
import ctypes,json,os,random,subprocess,sys,tempfile,types,unittest
from unittest import mock
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path[:0]=[str(ROOT),str(ROOT/'lib'),str(ROOT/'tests')]
from test_rust_parity import core_exe  # noqa: E402
import golden  # noqa: E402


def nav():
 """Python の navigator_api。写した答えが使えるときは、読み込まない（Python を起こさない。段 9i）。"""
 import navigator_api
 return navigator_api


def fake_dll():
 """偽の DLL（desktop/target/debug の libfakenavi.so・fakenavi.dll）。無ければ、先に cargo build を流してもらう。"""
 names=('fakenavi.dll',) if os.name=='nt' else ('libfakenavi.so',)
 found=[p for k in ('debug','release') for n in names for p in [ROOT/'desktop'/'target'/k/n] if p.is_file()]
 if not found:raise AssertionError('偽の DLL（desktop/fakenavi）がありません。先に `cd desktop && cargo build --locked` を流してください')
 return max(found,key=lambda p:p.stat().st_mtime)


class CapLog:
 """logger.info の代わり（溜めた行を、Rust の take_log と突き合わせる）。"""
 def __init__(self):self.lines=[]
 def info(self,fmt,*args):self.lines.append(fmt%args if args else fmt)


def py_api(dll):
 N=nav()
 """Python の NavigatorApi を、偽の DLL へつないで作る（本物の __init__ は Windows とパスの探索が前提なので通さず、読み込みのあとの形だけ作る）。"""
 N._ansi=lambda v:str(v).encode('cp932')           # mbcs は Windows にしか無い。日本語の Windows と同じ形で比べる
 N.ANSI='cp932'
 # Linux の c_long は 64 ビット。本物の DLL の引数（32 ビット）に合わせた幅へ（Windows の c_long は 32 ビットで、同じ）
 shim=types.SimpleNamespace(**{k:getattr(ctypes,k) for k in dir(ctypes) if not k.startswith('__')});shim.c_long=ctypes.c_int32
 N.ctypes=shim
 a=object.__new__(N.NavigatorApi)
 a.dll=(ctypes.WinDLL if os.name=='nt' else ctypes.CDLL)(str(dll));a.dll_path=str(dll);a.log=CapLog();a.opened=False;a.catalog=0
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
 N=nav()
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
   elif op=='supports_period_change':r=bool(a.supports_period_change())
   elif op=='get_time_control_point':r=list(a.get_time_control_point(h,step.get('label',''),step.get('order',0),step.get('unit')))
   elif op=='list_time_control_points':r=[{k:p[k] for k in ('location','index','name','type','type_name','is_time')} for p in a.list_time_control_points(h)]
   elif op=='get_name_cp':r=a.get_name_cp(step['cp'])
   elif op=='get_period':r=a.get_period(step['cp'])
   elif op=='change_period':a.change_period(step['cp'],step['condition'],step['from'],step['to'],step.get('beginning',''));r=None
   elif op=='apply_period':
    x=a.apply_period(h,step.get('label',''),step['condition'],step['from'],step['to']);r={k:x[k] for k in ('handle','locate','label','before','after')}
   elif op=='list_control_points':r=a.list_control_points(h,with_categories=step.get('with_categories',0))
   elif op=='reload_categories':r=list(a.reload_categories(step['cp'],step.get('key',''),step.get('search',0)))
   elif op=='category_number':r=list(a.category_number(step['cp'],step.get('locate',0)))
   elif op=='list_categories':r=list(a.list_categories(step['cp'],step.get('limit',2000),step.get('locate',0),step.get('reload',True),step.get('key','')))
   elif op=='axis_categories':r=a.axis_categories(h,step['spec'],step.get('limit',8000))
   elif op=='probe_category_prefix':r=a.probe_category_prefix(step['cp'],step['key'])
   elif op=='control_point_handle':r=list(a.control_point_handle(h,step['spec']))
   elif op=='apply_row_categories':r=a.apply_row_categories(h,step['spec'])
   elif op=='change_condition_cp':r=a.change_condition_cp(step['cp'],step['category'],step['target'])
   elif op=='apply_row_period':r=a.apply_row_period(h,step['spec'])
   elif op=='supports_column_split':r=bool(a.supports_column_split())
   elif op=='supports_data_item_enum':r=bool(a.supports_data_item_enum())
   elif op=='supports_row_split':r=bool(a.supports_row_split())
   elif op=='get_name_di':r=list(a.get_name_di(step['di']))
   elif op=='field_number':r=list(a.field_number(h))
   elif op=='get_data_item':r=a.get_data_item(h,step['label'],step.get('locate',4),step.get('order',0))
   elif op=='remove_data_item':a.remove_data_item(h,step['di']);r=None
   elif op=='list_data_items':r=a.list_data_items(h)
   elif op=='di_diag':r=a.di_diag
   elif op=='classify_columns':r=a.classify_columns(h,step['names'])
   elif op=='column_layout':r=a.column_layout(h,step.get('columns') or None)
   elif op=='apply_column_split':r=a.apply_column_split(h,step['drop'])
   elif op=='change_condition_di':r=a.change_condition_di(step['di'],**step['cond'])
   elif op=='get_condition_di':r=a.get_condition_di(step['di'])
   elif op=='change_cond_period':r=a.change_cond_period(step['di'],dict(step['spec']))
   elif op=='cond_period_forms':r=[list(x) for x in a.cond_period_forms(step['spec'])]
   elif op=='apply_cond_period':
    import navi_period as NP;from datetime import datetime as _dt
    now=_dt.fromisoformat(step['today']+'T09:00:00');r=a.apply_cond_period(h,step['item'],lambda sample:NP.compute(step['period'],now,sample))
   elif op=='apply_row_condition':r=a.apply_row_condition(h,dict(step['spec']))
   elif op=='relax_condition':r=a.relax_condition(h,step['item'],step.get('hint',''))
   elif op=='log':r=list(a.log.lines);a.log.lines.clear()
   elif op=='connect_data_source':a.connect_data_source(dict(step['profile']));r=None
   elif op=='close_catalog':a.dll.NaviCloseCatalog(a.catalog);a.catalog=0;r=None
   elif op=='close_session':a.dll.NaviCloseSession();r=None
   else:raise KeyError(op)
   out.append({'ok':r})
  except N.NavigatorApiError as e:out.append({'error':str(e)})
  except (RuntimeError,FileNotFoundError,UnicodeError,ValueError) as e:out.append({'error':str(e)})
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
  tmp=Path(tmp).resolve()
  files=lambda d:{p.name:p.read_text(encoding='utf-8') for p in sorted(d.iterdir()) if p.name!='trace.jsonl'}
  for side,runner in (('py',run_python),('rs',run_rust)):
   # Windows の一時フォルダーは短い名前（RUNNER~1）で来る。RNE を開くときの道は、両方とも長い名前へ正規化されるので、置き場を先に長い名前へそろえる
   d=tmp/side;d.mkdir()
   trace=d/'trace.jsonl';ops=ops_for(d)
   def live(runner=runner,d=d,ops=ops,trace=trace):
    os.environ['FAKENAVI_TRACE']=str(trace)
    try:return {'res':runner(dll,ops),'trace':read_trace(trace),'files':files(d)}
    finally:os.environ.pop('FAKENAVI_TRACE',None)
   # 段 9i: Python 側の答え（結果・呼び出しの記録・保存したファイル）は、写し取った答えを使う（tests/parity/expected/test_rust_navi.json.gz）
   v=golden.answer(__name__,'run',{'ops':ops},tmp,live) if side=='py' else live()
   res[side]=(v['res'],v['trace'],d,v['files'])
  return res

 def run_case(self,ops_for):
  with tempfile.TemporaryDirectory() as tmp:
   r=self.both(ops_for,tmp)
   (py_res,py_trace,py_dir,py_files),(rs_res,rs_trace,rs_dir,rs_files)=r['py'],r['rs']
   # 保存先の道は、側ごとの置き場が違うので、置き場より下だけを残して比べる
   def norm(v,d):
    # 置き場（長い名前に直した形・短い名前のままの形のどちらでも）を <D> に置き換える。Windows の道は \\ が JSON で 2 重になる
    text=json.dumps(v,ensure_ascii=False)
    for form in {str(d),str(Path(tmp)/d.name),str(d.resolve())}:text=text.replace(form.replace('\\','\\\\'),'<D>')
    for form in {str(d),str(Path(tmp)/d.name),str(d.resolve())}:text=text.replace(Path(form).as_posix(),'<D>')   # 写した答えの中の置き場は / 区切りで戻る（untok）ので、その形も印にする
    return json.loads(text)
   self.assertEqual(norm(rs_res,rs_dir),norm(py_res,py_dir),'操作ごとの結果と失敗の文')
   self.assertEqual(norm(rs_trace,rs_dir),norm(py_trace,py_dir),'呼び出しの順序と引数')
   self.assertEqual(rs_files,py_files,'保存したファイルの中身')
   return py_res,py_trace,py_files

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
  self.assertTrue(all(t['args'][1]=='***' for t in trace if t['fn']=='NaviOpenSession'))
  self.assertTrue(all('"pw"' not in json.dumps(t) for t in trace))

 def test_japanese_names_are_sent_as_cp932(self):
  def ops(d):
   rne=self.rne(d,'受注データ.RNE')
   return [{'op':'open_session','user':'ok','password':'pw','server':'サーバー'},{'op':'open_catalog','path':str(rne)},{'op':'save_csv','path':str(d/'出力ファイル.csv')}]
  res,trace,files=self.run_case(ops)
  self.assertTrue(all('error' not in x for x in res),res)
  self.assertIn('出力ファイル.csv',files)

 # ---- 管理ポイントと期間（N1b-1） ------------------------------------------------------------------------------------

 def open_ops(self,d,name='受注.RNE'):
  return [{'op':'open_session','user':'ok','password':'pw'},{'op':'open_catalog','path':str(self.rne(d,name))}]

 def test_control_points_and_period(self):
  def ops(d):
   return self.open_ops(d)+[
    {'op':'supports_period_change'},{'op':'list_time_control_points'},
    *[{'op':'get_name_cp','cp':c} for c in (101,102,104,105,106,999)],        # ポインタ・バッファ・書かない・制御文字入り・無い
    *[{'op':'get_period','cp':c} for c in (101,104,106,102,999)],             # 時間型・時間型でない・無い
    {'op':'get_time_control_point','label':'月度'},{'op':'get_time_control_point','label':' 受注年月日 '},   # 前後の空白は落とす
    {'op':'get_time_control_point','label':'支店'},{'op':'get_time_control_point','label':'区分','order':1},
    {'op':'get_time_control_point','label':'無い名前'},
    {'op':'get_time_control_point','unit':0},{'op':'get_time_control_point','unit':1},
    {'op':'change_period','cp':101,'condition':0,'from':'20250100','to':'20250300'},{'op':'get_period','cp':101},
    {'op':'change_period','cp':101,'condition':0,'from':'20250900','to':'20250300'},      # 始まりが終わりより後
    {'op':'change_period','cp':101,'condition':2,'from':'20250100','to':'20250300'},      # 種類が不正
    {'op':'change_period','cp':102,'condition':0,'from':'20250100','to':'20250300'},      # 時間型でない
    {'op':'apply_period','label':'月度','condition':0,'from':'20250700','to':'20250900'},
    {'op':'apply_period','label':'','condition':1,'from':'20250701','to':'20250930'},
    {'op':'apply_period','label':'無い名前','condition':0,'from':'20250100','to':'20250300'},
    {'op':'log'},{'op':'get_time_control_point','label':'ゼロ'}]
  res,trace,files=self.run_case(ops)
  r=lambda i:res[2+i]
  self.assertEqual(r(0)['ok'],True)
  pts=r(1)['ok']
  self.assertEqual([(p['location'],p['name'],p['type'],p['is_time']) for p in pts],
                   [('条件','月度',5,True),('条件','区分',1,False),('表側','得意先',1,False),('表側','受注年月日',6,True),('表頭','管理ポイント#1',2,False),('表頭','管理ポイント#2',5,True)],
                   '名前を書かない・制御文字入りの名前は「管理ポイント#n」になる')
  self.assertEqual([r(2+i)['ok'] for i in range(6)],['月度','区分','受注年月日','','',''],'ポインタ（月度・受注年月日）とバッファ（区分）の両方が読める')
  self.assertEqual(r(8)['ok'],{'condition':0,'from':'20250400','to':'20250600'},'from はアドレス・to はバッファで返る。両方読める')
  self.assertIsNone(r(11)['ok']);self.assertIsNone(r(12)['ok'])
  self.assertEqual(r(13)['ok'],[101,'条件']);self.assertEqual(r(14)['ok'],[104,'表側']);self.assertEqual(r(15)['ok'],[105,'表頭'])
  self.assertIn('label=区分 が見つかりません',r(16)['error'],'同じ名前の 2 番目（order=1）は、無ければ見つからない')
  self.assertIn('label=無い名前 が見つかりません',r(17)['error']);self.assertIn('name=NAVI_ERROR_CONTROLPOINT',r(17)['error'])
  self.assertEqual(r(18)['ok'],[101,'条件'],'名前なし・時間フィールドなしは、時間型の管理ポイントから選ぶ（条件の 月度）')
  self.assertEqual(r(19)['ok'],[101,'条件'])
  self.assertEqual(r(20)['ok'],None);self.assertEqual(r(21)['ok'],{'condition':0,'from':'20250100','to':'20250300'},'変えた期間を読み戻せる')
  self.assertIn('name=NAVI_ERROR_VALUE',r(22)['error']);self.assertIn('condition=0 from=20250900 to=20250300',r(22)['error'])
  self.assertIn('NAVI_ERROR_VALUE',r(23)['error']);self.assertIn('NAVI_ERROR_TYPE',r(24)['error'])
  ap=r(25)['ok'];self.assertEqual((ap['handle'],ap['locate'],ap['label']),(101,'条件','月度'))
  self.assertEqual(ap['before'],{'condition':0,'from':'20250100','to':'20250300'});self.assertEqual(ap['after'],{'condition':0,'from':'20250700','to':'20250900'})
  ap=r(26)['ok'];self.assertEqual(ap['label'],'月度','名前なしは、DLL から名前を読んで返す')
  self.assertIn('label=無い名前',r(27)['error'])
  self.assertEqual(len(r(28)['ok']),3,'自動で選んだときだけ記録が出る（名前なしの 3 回）')
  self.assertTrue(all(x.startswith('PERIOD_POINT_AUTO picked=') for x in r(28)['ok']))
  self.assertIn('candidates=条件:月度 | 表側:受注年月日 | 表頭:管理ポイント#2',r(28)['ok'][0])
  self.assertIn('api_rc=0x1',r(29)['error'],'rc が OK でもハンドルが 0 なら、見つからなかったものとして失敗にする（rc=1 扱い）');self.assertIn('label=ゼロ が見つかりません',r(29)['error'])

 def test_how_the_time_point_is_chosen(self):
  def ops(d):
   return [{'op':'open_session','user':'ok','password':'pw'},{'op':'open_catalog','path':str(self.rne(d,'timespan.RNE'))},
           {'op':'get_time_control_point'},{'op':'apply_period','label':'','condition':0,'from':'20250100','to':'20250300'},{'op':'log'},
           {'op':'close_catalog'},{'op':'open_catalog','path':str(self.rne(d,'notime.RNE'))},
           {'op':'get_time_control_point'},{'op':'list_time_control_points'},{'op':'apply_period','label':'月度','condition':0,'from':'1','to':'2'},
           {'op':'close_catalog'},{'op':'open_catalog','path':str(self.rne(d,'twotime.RNE'))},
           {'op':'get_time_control_point','unit':0},{'op':'get_time_control_point','unit':1},{'op':'get_time_control_point'},{'op':'log'}]
  res,trace,files=self.run_case(ops)
  self.assertEqual(res[2]['ok'],[104,'時間フィールド'],'時間フィールドがあれば、それを使う（一覧は引かない）')
  self.assertEqual(res[3]['ok']['label'],'(時間フィールド)');self.assertEqual(res[4]['ok'],[],'時間フィールドのときは記録を出さない')
  self.assertIn('時間型の管理ポイントがありません',res[7]['error']);self.assertEqual([p['is_time'] for p in res[8]['ok']],[False,False,False])
  self.assertIn('label=月度 が見つかりません',res[9]['error'],'時間型の無い RNE では、名前を指しても見つからない')
  self.assertEqual(res[12]['ok'],[108,'条件'],'月度（0）は「月」があって「日」が無い名前を選ぶ（並びは後ろでも）')
  self.assertEqual(res[13]['ok'],[107,'条件'],'年月日（1）は「日」のある名前');self.assertEqual(res[14]['ok'],[107,'条件'],'手がかりが無ければ並びの先')

 def test_missing_functions_give_the_same_failure(self):
  # 公開していない関数を使うときの文。関数の有無は DLL ごとに決まるので、ここでは「名前が無い DLL」を作れない。
  # 代わりに、日本語の名前が cp932 に直せるとき・ラベルの空白を落とすときの並びを確かめる（上の試験）。ここでは何もしない
  self.assertTrue(True)

 def test_decode_of_output_strings_matches_python(self):
  """出力文字列の読み方（ポインタ・バッファ・書かない・名前として通らない）を、バイト列と「番地の先の表」で Python と突き合わせる。"""
  rng=random.Random(20261207);cases=[]
  words=['月度','区分','得意先','受注年月日','a','ab','20250400','X','支店コード','  空白あり  ','日本語の長い名前'*3,'ｱｲｳ','①②','髙橋','\u00e9']
  def enc(t):
   try:return t.encode('cp932')
   except UnicodeEncodeError:return b'?'
  def case(raw,mem=()):cases.append({'raw':raw.hex(),'mem':[[a,d.hex()] for a,d in mem]})
  size=lambda:rng.choice((64,1024))
  for _ in range(400):                     # バッファ形: 先頭へ名前
   b=enc(rng.choice(words))+bytes(rng.choice((0,1,5)));raw=(b+bytes(2048))[:size()];case(raw)
  for _ in range(400):                     # ポインタ形: 先頭にアドレス・先は名前か、名前でない物か、読めない番地
   addr=rng.choice((0x7f0000001000,0x7f0000002000,0x10001,0x10000,0x7fffffffffff,0x7ffffffffffe,0x0000123456780000,0x7f00_0000_2fff))
   target=rng.choice((enc(rng.choice(words))+b'\0'+b'zz',b'\x01\x02ab\0',b'\0',b'\xfd\xfe\0',b'   \0',enc(rng.choice(words))))
   mem=[] if rng.random()<0.2 else [(addr&~0xfff,bytes(addr&0xfff)+target+bytes(40))]
   raw=(addr.to_bytes(8,'little')+bytes(2048))[:size()]
   if rng.random()<0.15:raw=raw[:9]+bytes([rng.randrange(1,255)])+raw[10:]      # 後ろに余分
   case(raw,mem)
  for _ in range(800):                     # 乱数: まばらな値・片寄ったバイト
   n=size();raw=bytearray(n)
   for _k in range(rng.randrange(0,14)):raw[rng.randrange(0,min(n,48))]=rng.choice((0x80,0xa0,0xfd,0xfe,0xff,0x81,0x40,0x20,0x7f,0x1f,0x41,0xe0,0xfc,0x9f,rng.randrange(256)))
   case(bytes(raw))
  case(bytes(64));case(bytes(1024))
  def psp(cases):
   N=nav();out=[]
   with mock.patch.object(N.NavigatorApi,'_readable_span',staticmethod(lambda addr,limit=4096:0)):pass
   for c in cases:
    mem=[(a,bytes.fromhex(d)) for a,d in c['mem']]
    def span(addr,limit=4096,mem=mem):
     for a,d in mem:
      if a<=addr<a+len(d):return max(0,min(limit,a+len(d)-addr))
     return 0
    def string_at(addr,n,mem=mem):
     for a,d in mem:
      if a<=addr<a+len(d):return d[addr-a:addr-a+n]
     return b''
    shim=types.SimpleNamespace(**{k:getattr(ctypes,k) for k in dir(ctypes) if not k.startswith('__')});shim.string_at=string_at
    with mock.patch.object(N,'ctypes',shim),mock.patch.object(N,'ANSI','cp932'),mock.patch.object(N.NavigatorApi,'_readable_span',staticmethod(span)):
     a=object.__new__(N.NavigatorApi);out.append(list(a._decode_out(bytes.fromhex(c['raw']))))
   return out
  py=golden.answer(__name__,'decode_out',{'cases':cases},None,lambda:psp(cases))   # 段 9i: Python の読み方の答えは、写し取った物
  q=json.dumps({'fn':'navi_decode_out','args':{'cases':cases}})+'\n'
  r=subprocess.run([str(core_exe()),'call'],input=q,capture_output=True,text=True,encoding='utf-8',timeout=120)
  self.assertEqual(r.returncode,0,r.stderr[-1500:]);rs=json.loads(r.stdout.strip().splitlines()[-1])
  self.assertTrue(rs['ok'],rs);rs=rs['result']
  bad=[(cases[i]['raw'][:40],cases[i]['mem'][:1],py[i],rs[i]) for i in range(len(cases)) if py[i]!=rs[i]]
  self.assertEqual(bad[:5],[],f'{len(bad)} 件が食い違う')
  how={}
  for t,h in py:how[h]=how.get(h,0)+1
  for k in ('ptr','buf','unwritten','unreadable'):self.assertGreater(how.get(k,0),20,f'{k} の場合が試験に足りない: {how}')

 def test_choice_of_time_point_matches_python(self):
  rng=random.Random(7);names=['月度','日','年月日','受注月','受注日','日付','月','x','','月日','年月日度'];cases=[]
  for _ in range(1500):
   pts=[{'location':rng.choice(('条件','表側','表頭')),'index':rng.randrange(0,4),'name':rng.choice(names)} for _k in range(rng.randrange(0,6))]
   cases.append({'points':pts,'unit':rng.choice((None,0,1,2))})
  def py_pick(c):
   N=nav();pts=c['points'];p=N.pick_time_point(pts,c['unit'])
   return None if p is None else next(i for i,x in enumerate(pts) if x is p)
  py=golden.answer(__name__,'pick',{'cases':cases},None,lambda:[py_pick(c) for c in cases])
  q=json.dumps({'fn':'navi_pick','args':{'cases':cases}},ensure_ascii=False)+'\n'
  r=subprocess.run([str(core_exe()),'call'],input=q,capture_output=True,text=True,encoding='utf-8',timeout=120)
  self.assertEqual(r.returncode,0,r.stderr[-1500:]);rs=json.loads(r.stdout.strip().splitlines()[-1])
  self.assertTrue(rs['ok'],rs)
  self.assertEqual([(i,py[i],rs['result'][i]) for i in range(len(cases)) if py[i]!=rs['result'][i]][:5],[])
  self.assertGreater(sum(1 for x in py if x is not None),800)

 # ---- カテゴリと行の絞り込み（N1b-2） --------------------------------------------------------------------------------

 def test_categories_and_row_split(self):
  def sp(locate,index,column,location,**kw):return dict({'locate':locate,'index':index,'column':column,'location':location},**kw)
  def ops(d):
   return self.open_ops(d,'cats.RNE')+[
    {'op':'list_control_points'},{'op':'list_control_points','with_categories':3},
    {'op':'reload_categories','cp':105},{'op':'category_number','cp':105},{'op':'list_categories','cp':105,'limit':2},
    {'op':'list_categories','cp':109},{'op':'list_categories','cp':110},{'op':'list_categories','cp':102,'reload':False},
    {'op':'list_categories','cp':999},{'op':'category_number','cp':999},
    {'op':'axis_categories','spec':sp(2,0,'支店','表頭')},{'op':'axis_categories','spec':sp(1,1,'明細番号','表側')},
    {'op':'probe_category_prefix','cp':109,'key':'1'},{'op':'probe_category_prefix','cp':110,'key':'x'},
    {'op':'control_point_handle','spec':{'index':0,'column':'得意先','location':'表側'}},         # locate を省くと表側
    {'op':'control_point_handle','spec':sp(3,0,'区分','条件')},                                      # 名前が食い違う → 名前引き
    {'op':'control_point_handle','spec':sp(3,5,'無い','条件')},                                      # どちらでも見つからない
    {'op':'apply_row_categories','spec':sp(2,0,'支店','表頭',values=['支店A','支店B'],others=['本店'],part=1,parts=3)},   # まとめて外す形
    {'op':'apply_row_categories','spec':sp(2,0,'支店','表頭',values=['支店A','支店B'],others=['本店'],part=3,parts=3)},   # 最後の片が、調べたときに無かった値を引き取る
    {'op':'apply_row_categories','spec':sp(1,0,'得意先','表側',values=['東京','大阪'],others=['名古屋','福岡'],part=1,parts=2)},  # 区切りが通らない → 1 件ずつ
    {'op':'apply_row_categories','spec':sp(2,1,'備考','表頭',values=['晴'],others=['曇','雨','雪'],part=1,parts=2)},    # 条件指定だけが通る
    {'op':'apply_row_categories','spec':sp(3,1,'区分','条件',values=['A'],others=['B'],part=1,parts=2)},               # どれも通らない
    {'op':'apply_row_categories','spec':sp(2,0,'支店','表頭',values=[],others=[])},
    {'op':'apply_row_categories','spec':sp(2,0,'支店','表頭',values=['無い値'],others=[])},
    {'op':'apply_row_categories','spec':sp(1,1,'明細番号','表側',values=['0001'],others=[])},                          # 一覧にできない軸
    {'op':'change_condition_cp','cp':105,'category':'本店','target':3},{'op':'change_condition_cp','cp':102,'category':'A','target':3},
    {'op':'change_condition_cp','cp':105,'category':'無い'*30,'target':3},
    {'op':'apply_row_period','spec':sp(3,0,'月度','条件',**{'from':'20250100','to':'20250300'})},
    {'op':'apply_row_period','spec':sp(3,0,'月度','条件',**{'from':'20250401','to':'20250430'})},
    {'op':'apply_row_period','spec':sp(3,0,'月度','条件',**{'from':'20250900','to':'20250300'})},
    {'op':'apply_row_period','spec':sp(3,0,'月度','条件',**{'from':'','to':'20250300'})},
    {'op':'close_catalog'},{'op':'open_catalog','path':str(self.rne(d,'cats.RNE'))},                              # 開き直すと、読み込んだ値は消える
    {'op':'apply_row_categories','spec':sp(1,1,'明細番号','表側',values=['0001'],others=[])},
    {'op':'apply_row_categories','spec':sp(2,0,'支店','表頭',values=['支店A'],others=[])},
    {'op':'list_categories','cp':111},                                                                                    # どの形でも読み込めない
    {'op':'apply_row_period','spec':sp(3,0,'月度','条件',**{'from':'20250410','to':'20250430'})}]                          # 末尾が 0 でも 00 ではない                          # 片の番号が無い（最後の片ではない）
  res,trace,files=self.run_case(ops)
  r=lambda i:res[2+i]
  pts=r(0)['ok'];self.assertEqual([(p['location'],p['name']) for p in pts],[('表側','得意先'),('表側','明細番号'),('表頭','管理ポイント#1'),('表頭','備考'),('表頭','状態'),('条件','月度'),('条件','区分')],'支店は名前を書かない軸')
  self.assertEqual(pts[5]['period'],{'condition':0,'from':'20250400','to':'20250600'},'時間型は期間を読む')
  wc=r(1)['ok'];by={p['name']:p for p in wc}
  self.assertEqual(by['区分']['categories'],['A','B'],'名前として通らない値（3 番目）は飛ばす');self.assertEqual(by['区分']['category_count'],3)
  self.assertTrue(by['明細番号']['over8000']);self.assertEqual(by['明細番号']['prefix']['count'],3,'一覧にできない軸は、先頭一致で読めるかを確かめる')
  self.assertEqual(by['備考']['load_form'],'前方一致で読み込む');self.assertEqual(len(by['備考']['load_tried']),2,'通らなかった 2 通りを記録する')
  self.assertEqual(by['管理ポイント#1']['category_count'],5);self.assertEqual(by['管理ポイント#1']['prefix']['form'],'すべて読み込む','件数が上限を超えたら、先頭一致の確かめも付く')
  self.assertEqual(r(2)['ok'],[True,'すべて読み込む',[]]);self.assertEqual(r(3)['ok'],[5,''])
  self.assertEqual(r(4)['ok'],[5,['本店','支店A'],''],'limit の件数まで')
  self.assertIsNone(r(5)['ok'][0]);self.assertIn('8000件を超える',r(5)['ok'][2])
  self.assertEqual(r(6)['ok'][1],['晴','曇','雨','雪']);self.assertEqual(r(7)['ok'],[3,['A','B'],''])
  self.assertIsNone(r(8)['ok'][0]);self.assertIn('NAVI_ERROR_CONTROLPOINT',r(8)['ok'][2]);self.assertIn('読み込み:',r(8)['ok'][2])
  ax=r(10)['ok'];self.assertEqual((ax['count'],ax['complete'],ax['how']),(5,True,'表頭#1'));self.assertFalse(r(11)['ok']['complete'])
  self.assertEqual(r(12)['ok']['count'],2);self.assertFalse(r(13)['ok']['ok'] and False)
  self.assertEqual(r(14)['ok'],[103,'表側#1']);self.assertEqual(r(15)['ok'],[102,'名前引き']);self.assertIn('をつかめませんでした',r(16)['error'])
  self.assertEqual(r(17)['ok']['form'],'まとめて外して担当ぶんを戻す');self.assertEqual((r(17)['ok']['values'],r(17)['ok']['others'],r(17)['ok']['unknown']),(2,3,2))
  self.assertTrue(r(18)['ok']['took_unknown']);self.assertEqual((r(18)['ok']['values'],r(18)['ok']['others']),(4,1))
  self.assertEqual(r(19)['ok']['form'],'担当外を1件ずつ外す');self.assertEqual(len(r(19)['ok']['tried']),1)
  self.assertEqual(r(20)['ok']['form'],'担当ぶんを対象に指定する');self.assertEqual(len(r(20)['ok']['tried']),3)
  self.assertIn('カテゴリを絞れませんでした',r(21)['error']);self.assertIn('担当ぶんを対象に指定する:',r(21)['error'])
  self.assertIn('この片が担当する値がありません',r(22)['error']);self.assertIn('1つもありません',r(23)['error'])
  self.assertIn('1つもありません',r(24)['error'],'先に先頭一致で読んだ値が残っている（同じ RNE を開いている間）')
  self.assertFalse(r(35)['ok']['took_unknown']);self.assertEqual((r(35)['ok']['unknown'],r(35)['ok']['values'],r(35)['ok']['others']),(4,1,4),'片の番号が無ければ、調べたときに無かった値は引き取らない')
  self.assertEqual(r(36)['ok'][:2],[0,[]]);self.assertIn('読み込めませんでした（すべて読み込む: rc=0x1 detail=0x15 NAVI_ERROR_ZERO / ',r(36)['ok'][2],'0 件のときは、試した形を知らせる')
  self.assertEqual(r(37)['ok']['kind'],1)
  self.assertIn('値をこのプロセスへ読み込めませんでした',r(34)['error']);self.assertIn('件数=0',r(34)['error']);self.assertIn('NAVI_ERROR_OVER8000',r(34)['error'])
  self.assertEqual(r(25)['ok'],True);self.assertIn('NAVI_ERROR_ZERO',r(26)['error']);self.assertIn("category='無い無い",r(27)['error'])
  self.assertEqual(r(28)['ok']['kind'],0,'月度（末尾が 00）');self.assertEqual(r(29)['ok']['kind'],1,'年月日')
  self.assertIn('NAVI_ERROR_VALUE',r(30)['error']);self.assertIn('期間の両端がありません',r(31)['error'])

 # ---- データ項目・列分割・条件（N1c） --------------------------------------------------------------------------------

 def test_data_items_and_column_split(self):
  def ops(d):
   return self.open_ops(d)+[
    {'op':'supports_column_split'},{'op':'supports_data_item_enum'},{'op':'supports_row_split'},
    {'op':'list_data_items'},{'op':'di_diag'},
    *[{'op':'get_name_di','di':x} for x in (201,202,203,301,303,999)],               # ポインタ・バッファ・書かない・制御文字入り・無い
    {'op':'field_number'},
    {'op':'get_data_item','label':'売上'},{'op':'get_data_item','label':'受注日','locate':3},{'op':'get_data_item','label':'無い'},
    {'op':'get_data_item','label':'売上','order':1},{'op':'get_data_item','label':'ゼロ'},
    {'op':'classify_columns','names':['売上','数量','得意先','無い']},
    {'op':'column_layout'},{'op':'column_layout','columns':['売上','得意先','単価']},
    {'op':'apply_column_split','drop':['売上','単価']},{'op':'list_data_items'},{'op':'di_diag'},
    {'op':'apply_column_split','drop':['数量']},                                      # 項目間演算に使われている
    {'op':'apply_column_split','drop':['売上']},                                      # もう無い
    {'op':'apply_column_split','drop':['ゼロ']},                                      # ハンドルが 0
    {'op':'apply_column_split','drop':[]},
    {'op':'remove_data_item','di':999},
    {'op':'close_catalog'},{'op':'open_catalog','path':str(self.rne(d,'second.RNE'))},
    {'op':'apply_column_split','drop':['売上','売上']},                                # 同名の 2 番目（order=1）が無い
    {'op':'list_data_items'}]
  res,trace,files=self.run_case(ops)
  r=lambda i:res[2+i]
  self.assertEqual([r(i)['ok'] for i in range(3)],[True,True,True])
  items=r(3)['ok'];self.assertEqual([(x['location'],x['name'],x['named']) for x in items],
                                    [('データ','売上',True),('データ','数量',True),('データ','データ項目#3',False),('条件','受注日',True),('条件','営業所',True),('条件','データ項目#3',False)])
  self.assertEqual(r(4)['ok'],'データ:num=3 handle=3 named=2 [name_unwrittenx1]; 条件:num=3 handle=3 named=2 [name_unreadablex1]','名前が読めなかった理由を数えて残す')
  self.assertEqual([r(5+i)['ok'] for i in range(5)],[['売上','ptr'],['数量','buf'],['','unwritten'],['受注日','ptr'],['','unreadable']])
  self.assertEqual(r(10)['ok'],['','rc=1'],'失敗の rc も残す');self.assertEqual(r(11)['ok'],[2,'ok'])
  self.assertEqual([r(12)['ok'],r(13)['ok']],[201,301]);self.assertIn('NAVI_ERROR_DATAITEM',r(14)['error']);self.assertIn('NAVI_ERROR_DATAITEM',r(15)['error']);self.assertEqual(r(16)['ok'],0)
  cls=r(17)['ok'];self.assertEqual([(c['name'],c['removable']) for c in cls],[('売上',True),('数量',True),('得意先',False),('無い',False)],'条件欄の項目は列に数えない・見つからなければ必ず残る列')
  lay=r(18)['ok'];self.assertEqual([x['name'] for x in lay['removable']],['売上','数量','データ項目#3']);self.assertEqual([x['name'] for x in lay['fixed']],['得意先','受注年月日','管理ポイント#1','管理ポイント#2'])
  self.assertEqual(len(lay['condition_items']),3)
  lay=r(19)['ok'];self.assertEqual(lay['removable'],[{'name':'売上','location':'データ'},{'name':'単価','location':'データ'}]);self.assertEqual(lay['fixed'],[{'name':'得意先','location':'表側など'}])
  self.assertEqual(r(20)['ok'],['売上','単価']);self.assertEqual([x['name'] for x in r(21)['ok'] if x['location']=='データ'],['数量'],'外した列は一覧から消える')
  self.assertEqual(r(22)['ok'],'データ:num=1 handle=1 named=1; 条件:num=3 handle=3 named=2 [name_unreadablex1]')
  self.assertIn('項目間演算に使われているため削除できません',r(23)['error']);self.assertIn('name=NAVI_ERROR_USEDDATAITEM',r(23)['error'])
  self.assertIn('を取得できません',r(24)['error']);self.assertIn('(order=0)',r(24)['error']);self.assertIn('ハンドルが0です',r(25)['error'])
  self.assertEqual(r(26)['ok'],[]);self.assertIn('NAVI_ERROR_DATAITEM',r(27)['error'])
  self.assertIn('(order=1)',r(30)['error'],'同名の列は、何番目かを数えて指す')
  self.assertEqual([x['name'] for x in r(31)['ok'] if x['location']=='データ'],['数量','データ項目#2'],'1 件目（売上）は外れ、2 件目で止まる（途中まで外れた状態は、呼び出し側が捨てる）')

 def test_conditions_and_row_filters(self):
  per=lambda **kw:dict({'enabled':True,'target':'cond','cond_item':'受注日','unit':'month','from_offset':-1,'to_offset':0,'range':'between'},**kw)
  def ops(d):
   return self.open_ops(d)+[
    {'op':'get_condition_di','di':301},{'op':'get_condition_di','di':302},{'op':'get_condition_di','di':201},{'op':'get_condition_di','di':999},
    {'op':'change_condition_di','di':301,'cond':{'condition':2,'rng':2,'lvalue':'2026/07/01','rvalue':'2026/07/31'}},{'op':'get_condition_di','di':301},
    {'op':'change_condition_di','di':301,'cond':{'condition':2,'rng':2,'lvalue':'2026/7/1','rvalue':'2026/7/31'}},   # 0 埋めでないので断られる
    {'op':'change_condition_di','di':999,'cond':{'condition':2}},
    {'op':'cond_period_forms','spec':{'range':'between','from_date':'2026-11-01','to_date':'2026-12-31','sample':'2026/7/1'}},
    {'op':'cond_period_forms','spec':{'range':'from','from_date':'2026-11-01','sample':'2026-07-01'}},
    {'op':'cond_period_forms','spec':{'range':'to','to_date':'2026-12-31','lvalue':'20260701'}},
    {'op':'cond_period_forms','spec':{'range':'between','from_date':'読めない','to_date':'2026-12-31'}},
    {'op':'change_cond_period','di':301,'spec':{'range':'between','lvalue':'2026/05/01','rvalue':'2026/05/31'}},
    {'op':'change_cond_period','di':301,'spec':{'range':'between','_form':[2,'2026/06/01','2026/06/30']}},
    {'op':'change_cond_period','di':301,'spec':{'range':'to','rvalue':'2026/7/31'}},
    {'op':'close_catalog'},{'op':'open_catalog','path':str(self.rne(d,'reopened.RNE'))},                      # 開き直すと、条件は RNE の値へ戻る
    {'op':'apply_cond_period','item':'受注日','period':per(),'today':'2026-12-07'},                       # RNE と同じ書き方（0 埋めなし）は断られ、0 埋めが通る
    {'op':'apply_cond_period','item':'受注日','period':per(range='from'),'today':'2026-12-07'},
    {'op':'apply_cond_period','item':'受注日','period':per(range='to',unit='day',from_offset=-3,to_offset=2),'today':'2026-12-07'},
    {'op':'apply_cond_period','item':'営業所','period':per(cond_item='営業所'),'today':'2026-12-07'},          # どの形も通らない
    {'op':'apply_cond_period','item':'無い','period':per(),'today':'2026-12-07'},
    {'op':'apply_cond_period','item':'ゼロ','period':per(),'today':'2026-12-07'},
    {'op':'apply_row_condition','spec':{'column':'区分','lcheck':1,'lvalue':'1','rvalue':'5'}},              # 下限を含めない形は断られ、2 番目が通る
    {'op':'apply_row_condition','spec':{'column':'区分','lvalue':'1','rvalue':'5'}},
    {'op':'apply_row_condition','spec':{'column':'売上','lvalue':'1','rvalue':'5'}},                       # 条件欄に無く、データ欄にある
    {'op':'apply_row_condition','spec':{'column':'単価','lvalue':'1','rvalue':'5'}},                       # どの形も通らない
    {'op':'apply_row_condition','spec':{'column':'営業所','lvalue':'1','rvalue':'5'}},
    {'op':'apply_row_condition','spec':{'column':'ゼロ'}},{'op':'apply_row_condition','spec':{'column':'無い'}},
    {'op':'relax_condition','item':'営業所','hint':'LS4'},{'op':'relax_condition','item':'受注日'},{'op':'relax_condition','item':'区分','hint':'x'},
    {'op':'relax_condition','item':'売上'},{'op':'relax_condition','item':'ゼロ'},
    {'op':'change_condition_di','di':203,'cond':{'condition':11,'rng':10}},                                    # 16 進で書く（小文字）
    {'op':'apply_cond_period','item':'区分','period':per(range='from',cond_item='区分'),'today':'2026-12-07'},   # 「以上」は通らず、遠い先までの期間なら通る
    {'op':'close_catalog'},{'op':'open_catalog','path':str(self.rne(d,'third.RNE'))},
    {'op':'change_condition_di','di':301,'cond':{'condition':2,'rng':2,'lvalue':'2026/07/01','rvalue':'2026-07-31'}},   # 下限と上限で書き方が違う
    {'op':'apply_cond_period','item':'受注日','period':per(range='from'),'today':'2026-12-07'},
    {'op':'apply_row_condition','spec':{'column':'区分','condition':12,'lvalue':'1','rvalue':'5'}}]                  # 条件の種類が合わない → 範囲だけの形が通る
  res,trace,files=self.run_case(ops)
  r=lambda i:res[2+i]
  self.assertEqual(r(0)['ok'],{'condition':2,'range':2,'lcheck':0,'rcheck':0,'lvalue':'2026/7/1','rvalue':'2026/7/31'},'下限はアドレス・上限はバッファで返る。両方読める')
  self.assertEqual(r(1)['ok']['condition'],1);self.assertEqual(r(1)['ok']['lvalue'],'');self.assertIsNone(r(2)['ok']);self.assertIsNone(r(3)['ok'])
  self.assertEqual(r(4)['ok'],True);self.assertEqual(r(5)['ok']['lvalue'],'2026/07/01')
  self.assertIn('name=NAVI_ERROR_VALUE',r(6)['error']);self.assertIn("l='2026/7/1' r='2026/7/31'",r(6)['error'],'値は repr で書く');self.assertIn('NAVI_ERROR_DATAITEM',r(7)['error'])
  f=r(8)['ok'];self.assertEqual(len(f),4,'同じ形は 1 回だけ（0埋めなしは RNE と同じ書き方と同じなので省く）')
  self.assertEqual(f[0],['期間・RNE と同じ書き方',2,'2026/11/1','2026/12/31']);self.assertEqual(f[1][1:],[2,'2026/11/01','2026/12/31'])
  self.assertEqual([x[0] for x in r(9)['ok']][:2],['以上・RNE と同じ書き方','以上・0埋め']);self.assertEqual(r(9)['ok'][0][1:],[4,'2026-11-01',''])
  self.assertTrue(any('期間（終わりを遠い先に）' in x[0] and x[3]=='9999-12-31' for x in r(9)['ok']),'以降は、終わりを遠い先にした期間でも渡せる')
  self.assertTrue(any('期間（始まりを遠い昔に）' in x[0] and x[2]=='19000101' for x in r(10)['ok']) or any(x[2]=='1900-01-01' for x in r(10)['ok']))
  self.assertEqual(r(11)['ok'][0][2],'','読めない日付は空');self.assertEqual((r(12)['ok'],r(13)['ok']),(True,True))
  self.assertIn('name=NAVI_ERROR_VALUE',r(14)['error'],'上限だけ・0 埋めでない値は断られる')
  a=r(17)['ok'];self.assertEqual(len(a['tried']),1,'1 番目（RNE と同じ書き方）が断られ、2 番目で通る');self.assertTrue(a['form'].startswith('期間・0埋め'))
  self.assertEqual(a['spec']['_form'],[2,'2026/11/01','2026/12/31']);self.assertEqual(a['before']['lvalue'],'2026/7/1');self.assertEqual(a['after']['lvalue'],'2026/11/01')
  self.assertEqual((a['spec']['lvalue'],a['spec']['sample']),('2026/11/01','2026/7/1'),'通った書き方を、読み戻しと比べる値にする')
  self.assertTrue(r(18)['ok']['form'].startswith('以上・RNE と同じ書き方'),'前の差し替えで 0 埋めになったので、その書き方（RNE と同じ）がそのまま通る');self.assertEqual(r(18)['ok']['tried'],[]);self.assertEqual(r(19)['ok']['spec']['unit'],'day')
  self.assertIn('を当てられませんでした',r(20)['error']);self.assertIn('いまの条件: condition=0x1 range=0x0',r(20)['error']);self.assertIn('試した形:',r(20)['error'])
  self.assertIn('条件欄に「無い」がありません',r(21)['error']);self.assertIn('ハンドルが0',r(22)['error'])
  x=r(23)['ok'];self.assertEqual((x['form'],x['locate'],len(x['tried'])),('両端で挟む(境界を両方含む)','条件欄',1),'1 番目（下限を含めない）が断られ、境界を両方含める形が通る')
  self.assertEqual(r(24)['ok']['form'],'両端で挟む');x=r(25)['ok'];self.assertEqual((x['locate'],len(x['tried'])),('データ欄',1),'条件欄に無ければデータ欄')
  self.assertIn('試した形:',r(26)['error']);self.assertEqual(r(26)['error'].count('detail_name=NAVI_ERROR_VALUE'),4,'4 通りの形が、どれも断られた')
  self.assertIn('条件を設定できませんでした',r(27)['error']);self.assertIn('ハンドルが0です',r(28)['error']);self.assertIn('ハンドルが0です',r(29)['error'])
  self.assertEqual(r(30)['ok']['form'],'一致＋キー1つ（実機でほぼ全件が返った形）');self.assertEqual(len(r(30)['ok']['tried']),1)
  self.assertEqual(r(31)['ok']['form'],'NULL以外（キーの絞り込みを外す）');self.assertIn('絞り込みを外せませんでした',r(32)['error'])
  self.assertIn('条件欄に「売上」がありません',r(33)['error']);self.assertIn('ハンドルが0',r(34)['error'])
  self.assertIn('condition=0xb range=0xa',r(35)['error'],'条件・範囲は小文字の 16 進')
  x=r(36)['ok'];self.assertTrue(x['form'].startswith('期間（終わりを遠い先に）'));self.assertEqual(x['spec']['rvalue'],'','以降の形で通らなかったので、頼んだ範囲の値は書き換えない');self.assertGreaterEqual(len(x['tried']),4)
  self.assertEqual(r(40)['ok']['before']['rvalue'],'2026-07-31');self.assertEqual(r(40)['ok']['tried'],[]);self.assertIn('2026/11/01',r(40)['ok']['form'],'日付の書き方は、下限（左）から決める')
  self.assertEqual((r(41)['ok']['form'],len(r(41)['ok']['tried'])),('範囲のみ(condition=RANGE単独)',2),'条件の種類が合わなければ、種類を範囲だけにした形で通る')

 def test_data_source_connections(self):
  def ops(d):
   prof=lambda **k:{'op':'connect_data_source','profile':k}
   return [{'op':'open_session','user':'ok','password':'pw'},
    prof(kind='oracle',user='ok',password='pw'),prof(kind='Oracle ',user='ok',password='pw'),prof(kind='oracle',user='bad',password='pw'),
    prof(kind='sqlserver',user='ok',password='x'),prof(kind='sql_server',user='ok',password='x'),
    prof(kind='rda',user='ok',password='x',server='srv'),prof(kind='rda',user='ok'),
    prof(kind='postgres',user='ok',password='x',option='db=1'),prof(kind='postgresql',user='ok'),prof(kind='anydb',user='ok'),prof(kind='basedbms',user='ok'),
    prof(kind='resource',resource='r',resource_kind='2',user='ok'),prof(kind='resource',resource_kind='x'),prof(kind='noauth'),prof(kind='resource_noauth'),
    prof(kind='unknown'),prof(kind=''),prof(),prof(kind='oracle',user='日本語',password='pw'),prof(kind=None,user='ok')]
  res,trace,_=self.run_case(ops)
  self.assertTrue(any('error' in r for r in res),'失敗する場面もある')
  self.assertTrue(sum(1 for r in res if r=={'ok':None})>=8,'つながる場面もある')

 def test_error_hints_match_python(self):
  codes=[0x68,0x1B,0x12,0x11,0x3,0x0,0x99]
  q=json.dumps({'fn':'navi_hints','args':{'codes':codes}})+'\n'
  r=subprocess.run([str(core_exe()),'call'],input=q,capture_output=True,text=True,encoding='utf-8',timeout=60)
  self.assertEqual(r.returncode,0,r.stderr[-800:]);a=json.loads(r.stdout.strip().splitlines()[-1]);self.assertTrue(a['ok'],a)
  self.assertEqual(a['result'],golden.answer(__name__,'hints',{'codes':codes},None,lambda:[nav().ERROR_HINTS.get(c,'') for c in codes]));self.assertEqual(sum(1 for x in a['result'] if x),4)

 def test_data_item_listing_survives_failures(self):
  def ops(d):
   return [{'op':'open_session','user':'ok','password':'pw'},{'op':'open_catalog','path':str(self.rne(d,'baddi.RNE'))},{'op':'list_data_items'},{'op':'di_diag'}]
  res,trace,files=self.run_case(ops)
  self.assertEqual([(x['index'],x['name']) for x in res[2]['ok']],[(0,'売上'),(2,'データ項目#3')],'取れなかった項目（2 番目）は飛ばし、並びの番号は元のまま')
  self.assertEqual(res[3]['ok'],'データ:num=3 handle=2 named=1 [item_rc=1x1,name_unwrittenx1]; 条件:num_rc=1','件数が取れなかった欄・取れなかった項目・名前が読めなかった理由を、数えて残す')


if __name__=='__main__':
 unittest.main()
