"""調べものを裏で走らせる口（POST /api/inspect-task/<kind>・POST /api/inspect-task/all・GET /api/inspect-task/<kind>。
desktop/core/src/inspecttask.rs）が、Python（app.py の inspect_tasks・lib/navi_web.py の start_inspect_task・start_inspect_all・get_inspect_task）と
同じ答え・同じ状態の移り変わりになるか。

調べる中身は登録済みの口（period-control-points・column-plan・row-split-plan・variants/count）を呼ぶので、中身そのものの突き合わせは
それぞれの試験（test_rust_inspectroutes など）が受け持つ。ここでは、
  1. 始める前の状態・知らない種類・始めた答え・終わったあとの状態（結果・失敗の文・対象の名前と RNE の名前・steps・見込みと実測）を、
     RNE を開く手前で終わる場面（接続情報が無い）で Python と比べる（どの OS でも）。時刻（started・elapsed・expected）は流すたびに違うので外す。
  2. Rust が答えずに Python へ回す形（辞書でない本文）。
  3. 偽の DLL を通る全部の流れ（RNEを調査 → 控えが残り master が付く）は Rust だけで流して形を確かめる（Python と比べるのは Windows の CI だけ）。
実行: python -m unittest tests.test_rust_inspecttask -v
"""
import json,os,subprocess,sys,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path[:0]=[str(ROOT),str(ROOT/'lib'),str(ROOT/'tests')]
import test_rust_inspectroutes as I  # noqa: E402
import test_rust_rnemaster as M  # noqa: E402
from test_rust_writes import post  # noqa: E402

get=M.get
ASK_SLEEP=M.D.DIAG_ASK.replace("for q in json.loads(sys.stdin.read()):\n r=t.open(","for q in json.loads(sys.stdin.read()):\n if 'sleep' in q:\n  time.sleep(q['sleep']);out.append({'status':0,'body':'{}'});continue\n r=t.open(")
TIMES=('started','elapsed','expected')


def strip(v):
 """流すたびに違う時刻・所要秒を外す。"""
 if isinstance(v,dict):return {k:strip(x) for k,x in v.items() if k not in TIMES}
 if isinstance(v,list):return [strip(x) for x in v]
 return v


