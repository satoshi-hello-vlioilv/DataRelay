"""段 9a・9b: 突き合わせ試験の「Python の答え」を、写し取った固定の答えで置き換える共通の道具。

考え方（migration/PYTHON_REMOVAL.md の 11 節）:
- Python が居る PC で `DATARELAY_GOLDEN=record` を付けて試験ファイルを丸ごと流すと、Python 側の答え（試験が比べる形に直したあとの値）を
  `<置き場>/<試験ファイル名>.json.gz` へ書く。鍵は「頼み」（入力。一時フォルダーの名前は `<T>` に直す）の SHA-256。
- 普段は、写した答えがあれば Python を起こさずにそれと比べる。写しが無い・取り直すときは、これまでどおり生の Python を流す。
  段 9h から、Windows でも写しを使う（写しは Linux〈glibc〉の Python 3.12 の答えのまま。sin の最後の 1 ビット・errno の文言・パス区切りの OS の差は、
  tests/golden_cmp.py の比べ方で吸収する）。`DATARELAY_GOLDEN_USE=live` で生の Python に戻せる。
- 写しの置き場: M 言語（9a）は tests/parity/golden_m、ルート・ワーカー（9b）は tests/parity/expected。

使い方（試験の側）:
    py=golden.answer(__name__,'タグ',{頼みの JSON},t,lambda:{Python を流して、一時フォルダーを <T> に直した値})
    rs=golden.rt(Rust 側の値)      # 写した答えと同じ形（タプル→配列・bytes→印つきの文字）にそろえて比べる
`live` は写した答えを使うときは呼ばれない（Python を起こさない）。
"""
import atexit,base64,functools,gzip,hashlib,json,os,re,sys,time
from pathlib import Path

sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import golden_cmp  # noqa: E402

ROOT=Path(__file__).resolve().parent.parent
EXPECTED=ROOT/'tests'/'parity'/'expected'
RECORD=os.environ.get('DATARELAY_GOLDEN')=='record'
_STORES={}   # (置き場, 試験の名前) → {鍵: 答え}
_DIRTY=set()


# Rust の M が、まだ計算できない形（desktop/core/src/queryrun.rs の NOT_HERE）。2.229.0 までは答えずに Python へ回していた。いまは理由として返す
NOT_HERE='この形の式（または値）は、このアプリではまだ計算できません'
def beyond(x):return x['status']==0 or NOT_HERE in (x.get('body') or '')

NT=os.name=='nt'


def nt_path(mod,store=EXPECTED):
 """Windows の Python が答えた写しの置き場（OS_BOUND の試験だけ。<置き場>_nt/<試験ファイル名>.json.gz）。"""
 return Path(str(store)+'_nt')/f'{mod}.json.gz'


def is_nt_gold(mod,store=EXPECTED):
 """Windows で、OS に依る試験（OS_BOUND）の Windows の写しを使うか（写し取るときは、これから作る物も）。"""
 return NT and mod in OS_BOUND and (RECORD or nt_path(mod,store).exists())


def same_os(mod,store=EXPECTED):
 """この試験の写しは、いまの OS の Python の答えか（Linux の写しを Linux で・Windows の写しを Windows で）。"""
 return sys.platform.startswith('linux') or is_nt_gold(mod,store)


def path_of(mod,store=EXPECTED):
 """この OS で使う写し。"""
 return nt_path(mod,store) if is_nt_gold(mod,store) else Path(store)/f'{mod}.json.gz'


def recordings(*dirs):
 """写しのファイルの全部（Linux の写しと、OS に依る試験の Windows の写し）。"""
 return [p for d in dirs or ('expected','golden_m','materials') for x in (d,d+'_nt') for p in sorted((ROOT/'tests'/'parity'/x).glob('*.json.gz'))]


USE=os.environ.get('DATARELAY_GOLDEN_USE','')   # ''（既定）・'force'・'live'（段 9h）。下の use_gold


