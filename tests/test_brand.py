"""アイコンと、窓の背景の色の静的な確かめ。

- アイコン（desktop/icons/icon.ico）は、125% の画面で Windows が使う大きさ（20・40 を含む）をそれぞれ持ち、
  32px 以下は太い版（大きい版を縮めた物ではない）。画面のタブのアイコン（static/favicon.svg）は窓のアイコンと同じ形
- 窓の背景は、画面の背景と同じ 1 色（画面が出るまでのあいだに、色が跳ばない）
実行: python -m unittest tests.test_brand -v
"""
import re,struct,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
ICO=ROOT/'desktop'/'icons'/'icon.ico'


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
  self.assertEqual(re.search(rf'--{step}:#(\w{{6}})',css)[1],''.join(win.groups()))


class IconTest(unittest.TestCase):
 def test_ico_has_every_size_windows_uses(self):
  self.assertEqual(ico_sizes(ICO),[16,20,24,32,40,48,64,128,256])

 def test_small_frames_are_drawn_bold(self):
  """32px 以下は太い版（窓の枠の無い形）。大きい版の縮小なら、16px で表の線が潰れる。"""
  try:from PIL import Image
  except Exception:self.skipTest('Pillow がありません')
  im=Image.open(ICO)
  im.size=(32,32);small=im.convert('RGBA')
  im.size=(256,256);big=im.convert('RGBA').resize((32,32),Image.LANCZOS)
  diff=sum(abs(a-b) for p,q in zip(small.getdata(),big.getdata()) for a,b in zip(p,q))
  self.assertGreater(diff,32*32*4*8,'32px が大きい版を縮めただけになっている')

 def test_favicon_keeps_the_shape_of_the_icon(self):
  svg=(ROOT/'static'/'favicon.svg').read_text(encoding='utf-8')
  # 形の決め手（表と送り出す矢印）
  for part in ('M162 90L208 128L162 166','M60 120h92M60 146h92M60 172h64'):
   self.assertIn(part,svg)


if __name__=='__main__':unittest.main()
