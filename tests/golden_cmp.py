"""段 9h: 写し取った答え（Linux の Python 3.12 の答え）を、Windows でも使うための「比べ方」の共通部品。

考え方（migration/PYTHON_REMOVAL.md の 11.11）:
- 写しは Linux の 1 通りだけ（OS ごとの写しは持たない）。OS に固有の差は、写しを書き換えずに、比べ方で吸収する。
- 比べる関数 `diff(a, b)` を 1 つだけ持つ。辞書（鍵の集合）・並び（順番も）・入れ子を再帰で比べ、葉だけに次の許しを掛ける。
  (a) 浮動小数: 相対誤差 REL_TOL か、0 の近くの絶対誤差 ABS_TOL 以内なら同じ。NaN は NaN と同じ、inf は同じ符号の inf と同じ。
      整数と浮動小数、真偽と数は混ぜない（型が違えば別物）。
  (b) OS の文言: `OS_TEXT_RULES`（名前・正規表現・記号）に載せた物だけを、両側に同じ規則で記号に直してから比べる。
      **載せるのは、Windows の CI の実測で食い違いが出た文言だけ**（推測で足さない）。初めは空。
  (c) パス: 区切り（辞書の鍵がパスのときも）（\\ と /。続く区切りは 1 つに）と、頭のドライブ文字の大小だけが違うときは同じ。両側に同じ規則を掛けて比べる
      （Windows の生の値だけを変形しない）。それ以外の違い（大小文字・中身）は別物。
- 比べるのは「写しを使った試験の中の assertEqual」だけ。Linux は今までどおり厳密（許しを掛けない）。許しを掛けるのは、
  写しを使う試験の中で、かつ OS が Linux でないとき（DATARELAY_GOLDEN_COMPARE=tolerant で Linux でも掛けられる。手元で Windows の道を確かめる口）。
- 許しで救った差と、救えなかった差は、DATARELAY_GOLDEN_REPORT=<ファイル> があれば JSON の行で書き足す（CI のアーティファクトにして、
  どの差を許してよいかの根拠にする）。DATARELAY_GOLDEN_COLLECT=1 なら、救えなかった差も書いて先へ進む（1 つで止めず全部集める。集める回専用）。
"""
import json,math,os,re,sys,threading,unittest

REL_TOL=1e-12   # 浮動小数の相対誤差。倍精度の 1 ulp は約 2.2e-16。libm の差（sin・pow・exp の最後の 1〜数ビット）や fsum・合計の積み上げは、
                # 1e-14 に収まる。1e-12 は約 4500 ulp で、それを超える差（桁の取り違え・丸めの違い・式の誤り）は拾う。
ABS_TOL=1e-15   # 0 の近く（打ち消しで残る雑音。sin(π) ≈ 1.2e-16 など）。1 に対する 1 ulp の数倍。

# (名前, 正規表現, 記号)。両側の文字の葉に同じ順で掛ける。Windows の CI の実測で出た差だけを、根拠つきで足す。
OS_TEXT_RULES=[
 # 実測（PR #255 の Windows CI。tests.test_rust_mlist の List.StandardDeviation({1e-300,1e-300,1e300})）: Python の OverflowError の文 `(34, '…')` が、
 # 写し（Linux の glibc）と Windows（CRT）で strerror の文だけ違う。errno 34（ERANGE）の括弧の中の文だけを記号にする（番号は残す）
 # 実測（PR #255 の Windows CI 4 回目。test_rust_releaseset.test_set）: 置き換えの失敗の文が `[WinError 2] The system cannot find the file specified` と `[Errno 2] No such file or directory`
 ('winerror2','\\[WinError 2\\] The system cannot find the file specified','[Errno 2] No such file or directory'),
 ('errno34','\\(34, \'[^\']*\'\\)',"(34, <strerror>)"),
]


