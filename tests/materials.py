"""段 9f: 突き合わせ試験の「材料」（設定の写し〈SQLite〉）を、Python を起こさずに用意する共通の道具。

考え方（migration/PYTHON_REMOVAL.md の 11.7・11.9）:
- これまで ② の試験は、小さな Python（`MAKE`: app.init_settings_db → app._save_local → 追加の INSERT → app.flush_local_to_master）を 1 回起こして、
  Rust が読む設定の写し（手元 `<local>/cache/app_settings.sqlite3` と共有のマスター `<data>/Config/app_settings.sqlite3`）を作っていた。
- 材料は **ファイルでなく中身の控え**（表の定義＋型つきの行＋ sqlite_sequence ＋ user_version。JSON）として `tests/parity/materials/<試験ファイル名>.json.gz` に残す。
  置くときは標準の sqlite3 だけで組み立てる（SQLite のファイルのバイトは Python・SQLite の版で変わるので、ファイルは置かない）。
  鍵は `golden.answer` と同じ（頼み〈cfg・sql〉の SHA-256。一時フォルダーの名前は <T>・この作業フォルダーは <R>・その親は <P>）。
- 取り直し（`DATARELAY_GOLDEN=record`・Python 3.12・Linux）は、時刻（app.datetime）を固定し、id（uuid.uuid4）を番号つきの固定値にして作る。
  2 回続けて同じバイトになる。
- 試験の側は、`self.py(MAKE,…)`・`self.py(ASK,…)` を呼ぶだけでよい。クラスに `gold_py=True` を付けると、
  `tests/test_rust_save.py` の `py` が `gold_py` を通り、Linux で写しがあれば Python を起こさずに材料を置き、Python の答えと、Python が動いたあとの設定の写しも
  写しから置く（試験は、動いたあとの写しを読む `dump(...)` をそのまま使える）。写しが無い・Windows・記録のときは、これまでどおり生の Python を流す。
- Python が置き場に設定の写し・記録（app.log）以外のファイルを足す呼び出しは、そのままでは写せない（記録のとき、足されたら止める）。
  クラスに次を付けると写せる（段 9l）。どれも、付けなければこれまでと同じ。
  ・`gold_files`: この頭の場所（相対。例 `('local/logs/',)`）に Python が足した・変えた・消したファイルも写し、写しを使うときは同じに置く。
  ・`gold_drop`: この頭の場所は写さず、鍵にも入れない（名前が一時フォルダーの道から決まる、手元の写しの置き場。名前の決まりは `check_copies` で確かめる）。
  ・`gold_calm_file(rel,text)`: 写すファイルの、流すたびに変わる値（時刻・pid）を直す（写すとき・鍵を作るときの両方）。
  ・`gold_stdin(stdin)`: 鍵に入れる頼みの形（頼みの中の zip の時刻など、流すたびに変わる物を中身に直す）。
  ・`gold_now`: 取り直すときの Python の「いま」を固定する（台本が自分で時刻を決めていない試験。`tests/test_rust_save.py` の `py_live`）。Rust の側へは `golden.now_env` を渡す。
"""
import base64,contextlib,hashlib,io,json,os,re,sqlite3,sys,tempfile,types,zipfile
from pathlib import Path

sys.path.insert(0,str(Path(__file__).resolve().parent))
import golden  # noqa: E402

ROOT=golden.ROOT
MATERIALS=ROOT/'tests'/'parity'/'materials'
FIXED_NOW='2026-11-01T00:00:00'

# 取り直しのとき、Python に先に流す前置き: id（uuid4）を番号つきの固定値にする（流すたびに変わらない）
UUID_PRELUDE="""
import uuid as _u,itertools as _it
_n=_it.count(%d)
_u.uuid4=lambda:_u.UUID(int=next(_n)|(4<<76)|(2<<62))
"""
# MAKE の時刻の固定（app.datetime を差し替える。app の取り込みの直後）
NOW_PRELUDE=f"""
from datetime import datetime as _dt0
class _Fixed(_dt0):
 @classmethod
 def now(cls,tz=None):return _dt0.fromisoformat('{FIXED_NOW}')
app.datetime=_Fixed
"""