# 写し（Linux の答え）が、その OS でしか決まらない事情に依る試験。Linux 以外では写しを使わず、生の Python と比べる（Python を外すときは、別の守りが要る）
# 値が None なら試験ファイルまるごと、名前の集合ならその試験だけ。理由は、写しが Linux の振る舞いを写していて、Windows の答えが正しく違うため
# （PR #255 の Windows CI の実測）。
#  diagworker: 本物の DLL を読めるか（dll_bits が 64 と None）／ validate: DLL 候補の並び（Windows は x64 が先）
#  releasestatus: C:\\dl\\x.zip の名前取り（Rust は Windows で \\ 区切りを割る）／ config.test_functions: Rust がその OS の Python の strftime・basename をまねる
#  rne_key 系: 試験の SQL の見本が os.path.normcase（Windows は小文字）を通して作られ、鍵が OS で変わる（rnemaster・splittrial・runsplit・axisblock・rnelayout・navidiag・variantspreview・variantscount・inspectroutes）
OS_BOUND={'test_rust_diagworker':None,
 'test_rust_validate':frozenset({'test_rne_jobs','test_accdb_template_missing_and_no_login','test_login_states','test_join_jobs','test_text_jobs','test_dll_and_empty','test_column_limit_edge_and_other_base','test_query_jobs'}),
 'test_rust_releasestatus':frozenset({'test_status_full','test_variants','test_rel_root_follows_the_place_when_data_root_is_not_forced'}),
 'test_rust_config':frozenset({'test_functions'}),
 'test_rust_mfiles':None,   # ファイルの属性・リンク・作った時刻・時差は OS ごとの意味（Windows は隠し属性・作成時刻・リンクの作れるかが別）。Windows は生の Python と比べる
 'test_rust_jobrun':frozenset({'test_extra_formats_failure'}),   # 公開先をフォルダーにして断つ動き（OS の答えが違う）
 'test_rust_exit':frozenset({'test_dir_save'}),   # 配る入口のショートカットを作れるか（shortcut.available が Windows では True）
 'test_rust_usersroot':None,   # ホームの場所の示し方（%USERPROFILE%）・届くかの確かめ方が OS で違う
 'test_rust_naviscan':None,   # 候補の並び（Windows は x64 が先）・VC ランタイムの有無・根の無い道の扱い
 'test_rust_releasedir':frozenset({'test_dry'}),   # `a\\..` のように無いフォルダーを経由する道を、Windows は解けない（reachable が False）
 **{m:None for m in ('test_rust_inspectroutes','test_rust_rnemaster','test_rust_splittrial','test_rust_runsplit','test_rust_axisblock','test_rust_variantscount','test_rust_rnelayout','test_rust_navidiag','test_rust_variantspreview')},
 # 場所の書き方が答え・頼みの鍵に入る（`\\` と `/`・ドライブ名・一時フォルダーの長さ・根の無い道の扱い）。Windows の写しを録るまで、Windows は生の Python と比べる
 # （PR #265 の Windows CI の実測: 写しでは 17 本が食い違い、同じ試験が生の Python とは一致した）
 **{m:None for m in ('test_rust_diag','test_rust_inspecttask','test_rust_join','test_rust_login','test_rust_mfolder','test_rust_splitbatch','test_rust_text','test_rust_viewer',
                     'test_rust_navistatus_route','test_rust_runner','test_rust_localrun','test_rust_mpreview','test_rust_mpostpreview')}}


def use_gold(mod,store=EXPECTED,force=False):
 """写した答えで比べるか（段 9h から OS を問わない）。
 - 既定・`DATARELAY_GOLDEN_USE=force`: 写しがあれば、Linux でも Windows でも写しを使う（`force` は CI が「写しの道」を名指しで流すための印で、既定と同じ）。
 - `DATARELAY_GOLDEN_USE=live`: 写しがあっても使わず、生の Python と比べる（移行の間、Windows で写しと生の Python が一致することを CI で確かめる並走用）。
 - 写し取るとき（RECORD）・写しが無い試験は、生の Python。
 Linux 以外では、浮動小数の最後の桁・errno の文言・パス区切りが写し（Linux）と違いうるので、写しを使った試験の assertEqual は
 tests/golden_cmp.py の「許し付きの比べ方」になる（Linux は厳密）。"""
 if RECORD:golden_cmp.mark_gold()   # 写し取る値は記号を経て区切りが混ざるので、写しを使うときと同じ比べ方にする
 if RECORD or USE=='live' or not path_of(mod,store).exists():return False
 if mod in OS_BOUND and not force and not same_os(mod,store):
  only=OS_BOUND[mod]
  if only is None or golden_cmp.current_test() in only:return False
 golden_cmp.mark_gold()   # この試験は写しを使う（Linux 以外では、以後の assertEqual が許し付きになる）
 return True


def load(mod,store=EXPECTED):
 k=(str(store),mod);g=_STORES.get(k)
 if g is None:
  g={}
  if not RECORD:
   p=path_of(mod,store)
   if p.exists():g=json.loads(gzip.decompress(p.read_bytes()).decode('utf-8'))
  _STORES[k]=g
 return g


