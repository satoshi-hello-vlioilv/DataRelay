"""クエリの集まり（desktop/core/src/mlang/document.rs・段 6-27）が、Python（lib/navi_m.py の read_queries・Document）と同じか。

貼り付けた式（1 本・`// 名前` で区切った複数・section・書き方の誤り・補助クエリ・関数・パラメーター・BOM・CRLF）を、名前・主のクエリ・補助クエリ・種類・ステップ・
ステップの場所・つながり・足りない名前・「取り出した表」を使うか、で比べる。Python が落ちる入力（名前が id の束縛など）は Rust は Unsupported（回す）。
実行: python -m unittest tests.test_rust_mdocument -v
"""
import json,subprocess,sys,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path.insert(0,str(ROOT/'tests'))
import golden  # noqa: E402
from test_rust_parity import core_exe,EXE  # noqa: E402
from test_rust_paths import ref_python  # noqa: E402
import test_rust_meval as me  # noqa: E402
from test_rust_mops import canon  # noqa: E402

PY=r'''
import json,sys
sys.path[:0]=[sys.argv[1]+'/lib']
import navi_m,navi_mlib
from navi_m import Document,MError,MSyntaxError
navi_m._namespaces()
out=[]
for text in json.loads(sys.stdin.read()):
 try:
  d=Document.from_text(text,'クエリ1')
  names=d.names()
  r={'names':names,'main':d.main_name(),'helpers':d.helpers(),'kinds':{n:d.kind(n) for n in names},'steps':{n:d.steps(n) for n in names},
     'spans':{n:[list(s) for s in d.step_spans(n)] for n in names},'deps':{n:d.dependencies(n) for n in names},'missing':d.missing_names(),'uses_input':d.uses_input()}
  out.append({'ok':r})
 except MSyntaxError as e:out.append({'syntax':str(e)})
 except RecursionError:out.append({'unsupported':True})
 except Exception as e:out.append({'raises':type(e).__name__})
print(json.dumps(out,ensure_ascii=False))
'''

SIMPLE=['1','let a = 1 in a','let a = 1, b = a + 1 in b','Table.FromRows({{1}},{"a"})','(x) => x + 1','let f = (x) => x + 1 in f','let f = (x) => x in f(1)','"x" meta [IsParameterQuery=true]','[a=1]','{1,2}','let id = 1 in id','[id=1]','(id) => id',
        'let a = {1,2}{0} in a','let Source = Folder.Files("C:\\data"), x = Table.SelectRows(Source, each [Name] <> null) in x','let a = zzz in a','let a = 取り出した表 in a','取り出した表','let a = Table.AddColumn(取り出した表, "x", each 1) in a',
        'let a = Excel.Workbook(File.Contents("a.xlsx")) in a','let x = 1 in y','if true then 1 else 2','try error "x" otherwise 1','1 + 2 * 3','not true','each _ + 1','let a = (x) => x, b = a in b','let a = (x) => x in a','let a = 1, b = (y) => y in a','Int64.Type','type number','Number.PI',
        '','   ','let','1 +','(','let a = in a','section S; A = 1;','section S; A = 1; B = A + 1; shared C = B * 2;','section S; A = (x) => x; B = 1;','section; A = 1;','sectionX = 1','section S; A = 1; A = 2;','section S; id = 1;','  section S; A = 1;','section S;','section S; A = 1 +',
        'sectionX','section_a','sections','sectionX = 1','let t = Int64.Type in t','let a = Table.FromRows({{1}}, type table [x=Int64.Type]) in a','\ufefflet a = 1 in a','let\r\n a = 1,\r\n b = 2\r\nin\r\n b','let\ra = 1\rin a']