_SKIP_SUFFIX=('.sqlite3','-wal','-shm','-journal','app_settings.master.txt','app.log')


FIXED_NS=1767225600*10**9+250000000   # 2026-01-01 の決まった時刻（試験が置くファイルの更新時刻。控え・鍵が流すたびに変わらないように）


def settime(p):
 """試験が置いたファイルの更新・参照時刻を決めた値にする（RNE の指紋〈更新時刻〉が、設定の写しの材料や鍵に入るため）。"""
 os.utime(p,ns=(FIXED_NS,FIXED_NS))


def frozen(code,is_make,seed=''):
 """取り直しのときに流す台本（流すたびに変わる id・時刻を固定する前置きつき）。
 id の番号の始まりは、呼び出しごとに違う値（台本・入力から決める）にする。先に作った写しの id と、あとの呼び出しが新しく振る id がぶつからないように。"""
 start=(int(hashlib.sha256(seed.encode('utf-8')).hexdigest()[:10],16)<<8)+1
 pre=UUID_PRELUDE%start
 if is_make:return pre+code.replace('import app\n','import app\n'+NOW_PRELUDE,1)
 return pre+code


def settle(top,skip=lambda p:False):
 """試験が作ったフォルダーの中のファイルすべての更新時刻を、決めた値にする（更新時刻が答えに入る試験）。"""
 for p in Path(top).rglob('*'):
  if p.is_file() and not skip(p):settime(p)


def dump_db(p):
 """設定の写し 1 つの中身の控え（表・索引などの定義、行〈型つき〉、sqlite_sequence、user_version）。無ければ None。"""
 p=Path(p)
 if not p.is_file():return None
 with contextlib.closing(sqlite3.connect(str(p))) as c:
  objs=[list(r) for r in c.execute("SELECT type,name,sql FROM sqlite_master WHERE sql IS NOT NULL AND name!='sqlite_sequence' ORDER BY rowid")]
  rows={n:[list(r) for r in c.execute('SELECT * FROM "'+n.replace('"','""')+'" ORDER BY rowid')] for t,n,_ in objs if t=='table'}
  has_seq=c.execute("SELECT 1 FROM sqlite_master WHERE name='sqlite_sequence'").fetchone()
  seq=[list(r) for r in c.execute('SELECT name,seq FROM sqlite_sequence ORDER BY name')] if has_seq else []
  return {'objs':objs,'rows':rows,'seq':seq,'uv':c.execute('PRAGMA user_version').fetchone()[0]}


def restore_db(d,p):
 """控えから、設定の写しを標準の sqlite3 だけで組み立てる。"""
 p=Path(p);p.parent.mkdir(parents=True,exist_ok=True)
 for x in (p,Path(str(p)+'-journal'),Path(str(p)+'-wal'),Path(str(p)+'-shm')):
  if x.exists():x.unlink()
 with contextlib.closing(sqlite3.connect(str(p))) as c:
  for _,_,sql in d['objs']:c.execute(sql)
  for n,rs in d['rows'].items():
   if rs:c.executemany('INSERT INTO "'+n.replace('"','""')+'" VALUES('+','.join('?'*len(rs[0]))+')',rs)
  if d['seq']:
   c.execute('DELETE FROM sqlite_sequence');c.executemany('INSERT INTO sqlite_sequence VALUES(?,?)',d['seq'])
  c.execute(f'PRAGMA user_version={int(d["uv"])}')
  c.commit()


def restore_pair(tc,name,pair):
 """手元の写しとマスターを置き、手元の写しの持ち主の記録（<名>.master.txt）を書く。更新時刻は同じにする（Python の書き戻しと同じ）。"""
 local,master=tc.paths(name)
 for dst,d in ((master,pair['master']),(local,pair['local'])):
  if d is not None:restore_db(d,dst)
  elif dst.exists():dst.unlink()
 if pair['local'] is not None and pair['master'] is not None:
  local.with_name('app_settings.master.txt').write_text(os.path.normcase(os.path.abspath(str(master))),encoding='utf-8')
  st=local.stat();os.utime(master,ns=(st.st_atime_ns,st.st_mtime_ns))


