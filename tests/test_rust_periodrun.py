"""期間指定の適用と読み戻し（desktop/core/src/periodrun.rs・段 N4-4）が、Python の apply_dynamic_period・ensure_period_before_execute（app.py）と
同じ結果・同じ DLL の呼び出しの記録になるか。

実機の Navigator へはつながない。偽の DLL（desktop/fakenavi。`SymNaviA.dll` の名前で置く）へ、同じ手順を流して比べる。
  - Python: 本物の app.apply_dynamic_period（DLL を読み込む入り口だけ偽の DLL へ差し替える。Python の NavigatorApi は Windows でしか動かないため）
  - Rust : `datarelay-core call` の navi_run（period_flow）
当てた期間（辞書）・失敗の文・偽の DLL が記録した呼び出しの順序と引数が同じであること。
管理ポイント（時間型）の期間・条件欄の日付（以降・以前・期間）・当てる先の決め方（保存した名前・自動・差し替え・絞れない・無い）・
条件欄を読めない・DLL に無い項目・無効な期間・実行の直前の確かめ直しを、決めた場面で比べる。
実行: python -m unittest tests.test_rust_periodrun -v
"""
import json,os,subprocess,sys,tempfile,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path[:0]=[str(ROOT),str(ROOT/'lib'),str(ROOT/'tests')]
import test_rust_rnelayout as L  # noqa: E402
from test_rust_navi import fake_dll,read_trace  # noqa: E402
import golden  # noqa: E402
from test_rust_parity import core_exe  # noqa: E402

PY_RUNNER=r"""
import json,os,sys
sys.path[:0]=[sys.argv[1],sys.argv[1]+'/lib',sys.argv[1]+'/tests']
import test_rust_navi as TN
import navigator_api as N
import app,navi_crosstab
from datetime import datetime
case=json.loads(sys.stdin.read())
a=TN.py_api(os.environ['FAKE_DLL'])
app._rne_conditions=lambda job:(navi_crosstab.read_conditions(case['rne_path']) if case.get('rne_path') else None)
try:
 a.open_session('ok','pw','');h=a.open_catalog(case['catalog'])[0]
 now=datetime.fromisoformat(case['today']+'T09:00:00')
 spec=app.apply_dynamic_period(a,h,case['job'],now,'線')
 if case.get('disturb') and spec:
  if spec.get('h_item'):a.change_cond_period(spec['h_item'],{'range':'between','lvalue':'2020/01/01','rvalue':'2020/01/02'})
  elif spec.get('h_cp'):a.change_period(spec['h_cp'],0,'20250400','20250600','')
 if case['ensure']:app.ensure_period_before_execute(a,spec,case['job'],'線')
 out={'ok':spec}
except Exception as e:out={'error':str(e)}
print(json.dumps(out,ensure_ascii=False,default=str))
"""


def cond_rne(path,items=('受注日',),dates=None):
 """条件欄に指定の項目が並ぶ RNE（名前は cats.RNE にして、偽の DLL が時間型の管理ポイントを持つ形で開く）。"""
 extra=[];ids=[]
 for i,name in enumerate(items):
  oid=20+i;ids.append(oid)
  value=(dates or {}).get(name,'2026/1/1')
  extra+=L.cond_item(oid,name,value,2 if value else 0,3,['x'])
 Path(path).write_bytes(L.to_bytes(L.build(conds=False,extra=extra,cond_ids=tuple(ids))))