def _dynamic_rules():
 """この PC 自身の名前を含む文言の規則（実測: PR #255 の Windows CI 3 回目）。
 - Windows の Rust は、プロファイルの下の道を `%USERPROFILE%\\…` と略して答える。写しの側は `C:/Users/<名>/…` の字。どちらも <USERPROFILE> にする
 - 名乗り `tester@<ホスト名>`: 写しは Linux で取ったホスト名、いまの答えはこの PC の名前（COMPUTERNAME）。ホスト名の部分だけを <host> にする。値がホスト名そのもの（/api/machine-paths の host）のときも同じ"""
 out=[]
 up=os.environ.get('USERPROFILE','')
 if up and not sys.platform.startswith('linux') or os.environ.get('DATARELAY_GOLDEN_COMPARE')=='tolerant' and up:
  out.append(('userprofile','|'.join(re.escape(x) for x in {up,up.replace('\\','/')})+'|%USERPROFILE%','<USERPROFILE>',re.I))
 hosts={'vm',os.environ.get('COMPUTERNAME',''),os.environ.get('HOSTNAME','')}
 try:
  import socket;hosts.add(socket.gethostname())
 except OSError:pass
 hosts={h for h in hosts if h}
 h='(?:'+'|'.join(re.escape(h) for h in sorted(hosts,key=len,reverse=True))+')'
 out.append(('host','(?<=\\w@)'+h+'(?![\\w.-])|\\A'+h+'\\Z','<host>',0))
 return out


def _norm_text(s):
 for _,pat,sym in OS_TEXT_RULES:s=re.sub(pat,sym,s)
 for _,pat,sym,fl in _dynamic_rules():s=re.sub(pat,sym,s,flags=fl)
 return s


_SEP=re.compile(r'[\\/]+')
_DRIVE=re.compile(r'^([A-Za-z]):')


def _norm_path(s):
 """区切りを / に、続く区切りを 1 つに、頭のドライブ文字を小文字に。両側に同じ規則で掛ける。"""
 s=_SEP.sub('/',s)
 return _DRIVE.sub(lambda m:m.group(1).lower()+':',s)


def _num_ok(a,b,rel,abs_):
 if math.isnan(a) or math.isnan(b):return math.isnan(a) and math.isnan(b)
 if math.isinf(a) or math.isinf(b):return a==b
 d=abs(a-b)
 return d<=abs_ or d<=rel*max(abs(a),abs(b))


def _leaf(a,b,rel,abs_):
 """葉 2 つを比べる。戻り値: None（厳密に同じ）/ 種類の文字（許しで同じ）/ False（違う）。"""
 if a is b:return None
 ba,bb=isinstance(a,bool),isinstance(b,bool)
 if ba or bb:return None if (ba and bb and a==b) else False
 fa,fb=isinstance(a,float),isinstance(b,float)
 if fa and fb:
  if (a==b) or (math.isnan(a) and math.isnan(b)):return None
  return 'float' if _num_ok(a,b,rel,abs_) else False
 if isinstance(a,(int,float)) and isinstance(b,(int,float)):return None if (type(a) is type(b) and a==b) else False
 if isinstance(a,str) and isinstance(b,str):
  if a==b:return None
  na,nb=_norm_text(a),_norm_text(b)
  if na==nb:return 'os-text'
  if _norm_path(na)==_norm_path(nb):return 'path'
  return False
 if isinstance(a,(bytes,bytearray)) and isinstance(b,(bytes,bytearray)):return None if bytes(a)==bytes(b) else False
 return None if (a is None and b is None) else False


_HEX16=re.compile(r'^[0-9a-f]{16}$')


def _hexf(d):
 """M 言語の試験の答えは、浮動小数を {'f': '<IEEE754 の 16 桁の 16 進>'} で持つ。その形なら値を返す。"""
 if isinstance(d,dict) and set(d)=={'f'} and isinstance(d['f'],str) and _HEX16.match(d['f']):
  import struct
  return struct.unpack('>d',bytes.fromhex(d['f']))[0]
 return None


def _fold_key(k):return _norm_path(_norm_text(str(k)))