def seeded(mod,case,t,side,rne,live,salt):
 """RNE の覚え（速さ・項目・割り当て）を入れた設定の写しを、置き場 side（local・data/Config）へ置く。写しがあれば、Python を起こさない（段 9l）。
 live(d): 生の Python で、置き場 d（まっさらなフォルダー）の中に作る。RNE の鍵（rne_key）は OS で形が違う（Windows は小文字・\\）ので、置いたあと、この OS の鍵に直す。"""
 side=Path(side);tc=types.SimpleNamespace(paths=lambda n:(Path(n)/'local'/'cache'/'app_settings.sqlite3',Path(n)/'data'/'Config'/'app_settings.sqlite3'))
 def make():
  with tempfile.TemporaryDirectory() as d:live(Path(d));return pair_of(tc,d)
 restore_pair(tc,side,golden.answer(mod,'seed',case,t,make,store=MATERIALS,salt=salt))
 key=os.path.normcase(os.path.normpath(str(Path(rne).resolve())))
 for p in tc.paths(side):
  if not p.is_file():continue
  with contextlib.closing(sqlite3.connect(str(p))) as c,c:
   for tb, in c.execute("SELECT name FROM sqlite_master WHERE type='table' AND sql LIKE '%rne_key%'").fetchall():c.execute(f'UPDATE "{tb}" SET rne_key=?,rne_path=?',(key,str(rne)))


def pair_of(tc,name):
 local,master=tc.paths(name)
 return {'local':dump_db(local),'master':dump_db(master)}


def _calm(tc,rel,text):
 f=getattr(tc,'gold_calm_file',None);return f(rel,text) if f else text


def _files(tc,top):
 """gold_files の場所にあるファイルの中身（{相対の名前: ('t',字) か ('b',base64)}）。流すたびに変わる値は直してある。"""
 out={};top=Path(top);keep=getattr(tc,'gold_files',())
 if not keep:return out
 for p in top.rglob('*'):
  rel=p.relative_to(top).as_posix()
  if not p.is_file() or not rel.startswith(keep):continue
  b=p.read_bytes()
  try:out[rel]=['t',_calm(tc,rel,b.decode('utf-8'))]
  except UnicodeDecodeError:out[rel]=['b',base64.b64encode(b).decode()]
 return out


def _put_files(top,files):
 for rel,v in files:
  p=Path(top)/rel
  if v is None:p.unlink(missing_ok=True);continue
  p.parent.mkdir(parents=True,exist_ok=True);p.write_bytes(v[1].encode('utf-8') if v[0]=='t' else base64.b64decode(v[1]))


def _part(name,b):
 """zip の中の 1 つ（鍵用）。openpyxl が docProps/core.xml に書く「いま」は印にし、XML の改行は LF にそろえる（Windows の openpyxl は CRLF で書く）。"""
 b=golden._xml_eol(name,b)
 return json.dumps(golden.calm_now(b.decode('utf-8'))).encode('utf-8') if name=='docProps/core.xml' and golden.calm_now(b.decode('utf-8'))!=b.decode('utf-8') else b