class PeriodRunParityTest(unittest.TestCase):
 maxDiff=None

 def env(self,t,trace):
  return dict(os.environ,NAVI_TEST_CODEPAGE='cp932',FAKENAVI_TRACE=str(trace),FAKE_DLL=str(fake_dll()),PYTHONIOENCODING='utf-8')

 def flow(self,job,ensure=False,items=('受注日',),dates=None,rne=True,today='2026-10-27',disturb=False):
  with tempfile.TemporaryDirectory() as tmp:
   t=Path(tmp).resolve();(t/'dll').mkdir();(t/'rne').mkdir()
   dll=t/'dll'/'SymNaviA.dll';dll.write_bytes(fake_dll().read_bytes())
   rp=t/'rne'/'cats.RNE';cond_rne(rp,items,dates)
   case={'job':job,'ensure':ensure,'disturb':disturb,'today':today,'catalog':str(rp),'rne_path':str(rp) if rne else ''}
   res={}
   norm=lambda v:json.loads(json.dumps(v,ensure_ascii=False).replace(str(t),'<T>').replace(str(t).replace('\\','\\\\'),'<T>'))
   def py_side():
    r=subprocess.run([sys.executable,'-c',PY_RUNNER,str(ROOT)],input=json.dumps(case,ensure_ascii=False),capture_output=True,text=True,encoding='utf-8',
                     timeout=180,env=self.env(t,t/'py.trace'))
    if r.returncode:raise AssertionError(r.stderr[-2500:])
    return {'res':norm(json.loads(r.stdout.strip().splitlines()[-1])),'trace':norm(read_trace(t/'py.trace'))}
   # 段 9b: Python の側（結果と、偽の DLL が記録した呼び出し）は、写し取った答えで比べる（Linux だけ。理由は tests/golden.py）
   pyv=golden.answer(__name__,'period_flow',{'case':case,'items':list(items),'dates':dates},t,py_side,salt=PY_RUNNER,restore=False)
   res['py']=pyv['res']
   ops=[{'op':'open_session','user':'ok','password':'pw','server':''},{'op':'open_catalog','path':str(rp)},
        {'op':'period_flow','job':job,'today':today,'ensure':ensure,'disturb':disturb,'rne_path':case['rne_path']}]
   q=json.dumps({'fn':'navi_run','args':{'dll':str(dll),'ops':ops}},ensure_ascii=False)+'\n'
   p=subprocess.run([str(core_exe()),'call'],input=q,capture_output=True,text=True,encoding='utf-8',timeout=180,env=self.env(t,t/'rs.trace'))
   self.assertEqual(p.returncode,0,p.stderr[-1500:])
   o=json.loads(p.stdout.strip().splitlines()[-1]);self.assertTrue(o['ok'],o)
   last=o['result'][-1]
   res['rs']={'error':last['error']} if 'error' in last else {'ok':last['ok']}
   py,rs=res['py'],norm(res['rs'])
   self.assertEqual(rs,py,'結果')
   tp,tr=pyv['trace'],norm(read_trace(t/'rs.trace'))
   self.assertEqual(tr,tp,'呼び出しの順序と引数')
   return py

 def pt(self,**kw):
  return {'period':dict({'enabled':True,'target':'point','control_point':'月度','unit':'month','from_offset':-1,'to_offset':0},**kw)}

 def test_control_point_periods(self):
  r=self.flow(self.pt());self.assertEqual((r['ok']['from_time'],r['ok']['to_time'],r['ok']['condition']),('20260900','20261000',0))
  r=self.flow(self.pt(unit='day',from_offset=-7,to_offset=-1));self.assertEqual((r['ok']['from_time'],r['ok']['condition']),('20261020',1))
  self.assertIn('target',self.flow(self.pt(control_point=''))['ok'],'名前を決めない（自動で選ぶ）')
  self.assertIn('error',self.flow(self.pt(control_point='無い管理ポイント')))
  self.assertIsNone(self.flow({'period':{'enabled':False}})['ok']);self.assertIsNone(self.flow({})['ok']);self.assertIsNone(self.flow({'period':'x'})['ok'])
  for kw in (dict(unit='day',from_offset=0,to_offset=0),dict(from_offset=-14,to_offset=-12),dict(range='from'),dict(unit='week')):
   self.flow(self.pt(**kw))

 def test_ensure_before_execute(self):
  # 実行の直前に読み戻して、必要なら当て直す（偽の DLL は期間を覚えないので、当て直しの道を通る）
  for job in (self.pt(),self.pt(unit='day',from_offset=-3,to_offset=0),self.pt(control_point='')):
   self.flow(job,ensure=True)
   self.flow(job,ensure=True,disturb=True)     # 期間が元に戻っていたら、もう一度当てる
  for rng in ('between','from','to'):
   self.flow(self.cond(range=rng),ensure=True,disturb=True)

 def cond(self,**kw):
  return {'period':dict({'enabled':True,'target':'cond','cond_item':'受注日','range':'between','unit':'month','from_offset':-3,'to_offset':-1},**kw)}

 def test_condition_date_periods(self):
  for rng in ('between','from','to'):
   for unit,fo,to in (('month',-3,-1),('day',-90,0),('month',0,0)):
    self.flow(self.cond(range=rng,unit=unit,from_offset=fo,to_offset=to))
  self.flow(self.cond(),ensure=True);self.flow(self.cond(range='from'),ensure=True);self.flow(self.cond(range='to'),ensure=True)
  for sample in ('2026/1/1','2026/01/01','20260101','2026-01-01',''):
   self.flow(self.cond(),dates={'受注日':sample})

 def test_choosing_the_item(self):
  # 当てる先: 保存した名前・自動（日付の項目が 1 つ）・別の名前が残っていた（差し替え）・絞れない・日付の項目が無い・DLL に無い項目
  self.flow(self.cond(cond_item=''))                       # 自動
  self.flow(self.cond(cond_item='古い名前'))                # 差し替え
  r=self.flow(self.cond(cond_item=''),items=('受注日','出荷日'),dates={'受注日':'','出荷日':''});self.assertIn('error',r)   # 絞れない
  self.flow(self.cond(cond_item=''),items=('受注日','出荷日'),dates={'受注日':'2026/1/1','出荷日':''})
  self.flow(self.cond(cond_item='出荷日'),items=('受注日','出荷日'))
  r=self.flow(self.cond(cond_item=''),items=('営業所',),dates={'営業所':''});self.assertIn('日付の項目がありません',r['error'])
  self.flow(self.cond(cond_item='営業所'),items=('営業所',),dates={'営業所':''})     # 名前で選んだ項目は、日付の値が無くても当てる
  self.assertIn('error',self.flow(self.cond(cond_item='倉入'),items=('倉入_年月日',)))     # DLL の条件欄に無い項目
  self.flow(self.cond(),rne=False)                         # RNE の条件欄を読めない → 保存した名前
  # DLL がいまの条件を読めない（日付の書き方が分からない）ときは、RNE に入っている日付の書き方を使う
  for sample in ('2026/01/01','20260101','2026-01-01'):
   self.flow(self.cond(cond_item='区分'),items=('区分',),dates={'区分':sample})
  self.assertIn('error',self.flow(self.cond(cond_item=''),rne=False))