def diff(a,b,rel=REL_TOL,abs_=ABS_TOL,path='$',out=None):
 """a と b の差の一覧 [{path,kind,a,b}]。kind は 'float'・'os-text'・'path'（許しで同じ。ok=True）か 'mismatch'（違う。ok=False）。
 辞書は鍵の集合が同じ、並びは長さと順番が同じ、でなければ違う（入れ子は再帰）。"""
 if out is None:out=[]
 fa,fb=_hexf(a),_hexf(b)
 if fa is not None and fb is not None:
  # 実測（PR #255 の Windows CI）: Number.Sin(2.5)・fsum 系で最後の 1 ビットが libm で違う（3fe326af0dcfcab0 と …b1 など）
  if a['f']==b['f']:return out
  out.append({'path':path,'kind':'float','ok':_num_ok(fa,fb,rel,abs_),'a':a['f'],'b':b['f'],'note':'16 進の浮動小数'})
  if not out[-1]['ok']:out[-1]['kind']='mismatch'
  return out
 if isinstance(a,dict) and isinstance(b,dict):
  if set(a)!=set(b):
   # 鍵がパス（ファイルの並びの控え）で、区切りだけ違うときは、鍵をそろえて中身を比べる（実測: PublishParityTest の snapshot の鍵 'pub\\出力.sqlite3' と 'pub/出力.sqlite3'）
   ka={_fold_key(k):k for k in a};kb={_fold_key(k):k for k in b}
   if len(ka)==len(a) and len(kb)==len(b) and set(ka)==set(kb):
    for fk in ka:
     if ka[fk]!=kb[fk]:out.append({'path':f'{path}.{fk}','kind':'path','ok':True,'a':str(ka[fk]),'b':str(kb[fk]),'note':'鍵のパス区切り'})
     diff(a[ka[fk]],b[kb[fk]],rel,abs_,f'{path}.{fk}',out)
    return out
   out.append({'path':path,'kind':'mismatch','ok':False,'a':sorted(map(str,set(a)-set(b)))[:8],'b':sorted(map(str,set(b)-set(a)))[:8],'note':'鍵の集合が違う'});return out
  for k in a:diff(a[k],b[k],rel,abs_,f'{path}.{k}',out)
  return out
 if isinstance(a,(list,tuple)) and isinstance(b,(list,tuple)):
  if len(a)!=len(b):
   out.append({'path':path,'kind':'mismatch','ok':False,'a':f'長さ {len(a)}','b':f'長さ {len(b)}','note':'並びの長さが違う'});return out
  for i,(x,y) in enumerate(zip(a,b)):diff(x,y,rel,abs_,f'{path}[{i}]',out)
  return out
 if isinstance(a,(dict,list,tuple)) or isinstance(b,(dict,list,tuple)):
  out.append({'path':path,'kind':'mismatch','ok':False,'a':_brief(a),'b':_brief(b),'note':'形が違う'});return out
 r=_leaf(a,b,rel,abs_)
 if r is None:return out
 out.append({'path':path,'kind':r or 'mismatch','ok':bool(r),'a':_brief(a),'b':_brief(b)})
 if not r and a==b:out[-1]['eq']=True   # 型だけ違って == では同じ（100 と 100.0）。下の blocking を見る
 return out


def blocking(ds):
 """試験を落とす差だけを返す。許しは == をゆるめるための物なので、== で同じ葉（eq。100 と 100.0 など）は落とさない。
 実測（PR #259 の Windows CI）: 同じ辞書の別の所に区切りの差があると、== なら通る percent の 100 と 100.0 まで落ちていた。
 same は型の違いも別物とする（型まで確かめたい所で使う）。"""
 return [d for d in ds if not d['ok'] and not d.get('eq')]


def same(a,b,rel=REL_TOL,abs_=ABS_TOL):
 """許しを掛けて同じか（救えない差が 1 つも無い）。"""
 return all(d['ok'] for d in diff(a,b,rel,abs_))


def loose_equal(a,b):
 """== のかわりに使う（assertEqual を通らない比べ方の場所用）。写しを使った試験の中で、Linux 以外（か tolerant）のときだけ、許し付きで比べる。"""
 return a==b or (gold_in_test() and tolerant_mode() and not blocking(diff(a,b)))


def _brief(v,n=700):
 s=v if isinstance(v,str) else repr(v)
 return s if len(s)<=n else s[:n]+f'…（{len(s)} 字）'


