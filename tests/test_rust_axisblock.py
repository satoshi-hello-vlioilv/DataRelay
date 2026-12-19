"""実行で分かったことの後始末（desktop/core/src/axisblock.rs・段 N4-11）が、Python（app.py の block_row_axis・drop_split_plans）と
同じ写しの中身・同じ答えになるか。

tests/test_rust_writes.py と同じく、同じ設定の写しを 2 つ用意し（片方を Python、片方を Rust が受け持つ）、同じ呼び出しを同じ順で流して、
表（rne_axis_blocks・split_plans）の中身と版、返した値を比べる。
軸の名前が空・同じ軸を 2 度（上書き）・長い言葉（400 字で切る）・日本語・割り当てが無い RNE の取り下げ・ある RNE の取り下げ・別の RNE は残る、を確かめる。
実行: python -m unittest tests.test_rust_axisblock -v
"""
import json,os,sqlite3,subprocess,sys,unittest
from contextlib import closing

sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import test_rust_save  # noqa: E402
from test_rust_parity import ROOT  # noqa: E402
from test_rust_config import MAKE,full_cfg  # noqa: E402

NOW='2026-11-02T09:05:07.123456'

PYCALLS=r"""
import json,sys,time
sys.path[:0]=[sys.argv[1],sys.argv[1]+'/lib']
from datetime import datetime as _dt
import app
class Fixed(_dt):
 @classmethod
 def now(cls,tz=None):return _dt.fromisoformat(sys.argv[2])
app.datetime=Fixed
out=[]
for c in json.loads(sys.stdin.read()):
 if c['op']=='block':out.append(app.block_row_axis(c['rne'],c['axis'],c['reason'],c['message'],c['parts'],c['values']))
 else:out.append(app.drop_split_plans(c['rne'],c['reason']))
deadline=time.time()+60
while app.settings_flush_pending() and time.time()<deadline:time.sleep(0.05)
print(json.dumps(out))
"""


def dump(db):
 with closing(sqlite3.connect(str(db))) as c:
  c.row_factory=sqlite3.Row
  rows=lambda sql:[dict(r) for r in c.execute(sql)]
  return {'blocks':rows('SELECT * FROM rne_axis_blocks ORDER BY rne_key,axis_name'),
          'plans':rows('SELECT rne_key,mode,parts FROM split_plans ORDER BY rne_key,mode,parts'),
          'revision':c.execute("SELECT value FROM schema_info WHERE key='settings_revision'").fetchone()[0]}


class AxisBlockParityTest(unittest.TestCase):
 maxDiff=None
 gold_py=True   # 段 9f: 材料の設定の写し・Python の答え・Python が動いたあとの写しを、写し取った物から置く（tests/materials.py）
 setUpClass=classmethod(test_rust_save.SaveParityTest.setUpClass.__func__)
 tearDownClass=classmethod(test_rust_save.SaveParityTest.tearDownClass.__func__)
 env,paths,py,twin=(getattr(test_rust_save.SaveParityTest,k) for k in ('env','paths','py','twin'))

 def rust_calls(self,name,calls):
  out=[]
  for c in calls:
   a=dict(c,base=str(ROOT))
   r=subprocess.run([str(self.exe),'call'],input=json.dumps({'fn':'axis_block','args':a},ensure_ascii=False)+'\n',env=dict(self.env(name),DATARELAY_FIXED_NOW=NOW),
                    cwd=str(ROOT),capture_output=True,text=True,encoding='utf-8',timeout=120)
   if r.returncode:raise AssertionError(r.stderr[-2000:])
   o=json.loads(r.stdout.strip().split('\n')[-1]);self.assertTrue(o['ok'],o)
   self.assertNotIn('unsure',o['result'],o);out.append(o['result']['v'])
  return out

 def plan(self,rne,mode,parts):
  return ["INSERT INTO split_plans(rne_key,mode,parts,rne_path,rne_mtime_ns,rne_size,columns_json,plan_json,keys_json,anchors_json,row_json,observed_speedup,rows,cols,source,proven_at) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
          [self.key(rne),mode,parts,rne,'1',1,'[]','{}','[]','[]','',1.5,10,2,'影実行','2026-11-01T12:00:00']]

 def key(self,p):
  return os.path.normcase(os.path.normpath(str(__import__('pathlib').Path(p).resolve())))

 def test_block_and_drop(self):
  a,b=str(self.t/'a.RNE'),str(self.t/'b.RNE')      # 実在する場所の名前を使う（Windows は、ドライブの無い名前の決め方が Python と Rust で変わりうる）
  self.py(MAKE,'ab',json.dumps({'cfg':full_cfg(''),'sql':[self.plan(a,'column',2),self.plan(a,'row',3),self.plan(b,'column',2)]},ensure_ascii=False))
  self.twin('ab','abpy','abrs')
  calls=[
   {'op':'block','rne':a,'axis':'','reason':'長すぎる','message':'','parts':2,'values':10},
   {'op':'block','rne':a,'axis':'工場','reason':'長すぎる','message':'KVR52020 検索条件式が長すぎます','parts':3,'values':120},
   {'op':'block','rne':a,'axis':'工場','reason':'値が多い','message':'x'*500,'parts':4,'values':900},
   {'op':'block','rne':b,'axis':'日','reason':'期間','message':'あ'*450,'parts':0,'values':0},
   {'op':'drop','rne':str(self.t/'none.RNE'),'reason':'無い'},
   {'op':'drop','rne':a,'reason':'失敗した'},
   {'op':'drop','rne':a,'reason':'もう無い'},
  ]
  p=self.py(PYCALLS,'abpy',json.dumps(calls,ensure_ascii=False),NOW)
  r=self.rust_calls('abrs',calls)
  self.assertEqual(p,r)
  self.assertEqual(p,[False,True,True,True,0,2,0])
  dp,dr=dump(self.paths('abpy')[0]),dump(self.paths('abrs')[0])
  self.assertEqual(dr['blocks'],dp['blocks'])
  self.assertEqual(dr['plans'],dp['plans'])
  self.assertEqual(len(dp['blocks']),2)
  self.assertEqual(len(dp['blocks'][0]['server_message'])+len(dp['blocks'][1]['server_message']),800)
  self.assertEqual([x['parts'] for x in dp['plans']],[2])     # b の割り当てだけ残る


if __name__=='__main__':unittest.main()
