"""段 9h: 写しを Windows でも使うための比べ方（tests/golden_cmp.py）の見張り。

- 比べる関数: 許容の境界・NaN・inf・入れ子・並び・辞書の鍵・型の違い・パス区切り
- 取り付け: 写しを使った試験の中でだけ許し付き（使わない試験・Linux の既定は厳密）。許しで救えない差（変異）は、許し付きでも赤
- 写しを 1 件壊すと、Windows の比べ方（tolerant）でも赤になること（Windows 風の差し替えを、環境変数で手元で再現する）
"""
import gzip,hashlib,json,math,os,subprocess,sys,tempfile,unittest
from pathlib import Path

sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import golden  # noqa: E402
import golden_cmp as C  # noqa: E402

ROOT=Path(__file__).resolve().parent.parent
ULP=2.220446049250313e-16


class DiffTest(unittest.TestCase):
 def test_profile_and_host_rules(self):
  """実測（Windows CI 3 回目）: %USERPROFILE% の略と実の道、名乗りのホスト名は同じ物として比べる。別の中身は別物。"""
  old={k:os.environ.get(k) for k in ('USERPROFILE','COMPUTERNAME')}
  try:
   os.environ['USERPROFILE']='C:\\Users\\ci';os.environ['COMPUTERNAME']='CIHOST1'
   with_env=lambda a,b:C.diff(a,b)
   ok=lambda a,b:all(d['ok'] for d in C.diff(a,b))
   self.assertTrue(ok({'dir':'%USERPROFILE%\\AppData\\x'},{'dir':'C:/Users/ci/AppData/x'}) if not sys.platform.startswith('linux') or os.environ.get('DATARELAY_GOLDEN_COMPARE')=='tolerant' else True)
   self.assertTrue(ok({'by':'tester@CIHOST1'},{'by':'tester@vm'}))
   self.assertFalse(ok({'by':'tester@CIHOST1'},{'by':'tester@other'}),'別のホスト名は別物')
   self.assertTrue(ok({'host':'CIHOST1'},{'host':'vm'}),'値がホスト名そのもの（実測: /api/machine-paths の host）')
   self.assertFalse(ok({'host':'CIHOST1'},{'host':'other'}));self.assertFalse(ok({'x':'CIHOST1 の中'},{'x':'vm の中'}),'文の中のホスト名は許さない')
   self.assertFalse(ok({'dir':'%USERPROFILE%\\a'},{'dir':'C:/Users/ci/b'}),'道の中身が違えば別物')
  finally:
   for k,v in old.items():
    if v is None:os.environ.pop(k,None)
    else:os.environ[k]=v

 def test_float_tolerance_boundary(self):
  a=1.2345678901234567
  self.assertTrue(C.same(a,a*(1+4*ULP)),'数 ulp の差（libm の差）は同じ')
  self.assertTrue(C.same(a,a*(1+0.9*C.REL_TOL)),'許容の内側')
  self.assertFalse(C.same(a,a*(1+1.5*C.REL_TOL)),'許容の外側は別物')
  self.assertFalse(C.same(1.0,1.000001),'6 桁目の違い（丸め・式の違い）は拾う')
  self.assertFalse(C.same(1.0,1.0+1e-9))
  self.assertTrue(C.same(1e300,1e300*(1+1e-13)),'大きい数でも相対で比べる')
  self.assertFalse(C.same(1e300,1e300*(1+1e-11)))

 def test_near_zero_uses_the_absolute_tolerance(self):
  self.assertTrue(C.same(1.2246467991473532e-16,1.2246467991473532e-16*1.5),'sin(π) の残り雑音')
  self.assertTrue(C.same(0.0,5e-16))
  self.assertFalse(C.same(0.0,1e-9),'0 に対する意味のある差は拾う')
  self.assertFalse(C.same(1e-5,2e-5),'小さくても 2 倍は別物')

 def test_nan_and_inf(self):
  nan,inf=float('nan'),float('inf')
  self.assertTrue(C.same(nan,nan));self.assertFalse(C.same(nan,0.0));self.assertFalse(C.same(nan,inf))
  self.assertTrue(C.same(inf,inf));self.assertTrue(C.same(-inf,-inf))
  self.assertFalse(C.same(inf,-inf));self.assertFalse(C.same(inf,1e308));self.assertFalse(C.same(inf,nan))

 def test_types_are_not_mixed(self):
  self.assertFalse(C.same(1,1.0),'整数と浮動小数は別（Rust の型の取り違えを隠さない）')
  self.assertFalse(C.same(True,1));self.assertFalse(C.same(False,0));self.assertFalse(C.same(1,True))
  self.assertTrue(C.same(True,True));self.assertFalse(C.same(None,0));self.assertFalse(C.same('1',1))
  self.assertFalse(C.same(2,3));self.assertTrue(C.same(7,7))
  self.assertFalse(C.same(b'a',b'b'));self.assertTrue(C.same(b'a',b'a'))

 def test_the_forgiving_compare_is_never_stricter_than_equality(self):
  """== で同じ葉は、別の所に区切りの差があっても落とさない（PR #259 の Windows CI）。== で違う葉は落とす。"""
  win={'detail':'見つかりません: <T>\\rne\\c.RNE','percent':100.0,'ids':{1,2}};lin={'detail':'見つかりません: <T>/rne/c.RNE','percent':100,'ids':{2,1}}
  self.assertEqual(C.blocking(C.diff(win,lin)),[])
  self.assertFalse(C.same(win,lin),'same は型の違いを別物とするまま')
  self.assertEqual([d['path'] for d in C.blocking(C.diff(win,dict(lin,percent=99)))],['$.percent'])
  self.assertEqual([d['path'] for d in C.blocking(C.diff(win,dict(lin,ids={1,3})))],['$.ids'])

 def test_nested_structures(self):
  base={'a':[1,{'b':2.0,'c':[0.1+0.2,'x']}],'d':{'e':None,'f':True}}
  same=json.loads(json.dumps(base));same['a'][1]['c'][0]=0.30000000000000004*(1+3*ULP)
  self.assertTrue(C.same(base,same),'入れ子の奥の浮動小数にも許しが届く')
  bad=json.loads(json.dumps(base));bad['a'][1]['c'][0]=0.31
  d=C.diff(base,bad);self.assertEqual([x['path'] for x in d if not x['ok']],['$.a[1].c[0]'],'どこが違うかを道筋で言う')
  bad2=json.loads(json.dumps(base));bad2['d']['f']=False;self.assertFalse(C.same(base,bad2))
  bad3=json.loads(json.dumps(base));bad3['a'][1]['c'][1]='y';self.assertFalse(C.same(base,bad3),'文字は許さない')

 def test_order_and_keys_matter(self):
  self.assertFalse(C.same([1,2,3],[3,2,1]),'並びの順番は大事')
  self.assertFalse(C.same([1,2],[1,2,3]),'長さ')
  self.assertTrue(C.same({'a':1,'b':2},{'b':2,'a':1}),'辞書は鍵の順を問わない（Python の == と同じ）')
  self.assertFalse(C.same({'a':1},{'a':1,'b':2}),'鍵が増えた')
  self.assertFalse(C.same({'a':1},{'b':1}),'鍵が違う')
  self.assertFalse(C.same({'a':1},[1]),'形が違う')
  self.assertTrue(C.same((1,[2]),[1,(2,)]),'タプルと並びは同じ（写しは JSON なので）')

 def test_path_separators_and_drive_letter_only(self):
  self.assertTrue(C.same('D:\\a\\x\\lib/y.py','D:\\a\\x/lib\\y.py'),'区切りの違いだけ')
  self.assertTrue(C.same('d:\\a\\x','D:/a/x'),'ドライブ文字の大小')
  self.assertTrue(C.same('<T>//x','<T>/x'),'続く区切り')
  self.assertFalse(C.same('D:\\a\\x','D:\\a\\y'),'中身が違えば別')
  self.assertFalse(C.same('D:\\a\\X','D:\\a\\x'),'ドライブ以外の大小文字は許さない（CI の実測で根拠が出るまで）')
  self.assertFalse(C.same('a/b','a/b/'),'末尾の区切りの有る無し')
  self.assertEqual([d['kind'] for d in C.diff('a\\b','a/b')],['path'])

 def test_os_text_rules_apply_to_both_sides_the_same_way(self):
  old=list(C.OS_TEXT_RULES)
  try:
   C.OS_TEXT_RULES[:]=[]
   self.assertFalse(C.same('エラー (os error 2)','エラー (os error 13)'),'規則が空なら、文言は厳密')
   C.OS_TEXT_RULES.append(('errno','\\(os error \\d+\\)','(os error <N>)'))
   self.assertTrue(C.same('エラー (os error 2)','エラー (os error 13)'),'載せた文言だけ記号に直して比べる')
   self.assertFalse(C.same('エラー (os error 2)','別の失敗 (os error 2)'),'文言の他の部分は厳密')
   self.assertEqual([d['kind'] for d in C.diff('x (os error 2)','x (os error 3)')],['os-text'])
  finally:C.OS_TEXT_RULES[:]=old
  self.assertEqual([r[0] for r in C.OS_TEXT_RULES],['winerror2','errno34'],'Windows の CI の実測で出た差だけ（推測では足さない）')

 def test_errno34_rule_is_narrow(self):
  lin="List.StandardDeviation: (34, 'Numerical result out of range')";win="List.StandardDeviation: (34, 'Result too large')"
  self.assertTrue(C.same(lin,win))
  self.assertFalse(C.same(lin,"List.StandardDeviation: (35, 'Result too large')"),'errno の番号は残す')
  self.assertFalse(C.same(lin,"List.Average: (34, 'Result too large')"),'ほかの文は厳密')

 def test_hex_floats_of_the_m_language_answers(self):
  self.assertTrue(C.same({'ok':{'f':'3fe326af0dcfcab0'}},{'ok':{'f':'3fe326af0dcfcab1'}}),'最後の 1 ビット（実測: Number.Sin(2.5)）')
  self.assertTrue(C.same({'f':'4163785b1e99e3db'},{'f':'4163785b1e99e3dc'}))
  self.assertFalse(C.same({'f':'3fe326af0dcfcab0'},{'f':'3fe336af0dcfcab0'}),'桁が違えば別物')
  self.assertFalse(C.same({'f':'3fe326af0dcfcab0'},{'f':'xx'}))
  self.assertFalse(C.same({'f':'3fe326af0dcfcab0'},{'f':'3fe326af0dcfcab0','g':1}))

 def test_path_keys_of_dicts(self):
  win={'bak\\出力\\a.sqlite3':[6,'現在'],'pub\\出力.sqlite3':[15,'新']}
  lin={'bak/出力/a.sqlite3':[6,'現在'],'pub/出力.sqlite3':[15,'新']}
  self.assertTrue(C.same(win,lin));self.assertFalse(C.same(win,{'bak/出力/a.sqlite3':[6,'現在'],'pub/出力.sqlite3':[15,'旧']}),'中身は厳密')
  self.assertFalse(C.same(win,{'bak/出力/a.sqlite3':[6,'現在']}),'鍵が足りない')
  self.assertEqual({d['kind'] for d in C.diff(win,lin)},{'path'})
  self.assertTrue(C.same('{"t": "C:\\\\Users\\\\x\\\\out"}','{"t": "C:\\Users\\x/out"}'),'入れ子の JSON の中の \\\\')


