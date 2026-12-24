"""デスクトップ版（DataRelay.exe）の自己診断を、外から流して確かめる係。手元（Linux・Xvfb）でも CI（Windows）でも同じものを使う。

  full    … 本物の WebView の中から、画面・保存・ファイル選択・常駐・タスクバーへ などを確かめる（selftest.js）。
             手元の対象を1件、本物のワーカーで流し、出力ができること・記録が残ることも見る
  close   … 常駐の理由が無いまま × → 後始末をしてから終わる
  local   … exe だけを手元に置いた形（隣の DataRelay.program.txt が共有のアプリのフォルダーを指す）で full を流す。
             Windows では本物の install_local.cmd で置く（それ以外では同じ形を作る）
  update  … 手元の exe に古い版のふりをさせて起動 → 自分を入れ替えて起こし直し、入れ替わった exe が full を流す
  release … 配布（1.98.0）。作業ツリーから配る zip を作って置き場へ2つの版を置き、
             入口（置き場の DataRelay.exe）から写す → 次の版へそろえる（exe も変わるので開き直す）→ 前の版へ戻す、を
             本物の exe で通す。写しの中では selftest.js の release の型が、データの基準・各PCの名乗りを確かめる。
             版を置く・配る版を決めるのは、exe の隣の datarelay-core（中身を 1 行ずつの問い合わせで動かす口）に頼む

使い方:
  python desktop/selftest_runner.py <exe> [--wrap "dbus-run-session -- xvfb-run -a"] [--modes full,close,local,update,release]
update と release は、起こし直した・渡した先の exe が画面を失わないよう、Linux では xvfb-run ではなく別に立てた Xvfb の上で流す。
各型は新しい置き場（NAVI_LOCAL_ROOT・NAVI_CONFIG_DIR）で動かす。
"""
import argparse,json,ntpath,os,re,shlex,shutil,subprocess,sys,tempfile,time,zipfile
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent


def place_locally(exe,work,checks):
 """exe だけを手元に置く（install_local.cmd と同じ形）。置いた exe の場所を返す。"""
 if os.name=='nt':
  lad=work/'localappdata'
  env=dict(os.environ,LOCALAPPDATA=str(lad),DATARELAY_EXE_SOURCE=str(exe))
  r=subprocess.run(['cmd','/c',str(ROOT/'install_local.cmd'),'/quiet','/noshortcut'],env=env,capture_output=True,timeout=120)
  placed=lad/'DataRelay'/'bin'/exe.name
  ok=r.returncode==0 and placed.is_file()
  checks.append(('install_local.cmd で手元に置けた',ok,f'終了コード {r.returncode} {placed}'))
  if not ok:
   # 置けなかった理由はスクリプトの出力にしか残らない。行ごとに残す（文字コードが合わなくても ASCII の部分は読める）
   for line in (r.stdout+r.stderr).decode('utf-8','replace').splitlines():
    if line.strip():checks.append(('  install_local.cmd の出力',False,line.strip()))
 else:
  placed=work/'bin'/exe.name;placed.parent.mkdir(parents=True)
  shutil.copy2(exe,placed)
  (placed.parent/'DataRelay.program.txt').write_text(f'# install_local.cmd と同じ形\n{ROOT}\n',encoding='utf-8')
 pointer=placed.parent/'DataRelay.program.txt'
 text=pointer.read_text(encoding='utf-8') if pointer.exists() else ''
 checks.append(('隣の DataRelay.program.txt がアプリのフォルダーを指す',str(ROOT) in text,text.strip().splitlines()[-1:] or '無い'))
 return placed


