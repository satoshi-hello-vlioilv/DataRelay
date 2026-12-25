"""配る zip（Release の DataRelay_v（版）.zip）が、展開すればそのまま動く中身になっているか。版の数字が揃っているか。

zip は .github/scripts/release.py が git archive で作る（いまのコミットの中身）。入れないものは .gitattributes だけで決まる。
GitHub の「Download ZIP」（git archive そのもの）には、作れるだけのソースが入っているかも確かめる。
実行: python -m unittest tests.test_package -v
"""
import hashlib,io,json,posixpath,re,subprocess,sys,tempfile,unittest,zipfile
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path.insert(0,str(ROOT/'lib'))
import navi_version

# 窓（desktop/src/locate.rs の is_program）がアプリのフォルダーと認める印と、起動に要るもの
NEEDED=['DataRelay.exe','install_local.cmd','app.py','sidecar.py','lib/navi_version.py','static/app.js','static/viewer-model.js','static/config-merge.js','templates/index.html',
        'config/app_settings.template.sqlite3','assets/empty.accdb','README.md']
# Python は配らない。旧い exe（2.198.0 以前）がアプリのフォルダーと見分ける app.py・sidecar.py だけ、1行の見張り（stub）で置く
STUBS=['app.py','sidecar.py']
STUB_MARK='# DataRelay: 旧い exe がアプリのフォルダーと見分けるための目印です。Python のアプリは入っていません。'   # 2.199.0〜2.231.0 の exe が見分ける字
# 窓と中身のソース。GitHub の「Download ZIP」には入れ、配る zip には入れない（.gitattributes の release-ignore）
SOURCE=['desktop/'+x for x in ('Cargo.toml','Cargo.lock','build.rs','tauri.conf.json','src/main.rs','core/Cargo.toml','core/src/lib.rs','ui/Cargo.toml','splash/index.html')]+['lib/changelog.toml']
# 作る側・確かめる側だけが使うもの（.gitattributes の export-ignore・release-ignore）と、1.96.0 で外したブラウザ版の入口
NOT_SHIPPED=['tests/','desktop/','lib/changelog.toml','migration/','samples/','.github/','.gitattributes','.gitignore','CLAUDE.md',
             'start.vbs','start.bat','start_app.py','stop_app.bat','loading.html']


