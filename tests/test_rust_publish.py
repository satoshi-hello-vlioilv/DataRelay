"""公開（desktop/core/src/publish.rs・段 N4-5）が、Python の navi_publish（lib/navi_publish.py）と同じ結果・同じファイルの並びになるか。

同じ中身の 2 つの作業場所（Python 用・Rust 用）を作り、同じ公開を流して、返り値と、公開先・控え・保留・指紋のファイルの並び（名前・大きさ・中身・更新時刻）を比べる。
  - 新しい公開・既存の上書き（控えを取る・世代と日数での整理・控えを取らない・控えの置き場が使えず手元へ逃がす）
  - 公開先が使用中（粘って通る・粘り尽くして保留にする・古い保留の整理）・保留の版を入れる（通る・使用中で保留へ戻す）
  - 次の実行のはじめの保留の適用（最新の 1 件だけ・使用中なら据え置き・保留が無い）
  - 抽出結果の指紋（同じ・違う・公開先が消えた・大きさが違う）
使用中は、Windows の共有では起きるが Linux では起こせないので、差し替えを最初の何回か PermissionError にして真似る（Python は os.replace を差し替え、Rust は設定で）。
実行: python -m unittest tests.test_rust_publish -v
"""
import contextlib,json,os,shutil,subprocess,sys,tempfile,time,unittest
from datetime import datetime
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path[:0]=[str(ROOT),str(ROOT/'lib'),str(ROOT/'tests')]
from test_rust_parity import core_exe  # noqa: E402
import navi_publish as P  # noqa: E402

NOW=datetime(2026,12,11,9,5,7)


class Fixed(datetime):
 @classmethod
 def now(cls,tz=None):return NOW


def rust(args):
 q=json.dumps({'fn':'publish' if args.get('fn')!='fingerprint' else 'fingerprint','args':args},ensure_ascii=False)+'\n'
 r=subprocess.run([str(core_exe()),'call'],input=q,capture_output=True,text=True,encoding='utf-8',timeout=120)
 assert r.returncode==0,r.stderr[-1500:]
 o=json.loads(r.stdout.strip().splitlines()[-1]);assert o['ok'],o;return o['result']


def snapshot(base,mtime=True):
 """作業場所の中のファイルの並び（相対の名前・大きさ・中身・更新時刻の秒）。
 mtime=False は更新時刻を含めない（Python と Rust が別々の時刻に書く試験では、秒の境目をまたぐと 1 秒ずれるため）。"""
 out={}
 for p in sorted(Path(base).rglob('*')):
  if p.is_file():
   v=(p.stat().st_size,p.read_bytes().decode('utf-8',errors='replace'))
   out[str(p.relative_to(base))]=v+(int(p.stat().st_mtime),) if mtime else v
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
   for side in ('py','rs'):
    b=t/side;b.mkdir();self.layout(b,files)
    kw=dict(src=str(b/src),dst=str(b/dst),backup_root=str(b/backup_dir),local_root=str(b/'local'),local_backup=str(b/'local'/'backup'),
            generations=generations,from_pending=from_pending,backup_enabled=backup_enabled,retention_days=retention_days,backup_mode=backup_mode,
            busy_first=busy_first,grace=0.0,deadline=0.4,backoff=[0.05],fn=fn)
    if side=='py':res[side]=self.py(kw,b)
    else:res[side]=rust(kw);res[side]=self.norm_rs(res[side])
    res[side+'_tree']=snapshot(b)
   def norm(v,side):
    s=json.dumps(v,ensure_ascii=False,default=str)
    # Windows の道は、JSON の文字列の中で \\ が二重になる。両方の形を置き換える
    return json.loads(s.replace(str(t/side),'<B>').replace(str(t/side).replace('\\','\\\\'),'<B>'))
   py,rs=norm(res['py'],'py'),norm(res['rs'],'rs')
   for r in (py,rs):
    for k in ('waited','attempts'):
     if isinstance(r.get('ok'),dict) and k in r['ok']:r['ok'][k]=bool(r['ok'][k])
   if check_error:
    if 'error' in py or 'error' in rs:self.assertEqual((py.get('kind'),'error' in py),(rs.get('kind'),'error' in rs),'失敗の種類')
    else:self.assertEqual(rs,py,'返り値')
   else:self.assertEqual(rs,py)
   self.assertEqual(norm(res['rs_tree'],'rs'),norm(res['py_tree'],'py'),'ファイルの並び')
   return py

 def norm_rs(self,r):
  if 'ok' in r:return r
  return r

 def py(self,kw,base):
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
   t=Path(tmp);(t/'a.bin').write_bytes(b'abc'*1000);(t/'out').mkdir()
   target=t/'out'/'T.sqlite3';target.write_bytes(b'z'*10)
   saved=(P.datetime,P.LOCAL_ROOT,P.LOCAL_BACKUP)
   self.addCleanup(lambda:(setattr(P,'datetime',saved[0]),P.setup(saved[1],saved[2]) if saved[1] else None))
   P.setup(t/'py',t/'py'/'b');P.datetime=Fixed
   d=P.intermediate_fingerprint(t/'a.bin')
   self.assertEqual(rust({'fn':'fingerprint','op':'digest','path':str(t/'a.bin'),'local_root':str(t/'rs')}),d)
   self.assertEqual(rust({'fn':'fingerprint','op':'digest','path':str(t/'無い'),'local_root':str(t/'rs')}),P.intermediate_fingerprint(t/'無い'))
   for tgt in (target,t/'out'/'ほか.sqlite3'):
    self.assertEqual(rust({'fn':'fingerprint','op':'unchanged','target':str(tgt),'digest':d,'local_root':str(t/'rs')}),P.unchanged_since_last(tgt,d))
   P.remember_published(target,d,5,2)
   rust({'fn':'fingerprint','op':'remember','target':str(target),'digest':d,'rows':5,'cols':2,'local_root':str(t/'rs')})
   self.assertEqual(snapshot(t/'rs',mtime=False),snapshot(t/'py',mtime=False),'指紋のファイル')   # 指紋の更新時刻は書いた瞬間で、比べる意味がない
   for dig in (d,d+'x','',P.intermediate_fingerprint(target)):
    self.assertEqual(rust({'fn':'fingerprint','op':'unchanged','target':str(target),'digest':dig,'local_root':str(t/'rs')}),P.unchanged_since_last(target,dig),dig)
   target.write_bytes(b'longer than before')                  # 大きさが変わった
   self.assertEqual(rust({'fn':'fingerprint','op':'unchanged','target':str(target),'digest':d,'local_root':str(t/'rs')}),P.unchanged_since_last(target,d))
   self.assertFalse(P.unchanged_since_last(target,d));target.unlink()
   self.assertEqual(rust({'fn':'fingerprint','op':'unchanged','target':str(target),'digest':d,'local_root':str(t/'rs')}),P.unchanged_since_last(target,d))


if __name__=='__main__':
 unittest.main()