def _others(top,t,tc=None):
 """置き場の、設定の写し・記録以外のファイルの控え（相対の名前と中身の SHA-256。中身の一時フォルダーの名前は <T> に直す）。"""
 top=Path(top);out=[];drop=tuple(getattr(tc,'gold_drop',()))
 for p in sorted(top.rglob('*'),key=lambda q:q.relative_to(top).parts):   # 大小文字を区別して部品で並べる（Windows の Path の並びは区別しない）
  if not p.is_file() or p.name.endswith(_SKIP_SUFFIX) or (drop and p.relative_to(top).as_posix().startswith(drop)):continue
  b=p.read_bytes();sha=None
  if p.suffix=='.dll' and len(b)>100_000:sha='<偽の DLL>'   # 組み立てた偽の DLL は、組み立てるたびにバイトが変わる（ほかの PC・CI の写しと鍵が合わなくなる）。小さい作り物は中身のまま
  elif zipfile.is_zipfile(p):   # zip（xlsx など）は、中の名前と中身で控える（zip の中の時刻は流すたびに変わる）
   with zipfile.ZipFile(p) as z:b=json.dumps([[i.filename,hashlib.sha256(_part(i.filename,z.read(i))).hexdigest()] for i in z.infolist()]).encode('utf-8')
  else:
   try:sha=golden.text_sha(golden.tok(_calm(tc,p.relative_to(top).as_posix(),b.decode('utf-8')),t))
   except UnicodeDecodeError:pass
  out.append([re.sub(r'_[0-9a-f]{16}(?=/|$)','_<h16>',p.relative_to(top).as_posix()),sha if sha is not None else (golden.bytes_sha(b) if not zipfile.is_zipfile(p) else hashlib.sha256(b).hexdigest()[:16])])   # 名前に入る、道の指紋（SHA-1 の先頭 16 字）は印にする
 return out


def state_of(tc,name):
 """Python が動く前の、置き場の中身の控え（頼みの鍵に入れる）。設定の写し 2 つの中身と、ほかのファイルの名前と中身。
 試験が、置き場の外（一時フォルダーの直下）に作った入力のフォルダーも Python の答えを決めるときは、クラスの gold_dirs（名前の頭）で指す。"""
 extra=[[d.name+'/'+n,h] for pref in getattr(tc,'gold_dirs',()) for d in sorted(tc.t.glob(pref+'*')) if d.is_dir() for n,h in _others(d,tc.t,tc)]
 return {'db':pair_of(tc,name),'files':_others(tc.t/name,tc.t,tc),'inputs':extra}


def calm_bodies(out,fn):
 """Python の答えの並び（{'status','body'}。body は JSON の字）のうち、流すたびに変わる値（実測の秒・いまからの経過分）を直す。
 fn(本文の値) が、その場で直す。写すとき（記録）だけ使う。試験の側は、その値を比べない（印を当てる）形になっている物に限る。"""
 for p in out:
  if isinstance(p,dict) and isinstance(p.get('body'),str):
   try:b=json.loads(p['body'])
   except ValueError:continue
   fn(b);p['body']=json.dumps(b,ensure_ascii=False,separators=(',',':'))
 return out


def calm_zip(b64,edit=None):
 """base64 の zip を、中の時刻を決めた値にして固め直す（写すときだけ。中の名前・並び・中身は同じ）。edit(名前,中身) は、中身の流すたびに変わる値を直す。zip でなければそのまま。"""
 raw=base64.b64decode(b64)
 if not zipfile.is_zipfile(io.BytesIO(raw)):return b64   # zip でない・壊れた物は、そのまま
 out=io.BytesIO()
 with zipfile.ZipFile(io.BytesIO(raw)) as z,zipfile.ZipFile(out,'w',zipfile.ZIP_DEFLATED) as w:
  for i in z.infolist():
   b=z.read(i);w.writestr(zipfile.ZipInfo(i.filename,(2026,1,1,0,0,0)),edit(i.filename,b) if edit else b,zipfile.ZIP_DEFLATED)
 return base64.b64encode(out.getvalue()).decode()