MULTI=['// A\n\n\n  let a=1 in a\n// B\n   \n\t2','// 本体\n1\n// サンプル ファイル\n2','// A\n1\n// F\n(x)=>x','// A\nlet x = A in x\n// B\n1','// 取り出した表\n1\n// B\n取り出した表 + 1','// A\nlet a = 1\n// B\nin a','// A\nlet a = Int64.Type in a','// A\nlet a = 1 in a\n// B\nlet b = A in b','// A\n1\n// B\nA + 1','// サンプル ファイル\n1\n// ファイルの変換\n(x) => x\n// 本体\nlet a = 1 in a','// A\n1\n// B\n2\n// C\n3','// A\n1\n// A\n2','// A\n1\n// B\n1 +','// A\nlet\n// B\n2',
       '1\n// A\n2','// A\n// B\n1','// A\n\n// B\n2','/// A\n1','// /A\n1','//\n1','// A\n   \n// B\n1','// A\n1\n// ',' // A\n1','// A\nlet x = 1 in x\n\n\n// B\nlet y = x in y\n// C\nlet z = y in z',
       '// パラメーター1\n"x" meta [IsParameterQuery=true]\n// サンプル ファイル\nlet s = 1 in s\n// 本体\nlet a = パラメーター1 in a','// Parameter1\n1\n// Sample File\n2\n// Transform Sample File\n3\n// Transform File\n(x)=>x\n// Q\n4','// サンプル ファイル (2)\n1\n// Sample File from X\n2\n// サンプル ファイル から Y\n3\n// 本体\n4','// パラメーター12\n1\n// 本体\n2','// Parameter1x\n1',
       '// A\nlet f = (x) => x in f\n// B\nlet g = A(1) in g','// A\n(x)=>x\n// B\n1','// B\n1\n// A\n1\n// C\nA & B','// a\nlet id = 1 in id\n// b\n1','// 日本語\n1\n// 日本語2\nlet a = 日本語 in a','// A\nlet 日本語 = 1 in 日本語','// A\n1\n// B\nlet x = Z in x\n// Z\n2','// A\nlet a = 1 in a\r\n// B\r\nlet b = 2 in b']
NAMES=['A','B','Source','x','日本語']


class MDocumentTest(unittest.TestCase):
 @classmethod
 def setUpClass(cls):
  cls.exe=core_exe()
  if not cls.exe:raise AssertionError(f'Rust の答え口（desktop/target/debug/{EXE}）がありません')
  cls.py=ref_python()

 def both(self,texts):
  r=subprocess.run([str(self.exe),'call'],input=json.dumps({'fn':'m_document','args':{'texts':texts}},ensure_ascii=False)+'\n',capture_output=True,text=True,encoding='utf-8',timeout=600)
  self.assertEqual(r.returncode,0,r.stderr[-2000:])
  a=json.loads(r.stdout.strip().split('\n')[-1]);self.assertTrue(a['ok'],a)
  def live():
   p=subprocess.run([self.py,'-c',PY,str(ROOT)],input=json.dumps(texts,ensure_ascii=False),capture_output=True,text=True,encoding='utf-8',timeout=600)
   self.assertEqual(p.returncode,0,p.stderr[-2000:])
   return json.loads(p.stdout.strip().split('\n')[-1])
  # 段 9d: Python の答えは、写し取った固定の値（tests/parity/expected・Python 3.12）で比べる（Windows・取り直しのときだけ生の Python）。台本は鍵に入る
  return a['result'],golden.answer(__name__,'document',{'texts':texts},None,live,salt=PY)

 def check(self,texts):
  rs,py=self.both(texts);self.assertEqual(len(rs),len(py));used=0
  for t,r,p in zip(texts,rs,py):
   if r.get('unsupported') or p.get('unsupported'):continue
   if 'raises' in p:self.fail(f'Python が落ちるのに Rust は答えた: {t!r} → {r} / {p}')
   self.assertEqual(r,p,f'文 {t!r}');used+=1
  return used

 def test_documents_match_python(self):
  texts=SIMPLE+MULTI
  # 区切りの前後・単独のクエリを、全部の並べ方で足す
  for a in MULTI[:6]:
   for b in MULTI[:6]:texts.append(a+'\n'+b.replace('// ','// Z',1))
  used=self.check(texts);self.assertGreater(used,len(texts)*0.8,f'{used}/{len(texts)}')

 def test_corpus_from_the_evaluator_tests(self):
  texts=[c for c in me.CASES if isinstance(c,str)]
  used=self.check(texts);self.assertGreater(used,len(texts)*0.5,f'{used}/{len(texts)}')

 def test_the_unreproducible_goes_to_python(self):
  rs,_=self.both(['let id = 1 in id','[id=1]','// a\nlet id = 1 in id\n// b\n1'])
  self.assertEqual([r.get('unsupported',False) for r in rs],[True,True,True])


if __name__=='__main__':unittest.main()
