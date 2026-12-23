"""本文が辞書でない真の値のときの、決めた失敗の答え（段 6。desktop/core/src/routes.rs の DICT_BODY_ROUTES）。

Python は `request.get_json(...) or {}` のあと、受け口の先頭の `.get` で落ちる（Flask の 500）。Rust は受け口の手前で、
同じ番号 500 の決めた答え（Reply::body_not_dict）を返す。Python の例外の文（Flask の HTML の頁）は真似られないので、文は Rust が決める。

  1. 前提: 表の道すべてで、Python は本文 `[1]`・`"abc"`・`5`・`true` に 500 を返す（同じ入力で必ず落ちる、を表の道ごとに確かめる）。
  2. 決めた答え: 同じ入力に、Rust は 500 と決めた文を返す。表から外すと（受け口の Err(Pass) に戻すと）この試験が落ちる。
  3. force の別: get_json(force=True) の道は Content-Type が JSON でなくても落ちる。silent=True の道は JSON でないと本文を読まず（空の辞書）落ちない。
     表の force の印が Python と合うことを、Content-Type: text/plain で確かめる。
  4. 偽の値（null・0・空の並び）は空の辞書として扱う。決めた答えにしない（Python が答える物は Python と同じ番号、Rust が回す物は 0）。
実行: python -m unittest tests.test_rust_nondict -v
"""
import json,os,re,sys,unittest

sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import materials  # noqa: E402
import test_rust_save as S  # noqa: E402
import test_rust_viewer as V  # noqa: E402
from test_rust_writes import ASK,NOW  # noqa: E402
from test_rust_parity import ROOT  # noqa: E402

DECIDED={'ok':False,'error':'問い合わせの本文が辞書ではありません'}
BODIES=['[1]','"abc"','5','true']
FALSY=['null','0','[]','""']


def table():
 """routes.rs の DICT_BODY_ROUTES（道筋の型・force）。試験が表を読むので、表に足せば自動で確かめられる。"""
 src=(ROOT/'desktop'/'core'/'src'/'routes.rs').read_text(encoding='utf-8')
 body=src.split('pub const DICT_BODY_ROUTES',1)[1].split('];',1)[0]
 rows=re.findall(r'\("([^"]+)", (true|false)\)',body)
 return [(p,f=='true') for p,f in rows]


def concrete(p):return re.sub(r'<[^>]+>','x',p)


class NonDictBodyTest(unittest.TestCase):
 maxDiff=None
 gold_calm=staticmethod(lambda out:materials.calm_bodies(out,lambda b:b.update({k:0 for k in ('elapsed','kept') if k in b}) if isinstance(b,dict) else None))   # 流した秒・残した件数（ほかの試験の数だけ増える）。どちらも比べない
 gold_py=True   # 段 9l: 材料の設定の写し・Python の答えを、写し取った答えで比べる（tests/materials.py）
 setUpClass=classmethod(S.SaveParityTest.setUpClass.__func__)
 tearDownClass=classmethod(S.SaveParityTest.tearDownClass.__func__)
 env,paths,py,twin,make_base=(getattr(S.SaveParityTest,k) for k in ('env','paths','py','twin','make_base'))
 rust=V.ViewerParityTest.rust

 def both(self,reqs,n):
  self.make_base('b'+n);self.twin('b'+n,n+'py',n+'rs')
  py=self.py(ASK,n+'py',json.dumps(reqs,ensure_ascii=False),NOW)
  return py,self.rust(n+'rs',reqs)

 def req(self,path,body,**k):return {'method':'POST','path':concrete(path),'body':body,**k}

 def test_table_is_big_enough_and_unique(self):
  t=table();self.assertGreaterEqual(len(t),40);self.assertEqual(len({p for p,_ in t}),len(t))
  routes=re.findall(r'\("POST", "([^"]+)"',(ROOT/'desktop'/'core'/'src'/'routes.rs').read_text(encoding='utf-8').split('#[cfg(test)]')[0])
  self.assertEqual([p for p,_ in t if p not in routes],[],'表の道は ROUTES にあること')

 def test_python_fails_and_rust_answers_the_decided_failure(self):
  rows=table();reqs=[self.req(p,b) for p,_ in rows for b in BODIES]
  py,rs=self.both(reqs,'a')
  for q,p,x in zip(reqs,py,rs):
   self.assertEqual(p['status'],500,f'前提: Python は辞書でない本文で落ちる {q["path"]} {q["body"]}')
   self.assertEqual(x['status'],500,f'Rust は決めた失敗の答え {q["path"]} {q["body"]}')
   self.assertEqual(json.loads(x['body']),DECIDED,f'{q["path"]} {q["body"]}')

 def test_force_mark_matches_python(self):
  rows=table();reqs=[self.req(p,'[1]',type='text/plain') for p,_ in rows]
  py,rs=self.both(reqs,'f')
  for (path,force),q,p,x in zip(rows,reqs,py,rs):
   if force:
    self.assertEqual(p['status'],500,f'前提: force の道は JSON でない種類でも落ちる {path}')
    self.assertEqual(json.loads(x['body']),DECIDED,path)
   else:
    self.assertNotIn(p['status'],(0,),path)
    if p['status']==500:self.fail(f'silent の道が JSON でない本文で落ちる（表の force が違うかも）: {path}')
    self.assertNotEqual(json.loads(x['body']) if x['status'] and x['body'].startswith('{') else None,DECIDED,f'silent の道は決めた答えにしない {path}')

 def test_falsy_bodies_are_not_the_decided_failure(self):
  rows=table();reqs=[self.req(p,b) for p,_ in rows for b in FALSY]
  py,rs=self.both(reqs,'z')
  for q,p,x in zip(reqs,py,rs):
   if x['status']==0:continue
   if p['status']==500 and x['status']==400:self.assertTrue(json.loads(x['body'])['error'],q['path']);continue   # 旧 Python が落ちた本文を、理由つきで断る
   self.assertEqual(x['status'],p['status'],f'偽の本文は Python と同じ番号か、回す（0）: {q["path"]} {q["body"]}')
   self.assertNotEqual(json.loads(x['body']),DECIDED,f'{q["path"]} {q["body"]}')

if __name__=='__main__':
 unittest.main()