def run(exe,wrap,mode,work):
 local=work/'local';result=work/'result.json';checks=[]
 env=dict(os.environ,DATARELAY_PROGRAM=str(ROOT),NAVI_LOCAL_ROOT=str(local),NAVI_CONFIG_DIR=str(work/'config'),
          DATARELAY_SELFTEST=str(result),DATARELAY_SELFTEST_MODE='' if mode in ('full','local','update') else mode,
          NAVI_SECRET_FILE=str(local/'secrets'/'navigator.json'))   # 手元の PC の資格情報マネージャーを上書きしない
 env.pop('DATARELAY_NO_BOOT',None)
 if mode=='full':
  # 流す対象の入力は、窓の外で作っておく（画面からは書けない）
  src=work/'in'/'受注.csv';src.parent.mkdir(parents=True);src.write_bytes('番号,品名\r\nA1,ボルト\r\nA2,ナット\r\n'.encode('cp932'))
  env.update(DATARELAY_SELFTEST_INPUT=str(src))
 if mode in ('local','update'):
  # アプリのフォルダーは exe の隣の DataRelay.program.txt で知る（DATARELAY_PROGRAM は使わない）
  env.pop('DATARELAY_PROGRAM',None)
  exe=place_locally(exe,work,checks)
  if not exe.is_file():return checks   # 置けなかった。起動しない（理由は上の出力）
  if mode=='update':
   env.update(DATARELAY_SELFTEST_PRETEND_VERSION='0.0.1',DATARELAY_SELFTEST_UPDATE_SOURCE=str(exe.with_name('source-'+exe.name)))
   shutil.copy2(exe,exe.with_name('source-'+exe.name))
 cmd=shlex.split(wrap)+[str(exe)] if wrap else [str(exe)]
 t=time.time();p=subprocess.Popen(cmd,env=env,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
 note=result.with_suffix('.note.json')
 try:code=p.wait(180)
 except subprocess.TimeoutExpired:p.kill();code='時間切れ'
 if mode=='update':
  # 最初の exe は入れ替えて起こし直したらすぐ終わる。入れ替わった exe（子ではない）が結果を書くのを待つ
  end=time.time()+180
  while not result.exists() and time.time()<end:time.sleep(0.5)
  time.sleep(2)
 took=time.time()-t
 if mode in ('full','local','update'):
  r=json.loads(result.read_text(encoding='utf-8')) if result.exists() else {'ok':False,'checks':[],'error':'結果のファイルがありません'}
  for c in r.get('checks',[]):checks.append((c['name'],c['ok'],c['detail']))
  if r.get('error'):checks.append(('自己診断',False,r['error']))
  checks.append(('窓の終了コード 0',code==0,code))
 dlog=(local/'logs'/'desktop.log').read_text(encoding='utf-8',errors='replace') if (local/'logs'/'desktop.log').exists() else ''
 if mode in ('local','update'):
  checks.append(('手元の exe が共有のアプリのフォルダーを使った',f'program={ROOT} place=local' in dlog,'desktop.log の START'))
 if mode=='update':
  checks.append(('古い版と分かって、共有の exe で入れ替えた','EXE_UPDATED from=0.0.1' in dlog,'desktop.log の EXE_UPDATED'))
  told=[c for c in (r.get('checks') or []) if c['name'].startswith('exe の置き場')]
  checks.append(('入れ替わった exe が、入れ替えたことを知っている（通知・アプリ監視）',bool(told) and 'updated_from=0.0.1' in told[0]['detail'],told[0]['detail'] if told else '無い'))
  checks.append(('入れ替えたあとは、もう一度は入れ替えない',dlog.count('EXE_UPDATED from=')==1,f'{dlog.count("EXE_UPDATED from=")}回'))
  checks.append(('入れ替わった exe は共有の exe と同じ中身',exe.read_bytes()==exe.with_name('source-'+exe.name).read_bytes(),exe))
 if mode=='full':
  out=work/'in'/'out'/'受注.csv'
  checks.append(('出力のファイルができた（本物のワーカーが書いた）',out.is_file() and out.read_text(encoding='utf-8-sig').splitlines()==['番号,品名','A1,ボルト','A2,ナット'],out))
  checks.append(('窓の記録に実行役の開始がある','RUNNER started' in dlog,'desktop.log の RUNNER'))
  log=(local/'logs'/'app.log').read_text(encoding='utf-8',errors='replace') if (local/'logs'/'app.log').exists() else ''
  checks.append(('実行の記録が残った（実行役が書いた）','COMMAND_QUEUE_END' in log and 'WORKER_END' in log,'app.log の COMMAND_QUEUE_END・WORKER_END'))
 if mode=='close':
  reason=json.loads(note.read_text(encoding='utf-8')).get('reason') if note.exists() else None
  checks.append(('常駐の理由が無い（× で終わってよい）',reason=='',repr(reason)))
  checks.append(('× で窓が終わる（終了コード 0）',code==0,f'{code}・{took:.1f}秒'))
  checks.append(('終わる前に後始末をした（実行役も止めた）','CLEANUP done still_running=false' in dlog and 'RUNNER_CLEANUP done still_running=false' in dlog,'desktop.log の CLEANUP'))
 return checks


def build_zip(exe,out,version=None,exe_tail=b''):
 """配る zip（Release の DataRelay_v（版）.zip と同じ形: DataRelay/ の下にアプリのフォルダー一式＋DataRelay.exe）を作業ツリーから作る。
 git archive は commit した物しか入らないので、手元の変更も入るよう ls-files（追跡している物＋まだ追跡していない物）から
 .gitattributes の export-ignore・release-ignore を外して詰める。version を渡すと navi_version.py の版を差し替える（次の版のふり）。
 exe_tail は exe の後ろに足す（中身の違う exe にする。後ろに足した物は読み込まれない）。"""
 names=[n for n in subprocess.run(['git','-C',str(ROOT),'ls-files','-co','--exclude-standard','-z'],capture_output=True,check=True).stdout.decode('utf-8').split('\0') if n and (ROOT/n).is_file()]
 sys.path.insert(0,str(ROOT/'.github'/'scripts'))
 import release
 ignore=release.ignored(names,'export-ignore','release-ignore')   # 外す物の決め方は release.py と同じ
 with zipfile.ZipFile(out,'w',zipfile.ZIP_DEFLATED) as z:
  for n in sorted(set(names)):
   if any(n==i or n.startswith(i+'/') for i in ignore):continue
   data=(ROOT/n).read_bytes()
   if version and n=='lib/navi_version.py':data=re.sub(rb"APP_VERSION='[^']*'",f"APP_VERSION='{version}'".encode(),data,count=1)
   z.writestr('DataRelay/'+n,data)
  for st in release.STUB_FILES:
   if 'DataRelay/'+st not in z.namelist():z.writestr('DataRelay/'+st,release.STUB_MARK+'\n')   # 旧い exe 向けの目印（release.py と同じ）
  info=zipfile.ZipInfo('DataRelay/DataRelay.exe',time.localtime()[:6]);info.external_attr=0o755<<16;info.compress_type=zipfile.ZIP_DEFLATED
  z.writestr(info,exe.read_bytes()+exe_tail)
 return out


def version_in(text):
 m=re.search(r"^APP_VERSION\s*=\s*['\"]([^'\"]+)",text,re.M)
 return m.group(1) if m else ''


class Place:
 """置き場を扱う係。exe の隣の datarelay-core（`answer`）へ、画面と同じ問い合わせを送る。"""

 def __init__(self,exe,share,work):
  self.base=work/'admin';self.cmd=[str(exe.with_name('datarelay-core'+exe.suffix)),'answer','--base',str(self.base)]
  # 置き場を指すだけの、写しではないアプリのフォルダー（版の記録と置き場の指し先だけを持つ）
  (self.base/'lib').mkdir(parents=True);shutil.copy2(ROOT/'lib'/'navi_version.py',self.base/'lib')
  (self.base/'config').mkdir();(self.base/'config'/'local.json').write_text(json.dumps({'update_dir':str(share)},ensure_ascii=False),encoding='utf-8')
  self.env=dict(os.environ,DATARELAY_RUNNER='rust',NAVI_LOCAL_ROOT=str(work/'admin-local'),NAVI_CONFIG_DIR=str(work/'admin-config'))

 @staticmethod
 def line(method,path,body):
  return json.dumps({'method':method,'path':path,'headers':{'Content-Type':'application/json'} if body else {},'body':json.dumps(body,ensure_ascii=False) if body else ''},ensure_ascii=False)+'\n'

 def ask(self,*asks):
  """(メソッド, 道筋, 本文) を順に送る。→ 答えの本文（JSON）の並び。"""
  r=subprocess.run(self.cmd,input=''.join(self.line(*a) for a in asks),env=self.env,capture_output=True,text=True,encoding='utf-8',timeout=300)
  if r.returncode:raise SystemExit(f'datarelay-core が失敗しました: {r.stderr[-2000:]}')
  return [json.loads(json.loads(x)['body']) for x in r.stdout.splitlines()]

 def publish(self,path,limit=300):
  """ZIP から版を置く。裏で進むので、同じプロセスへ進み具合を聞き、終わりしだい返す（組み立ての種類や混み具合で、かかる時間が大きく違う）。"""
  with subprocess.Popen(self.cmd,env=self.env,stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,text=True,encoding='utf-8') as p:
   def ask(*a):
    p.stdin.write(self.line(*a));p.stdin.flush();got=p.stdout.readline()
    return json.loads(json.loads(got)['body']) if got else {'state':'failed','result':{'ok':False,'error':'datarelay-core が途中で終わりました'}}
   first=ask('POST','/api/release/publish',{'path':str(path)});end=time.time()+limit
   if not first.get('ok'):return first
   while time.time()<end:
    now=ask('GET','/api/release/progress',None)
    if now.get('state') in ('done','failed'):return now.get('result') or {'ok':False,'error':now.get('error') or '置けませんでした'}
    time.sleep(0.5)
   p.kill();return {'ok':False,'error':f'{limit} 秒で置き終わりませんでした'}

 def set(self,version):return self.ask(('POST','/api/release/set',{'version':version}))[0]
 def status(self):return self.ask(('GET','/api/release/status',None))[0]


def expand(p):
 """%名前% を環境変数へ直す（写しに渡る道は、利用者のプロファイルの下だと %USERPROFILE%\\… の形になる）。"""
 return ntpath.expandvars(p) if os.name=='nt' else re.sub(r'%([^%]+)%',lambda m:os.environ.get(m[1],m[0]),p)


def run_release(exe,wrap,work):
 """配布の型。置き場に2つの版を置き、入口から写す → 次の版へそろえる → 前の版へ戻す。"""
 checks=[]
 work=work.resolve()                     # Windows の短い名前（RUNNER~1）を長い名前へ（画面が道を比べる）
 share=work/'share';share.mkdir()
 local=work/'local';root=work/'home'/'DataRelay'
 place=Place(exe,share,work)
 v1=version_in((ROOT/'lib'/'navi_version.py').read_text(encoding='utf-8'));v2=v1+'-st2'
 for v,tail in ((v1,b''),(v2,b'\0'*64)):
  out=place.publish(build_zip(exe,work/f'{v}.zip',None if v==v1 else v,tail))
  checks.append((f'版 {v} を置き場に置けた',out.get('ok'),out.get('error') or f"{out.get('files')}ファイル"))
  if not out.get('ok'):return checks                                   # 置けなければ、先は確かめようがない（理由は上に残る）
  if os.name!='nt':(share/'versions'/v/'DataRelay.exe').chmod(0o755)   # 本番は Windows だけなので、版を置く側は実行の印を扱わない
 dlog_path=local/'logs'/'desktop.log'

 def phase(name,launch,want,expect,note=None,mode='release'):
  result=work/f'result-{name}.json'
  start=dlog_path.stat().st_size if dlog_path.exists() else 0
  env=dict(os.environ,NAVI_LOCAL_ROOT=str(local),DATARELAY_INSTALL_ROOT=str(root),DATARELAY_SELFTEST=str(result),
           DATARELAY_SELFTEST_MODE=mode,NAVI_SECRET_FILE=str(local/'secrets'/'navigator.json'))
  for k in ('DATARELAY_PROGRAM','NAVI_CONFIG_DIR','NAVI_DATA_ROOT','DATARELAY_NO_BOOT','DATARELAY_UPDATE_FORCE'):env.pop(k,None)
  cmd=shlex.split(wrap)+[str(launch)] if wrap else [str(launch)]
  p=subprocess.Popen(cmd,env=env,cwd=str(launch.parent),stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
  try:code=p.wait(240)
  except subprocess.TimeoutExpired:p.kill();code='時間切れ'
  # 入口・開き直す前の窓はすぐ終わる。渡した先の窓（子ではない）が結果を書いて終わるのを待つ
  end=time.time()+240
  while not result.exists() and time.time()<end:time.sleep(0.5)
  time.sleep(2.5)
  r=json.loads(result.read_text(encoding='utf-8')) if result.exists() else {'ok':False,'checks':[],'error':'結果のファイルがありません'}
  for c in r.get('checks',[]):checks.append((f'[{name}] {c["name"]}',c['ok'],c['detail']))
  if r.get('error'):checks.append((f'[{name}] 自己診断',False,r['error']))
  checks.append((f'[{name}] 最初に起こした exe の終了コード 0',code==0,code))
  vf=root/'lib'/'navi_version.py'
  have=version_in(vf.read_text(encoding='utf-8')) if vf.exists() else '(写していない)'
  checks.append((f'[{name}] 写しの版は {want}',have==want,have))
  if name!='install':checks.append((f'[{name}] アプリ監視の exe は写しの DataRelay.exe（退いた先ではない）',f"exe={root/'DataRelay.exe'} " in ' '.join(c['detail']+' ' for c in r.get('checks',[])),root/'DataRelay.exe'))
  dlog=dlog_path.read_bytes()[start:].decode('utf-8',errors='replace') if dlog_path.exists() else ''   # start は字数ではなくバイト数（日本語の行があると字で切るとずれる）
  for label,needle in expect:checks.append((f'[{name}] {label}',needle in dlog,needle))
  if not r.get('ok'):
   for line in dlog.splitlines()[-12:]:checks.append((f'[{name}]   desktop.log',False,line[:300]))
  if note is not None:
   n=result.with_suffix('.note.json')
   got=json.loads(n.read_text(encoding='utf-8')).get('release_note') if n.exists() else None
   checks.append((f'[{name}] そろえたことを画面が知っている（アプリ監視・通知）',got==note,repr(got)))

 # 2.0.0: 置き場に既定の設定を置く（見本＝配る版から外した雛形の対象6件と RNE）。写したPCはここから手元を作る
 shutil.copytree(ROOT/'samples'/'defaults',share/'defaults')
 out=place.set(v1)
 checks.append((f'配る版を {v1} に決めた',out.get('ok') and not out.get('notes'),out.get('notes') or out.get('error') or ''))
 checks.append(('配る入口が置き場の直下にある',(share/'DataRelay.exe').is_file(),share/'DataRelay.exe'))
 phase('install',share/'DataRelay.exe',v1,[('入口から写しへ渡した','INSTALL 置き場から写しへ渡しました'),
                                           ('中身の無い所へ配る版を写した',f'RELEASE_APPLIED from= to={v1} exe_changed=false')],note='')
 seed=json.loads((root/'config'/'install.json').read_text(encoding='utf-8')) if (root/'config'/'install.json').exists() else {}
 # データの基準は、置き場が利用者のプロファイルの下なら %USERPROFILE%\… の形で渡る（BOX Drive は利用者ごとに場所が違う）。
 # 字のままではなく、展開して同じ場所かを比べる（Windows の CI で、字のまま比べて落ちた）
 same=lambda a,b:bool(a) and os.path.normcase(os.path.abspath(expand(a)))==os.path.normcase(os.path.abspath(str(b)))
 checks.append(('写しは入れた元を知っていて、共有のデータの基準は渡されない（config/install.json）',same(seed.get('from'),share) and not seed.get('data_root'),seed))
 # 2.3.0: データは共有のユーザーのフォルダー（<置き場>\users\<ログオン名>）。ログオン名が分からないときだけ写しの data
 name=place.ask(('GET','/api/users-root',None))[0].get('name') or ''
 mine=share/'users'/name if name else root/'data'
 checks.append(('設定のマスターは共有のユーザーのフォルダーに作られる（ログオン名が無ければ写しの data）',(mine/'Config'/'app_settings.sqlite3').is_file(),mine/'Config'))
 checks.append(('置き場（共有）の直下に設定のマスターを作らない',not any((share/d/'app_settings.sqlite3').exists() for d in ('Config','config')),share))
 rnes=sorted(p.name for p in (mine/'rne').glob('*.RNE'));want_rnes=sorted(p.name for p in (share/'defaults'/'rne').glob('*.RNE'))
 acked=bool((json.loads((mine/'data.json').read_text(encoding='utf-8')) if (mine/'data.json').exists() else {}).get('ack'))
 checks.append(('既定の RNE がユーザーのフォルダーに入った',rnes==want_rnes,mine/'rne'))
 checks.append(('ユーザーのフォルダーの印（data.json）が既定を見たことを持つ',acked,mine/'data.json'))
 if name:checks.append(('写しの data は作らない（新しいPCはユーザーのフォルダーから始める）',not (root/'data'/'data.json').exists(),root/'data'))

 place.set(v2)
 phase('update',root/'DataRelay.exe',v2,[('配る版へそろえた（exe も変わった）',f'RELEASE_APPLIED from={v1} to={v2} exe_changed=true'),
                                         ('新しい exe が、前の窓の終わりを待ってから開いた','AFTER_PREVIOUS waited=')],note=f'{v1} → {v2}')
 checks.append(('前の版は写しの控えに残る',(root/'.update'/f'{v1}.old'/'templates'/'index.html').is_file(),root/'.update'))
 checks.append(('exe も配る版の物になった',(root/'DataRelay.exe').read_bytes()==(share/'versions'/v2/'DataRelay.exe').read_bytes(),root/'DataRelay.exe'))

 place.set(v1)
 phase('rollback',root/'DataRelay.exe',v1,[('前の版へ戻した（配る版を選び直しただけ）',f'RELEASE_APPLIED from={v2} to={v1}')],note=f'{v2} → {v1}')
 # 画面の「開き直して新しい版にする」と同じ道（配る版は変えない。開き直した窓が確かめを流す）
 phase('restart',root/'DataRelay.exe',v1,[('画面から開き直しを頼まれ、後始末をしてから開き直した','QUIT source=ui-restart restart=true'),
                                         ('新しい自分を起こした','RESTART relaunched'),('開き直した窓が、前の窓の終わりを待った','AFTER_PREVIOUS waited=')],
       mode='release-restart')
 fleet=place.status().get('fleet') or []
 checks.append(('置き場の各PCの版に、このPCが配る版で載る',any(f['version']==v1 and not f['outdated'] for f in fleet),[(f['pc'],f['version']) for f in fleet]))
 return checks


def main():
 ap=argparse.ArgumentParser()
 ap.add_argument('exe');ap.add_argument('--wrap',default='');ap.add_argument('--modes',default='full,close,local,update,release')
 a=ap.parse_args();bad=0
 for mode in a.modes.split(','):
  with tempfile.TemporaryDirectory() as d:
   exe=Path(a.exe).resolve()
   checks=run_release(exe,a.wrap,Path(d)) if mode=='release' else run(exe,a.wrap,mode,Path(d))
  print(f'■ {mode}')
  for name,ok,detail in checks:
   print(f"  {'合格' if ok else '★不合格'} {name} | {str(detail)[:160]}")
   bad+=0 if ok else 1
 print('すべて合格' if not bad else f'不合格 {bad} 件')
 return 1 if bad else 0

if __name__=='__main__':sys.exit(main())