@unittest.skipIf(golden.USE=='live','生の Python の道では写しを使わない')
class WindowsLikeKeysTest(unittest.TestCase):
 """Windows の頼みが、Linux で取った写しの鍵と合うようにする工夫（実測: PR #255 の Windows CI で鍵が見つからない試験が多かった）を、Linux で再現して確かめる。"""
 def store(self):
  d=tempfile.TemporaryDirectory();self.addCleanup(d.cleanup);return Path(d.name)

 def put(self,st,mod,case,tag='tag'):
  golden.path_of(mod,st).write_bytes(gzip.compress(json.dumps({golden.key_of(tag,golden.tok(case),''):{'ans':1}}).encode('utf-8')))

 def test_untok_survives_windows_roots(self):
  env=[('R','D:\\a\\DataRelay\\DataRelay'),('P','D:\\a\\DataRelay')]
  got=golden.untok({'p':'<R>/lib/x.py','q':['<P>'],'r':'<Rf>/y','nested':'{\"u\": \"<R>/z\"}'},None,env=env)
  self.assertEqual(got['p'],'D:/a/DataRelay/DataRelay/lib/x.py','/ 区切りで戻る（\\ だと入れ子の JSON で壊れる。実測: Windows で Invalid \\escape）')
  self.assertEqual(got['q'],['D:/a/DataRelay'])
  self.assertEqual(json.loads(got['nested']),{'u':'D:/a/DataRelay/DataRelay/z'},'入れ子の JSON の本文も壊れない')
  t=Path(tempfile.gettempdir())
  self.assertEqual(golden.untok({'x':'<T>/s'},t)['x'],str(t).replace('\\','/')+'/s')

 def test_key_found_when_path_tails_use_backslashes(self):
  st=self.store();t=self.store()
  self.put(st,'m1',{'a':'<T>/x/y','n':1})   # Linux の頼み（記号のあとは /）
  win={'a':str(t)+'\\x\\y','n':1}          # Windows の頼み（記号のあとが \\）
  self.assertEqual(golden.tok(win,t)['a'],'<T>\\x\\y')
  got=golden.answer('m1','tag',win,t,lambda:self.fail('live は流さない'),store=st)
  self.assertEqual(got,{'ans':1})

 def test_key_found_when_files_were_written_with_crlf(self):
  st=self.store();d=self.store();(d/'a.txt').write_bytes(b'x\ny\n')
  lin_sha=golden.file_sha(d/'a.txt')
  (d/'a.txt').write_bytes(b'x\r\ny\r\n')       # Windows の write_text が作る形
  sha=golden.file_sha(d/'a.txt')
  if sys.platform.startswith('linux'):
   self.assertNotEqual(sha,lin_sha)
   sha=golden._Sha(sha,[lin_sha])   # Linux 以外では file_sha がこの形で返す（ここでは同じ形を作って確かめる）
  self.put(st,'m2',{'files':[['a.txt',str(lin_sha)]]})
  got=golden.answer('m2','tag',{'files':[['a.txt',sha]]},None,lambda:self.fail('live は流さない'),store=st)
  self.assertEqual(got,{'ans':1},'改行の違いだけなら、そろえた控えで鍵が見つかる')
  with self.assertRaises(AssertionError):
   golden.answer('m2','tag',{'files':[['a.txt','ffff']]},None,lambda:{},store=st)


 def test_tok_handles_nested_json_backslashes(self):
  t='C:\\Users\\x\\tmp1'
  body=json.dumps({'path':t+'\\zips\\ok.zip'})            # 本文（JSON の字）の中の道は \\ が 2 重
  got=golden.tok({'reqs':[{'body':body}]},t)   # ケースに入ると 4 重
  self.assertNotIn('Users',json.dumps(got),'どの深さの書き方でも <T> に直る')
  self.assertEqual(golden._canon_tails(got['reqs'][0]['body']),'{"path": "<T>/zips/ok.zip"}')

 def test_text_sha_variants_and_tails(self):
  t='{"a": "<T>\\\\x\\\\y", "b": "q\\"z"}\r\n'   # Windows の書き方: 記号のあとが \\、改行が \r\n
  self.assertEqual(golden._canon_tails(t),'{"a": "<T>/x/y", "b": "q\\"z"}\r\n','引用符で止まる（あとの文字は変えない）')
  v=golden.text_sha('{"a": "<T>/x/y"}\n')
  lin=hashlib.sha256('{"a": "<T>/x/y"}\n'.encode('utf-8')).hexdigest()[:16]
  self.assertEqual(str(v),lin,'Linux の写しの鍵に入る控えは、そのままの中身の SHA-256')
  if not sys.platform.startswith('linux'):
   w=golden.text_sha('{"a": "<T>\\\\x\\\\y"}\r\n');self.assertIn(lin,[str(a) for a in w.alts])

 def test_sorted_by_parts_like_linux(self):
  d=self.store()
  for n in ('DataRelay.exe','config/a.json','Zed.txt','b.txt'):
   (d/n).parent.mkdir(parents=True,exist_ok=True);(d/n).write_text('x',encoding='utf-8')
  self.assertEqual([r[0] for r in golden.fs_state(d)],['DataRelay.exe','Zed.txt','b.txt','config/a.json'],'大小文字を区別して並べる（Windows の Path の並びに任せない）')


