"""Python へ回った問い合わせの集計（Python の片付けの根拠）。

窓は、Rust が答えなかった /api/ の問い合わせを、行き先ごとに数えて app.log に残す
（`FALLBACK_TO_PYTHON method=GET route=/api/x kind=unported|passed count=N`。最初の 1 回と、その後は 100 回ごと）。
  kind=unported … 表に無いルート（まだ Rust へ移していない）
  kind=passed   … 表にあるルートが、Rust では決められないと判断して回した
これを読んで、次を出す。
  1. 実際に Python へ回ったルート（回数の多い順）
  2. 移したはずのルートで、実際に Python へ回った物（Rust が決められない形が、実際の利用で起きた）
  3. まだ Python が受け持つはずのルートのうち、記録に一度も出なかった物（使われていない。消す候補だが、これだけで消す根拠にはしない）
  4. 並べて比べた結果（DATARELAY_SHADOW=1 で起動したときだけ）: ルートごとの一致の回数と、食い違った回数・最初の食い違いの場所
     （`SHADOW_MATCH route=GET /api/x count=N`・`SHADOW_DIFF route=… count=N path=$.a rust=… python=…`）
     食い違いが 0 のまま十分な回数を重ねたルートは、Rust を既定にしてよい根拠になる
使い方: python desktop/tools/fallback_report.py <app.log ...> [--plan migration/route_plan.json]
        （app.log は <このPC>\\logs\\app.log と、付け替えた古い app.log.1 など）
"""
import argparse,json,re,sys
from pathlib import Path

SHADOW=re.compile(r'\[pid (?P<pid>\d+)\] SHADOW_(?P<kind>MATCH|DIFF) route=(?P<route>.+?) count=(?P<count>\d+)(?: (?P<detail>path=.*))?$')
LINE=re.compile(r'\[pid (?P<pid>\d+)\] FALLBACK_TO_PYTHON method=(?P<method>\S+) route=(?P<route>\S+) kind=(?P<kind>\S+) count=(?P<count>\d+)')


def parse(lines):
 """→ {(method,route,kind): 回数}。数はプロセスごとの最後の値を足す（再起動で数え直すため）。"""
 last={}
 for ln in lines:
  m=LINE.search(ln)
  if m:last[(m['pid'],m['method'],m['route'],m['kind'])]=max(last.get((m['pid'],m['method'],m['route'],m['kind']),0),int(m['count']))
 out={}
 for (pid,method,route,kind),n in last.items():out[(method,route,kind)]=out.get((method,route,kind),0)+n
 return out


def parse_shadow(lines):
  """→ {route: {'match': 回数, 'diff': 回数, 'first': 最初の食い違い}}。数はプロセスごとの最後の値を足す。"""
  last={}
  first={}
  for ln in lines:
    m=SHADOW.search(ln)
    if not m:continue
    key=(m['pid'],m['route'],m['kind'].lower())
    last[key]=max(last.get(key,0),int(m['count']))
    if m['kind']=='DIFF' and m['route'] not in first and m['detail']:first[m['route']]=m['detail']
  out={}
  for (pid,route,kind),n in last.items():
    r=out.setdefault(route,{'match':0,'diff':0,'first':first.get(route,'')})
    r[kind]+=n
  return out


def pattern_re(pattern):
 return re.compile('^'+re.sub(r'<[^>]+>','[^/]+',re.escape(pattern).replace('\\<','<').replace('\\>','>'))+'$')


def report(counts,plan,shadow=None):
 """→ 文字の並び。plan は migration/route_plan.json の中身。shadow は parse_shadow の答え。"""
 routes=plan.get('routes',plan)
 python=sorted(k for k,v in routes.items() if isinstance(v,dict) and v.get('to')=='python')
 out=[]
 hits=sorted(counts.items(),key=lambda kv:-kv[1])
 out.append(f'1. 実際に Python へ回ったルート（{len(hits)} 種）')
 for (method,route,kind),n in hits:out.append(f'   {n:6d} 回  {method} {route}  [{"表に無い" if kind=="unported" else "表にあるが回した" if kind=="passed" else kind}]')
 if not hits:out.append('   （記録に出ていません）')
 passed=[(k,n) for k,n in hits if k[2]=='passed']
 out.append(f'2. 移したルートで、実際に Python へ回った物（{len(passed)} 種）― Rust が決められない形が、実際の利用で起きた')
 for (method,route,kind),n in passed:out.append(f'   {n:6d} 回  {method} {route}')
 if not passed:out.append('   なし')
 res=[(k,pattern_re(k.split(' ',1)[1])) for k in python]
 seen={(m,r) for (m,r,_k) in counts}
 unseen=[k for k,rx in res if not any(k.split(' ',1)[0]==m and rx.match(r) for (m,r) in seen)]
 out.append(f'3. まだ Python が受け持つ {len(python)} 本のうち、記録に一度も出なかった物（{len(unseen)} 本）')
 for k in unseen:out.append('   '+k)
 if shadow:
  bad=sorted((r for r,v in shadow.items() if v['diff']),key=lambda r:-shadow[r]['diff'])
  good=sorted((r for r,v in shadow.items() if not v['diff']),key=lambda r:-shadow[r]['match'])
  out.append(f'4. 並べて比べた結果（{len(shadow)} 種）― 食い違った {len(bad)} 種・食い違い無し {len(good)} 種')
  for r in bad:out.append(f"   食い違い {shadow[r]['diff']:5d} 回 / 一致 {shadow[r]['match']:5d} 回  {r}\n        最初: {shadow[r]['first']}")
  for r in good:out.append(f"   食い違い無し  一致 {shadow[r]['match']:5d} 回  {r}")
 return out


def main(argv=None):
 ap=argparse.ArgumentParser(description=__doc__.split('\n')[0]);ap.add_argument('logs',nargs='+');ap.add_argument('--plan',default=str(Path(__file__).resolve().parents[2]/'migration'/'route_plan.json'))
 a=ap.parse_args(argv)
 lines=[]
 for p in a.logs:lines+=Path(p).read_text(encoding='utf-8',errors='replace').splitlines()
 plan=json.loads(Path(a.plan).read_text(encoding='utf-8'))
 print('\n'.join(report(parse(lines),plan,parse_shadow(lines))))


if __name__=='__main__':main()
