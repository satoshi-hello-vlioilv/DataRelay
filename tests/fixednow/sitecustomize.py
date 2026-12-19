"""写し取るときだけ Python に掛ける時計の固定（段 9g）。

`DATARELAY_FIXED_NOW`（2026-12-18T12:00:00 の形）が環境にあるとき、`datetime.datetime.now()/today()/utcnow()` と `datetime.date.today()` が、その日時を返す。
tests/golden.py の `py_env()` が、写し取る（DATARELAY_GOLDEN=record）ときの Python にだけ、PYTHONPATH でこの置き場を渡す。
Rust 側は、同じ値を `DATARELAY_FIXED_NOW` で受ける（desktop/core の Core.fixed_now）。写した答えに、写した日が入らないようにするため。
"""
import os

_t=os.environ.get('DATARELAY_FIXED_NOW')
if _t:
 import datetime as _d
 _f=_d.datetime.fromisoformat(_t)
 _bd,_bdt=_d.date,_d.datetime

 # 差し替えたあとも、元の date・datetime の値（`.date()`・足し算などが返す物）を isinstance・issubclass が仲間と見る
 class _MetaDate(type):
  def __instancecheck__(cls,x):return isinstance(x,_bd)
  def __subclasscheck__(cls,c):return issubclass(c,_bd)

 class _MetaDatetime(type):
  def __instancecheck__(cls,x):return isinstance(x,_bdt)
  def __subclasscheck__(cls,c):return issubclass(c,_bdt)

 class date(_bd,metaclass=_MetaDate):
  @classmethod
  def today(cls):return cls(_f.year,_f.month,_f.day)

 class datetime(_bdt,metaclass=_MetaDatetime):
  @classmethod
  def now(cls,tz=None):
   return cls.fromisoformat(_t) if tz is None else cls.fromisoformat(_t).replace(tzinfo=_d.timezone.utc).astimezone(tz)

  @classmethod
  def today(cls):return cls.fromisoformat(_t)

  @classmethod
  def utcnow(cls):return cls.fromisoformat(_t)

 _d.date=date;_d.datetime=datetime
