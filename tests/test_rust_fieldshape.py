"""本文の項目の形が違うときの、決めた失敗の答え（段 6。desktop/core/src/fieldshape.rs と routes.rs の FIELD_SHAPE_ROUTES）。

本文は辞書だが、ある項目が Python の読み方では必ず落ちる形（`dict(v or {})`・`for x in (v or [])`・`set(v or [])`・`int(v or 既定)` など）のとき、
Python は受け口の先頭近くで例外になる（Flask の 500）。Rust は受け口の手前で、同じ番号 500 の決めた答えを返す。Python の例外の文は真似られないので、
文は Rust が決める（`問い合わせの「項目」の形が正しくありません`）。

  1. 前提: 表の道・項目ごとに、落ちる値で Python は 500 を返す（落ちると決めた値は、Python で実際に落ちる物だけ）。
  2. 決めた答え: 同じ値に、Rust は 500 と決めた文（項目名つき）を返す。表から外すと（受け口の Err(Pass) に戻すと）落ちる。
  3. 落ちない値（偽の値・読める値）は、決めた答えにしない。Python は 500 にならない（ログを書き換える道は、手元の置き場で確かめられないので Rust 側だけ）。
  4. force の別は DICT_BODY_ROUTES を借りる。JSON でない種類の本文は、force の道だけ落ちる。
  5. 表と、この試験の仕様（SPEC）は同じ道・項目・形であること（表に足せば、試験も足さないと止まる）。
実行: python -m unittest tests.test_rust_fieldshape -v
"""
import json,os,re,sys,unittest

sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import materials  # noqa: E402
import test_rust_save as S  # noqa: E402
import test_rust_viewer as V  # noqa: E402
from test_rust_writes import ASK,NOW  # noqa: E402
from test_rust_parity import ROOT  # noqa: E402
from test_rust_nondict import table as dict_table,concrete  # noqa: E402

FALSY=['null','0','0.0','""','[]','{}','false']
# 形ごとの値（JSON）。fail: Python が必ず落ちる値。ok: 落ちない値（読める値）。
SHAPE={
 'Dict':{'fail':['"abc"','5','1.5','true','[1]','[[1]]','[["a"]]','["abc"]','[{"x":1}]','[[["a"],1]]'],'ok':['{"a":1}','[["a",1]]','["ab"]']},
 'HasGet':{'fail':['[1]','"abc"','5','1.5','true','[[1]]','[{"x":1}]'],'ok':['{"steps":[]}','{"a":1}']},
 'Iter':{'fail':['5','1.5','true'],'ok':['"abc"','["a",1]','{"k":1}','[1,[2]]']},
 'SetOf':{'fail':['5','1.5','true','[[1]]','[{"x":1}]','["a",["b"]]'],'ok':['["a",1,null]','"abc"','{"k":[1]}']},
 'Str':{'fail':['[1]','5','1.5','true','{"a":1}','["a"]'],'ok':['"abc"']},
 'Int':{'fail':['[1]','{"x":1}','"abc"','"5.5"','"1__0"'],'ok':['"5"','" 7 "','"1_0"','5','1.5','true','"１２"']},
}
# 道・項目・形。log は手元の置き場のログを書き換える道なので、落ちない値は Python では流さない（Rust が決めた答えにしないことだけ確かめる）。
SPEC=[
 ('/api/defaults/remove-items','names','Iter',True),
 ('/api/navigator-api/search-roots','roots','Iter',True),
 ('/api/navigator-api/scan','roots','Iter',True),
 ('/api/log/delete-lines','lines','SetOf',False),
 ('/api/log/delete-old','days','Int',False),
 ('/api/run-history/delete','ids','Iter',True),
 ('/api/alerts/ack','ids','SetOf',True),
 ('/api/m-query/repeat','columns','Iter',True),
 ('/api/post/to-query','post','HasGet',True),
 ('/api/text-preview','layout','Dict',True),
 ('/api/text-sniff','layout','Dict',True),
 ('/api/join-order','recipe','Dict',True),
 ('/api/join-keys','recipe','Dict',True),
 ('/api/join-keys','index','Int',True),
 ('/api/join-preview','recipe','Dict',True),
 ('/api/join-preview','lines','Int',True),
 ('/api/apply-path-suggestion','candidate','Str',True),
]


