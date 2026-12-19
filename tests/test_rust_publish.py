"""公開（desktop/core/src/publish.rs・段 N4-5）が、Python の navi_publish（lib/navi_publish.py）と同じ結果・同じファイルの並びになるか。

同じ中身の 2 つの作業場所（Python 用・Rust 用）を作り、同じ公開を流して、返り値と、公開先・控え・保留・指紋のファイルの並び（名前・大きさ・中身・更新時刻）を比べる。
  - 新しい公開・既存の上書き（控えを取る・世代と日数での整理・控えを取らない・控えの置き場が使えず手元へ逃がす）
  - 公開先が使用中（粘って通る・粘り尽くして保留にする・古い保留の整理）・保留の版を入れる（通る・使用中で保留へ戻す）
  - 次の実行のはじめの保留の適用（最新の 1 件だけ・使用中なら据え置き・保留が無い）
  - 抽出結果の指紋（同じ・違う・公開先が消えた・大きさが違う）
使用中は、Windows の共有では起きるが Linux では起こせないので、差し替えを最初の何回か PermissionError にして真似る（Python は os.replace を差し替え、Rust は設定で）。
実行: python -m unittest tests.test_rust_publish -v
"""
import contextlib,json,os,re,shutil,subprocess,sys,tempfile,time,unittest
from datetime import datetime
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path[:0]=[str(ROOT),str(ROOT/'lib'),str(ROOT/'tests')]
from test_rust_parity import core_exe  # noqa: E402
import golden  # noqa: E402


def lib():
 """Python の navi_publish。Python 側の答えを写しで読むときは、読み込まない。"""
 import navi_publish
 return navi_publish

NOW=datetime(2026,12,11,9,5,7)


class Fixed(datetime):
 @classmethod
 def now(cls,tz=None):return NOW


def rust(args):
 q=json.dumps({'fn':'publish' if args.get('fn')!='fingerprint' else 'fingerprint','args':args},ensure_ascii=False)+'\n'
 r=subprocess.run([str(core_exe()),'call'],input=q,capture_output=True,text=True,encoding='utf-8',timeout=120)
 assert r.returncode==0,r.stderr[-1500:]
 o=json.loads(r.stdout.strip().splitlines()[-1]);assert o['ok'],o;return o['result']


def snapshot(base,mtime=True,t0=None):
 """作業場所の中のファイルの並び（相対の名前・大きさ・中身・更新時刻）。
 mtime=False は更新時刻を含めない（Python と Rust が別々の時刻に書く試験では、秒の境目をまたぐと 1 秒ずれるため）。
 更新時刻の比べ方（段 9e）: 流した時刻 t0 からの秒数で持つ（絶対の時刻は流すたびに変わるので、写しに残せない）。置いた時刻（t0 から日数をさかのぼった値）を
 そのまま残した物は、秒数まで比べる（控えの整理の「何日前」の判定がこれで決まる）。公開が「いま」付けた物は、t0 の前後 1 時間以内なら `now` という 1 つの印にする
 （流した秒が境目をまたぐと 1 秒ずれるので、秒までは比べない。「いま付けたか、残したか」は区別できる）。"""
 out={}
 for p in sorted(Path(base).rglob('*')):
  if p.is_file():
   v=[p.stat().st_size,p.read_bytes().decode('utf-8',errors='replace')]
   if mtime:
    d=int(p.stat().st_mtime)-t0
    v.append('now' if abs(d)<3600 else d)
   out[str(p.relative_to(base))]=v
 return out


