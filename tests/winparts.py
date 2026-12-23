"""Windows の本物の部品（.lnk・資格情報マネージャー）を、アプリを通さずに読み書きする道具。Windows の CI だけが使う。
Rust（desktop/core の shortcut.rs・vault.rs）が作った物を別の作りで読み、別の作りで書いた物を Rust が読めることを確かめる。"""
import json


class Shell:
 """.lnk を、文字を UTF-16 のまま渡す IShellLinkW・IPersistFile（pywin32）で作る・読む。WScript.Shell は日本語の名前を「?」に化けさせるので使わない。"""
 def __init__(self):
  import pythoncom
  from win32com.shell import shell
  pythoncom.CoInitialize();self.pc,self.sh=pythoncom,shell   # COM は、使う糸ごとに初期化が要る

 def _link(self):
  sc=self.pc.CoCreateInstance(self.sh.CLSID_ShellLink,None,self.pc.CLSCTX_INPROC_SERVER,self.sh.IID_IShellLink)
  return sc,sc.QueryInterface(self.pc.IID_IPersistFile)

 def target(self,link):
  sc,f=self._link();f.Load(str(link),0);return str(sc.GetPath(4)[0])   # 4 = SLGP_RAWPATH（書かれたままの道）

 def make(self,link,target,workdir):
  sc,f=self._link();sc.SetPath(str(target));sc.SetWorkingDirectory(str(workdir));f.Save(str(link),0)


class Vault:
 """汎用資格情報（中身は UTF-8 の JSON）。advapi32 を ctypes で直に呼ぶ。"""
 NOT_FOUND=1168

 def __init__(self,target):
  import ctypes as c
  from ctypes import wintypes as w
  class Cred(c.Structure):
   _fields_=[('Flags',w.DWORD),('Type',w.DWORD),('TargetName',w.LPWSTR),('Comment',w.LPWSTR),('LastWritten',w.FILETIME),('CredentialBlobSize',w.DWORD),
             ('CredentialBlob',c.POINTER(c.c_ubyte)),('Persist',w.DWORD),('AttributeCount',w.DWORD),('Attributes',c.c_void_p),('TargetAlias',w.LPWSTR),('UserName',w.LPWSTR)]
  adv=c.WinDLL('advapi32',use_last_error=True)
  for n,args,res in (('CredWriteW',[c.POINTER(Cred),w.DWORD],w.BOOL),('CredReadW',[w.LPCWSTR,w.DWORD,w.DWORD,c.POINTER(c.POINTER(Cred))],w.BOOL),
                     ('CredDeleteW',[w.LPCWSTR,w.DWORD,w.DWORD],w.BOOL),('CredFree',[c.c_void_p],None)):
   f=getattr(adv,n);f.argtypes=args;f.restype=res
  self.c,self.Cred,self.adv,self.target=c,Cred,adv,target

 def _missing(self):
  """無いだけなら True。ほかの失敗は投げる。"""
  e=self.c.get_last_error()
  if e!=self.NOT_FOUND:raise OSError(e,self.c.FormatError(e))
  return True

 def load(self):
  p=self.c.POINTER(self.Cred)()
  if not self.adv.CredReadW(self.target,1,0,self.c.byref(p)):self._missing();return None
  try:return json.loads(self.c.string_at(p.contents.CredentialBlob,p.contents.CredentialBlobSize).decode('utf-8'))
  finally:self.adv.CredFree(p)

 def save(self,data):
  b=json.dumps(data,ensure_ascii=False,separators=(',',':')).encode('utf-8');buf=(self.c.c_ubyte*len(b)).from_buffer_copy(b)
  x=self.Cred(Type=1,TargetName=self.target,CredentialBlobSize=len(b),CredentialBlob=self.c.cast(buf,self.c.POINTER(self.c.c_ubyte)),Persist=2,UserName=data.get('user') or '')   # 2 = この PC だけ
  if not self.adv.CredWriteW(self.c.byref(x),0):e=self.c.get_last_error();raise OSError(e,self.c.FormatError(e))

 def delete(self):return bool(self.adv.CredDeleteW(self.target,1,0)) or not self._missing()