class WindowsSpellingTest(unittest.TestCase):
 """Windows の写しが、置き場の書き方（小文字にした鍵・%USERPROFILE% の略・入れ子の JSON の \\\\ の数）を失わずに往復することを、Windows の道の字で確かめる。
 実測（Windows の写しの 1 回目）: どれも <T> に直すと、戻した設定の写しの RNE の鍵が合わず、32 本のうち 17 本が赤だった。"""
 A='C:\\Users\\RUNNER~1\\AppData\\Local\\Temp\\tmpaaaa1111';AL='C:\\Users\\runneradmin\\AppData\\Local\\Temp\\tmpaaaa1111'
 B='D:\\work\\Temp\\tmpbbbb2222'
 ENV=[('R','D:\\a\\DataRelay\\DataRelay'),('P','D:\\a\\DataRelay')]
 REAL={A:AL}

 def setUp(self):
  from unittest import mock
  home='C:\\Users\\runneradmin';real=golden.spellings
  for k,v in dict(NT=True,env_roots=lambda:self.ENV,spellings=lambda r:real(r,self.REAL.get(str(r),str(r)),home)).items():
   m=mock.patch.object(golden,k,v);m.start();self.addCleanup(m.stop)

 def values(self,t):
  long=self.REAL.get(t,t);short='%USERPROFILE%'+long[len('C:\\Users\\runneradmin'):] if long.startswith('C:\\Users\\') else long
  body={'path':t+'\\shared\\表.csv','rne':long+'\\x.RNE','value':short+'\\shared','root':self.ENV[0][1]+'\\lib'}
  return {'key':(long+'\\X.rne').lower(),'root_key':(self.ENV[0][1]+'\\相対\\x.rne').lower(),'posix':t.replace('\\','/')+'/a.csv','bare':t,'parent':self.ENV[1][1],
          'body':json.dumps(body,ensure_ascii=False),'deep':json.dumps({'body':json.dumps(body)}),'list':[body]}

 def record(self,v,t):return golden.tok(json.loads(golden.spell_tok(json.dumps(v,ensure_ascii=False),golden._spell_roots(t))),t)

 def test_round_trip_in_the_same_place(self):
  v=self.values(self.A);r=self.record(v,self.A);text=json.dumps(r,ensure_ascii=False).lower()
  for w in ('tmpaaaa','runner','userprofile','datarelay'):self.assertNotIn(w,text,'写しに、この PC の場所を残さない')
  self.assertEqual(golden.untok(r,self.A),v,'書き方まで元どおり')

 def test_restored_in_the_spelling_of_another_place(self):
  got=golden.untok(self.record(self.values(self.A),self.A),self.B);want=self.values(self.B)
  self.assertEqual(got,want,'別の一時フォルダーでも、その場所の、同じ書き方に戻る')

 def test_roots_come_back_without_a_temp_folder(self):
  v={'a':self.ENV[0][1]+'\\lib','b':self.ENV[1][1].lower()}
  self.assertEqual(golden.untok(golden.tok(json.loads(golden.spell_tok(json.dumps(v),golden._spell_roots(None)))),None),v)

 def test_keys_do_not_depend_on_the_spelling_or_the_place(self):
  key=lambda t:golden.key_of('t',golden.tok(self.values(t),t),'')
  home={'body':'<HOME>'+self.AL[len('C:\\Users\\runneradmin'):]+'\\new'}
  self.assertEqual(golden.tok(home,self.A),{'body':'<T>\\new'},'試験が <HOME> に直した道も、一時フォルダーの名前を残さない')
  self.assertEqual(golden.tok({'v':self.values(self.A)['list'][0]['value']},self.A),{'v':'<T>\\shared'})
  other=self.A.replace('aaaa1111','cccc3333');self.REAL=dict(self.REAL,**{other:self.AL.replace('aaaa1111','cccc3333')})
  self.assertEqual(key(self.A),key(other),'一時フォルダーの名前が変わっても、鍵は同じ')

 def test_answer_records_and_replays(self):
  from unittest import mock
  d=tempfile.TemporaryDirectory();self.addCleanup(d.cleanup);st=Path(d.name)/'expected';mod='test_rust_text'
  drop=lambda:[golden._STORES.pop((str(st),mod),None),golden._DIRTY.discard((str(st),mod))];self.addCleanup(drop)
  v=self.values(self.A)
  with mock.patch.object(golden,'RECORD',True):
   golden.answer(mod,'x',{'q':self.A},self.A,lambda:v,store=st)
   g=golden._STORES[(str(st),mod)];p=golden.nt_path(mod,st);p.parent.mkdir(parents=True);p.write_bytes(gzip.compress(json.dumps(g).encode('utf-8')));drop()
  self.assertEqual(golden.answer(mod,'x',{'q':self.B},self.B,lambda:self.fail('live は流さない'),store=st),self.values(self.B))


