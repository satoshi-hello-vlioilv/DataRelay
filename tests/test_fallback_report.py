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


class ShadowReportTest(unittest.TestCase):
 def test_core_only_routes_are_not_compared(self):
  """Python 側の受け口を消した（core-only）ルートは、比べる相手が無い。route_plan の core-only と、core の shadow.rs の CORE_ONLY が揃っていること。"""
  import json,re
  plan=json.loads((ROOT/'migration'/'route_plan.json').read_text(encoding='utf-8'));routes=plan.get('routes',plan)
  only={k.split(' ',1)[1].split('/<')[0] for k,v in routes.items() if isinstance(v,dict) and v.get('to')=='core-only'}
  src=(ROOT/'desktop'/'core'/'src'/'shadow.rs').read_text(encoding='utf-8')
  listed=set(re.findall(r'"(/api/[^"]+)"',re.search(r'pub const CORE_ONLY: &\[&str\] =\s*&\[(.*?)\];',src,re.S).group(1)))
  self.assertEqual(listed,only)

 def test_parse_shadow(self):
  def m(pid,kind,route,count,detail=''):return f'2026-12-07 09:00:00,000 [INFO] [pid {pid}] SHADOW_{kind} route={route} count={count}'+(f' {detail}' if detail else '')
  s=fr.parse_shadow([m(1,'MATCH','GET /api/config',1),m(1,'MATCH','GET /api/config',100),m(2,'MATCH','GET /api/config',1),
                     m(1,'DIFF','POST /api/m-query/preview',1,'path=$.rows[2].a rust=1 python=2'),m(1,'DIFF','POST /api/m-query/preview',2,'path=other rust=1 python=2'),
                     '[pid 1] SHADOW_MATCH 形が違う'])
  self.assertEqual(s['GET /api/config'],{'match':101,'diff':0,'first':''})
  self.assertEqual(s['POST /api/m-query/preview']['diff'],2)
  self.assertEqual(s['POST /api/m-query/preview']['first'],'path=$.rows[2].a rust=1 python=2','最初の食い違いを残す')

 def test_report_shows_shadow_section(self):
  shadow={'GET /api/a':{'match':500,'diff':0,'first':''},'GET /api/b':{'match':3,'diff':2,'first':'path=$.x rust=1 python=2'}}
  text='\n'.join(fr.report({},{'routes':{}},shadow))
  self.assertIn('4. 並べて比べた結果（2 種）― 食い違った 1 種・食い違い無し 1 種',text)
  self.assertIn('食い違い     2 回 / 一致     3 回  GET /api/b',text);self.assertIn('最初: path=$.x rust=1 python=2',text)
  self.assertIn('食い違い無し  一致   500 回  GET /api/a',text)
  self.assertNotIn('4. 並べて',"\n".join(fr.report({},{'routes':{}})),'比べていなければ、この節は出さない')

 def test_parse_workers(self):
  def w(pid,mode,by,count):return f'2026-12-07 09:00:00,000 [INFO] [pid {pid}] WORKER_SPAWN mode={mode} by={by} count={count}'
  s=fr.parse_workers([w(1,'job','python',1),w(1,'job','python',100),w(2,'job','python',1),w(1,'local','python',3),w(1,'job','rust',2),
                      '[pid 1] WORKER_SPAWN 形が違う'])
  self.assertEqual(s,{('job','python'):101,('local','python'):3,('job','rust'):2},'プロセスごとの最後の値を足す')

 def test_report_shows_worker_section(self):
  workers={('job','python'):101,('job','rust'):2,('local','python'):3,('split_part','rust'):5}
  text='\n'.join(fr.report({},{'routes':{}},None,workers))
  self.assertIn('5. 起こされたワーカー（3 種）― Python のワーカーで動いた種類 2 種',text)
  self.assertIn('Python    101 回 / Rust      2 回  job',text);self.assertIn('Python      3 回 / Rust      0 回  local',text)
  self.assertIn('Python      0 回 / Rust      5 回  split_part',text)
  self.assertNotIn('5. 起こされた','\n'.join(fr.report({},{'routes':{}})),'ワーカーの記録を読んでいなければ、この節は出さない')
  self.assertIn('記録に出ていません','\n'.join(fr.report({},{'routes':{}},None,{})))


if __name__=='__main__':
 unittest.main()
