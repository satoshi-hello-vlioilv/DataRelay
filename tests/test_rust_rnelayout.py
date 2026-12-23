"""RNE の配置を読む 2 つのルート（desktop/core/src/rnelayout.rs・段 N3a）が、Python（lib/navi_web.py・lib/navi_crosstab.py）と同じ結果になるか。

比べるルート: POST /api/rne-shape（明細か集計表か・表側・表頭・データ項目）・POST /api/period-targets（条件欄の日付の項目）
RNE は行の並びで物を書く形式なので、見本のファイルを作って（表側・表頭・データ・条件の組み合わせ）、
 1. 決めた形（明細・集計表・付帯情報・条件の種類・名前の数字・全角の区切り・cp932 の日本語）を両方へ流して比べる
 2. 見本から行を削る・足す・入れ替える・別の字に替える変異を乱数で 300 通り作り、同じ答えになるかを比べる
Python の str.isdigit()・int() が受ける Unicode の数字などで Rust が同じに決められない場合は、Rust は書かずに Python へ回す（状態 0）。
回した件数が多すぎないことも確かめる（見本が中身を持つこと）。
実行: python -m unittest tests.test_rust_rnelayout -v
"""
import json,os,random,sys,unittest
from pathlib import Path

sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import test_rust_save  # noqa: E402
import test_rust_writes as W  # noqa: E402
from test_rust_config import MAKE,full_cfg  # noqa: E402
import materials  # noqa: E402

post,NOW,ASK=W.post,W.NOW,W.ASK


def obj(oid,tag,name,cls='CRNELDataObject',extra=()):
 return ['CSymnaviObject::'+cls,str(oid),tag,name,*extra]


def cond_item(oid,name,value,rng,code,keys):
 """条件のデータ項目: 名前の後ろに設定値、印の 2 つ前が値・1 つ前が範囲の形、印の次が種類、その次が「個数|値…」。"""
 return ['CSymnaviObject::CRNELDataObject',str(oid),'LDDO',name,'0','1',value,str(rng),'4294967295',str(code),'|'.join([str(len(keys)),*keys])]


def table(ldt,lrt,lct,lwt):
 j=lambda ids:ids if isinstance(ids,str) else '|'.join([str(len(ids)),*map(str,ids)])
 return ['LDT','32',j(ldt),'LRT','32',j(lrt[0]),j(lrt[1]),'LCT','32',j(lct[0]),j(lct[1]),'LWT','32',j(lwt[0]),j(lwt[1])]


def build(crosstab=True,detail=False,conds=True,extra=(),ldt=None,detail_ids=(),cond_ids=(20,21,22)):
 lines=['NAVI>']
 lines+=obj(1,'LAPO','倉入完了_年月日')+obj(2,'LAPO','用途名')+obj(3,'LAPO','BOX番号')
 lines+=obj(10,'LDDO','BOX実績_設備名',cls='CRNELDataDetailObjectNew' if detail or 10 in detail_ids else 'CRNELDataObject')
 lines+=obj(11,'LDDO','BOX実績_板厚',cls='CRNELDataDetailObjectNew' if detail or 11 in detail_ids else 'CRNELDataObject')
 lines+=list(extra)
 if conds:
  lines+=cond_item(20,'倉入_年月日','2026/1/1',2,3,['LS4'])+cond_item(21,'設備名','',0,1,['LS4','LS5'])+cond_item(22,'受入日時','2025-04-01',4,3,['A'])
 lines+=table([10,11] if ldt is None else ldt,([1,2],[]),([3] if crosstab else [],[]),(list(cond_ids),list(cond_ids)))
 return lines


def to_bytes(lines,nul=True):
 text='\n'.join(lines)
 if nul:text=text.replace('|','\x00')
 return text.encode('cp932',errors='replace')


POOL=['','x','-','--1','３','①','２','2','32','LDT','LRT','LCT','LWT','4294967295','1|2','2|1','0','LDDO','CSymnaviObject::CRNELDataObject',' 日付','１|２','9|1']


