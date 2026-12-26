"""配る zip（Release の DataRelayServer_v（版）.zip）が、展開すればそのまま動く中身になっているか。版の数字が揃っているか。

zip は .github/scripts/release.py が git archive で作る（いまのコミットの中身）。入れないものは .gitattributes だけで決まる。
GitHub の「Download ZIP」（git archive そのもの）には、作れるだけのソースが入っているかも確かめる。
展開した物が本当に動くかは tests/test_server.py が確かめる。
実行: python -m unittest tests.test_package -v
"""
import hashlib,io,posixpath,re,subprocess,sys,tempfile,tomllib,unittest,zipfile
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path.insert(0,str(ROOT/'lib'))
import navi_version

NEEDED=['DataRelayServer.exe','はじめにお読みください.txt','lib/navi_version.py','static/app.js','static/viewer-model.js','static/config-merge.js','templates/index.html',
        'config/app_settings.template.sqlite3','assets/empty.accdb']
# 窓と中身のソース。GitHub の「Download ZIP」には入れ、配る zip には入れない（.gitattributes の release-ignore）
SOURCE=['desktop/'+x for x in ('Cargo.toml','Cargo.lock','core/Cargo.toml','core/src/lib.rs','server/Cargo.toml','server/build.rs','server/tauri.conf.json','server/src/main.rs')]+['lib/changelog.toml']


class PackageTest(unittest.TestCase):
 @classmethod
 def setUpClass(cls):
  if not (ROOT/'.git').exists():raise unittest.SkipTest('git の作業場所でないので zip を作れない')
  cls.tmp=tempfile.TemporaryDirectory();d=Path(cls.tmp.name)
  (d/'DataRelayServer.exe').write_bytes(b'MZ-server')
  out=subprocess.run([sys.executable,str(ROOT/'.github'/'scripts'/'release.py'),'package','--exe',str(d/'DataRelayServer.exe'),'--out',str(d/'out')],
                     capture_output=True,text=True,encoding='utf-8',timeout=120)
  if out.returncode:raise AssertionError(out.stderr)
  cls.stdout=out.stdout;cls.made=sorted(p.name for p in (d/'out').iterdir())
  cls.zpath=d/'out'/f'DataRelayServer_v{navi_version.APP_VERSION}.zip'
  with zipfile.ZipFile(cls.zpath) as zf:cls.files={n:zf.read(n) for n in zf.namelist() if not n.endswith('/')}
  cls.notes=(d/'out'/'notes.md').read_text(encoding='utf-8')
  cls.flow=(ROOT/'.github'/'workflows'/'desktop.yml').read_text(encoding='utf-8')

 @classmethod
 def tearDownClass(cls):cls.tmp.cleanup()

 def test_only_what_it_needs_is_in_one_folder(self):
  self.assertTrue(all(n.startswith('DataRelayServer/') for n in self.files),'展開すると DataRelayServer フォルダーが 1 つできる')
  got={n.removeprefix('DataRelayServer/') for n in self.files};self.assertEqual([x for x in NEEDED if x not in got],[])
  self.assertEqual({n.split('/')[0] for n in got},{x.split('/')[0] for x in NEEDED},'ソース・試験・計画書は入らない')
  self.assertEqual([n for n in got if n.endswith('.py')],['lib/navi_version.py'],'Python は配らない（版の目印だけ）')
  self.assertNotIn('lib/changelog.toml',got);self.assertEqual(self.files['DataRelayServer/DataRelayServer.exe'],b'MZ-server')
  text=self.files['DataRelayServer/はじめにお読みください.txt']
  self.assertTrue(text.startswith(b'\xef\xbb\xbf'));self.assertEqual(text.count(b'\n'),text.count(b'\r\n'),'メモ帳で崩れない改行')

 def test_no_dll_of_others_is_shipped(self):
  """製品の DLL（SymNaviA.dll）は、権利が製品の側にあるので、リポジトリにも配る zip にも入れない。各 PC の C:\\NAVIAP の物を使う。"""
  tracked=subprocess.run(['git','ls-files'],cwd=ROOT,capture_output=True,text=True,encoding='utf-8',check=True).stdout.splitlines()
  self.assertTrue(tracked);self.assertEqual([n for n in [*self.files,*tracked] if n.lower().endswith('.dll')],[])

 def test_the_name_has_the_version_and_the_shape_old_versions_look_for(self):
  """zip の名前には版が必ず入る。もう配った版（2.256.0〜）は、この名前・中のフォルダー・exe の名前を探して自分を替えるので、変えない。"""
  self.assertEqual(self.made,[self.zpath.name,'notes.md']);self.assertIn(f'zip={self.zpath.name}',self.stdout.splitlines())
  self.assertIn(f'version={navi_version.APP_VERSION}',self.stdout.splitlines()[-1]);self.assertIn(f'`{self.zpath.name}`',self.notes)
  self.assertIn('gh release create "$TAG" "out/$ZIP" \\',self.flow);self.assertNotIn('DataRelayServer.zip',self.flow)

 def test_the_server_survives_a_broken_request(self):
  """落ちた問い合わせだけを止められる設定（巻き戻す＝既定）で作り、作った物を試して、その物を配る。"""
  cargo=tomllib.loads((ROOT/'desktop'/'Cargo.toml').read_text(encoding='utf-8'));self.assertEqual(cargo['profile']['release'].get('panic','unwind'),'unwind')
  self.assertIn('path: desktop/target/release/DataRelayServer.exe',self.flow)
  self.assertLess(self.flow.index('cargo build --release --locked'),self.flow.index('unittest discover'))

 def test_notes(self):
  self.assertIn(f'## {navi_version.APP_VERSION} {navi_version.APP_VERSION_TITLE}',self.notes)
  self.assertNotRegex(self.notes,r'<(b|code)>','画面用のタグは Markdown に直す')
  outside='\n'.join(x for i,x in enumerate(self.notes.split('`')) if i%2==0)
  self.assertNotIn('<',outside,'コードの外の < は &lt; のまま（GitHub がタグとして消さないように）')
  self.assertIn(f'`{self.zpath.name}`: `{hashlib.sha256(self.zpath.read_bytes()).hexdigest()}`',self.notes,'落とした物が、CI で作った物と同じかを確かめられる')
  self.assertIn('releases/tag/v2.257.0',self.notes,'デスクトップ版の最後の版へ戻れる')

 def test_ci_actions_are_pinned(self):
  """CI が使う外の部品は、中身が変わらない番号（コミット）で指す（タグや枝は、後から別の中身に変えられる）。版は後ろの注に書く。"""
  for f in (ROOT/'.github'/'workflows').glob('*.yml'):
   for line in f.read_text(encoding='utf-8').splitlines():
    if re.match(r'\s*(- )?uses:',line):self.assertRegex(line,r'uses: [\w./-]+@[0-9a-f]{40}\s+# \S+',f'{f.name}: {line.strip()}')

 def test_every_version_on_main_gets_its_release(self):
  """続けてマージしても、間の版の CI が取り消されない（main はコミットごとの組）。「最新版」の印は版の番号で決める。"""
  flow=(ROOT/'.github'/'workflows'/'desktop.yml').read_text(encoding='utf-8')
  self.assertIn("group: desktop-${{ github.event_name == 'pull_request' && github.ref || github.sha }}",flow)
  self.assertIn('release.py is-latest --tag "$TAG"',flow);self.assertIn('--latest="$latest"',flow)

 def test_markdown_conversion(self):
  sys.path.insert(0,str(ROOT/'.github'/'scripts'))
  import doctest,release
  self.assertEqual(doctest.testmod(release,verbose=False).failed,0)   # verbose を決めないと unittest の -v に反応して出力を混ぜる


