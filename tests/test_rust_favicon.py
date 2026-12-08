"""GET /favicon.ico（desktop/core/src/favicon.rs・段 R10）が、Python（lib/navi_web.py の favicon）と同じ結果になるか。
static\\favicon.ico → static\\favicon.svg → アプリの直下の favicon.ico の順に最初にある物を返し、どれも無ければ 404（空）。
Python の答えを字として読む試験の道具なので、アイコンの中身は字にしてある。
実行: python -m unittest tests.test_rust_favicon -v
"""
import os,sys,unittest

sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import test_rust_shortcut as SC  # noqa: E402

get=SC.get


class FaviconParityTest(SC.ShortcutParityTest):
 test_state=test_state_without_icons_and_unavailable_kinds=test_make=test_retarget_only_some_places=test_make_names_and_errors=None
 test_no_exe_and_dev=test_decline_and_remake=test_odd_bodies_go_to_python=None

 def case(self,name,files):
  def pre(shell,app,top):
   for f in ('static/favicon.ico','static/favicon.svg','favicon.ico'):
    p=app/f
    if p.exists():p.unlink()
   for f,body in files.items():
    p=app/f;p.parent.mkdir(parents=True,exist_ok=True);p.write_text(body,encoding='utf-8')
  return self.duel(name,[get('/favicon.ico')],pre=pre)[0]

 def test_order_of_candidates(self):
  self.case('fa',{'static/favicon.ico':'ICO','static/favicon.svg':'<svg/>','favicon.ico':'ROOT'})
  self.case('fb',{'static/favicon.svg':'<svg/>','favicon.ico':'ROOT'})
  self.case('fc',{'favicon.ico':'ROOT'})
  self.case('fd',{})


if __name__=='__main__':
 unittest.main()