# ---- 試験への取り付け（assertEqual を、写しを使った試験の中でだけ許し付きにする） ----
_TL=threading.local()
_ORIG={}
_REPORT_N=[0]
REPORT_MAX=3000


def tolerant_mode():
 m=os.environ.get('DATARELAY_GOLDEN_COMPARE','')
 if m=='tolerant':return True
 if m=='exact':return False
 return not sys.platform.startswith('linux')


def mark_gold():
 """この試験は写した答えを使った（以後の assertEqual は許し付き）。golden.use_gold が写しを使うと答えたとき呼ぶ。"""
 _TL.gold=True


def current_test():return getattr(_TL,'test',None)


def gold_in_test():return getattr(_TL,'gold',False)


def _write(rec):
 p=os.environ.get('DATARELAY_GOLDEN_REPORT')
 if not p or _REPORT_N[0]>=REPORT_MAX:return
 _REPORT_N[0]+=1
 with open(p,'a',encoding='utf-8') as f:f.write(json.dumps(rec,ensure_ascii=False)+'\n')


def _assert_equal(self,first,second,msg=None):
 try:
  return _ORIG['assertEqual'](self,first,second,msg)
 except AssertionError:
  if not gold_in_test():raise
  ds=diff(first,second)
  if not ds:raise   # この比べ方では差が見つからない（型の違いなど。元の失敗のまま）
  bad=blocking(ds)
  for d in ds:
   _write(dict(d,test=self.id(),platform=sys.platform))
   if os.environ.get('DATARELAY_GOLDEN_ECHO')=='1' and (not d['ok'] or d['kind'] in ('float','os-text')):   # CI のログに全文を残す（artifact は取れないことがある）
    sys.stderr.write('GOLDEN-DIFF '+json.dumps(dict(d,test=self.id()),ensure_ascii=False)+'\n')
  if not bad:return   # 許しで救えた
  if os.environ.get('DATARELAY_GOLDEN_COLLECT')=='1':return   # 集める回: 書いて先へ
  raise


def _run(self,result=None):
 _TL.gold=False;_TL.test=getattr(self,'_testMethodName',None)
 try:return _ORIG['run'](self,result)
 finally:_TL.test=None


def install():
 """TestCase.assertEqual・run を差し替える（1 回だけ）。"""
 if _ORIG:return
 _ORIG['assertEqual']=unittest.TestCase.assertEqual;_ORIG['run']=unittest.TestCase.run
 unittest.TestCase.assertEqual=_assert_equal;unittest.TestCase.run=_run


def uninstall():
 if not _ORIG:return
 unittest.TestCase.assertEqual=_ORIG['assertEqual'];unittest.TestCase.run=_ORIG['run'];_ORIG.clear()


def install_if_needed():
 if tolerant_mode():install()


def read_rows(path):
 if not os.path.exists(path):return []
 with open(path,encoding='utf-8') as f:return [json.loads(l) for l in f if l.strip()]


def summarize(path):
 """DATARELAY_GOLDEN_REPORT の行を、種類ごとにまとめる。救えない差があれば 1 を返す。"""
 rows=read_rows(path)
 by={}
 for r in rows:by.setdefault((r['kind'],r['test'].split('.')[-2] if r['test'].count('.')>=2 else r['test']),[]).append(r)
 print(f'差 {len(rows)} 件（許しで救えた {sum(1 for r in rows if r["ok"])}・救えない {sum(1 for r in rows if not r["ok"])}）')
 for (k,f),rs in sorted(by.items()):
  print(f'- {k} / {f}: {len(rs)} 件。例: {rs[0]["test"]} {rs[0]["path"]} 写し/実={rs[0]["a"]!r} | {rs[0]["b"]!r}')
 for r in [r for r in rows if not r['ok']][:60]:print('  救えない:',json.dumps(r,ensure_ascii=False)[:900])
 return 1 if any(not r['ok'] for r in rows) else 0


if __name__=='__main__' and len(sys.argv)>=3 and sys.argv[1]=='summarize':sys.exit(summarize(sys.argv[2]))
