"""画面の色の決まりの静的な確かめ（static/app.css の先頭の表）。

- 色は表の値だけを使う（#rrggbb・rgb() を、ほかの規則や画面の JS に直に書かない）。グラフの系列の色（CHART_COLORS）は別の決まり
- 使っている名前は、すべて表にある（打ち間違えた var(--…) は、色が消えて初めて気づくため）
- 字に使う濃さ（600 以上）は、白・25・50 の地の上で読める（コントラスト比 4.5 以上）。塗り（600）の上の白い字も同じ
- 隣り合う意味（押せる・成功・注意・失敗・未実行）の印の色は、互いに見分けられる（色差 20 以上。画面では必ず言葉か印を添え、色だけに頼らない）
実行: python -m unittest tests.test_palette -v
"""
import re,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
APP=(ROOT/'static'/'app.css').read_text(encoding='utf-8')
SERVER=(ROOT/'desktop'/'server'/'ui'/'server.css').read_text(encoding='utf-8')
TABLE=APP[:APP.index('\n}\n')]
ROLES='nagwrp'


def bare(css):
 """コメントと文字列・url() を除いた本文。"""
 return re.sub(r'/\*.*?\*/|url\([^)]*\)|"[^"]*"',' ',css,flags=re.S)


def palette():
 out={k:'#'+v for k,v in re.findall(r'--([a-z]\d+):#(\w{6});',TABLE)}
 out['n0']='#ffffff';return out


def lum(h):
 f=lambda c:c/12.92 if c<=.04045 else ((c+.055)/1.055)**2.4
 r,g,b=(f(int(h[i:i+2],16)/255) for i in (1,3,5));return .2126*r+.7152*g+.0722*b


def contrast(a,b):
 a,b=sorted((lum(a),lum(b)));return (b+.05)/(a+.05)


def lab(h):
 """CIE Lab（見え方の差に近い座標。10 で違いに気づき、20 で別の色に見える）。"""
 f=lambda c:c/12.92 if c<=.04045 else ((c+.055)/1.055)**2.4
 r,g,b=(f(int(h[i:i+2],16)/255) for i in (1,3,5))
 x,y,z=((.4124*r+.3576*g+.1805*b)/.9505,.2126*r+.7152*g+.0722*b,(.0193*r+.1192*g+.9505*b)/1.089)
 t=lambda v:v**(1/3) if v>.008856 else 7.787*v+16/116
 return 116*t(y)-16,500*(t(x)-t(y)),200*(t(y)-t(z))


class PaletteTest(unittest.TestCase):
 def test_colors_are_written_only_in_the_table(self):
  for name,css in (('app.css',APP[len(TABLE):]),('server.css',SERVER)):
   css=re.sub(r'(^|[}\s,>+~])#[\w-]+(?=[^{};]*\{)',' ',bare(css))   # 選び方（#id）を除く
   self.assertEqual(re.findall(r'#[0-9a-fA-F]{3,8}\b|\brgba?\([^)]*\)',css),[],f'{name}: 色は表の名前（var(--…)）で書く')
  for f in [ROOT/'static'/'app.js',ROOT/'static'/'data-map.js',*sorted((ROOT/'desktop'/'server'/'ui').glob('*.js'))]:
   js=re.sub(r'CHART_COLORS=\[[^\]]*\]','',f.read_text(encoding='utf-8'))
   self.assertEqual(re.findall(r'(?:color|background|border|fill|stroke)[^;"\'`\n]{0,24}#[0-9a-fA-F]{3,6}\b',js),[],f'{f.name}: 色は表の名前で書く')

 def test_every_name_in_use_is_in_the_table(self):
  used=set(re.findall(r'var\(--([nagwrp]\d+|f-\d+|rad-\w+)\)',APP+SERVER))
  self.assertEqual(sorted(used-set(re.findall(r'--([a-z][\w-]*):',TABLE))),[])

 def test_text_is_readable_on_the_light_steps(self):
  p=palette();self.assertEqual({k[0] for k in p},set(ROLES))
  for r in ROLES:
   for step in ('600','700','800','900'):
    for ground in ('n0','n25',r+'50','n50'):
     self.assertGreaterEqual(contrast(p[r+step],p[ground]),4.5,f'{r+step} の字が {ground} の上で薄い')

 def test_marks_of_different_meanings_differ(self):
  p=palette();marks=[r+'500' for r in 'agwrp']
  for i,a in enumerate(marks):
   for b in marks[i+1:]:
    self.assertGreater(sum((x-y)**2 for x,y in zip(lab(p[a]),lab(p[b])))**.5,20,f'{a} と {b} が似ている')

 def test_kinds_of_data_differ(self):
  """データマップの 3 色。隣り合っても、別の物に見える。"""
  k=re.findall(r'--kind-\d:(#\w{6});',TABLE);self.assertEqual(len(k),3)
  for a,b in ((0,1),(0,2),(1,2)):self.assertGreater(sum((x-y)**2 for x,y in zip(lab(k[a]),lab(k[b])))**.5,40,(k[a],k[b]))


if __name__=='__main__':unittest.main()
