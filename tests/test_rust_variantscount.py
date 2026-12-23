"""出てきた値を数える（POST /api/variants/count。desktop/core/src/variantscount.rs・段 N3b-7）が、Python（lib/navi_web.py の variants_count・
app.py の count_variant_values・lib/navi_variants.py の count_csv）と同じ答えを返すか。

  1. 中間 CSV の数え上げ（count_csv）: 符号化（BOM 付き UTF-8・CP932・UTF-8・どれでもない）・引用符・空の行・短い行・項目名の前後の空白・
     項目が無い・見出しだけ・空のファイルを、乱数で作った物を含めて Python と比べる（どの OS でも）。
  2. ルートの手前で終わる場面（項目が無い・RNE が見つからない・接続情報が無い）: Python と同じ問い合わせを流して答えを比べる（どの OS でも）。
  3. DLL を通る場面: Python の NavigatorApi は Windows でしか動かないので、Python との突き合わせは Windows だけ。
     Linux では、偽の DLL（SymNaviA.dll の名前で置く。保存するバイト列は FAKENAVI_SAVE_FILE で決める）へ Rust だけで流し、
     値と行数・外した形・控えの保存・見込み（variants/preview）への反映を確かめる。期間指定が有効な対象も Rust が答える（2.185.0〜）。
     期間を当てる順序・読み戻しの Python との突き合わせは tests/test_rust_variantsperiod.py。
実行: python -m unittest tests.test_rust_variantscount -v
"""
import json,os,random,subprocess,sys,tempfile,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path[:0]=[str(ROOT),str(ROOT/'lib'),str(ROOT/'tests')]
import golden  # noqa: E402
import test_rust_rnelayout as L  # noqa: E402
import test_rust_rnemaster as M  # noqa: E402
from test_rust_config import MAKE  # noqa: E402
from test_rust_navi import fake_dll  # noqa: E402
from test_rust_parity import core_exe  # noqa: E402
from test_rust_writes import post  # noqa: E402

URL='/api/variants/count'


def rust_count(path,item):
 q=json.dumps({'fn':'count_csv','args':{'path':str(path),'item':item}},ensure_ascii=False)+'\n'
 r=subprocess.run([str(core_exe()),'call'],input=q,capture_output=True,text=True,encoding='utf-8',timeout=60)
 assert r.returncode==0,r.stderr[-1500:]
 a=json.loads(r.stdout.strip().splitlines()[-1]);assert a['ok'],a;return a['result']


def py_count(path,item):
 def live():
  import navi_variants
  try:return navi_variants.count_csv(path,item)
  except Exception as e:return {'error':str(e)}
 return golden.answer(__name__,'count',{'name':Path(path).name,'item':item,'data':golden.file_sha(path)},Path(path).parent,live)


