"""OS に依る試験（tests/golden.py の OS_BOUND）の「Python の答え」を、Windows で写し取る。2 回取って同じかを確かめ、写しで流して通るかも見る。
使い方: python .github/scripts/record_nt.py [試験の名前 …]（Python 3.12・要る部品・組み立て済みの datarelay-core が要る）
できた写し（tests/parity/*_nt）は、標準出力にも base64 で出す（記録から取り出せるように）。"""
import base64,concurrent.futures,io,os,shutil,subprocess,sys,zipfile
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent.parent
sys.path.insert(0,str(ROOT/'tests'))
import golden  # noqa: E402

PARITY=ROOT/'tests'/'parity';STORES=('expected','materials','golden_m')


def run(mod,**env):
 try:r=subprocess.run([sys.executable,'-m','unittest','tests.'+mod],cwd=ROOT,env={**os.environ,**env},capture_output=True,text=True,encoding='utf-8',errors='replace',timeout=1500)
 except subprocess.TimeoutExpired:return 'timeout','時間切れ'
 return r.returncode,r.stderr


def files(mod):return {s:p.read_bytes() for s in STORES for p in [golden.nt_path(mod,PARITY/s)] if p.exists()}


def one(mod):
 out=[]
 for n in (1,2):
  for p in [golden.nt_path(mod,PARITY/s) for s in STORES]:p.unlink(missing_ok=True)
  rc,err=run(mod,DATARELAY_GOLDEN='record');out.append((rc,err,files(mod)))
 same=out[0][2]==out[1][2];rc,err=run(mod)
 return mod,out[0][0],out[1][0],same,rc,sum(map(len,out[1][2].values())),(out[0][1] if out[0][0] else '')+(err if rc else '')


def main():
 mods=sys.argv[1:] or sorted(golden.OS_BOUND)
 with concurrent.futures.ThreadPoolExecutor(4) as ex:rs=list(ex.map(one,mods))
 for m,a,b,same,rc,size,err in rs:
  print(f'NT {m}: 写す={a}/{b} 同じ={same} 写しで流す={rc} {size//1024}KB')
 for m,a,b,same,rc,size,err in rs:
  if err:print(f'==== {m}\n'+err[-6000:])
 buf=io.BytesIO()
 with zipfile.ZipFile(buf,'w',zipfile.ZIP_STORED) as z:
  for s in STORES:
   for p in sorted(Path(str(PARITY/s)+'_nt').glob('*.gz')):z.write(p,p.relative_to(ROOT).as_posix())
 t=base64.b64encode(buf.getvalue()).decode();print('NTZIP begin',len(t))
 for i in range(0,len(t),4000):print('NTZIP '+t[i:i+4000])
 print('NTZIP end')
 sys.exit(any(a or b or rc or not same or not size for _,a,b,same,rc,size,_ in rs))


if __name__=='__main__':main()