def flush():
 for (store,mod),g in _STORES.items():
  if g and (store,mod) in _DIRTY:
   p=path_of(mod,store);p.parent.mkdir(parents=True,exist_ok=True)
   p.write_bytes(gzip.compress(json.dumps(g,ensure_ascii=False,sort_keys=True,separators=(',',':')).encode('utf-8'),9,mtime=0))


golden_cmp.install_if_needed()

if RECORD:
 assert sys.platform.startswith('linux') or NT,'写した答えは Linux で取る（OS に依る試験だけ、Windows でも取る）'
 atexit.register(flush)


# 段 9i: 試験が作ったファイルの時刻（作った・変えた・読んだ時刻。ctime・atime は決められず、流すたびに変わる）は、写しに「いま」の印で残す。
# 決めた時計（FIXED_NOW。写した日の前日）や、試験が決めた古い日付とは、窓が狭い（既定 60 分）ので混ざらない。
_STAMP=re.compile(r'(\d{4})[-/](\d{2})[-/](\d{2})[ T](\d{1,2}):(\d{2}):(\d{2})')   # 時は 1 桁もある（M の日時の字は `2026/12/20 0:10:02`）


def calm_now(v,now=None,minutes=60):
 """答え v の中の、「いま」の前後 minutes 分以内の日時の字（2026/12/19 23:34:05・2026-12-19T23:34:05 の形）を '<今>' に直した写し。
 now: 比べる時刻（現地の時刻。省くとこのプロセスの現地時刻。TZ を変えて流した答えには、その時差で見た「いま」を渡す）。"""
 import datetime as dt
 now=now or dt.datetime.now()
 def sub(m):
  try:t=dt.datetime(*(int(x) for x in m.groups()))
  except ValueError:return m.group(0)
  return '<今>' if abs((now-t).total_seconds())<=minutes*60 else m.group(0)
 return json.loads(_STAMP.sub(sub,json.dumps(v,ensure_ascii=False)))


def tree_state(root,mtime=True,skip=(),zipmode=False):
 """試験が一時フォルダー root の下に作った入力の木の控え（頼みの鍵に入れる。Python の答えが、置いたファイルで変わる試験用）。
 相対の名前（大小文字を区別して部品で並べる）と、フォルダー・ファイル〈大きさ・更新時刻・中身の SHA-256〉・リンク〈先の名前。root は <T> に直す〉。
 作った時刻・読んだ時刻は決められないので入れない（フォルダーの時刻も入れない）。
zipmode: True なら、zip（xlsx など）の中身の控えを、要素ごとの〈名前・圧縮の種類・フラグ・extra・中身の SHA-256〉で取る。要素の時刻と docProps（作成日時）は入れない
 （openpyxl・xlsxwriter・zipfile が「いま」を書くので、同じブックでも流すたびにバイトが変わる）。zip として読めない物は、そのままのバイト列の控え。
 mtime: False なら、ファイルの更新時刻も入れない（試験が「いま」に書いた物で、答えに更新時刻が効かないとき）。'age' なら、いまから何日前か（四捨五入）だけ入れる（「N 日前の控え」を置く試験。流す日が変わっても鍵が変わらない）。skip: 数えない最上位の名前。"""
 root=Path(root);out=[]
 for p in sorted(root.rglob('*'),key=lambda q:q.relative_to(root).parts):
  rel=p.relative_to(root).as_posix()
  if p.relative_to(root).parts[0] in skip:continue
  if p.is_symlink():out.append([rel,'link',tok(os.readlink(p),root)])
  elif p.is_dir():out.append([rel,'dir'])
  elif p.is_file():
   st=p.stat();b=p.read_bytes()
   if zipmode:
    zs=_zip_state(p)
    if zs is not None:out.append([rel,'zip',zs]);continue
   out.append([rel,'file',st.st_size]+([st.st_mtime_ns] if mtime is True else [round((time.time()-st.st_mtime)/86400)] if mtime=='age' else [])+[text_sha(tok(b.decode('utf-8'),root)) if _is_utf8(b) else bytes_sha(b)])   # 中身の控えは、改行・パス区切りの OS の差を許す形（text_sha・bytes_sha）
 return out


def _xml_eol(name,b):
 """XML の部品の改行を LF にそろえる（鍵用）。openpyxl は、Windows ではセルの中の改行を CRLF で書く（実測: PR #260 の Windows CI。手元で CRLF に直した控えが CI と一致）。
 XML の読み手はどちらも LF として読むので、答えは変わらない。"""
 return b.replace(b'\r\n',b'\n') if name.endswith(('.xml','.rels')) else b