def far_item(oid,mark_at,tail):
 """条件の項目。印を、種類の行から mark_at 行先に置く（名前の後ろに空でない行を詰める）。印の 2 つ先が tail。"""
 head=['CSymnaviObject::CRNELDataObject',str(oid),'LDDO','日付_'+str(oid)]
 fill=['f']*(mark_at-6)
 return head+fill+['2026/2/2','2','4294967295','3',tail]


class RneLayoutParityTest(unittest.TestCase):
 gold_py=True   # 段 9f: 材料の設定の写し・Python の答え・Python が動いたあとの写しを、写し取った物から置く（tests/materials.py）
 setUpClass=classmethod(test_rust_save.SaveParityTest.setUpClass.__func__)
 tearDownClass=classmethod(test_rust_save.SaveParityTest.tearDownClass.__func__)
 env,paths,py,rust,twin=(getattr(test_rust_save.SaveParityTest,k) for k in ('env','paths','py','rust','twin'))

 def mask(self,v,name,side):
  text=json.dumps(v,ensure_ascii=False)
  for form in {str(self.t/(name+side)),str((self.t/(name+side)).resolve())}:
   for n in (2,4):text=text.replace(form.replace('\\','\\'*n),'<E>')
  return json.loads(text)

 def run_both(self,reqs,name,cfg=None):
  self.py(MAKE,name,json.dumps({'cfg':cfg or full_cfg(''),'sql':[]},ensure_ascii=False))
  self.twin(name,name+'py',name+'rs')
  return self.py(ASK,name+'py',json.dumps(reqs,ensure_ascii=False),NOW),self.rust(name+'rs',reqs)

 def norm(self,x,name,side):
  return self.mask((x['status'],json.loads(x['body'])),name,side)

 def compare(self,reqs,py,rs,name,allow_pass=False):
  passed=0
  for q,p,x in zip(reqs,py,rs):
   what=f'{q["path"]} {q["body"][:120]}'
   if allow_pass and p['status']==500 and x['status']==200:   # 旧 Python が落ちた壊れ方（番号の行が無い・`--5`）は、Rust は「読み取れない」と答えるか、その 1 件だけ飛ばす
    b=json.loads(x['body']);self.assertTrue(b['ok'] or b['error'],what);passed+=1;continue
   self.assertEqual(self.norm(x,name,'rs'),self.norm(p,name,'py'),what)
  return passed

 def files(self,variants):
  d=self.t/'rne';d.mkdir(exist_ok=True);out=[]
  for i,(label,data) in enumerate(variants):
   f=d/f'{i:03d}.RNE';f.write_bytes(data);materials.settime(f);out.append(str(f))   # 更新時刻を決めた値にする（RNE の指紋が、流すたびに変わらないように）
  return out

 def test_named_shapes(self):
  s=[('crosstab',to_bytes(build())),('detail',to_bytes(build(crosstab=False))),('付帯',to_bytes(build(detail=True))),('no-conds',to_bytes(build(conds=False))),
     ('no-nul',to_bytes(build(),nul=False)),('crlf',to_bytes(build()).replace(b'\n',b'\r\n')),('empty',b''),('not-rne',b'hello\nworld'),
     ('truncated',to_bytes(build()[:-9])),('dup-id',to_bytes(build()[:7]+build()[1:7]+build()[7:]))]
  paths=self.files(s)
  reqs=[]
  for p in paths:reqs+=[post('/api/rne-shape',{'rne_path':p}),post('/api/period-targets',{'rne_path':p})]
  reqs+=[post('/api/rne-shape',{}),post('/api/rne-shape',{'rne_path':'  '}),post('/api/rne-shape',{'rne_path':str(self.t/'nowhere'/'X.RNE')}),
         post('/api/period-targets',{'rne_path':str(self.t/'nowhere'/'X.RNE')}),post('/api/period-targets',{}),post('/api/period-targets',{'job_id':'j1'}),
         post('/api/period-targets',{'job_id':'zzz'}),post('/api/rne-shape','null'),post('/api/rne-shape','[]'),post('/api/rne-shape',{'rne_path':0}),
         post('/api/rne-shape',{'rne_path':paths[0]},type='text/plain'),post('/api/period-targets',{'rne_path':' '+paths[0]+' '})]
  py,rs=self.run_both(reqs,'rn')
  self.assertEqual(self.compare(reqs,py,rs,'rn'),0)
  r=[json.loads(x['body']) for x in py]
  # 見本が中身を持っていること
  self.assertEqual((r[0]['crosstab'],r[0]['head'],r[0]['side'],r[0]['data']),(True,['BOX番号'],['倉入完了_年月日','用途名'],['BOX実績_設備名','BOX実績_板厚']))
  self.assertEqual(r[0]['example'],['BOX実績_設備名#〈BOX番号〉','BOX実績_板厚#〈BOX番号〉']);self.assertIn('集計表',r[0]['summary'])
  self.assertEqual([c['name'] for c in r[1]['conditions']],['倉入_年月日','設備名','受入日時'])
  self.assertEqual([(c['value'],c['range'],c['date']) for c in r[1]['conditions']],[('2026/1/1',2,True),('',0,False),('2025-04-01',4,True)])
  self.assertFalse(r[2]['crosstab']);self.assertIn('明細',r[2]['summary']);self.assertTrue(r[4]['detail_only'])
  self.assertEqual(r[7]['conditions'],[],'条件が無い RNE は空の一覧')
  self.assertEqual((r[12]['ok'],r[13]['ok']),(False,False),'空のファイルは読めない');self.assertIn('配置を読み取れません',r[12]['error']);self.assertIn('条件欄を読めません',r[13]['error'])
  self.assertIn('RNEファイルを指定してください',r[20]['error']);self.assertFalse(r[22]['ok'],'存在しない道は見つからない知らせ')

 def test_boundaries(self):
  """変異試験で見つけた境目: 負の数・同じ番号の重なり・探す範囲の端・付帯情報の混在・区切りの余り・個数と合わない並び。"""
  neg_obj=['CSymnaviObject::CRNELDataObject','41','LDDO','-5','負の数の次','x']
  cases=[('neg-name',build(extra=neg_obj,ldt=[10,41])),
         ('neg-range',build(extra=cond_item(23,'マイナス範囲_日','2026/3/3',-1,3,['A']),cond_ids=(20,21,22,23))),
         ('dup-cond',build(extra=cond_item(20,'重なり_日付','2030/1/1',2,3,['Z']))),
         ('far-in',build(extra=far_item(30,77,'1|LS4'),cond_ids=(20,21,22,30))),('far-out',build(extra=far_item(31,78,'1|LS4'),cond_ids=(20,21,22,31))),
         ('mixed-detail',build(detail_ids=(10,))),('all-detail',build(detail_ids=(10,11))),
         ('trailing-nul',build(extra=['CSymnaviObject::CRNELDataObject','50','LDDO','末尾の区切り|','1'],ldt=[10,50])),
         ('bad-ids',build(ldt='2|10|x')),('short-ids',build(ldt='3|10|11')),('plain-count',build(ldt='1|10|'))]
  fixed=[(label,to_bytes(lines)) for label,lines in cases]
  paths=self.files(fixed);reqs=[]
  for p in paths:reqs+=[post('/api/rne-shape',{'rne_path':p}),post('/api/period-targets',{'rne_path':p})]
  py,rs=self.run_both(reqs,'rb');self.assertEqual(self.compare(reqs,py,rs,'rb'),0)
  r={c[0]:(json.loads(py[2*i]['body']),json.loads(py[2*i+1]['body'])) for i,c in enumerate(fixed)}
  names=lambda k:[c['name'] for c in r[k][1].get('conditions',[])]
  self.assertIn('負の数の次',r['neg-name'][0].get('data',[]),'名前の後ろの負の数だけの行は名前にしない')
  self.assertEqual([c['range'] for c in r['neg-range'][1]['conditions']][-1:],[-1],'負の範囲の値')
  self.assertIn('日付_30',names('far-in'),'探す範囲の端まで読む');self.assertNotIn('日付_31',names('far-out'),'範囲の外の個数の行は読まない')
  self.assertFalse(r['mixed-detail'][0]['detail_only']);self.assertTrue(r['all-detail'][0]['detail_only'])
  self.assertTrue(any('末尾の区切り' in x for x in r['trailing-nul'][0].get('data',[]))); self.assertFalse(r['bad-ids'][0]['ok'])
  # 条件の番号の重なりは、先に出た物を読む（extra は条件の前に置いてある）
  self.assertIn('重なり_日付',names('dup-cond'),'同じ番号の物は、先に出た方');self.assertNotIn('倉入_年月日',names('dup-cond'))

 def test_job_id_picks_the_job_rne(self):
  """job_id を渡すと、その対象の rne_path を既定にする（rne_path を渡せば、そちらが先）。"""
  a,b=self.files([('a',to_bytes(build())),('b',to_bytes(build(extra=cond_item(23,'別の_日付','2027/7/7',1,3,['A']),cond_ids=(20,21,22,23))))])
  cfg=full_cfg('');cfg['jobs'][0]['rne_path']=a;j2=dict(cfg['jobs'][0],id='j2',name='別',rne_path=b);cfg['jobs'].append(j2)
  reqs=[post('/api/period-targets',{'job_id':'j1'}),post('/api/period-targets',{'job_id':'j2'}),post('/api/period-targets',{'job_id':'j2','rne_path':a}),
        post('/api/period-targets',{'job_id':'j9'}),post('/api/period-targets',{'job_id':7}),post('/api/period-targets',{'job_id':'j2','rne_path':' '})]
  py,rs=self.run_both(reqs,'rj',cfg);self.assertEqual(self.compare(reqs,py,rs,'rj'),0)
  r=[json.loads(x['body']) for x in py]
  self.assertEqual(len(r[0]['conditions']),3);self.assertEqual(len(r[1]['conditions']),4,'j2 は別の RNE');self.assertEqual(len(r[2]['conditions']),3,'rne_path が先')
  self.assertFalse(r[3]['ok']);self.assertFalse(r[5]['ok'],'空白だけの rne_path は、対象の物に替えない')

 def test_unreliable_values_go_to_python(self):
  """並び・辞書の値は、Python の字の書き方（鍵の順）が決まらないので、Rust は書かずに回す。"""
  p=self.files([('a',to_bytes(build()))])[0]
  reqs=[post('/api/rne-shape',{'rne_path':{'a':1}}),post('/api/rne-shape',{'rne_path':[p]}),post('/api/period-targets',{'rne_path':{'a':1}}),post('/api/rne-shape','not json')]
  self.make_twin=self.py(MAKE,'ru',json.dumps({'cfg':full_cfg(''),'sql':[]},ensure_ascii=False));self.twin('ru','rupy','rurs')
  self.assertEqual([x['status'] for x in self.rust('rurs',reqs)],[0]*len(reqs))

 def test_random_mutations(self):
  rng=random.Random(20261207);base=build();variants=[]
  for i in range(300):
   lines=list(base);n=rng.choice([1,1,2,3])
   for _ in range(n):
    kind=rng.choice(['del','dup','swap','set','set','cut'])
    k=rng.randrange(len(lines))
    if kind=='del':del lines[k]
    elif kind=='dup':lines.insert(k,lines[k])
    elif kind=='swap':j=rng.randrange(len(lines));lines[k],lines[j]=lines[j],lines[k]
    elif kind=='set':lines[k]=rng.choice(POOL)
    else:lines=lines[:k+1]
    if not lines:lines=['NAVI>']
   variants.append((str(i),to_bytes(lines,nul=rng.random()<0.8)))
  paths=self.files(variants);reqs=[]
  for p in paths:reqs+=[post('/api/rne-shape',{'rne_path':p}),post('/api/period-targets',{'rne_path':p})]
  py,rs=self.run_both(reqs,'rm')
  passed=self.compare(reqs,py,rs,'rm',allow_pass=True)
  self.assertLess(passed,len(reqs)*0.25,f'旧 Python が落ちた件数が多すぎる: {passed}/{len(reqs)}')
  ok=[json.loads(x['body']).get('ok') for x in py if x['status']==200]
  self.assertTrue(sum(1 for v in ok if v)>50 and sum(1 for v in ok if not v)>50,'見本の変異に、読めた物と読めない物の両方があること')


if __name__=='__main__':
 unittest.main()