def check_copies(tc,py,rs,srcs,least,known=()):
 """手元の写し（work/read-cache）の名前が、Python と同じ決まり（lib/navi_localcopy.py の _read_key・_key: 道の小文字・大きさ・更新時刻の SHA-1 の頭 16 字）か。
 どちらが写しても使い回せる。Python を流したときは、置き場の中身どうしも比べる。srcs は元のファイルのフォルダー、known は試験が先に置いた物。"""
 ls=lambda n:sorted(os.listdir(tc.t/n/'local'/'work'/'read-cache'));names=ls(rs)
 if not golden.use_gold(type(tc).__module__.split('.')[-1]):tc.assertEqual(ls(py),names)
 def keys(p):
  st=p.stat();low=str(p).lower()
  yield f'read|{low}|{st.st_size}|{st.st_mtime_ns}'   # 丸ごと（_read_key）
  for n in {st.st_size,min(st.st_size,4*1024*1024)}:yield f'{low}|{st.st_size}|{int(st.st_mtime)}|{n}'   # 下読み（_key。長い CSV は先頭の 4MB だけ）
 want={hashlib.sha1(k.encode('utf-8')).hexdigest()[:16] for d in srcs for p in Path(d).rglob('*') if p.is_file() for k in keys(p)}
 tc.assertEqual([n for n in names if n[:16] not in want and n not in known],[],'写しの名前の決まりが Python と違う')
 tc.assertGreaterEqual(len(names),least)
 return names


def gold_py(tc,code,name,stdin,args,is_make,live,mats=None,exp=None):
 """`SaveParityTest.py` の道: 写しがあれば Python を起こさず、無ければ（Windows・記録時を含む）これまでどおり生の Python を流す。
 is_make: 流す台本が MAKE（設定の写しを作る）か。live(code,name,stdin,*args) は生の Python を流して、最後の行の JSON を返す。
 mats・exp: 写しの置き場（材料・Python の答え）。省くと tests/parity の materials・expected（道具の試験だけが差し替える）。"""
 mats=mats or MATERIALS;exp=exp or golden.EXPECTED
 mod=type(tc).__module__.split('.')[-1];t=tc.t
 if not golden.RECORD and not golden.use_gold(mod,mats if is_make else exp):   # 写しが使えない（Windows・写し無し）: これまでどおり生の Python を、道具を通さずに流す
  out=live(code,name,stdin,*args)
  if is_make:local,master=tc.paths(name);return {'local':str(local),'master':str(master)}
  return out
 if is_make:
  spec=json.loads(stdin)
  def run():
   out=live(frozen(code,True,'make') if golden.RECORD else code,name,stdin,*args)
   return pair_of(tc,name) if golden.RECORD else {'out':out}
  v=golden.answer(mod,'mat',spec,t,run,store=mats)
  if golden.use_gold(mod,mats):
   restore_pair(tc,name,v)
  local,master=tc.paths(name);return {'local':str(local),'master':str(master)}
 case={'code':hashlib.sha256(code.encode('utf-8')).hexdigest()[:16],'stdin':tc.gold_stdin(stdin) if hasattr(tc,'gold_stdin') else stdin,'args':list(args),'state':state_of(tc,name)}
 def run():
  before=_others(t/name,t,tc);had=_files(tc,t/name)
  seed=golden.tok(code+case['stdin']+json.dumps(list(args)),t)
  out=live(frozen(code,False,seed) if golden.RECORD else code,name,stdin,*args)
  if golden.RECORD:
   if hasattr(tc,'gold_calm'):out=tc.gold_calm(out)   # 流すたびに変わる値を直してから写す
   after=_others(t/name,t,tc);have=_files(tc,t/name);keep=tuple(getattr(tc,'gold_files',()))
   if [x for x in before if not x[0].startswith(keep or '\0')]!=[x for x in after if not x[0].startswith(keep or '\0')]:raise AssertionError(f'Python が置き場にファイルを足しました（{name}）。この呼び出しは写せません（gold_py を使わず生の Python のまま）: {after}')
   files=[[k,have.get(k)] for k in sorted(set(had)|set(have)) if had.get(k)!=have.get(k)]
   return dict({'v':out,'post':pair_of(tc,name)},**({'files':files} if files else {}))
  return {'v':out,'post':None}
 e=golden.answer(mod,'py',case,t,run,store=exp)
 if golden.use_gold(mod,exp):
  if e.get('post') is not None:restore_pair(tc,name,e['post'])
  _put_files(t/name,e.get('files') or ())
 return e['v']