def _zip_state(p):
 """zip の要素ごとの控え（時刻・docProps を除く）。zip として読めない物は None。"""
 import zipfile
 try:
  with zipfile.ZipFile(p) as z:
   return [[i.filename,i.compress_type,i.flag_bits,i.extra.hex(),i.comment.hex(),hashlib.sha256(_xml_eol(i.filename,z.read(i))).hexdigest() if not i.filename.startswith('docProps/') else ''] for i in z.infolist()]
 except Exception:return None


def _is_utf8(b):
 try:b.decode('utf-8');return True
 except UnicodeDecodeError:return False


def key_of(*parts):return hashlib.sha256(json.dumps(parts,ensure_ascii=False,sort_keys=True,default=str).encode('utf-8')).hexdigest()


# 段 9g: 写しを使う道（Linux）と、写し取る道では、「いま」を決めた日時にする（答えに今日が入る試験が、写した日と違う日に赤くならないように）。
# Windows と、写しの無い試験（生の Python）は、本物の今日のまま。写した日の答えと同じ日にするので、写しの中身は変わらない。
FIXED_NOW='2026-12-18T12:00:00'
FIXED_DAY='2026-12-18'
FIXEDNOW_DIR=ROOT/'tests'/'fixednow'


def now_on(mod,store=EXPECTED):
 """この試験の「いま」を決めた日時にするか（写しを使う Linux の道か、写し取る道）。"""
 return RECORD or use_gold(mod.split('.')[-1],store)


def now_env(mod,store=EXPECTED):
 """Rust 側（datarelay-core の answer・--navi-worker など）へ渡す環境の足し分。決める道でなければ空。"""
 return {'DATARELAY_FIXED_NOW':FIXED_NOW} if now_on(mod,store) else {}


def py_env(mod,store=EXPECTED,patch_clock=True):
 """Python 側（写し取るとき流す Python）へ渡す環境の足し分。時計の固定と、文字列の hash の種（集合の並びが流すたびに変わらないように）は、写し取るときだけ（写しを使うときは Python を起こさない）。
 patch_clock: False なら、datetime の差し替え（tests/fixednow）は渡さず、日時の値 DATARELAY_FIXED_NOW だけ渡す（Python の例外の文に型の名前〈datetime.date〉が入る試験が、差し替えで名前が変わらないように。M 言語の試験は自分で時計を決める）。"""
 if not (RECORD and now_on(mod,store)):return {}
 out={'DATARELAY_FIXED_NOW':FIXED_NOW,'PYTHONHASHSEED':'0'}
 if patch_clock:
  old=os.environ.get('PYTHONPATH')
  out['PYTHONPATH']=str(FIXEDNOW_DIR)+(os.pathsep+old if old else '')
 return out


def app_version():
  """このアプリの版（lib/navi_version.py の APP_VERSION）。答えに版が入る試験（置き場・既定・知らせ）の写しが、版を上げるたびに古くならないよう、<V> に直す（段 9f）。"""
  import re
  m=re.search(r"APP_VERSION='([^']+)'",(ROOT/'lib'/'navi_version.py').read_text(encoding='utf-8'))
  return m.group(1) if m else ''


def env_roots():
 """環境に依る置き場（この作業フォルダーと、その親）。この OS の書き方のまま（Linux は / 区切り、Windows は \\ 区切りの D:\\a\\… のような形）。"""
 return [('R',str(ROOT)),('P',str(ROOT.parent))]


def _env_pairs(roots=None):
 """環境に依る置き場の、JSON にしたときの書き方と記号。写しや鍵に絶対パス（別の PC・別の作業フォルダーで割れる物）を残さないため、記号に直す。
 書き方は 3 通り（OS が違っても、答えが他の OS の書き方に直す物があるため）: そのままの形（<R>）・\\ 区切りの形（<Rw>。JSON の中で \\ が 2 つ）・
 本文の入れ子で \\ が 4 つに見える形（<Rw2>）・/ 区切りの形（<Rf>）。同じ文字になる形は 1 つだけ使う。長い方（作業フォルダー）が先。
 roots: [(名前, 置き場の文字)]。省くとこの作業フォルダーとその親（試験が固定の見本の文字で確かめるときに渡す）。"""
 out=[];seen=set()
 for mark,r in (roots if roots is not None else env_roots()):
  w=r.replace('/','\\')
  for m,form in ((f'<{mark}>',r),(f'<{mark}w>',w.replace('\\','\\\\')),(f'<{mark}w2>',w.replace('\\','\\\\\\\\')),(f'<{mark}f>',r.replace('\\','/'))):
   if form and form not in seen:seen.add(form);out.append((m,form))
 if roots is None and app_version():out.append(('<V>',app_version()))   # 版（既定の見張りの対象のときだけ）
 return sorted(out,key=lambda x:-len(x[1]))


