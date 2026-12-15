"""試験の共通の前提（`python -m unittest discover -s tests -t .` でも、1 ファイルだけ流しても、この package を先に読む）。

ワーカーの担当（種類ごとの環境変数 DATARELAY_*_WORKER）は、製品では未指定なら **Rust**（2.176.0〜）。ところが、親（Rust の実行役）の試験の多くは、
偽のワーカー（lib/api_worker.py の作り物）を使って親の振る舞いを確かめる。そこで、試験の既定は **Python のワーカーに固定**する。
Rust が既定であること・python と書けば戻ること・Rust のワーカーそのものの答えは、環境変数を外して（または明示して）確かめる
専用の試験が持つ（tests/test_worker_default.py・test_rust_splitpart.py・各 test_rust_*worker*.py）。
"""
import os

for _name in ('DATARELAY_JOB_WORKER', 'DATARELAY_SPLIT_WORKER', 'DATARELAY_LOCAL_WORKER', 'DATARELAY_DIAG_WORKER', 'DATARELAY_QUERY_WORKER'):
    os.environ.setdefault(_name, 'python')