class CountCsvParityTest(unittest.TestCase):
 def check(self,name,data,item,tmp):
  p=Path(tmp)/name;p.write_bytes(data)
  self.assertEqual(rust_count(p,item),py_count(p,item),f'{name} {item!r}')

 def test_named_files(self):
  with tempfile.TemporaryDirectory() as tmp:
   body='営業所,数量\nLS4,1\nLS5,2\nLS4,3\n,4\n\n  ,  \nLS6\n"LS 7",5\r\n'
   for enc in ('utf-8-sig','cp932','utf-8'):
    self.check(f'a_{enc}.csv',body.encode(enc),'営業所',tmp)
   self.check('bom_in_utf8.csv',body.encode('utf-8-sig'),'営業所',tmp)
   self.check('bad_bytes.csv',b'\xff\xfe\x00\x81,a\n1,2\n','a',tmp)
   self.check('missing.csv',body.encode('cp932'),'無い項目',tmp)
   self.check('spaces.csv',' 営業所 ,x\nA,1\n'.encode('cp932'),'営業所',tmp)
   self.check('header_only.csv','営業所,x\n'.encode('cp932'),'営業所',tmp)
   self.check('empty.csv',b'','営業所',tmp)
   self.check('only_newline.csv',b'\n\n','営業所',tmp)
   self.check('inherit.csv','k,v\nA,1\n,2\n,3\nB,4\n,5\n'.encode('utf-8'),'k',tmp)
   self.check('leading_blank.csv','k,v\n,1\nA,2\n'.encode('utf-8'),'k',tmp)
   self.check('quoted_newline.csv','k,v\n"A\nB",1\n"A\nB",2\nC,3\n'.encode('utf-8'),'k',tmp)
   self.check('second_column.csv','x,k\n1,A\n2,A\n3,B\n'.encode('utf-8'),'k',tmp)
   self.check('dup_header.csv','k,k\n1,2\n'.encode('utf-8'),'k',tmp)
   self.check('cr_only.csv',b'k,v\rA,1\rB,2\r','k',tmp)
   self.check('huge_field.csv',b'k,v\n'+b'x'*200000+b',1\n','k',tmp)

 def test_random_files(self):
  rnd=random.Random(20261210)
  with tempfile.TemporaryDirectory() as tmp:
   for n in range(150):
    cols=['営業所','数量','備考']
    rows=[]
    for _ in range(rnd.choice([0,1,3,12,60])):
     row=[rnd.choice(['','LS4','LS5',' LS4 ','東京','大阪','a,b','"q"','x\ny']),rnd.choice(['1','','2']),rnd.choice(['','メモ'])]
     if rnd.random()<0.1:row=row[:rnd.randint(0,2)]
     rows.append(row)
    import csv,io
    buf=io.StringIO();w=csv.writer(buf,lineterminator=rnd.choice(['\n','\r\n']));w.writerow(cols)
    w.writerows(rows)
    text=buf.getvalue()
    if rnd.random()<0.2:text+='\n\n'
    enc=rnd.choice(['utf-8-sig','cp932','utf-8'])
    data=text.encode(enc,errors='replace')
    if rnd.random()<0.05:data=data[:-1]
    self.check(f'r{n}.csv',data,rnd.choice(['営業所','営業所','数量','無い']),tmp)


def build_rne(path,**kw):
 lines=L.build(**kw)
 # RNE の条件欄の項目名を、偽の DLL の条件欄にある名前（営業所）にする
 lines=['営業所' if x=='設備名' else x for x in lines]
 Path(path).write_bytes(L.to_bytes(lines))