def _jesc(x):return json.dumps(str(x),ensure_ascii=False)[1:-1]


def _root_forms(r):
 """一時フォルダー r の書き方。r・実体の名前（Windows の短い名前 RUNNER~1 と長い名前）・それぞれ \\ の二重・四重・/ の形。"""
 out=[]
 for base in dict.fromkeys(spellings(r) if NT else (str(r),os.path.realpath(str(r)))):   # Windows は、ホームを略した形（%USERPROFILE%\\…）も
  for form in [base]+[base.replace('\\','\\'*n) for n in (2,4,8,16)]+[base.replace('\\','/')]:   # 入れ子 1 段ごとに \ は 2 倍になる（本文の中の本文は 8 重・16 重）
   # 入れ子の JSON（本文・ファイルの中身）の中では \\ が 2 重・4 重になる（実測: Windows の CI で、ファイルの中身や本文の中の置き場が <T> に直らなかった）
   if form and form not in out:out.append(form)
 return sorted(out,key=lambda x:-len(x))


def tok(v,*roots,env=None):
 """頼み・答えの中の一時フォルダーの名前を <T>、この作業フォルダーを <R>、その親を <P> に直す（鍵や写しが、場所で変わらないように）。文字・辞書・並びを渡せる。"""
 s=json.dumps(v,ensure_ascii=False,sort_keys=True,default=str)
 for r in roots:
  for form in _root_forms(r):
   s=re.sub(re.escape(form),'<T>',s,flags=re.I) if NT else s.replace(form,'<T>')   # Windows は大小文字を区別しない
 if NT and (h:=os.environ.get('COMPUTERNAME')):s=re.sub(re.escape(h),'vm',s,flags=re.I)   # Windows の CI は PC の名前が毎回変わる
 for mark,form in _env_pairs(env):
  s=re.sub(re.escape(form),mark,s,flags=re.I) if NT else s.replace(form,mark)
 return json.loads(s)


# ---- Windows の写しの、置き場の書き方（段 8）----
# Windows では、同じ置き場が答えの中にいろいろな書き方で出る: そのまま・全部小文字（os.path.normcase を通した RNE の鍵）・`%USERPROFILE%\\…` の略・
# / 区切り・入れ子の JSON の中で \\ が 2 倍・4 倍。どれも <T> に直すと、戻すときに元の書き方が分からず、設定の写しの RNE の鍵が合わなくなる
# （実測: 写しで流すと「覚えが無い」答えになった）。写しへ入れる値では、書き方を記号に残す: <T~番号・大小・区切り>
#   番号: spellings の何番目の道か ／ 大小: N＝そのまま・L＝小文字 ／ 区切り: JSON の字での \\ の数か /
_SPELL=re.compile(r'<([TRP])~(\d)([NL])(\d+|/)>')


def spellings(r,real=None,home=None):
 """置き場 r の道の書き方の並び（番号は写しに残るので、並びを変えない）: そのまま・実体の名前（Windows の短い名前と長い名前）・ホームを略した形・試験の印 <HOME> の形。"""
 r=str(r);real=real if real is not None else os.path.realpath(r);home=(home if home is not None else os.environ.get('USERPROFILE') or os.path.expanduser('~')).rstrip('\\/')
 short=lambda m:next((m+x[len(home):] for x in (r,real) if home and x.lower().startswith(home.lower()) and x[len(home):][:1] in ('\\','/')),r)
 return [r,real,short('%USERPROFILE%'),short('<HOME>')]