class PackageTest(unittest.TestCase):
 @classmethod
 def setUpClass(cls):
  if not (ROOT/'.git').exists():raise unittest.SkipTest('git の作業場所でないので zip を作れない')
  cls.tmp=tempfile.TemporaryDirectory();d=Path(cls.tmp.name)
  (d/'DataRelay.exe').write_bytes(b'MZ-test');(d/'DataRelayServer.exe').write_bytes(b'MZ-server')
  out=subprocess.run([sys.executable,str(ROOT/'.github'/'scripts'/'release.py'),'package','--exe',str(d/'DataRelay.exe'),'--server',str(d/'DataRelayServer.exe'),'--out',str(d/'out')],
                     capture_output=True,text=True,encoding='utf-8',timeout=120)
  if out.returncode:raise AssertionError(out.stderr)
  cls.stdout=out.stdout
  cls.zpath=d/'out'/f'DataRelay_v{navi_version.APP_VERSION}.zip'
  with zipfile.ZipFile(cls.zpath) as zf:
   cls.names=zf.namelist()
   cls.stubs={s:zf.read('DataRelay/'+s).decode('utf-8').strip() for s in STUBS}
  cls.szpath=d/'out'/f'DataRelayServer_v{navi_version.APP_VERSION}.zip'
  with zipfile.ZipFile(cls.szpath) as zf:cls.server={n:zf.read(n) for n in zf.namelist() if not n.endswith('/')}
  cls.notes=(d/'out'/'notes.md').read_text(encoding='utf-8')
  cls.exe=(d/'out'/'DataRelay.exe').read_bytes()

 @classmethod
 def tearDownClass(cls):cls.tmp.cleanup()

 def test_everything_needed_is_in_one_folder(self):
  self.assertTrue(all(n.startswith('DataRelay/') for n in self.names),'展開すると DataRelay フォルダーが1つできる')
  missing=[x for x in NEEDED if 'DataRelay/'+x not in self.names]
  self.assertEqual(missing,[])

 def test_python_is_not_shipped(self):
  py=sorted(n for n in self.names if n.endswith('.py'))
  self.assertEqual(py,['DataRelay/app.py','DataRelay/lib/navi_version.py','DataRelay/sidecar.py'])
  for s in STUBS:
   self.assertEqual(self.stubs[s],STUB_MARK)

 def test_no_dll_of_others_is_shipped(self):
  """製品の DLL（SymNaviA.dll）は、権利が製品の側にあるので、リポジトリにも配る zip にも入れない。各 PC の C:\\NAVIAP の物を使う。"""
  tracked=subprocess.run(['git','ls-files'],cwd=ROOT,capture_output=True,text=True,encoding='utf-8',check=True).stdout.splitlines()
  self.assertTrue(tracked);self.assertEqual([n for n in [*self.names,*self.server,*tracked] if n.lower().endswith('.dll')],[])

 def test_build_and_test_files_are_not_shipped(self):
  shipped=[x for x in NOT_SHIPPED if any(n.startswith('DataRelay/'+x) for n in self.names)]
  self.assertEqual(shipped,[])

 def test_zip_name_has_the_version(self):
  """zip の名前には版が必ず入る。ワークフローは release.py が答えた名前を使い、Release の本文も同じ名前で案内する。"""
  name=f'DataRelay_v{navi_version.APP_VERSION}.zip'
  self.assertEqual({p.name for p in self.zpath.parent.glob('*.zip')},{name,self.szpath.name})
  self.assertIn(f'zip={name}',self.stdout.splitlines());self.assertIn(f'`{name}`',self.notes)
  flow=(ROOT/'.github'/'workflows'/'desktop.yml').read_text(encoding='utf-8')
  self.assertIn(f'server_zip={self.szpath.name}',self.stdout.splitlines());self.assertIn(f'`{self.szpath.name}`',self.notes)
  self.assertIn('"out/$ZIP"',flow);self.assertIn('"out/$SERVER_ZIP"',flow);self.assertNotIn('DataRelay.zip',flow)

 def test_the_server_zip_has_only_what_the_server_needs(self):
  """展開した 1 つのフォルダーだけで動く。デスクトップ版の exe・目印・入れ方は入れない（動くかは tests/test_server.py が確かめる）。"""
  got={n.removeprefix('DataRelayServer/') for n in self.server};self.assertTrue(all(n.startswith('DataRelayServer/') for n in self.server))
  need={'DataRelayServer.exe','はじめにお読みください.txt',*(x for x in NEEDED if x.split('/')[0] in ('lib','static','templates','config','assets'))}
  self.assertEqual(need-got,set());self.assertEqual(self.server['DataRelayServer/DataRelayServer.exe'],b'MZ-server')
  self.assertEqual({n.split('/')[0] for n in got},{'DataRelayServer.exe','はじめにお読みください.txt','lib','static','templates','config','assets'})
  text=self.server['DataRelayServer/はじめにお読みください.txt']
  self.assertTrue(text.startswith(b'\xef\xbb\xbf'));self.assertEqual(text.count(b'\n'),text.count(b'\r\n'),'メモ帳で崩れない改行')

 def test_the_server_survives_a_broken_request(self):
  """サーバーの exe は、落ちた問い合わせだけを止められる設定で作り、作った物を試して配る。"""
  self.assertRegex((ROOT/'desktop'/'Cargo.toml').read_text(encoding='utf-8'),r'\[profile\.server\]\ninherits = "release"\npanic = "unwind"')
  flow=(ROOT/'.github'/'workflows'/'desktop.yml').read_text(encoding='utf-8')
  self.assertIn('cargo build --profile server -p datarelay-server --locked',flow);self.assertIn('path: desktop/target/server/DataRelayServer.exe',flow)
  self.assertLess(flow.index('--profile server'),flow.index('unittest discover'))

 def test_exe_and_notes(self):
  self.assertEqual(self.exe,b'MZ-test','exe だけの差し替え用にも同じものを置く')
  self.assertIn(f'version={navi_version.APP_VERSION}',self.stdout.splitlines()[-1])
  self.assertIn(f'## {navi_version.APP_VERSION} {navi_version.APP_VERSION_TITLE}',self.notes)
  self.assertNotRegex(self.notes,r'<(b|code)>','画面用のタグは Markdown に直す')
  outside='\n'.join(x for i,x in enumerate(self.notes.split('`')) if i%2==0)
  self.assertNotIn('<',outside,'コードの外の < は &lt; のまま（GitHub がタグとして消さないように）')

 def test_notes_carry_the_fingerprints(self):
  """落とした物が、CI で作った物と同じかを確かめられる（本文の SHA-256 が、配るファイルの物と同じ）。"""
  for name,data in ((self.zpath.name,self.zpath.read_bytes()),('DataRelay.exe',self.exe),(self.szpath.name,self.szpath.read_bytes())):
   self.assertIn(f'`{name}`: `{hashlib.sha256(data).hexdigest()}`',self.notes)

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


