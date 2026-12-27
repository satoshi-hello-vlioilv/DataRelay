"""アイコンと、窓の背景の色の静的な確かめ。

- アイコン（desktop/icons/icon.ico）は、100〜200% の画面で Windows が使う大きさ（125% の 20・30・60 を含む）をそれぞれ原寸で持ち、
  36px 以下は行を省いた太い版（大きい版を縮めた物ではない）。通知領域の物（desktop/icons/px）は、同じ大きさの同じ絵
- 窓・起動画面・本画面の背景は、同じ 1 色（画面が出るまでのあいだに、色が跳ばない）
実行: python -m unittest tests.test_brand -v
"""
import re,struct,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
ICO=ROOT/'desktop'/'icons'/'icon.ico'
SPLASH=(ROOT/'desktop'/'server'/'ui'/'splash.html').read_text(encoding='utf-8')


def ico_sizes(path):
 """ICO の見出しから、入っているフレームの大きさ（0 は 256）。"""
 b=path.read_bytes()
 _,kind,n=struct.unpack('<HHH',b[:6])
 assert kind==1,'ICO ではありません'
 return sorted((w or 256) for w,_h,*_ in (struct.unpack('<BBBBHHII',b[6+16*i:22+16*i]) for i in range(n)))


class WindowColorTest(unittest.TestCase):
 def test_the_window_opens_in_the_color_of_the_screen(self):
  main=(ROOT/'desktop'/'server'/'src'/'window.rs').read_text(encoding='utf-8')
  win=re.search(r'background_color\(tauri::window::Color\(0x(\w\w), 0x(\w\w), 0x(\w\w)',main);self.assertTrue(win,'窓の背景色が見つからない')
  css=(ROOT/'static'/'app.css').read_text(encoding='utf-8')
  self.assertRegex(css,r':root\{[^}]*background:var\(--page\)')
  step=re.search(r'--page:var\(--(\w+)\)',css)[1]
  page=re.search(rf'--{step}:#(\w{{6}})',css)[1];self.assertEqual(page,''.join(win.groups()))
  self.assertIn(f'background:#{page}',re.search(r'#boot\{[^}]*\}',SPLASH)[0])


class SplashTest(unittest.TestCase):
 def test_it_never_blocks_the_screen(self):
  """下の画面を押せなくしない・動きを減らす設定に従う・スクリプトを持たない（画面の守り CSP のもとで動く）。"""
  self.assertIn('pointer-events:none',re.search(r'#boot\{[^}]*\}',SPLASH)[0])
  self.assertIn('prefers-reduced-motion:reduce',SPLASH);self.assertNotIn('<script',SPLASH)
  js=(ROOT/'static'/'app.js').read_text(encoding='utf-8')
  # 読み込みに失敗しても、起動画面を残さない
  self.assertIn('init().finally(()=>{shown=showScreen()})',js)

 def test_only_one_picture(self):
  """絵は 1 か所にだけ書く（index.html に写さない）。"""
  self.assertNotIn('id="boot"',(ROOT/'templates'/'index.html').read_text(encoding='utf-8'))


class IconTest(unittest.TestCase):
 def test_ico_has_every_size_windows_uses(self):
  self.assertEqual(ico_sizes(ICO),[16,20,24,30,32,36,40,48,60,64,72,80,96,128,256])
  self.assertEqual(ico_sizes(ROOT/'static'/'favicon.ico'),[16,20,24,32,48])

 def test_small_frames_are_drawn_bold(self):
  """36px 以下は、行を省いた太い版。大きい版の縮小なら、行が潰れて点になる。"""
  try:from PIL import Image
  except Exception:self.skipTest('Pillow がありません')
  im=Image.open(ICO)
  im.size=(32,32);small=im.convert('RGBA')
  im.size=(256,256);big=im.convert('RGBA').resize((32,32),Image.LANCZOS)
  diff=sum(abs(a-b) for p,q in zip(small.getdata(),big.getdata()) for a,b in zip(p,q))
  self.assertGreater(diff,32*32*4*8,'32px が大きい版を縮めただけになっている')
  for px in (16,20,24,32,40,48):
   im=Image.open(ICO);im.size=(px,px)
   shell=Image.open(ROOT/'desktop'/'icons'/'px'/f'{px}.png').convert('RGBA');self.assertEqual(shell.size,(px,px))
   self.assertLess(max(abs(a-b) for p,q in zip(im.convert('RGBA').getdata(),shell.getdata()) for a,b in zip(p,q) if p[3]>200),3,f'{px}: 通知領域の絵が、exe のアイコンと違う')

 def test_favicon_keeps_the_shape_of_the_icon(self):
  svg=(ROOT/'static'/'favicon.svg').read_text(encoding='utf-8')
  # 形の決め手: 藍の地・D の形の走路（まっすぐ→半円→まっすぐ→閉じる）・だいだいのバトン
  self.assertIn('fill="#3c58b4"',svg);self.assertRegex(svg,r'd="M[\d. ]+H[\d.]+A[^"]+H[\d.]+Z"[^>]*stroke="#fff"');self.assertRegex(svg,r'stroke="#ff8a35"')


if __name__=='__main__':unittest.main()
