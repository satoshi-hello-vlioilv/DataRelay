"""DLL の探索と素性の判定（desktop/core/src/naviscan.rs・段 N2a）が、Python（lib/navigator_api.py）と同じか。

DLL そのものは読み込まない部分（PE ヘッダーの読み取り・フォルダー名の読み取り・必要条件・共有上の判定・探索・候補の並べ方）を、
合成した PE ファイルと、作ったフォルダーの木で、Python と Rust の両方へ流して比べる。木は同じ物を両方が読むので、道の書き換えは要らない。
実行: python -m unittest tests.test_rust_naviscan -v
"""
import json,os,random,struct,subprocess,sys,tempfile,unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parent.parent
sys.path[:0]=[str(ROOT),str(ROOT/'lib'),str(ROOT/'tests')]
from test_rust_parity import core_exe  # noqa: E402
import golden  # noqa: E402


def make_pe(machine=0x8664,names=(b'NaviOpenCatalog',b'NaviA',b'NaviZ'),magic=0x20b,nul=True,count=None,rva=True,sig=b'PE\0\0',lfanew=0x80,sections=1,vsize=0x400):
 """正しい形の PE（エクスポート表つき）を作る。引数で壊し方を選ぶ。"""
 opt_size=240 if magic==0x20b else 224
 raw=0x400;va=0x1000
 dos=bytearray(0x80);dos[0:2]=b'MZ';struct.pack_into('<I',dos,0x3c,lfanew)
 coff=struct.pack('<HHIIIHH',machine,sections,0,0,0,opt_size,0x2022)
 opt=bytearray(opt_size);struct.pack_into('<H',opt,0,magic)
 dd=96 if magic==0x10b else 112
 if rva:struct.pack_into('<I',opt,dd,va)
 sec=bytearray(40);struct.pack_into('<IIII',sec,8,vsize,va,0x400,raw)
 head=bytes(dos)+sig+coff+bytes(opt)+bytes(sec)*max(sections,0)
 body=bytearray(0x400)
 n=len(names) if count is None else count
 struct.pack_into('<I',body,24,n);struct.pack_into('<I',body,32,va+0x100)
 pos=0x200;ptrs=[]
 for nm in names:
  ptrs.append(va+pos);body[pos:pos+len(nm)+(1 if nul else 0)]=nm+(b'\0' if nul else b'');pos+=len(nm)+1
 for i,p in enumerate(ptrs):struct.pack_into('<I',body,0x100+i*4,p)
 return head.ljust(raw,b'\0')+(bytes(body) if nul else bytes(body[:pos-1]))     # 終わりの 0 を含めない（最後の名前がファイルの終わりで切れる）


def run_rust(ops):
 q=json.dumps({'fn':'navi_scan','args':{'ops':ops}},ensure_ascii=False)+'\n'
 r=subprocess.run([str(core_exe()),'call'],input=q,capture_output=True,text=True,encoding='utf-8',timeout=120)
 if r.returncode:raise AssertionError(r.stderr[-2000:])
 a=json.loads(r.stdout.strip().splitlines()[-1])
 if not a['ok']:raise AssertionError(a['error'])
 return a['result']


def py_one(o):
 import navigator_api as N
 op=o['op']
 if op=='pe_bits':return N.pe_bits(o['path'])
 if op=='pe_exports':return N.pe_exports(o['path'])
 if op=='describe_dll_folder':return N.describe_dll_folder(o['name'])
 if op=='requirement':return N.dll_requirement(o.get('base'),o.get('roots'))
 if op=='is_network_path':return N.is_network_path(o['path'])
 if op=='dll_refusal':return N.dll_refusal(o['path'])
 if op=='windows_is_absolute':
  from pathlib import PureWindowsPath
  return PureWindowsPath(o['path']).is_absolute()
 if op=='default_roots':return [str(x) for x in N.default_search_roots(o.get('base'))]
 if op=='scan':return N.scan_dll_roots([Path(x) for x in o['roots']],max_depth=o.get('depth',3),limit=o.get('limit',200))
 if op=='candidates':
  return [str(x) for x in N.candidate_dlls(o.get('configured'),[Path(x) for x in o.get('extra',[])],o.get('local_only',False),o.get('local_root'),
                                          [Path(x) for x in o['search_roots']] if 'search_roots' in o else None)]
 raise KeyError(op)


def norm(v):
 return json.loads(json.dumps(v,ensure_ascii=False,sort_keys=True,default=str))


