"""値ごとに分けて出す見込み（POST /api/variants/preview。desktop/core/src/variantsroutes.rs）が、Python（lib/navi_web.py）と同じ答えになるか。

RNE の条件欄（項目といまのキー）・表側・数えた結果の控え（新しい・古い・無い）・取り方・名前の衝突・ファイルの道を、決めた場面で両方へ流して比べる。
見本の RNE は tests/test_rust_rnelayout.py の作り方を使う。控えは Python と同じ名前（対象の番号の sha1 の前半 16 字）で、両方の手元の置き場へ書く。
実行: python -m unittest tests.test_rust_variantspreview -v
"""
import hashlib,json,os,sys,unittest
from pathlib import Path

sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import test_rust_save  # noqa: E402
import test_rust_rnelayout as L  # noqa: E402
import test_rust_writes as W  # noqa: E402
from test_rust_config import MAKE,full_cfg  # noqa: E402

post,NOW,ASK=W.post,W.NOW,W.ASK
URL='/api/variants/preview'


class VariantsPreviewParityTest(unittest.TestCase):
 gold_py=True   # 段 9f: 材料の設定の写し・Python の答え・Python が動いたあとの写しを、写し取った物から置く（tests/materials.py）
 maxDiff=None
 setUpClass=classmethod(test_rust_save.SaveParityTest.setUpClass.__func__)
 tearDownClass=classmethod(test_rust_save.SaveParityTest.tearDownClass.__func__)
 env,paths,py,rust,twin=(getattr(test_rust_save.SaveParityTest,k) for k in ('env','paths','py','rust','twin'))
 mask,norm,compare,files=(getattr(L.RneLayoutParityTest,k) for k in ('mask','norm','compare','files'))

 def cfg(self,**settings):
  # 実際の設定は、読み込むときに既定の出力先が入る。見本の設定にも入れておく
  c=full_cfg('')
  return dict(c,default_output_folder=str(self.t/'既定の出力先'),settings=dict(c.get('settings') or {},**settings))

 def record(self,name,job_id,rne,**over):
  """数えた結果の控えを、Python と同じ名前で、その手元の置き場へ書く。"""
  st=Path(rne).stat()
  rec={'item':'設備名','values':[{'value':'LS4','rows':5},{'value':'LS5','rows':2}],'rows':7,'blank':0,'taken_at':'2026-12-01T10:00:00',
       'rne_mtime_ns':str(st.st_mtime_ns),'rne_size':st.st_size,'period':{},'relax_unsure':False}
  rec.update(over)
  key=hashlib.sha1(job_id.encode()).hexdigest()[:16]
  d=self.t/name/'local'/'runtime'/'variant_count';d.mkdir(parents=True,exist_ok=True)
  (d/f'{key}.json').write_text(json.dumps(rec,ensure_ascii=False),encoding='utf-8')

 def ask_both(self,name,reqs,records=(),**settings):
  self.py(MAKE,name,json.dumps({'cfg':self.cfg(**settings),'sql':[]},ensure_ascii=False))
  self.twin(name,name+'py',name+'rs')
  for side in ('py','rs'):
   for job_id,rne,over in records:self.record(name+side,job_id,rne,**over)
  return self.py(ASK,name+'py',json.dumps(reqs,ensure_ascii=False),NOW),self.rust(name+'rs',reqs)

 def req(self,rne,**v):
  out=self.t/'out'
  variants={'enabled':True,'item':'設備名','scope':'listed','values':['LS4','LS5'],'pattern':'','folder':''}
  variants.update(v)
  return post(URL,{'id':'j1','name':'見本','rne_path':rne,'output_format':'csv','output_file':'見本.csv','output_folder':str(out),'variants':variants})

 def test_named_cases(self):
  (rne,other)=self.files([('cond',L.to_bytes(L.build())),('no-conds',L.to_bytes(L.build(conds=False)))])
  out=str(self.t/'out')
  reqs=[self.req(rne),
        self.req(rne,pattern='{値}_出力',folder=out+'\\{値}'),
        self.req(rne,pattern='{value:upper}の分',values=['LS4','ls 5','LS4','','  LS6  ']),
        self.req(rne,method='parallel'),self.req(rne,method='combined'),self.req(rne,method='知らない'),
        self.req(rne,values=[f'v{i}' for i in range(60)],method='parallel'),
        self.req(rne,scope='all'),self.req(rne,scope='all',pattern='固定名'),self.req(rne,scope='all',pattern='{値}_x'),
        self.req(rne,scope='all',pattern='固定名',folder=out+'\\{値}'),
        self.req(rne,item='無い項目'),self.req(rne,item=''),self.req(rne,item='受入日時',scope='all',pattern='{値}'),
        self.req(rne,item='倉入完了_年月日'),
        self.req(other),self.req(str(self.t/'nowhere'/'X.RNE')),self.req(''),
        post(URL,{}),post(URL,{'rne_path':rne}),post(URL,{'rne_path':rne,'variants':None}),post(URL,{'rne_path':rne,'variants':'x'}),
        post(URL,{'rne_path':rne,'variants':{'item':'設備名','values':'LS4'}}),post(URL,'null'),post(URL,'[]'),post(URL,'壊れた'),
        post(URL,{'rne_path':rne,'variants':{'enabled':True,'item':'設備名','values':['LS4']}},type='text/plain')]
  py,rs=self.ask_both('vp1',reqs)
  self.assertEqual(self.compare(reqs,py,rs,'vp1',allow_pass=True),sum(1 for x in rs if x['status']==0))
  self.assertLessEqual(sum(1 for x in rs if x['status']==0),3,'Python へ回すのは、決めた少数の場面だけ')
  r=[json.loads(x['body']) for x in py]
  # 見本が中身を持っている（同じ答えどうしを比べて合格にしない）
  self.assertEqual([c['name'] for c in r[0]['conditions']],['倉入_年月日','設備名','受入日時'])
  self.assertEqual([c['keys'] for c in r[0]['conditions']],[['LS4'],['LS4','LS5'],['A']])
  self.assertEqual([f['value'] for f in r[0]['files']],['LS4','LS5']);self.assertEqual(r[0]['parallel_lines'],2)
  self.assertTrue(r[0]['side_has_item'] is False and r[14]['side_has_item'] is True,'表側にある項目')
  self.assertEqual((r[3]['method'],r[4]['method']),('parallel','combined'));self.assertEqual(r[5]['method'],r[0]['default_method'])
  self.assertEqual(len(r[6]['files']),50,'分ける値は 50 まで')
  self.assertFalse(r[8]['ok']);self.assertIn('{値}',r[8]['error']);self.assertTrue(r[9]['sample'] and r[9]['ok'],'数えていない「すべて」は見本の名前')
  self.assertIsNone(r[15]['conditions'] if False else None);self.assertEqual(r[15]['conditions'],[],'条件が無い RNE は空の一覧')
  self.assertIsNone(r[16]['conditions'],'RNE が無ければ null')

 def test_counted_record(self):
  (rne,)=self.files([('cond',L.to_bytes(L.build()))])
  st=Path(rne).stat()
  per={'enabled':True,'target':'point','control_point':'年月','range':'between','unit':'month','from_offset':-1,'to_offset':0}
  def with_period(p):
   q=self.req(rne,scope='all',pattern='{値}_a')
   body=json.loads(q['body']);body['period']=p;return post(URL,body)
  reqs=[self.req(rne,scope='all',pattern='{値}_a'),self.req(rne),self.req(rne,item='受入日時'),with_period(per),with_period({}),with_period('x')]
  cases={'fresh':{},'stale-size':{'rne_size':st.st_size+1},'stale-mtime':{'rne_mtime_ns':'1'},'other-item':{'item':'受入日時'},
         'period-in-record':{'period':per},'blank-rows':{'values':[{'value':'LS4','rows':None},{'value':'LS 5','rows':0}],'rows':0},
         'no-values':{'values':[]},'item-none':{'item':''},'size-text':{'rne_size':str(st.st_size)}}
  seen={}
  for i,(label,over) in enumerate(cases.items()):
   py,rs=self.ask_both(f'vq{i}',reqs,records=[('j1',rne,over)])
   self.assertEqual([k for k,x in enumerate(rs) if x['status']==0],[],f'Rust が答えなかった: {label} {self.rust_stderr[-800:]}')
   self.assertEqual(self.compare(reqs,py,rs,f'vq{i}'),0,label)
   seen[label]=json.loads(py[0]['body'])
  self.assertEqual(seen['fresh']['counted']['state'],'fresh');self.assertEqual([f['rows'] for f in seen['fresh']['files']],[5,2])
  self.assertEqual(seen['stale-size']['counted']['state'],'stale');self.assertEqual(seen['stale-mtime']['counted']['state'],'stale')
  self.assertIsNone(seen['other-item']['counted']);self.assertEqual(seen['period-in-record']['counted']['state'],'stale')
  self.assertEqual([f['rows'] for f in seen['blank-rows']['files']],[None,0]);self.assertEqual(seen['no-values']['files'],[])
  self.assertEqual(seen['size-text']['counted']['state'],'fresh')

 def test_broken_record_files(self):
  (rne,)=self.files([('cond',L.to_bytes(L.build()))])
  reqs=[self.req(rne,scope='all',pattern='{値}_a'),self.req(rne)]
  key=hashlib.sha1(b'j1').hexdigest()[:16]
  for i,text in enumerate(['壊れた','[]','{}','null','0','{"item":"設備名"}','{"item":"設備名","values":null,"rne_mtime_ns":"","rne_size":0}']):
   name=f'vb{i}'
   self.py(MAKE,name,json.dumps({'cfg':self.cfg(),'sql':[]},ensure_ascii=False))
   self.twin(name,name+'py',name+'rs')
   for side in ('py','rs'):
    d=self.t/(name+side)/'local'/'runtime'/'variant_count';d.mkdir(parents=True,exist_ok=True);(d/f'{key}.json').write_text(text,encoding='utf-8')
   py,rs=self.py(ASK,name+'py',json.dumps(reqs,ensure_ascii=False),NOW),self.rust(name+'rs',reqs)
   self.assertEqual(self.compare(reqs,py,rs,name,allow_pass=True),sum(1 for x in rs if x['status']==0),text)


 def test_settings_decide_the_method_and_lines(self):
  (rne,)=self.files([('cond',L.to_bytes(L.build()))])
  reqs=[self.req(rne),self.req(rne,method='parallel'),self.req(rne,method='combined'),self.req(rne,scope='all',method='parallel'),
        self.req(rne,values=['a','b','c','d','e'])]
  seen={}
  for i,st in enumerate([{'variant_method':'parallel'},{'variant_method':'combined'},{'variant_method':'知らない'},{'variant_method':5},
                         {'api_parallel_lines':0},{'api_parallel_lines':''},{'api_parallel_lines':'3'},{'api_parallel_lines':4.9},{'api_parallel_lines':True},
                         {'api_parallel_lines':'abc'},{'api_parallel_lines':[1]},{'api_parallel_lines':None}]):
   py,rs=self.ask_both(f'vs{i}',reqs,**st)
   self.assertEqual(self.compare(reqs,py,rs,f'vs{i}',allow_pass=True),sum(1 for x in rs if x['status']==0),str(st))
   seen[json.dumps(st)]=[json.loads(x['body']) for x in py]
  self.assertEqual(seen['{"variant_method": "parallel"}'][0]['method'],'parallel');self.assertEqual(seen['{"variant_method": "combined"}'][0]['method'],'combined')
  self.assertEqual(seen['{"variant_method": "parallel"}'][3]['method'],'combined','出てきた値すべては、いつもまとめて1回')
  # 並列ライン数は、設定を読むときに整うので、どの書き方でも 12 を上限に値の数（5）になる
  self.assertEqual({v[4]['parallel_lines'] for k,v in seen.items() if 'lines' in k},{5})

 def test_number_literals_in_the_record(self):
  """控えの中の 19 桁以上の数字は、字の外（数）なら Python と同じ値になるか分からないので Python へ回す。字の中（更新時刻の字）は、そのまま答える。"""
  (rne,)=self.files([('cond',L.to_bytes(L.build()))])
  reqs=[self.req(rne,scope='all',pattern='{値}_a')]
  key=hashlib.sha1(b'j1').hexdigest()[:16]
  base='{"item":"設備名","values":[],"rne_mtime_ns":"1234567890123456789","rne_size":0%s}'
  cases=[('in-string',base%',"note":"a\\"1234567890123456789b"',True),('outside-19',base%',"n":1234567890123456789',False),
         ('outside-18',base%',"n":123456789012345678',True),('after-string',base%',"s":"x","n":1234567890123456789',False),
         ('escape-then-digits',base%',"s":"\\\\","t":"1234567890123456789"',True)]
  for i,(label,text,answers) in enumerate(cases):
   name=f'vn{i}'
   self.py(MAKE,name,json.dumps({'cfg':self.cfg(),'sql':[]},ensure_ascii=False))
   self.twin(name,name+'py',name+'rs')
   for side in ('py','rs'):
    d=self.t/(name+side)/'local'/'runtime'/'variant_count';d.mkdir(parents=True,exist_ok=True);(d/f'{key}.json').write_text(text,encoding='utf-8')
   py,rs=self.py(ASK,name+'py',json.dumps(reqs,ensure_ascii=False),NOW),self.rust(name+'rs',reqs)
   self.assertEqual(rs[0]['status']!=0,answers,label)
   if answers:self.assertEqual(self.compare(reqs,py,rs,name),0,label)


if __name__=='__main__':
 unittest.main()
