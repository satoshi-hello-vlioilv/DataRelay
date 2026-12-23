"""配布の ZIP を検めて版として置く 3 ルート（POST /api/release/inspect・publish・GET /api/release/progress。desktop/core/src/releasepub.rs・段 R6）が、
Python（lib/navi_web.py・lib/navi_release.py）と同じ結果になるか。

試験ごとに小さなアプリの場所と配布の置き場を作り、本物の形の ZIP（頭に DataRelay/・欠かせない物・置かない物・危ない道・入れ子）を作って、同じ問い合わせを
Python と Rust に流す。比べるのは、答えと、置き場に残った versions\\<版>\\（中身と目録）。置く作業は裏の糸なので、問い合わせの間に待ちを挟む。
読めない形・壊れた ZIP は、Python の答え（例外の文）が決まらないので、Rust は書かずに Python へ回すことも確かめる。
実行: python -m unittest tests.test_rust_releasepub -v
"""
import json,os,re,subprocess,sys,unittest,zipfile
from pathlib import Path

sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import test_rust_defaults as D  # noqa: E402
import test_rust_writes as W  # noqa: E402
import golden  # noqa: E402

post,get=D.U.post,D.get
ASK_SLEEP=W.ASK.replace("for q in json.loads(sys.stdin.read()):\n r=t.open(","for q in json.loads(sys.stdin.read()):\n if 'sleep' in q:\n  time.sleep(q['sleep']);out.append({'status':0,'body':'{}'});continue\n r=t.open(")
VERSION_PY="APP_VERSION='9.9.9'; APP_VERSION_TITLE='試験'; APP_RELEASED_AT='2026-12-01'\n"


def make_zip(path,head='DataRelay/',version_text=VERSION_PY,extra=(),drop=(),method=zipfile.ZIP_DEFLATED):
 files={'app.py':'print(1)\n','sidecar.py':'x','lib/navi_version.py':version_text,'templates/index.html':'<html>','DataRelay.exe':'MZ'+'\0'*500,
        'lib/other.py':'y'*3000,'static/a.js':'z','config/rne/a.RNE':'rne','config/install.json':'{}','config/local.json':'{}','data/data.json':'{}',
        '__pycache__/x.pyc':'c','lib/__pycache__/y.pyc':'c','versions/1.0.0/manifest.json':'{}'}
 for k in drop:files.pop(k,None)
 with zipfile.ZipFile(path,'w',method) as z:
  for k,v in files.items():z.writestr(head+k,v)
  for k,v in extra:z.writestr(k,v)
 return str(path)