def spell_tok(s,roots):
 """JSON の字 s の中の置き場を、書き方つきの記号に直す。roots: [(名前, spellings の並び)]。区切りが混ざった道など、決まった書き方でない物は残す（あとで tok が直す）。"""
 for mark,forms in sorted(roots,key=lambda x:-len(x[1][0])):
  for i,form in enumerate(forms):
   parts=[re.escape(json.dumps(x,ensure_ascii=False)[1:-1]) for x in re.split(r'[\\/]',form)]
   if len(parts)<2 or not parts[0]:continue   # 区切りの無い物・/ で始まる物（Linux の道）は、ここでは扱わない
   plain=re.sub(r'[\\/]','/',form)
   def sub(m):
    x=re.sub(r'\\+','/',m.group(0));k='N' if x==plain else 'L' if x==plain.lower() else ''
    return f'<{mark}~{i}{k}{"/" if m.group(1)=="/" else len(m.group(1))}>' if k else m.group(0)
   s=re.sub(parts[0]+r'(\\+|/)'+r'\1'.join(parts[1:]),sub,s,flags=re.I)
 return s


def spell_back(s,roots):
 """spell_tok で直した記号を、いまの置き場の、同じ書き方に戻す。"""
 by=dict(roots)
 def sub(m):
  mark,i,k,sep=m.groups();form=json.dumps(re.sub(r'[\\/]','/',by[mark][int(i)]),ensure_ascii=False)[1:-1]
  return (form.lower() if k=='L' else form).replace('/','/' if sep=='/' else '\\'*int(sep))
 return _SPELL.sub(lambda m:sub(m) if m.group(1) in by else m.group(0),s)


def _spell_roots(t):return ([('T',spellings(t))] if t is not None else [])+[(m,spellings(r)) for m,r in env_roots()]


def key_sources(sources,*roots):
 """M の式の並びを鍵用に直す。tok に加えて、<T> の後ろの場所の区切りを / にそろえる（Windows の式は <T>\\b1.xlsx、写しを録った Linux は <T>/b1.xlsx。式そのものは変えない）。"""
 return [re.sub(r'<T>[^"]*',lambda m:m.group().replace('\\','/'),s) for s in tok(sources,*roots)]


def untok(v,t,env=None):
 """<T> を、いまの一時フォルダー t に、<R>・<P> を、いまの作業フォルダーとその親に戻す（写すとき tok で直した物）。t が None なら <T> はそのまま。"""
 s=json.dumps(v,ensure_ascii=False,sort_keys=True)
 if NT and '~' in s:s=spell_back(s,_spell_roots(t))
 # Windows の書き方（\\ 区切り）を差し込むと、写しの中の入れ子の JSON（本文など）で \\ の数が合わず壊れる（実測: Invalid \\escape）。/ 区切りの形で戻す
 # （Windows もこの形を受け付ける。Rust の答えの \\ 区切りとの違いは、比べ方〈golden_cmp〉が区切りの違いとして吸収する）
 if t is not None:s=s.replace('<T>',_jesc(str(t).replace('\\','/')))
 for mark,form in _env_pairs(env):s=s.replace(mark,form if mark.endswith(('w>','w2>')) else _jesc(form.replace('\\','/')))   # w の形は JSON の書き方のまま。ほかは、\ を含む Windows の書き方でも JSON を壊さないよう直す（実測: Windows で Invalid \escape）
 return json.loads(s)


def fs_state(t,skip=()):
  """一時フォルダー t の下のファイルの中身の控え（相対の名前と中身の SHA-256）。頼みの鍵に入れる（Python の答えが、置いたファイルの中身で変わる試験用）。
  skip: 数えない最上位の名前（作り物の DLL や、Python 自身が書き足していく置き場）。"""
  out=[]
  for p in sorted(Path(t).rglob('*'),key=lambda q:q.relative_to(t).parts):   # 並べ方は大小文字を区別する（Windows の Path は区別しないので、Linux の写しと同じ順に、部品で並べる）
   rel=p.relative_to(t)
   if p.is_file() and rel.parts[0] not in skip:out.append([rel.as_posix(),bytes_sha(p.read_bytes())])
  return out


def file_sha(p):
  """ファイルの中身の控え（SHA-256 の先頭 16 字。無ければ空）。頼みの鍵に入れる（Python の答えが、読ませるファイルの中身で変わる試験用）。
  SQLite のファイルは、ファイルの形（SQLite の版が頭に入る）ではなく、表の定義と行の中身（型つき）の控え（Python の版・OS が変わっても鍵が変わらない）。"""
  p=Path(p)
  if not p.is_file():return ''
  if p.suffix.lower() in ('.sqlite3','.sqlite','.db'):
   import contextlib,sqlite3
   try:
    with contextlib.closing(sqlite3.connect(str(p))) as c:
     parts=[]
     for typ,name,sql in c.execute("SELECT type,name,sql FROM sqlite_master ORDER BY name").fetchall():
      parts.append([typ,name,sql])
      if typ=='table':parts.append([[type(v).__name__,v.hex() if isinstance(v,bytes) else v] for r in c.execute('SELECT * FROM "'+name.replace('"','""')+'" ORDER BY rowid') for v in r])
     return hashlib.sha256(json.dumps(parts,ensure_ascii=False,default=str).encode('utf-8')).hexdigest()[:16]
   except sqlite3.Error:pass
  return bytes_sha(p.read_bytes())


