"""OS に依る試験（tests/golden.py の OS_BOUND）の「Python の答え」を、Windows で写し取る。2 回取って同じかを確かめ、写しで流して通るかも見る。
使い方: python .github/scripts/record_nt.py [--shard 番号/分ける数] [試験の名前 …]（Python 3.12・要る部品・組み立て済みの datarelay-core が要る）
できた写し（tests/parity/*_nt）は、標準出力にも base64 で出す（記録から取り出せるように）。"""
import base64,concurrent.futures,gzip,io,json,os,subprocess,sys,zipfile
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent.parent
sys.path.insert(0,str(ROOT/'tests'))
import golden  # noqa: E402

PARITY=ROOT/'tests'/'parity';STORES=('expected','materials','golden_m')


# 食い違いの全文を出す（maxDiff で切られると、原因が記録から読めない）
MAIN="import sys,unittest;unittest.TestCase.maxDiff=None;unittest.main(module=None,argv=['unittest',sys.argv[1]])"


def run(mod,**env):
 try:r=subprocess.run([sys.executable,'-c',MAIN,'tests.'+mod],cwd=ROOT,env={**os.environ,**env},capture_output=True,text=True,encoding='utf-8',errors='replace',timeout=1500)
 except subprocess.TimeoutExpired:return 'timeout','時間切れ'
 return r.returncode,r.stderr


def files(mod):return {s:p.read_bytes() for s in STORES for p in [golden.nt_path(mod,PARITY/s)] if p.exists()}


def changed(a,b):
 """2 回の写しで違った所（鍵の増減と、同じ鍵の値の違い）。"""
 out=[]
 for s in sorted(set(a)|set(b)):
  x,y=[json.loads(gzip.decompress(d[s])) if s in d else {} for d in (a,b)]
  for k in sorted(set(x)|set(y)):
   if x.get(k)!=y.get(k):out.append(f'RERUN {s} {k[:12]} '+' | '.join(json.dumps(d.get(k),ensure_ascii=False)[:1500] for d in (x,y)))
 return '\n'.join(out[:20])+'\n' if out else ''


def one(mod):
 out=[]
 for n in (1,2):
  for p in [golden.nt_path(mod,PARITY/s) for s in STORES]:p.unlink(missing_ok=True)
  rc,err=run(mod,DATARELAY_GOLDEN='record');out.append((rc,err,files(mod)))
 same=out[0][2]==out[1][2];rc,err=run(mod,DATARELAY_GOLDEN_ECHO='1')
 return mod,out[0][0],out[1][0],same,rc,sum(map(len,out[1][2].values())),('' if same else changed(out[0][2],out[1][2]))+(out[0][1] if out[0][0] else '')+(err if rc else '')


def main():
 args=sys.argv[1:];n,of=0,1
 if args[:1]==['--shard']:n,of=map(int,args[1].split('/'));args=args[2:]
 mods=(args or sorted(golden.OS_BOUND))[n::of]
 with concurrent.futures.ThreadPoolExecutor(4) as ex:rs=list(ex.map(one,mods))
 for m,a,b,same,rc,size,err in rs:
  print(f'NT {m}: 写す={a}/{b} 同じ={same} 写しで流す={rc} {size//1024}KB')
 for m,a,b,same,rc,size,err in rs:
  if err:print(f'==== {m}\n'+err[-60000:])
 buf=io.BytesIO()
 with zipfile.ZipFile(buf,'w',zipfile.ZIP_STORED) as z:
  for s in STORES:
   for p in sorted(Path(str(PARITY/s)+'_nt').glob('*.gz')):z.write(p,p.relative_to(ROOT).as_posix())
 t=base64.b64encode(buf.getvalue()).decode();print('NTZIP begin',len(t))
 for i in range(0,len(t),4000):print('NTZIP '+t[i:i+4000])
 print('NTZIP end')
 sys.exit(any(a or b or rc or not same or not size for _,a,b,same,rc,size,_ in rs))


if __name__=='__main__':main()
