"""偽のワーカー: 小さな Python の台本を、本物のワーカー（DataRelay.exe --navi-worker <payload>）と同じ起こし方で動く exe に包む。
親（実行役・複数条件・片の並走など）の振る舞いを、決まった答えを返すワーカーで確かめる試験が使う。

台本は sys.argv[1] に payload の場所を受け取り、環境変数 NAVI_WORKER_RESULT・NAVI_WORKER_STATUS へ書く。
Power Query の材料を聞く頼み（payload の query_inputs）は、台本へ回さず本物のワーカーが答える。NAVI_SPAWN_DIR があれば、起こした印を 1 つ残す。

- Linux: exec で Python に入れ替わる sh の台本（止める合図が、そのまま Python に届く）
- Windows: pip に入っている起動用の exe（distlib の t64.exe）に、Python の場所と台本を付けた物。
  pip が入れるコマンド（pip.exe など）と同じ作りで、この exe を止めると、中の Python も一緒に終わる
"""
import io
import json
import os
import shlex
import sys
import zipfile
from pathlib import Path

MAIN = '''import json,os,runpy,subprocess,sys
SCRIPT,CORE=%s
payload=sys.argv[-1]
with open(payload,encoding='utf-8') as f:query='query_inputs' in json.load(f)
if query and CORE:
 d=os.environ.get('NAVI_SPAWN_DIR')
 if d:
  os.makedirs(d,exist_ok=True)
  with open(os.path.join(d,'q.%%d.json'%%os.getpid()),'w') as f:f.write('1')
 sys.exit(subprocess.run([CORE,'--navi-worker',payload]).returncode)
sys.argv=[SCRIPT,payload]
runpy.run_path(SCRIPT,run_name='__main__')
'''


def make(folder, script, core=None):
    """台本 script（文字）を folder に置き、それを動かす exe の場所を返す。core は、材料の場所を聞く頼みに答える本物の datarelay-core。"""
    d = Path(folder)
    d.mkdir(parents=True, exist_ok=True)
    py = d / 'worker.py'
    py.write_text(script, encoding='utf-8')
    main = MAIN % json.dumps([str(py), str(core) if core else ''])
    if os.name != 'nt':
        entry = d / 'main.py'
        entry.write_text(main, encoding='utf-8')
        exe = d / 'worker'
        exe.write_text(f'#!/bin/sh\nexec {shlex.quote(sys.executable)} {shlex.quote(str(entry))} "$@"\n', encoding='utf-8')
        exe.chmod(0o755)
        return exe
    import pip._vendor.distlib as distlib
    box = io.BytesIO()
    with zipfile.ZipFile(box, 'w') as z:
        z.writestr('__main__.py', main)
    exe = d / 'worker.exe'
    exe.write_bytes((Path(distlib.__file__).parent / 't64.exe').read_bytes() + f'#!"{sys.executable}"\r\n'.encode('utf-8') + box.getvalue())
    return exe