class PureRulesParityTest(unittest.TestCase):
  """読み戻しの判定と、当てる先の決め方は、記録（ログ）にしか出ないので、Python の関数と直接比べる。"""

  def rust(self,cases):
   q=json.dumps({'fn':'period_pure','args':{'cases':cases}},ensure_ascii=False)+'\n'
   r=subprocess.run([str(core_exe())+'','call'],input=q,capture_output=True,text=True,encoding='utf-8',timeout=120)
   assert r.returncode==0,r.stderr[-1500:]
   o=json.loads(r.stdout.strip().splitlines()[-1]);assert o['ok'],o;return o['result']

  def test_random(self):
   import random
   rnd=random.Random(20261211);cases=[]
   dates=['','2026/7/1','2026/07/01','20260701','2026-07-01','2026/9/30','abc','2020/1/1']
   for _ in range(600):
    spec={'range':rnd.choice(['between','from','to','x']),'lvalue':rnd.choice(dates),'rvalue':rnd.choice(dates)}
    got=rnd.choice([None,{'lvalue':rnd.choice(dates),'rvalue':rnd.choice(dates)}])
    cases.append({'kind':'cond_readback','spec':spec,'got':got})
   digits=['','202609','20260900','2026-09','２０２６０９００','20261000','abc','202604','20250400']
   for _ in range(600):
    unit=rnd.choice(['month','day'])
    ft,tt=(('20260900','20261000') if unit=='month' else ('20261026','20261027'))
    spec={'unit':unit,'from_time':ft,'to_time':tt,
          '_before':rnd.choice([None,['202604','202606'],['20250400','20250600'],['202609','202610'],['202504','202506']])}
    stage=rnd.choice(['before','after','pre_execute','reapplied'])
    got=rnd.choice([None,{'condition':0,'from':rnd.choice(digits),'to':rnd.choice(digits)},{'condition':0,'from':'20250400','to':'20250600'}])
    cases.append({'kind':'period_readback','spec':spec,'stage':stage,'got':got})
   names=['受注日','出荷日','営業所','区分','払出日']
   for _ in range(500):
    conds=rnd.choice([None]+[[{'name':n,'value':rnd.choice(['','2026/1/1',' ']),'range':rnd.choice([0,0,2,4]),'date':rnd.random()<0.6} for n in rnd.sample(names,rnd.randint(0,4))]])
    saved=rnd.choice(['','受注日','  出荷日 ','古い名前'])
    cases.append({'kind':'resolve','saved':saved,'conds':conds})
   def live():
    import app,navi_period
    out=[]
    for c in cases:
     if c['kind']=='cond_readback':out.append(navi_period.cond_readback(c['spec'],c['got']))
     elif c['kind']=='period_readback':
      spec_py=dict(c['spec']);spec_py['_before']=tuple(c['spec']['_before']) if c['spec']['_before'] else None
      v=app._period_readback(spec_py,c['stage'],c['got'],{'name':'x'},'線')
      b=spec_py.get('_before')
      out.append([v,list(b) if b else None])
     else:out.append(list(navi_period.resolve_cond_item(c['saved'],c['conds'])))
    return out
   want=golden.answer(__name__,'pure_rules',cases,None,live)   # 段 9b: 写し取った答えで比べる（Linux だけ。理由は tests/golden.py）
   got=self.rust(cases)
   bad=[(cases[i],want[i],got[i]) for i in range(len(cases)) if want[i]!=got[i]]
   self.assertEqual(bad[:3],[],f'{len(bad)}/{len(cases)} 件が食い違う')


if __name__=='__main__':
 unittest.main()
