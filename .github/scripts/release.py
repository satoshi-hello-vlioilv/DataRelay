"""main に入った版を配る形にする（.github/workflows/desktop.yml の release から呼ぶ）。

  python .github/scripts/release.py package --exe DataRelay.exe --server DataRelayServer.exe --out out [--ref HEAD]
    out/DataRelay_v（版）.zip … アプリのフォルダー一式（DataRelay/ の下）＋ DataRelay.exe。展開すればそのまま動く
    out/DataRelay.exe … exe だけを差し替えたいとき用
    out/DataRelayServer_v（版）.zip … サーバー版の一式（DataRelayServer/ の下）＋ DataRelayServer.exe・はじめにお読みください.txt
    out/notes.md      … Release の本文（更新履歴のいまの版と、ファイルの指紋）
    標準出力の終わりに zip=・server_zip=（zip の名前）と version=（版）を出す（GITHUB_OUTPUT へ足す）
  python .github/scripts/release.py is-latest --tag v（版）  … 標準入力のタグ（1 行に 1 つ）より新しいか、同じ版なら true

zip の中身は git archive に任せる。入れないものは .gitattributes にだけ書く（ここで別に並べると、片方だけ直して食い違う）。
export-ignore は GitHub の「Download ZIP」とこの zip の両方から、release-ignore はこの zip からだけ外す（ソースの desktop/ など）。
server-ignore は、サーバー版の zip からだけさらに外す。
アプリは Rust だけで動く（Python のアプリは 2.233.0 で消した）。旧い exe（2.198.0 まで）は app.py・sidecar.py が並ぶ所を
「アプリのフォルダー」と見分けるので、**中身の無い目印**（STUB_MARK の 1 行）だけをこの zip へ足す。版は lib/navi_version.py が持つ。
zip の名前には版を必ず入れる（zip_name）。exe は差し替え用なので、置き換える相手と同じ DataRelay.exe のまま。
"""
import argparse,hashlib,html,re,shutil,subprocess,sys,tomllib,zipfile
from pathlib import Path

ROOT=Path(__file__).resolve().parents[2]
PREFIX='DataRelay/'
SERVER_PREFIX='DataRelayServer/'
# サーバー版の試し方。zip の中では、いちばん先に目に入る名前にする
SERVER_README=(ROOT/'desktop'/'server'/'readme.txt','はじめにお読みください.txt')
# 旧い exe がアプリのフォルダーと見分けるための目印だけの app.py・sidecar.py。この 1 行は変えない（2.199.0〜2.231.0 の exe が、この字で Python の有る無しを見分ける）
STUB_MARK='# DataRelay: 旧い exe がアプリのフォルダーと見分けるための目印です。Python のアプリは入っていません。'
STUB_FILES=('app.py','sidecar.py')


def version_info():
 sys.path.insert(0,str(ROOT/'lib'))
 import navi_version
 log=tomllib.loads((ROOT/'lib'/'changelog.toml').read_text(encoding='utf-8'))['release']
 entry=next((x for x in log if x['version']==navi_version.APP_VERSION),None)
 return navi_version.APP_VERSION,navi_version.APP_VERSION_TITLE,navi_version.APP_RELEASED_AT,entry


def to_markdown(text):
 """更新履歴の1項目（画面用の HTML の断片）を Markdown にする。<b>→太字・<code>→コード、ほかのタグは外す。

 >>> to_markdown('<b>exe</b> と <code>&lt;PC&gt;</code>・&lt;PC&gt;')
 '**exe** と `<PC>`・&lt;PC&gt;'
 """
 text=re.sub(r'</?b>','**',text)
 text=re.sub(r'</?code>','`',text)
 text=re.sub(r'<br\s*/?>',' ',text)
 text=re.sub(r'<[^>]+>','',text)
 # &lt;PC&gt; などは文字として残す。コードの外で生の < を出すと、GitHub が HTML のタグとして扱って消してしまう
 parts=html.unescape(text).split('`')
 return '`'.join(x if i%2 else x.replace('<','&lt;').replace('>','&gt;') for i,x in enumerate(parts)).strip()