class ReleasePubParityTest(D.DefaultsParityTest):
 test_full_defaults=test_missing_and_broken_defaults=test_odd_shapes_go_to_python=test_unreachable_and_dev_tree=test_offer_in_installed_app=None
 test_offer_diff_buckets=test_restart_check_when_idle=None

 def gold_salt(self):return ASK_SLEEP

 def py(self,name,reqs,app):
  r=subprocess.run([D.U.ref_python(),'-c',ASK_SLEEP,str(app),D.U.NOW],input=json.dumps(reqs,ensure_ascii=False),env=self.env(name),cwd=str(app),capture_output=True,text=True,encoding='utf-8',timeout=300)
  if r.returncode:raise AssertionError(r.stderr[-3000:])
  return json.loads(r.stdout.strip().split('\n')[-1])

 def rust(self,name,reqs,app):
  lines=''.join((json.dumps({'sleep':q['sleep']}) if 'sleep' in q else json.dumps({'method':q['method'],'path':q['path'],'query':'','body':q.get('body',''),'headers':{'Content-Type':q.get('type','application/json')}},ensure_ascii=False))+'\n' for q in reqs)
  r=subprocess.run([str(self.exe),'answer','--base',str(app)],input=lines,env=dict(self.env(name),DATARELAY_FIXED_NOW=D.U.NOW),cwd=str(app),capture_output=True,text=True,encoding='utf-8',timeout=300)
  if r.returncode:raise AssertionError(r.stderr[-3000:])
  return [json.loads(x) for x in r.stdout.split('\n') if x.strip()]

 def mask(self,v,name,side):
  text=json.dumps(super().mask(v,name,side),ensure_ascii=False)
  for k in ('startedAt','endedAt','elapsed'):text=re.sub(r'"%s": [0-9.]+'%k,'"%s": 0'%k,text)
  return json.loads(text)

 def tree(self,place):
  out={}
  root=Path(place)/'versions'
  for f in sorted(root.rglob('*')) if root.exists() else []:
   rel=f.relative_to(place).as_posix().replace(f'.{os.getpid()}.','.<pid>.')
   if f.is_dir():out[rel+'/']=None
   elif f.name=='manifest.json' and rel.count('/')==2:
    m=json.loads(f.read_text(encoding='utf-8'));m['placedAt']='<時刻>';m['placedBy']='<人>';m['source']=Path(m['source']).name;out[rel]=m
   else:out[rel]=f.read_bytes().hex()[:60]
  out['<hidden>']=sorted(x.name.replace(f'.{os.getpid()}.','.<pid>.') for x in root.iterdir() if x.name.startswith('.')) if root.exists() else []   # 書きかけの名前の、この試験のプロセス番号は印にする
  return out

 def go(self,name,reqs,expect_pass=(),zips=None,pre=None):
  for s in ('py','rs'):(self.t/(name+s)).mkdir()
  apps={}
  for s in ('py','rs'):
   apps[s]=self.app_tree(name+s)
   if pre:pre(apps[s][1])
  self.me='tester'
  try:
   self.gold_case(name,reqs)
   if self.gold_on():self.py_make(name+'rs')   # Python 側の答えを写しで読むときは、Python 側の材料づくりは要らない
   else:
    for s in ('py','rs'):self.py_make(name+s)
   pm=self.gold_answers(name,reqs,lambda:self.py(name+'py',reqs,apps['py'][0]));rs=self.rust(name+'rs',reqs,apps['rs'][0])
  finally:del self.me
  for i,(q,m,x) in enumerate(zip(reqs,pm,rs)):
   what=f'{i}: {q.get("method","sleep")} {q.get("path","")} {q.get("body","")[:100]}'
   if 'sleep' in q:continue
   if i in expect_pass:self.assertEqual(x['status'],0,what);continue
   self.assertNotEqual(x['status'],0,f'Rust が答えなかった: {what}')
   self.assertEqual(golden.rt(self.mask((x['status'],json.loads(x['body'])),name,'rs')),m['m'],what)
  ptree=self.gold_side(name,'tree',lambda:self.mask(self.tree(apps['py'][1]),name,'py'))
  if not expect_pass:self.assertEqual(self.mask(self.tree(apps['rs'][1]),name,'rs'),ptree,'置き場に残った物が違う')
  return [m['b'] if 'sleep' not in q else {} for q,m in zip(reqs,pm)],ptree

 def test_inspect(self):
  d=self.t/'zips';d.mkdir(exist_ok=True)
  ok=make_zip(d/'ok.zip')
  odd=make_zip(d/'odd.zip',extra=[('Other/lib/navi_version.py',VERSION_PY),('x/y/z/lib/navi_version.py',VERSION_PY),('stray.txt','x'),('../up.txt','x'),('/abs.txt','x'),('DataRelay/data','ファイルの名前が data'),('DataRelay/lib/../escape.txt','x')])
  nested=make_zip(d/'nested.zip',head='root/versions/DataRelay/')
  nomarker=make_zip(d/'nomarker.zip',drop=('lib/navi_version.py',))
  lack=make_zip(d/'lack.zip',drop=('DataRelay.exe',))
  badver=make_zip(d/'badver.zip',version_text="APP_VERSION='abc'\n")
  nover=make_zip(d/'nover.zip',version_text="x=1\n")
  stored=make_zip(d/'stored.zip',method=zipfile.ZIP_STORED)
  top=make_zip(d/'top.zip',head='')
  text=d/'text.zip';text.write_text('not a zip',encoding='utf-8')
  reqs=[post('/api/release/inspect',{'path':p}) for p in (ok,odd,nested,nomarker,lack,badver,nover,stored,top)]
  reqs+=[post('/api/release/inspect',{'path':str(text)}),post('/api/release/inspect',{'path':str(d/'none.zip')}),post('/api/release/inspect',{}),post('/api/release/inspect',{'path':'  '})]
  # 壊れた ZIP・無いファイル・辞書でない本文は Python が答える（test_unreadable_zip_says_why）。ここは Rust が答える物だけ
  nopy=make_zip(d/'nopy.zip',drop=('app.py','sidecar.py'))   # 2.199.0〜: Python を同梱しない zip も受ける
  main=reqs[:9]+[reqs[11],reqs[12],post('/api/release/inspect',{'path':nopy})]
  r,_=self.go('ri',main)
  self.assertEqual((r[0]['ok'],r[0]['version'],r[0]['files']),(True,'9.9.9',8),'置き場・PC の物（install・local・data・versions）と __pycache__ は入れない');self.assertIn('config/install.json（1ファイル）',r[0]['warnings'][0])
  self.assertEqual(len(r[1]['warnings']),3,'DataRelay が複数・外のファイル・置かない物');self.assertEqual(r[1]['files'],9,'data というファイルは入れる・.. を含む道は入れない');self.assertIn('versions',r[2]['warnings'][0])
  self.assertIn('lib/navi_version.py',r[3]['error']);self.assertIn('DataRelay.exe',r[4]['error']);self.assertIn('版を読めません',r[5]['error']);self.assertIn('版を読めません',r[6]['error'])
  self.assertTrue(r[7]['ok'] and r[8]['ok'] and r[11]['ok'],'app.py・sidecar.py の無い zip も受ける');self.assertEqual(r[9]['error'],'ZIP が選ばれていません');self.assertEqual(r[10]['error'],'ZIP が選ばれていません')

 def test_unreadable_zip_says_why(self):
  """壊れた ZIP・無いファイルは、理由を返して置き場に触らない（旧 Python は落ちた）。"""
  d=self.t/'zips2';d.mkdir(exist_ok=True)
  text=d/'text.zip';text.write_text('not a zip',encoding='utf-8')
  (self.t/'rop').mkdir()
  app,place=self.app_tree('rop');self.py_make('rop')
  reqs=[post('/api/release/inspect',{'path':str(text)}),post('/api/release/inspect',{'path':str(d/'none.zip')}),
        post('/api/release/publish',{'path':str(text)}),{'sleep':1.0},get('/api/release/progress')]
  out=[x for x,q in zip(self.rust('rop',reqs,app),reqs) if 'sleep' not in q];b=[json.loads(x['body']) for x in out]
  self.assertEqual([x['status'] for x in out],[200]*4);self.assertEqual((b[0]['ok'],b[1]['ok'],b[2]['ok']),(False,False,True))
  self.assertIn('ZIP として読めません',b[0]['error']);self.assertIn('ZIP を読めません',b[1]['error'])
  self.assertEqual(b[3]['state'],'failed');self.assertIn('ZIP として読めません',b[3]['error'])
  self.assertFalse((place/'versions').exists(),'置き場にも触らない')

 def test_publish_and_progress(self):
  d=self.t/'zips3';d.mkdir(exist_ok=True)
  ok=make_zip(d/'ok.zip');again=make_zip(d/'again.zip')
  reqs=[post('/api/release/publish',{'path':ok}),{'sleep':2.0},get('/api/release/progress'),get('/api/release/progress'),
        post('/api/release/inspect',{'path':ok}),post('/api/release/publish',{'path':again}),{'sleep':2.0},get('/api/release/progress'),
        post('/api/release/publish',{'path':str(d/'none.zip')}),post('/api/release/publish',{}),post('/api/release/publish',{'path':'  '})]
  def pre(place):
   import time
   for name,age in ((f'.0.0.1.{os.getpid()}.tmp',7200),(f'.0.0.2.{os.getpid()}.tmp',10)):
    q=place/'versions'/name;q.mkdir(parents=True);(q/'x').write_text('x',encoding='utf-8');os.utime(q,(time.time()-age,time.time()-age))
  r,tree=self.go('rp',reqs,pre=pre)
  self.assertEqual(tree['<hidden>'],['.0.0.2.<pid>.tmp'],'1 時間より古い書きかけだけ片付ける')
  self.assertTrue(r[0]['ok']);p=r[2]
  self.assertEqual((p['state'],p['stage'],p['ok'],p['result']['ok'],p['result']['files']),('done','finish',True,True,8))
  self.assertEqual((p['done'],p['total']),(8,8))
  self.assertNotIn('logged',p,'終わりを記録に残す前の写しを返す');self.assertTrue(r[3]['logged'],'次に読むと、記録に残した印がある')
  self.assertFalse(r[4]['ok']);self.assertTrue(r[4]['exists'])
  p2=r[7];self.assertEqual(p2['state'],'failed');self.assertIn('版 9.9.9 はもう置いてあります',p2['error'])
  self.assertEqual((r[8]['ok'],r[9]['error'],r[10]['error']),(False,'ZIP が選ばれていません','ZIP が選ばれていません'))
  m=tree['versions/9.9.9/manifest.json'];self.assertEqual(m['payload'],['DataRelay.exe','app.py','config/rne','lib','sidecar.py','static','templates'])
  self.assertEqual([f['path'] for f in m['files']][:3],['DataRelay.exe','app.py','config/rne/a.RNE'])
  self.assertNotIn('versions/9.9.9/config/install.json',tree);self.assertNotIn('versions/9.9.9/__pycache__/x.pyc',tree)

 def test_progress_when_nothing_was_placed_here(self):
  """何も置いていなければ、「何もしていない」と答える。"""
  (self.t/'rnp').mkdir();app,place=self.app_tree('rnp');self.py_make('rnp')
  out=self.rust('rnp',[get('/api/release/progress')],app)
  self.assertEqual((out[0]['status'],json.loads(out[0]['body'])['state']),(200,'idle'))


if __name__=='__main__':
 unittest.main()