class Wrapped:
 """取り付けの見本。mark は写しを使ったふりをする。"""
 mark=False
 def runTest(self):
  if self.mark:C.mark_gold()
  self.assertEqual(self.a,self.b)


def run_case(a,b,mark,tolerant,collect=False,report=None):
 env_old={k:os.environ.get(k) for k in ('DATARELAY_GOLDEN_COLLECT','DATARELAY_GOLDEN_REPORT')}
 try:
  if collect:os.environ['DATARELAY_GOLDEN_COLLECT']='1'
  else:os.environ.pop('DATARELAY_GOLDEN_COLLECT',None)
  if report:os.environ['DATARELAY_GOLDEN_REPORT']=report
  else:os.environ.pop('DATARELAY_GOLDEN_REPORT',None)
  was=bool(C._ORIG)
  (C.install if tolerant else C.uninstall)()
  try:
   case=type('W',(Wrapped,unittest.TestCase),{'a':a,'b':b,'mark':mark})()
   res=unittest.TestResult();case.run(res)
   return res
  finally:
   (C.install if was else C.uninstall)()   # 元の取り付け（OS が Linux でなければ付いている）に戻す
 finally:
  for k,v in env_old.items():
   if v is None:os.environ.pop(k,None)
   else:os.environ[k]=v