class InstallScriptTest(unittest.TestCase):
 """install_local.cmd（exe だけを手元に置く）を、Windows で動かす前に形の上で確かめる。動かすのは CI の自己診断（local の型）。"""
 @classmethod
 def setUpClass(cls):
  cls.raw=(ROOT/'install_local.cmd').read_bytes()
  cls.text=cls.raw.decode('utf-8')

 def test_crlf_utf8_without_bom(self):
  """LF だけの改行は goto のラベルを外すことがある。BOM は1行目の @echo off を壊す。"""
  self.assertFalse(self.raw.startswith(b'\xef\xbb\xbf'),'BOM が無い')
  self.assertEqual(self.raw.count(b'\n'),self.raw.count(b'\r\n'),'改行はすべて CRLF')
  self.assertIn('chcp 65001',self.text.splitlines()[2],'日本語を出す前に UTF-8 へ切り替える')

 def test_reads_its_own_folder_before_shift(self):
  """shift は %1 だけでなく %0 もずらす。%~dp0（このファイルのフォルダー）は引数を読む前に控える。
  （1.97.0 の初版は引数の繰り返しのあとで読み、/quiet を付けるとドライブの直下を指していた。Windows の CI で見つけた）"""
  lines=self.text.splitlines()
  first_shift=next(i for i,l in enumerate(lines) if re.match(r'\s*shift\b',l,re.I))
  uses=[i for i,l in enumerate(lines) if '%~dp0' in l and not re.match(r'\s*rem\b',l,re.I)]
  self.assertTrue(uses and max(uses)<first_shift,f'%~dp0 の行 {[u+1 for u in uses]} / 最初の shift {first_shift+1}')

 def test_every_goto_has_its_label(self):
  labels={l[1:].strip().lower() for l in self.text.splitlines() if l.startswith(':')}
  gotos={g.lower() for g in re.findall(r'\bgoto\s+(\w+)',self.text)}
  self.assertEqual(sorted(gotos-labels),[])

 def test_japanese_only_outside_blocks(self):
  """UTF-8 のバッチでは、括弧の塊の中の日本語が崩れることがある。日本語は echo・rem の1行にだけ書く。"""
  bad=[l for l in self.text.splitlines() if re.search(r'[^\x00-\x7f]',l) and re.search(r'[()]',l)
       and not re.match(r'\s*(rem|echo|>{1,2}\s*"[^"]*"\s*echo)\b',l,re.I)]
  self.assertEqual(bad,[])

 def test_writes_the_pointer_the_window_reads(self):
  """スクリプトが書くファイル名と、窓（locate.rs）が読むファイル名が同じ。"""
  name=re.search(r'POINTER_FILE: &str = "([^"]+)"',(ROOT/'desktop'/'src'/'locate.rs').read_text(encoding='utf-8')).group(1)
  self.assertIn(f'\\{name}"',self.text)


class VersionAgreementTest(unittest.TestCase):
 """exe（Cargo.toml・tauri.conf.json）と中身（navi_version）の版が同じ。Release のタグは中身の版で付ける。"""
 def test_versions_agree(self):
  cargo=re.search(r'^version\s*=\s*"([^"]+)"',(ROOT/'desktop'/'Cargo.toml').read_text(encoding='utf-8'),re.M).group(1)
  tauri=json.loads((ROOT/'desktop'/'tauri.conf.json').read_text(encoding='utf-8'))['version']
  lock=re.search(r'name = "datarelay-desktop"\nversion = "([^"]+)"',(ROOT/'desktop'/'Cargo.lock').read_text(encoding='utf-8')).group(1)
  self.assertEqual({'Cargo.toml':cargo,'tauri.conf.json':tauri,'Cargo.lock':lock},{k:navi_version.APP_VERSION for k in ('Cargo.toml','tauri.conf.json','Cargo.lock')})
