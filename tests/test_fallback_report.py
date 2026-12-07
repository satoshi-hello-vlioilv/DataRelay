"""Python へ回った問い合わせの集計（desktop/tools/fallback_report.py）の試験。記録の読み方・プロセスごとの数え直し・表の突き合わせ。
実行: python -m unittest tests.test_fallback_report -v
"""
import importlib.util,os,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parents[1]
spec=importlib.util.spec_from_file_location('fallback_report',ROOT/'desktop'/'tools'/'fallback_report.py')
fr=importlib.util.module_from_spec(spec);spec.loader.exec_module(fr)


def line(pid,method,route,kind,count):
 return f'2026-12-07 09:00:00,000 [INFO] [pid {pid}] FALLBACK_TO_PYTHON method={method} route={route} kind={kind} count={count}'


class FallbackReportTest(unittest.TestCase):
 def test_parse_sums_last_count_per_process(self):
  lines=[line(1,'GET','/api/a','passed',1),line(1,'GET','/api/a','passed',100),line(1,'GET','/api/a','passed',200),
         line(2,'GET','/api/a','passed',1),line(2,'POST','/api/a','passed',1),line(2,'GET','/api/b/5','unported',1),
         '2026-12-07 [INFO] [pid 1] 別の行','FALLBACK_TO_PYTHON と書いてあるが形が違う']
  c=fr.parse(lines)
  self.assertEqual(c[('GET','/api/a','passed')],201)       # pid1 の最後の 200 + pid2 の 1
  self.assertEqual(c[('POST','/api/a','passed')],1)
  self.assertEqual(c[('GET','/api/b/5','unported')],1)
  self.assertEqual(len(c),3)

 def test_pattern_matches_ids(self):
  rx=fr.pattern_re('/api/release/<kind>/x.y')
  self.assertTrue(rx.match('/api/release/abc/x.y'));self.assertFalse(rx.match('/api/release/a/b/x.y'));self.assertFalse(rx.match('/api/release/abc/xzy'))

 def test_report_sections(self):
  plan={'routes':{'GET /api/old':{'to':'python'},'GET /api/item/<id>':{'to':'python'},'POST /api/never':{'to':'python'},'GET /api/moved':{'to':'core'}}}
  counts=fr.parse([line(1,'GET','/api/old','unported',3),line(1,'GET','/api/item/7','unported',1),line(1,'GET','/api/moved','passed',2)])
  text='\n'.join(fr.report(counts,plan))
  self.assertIn('3 回  GET /api/old  [表に無い]',text);self.assertIn('2 回  GET /api/moved  [表にあるが回した]',text)
  self.assertIn('移したルートで、実際に Python へ回った物（1 種）',text)
  tail=text.split('3. まだ Python')[1]
  self.assertIn('POST /api/never',tail);self.assertNotIn('GET /api/old',tail);self.assertNotIn('/api/item/<id>',tail)
  self.assertIn('（1 本）',tail)

 def test_empty(self):
  text='\n'.join(fr.report({},{'routes':{'GET /a':{'to':'python'}}}))
  self.assertIn('記録に出ていません',text);self.assertIn('なし',text);self.assertIn('GET /a',text)

 def test_real_plan_loads(self):
  import json
  plan=json.loads((ROOT/'migration'/'route_plan.json').read_text(encoding='utf-8'))
  text='\n'.join(fr.report({},plan))
  n=sum(1 for v in plan.get('routes',plan).values() if isinstance(v,dict) and v.get('to')=='python')
  self.assertIn(f'{n} 本のうち',text)


if __name__=='__main__':
 unittest.main()