class NaviScanTest(unittest.TestCase):
 maxDiff=None

 def both(self,ops,t=None):
  """t: 試験が作った木（一時フォルダー）。Python の答えは、頼みと木の中身を鍵に、写しから引く（段 9l）。"""
  py=golden.answer(__name__,'scan',{'ops':ops,'tree':golden.tree_state(t,mtime=False) if t else None},t,lambda:[norm(py_one(o)) for o in ops]);rs=[norm(x) for x in run_rust(ops)]
  bad=[(ops[i],py[i],rs[i]) for i in range(len(ops)) if py[i]!=rs[i]]
  self.assertEqual(bad[:3],[],f'{len(bad)} 件が食い違う')
  return py

 def test_pe_header_and_exports(self):
  with tempfile.TemporaryDirectory() as tmp:
   t=Path(tmp);files={}
   def put(name,data):
    p=t/name;p.write_bytes(data);files[name]=str(p)
   put('good64.dll',make_pe());put('good32.dll',make_pe(machine=0x14c,magic=0x10b));put('arm64.dll',make_pe(machine=0xaa64));put('other.dll',make_pe(machine=0x1c0))
   put('unsorted.dll',make_pe(names=(b'NaviZ',b'NaviA',b'Navi\xe3B',b'NaviM')))
   put('nonascii.dll',make_pe(names=(b'Navi\xff\xfe',b'Xyz')))
   put('nonul.dll',make_pe(names=(b'NaviA',b'NaviB'),nul=False))
   put('count_more.dll',make_pe(count=5));put('count_less.dll',make_pe(count=1));put('empty_names.dll',make_pe(names=()))
   put('no_exports.dll',make_pe(rva=False));put('bad_sig.dll',make_pe(sig=b'PX\0\0'));put('far_pe.dll',make_pe(lfanew=0x100000))
   put('vsize_small.dll',make_pe(vsize=0x100));put('no_sections.dll',make_pe(sections=0));put('many_sections.dll',make_pe(sections=3))
   good=make_pe();put('trunc_90.dll',good[:0x90]);put('trunc_header.dll',good[:0x300]);put('only_mz.dll',b'MZ');put('mz_short.dll',b'MZ'+b'\0'*0x3a);put('empty.dll',b'');put('text.dll',b'hello world')
   (t/'dir.dll').mkdir()
   ops=[]
   for name in list(files)+['missing.dll','dir.dll']:
    path=files.get(name,str(t/name));ops+=[{'op':'pe_bits','path':path},{'op':'pe_exports','path':path}]
   # ヘッダー付近の 1 バイトを乱数で書き換えた物（エクスポート表の本体は触らない。件数が巨大になると Python が終わらないため）
   rng=random.Random(20261207)
   for i in range(300):
    b=bytearray(good)
    for _ in range(rng.randrange(1,4)):b[rng.randrange(0,0x1f0)]=rng.randrange(256)
    p=t/f'fuzz{i}.dll';p.write_bytes(bytes(b));ops+=[{'op':'pe_bits','path':str(p)},{'op':'pe_exports','path':str(p)}]
   py=self.both(ops,t)
   got={ops[i]['path'].split(os.sep)[-1]:py[i] for i in range(len(ops)) if ops[i]['op']=='pe_bits' and not ops[i]['path'].split(os.sep)[-1].startswith('fuzz')}
   exp={ops[i]['path'].split(os.sep)[-1]:py[i] for i in range(len(ops)) if ops[i]['op']=='pe_exports' and not ops[i]['path'].split(os.sep)[-1].startswith('fuzz')}
   self.assertEqual((got['good64.dll'],got['good32.dll'],got['arm64.dll'],got['other.dll']),(64,32,64,None))
   self.assertEqual(exp['good64.dll'],['NaviA','NaviOpenCatalog','NaviZ'],'名前は並べ替えて返す');self.assertEqual(exp['nonul.dll'],[],'名前の終わりが無いものがあれば、全体を空にする')
   self.assertEqual(exp['nonascii.dll'],['Navi\ufffd\ufffd','Xyz']);self.assertEqual((exp['no_exports.dll'],exp['bad_sig.dll'],exp['empty.dll']),([],[],[]))
   ok=[i for i in range(len(ops)) if ops[i]['path'].split(os.sep)[-1].startswith('fuzz') and ops[i]['op']=='pe_bits']
   self.assertGreater(len({json.dumps(py[i]) for i in ok}),1,'乱数で壊した物に、読める物と読めない物の両方が混じる')

 def test_folder_names_and_requirement(self):
  names=['debugdllVC14','debugdllVC14x64','dllVC14','dllVC14x64','DLLVC9X64','dllvc','dllvc14x32','dllvc14x64 ',' dllvc14 ','dllvc14\n','dllvc14x64\n','','NAVIAP','vc14','dllVC٣x64','dllVC14x64x','debugdllvc1','xdllVC14',' ','dllVC14X64','DebugDLLvc14']
  ops=[{'op':'describe_dll_folder','name':n} for n in names]
  ops+=[{'op':'requirement'},{'op':'requirement','base':'/opt/app'},{'op':'requirement','base':'/opt/app','roots':['/a','/b']},{'op':'requirement','roots':[]},
        {'op':'default_roots'},{'op':'default_roots','base':'/opt/app'}]
  py=self.both(ops)
  self.assertEqual(py[1]['bits'],64);self.assertEqual(py[3]['label'],'64bit / 製品版 / VC14');self.assertIsNone(py[5]);self.assertIsNone(py[11])
  req=py[len(names)+2];self.assertEqual(req['search_roots'],['/a','/b']);self.assertEqual(py[len(names)+3]['search_roots'],py[len(names)+3]['default_roots'],'空なら既定の範囲')
  self.assertEqual(req['runtime'],['vcruntime140.dll','msvcp140.dll','vcruntime140_1.dll']);self.assertEqual(req['preferred_folders'],['debugdllVC14x64','dllVC14x64'])

 def test_refusal_and_network_paths(self):
  paths=['C:\\NAVIAP\\x.dll','c:/NAVIAP/x.dll','\\\\srv\\share\\x.dll','//srv/share/a.dll','\\\\?\\C:\\a\\b.dll','\\\\?\\UNC\\s\\sh\\a.dll','\\\\.\\C:\\x','\\\\?\\c:x','SymNaviA.dll','.\\a.dll','..\\a.dll',
         '/usr/lib/a.dll','C:a.dll','\\a.dll','/a','Z:\\x.dll','z:/x','\\\\srv','\\\\srv\\','\\\\srv\\share','','C:','C:\\','\\\\?\\','  C:\\x  ','a/b/c.dll','~/a.dll','C:\\NAVIAP',
         '\\\\?\\UNC\\srv','\\\\?\\UNC\\srv\\','//?/C:/a','C:/']
  net=dict(zip(paths,run_rust([{'op':'is_network_path','path':p} for p in paths])))   # この答えも、下で Python と比べる
  # `1:\x`（英字でないドライブ文字）は、Python の版で答えが違う（3.11 までは絶対でない・3.12 は絶対）ので、ここには入れない（Rust は 3.12 に合わせ、単体試験で確かめる）
  ops=[{'op':'dll_refusal','path':p} for p in paths]+[{'op':'is_network_path','path':p} for p in paths]+[{'op':'windows_is_absolute','path':p} for p in paths if not net[p]]      # 共有上の形は先に断られるので、絶対かどうかの判定には届かない（Python の版で解釈が違いうる所でもある）
  py=self.both(ops)
  ref={p:py[i] for i,p in enumerate(paths)}                                   # 先頭の paths 件が dll_refusal
  self.assertIn('共有（ネットワーク）上',ref['\\\\srv\\share\\x.dll']);self.assertIn('名前だけの指定',ref['SymNaviA.dll']);self.assertEqual(ref['C:\\NAVIAP\\x.dll'],'');self.assertEqual(ref['/usr/lib/a.dll'],'' if os.name!='nt' else ref['SymNaviA.dll'],'先頭が / の道は、Linux では絶対・Windows ではドライブが無いので絶対ではない')
  self.assertIn('名前だけの指定',ref['C:a.dll']);self.assertIn('名前だけの指定',ref['.\\a.dll'])
  self.assertIn('名前だけの指定',ref['\\\\?\\c:x'],'Windows では、根の無い \\\\?\\c:x は絶対ではない（Rust の Path::is_absolute は絶対とみなす）')

 def tree(self,t):
  """DLL のある木を作る（64bit・32bit・壊れた物・深い所・大文字小文字違い・同じ場所の別の DLL）。"""
  def put(rel,data=b'x'):
   p=t/rel;p.parent.mkdir(parents=True,exist_ok=True);p.write_bytes(data);os.utime(p,(1700000000,1700000000));return p
  put('A/debugdllVC14x64/SymNaviA.dll',make_pe());put('A/debugdllVC14x64/dep1.dll');put('A/debugdllVC14x64/dep2.DLL');put('A/debugdllVC14x64/readme.txt')
  put('A/dllVC14/SymNaviA.dll',make_pe(machine=0x14c,magic=0x10b));put('A/dllVC14x64/SymNaviA.dll',make_pe())
  put('A/other/SymNaviA.dll',b'broken');put('A/SymNaviA.dll',make_pe());put('A/x/y/z/w/SymNaviA.dll',make_pe());put('A/lower/symnavia.DLL',make_pe())
  put('B/folder one/SymNaviA.dll',make_pe(machine=0x1c0));put('B/dllVC9/SymNaviA.dll',make_pe(machine=0x14c,magic=0x10b))
  (t/'empty').mkdir();put('file_not_dir.txt')
  return t

 def test_scan_roots(self):
  with tempfile.TemporaryDirectory() as tmp:
   t=self.tree(Path(tmp).resolve());A,B=str(t/'A'),str(t/'B')
   ops=[{'op':'scan','roots':[A],'depth':d} for d in (1,2,3,4,6)]+[{'op':'scan','roots':[A,B,str(t/'empty'),str(t/'missing'),str(t/'file_not_dir.txt')]},
        {'op':'scan','roots':[A,A,str(t/'A'/'.')]},{'op':'scan','roots':[A,str(t/'A'/'dllVC14x64')]},{'op':'scan','roots':[]},{'op':'scan','roots':[A],'depth':1,'limit':1000}]
   py=self.both(ops,t)
   d1=py[0];d3=py[2];d6=py[4]
   self.assertEqual(len(d1['found']),6,'深さ 1 は、範囲の直下と、1 つ下のフォルダーの中のファイルまで見る（その下のフォルダーには入らない）')
   self.assertEqual((len(d3['found']),len(py[3]['found']),len(d6['found'])),(6,7,7),'深さ 4 の所にある DLL は、深さ 4 から見つかる')
   self.assertEqual(d6['truncated'],False)
   self.assertTrue(all(x['usable'] for x in d3['usable']));self.assertTrue(d3['found'][0]['usable'],'使えるものが先')
   self.assertEqual(py[5]['roots'][3]['exists'],False);self.assertEqual(py[5]['roots'][4]['exists'],False)
   self.assertEqual(sum(1 for x in py[6]['roots'] if x['files']),1,'同じ範囲を重ねて数えない')
   self.assertEqual(sum(x['path']==str(t/'A'/'dllVC14x64'/'SymNaviA.dll') for x in py[7]['found']),1,'重なる範囲で、同じ DLL を 2 回数えない')

 def test_candidate_order(self):
  with tempfile.TemporaryDirectory() as tmp:
   t=self.tree(Path(tmp).resolve());A,B=str(t/'A'),str(t/'B')
   cfg_ok=str(t/'A'/'dllVC14x64'/'SymNaviA.dll');cfg_dir=str(t/'A'/'debugdllVC14x64');cfg_32=str(t/'A'/'dllVC14'/'SymNaviA.dll');cfg_missing=str(t/'nowhere'/'SymNaviA.dll')
   ops=[{'op':'candidates','search_roots':[A]},{'op':'candidates','search_roots':[A,B]},{'op':'candidates','search_roots':[B]},{'op':'candidates','search_roots':[B],'extra':[A]},
        {'op':'candidates','search_roots':[B],'local_only':True},{'op':'candidates','local_root':A},{'op':'candidates','local_root':B},{'op':'candidates'},
        {'op':'candidates','configured':cfg_ok,'search_roots':[A]},{'op':'candidates','configured':cfg_dir,'search_roots':[A]},{'op':'candidates','configured':cfg_32,'search_roots':[B]},
        {'op':'candidates','configured':cfg_missing,'search_roots':[B],'extra':[A]},{'op':'candidates','configured':'','search_roots':[A]},{'op':'candidates','configured':'  '+cfg_ok+'  ','search_roots':[B]},
        {'op':'candidates','configured':str(t/'A'/'NAVIAP'/'x'/'SymNaviA.dll'),'search_roots':[B]},{'op':'candidates','search_roots':[]},
        {'op':'candidates','configured':cfg_32,'search_roots':[B],'extra':[B,B,A]},
        {'op':'candidates','search_roots':[B],'extra':[A],'local_only':True},{'op':'candidates','search_roots':[B],'extra':[A]},
        {'op':'candidates','search_roots':[A+'/.',A+'//',A+'/./',A]},{'op':'candidates','search_roots':[B],'extra':[A+'/.',A+'//x/..']}]
   py=self.both(ops,t)
   first=py[0][0];self.assertTrue(first.endswith('SymNaviA.dll'));self.assertTrue(os.path.isfile(first),'使える実在の DLL が先頭')
   self.assertEqual(py[8][0],cfg_ok,'手動で指定した、実在して bit 数も合う DLL を最優先')
   self.assertGreater(len(py[2]),len(py[4])-1,'使える DLL が無ければ共有側（追加の範囲）も並べる')
   self.assertLess(len(py[17]),len(py[18]),'local_only なら、共有側（追加の範囲）は並べない')
   self.assertEqual(py[19],py[0],'同じ範囲の書き方違い（/. // /./）は、同じ道として 1 つにまとめる')

 def test_missing_runtime_is_empty_off_windows(self):
  if os.name=='nt':self.skipTest('Windows では実際のランタイムを調べる')
  self.assertEqual(self.both([{'op':'requirement'}])[0]['runtime_missing'],[])


if __name__=='__main__':
 unittest.main()