def notes(version,title,released,entry,sha,files=()):
 """Release の本文。files: 配るファイル。落とした物が、作った物と同じかを確かめられるように、指紋（SHA-256）を載せる。"""
 lines=[f'## {version} {title}','',f'リリース日: {released or "（記録なし）"}　／　作ったコミット: {sha[:12]}','',
        f'**配り方**: `{zip_name(version)}` を展開したフォルダーごと置き、`DataRelay.exe` をダブルクリックします。Python は要りません。'
        'exe だけを差し替えるときは、窓を閉じて（通知領域の「終了」まで）から `DataRelay.exe` を置き換えます。','',
        f'**サーバー版（試作）**: `{zip_name(version,server=True)}` を展開し、`DataRelayServer.exe` をダブルクリックすると、窓が開きます。閉じても通知領域に残って動き続け、終えるのはアイコンの右クリックからです。'
        '使えるのは、動かしたその PC の中でだけです。試し方は、中の「はじめにお読みください.txt」にあります。','']
 for n in (entry or {}).get('notes',[]):lines+=[f'- {to_markdown(n)}']
 if files:
  lines+=['','### ファイルの指紋（SHA-256）','','PowerShell の `Get-FileHash ファイル名` の答えが下と同じなら、ここで作った物そのままです。','']
  lines+=[f'- `{f.name}`: `{hashlib.sha256(f.read_bytes()).hexdigest()}`' for f in files]
 return '\n'.join(lines)+'\n'


def git(*args,stdin=None):
 return subprocess.run(['git','-C',str(ROOT),*args],input=stdin,check=True,capture_output=True).stdout.decode('utf-8')


def ignored(names,*attrs):
 """names（リポジトリの中の道）と、その親フォルダーのうち、.gitattributes で attrs のどれかの印が付いた道。
 型（/lib/*）や例外（-export-ignore）も .gitattributes のとおりに効くよう、git に聞く。自己診断の zip（desktop/selftest_runner.py）も使う。"""
 asked=sorted({n for f in names for n in [f,*[f.rsplit('/',i)[0] for i in range(1,f.count('/')+1)]]})
 out=git('check-attr','-z','--stdin',*attrs,stdin='\0'.join(asked).encode('utf-8')).split('\0')
 return {out[i] for i in range(0,len(out)-2,3) if out[i+2]=='set'}


def zip_name(version,server=False):
 """配る zip の名前。落とした後でも、どの版か名前で分かるように版を必ず入れる（タグ v{版} と同じ形）。"""
 return f'DataRelay{"Server" if server else ""}_v{version}.zip'


def is_latest(tag,tags):
 """tag が、もう置いてある tags のどれよりも古くないか。v{数}.{数}.{数} でないタグは数えない。

 >>> is_latest('v2.100.0',['v2.99.0','v2.100.0','exe-latest']),is_latest('v2.99.0',['v2.100.0']),is_latest('v2.1.0',[])
 (True, False, True)
 """
 key=lambda t:tuple(map(int,t[1:].split('.')))
 return all(key(t)<=key(tag) for t in tags if re.fullmatch(r'v\d+(\.\d+){2}',t))


def bundle(z,prefix,ref,ignore,exe,more):
 """ref の中身（.gitattributes の印 ignore が付いた物を除く）を prefix の下に入れ、exe と more（名前→中身）を足した zip を作る。"""
 drop=ignored([n for n in git('ls-tree','-r','--name-only','-z',ref).split('\0') if n],*ignore)
 git('archive','--format=zip',f'--prefix={prefix}','-o',str(z.resolve()),ref,'--','.',*[f':(exclude,literal){n}' for n in sorted(drop)])
 with zipfile.ZipFile(z,'a',zipfile.ZIP_DEFLATED) as f:
  f.write(exe,prefix+exe.name)
  for name,data in more.items():f.writestr(prefix+name,data)


def package(exe,server,out,ref='HEAD'):
 out.mkdir(parents=True,exist_ok=True)
 version,title,released,entry=version_info()
 z,sz=out/zip_name(version),out/zip_name(version,server=True)
 bundle(z,PREFIX,ref,['release-ignore'],exe,{n:STUB_MARK+'\n' for n in STUB_FILES})
 src,name=SERVER_README
 bundle(sz,SERVER_PREFIX,ref,['release-ignore','server-ignore'],server,{name:src.read_bytes()})
 shutil.copyfile(exe,out/'DataRelay.exe')
 sha=git('rev-parse',ref).strip()
 (out/'notes.md').write_text(notes(version,title,released,entry,sha,(z,out/'DataRelay.exe',sz)),encoding='utf-8')
 return version,title


def main():
 ap=argparse.ArgumentParser();sub=ap.add_subparsers(dest='cmd',required=True)
 p=sub.add_parser('package')
 for n in ('--exe','--server','--out'):p.add_argument(n,required=True,type=Path)
 p.add_argument('--ref',default='HEAD')
 q=sub.add_parser('is-latest');q.add_argument('--tag',required=True)
 a=ap.parse_args()
 if a.cmd=='is-latest':print(str(is_latest(a.tag,sys.stdin.read().split())).lower());return 0
 version,title=package(a.exe,a.server,a.out,a.ref)
 print(f'title=v{version} {title}')
 print(f'zip={zip_name(version)}')
 print(f'server_zip={zip_name(version,server=True)}')
 print(f'version={version}')
 return 0


if __name__=='__main__':sys.exit(main())