class GitHubDownloadTest(unittest.TestCase):
 """GitHub の「Download ZIP」（git archive と同じ中身）だけで、アプリを作れるか。"""
 @classmethod
 def setUpClass(cls):
  if not (ROOT/'.git').exists():raise unittest.SkipTest('git の作業場所でないので中身を並べられない')
  data=subprocess.run(['git','-C',str(ROOT),'archive','--format=zip','HEAD'],check=True,capture_output=True).stdout
  with zipfile.ZipFile(io.BytesIO(data)) as zf:cls.names=set(zf.namelist())

 def test_source_is_included(self):
  self.assertEqual([x for x in SOURCE if x not in self.names],[])
  self.assertEqual([n for n in self.names if '/target/' in n],[],'作った物は入らない')

 def test_every_embedded_file_is_included(self):
  """アプリを作るとき組み込むファイル（include_str!・include_bytes!）が全部ある（Rust の試験の中だけで読む tests/ の物は除く）。"""
  miss=[]
  for f in sorted(n for n in self.names if n.startswith('desktop/') and n.endswith('.rs')):
   for p in re.findall(r'include_(?:str|bytes)!\(\s*"([^"]+)"',(ROOT/f).read_text(encoding='utf-8')):
    q=posixpath.normpath(posixpath.join(posixpath.dirname(f),p))
    if not q.startswith('tests/') and q not in self.names:miss.append(f'{f}: {q}')
  self.assertEqual(miss,[])


class VersionAgreementTest(unittest.TestCase):
 """exe（desktop/Cargo.toml の [workspace.package]）と中身（navi_version）の版が同じ。Release のタグは中身の版で付ける。"""
 def test_versions_agree(self):
  read=lambda f:tomllib.loads((ROOT/'desktop'/f).read_text(encoding='utf-8'))
  ours=('datarelay-core','datarelay-server')   # 偽の DLL（fakenavi）は配らないので、版を持たせない（写した答えの鍵が Cargo.toml の中身を見る。tests/test_rust_jobrun.py）
  got={'Cargo.toml':read('Cargo.toml')['workspace']['package']['version'],**{p['name']:p['version'] for p in read('Cargo.lock')['package'] if p['name'] in ours}}
  self.assertEqual(got,dict.fromkeys(('Cargo.toml',*ours),navi_version.APP_VERSION))
