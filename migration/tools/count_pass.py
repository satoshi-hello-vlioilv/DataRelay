"""Rust の core にある「Python へ回す」分岐（Pass・Unsure・Reply::pass）を、形ごとに数える（migration/PASS_INVENTORY.md の数の元）。

実行: python migration/tools/count_pass.py [--reasons]
- 試験の節（#[cfg(test)] 以降）と、説明の行（//）は数えない。
- --reasons は、行の終わりに理由の説明（//）が付いた分岐を、ファイル:行つきで出す（理由が分かる分岐だけ。ほかは理由が書かれていない）。
"""
import collections,pathlib,re,sys

CORE=pathlib.Path(__file__).resolve().parents[2]/'desktop'/'core'/'src'
FORMS=[
 ('Err(Pass) を直接返す',r'Err\(Pass\)'),
 ('.ok_or(Pass)（無いときに回す）',r'ok_or\(Pass\)|ok_or_else\(\|\|\s*Pass\)'),
 ('Reply::pass()（受け口が回す）',r'Reply::pass\(\)'),
 ('Unsure（読み方が決まらない値）',r'\bUnsure\b'),
 ('map_err(..Pass)・=> Pass など',r'map_err\([^)]*Pass|=> Pass\b'),
 ('その他の Pass（型・use・引数・戻り値の型）',r'\bPass\b'),
]

def code_lines():
 for p in sorted(CORE.rglob('*.rs')):
  src=p.read_text(encoding='utf-8');i=src.find('#[cfg(test)]')
  for n,l in enumerate((src if i<0 else src[:i]).splitlines(),1):
   if l.strip().startswith('//') or not re.search(r'\bPass\b|\bUnsure\b|Reply::pass',l):continue
   yield p.relative_to(CORE).as_posix(),n,l

def main():
 forms=collections.Counter();files=collections.Counter();reasons=[]
 for f,n,l in code_lines():
  files[f]+=1
  for name,rx in FORMS:
   if re.search(rx,l):forms[name]+=1;break
  if '//' in l and not re.search(r'^\s*(use |type )',l):reasons.append((f,n,l.split('//',1)[1].strip()))
 if '--reasons' in sys.argv:
  for f,n,r in reasons:print(f'{f}:{n}: {r}')
  return
 total=sum(forms.values())
 print(f'分岐の行 {total}（{len(files)} ファイル）')
 for name,_ in FORMS:print(f'  {forms[name]:4d}  {name}')
 print(f'理由の説明が付いた行 {len(reasons)}（{round(100*len(reasons)/total,1)}%）')

if __name__=='__main__':main()
