"""Rust の中身だけが答えるルート（Python の受け口は消した。段 7-1・2.53.0）の答えが正しいか。

それまでは、Python の受け口を答えの基準にして、同じ問い合わせを両方へ送って比べていた（test_rust_parity）。基準の受け口を消したので、
答えの期待値を、元のファイルから、Python の受け口を通さずに作って比べる:
  GET /api/version      … lib/navi_version.py の版・題名・日付・ビルドと、lib/changelog.toml の更新履歴
  GET /api/docs         … lib/changelog.toml の仕様書の一覧と、仕様書の置き場（<設定の置き場>/docs）の各ファイルの大きさ・更新時刻
  GET /api/docs/<doc_id> … 同じ一覧の 1 件と、ファイルの中身（改行は \\n にそろえる）。無い id・無いファイルの誤りの文
実行: python -m unittest tests.test_rust_core_only -v
"""
import json,os,re,subprocess,sys,tempfile,tomllib,unittest
from datetime import datetime
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path.insert(0,str(ROOT/'tests'))
from test_rust_parity import core_exe,EXE,test_env  # noqa: E402

SAMPLE='# 見本\r\n一行目\r二行目\n'


def version_constants():
 """lib/navi_version.py は、版の定数だけのファイル（処理は何も無い）。読み込んで取り出す。"""
 import importlib.util
 spec=importlib.util.spec_from_file_location('navi_version_for_test',ROOT/'lib'/'navi_version.py')
 mod=importlib.util.module_from_spec(spec);spec.loader.exec_module(mod)
 return {'version':mod.APP_VERSION,'build_version':mod.BUILD_VERSION,'title':mod.APP_VERSION_TITLE,'released_at':mod.APP_RELEASED_AT}


class CoreOnlyTest(unittest.TestCase):
 @classmethod
 def setUpClass(cls):
  cls.exe=core_exe()
  if not cls.exe:raise AssertionError(f'Rust の答え口（desktop/target/debug/{EXE}）がありません。先に `cd desktop && cargo build --locked` を流してください')
  cls.tmp=tempfile.TemporaryDirectory();cls.dir=Path(cls.tmp.name).resolve()
  with (ROOT/'lib'/'changelog.toml').open('rb') as f:cls.toml=tomllib.load(f)
  cls.docs=cls.dir/'data'/'Config'/'docs';cls.docs.mkdir(parents=True)
  (cls.docs/'Navigator_API.md').write_bytes(SAMPLE.encode('utf-8'))
  cls.env=test_env(cls.dir)

 @classmethod
 def tearDownClass(cls):cls.tmp.cleanup()

 def ask(self,*paths,env=None,base=None):
  cs=[{'method':'GET','path':p,'name':p} for p in paths]
  lines=''.join(json.dumps({'method':'GET','path':p,'query':'','body':''})+'\n' for p in paths)
  r=subprocess.run([str(self.exe),'answer','--base',str(base or ROOT)],input=lines,env=env or self.env,cwd=str(ROOT),capture_output=True,text=True,encoding='utf-8',timeout=120)
  self.assertEqual(r.returncode,0,r.stderr[-1500:])
  return [(o['status'],json.loads(o['body'])) for o in (json.loads(x) for x in r.stdout.splitlines() if x.strip())]

 def test_version(self):
  (s,b),=self.ask('/api/version')
  expected=dict(version_constants(),changelog=self.toml['release'])
  self.assertEqual((s,b),(200,expected))

 def test_doc_list(self):
  (s,b),=self.ask('/api/docs')
  self.assertEqual(s,200);self.assertTrue(b['ok'])
  want=[]
  for d in self.toml['doc']:
   path=self.docs/d['file']
   try:st=path.stat()
   except OSError:st=None
   want.append({'id':d['id'],'title':d['title'],'summary':d['summary'],'source':d['source'],'file':d['file'],'path':str(path),'available':bool(st),
                'bytes':st.st_size if st else 0,'updated_at':datetime.fromtimestamp(st.st_mtime).strftime('%Y-%m-%d %H:%M') if st else ''})
  self.assertEqual(b['docs'],want)
  self.assertTrue(want[0]['available'],'見本の仕様書を置いたので、一覧に「ある」と出る')

 def test_doc_content_newlines_are_unified(self):
  d=self.toml['doc'][0]
  for path in ('/api/docs/'+d['id'],'/api/docs/navigator%2Dapi'):   # %XX の id も同じ
   (s,b),=self.ask(path)
   self.assertEqual((s,b),(200,{'ok':True,'id':d['id'],'title':d['title'],'summary':d['summary'],'source':d['source'],
                                'path':str(self.docs/d['file']),'text':'# 見本\n一行目\n二行目\n'}),path)

 def test_unknown_and_missing_docs(self):
  (s,b),=self.ask('/api/docs/nope')
  self.assertEqual((s,b),(404,{'ok':False,'error':'登録されていない仕様書です'}))
  empty=Path(tempfile.mkdtemp(dir=self.dir)).resolve();env=test_env(empty)   # 仕様書の置き場が無い（アプリの場所にも config/docs が無い）
  program=Path(tempfile.mkdtemp(dir=self.dir)).resolve()
  d=self.toml['doc'][0];path=empty/'data'/'Config'/'docs'/d['file']
  (s,b),=self.ask('/api/docs/'+d['id'],env=env,base=program)
  self.assertEqual((s,b),(404,{'ok':False,'error':f'{path} が見つかりません。配布物に含まれているか確認してください。'}))
  (s,b),=self.ask('/api/docs',env=env,base=program)
  self.assertTrue(all(not x['available'] and x['bytes']==0 and x['updated_at']=='' for x in b['docs']))

 def test_python_no_longer_has_these_routes(self):
  """Python の受け口は消してある（残すと、誰も呼ばない古い処理になる）。"""
  code=("import sys,json;sys.path[:0]=[sys.argv[1],sys.argv[1]+'/lib'];import app;"
        "print(json.dumps(sorted(r.rule for r in app.app.url_map.iter_rules())))")
  out=subprocess.run([sys.executable,'-c',code,str(ROOT)],env=self.env,capture_output=True,text=True,encoding='utf-8',timeout=120)
  rules=json.loads(out.stdout.strip().splitlines()[-1])
  self.assertEqual([r for r in rules if r in ('/api/version','/api/docs','/api/docs/<doc_id>')],[])


if __name__=='__main__':unittest.main()