class VariantsCountRouteTest(M.RneMasterParityTest):
 """ルート。控えの置き場は両側で別（手元の置き場は名前ごと）。"""
 for _n in [n for n in dir(M.RneMasterParityTest) if n.startswith('test_')]:locals()[_n]=None
 del _n

 cp932=False
 save_file=''

 def env(self,name):
  e=super().env(name)
  if self.cp932:e['NAVI_TEST_CODEPAGE']='cp932'
  if self.save_file:e['FAKENAVI_SAVE_FILE']=self.save_file
  return e

 def base(self,name,with_dll=True,vault=True,**rne):
  rne=dict({'crosstab':False},**rne)
  sh=self.t/'shared';(sh/'dll').mkdir(parents=True,exist_ok=True)
  r=sh/'cats.RNE';build_rne(r,**rne)
  dll=sh/'dll'/'SymNaviA.dll'
  if not dll.exists():dll.write_bytes(fake_dll().read_bytes())
  cfg={'rne_folder':str(sh),'jobs':[],'settings':{'api_worker_timeout_minutes':5},'navigator_api_dll':str(dll) if with_dll else '',
       'default_output_folder':str(self.t/'既定の出力先')}
  self.py(MAKE,name,json.dumps({'cfg':cfg,'sql':[]},ensure_ascii=False))
  if vault:(self.t/name/'s.json').write_text(json.dumps({'user':'ok','password':'pw','server':'','profiles':[],'origin':'form'},ensure_ascii=False),encoding='utf-8')
  return r

 def req(self,rne,**over):
  variants={'enabled':True,'item':'営業所','scope':'all','values':[],'pattern':'{値}_x','folder':''}
  variants.update(over.pop('variants',{}))
  body={'id':'j1','name':'見本','rne_path':str(rne),'output_format':'csv','output_file':'見本.csv','output_folder':str(self.t/'out'),'variants':variants}
  body.update(over)
  return post(URL,body)

 def norm(self,x):
  b=json.loads(x['body'])
  if isinstance(b.get('counted'),dict):b['counted']=dict(b['counted'],taken_at='T',rne_mtime_ns='N')
  b.pop('elapsed',None)
  return x['status'],b

 def test_before_the_worker_matches_python(self):
  rne=self.base('vc1',with_dll=False,vault=False)
  reqs=[self.req(rne,variants={'item':''}),self.req(rne,variants={'item':'  '}),self.req(self.t/'nowhere'/'X.RNE'),self.req(rne),
        post(URL,{}),post(URL,{'rne_path':str(rne)}),post(URL,{'rne_path':str(rne),'variants':{'item':'営業所'}}),post(URL,'null'),post(URL,'[]')]
  self.twin('vc1','vc1py','vc1rs')
  py=self.py(M.D.DIAG_ASK,'vc1py',json.dumps(reqs,ensure_ascii=False),M.D.NOW);rs=self.rust('vc1rs',reqs)
  passes=0
  for q,p,x in zip(reqs,py,rs):
   if x['status']==0:passes+=1;continue
   self.assertEqual(self.norm(x),self.norm(p),q['body'][:150])
  self.assertLessEqual(passes,3,'Python へ回すのは、辞書でない本文だけ')
  r=[json.loads(x['body']) for x in py]
  self.assertEqual(r[0]['error'],'分ける項目を決めてください');self.assertIn('見つかりません',r[2]['error'])
  self.assertFalse(r[3]['ok'],'接続情報が無ければ数えられない')

 def csv_file(self,text,enc='cp932'):
  p=self.t/'saved.csv';p.write_bytes(text.encode(enc));self.save_file=str(p);return p

 def test_counts_through_the_fake_dll(self):
  self.cp932=True
  rne=self.base('vc2')
  self.csv_file('営業所,数量\nLS4,1\nLS5,2\nLS4,3\nLS6,4\n,5\nLS5,6\n')
  rs=self.rust('vc2',[self.req(rne)])
  b=json.loads(rs[0]['body'])
  self.assertTrue(b['ok'],b)
  c=b['counted']
  self.assertEqual([(x['value'],x['rows']) for x in c['values']],[('LS4',2),('LS5',2),('LS6',2)],'空のマスは上の値を引き継ぐ')
  self.assertEqual((c['rows'],c['blank'],c['state'],c['item']),(6,0,'fresh','営業所'))
  self.assertEqual(c['relax_unsure'],False);self.assertEqual(b['max_found'],300)
  # 見込み（variants/preview）が、数えた結果を使う
  prev=json.loads(self.rust('vc2',[post('/api/variants/preview',json.loads(self.req(rne)['body']))])[0]['body'])
  self.assertEqual(prev['counted']['state'],'fresh');self.assertEqual([f['rows'] for f in prev['files']],[2,2,2])

 def test_relax_and_unsure(self):
  self.cp932=True
  # RNE の条件欄の項目 営業所 のキーは LS4・LS5。キー以外の値が返れば外せている
  rne=self.base('vc3')
  self.csv_file('営業所,数量\nLS4,1\nLS9,2\n')
  c=json.loads(self.rust('vc3',[self.req(rne)])[0]['body'])['counted']
  self.assertEqual(c['relax_unsure'],False)
  # キーの値しか返らなければ、外せていないかもしれない
  rne2=self.base('vc4')
  self.csv_file('営業所,数量\nLS4,1\nLS5,2\n')
  c=json.loads(self.rust('vc4',[self.req(rne2)])[0]['body'])['counted']
  self.assertEqual(c['relax_unsure'],True)
  # 条件欄に無い項目（キーが無い）は、外す必要が無い
  rne3=self.base('vc5',conds=False)
  self.csv_file('営業所,数量\nLS4,1\n')
  c=json.loads(self.rust('vc5',[self.req(rne3)])[0]['body'])['counted']
  self.assertEqual(c['relax_unsure'],False)

 def test_failures_are_reported(self):
  self.cp932=True
  rne=self.base('vc6')
  self.csv_file('数量\n1\n')
  b=json.loads(self.rust('vc6',[self.req(rne)])[0]['body'])
  self.assertEqual((b['ok'],b['error']),(False,'出力に「営業所」の列が無いため、値ごとに分けられません。RNE の表側かデータに「営業所」を置いてください'))
  rne2=self.base('vc7',crosstab=True)
  self.csv_file('営業所,数量\nLS4,1\n')
  b=json.loads(self.rust('vc7',[self.req(rne2)])[0]['body'])
  self.assertEqual((b['ok'],b['error']),(False,'集計表（表頭のある RNE）は、値ごとに分けて出せません'))

 def test_period_is_answered_by_rust(self):
  """期間指定が有効な対象も Rust が答える（2.185.0〜。以前は Python へ回していた）。控えには、数えたときの期間が残る。"""
  self.cp932=True
  rne=self.base('vc8')
  self.csv_file('営業所,数量\nLS4,1\nLS5,2\nLS4,3\n')
  period={'enabled':True,'target':'point','control_point':'月度','range':'between','unit':'month','from_offset':-1,'to_offset':0}
  rs=self.rust('vc8',[self.req(rne,period=period),self.req(rne,period={'enabled':False})])
  for x in rs:self.assertEqual(x['status'],200,'期間指定の有無にかかわらず Rust が答える')
  on,off=(json.loads(x['body']) for x in rs)
  self.assertTrue(on['ok'],on)
  self.assertEqual([(v['value'],v['rows']) for v in on['counted']['values']],[('LS4',2),('LS5',1)])
  self.assertEqual(on['counted']['period']['enabled'],True,'控えに、数えたときの期間を残す')
  self.assertEqual(off['counted']['period']['enabled'],False)
  # 当てられない期間（無い管理ポイント）は、数えずに失敗を返す
  bad=json.loads(self.rust('vc8',[self.req(rne,period=dict(period,control_point='無い管理ポイント'))])[0]['body'])
  self.assertFalse(bad['ok']);self.assertTrue(bad['error'])

 @unittest.skipUnless(os.name=='nt','Python の NavigatorApi は Windows でしか動かない。DLL を通る場面の突き合わせは Windows の CI だけ')
 def test_matches_python_through_the_fake_dll(self):
  rne=self.base('vc9')
  self.csv_file('営業所,数量\nLS4,1\nLS9,2\nLS4,3\n','cp932')
  self.twin('vc9','vc9py','vc9rs')
  reqs=[self.req(rne),self.req(rne,variants={'item':'無い項目'})]
  py=self.py(M.D.DIAG_ASK,'vc9py',json.dumps(reqs,ensure_ascii=False),M.D.NOW);rs=self.rust('vc9rs',reqs)
  for q,p,x in zip(reqs,py,rs):
   self.assertNotEqual(x['status'],0)
   try:pb=json.loads(p['body']) if isinstance(p['body'],str) else p['body']
   except ValueError:self.fail(f'JSON ではない答え: Python={p["body"][:300]!r}\n{getattr(self,"py_stderr","")[-2000:]}')
   # 英語版 Windows（CI。cp1252）では、日本語の項目名を ANSI にできず、どちらも同じ種類の失敗になる（文面の細部は違う）。日本語版（cp932）では起きない
   mbcs="'mbcs' codec can't encode"
   if mbcs in str(pb.get('error')):
    self.assertEqual((x['status'],json.loads(x['body'])['ok'],mbcs in json.loads(x['body'])['error']),(p['status'],False,True))
    continue
   self.assertEqual(self.norm(x),self.norm(dict(p,body=json.dumps(pb))))


if __name__=='__main__':
 unittest.main()