class InstallTest(unittest.TestCase):
 def test_tolerance_only_inside_a_test_that_used_the_recording(self):
  a,b={'x':1.0000000000000002,'p':'a\\b'},{'x':1.0,'p':'a/b'}
  self.assertTrue(run_case(a,b,mark=True,tolerant=True).wasSuccessful(),'写しを使った試験の中: 許しで通る')
  self.assertFalse(run_case(a,b,mark=False,tolerant=True).wasSuccessful(),'写しを使わない試験: 厳密のまま')
  self.assertFalse(run_case(a,b,mark=True,tolerant=False).wasSuccessful(),'取り付けなし（Linux の既定）: 厳密')

 def test_mutation_is_still_red_with_tolerance(self):
  a,b={'x':1.5,'s':'ok'},{'x':1.5000001,'s':'ok'}
  self.assertFalse(run_case(a,b,mark=True,tolerant=True).wasSuccessful(),'許容を超える差は、許し付きでも赤')
  a,b={'x':1.5,'s':'ok'},{'x':1.5,'s':'ng'};self.assertFalse(run_case(a,b,mark=True,tolerant=True).wasSuccessful())
  a,b=[1,2,3],[1,3,2];self.assertFalse(run_case(a,b,mark=True,tolerant=True).wasSuccessful())

 def test_flag_is_cleared_for_each_test(self):
  run_case(1,1,mark=True,tolerant=True)
  r=run_case({'x':1.0000000000000002},{'x':1.0},mark=False,tolerant=True)
  self.assertFalse(r.wasSuccessful(),'前の試験の印が残らない')

 def test_report_and_collect(self):
  with tempfile.TemporaryDirectory() as d:
   rep=str(Path(d)/'r.jsonl')
   self.assertTrue(run_case({'x':1.0000000000000002,'p':'a\\b'},{'x':1.0,'p':'a/b'},True,True,report=rep).wasSuccessful())
   rows=C.read_rows(rep)
   self.assertEqual(sorted(r['kind'] for r in rows),['float','path']);self.assertTrue(all(r['ok'] and r['test'] for r in rows),'許しで救えた差も根拠として残る')
   self.assertFalse(run_case({'s':'a'},{'s':'b'},True,True,report=rep).wasSuccessful(),'集める回でなければ、救えない差は赤')
   self.assertTrue(run_case({'s':'a'},{'s':'b'},True,True,collect=True,report=rep).wasSuccessful(),'集める回は書いて先へ進む')
   rows=C.read_rows(rep)
   self.assertIn('mismatch',[r['kind'] for r in rows]);self.assertEqual(C.summarize(rep),1,'救えない差があれば要約は 1')
   self.assertEqual(C.summarize(str(Path(d)/'none.jsonl')),0)