@functools.lru_cache(maxsize=None)
def _built_dlls():
  """組み立てた偽の DLL（desktop/fakenavi）の中身の控え。中身は組み立てる場所・コンパイラーで変わるので、鍵には値でなく印を入れる。"""
  names=('libfakenavi.so','fakenavi.dll')
  return {hashlib.sha256(p.read_bytes()).hexdigest()[:16] for k in ('debug','release') for n in names for p in [ROOT/'desktop'/'target'/k/n] if p.is_file()}


def bytes_sha(raw):
  """中身の控え（SHA-256 の先頭 16 字）。Linux 以外では、改行を \\n にそろえた控えも持つ（_Sha）。組み立てた偽の DLL は、値でなく印にする。"""
  h=hashlib.sha256(raw).hexdigest()[:16]
  if h in _built_dlls():return '<fakenavi>'
  return h if sys.platform.startswith('linux') else _Sha(h,[hashlib.sha256(raw).hexdigest()[:16],hashlib.sha256(raw.replace(b'\r\n',b'\n')).hexdigest()[:16]])


def text_sha(text):
  """文字の中身の控え。Linux 以外では、記号のあとのパス区切りをそろえた控えと、そのうえで改行も \\n にそろえた控えも持つ（_Sha。Linux の写しの鍵と合わせるため）。"""
  def h(s):return hashlib.sha256(s.encode('utf-8')).hexdigest()[:16]
  if sys.platform.startswith('linux'):return h(text)
  return _Sha(h(text),[h(_canon_tails(text)),h(_canon_tails(text.replace('\r\n','\n')))])


def inherited_env(k,v):
  """この環境変数は、試験が決めた物でなく、この PC がもともと持っている物か（Linux 以外だけ。Windows は COMPUTERNAME・USERNAME などを持っていて、Linux の写しの鍵に無い）。"""
  return not sys.platform.startswith('linux') and BASE_ENV.get(k)==v


BASE_ENV=dict(os.environ)


class _Sha(str):
  """Linux 以外で取る中身の控え。str としては、そのままの中身の控え。alt は、改行の \\r\\n を \\n にそろえた中身の控え
  （Windows で write_text が改行を \\r\\n にして書く試験の材料が、Linux の写しの鍵と合うように。写しの鍵が見つからないときだけ answer が使う）。"""
  def __new__(cls,v,alts):
   o=super().__new__(cls,v);o.alts=alts;return o


def _alt_leaves(v):
  """_Sha の葉の通し番号のうち、控えが別の物を持つ（改行などで変わりうる）葉の番号。"""
  out=[];c=[0]
  def go(x):
   if isinstance(x,_Sha):
    if len({str(a) for a in x.alts}|{str(x)})>1:out.append(c[0])
    c[0]+=1
   elif isinstance(x,dict):
    for y in x.values():go(y)
   elif isinstance(x,(list,tuple)):
    for y in x:go(y)
  go(v);return out


def _alt_sha(v,pick):
  """_Sha の葉を、pick（葉の通し番号 → 使う控えの番号）に従って別の控えに替える（番号は葉の並びの順）。"""
  it=iter(range(10**6))
  def go(x):
   if isinstance(x,_Sha):
    n=next(it);return str(x.alts[min(pick(n),len(x.alts)-1)])
   if isinstance(x,dict):return {k:go(y) for k,y in x.items()}
   if isinstance(x,(list,tuple)):return [go(y) for y in x]
   return x
  return go(v)


_TAIL=re.compile(r'(<(?:T|R|P|V|Rw|Rw2|Rf)>)([^<\n"]*)')


def _canon_tails(v):
  """<T>・<R> などの記号に続くパスの区切り（\\・\\\\）を / にそろえる（Windows の頼みが、Linux で取った写しの鍵と合うように。鍵が見つからないときだけ使う）。"""
  if isinstance(v,str):return _TAIL.sub(lambda m:m.group(1)+re.sub(r'\\+(?=[^\\])','/',m.group(2)),v)
  if isinstance(v,dict):return {_canon_tails(k):_canon_tails(x) for k,x in v.items()}
  if isinstance(v,(list,tuple)):return [_canon_tails(x) for x in v]
  return v