def field_table():
 src=(ROOT/'desktop'/'core'/'src'/'routes.rs').read_text(encoding='utf-8')
 body=src.split('pub const FIELD_SHAPE_ROUTES',1)[1].split('\n];',1)[0]
 rows=[]
 for m in re.finditer(r'\("(/api/[^"]+)", &\[(.*?)\]\)',body):
  for f,s in re.findall(r'\("([a-z_]+)", Shape::(\w+)\)',m.group(2)):rows.append((m.group(1),f,s))
 return rows


def decided(field):return {'ok':False,'error':f'問い合わせの「{field}」の形が正しくありません'}


class FieldShapeTest(unittest.TestCase):
 maxDiff=None
 gold_calm=staticmethod(lambda out:materials.calm_bodies(out,lambda b:b.update({k:0 for k in ('elapsed','kept') if k in b}) if isinstance(b,dict) else None))   # 流した秒・残した件数（ほかの試験の数だけ増える）。どちらも比べない
 gold_py=True   # 段 9l: 材料の設定の写し・Python の答えを、写し取った答えで比べる（tests/materials.py）
 setUpClass=classmethod(S.SaveParityTest.setUpClass.__func__)
 tearDownClass=classmethod(S.SaveParityTest.tearDownClass.__func__)
 env,paths,py,twin,make_base=(getattr(S.SaveParityTest,k) for k in ('env','paths','py','twin','make_base'))
 rust=V.ViewerParityTest.rust

 def both(self,reqs,n,python=True):
  self.make_base('b'+n);self.twin('b'+n,n+'py',n+'rs')
  py=self.py(ASK,n+'py',json.dumps(reqs,ensure_ascii=False),NOW) if python else None
  return py,self.rust(n+'rs',reqs)

 @staticmethod
 def req(path,field,value,**k):return {'method':'POST','path':concrete(path),'body':'{%s:%s}'%(json.dumps(field),value),**k}

 def test_spec_matches_table(self):
  self.assertEqual(sorted((p,f,s) for p,f,s,_ in SPEC),sorted(field_table()),'表（routes.rs）と SPEC は同じ道・項目・形')
  self.assertEqual(sorted({p for p,*_ in field_table()}-{p for p,_ in dict_table()}),[],'表の道は DICT_BODY_ROUTES にもあること')

 def test_python_fails_and_rust_answers_the_decided_failure(self):
  reqs=[self.req(p,f,v) for p,f,s,_ in SPEC for v in SHAPE[s]['fail']]
  py,rs=self.both(reqs,'a')
  for q,p,x in zip(reqs,py,rs):
   f=list(json.loads(q['body']))[0]
   self.assertEqual(p['status'],500,f'前提: Python は落ちる {q["path"]} {q["body"]}')
   self.assertEqual(x['status'],500,f'Rust は決めた失敗の答え {q["path"]} {q["body"]}')
   self.assertEqual(json.loads(x['body']),decided(f),f'{q["path"]} {q["body"]}')

 def test_values_python_reads_are_not_decided_failures(self):
  rows=[(p,f,v,py) for p,f,s,py in SPEC for v in FALSY+SHAPE[s]['ok']]
  reqs=[self.req(p,f,v) for p,f,v,_ in rows]
  py,rs=self.both(reqs,'o')
  for (p,f,v,run_py),q,a,x in zip(rows,reqs,py,rs):
   if run_py:self.assertNotEqual(a['status'],500,f'前提: Python は落ちない {p} {f} {v}')
   if x['body'].startswith('{'):self.assertNotEqual(json.loads(x['body']),decided(f),f'決めた答えにしない {p} {f} {v}')

 def test_force_mark_follows_dict_table(self):
  force={p:fo for p,fo in dict_table()}
  rows=[(p,f,s) for p,f,s,_ in SPEC]
  reqs=[self.req(p,f,SHAPE[s]['fail'][0],type='text/plain') for p,f,s in rows]
  py,rs=self.both(reqs,'f')
  for (p,f,s),a,x in zip(rows,py,rs):
   if force[p]:
    self.assertEqual(a['status'],500,f'前提: force の道は JSON でない種類でも落ちる {p}')
    self.assertEqual(json.loads(x['body']),decided(f),p)
   else:
    self.assertNotEqual(a['status'],500,f'silent の道は JSON でない本文を読まない {p}')
    if x['body'].startswith('{'):self.assertNotEqual(json.loads(x['body']),decided(f),p)

if __name__=='__main__':
 unittest.main()