class MutationOnRecordingTest(unittest.TestCase):
 """写しを 1 件壊すと、Windows の比べ方（DATARELAY_GOLDEN_COMPARE=tolerant。Linux でも掛けられる）でも赤になる。
 小さな試験ファイルと偽の写しを作り、別の Python（unittest）で流して、壊す前は緑・壊した後は赤を確かめる。"""
 TEST='''
import sys,unittest
sys.path.insert(0,{tests!r})
import golden
STORE={store!r}
class T(unittest.TestCase):
 def test_a(self):
  gold=golden.answer('fake_mod','tag',{{'n':1}},None,lambda:self.fail('live は流さない'),store=STORE)
  rust={{'v':[0.1+0.2,'x',{{'k':1.0000000000000002}}],'p':'D:\\\\a\\\\x'}}
  self.assertEqual(rust,gold)
unittest.main()
'''
 def run_with(self,gold,env_extra):
  with tempfile.TemporaryDirectory() as d:
   d=Path(d);store=d/'store';store.mkdir()
   key=golden.key_of('tag',golden.tok({'n':1}),'')
   golden.path_of('fake_mod',store).write_bytes(gzip.compress(json.dumps({key:gold}).encode('utf-8')))
   (d/'t.py').write_text(self.TEST.format(tests=str(Path(__file__).parent),store=str(store)),encoding='utf-8')
   env=dict(os.environ,**env_extra)
   for k in ('DATARELAY_GOLDEN','DATARELAY_GOLDEN_COLLECT','DATARELAY_GOLDEN_REPORT','DATARELAY_GOLDEN_ECHO','DATARELAY_GOLDEN_KEYDEBUG'):env.pop(k,None)
   env['DATARELAY_GOLDEN_USE']='force'
   return subprocess.run([sys.executable,str(d/'t.py')],capture_output=True,text=True,encoding='utf-8',env=env,cwd=str(d),timeout=120).returncode
 def test_one_broken_entry_is_red_even_with_windows_comparison(self):
  if golden.USE=='live':self.skipTest('生の Python の道では写しを使わない')
  good={'v':[0.30000000000000004*(1+2*2.2e-16),'x',{'k':1.0}],'p':'D:/a/x'}   # 最後の桁と区切りだけ違う（Windows で起きうる差）
  win={'DATARELAY_GOLDEN_COMPARE':'tolerant'}
  self.assertEqual(self.run_with(good,win),0,'壊す前: Windows 風の比べ方で緑')
  self.assertNotEqual(self.run_with(good,{'DATARELAY_GOLDEN_COMPARE':'exact'}),0,'Linux の比べ方（厳密）では、同じ差が赤（許しを掛けた所が本当に差を拾っている）')
  for name,bad in (('数値',{'v':[0.31,'x',{'k':1.0}],'p':'D:/a/x'}),('文字',{'v':[0.30000000000000004,'y',{'k':1.0}],'p':'D:/a/x'}),
                   ('パスの中身',{'v':[0.30000000000000004,'x',{'k':1.0}],'p':'D:/a/z'}),('鍵が欠けた',{'v':[0.30000000000000004,'x',{}],'p':'D:/a/x'})):
   self.assertNotEqual(self.run_with(bad,win),0,f'写しを壊す（{name}）と、Windows 風の比べ方でも赤')


if __name__=='__main__':unittest.main()
