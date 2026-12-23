# Python を外した記録

2.232.0 で、Python のソース（`app.py`・`sidecar.py`・`lib/*.py`）と、それだけを試していた検査を消した。アプリは Rust だけで動く。
外すまでの棚卸し・段ごとの記録（以前のこのファイルと `PYTHON_REMOVAL_STEP7.md`）は、版 2.231.0 の履歴で読める（`git show v2.231.0:migration/PYTHON_REMOVAL.md`）。

## 1. Python の名前が残っている所と、その理由

| 所 | 理由 |
|---|---|
| `lib/navi_version.py` | 版の目印。2.0.0 からの exe が、共有の版を見分けるときにこの名前を読む。中身は定数だけ |
| 配る zip の `app.py`・`sidecar.py`（中身の無い目印。`.github/scripts/release.py` が足す） | 2.198.0 までの exe が、この 2 つの並ぶ所を「アプリのフォルダー」と見分ける。無いと、旧い exe から新しい版へ上がれない |
| Rust の説明にある「app.py の X」「lib/navi_*.py の X」 | 移す前の関数の名前（由来）。原文は版 2.231.0 にある |
| `tests/`・`.github/scripts/`・`desktop/selftest_runner.py`・`desktop/tools/gen_casefold.py`・`gen_pychar.py` | 確かめる・配る・表を作る側の道具。配る zip には入らず、アプリの動きに関わらない |

## 2. 答えが変わっていないことの守り方

`tests/test_rust_*.py` は、Rust の答えを、Python が答えた値の写し（`tests/parity/`）と突き合わせる。仕組みは `tests/golden.py`・`tests/materials.py`・`tests/golden_cmp.py` の先頭に書いてある。

- 写しは Linux の Python 3.12 の答え。Windows でも同じ写しを使い、浮動小数の最後の桁・errno の文言・パス区切りの差だけを `golden_cmp.py` が吸収する。
- OS で答えが正しく違う試験（`golden.OS_BOUND`）は、Windows の Python の答えの写し（`*_nt`）を別に持つ。2.231.0 の Python を Windows の CI で動かし、2 回録って同じになることを確かめた。
- 写しに「今日」が混ざらないよう、時計を決めた日時にそろえて録り、日付らしい字を `tests/parity/dates.json` に控えて見張る。
- 取り直しの手順は `tests/golden.py` の先頭（版 2.231.0 の Python を一時的に戻して録る）。