class PublishParityTest(unittest.TestCase):
 maxDiff=None
 t0=int(time.time())

 def layout(self,base,files):
  """files: {相対の名前: (中身, 更新時刻を今からさかのぼる日数)}"""
  for rel,(body,days) in files.items():
   p=Path(base)/rel;p.parent.mkdir(parents=True,exist_ok=True);p.write_text(body,encoding='utf-8')
   t=self.t0-days*86400;os.utime(p,(t,t))   # 2 つの作業場所で同じ時刻にする（別々に今を取ると 1 秒ずれる）

 def run_pair(self,files,fn,generations=3,from_pending=False,backup_enabled=True,retention_days=30,backup_mode='generations',busy_first=0,
              dst='pub/出力.sqlite3',src='work/new.sqlite3',backup_dir='bak',check_error=True):
  with tempfile.TemporaryDirectory() as tmp:
   t=Path(tmp).resolve();res={};self.t0=int(time.time())
   # Python 側の答えを決める頼みの全部。ファイルの置き方（中身と、いまからさかのぼる日数）・呼び方・使用中にする回数。
   case=dict(files={k:list(v) for k,v in files.items()},fn=fn,generations=generations,from_pending=from_pending,backup_enabled=backup_enabled,retention_days=retention_days,
             backup_mode=backup_mode,busy_first=busy_first,dst=dst,src=src,backup_dir=backup_dir)
   def norm(v,side):
    s=json.dumps(v,ensure_ascii=False,default=str)
    # Windows の道は、JSON の文字列の中で \\ が二重になる。両方の形を置き換える
    return json.loads(s.replace(str(t/side),'<B>').replace(str(t/side).replace('\\','\\\\'),'<B>'))
   def kw_of(b):
    return dict(src=str(b/src),dst=str(b/dst),backup_root=str(b/backup_dir),local_root=str(b/'local'),local_backup=str(b/'local'/'backup'),
                generations=generations,from_pending=from_pending,backup_enabled=backup_enabled,retention_days=retention_days,backup_mode=backup_mode,
                busy_first=busy_first,grace=0.0,deadline=0.4,backoff=[0.05],fn=fn)
   def live_py():
    b=t/'py';b.mkdir();self.layout(b,files)
    r=norm(self.py(kw_of(b),b),'py')
    return {'r':r,'tree':norm(snapshot(b,t0=self.t0),'py')}
   # 写しを使うときは Python 側の作業場所を作らない（Python を流さない）。更新時刻は t0（流した時刻）からの秒数で比べる（snapshot の説明）
   pyans=golden.answer(__name__,'pair',case,t,live_py,restore=False)
   py=pyans['r']
   b=t/'rs';b.mkdir();self.layout(b,files)
   res['rs']=self.norm_rs(rust(kw_of(b)))
   rs=norm(res['rs'],'rs')
   for r in (py,rs):
    for k in ('waited','attempts'):
     if isinstance(r.get('ok'),dict) and k in r['ok']:r['ok'][k]=bool(r['ok'][k])
   if check_error:
    if 'error' in py or 'error' in rs:self.assertEqual((py.get('kind'),'error' in py),(rs.get('kind'),'error' in rs),'失敗の種類')
    else:self.assertEqual(rs,py,'返り値')
   else:self.assertEqual(rs,py)
   self.assertEqual(norm(snapshot(b,t0=self.t0),'rs'),pyans['tree'],'ファイルの並び')
   return py

 def norm_rs(self,r):
  if 'ok' in r:return r
  return r

 def py(self,kw,base):
  P=lib()
  # モジュールの定数は、終わったら必ず元へ戻す（同じプロセスで後から走る、別の試験へ影響しないように）
  saved=dict(datetime=P.datetime,grace=P.MARK_GRACE_SECONDS,deadline=P.REPLACE_DEADLINE_SECONDS,backoff=P.REPLACE_BACKOFF,roots=(P.LOCAL_ROOT,P.LOCAL_BACKUP))
  self.addCleanup(lambda:(setattr(P,'datetime',saved['datetime']),setattr(P,'MARK_GRACE_SECONDS',saved['grace']),
                          setattr(P,'REPLACE_DEADLINE_SECONDS',saved['deadline']),setattr(P,'REPLACE_BACKOFF',saved['backoff']),P.setup(*saved['roots'])
                          if saved['roots'][0] else None))
  P.setup(base/'local',base/'local'/'backup')
  P.datetime=Fixed;P.MARK_GRACE_SECONDS=kw['grace'];P.REPLACE_DEADLINE_SECONDS=kw['deadline'];P.REPLACE_BACKOFF=tuple(kw['backoff'])
  dst=Path(kw['dst']);real=os.replace;left=[kw['busy_first']]
  def fake(a,b):
   if Path(b)==dst and left[0]>0:left[0]-=1;raise PermissionError(13,'Permission denied')
   return real(a,b)
  os.replace=fake
  try:
   if kw['fn']=='apply_pending':
    r=P.apply_pending(dst,Path(kw['backup_root']),kw['generations'],backup_enabled=kw['backup_enabled'],retention_days=kw['retention_days'],backup_mode=kw['backup_mode'])
    return {'ok':{'applied':str(r) if r else None}}
   r=P.publish(Path(kw['src']),dst,Path(kw['backup_root']),kw['generations'],from_pending=kw['from_pending'],backup_enabled=kw['backup_enabled'],
               retention_days=kw['retention_days'],backup_mode=kw['backup_mode'])
   return {'ok':r}
  except PermissionError as e:return {'error':str(e),'kind':'permission'}
  except OSError as e:return {'error':str(e),'kind':'io'}
  finally:os.replace=real

 def test_plain_publish(self):
  r=self.run_pair({'work/new.sqlite3':('新しい',0)},'publish')
  self.assertEqual(r['ok']['published'],True)
  r=self.run_pair({'work/new.sqlite3':('新しい',0),'pub/出力.sqlite3':('古い',1)},'publish')
  self.assertTrue(r['ok']['published'])
  self.run_pair({'work/new.sqlite3':('x',0),'pub/out':('y',1)},'publish',dst='pub/out')            # 拡張子なし
  self.run_pair({'work/new.sqlite3':('x',0),'pub/日本 語.csv':('y',1)},'publish',dst='pub/日本 語.csv')
  self.run_pair({'work/new.sqlite3':('x',0),'pub/a.csv':('y',1)},'publish',dst='sub/dir/a.csv')     # 公開先のフォルダーが無い
  self.run_pair({'work/new.sqlite3':('x',0),'pub/出力.sqlite3':('y',1)},'publish',backup_enabled=False)
  self.run_pair({'nowhere/x':('x',0)},'publish',check_error=True)                                    # 元のファイルが無い → 失敗

 def test_backup_generations_and_days(self):
  files={'work/new.sqlite3':('新',0),'pub/出力.sqlite3':('旧',1)}
  old={f'bak/出力/出力_{i}.sqlite3':(f'b{i}',d) for i,d in enumerate([1,2,3,10,40,50,60])}
  for mode in ('generations','days','both'):
   for gen in (1,3,10):
    for days in (5,30,100):
     self.run_pair({**files,**old},'publish',generations=gen,backup_mode=mode,retention_days=days)
  self.run_pair({**files,**old},'publish',backup_mode='')                  # 既定
  self.run_pair({**files,**old},'publish',backup_mode='',generations=10)    # 既定は世代だけ（日数は見ない）
  self.run_pair({**files,**old},'publish',backup_mode='x')                 # 知らない値は「世代かつ日数」

 def test_backup_dir_unusable(self):
  # 控えの置き場が、フォルダーではなくファイル → ローカルへ逃がす
  self.run_pair({'work/new.sqlite3':('新',0),'pub/出力.sqlite3':('旧',1),'bak':('ファイル',0)},'publish')

 def test_busy_target(self):
  files={'work/new.sqlite3':('新',0),'pub/出力.sqlite3':('旧',1)}
  r=self.run_pair(files,'publish',busy_first=2);self.assertTrue(r['ok']['published'],'粘って通る')
  r=self.run_pair(files,'publish',busy_first=1000);self.assertFalse(r['ok']['published'],'粘り尽くして保留にする')
  self.assertIn('Permission denied',r['ok']['reason'])
  # 古い保留は整理される
  self.run_pair({**files,'pub/出力.pending_old1.sqlite3':('p1',3),'pub/出力.pending_old2.sqlite3':('p2',2)},'publish',busy_first=1000)

 def test_from_pending(self):
  files={'pub/出力.pending_20261201_000000.sqlite3':('保留',2),'pub/出力.sqlite3':('旧',1)}
  src='pub/出力.pending_20261201_000000.sqlite3'
  r=self.run_pair(files,'publish',from_pending=True,src=src);self.assertTrue(r['ok']['published'])
  r=self.run_pair(files,'publish',from_pending=True,src=src,busy_first=1000);self.assertIn('error',r)    # 使用中 → 保留の名前へ戻して失敗

 def test_apply_pending(self):
  cur={'pub/出力.sqlite3':('現在',5)}
  pend={'pub/出力.pending_a.sqlite3':('古い保留',4),'pub/出力.pending_b.sqlite3':('新しい保留',2),'pub/出力.pending_c.sqlite3':('中の保留',3)}
  r=self.run_pair({**cur,**pend},'apply_pending');self.assertIsNotNone(r['ok']['applied'])
  r=self.run_pair(cur,'apply_pending');self.assertIsNone(r['ok']['applied'])
  r=self.run_pair({**cur,**pend},'apply_pending',busy_first=1000);self.assertIsNone(r['ok']['applied'],'使用中なら据え置き')
  self.run_pair({'pub/出力.pending_a.sqlite3':('保留',1)},'apply_pending')                      # 公開先がまだ無い
  self.run_pair({**cur,**pend},'apply_pending',backup_enabled=False)
  self.run_pair({**cur,'pub/.出力.sqlite3.1.incoming':('目印',1)},'apply_pending')              # 目印の隠しファイルは保留ではない

 def test_special_names(self):
  # glob の特殊文字を含む名前は、Python の glob と同じに決められないので Python へ回す
  files={'work/new.sqlite3':('新',0),'pub/a[1].csv':('旧',1)}
  with tempfile.TemporaryDirectory() as tmp:
   t=Path(tmp);self.layout(t,files)
   kw=dict(src=str(t/'work/new.sqlite3'),dst=str(t/'pub/a[1].csv'),backup_root=str(t/'bak'),local_root=str(t/'l'),local_backup=str(t/'l/b'),
           generations=3,grace=0.0,deadline=0.4,backoff=[0.05],fn='apply_pending')
   r=rust(kw);self.assertEqual(r,{'unsure':True})

 def test_fingerprints(self):
  with tempfile.TemporaryDirectory() as tmp:
   t=Path(tmp).resolve()
   (t/'a.bin').write_bytes(b'abc'*1000);(t/'out').mkdir()
   target=t/'out'/'T.sqlite3';target.write_bytes(b'z'*10)
   ready=[]
   def ready_py():
    """Python 側の準備（写しを使うときは要らない）。モジュールの定数は、終わったら元へ戻す。"""
    if ready:return
    P=lib();ready.append(1)
    saved=(P.datetime,P.LOCAL_ROOT,P.LOCAL_BACKUP)
    self.addCleanup(lambda:(setattr(P,'datetime',saved[0]),P.setup(saved[1],saved[2]) if saved[1] else None))
    P.setup(t/'py',t/'py'/'b');P.datetime=Fixed
   def py(step,fn,**case):
    """Python の答え。写しが使えるときは、Python を流さずに写しを返す（手順の名前と、そのときの入力で引く）。"""
    def live():ready_py();return fn(lib())
    return golden.answer(__name__,'fp',dict(case,step=step),t,live)
   fp=lambda op,**k:rust(dict({'fn':'fingerprint','op':op,'local_root':str(t/'rs')},**k))
   d=py('digest',lambda P:P.intermediate_fingerprint(t/'a.bin'))
   self.assertEqual(fp('digest',path=str(t/'a.bin')),d)
   self.assertEqual(fp('digest',path=str(t/'無い')),py('digest-none',lambda P:P.intermediate_fingerprint(t/'無い')))
   for i,tgt in enumerate((target,t/'out'/'ほか.sqlite3')):
    self.assertEqual(fp('unchanged',target=str(tgt),digest=d),py(f'unchanged-{i}',lambda P:P.unchanged_since_last(tgt,d),digest=d))
   py('remember',lambda P:P.remember_published(target,d,5,2),digest=d,rows=5,cols=2)
   fp('remember',target=str(target),digest=d,rows=5,cols=2)
   # 指紋のファイルの名前は公開先の道の指紋（一時フォルダーの名前で変わる）。印にして、中身を比べる（名前の付け方は、このあとの unchanged が読み戻して確かめる）
   calm=lambda snap:{re.sub(r'[0-9a-f]{16}\.json$','<道の指紋>.json',k):v for k,v in snap.items()}
   def fpc(snap):
    """指紋のファイルの中身に入る公開先の絶対の道は、書き方〈Linux は /、Windows は JSON の中の \\\\〉で文字数が変わる。両側とも道を <T> に直し、区切りをそろえて、大きさも数え直す。"""
    out={}
    for k,v in snap.items():
     text=v[1]
     for form in golden._root_forms(t)+[Path(t).as_posix()]:text=text.replace(form,'<T>')
     text=golden._canon_tails(text);out[k]=[len(text.encode('utf-8')),text]+list(v[2:])
    return out
   self.assertEqual(fpc(calm(snapshot(t/'rs',mtime=False))),fpc(py('snapshot',lambda P:calm(snapshot(t/'py',mtime=False)))),'指紋のファイル')   # 指紋の更新時刻は書いた瞬間で、比べる意味がない
   for i,dig in enumerate((d,d+'x','',py('digest-target',lambda P:P.intermediate_fingerprint(target)))):
    self.assertEqual(fp('unchanged',target=str(target),digest=dig),py(f'unchanged2-{i}',lambda P:P.unchanged_since_last(target,dig),digest=dig),dig)
   target.write_bytes(b'longer than before')                  # 大きさが変わった
   changed=py('unchanged-size',lambda P:P.unchanged_since_last(target,d),digest=d)
   self.assertEqual(fp('unchanged',target=str(target),digest=d),changed)
   self.assertFalse(changed);target.unlink()
   self.assertEqual(fp('unchanged',target=str(target),digest=d),py('unchanged-gone',lambda P:P.unchanged_since_last(target,d),digest=d))


if __name__=='__main__':
 unittest.main()
