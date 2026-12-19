"""段 9h: 写しを Windows でも使うための比べ方（tests/golden_cmp.py）の見張り。

- 比べる関数: 許容の境界・NaN・inf・入れ子・並び・辞書の鍵・型の違い・パス区切り
- 取り付け: 写しを使った試験の中でだけ許し付き（使わない試験・Linux の既定は厳密）。許しで救えない差（変異）は、許し付きでも赤
- 写しを 1 件壊すと、Windows の比べ方（tolerant）でも赤になること（Windows 風の差し替えを、環境変数で手元で再現する）
"""
import gzip,json,math,os,subprocess,sys,tempfile,unittest
from pathlib import Path

sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import golden  # noqa: E402
import golden_cmp as C  # noqa: E402

ROOT=Path(__file__).resolve().parent.parent
ULP=2.220446049250313e-16


class DiffTest(unittest.TestCase):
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
   self.assertFalse(C.same('エラー (os error 2)','エラー (os error 13)'),'規則が空なら、文言は厳密')
   C.OS_TEXT_RULES.append(('errno','\\(os error \\d+\\)','(os error <N>)'))
   self.assertTrue(C.same('エラー (os error 2)','エラー (os error 13)'),'載せた文言だけ記号に直して比べる')
   self.assertFalse(C.same('エラー (os error 2)','別の失敗 (os error 2)'),'文言の他の部分は厳密')
   self.assertEqual([d['kind'] for d in C.diff('x (os error 2)','x (os error 3)')],['os-text'])
  finally:C.OS_TEXT_RULES[:]=old
  self.assertEqual(C.OS_TEXT_RULES,[],'いまは空（Windows の CI の実測で出た差だけを、根拠つきで足す）')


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
   env.pop('DATARELAY_GOLDEN',None)
   return subprocess.run([sys.executable,str(d/'t.py')],capture_output=True,text=True,encoding='utf-8',env=env,cwd=str(d),timeout=120).returncode
 def test_one_broken_entry_is_red_even_with_windows_comparison(self):
  good={'v':[0.30000000000000004*(1+2*2.2e-16),'x',{'k':1.0}],'p':'D:/a/x'}   # 最後の桁と区切りだけ違う（Windows で起きうる差）
  win={'DATARELAY_GOLDEN_COMPARE':'tolerant'}
  self.assertEqual(self.run_with(good,win),0,'壊す前: Windows 風の比べ方で緑')
  self.assertNotEqual(self.run_with(good,{'DATARELAY_GOLDEN_COMPARE':'exact'}),0,'Linux の比べ方（厳密）では、同じ差が赤（許しを掛けた所が本当に差を拾っている）')
  for name,bad in (('数値',{'v':[0.31,'x',{'k':1.0}],'p':'D:/a/x'}),('文字',{'v':[0.30000000000000004,'y',{'k':1.0}],'p':'D:/a/x'}),
                   ('パスの中身',{'v':[0.30000000000000004,'x',{'k':1.0}],'p':'D:/a/z'}),('鍵が欠けた',{'v':[0.30000000000000004,'x',{}],'p':'D:/a/x'})):
   self.assertNotEqual(self.run_with(bad,win),0,f'写しを壊す（{name}）と、Windows 風の比べ方でも赤')


if __name__=='__main__':unittest.main()