class InspectTaskParityTest(I.RouteParityTest):
 for _n in [n for n in dir(I.RouteParityTest) if n.startswith('test_')]:locals()[_n]=None
 del _n

 def py_run(self,name,reqs):
  r=subprocess.run([M.D.test_rust_save.ref_python(),'-c',ASK_SLEEP,str(ROOT),M.D.NOW],input=json.dumps(reqs,ensure_ascii=False),env=self.env(name),cwd=str(ROOT),
                   capture_output=True,text=True,encoding='utf-8',timeout=300)
  if r.returncode:raise AssertionError(r.stderr[-3000:])
  return json.loads(r.stdout.strip().split('\n')[-1])

 def rust_run(self,name,reqs):
  lines=''.join((json.dumps({'sleep':q['sleep']}) if 'sleep' in q else json.dumps({'method':q['method'],'path':q['path'],'query':'','body':q.get('body',''),
                 'headers':{'Content-Type':q.get('type','application/json')}},ensure_ascii=False))+'\n' for q in reqs)
  r=subprocess.run([str(self.exe),'answer','--base',str(ROOT)],input=lines,env=dict(self.env(name),DATARELAY_FIXED_NOW=M.D.NOW),cwd=str(ROOT),
                   capture_output=True,text=True,encoding='utf-8',timeout=300)
  self.rust_stderr=r.stderr
  if r.returncode:raise AssertionError(r.stderr[-3000:])
  return [json.loads(x) for x in r.stdout.split('\n') if x.strip()]

 def compare(self,name,reqs,expect_pass=()):
  self.base(name,with_dll=False);self.twin(name,name+'py',name+'rs')
  py=self.py_run(name+'py',reqs);rs=self.rust_run(name+'rs',reqs)
  for i,(q,p,x) in enumerate(zip(reqs,py,rs)):
   if 'sleep' in q:continue
   what=f'{i}: {q["method"]} {q["path"]} {q.get("body","")[:80]}'
   if i in expect_pass:self.assertEqual(x['status'],0,what);continue
   self.assertNotEqual(x['status'],0,f'Rust が答えなかった: {what}')
   same=lambda body,n:strip(json.loads(body.replace(json.dumps(str(self.t/n))[1:-1],'ENV')))
   self.assertEqual((x['status'],same(x['body'],name+'rs')),(p['status'],same(p['body'],name+'py')),what)
  return [json.loads(p['body']) if 'sleep' not in q else {} for q,p in zip(reqs,py)]

 def test_states_match_python_before_the_dll(self):
  P=lambda k,b:post(f'/api/inspect-task/{k}',b)
  G=lambda k:get(f'/api/inspect-task/{k}')
  nap={'sleep':1.5}
  kinds=('read','column','row','variants','all','zzz')
  reqs=[G(k) for k in kinds]                                         # 0-5: まだ始めていない状態・知らない種類
  reqs+=[P('zzz',{}),P('read',{}),nap,G('read'),                      # 6-9: 知らない種類の始め・RNE の指定が無い失敗
         P('read',{'job_id':'j_none'}),nap,G('read'),                  # 10-12: 対象の名前と RNE の名前を控えから補う・失敗の文・2 回目は実測がある
         P('read',{'job_id':'j_csv','job_name':'画面の名前','rne_path':'/x/画面.RNE'}),nap,G('read'),   # 13-15: 画面が名乗った値を優先
         P('column',{'job_id':'j_csv','rne_path':'/x/別.RNE'}),nap,G('column'),   # 補うのは足りない方だけ（名前は控えから・RNE の名前は画面の値）
         P('column',{}),P('row',{'job_id':'j_gone'}),P('variants',{'job_id':'j_csv'}),nap,G('column'),G('row'),G('variants'),   # 16-25（列・行・値）
         P('all',{'job_id':'j_csv'}),nap,nap,G('all'),                 # 26-29: 3 つ続けて走る（steps・error・master は DLL が無いので付かない）
         P('all',{}),nap,nap,G('all')]                                # 30-33: 2 回目（実測あり）
  b=self.compare('t1',reqs)
  self.assertEqual((b[0]['running'],b[0]['kind'],b[0]['percent'],b[0]['result']),(False,'read',0.0,None))
  self.assertEqual(b[5],{'ok':False,'error':'知らない調べもの: zzz'})
  self.assertEqual(b[7]['started'],True);self.assertEqual(b[7]['title'],'中身を読む')
  s=b[9];self.assertFalse(s['running']);self.assertEqual((s['stage'],s['percent'],s['measured']),('完了',100.0,False))
  self.assertEqual(s['error'],'RNEファイルを指定してください')
  t=b[12];self.assertEqual((t['job'],t['job_id'],t['rne'],t['measured']),('名none','j_none','cats.RNE',True))
  self.assertIn('接続情報が登録されていません',t['error'])
  u=b[15];self.assertEqual((u['job'],u['rne']),('画面の名前','画面.RNE'))
  a=b[29];self.assertFalse(a['running']);self.assertEqual([x['kind'] for x in a['steps']],['read','column','row'])
  self.assertFalse(a['result']['ok']);self.assertTrue(a['error'].startswith('中身を読む: '),a['error'])
  self.assertEqual((a['job'],a['rne']),('名csv','cats.RNE'))
  c=b[18];self.assertEqual((c['job'],c['rne']),('名csv','別.RNE'))

 def test_odd_bodies_go_to_python(self):
  P=lambda k,b:post(f'/api/inspect-task/{k}',b)
  reqs=[P('read','[1]'),P('column','[1]')]   # all は決めた 500（tests/test_rust_nondict.py）
  self.base('t2',with_dll=False)
  rs=self.rust_run('t2',reqs)
  self.assertEqual([x['status'] for x in rs],[0,0],'辞書でない本文は Python が答える（始めない）')
  rs=self.rust_run('t2',reqs+[get('/api/inspect-task/read'),get('/api/inspect-task/row'),post('/api/inspect-task/read',{}),{'sleep':1.5},get('/api/inspect-task/read')])
  self.assertEqual(rs[2]['status'],0,'始めるのを Python へ回した種類は、Python が状態を持つので読む側も回す')
  self.assertEqual(rs[3]['status'],200,'始めていない種類は、空の状態を答える')
  self.assertEqual((rs[4]['status'],rs[6]['status']),(200,200),'そのあと Rust が始めれば、読む側も Rust が答える')

 def test_rust_alone_through_the_fake_dll(self):
  """偽の DLL を通る全部の流れ。RNEを調査 → 3 つの結果・steps・控え（master）が付き、控えが残る。"""
  self.cp932=True
  self.base('t3');self.vault('t3')
  P=lambda k,b:post(f'/api/inspect-task/{k}',b)
  G=lambda k:get(f'/api/inspect-task/{k}')
  reqs=[P('read',{'job_id':'j_csv'}),P('read',{'job_id':'j_csv'}),{'sleep':4.0},G('read'),P('all',{'job_id':'j_csv','job_name':'名csv'}),{'sleep':12.0},G('all'),
        post('/api/rne-master',{'job_id':'j_csv'})]
  rs=self.rust_run('t3',reqs)
  b=[json.loads(x['body']) if x['status'] and x['body'] else None for x in rs]
  self.assertTrue(b[0]['started'])
  self.assertTrue(b[1].get('busy') or b[1].get('started'),'2 回目は、走っていれば断り、終わっていれば始まる')
  r=b[3];self.assertFalse(r['running'],r);self.assertTrue(r['result']['ok'],r['result']);self.assertIn('points',r['result'])
  a=b[6];self.assertFalse(a['running'],a);self.assertEqual((a['expected'],a['measured']),(54.0,False),'見込みは read 22 + column 8 + row 24')
  self.assertTrue(a['result']['ok'],a['result'])
  self.assertEqual([(x['kind'],x['ok']) for x in a['result']['steps']],[('read',True),('column',True),('row',True)])
  self.assertEqual(a['result']['master']['state'] in ('fresh','stale','none'),True)
  self.assertTrue(a['result']['master']['columns']['have'],'列の控えが残った')
  self.assertEqual(a['result']['master'],b[7]['master'],'rne-master と同じ中身')


if __name__=='__main__':
 unittest.main()
