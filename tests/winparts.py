"""Windows の本物の部品（資格情報マネージャー）を、アプリを通さずに読み書きする道具。Windows の CI だけが使う。
Rust（desktop/core の vault.rs）が作った物を別の作りで読み、別の作りで書いた物を Rust が読めることを確かめる。"""
import json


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
