"""GET /favicon.ico（desktop/core/src/favicon.rs）が、static\\favicon.ico → static\\favicon.svg → アプリの直下の favicon.ico の順に、
最初にある物を返すか。どれも無ければ 404（空）。
実行: python -m unittest tests.test_rust_favicon -v
"""
import json,pathlib,subprocess,tempfile,unittest

from tests.test_rust_parity import core_exe

FILES={'static/favicon.ico':'ICO','static/favicon.svg':'<svg/>','favicon.ico':'ROOT'}


class FaviconTest(unittest.TestCase):
 def ask(self,names):
  with tempfile.TemporaryDirectory() as t:
   for n in names:
    p=pathlib.Path(t)/n;p.parent.mkdir(parents=True,exist_ok=True);p.write_text(FILES[n],encoding='utf-8')
   r=subprocess.run([str(core_exe()),'answer','--base',t],input=json.dumps({'method':'GET','path':'/favicon.ico','query':'','body':''})+'\n',capture_output=True,text=True,encoding='utf-8',timeout=60)
   self.assertEqual(r.returncode,0,r.stderr[-500:]);a=json.loads(r.stdout)
   return a['status'],a['body']

 def test_order_of_candidates(self):
  names=list(FILES)
  for i,n in enumerate(names):self.assertEqual(self.ask(names[i:]),(200,FILES[n]))
  self.assertEqual(self.ask([]),(404,''))


if __name__=='__main__':
 unittest.main()