def _enc(v):
 if isinstance(v,bytes):return {'__bytes__':base64.b64encode(v).decode('ascii')}
 if isinstance(v,dict):return {k:_enc(x) for k,x in v.items()}
 if isinstance(v,(list,tuple)):return [_enc(x) for x in v]
 return v


def _dec(v):
 if isinstance(v,dict):
  if set(v)=={'__bytes__'}:return base64.b64decode(v['__bytes__'])
  return {k:_dec(x) for k,x in v.items()}
 if isinstance(v,list):return [_dec(x) for x in v]
 return v


def rt(v):
 """写した答えと同じ形にそろえる（タプルは配列に、bytes は印つきの文字を通して bytes に）。Rust 側の値を比べる前に通す。"""
 return _dec(json.loads(json.dumps(_enc(v),ensure_ascii=False)))


def answer(mod,tag,case,t,live,store=EXPECTED,salt='',dirs=False,restore=True,force=False):
 """Python 側の答え。写した答えが使えるときはそれを返し、そうでなければ live() を流して返す（取り直すときは写しへ入れる）。
 case: 頼み（Python の答えを決める入力の全部。一時フォルダー t の名前は直る）。salt: 流す Python の台本の文字（変えれば鍵が変わる）。
 restore: 写した答えの中の <T> を、いまの一時フォルダーに戻す（既定）。試験が自分で <T> に直した値を写すときは False（そのまま返す）。
 dirs: True なら、Python が一時フォルダーの下に作ったフォルダーの一覧も写し、写した答えを使うときは、その空のフォルダーを作り直す
 （Rust の答えが、先に流した Python の残したフォルダーの有る無しで変わる試験用。中のファイルまでは写さない）。"""
 mod=mod.split('.')[-1]
 troots=[t] if t is not None else []
 sh=hashlib.sha256(salt.encode('utf-8')).hexdigest() if salt else ''
 case_t=tok(case,*troots);key=key_of(tag,case_t,sh)
 if use_gold(mod,store,force):
  g=load(mod,store)
  if key not in g:
   # 写しは Linux の頼みで引いた鍵。Windows の頼みは、改行（\\r\\n）の中身の控えと、パスの区切りが違いうるので、そろえた形でも引く（どれも見つからなければ下で落ちる）
   alts=[_canon_tails(case_t)]
   # 控え（改行の違いなど）を葉ごとに選び直す。Python が書く CSV は Linux でも \r\n で、write_text の物だけが Windows で \r\n になる（葉ごとに別）
   dl=_alt_leaves(case);nl=len(dl)
   masks=[(1<<nl)-1,0]+[m for m in range(1<<nl) if m not in ((1<<nl)-1,0)] if nl<=8 else [(1<<nl)-1,0]
   for m in masks:
    a=tok(_alt_sha(case,lambda n,m=m:(m>>dl.index(n))&1 if n in dl else 0),*troots);alts+=[a,_canon_tails(a)]
   for alt in alts:
    k2=key_of(tag,alt,sh)
    if k2 in g:key=k2;break
  if key not in g:
   raise AssertionError(f'写し取った Python の答えがありません（{mod}・{tag}）。Python 3.12 が居る PC で DATARELAY_GOLDEN=record を付けて、その試験ファイルを丸ごと流して作り直してください')
  e=g[key]
  if dirs:
   for d in e['dirs']:(Path(t)/d).mkdir(parents=True,exist_ok=True)
   e=e['v']
  return _dec(untok(e,t if restore else None))
 v=rt(live())
 if RECORD:
  assert not NT or mod in OS_BOUND,f'{mod} の写しは Linux で取る（Windows で取るのは OS_BOUND の試験だけ）'
  e=_enc(v)
  if NT and restore:e=json.loads(spell_tok(json.dumps(e,ensure_ascii=False),_spell_roots(t)))   # Windows は、置き場の書き方を記号に残す
  e=tok(e,*([t] if t is not None else []))
  if key in load(mod,store) and load(mod,store)[key]!=e and not dirs:
   raise AssertionError(f'同じ頼みで Python の答えが違います（{mod}・{tag}）。答えを決める入力が、頼み（case）に入っていません')
  if dirs:e={'v':e,'dirs':sorted(p.relative_to(t).as_posix() for p in Path(t).rglob('*') if p.is_dir())}
  load(mod,store)[key]=e;_DIRTY.add((str(store),mod))
 return v
