# 要らなくなったファイルの片づけ（棚卸し）

消す基準は「製品・試験・組み立てのどこからも使われず、記録としての役目も終わっていること」。消した物は、コミット f6189a8 を開けばいつでも見られる。

## 1. 2.231.0 で消した物（管理しているファイル 854 → 729 個・47.2MB → 約 17MB）

| 対象 | 要らないと言える理由 |
|---|---|
| `tests/ui-compare/gpui-stage2`〜`8` の画像と、段ごとの撮り方・見本 | GPUI と Web の並べ比べは済んだ。撮り方と見本は最後の物だけを `tests/ui-compare/gpui/` に残した（見本は `desktop/ui` の試験も使う） |
| `desktop/src/shadow.rs`・`desktop/core/src/shadow.rs`・`shadow_on.cmd`・`shadow_off.cmd`・`fallback_report.py` とその試験・`migration/SHADOW_GUIDE.md` | 答えを Python と並べて比べる係と集計。2.199.0 で Python を外し、比べる相手が居ない |
| `migration/PASS_INVENTORY.md`・`migration/tools/` | 「Python へ回す」分岐の数え上げ。今は、実際に答えられなかった問い合わせを試験で集める方法に替わった（`PYTHON_REMOVAL.md` 11.17） |
| `tests/tools/status-flicker.js` | 実行ボタンの表示の測り。結果は `tests/ui-proposals/2026-12-run-response.json` に残っている |
| `static/app.css` の規則 240 件・`static/app.js` の関数 3 つ | 画面・Rust・更新履歴のどこにも名前が出てこない部品の物。名前を組み立てて使う物（`is-…`・`t-…` など）は残した。残りの規則が中身も順序も変わらないことを、ブラウザーで突き合わせた |
| Rust の `create_table_sql`・`with_fixed_now`・`pattern_of`、窓の依存 `serde` | 定義のほかに使う所が無い |

## 2. 2.232.0 で消した物

| 対象 | 要らないと言える理由 |
|---|---|
| `app.py`・`sidecar.py`・`lib/*.py`（版の目印 `navi_version.py` のほか）・`config/requirements.txt` | 2.199.0 から配る ZIP に入らず、アプリはどこからも呼ばない。突き合わせに使っていた Windows の CI は、答えの写しに替えた（`PYTHON_REMOVAL.md`） |
| Python だけを試していた検査 33 ファイルと、ほかの検査の中のその部分 | 試す相手が無い。画面側の決まりを見ていた分は `test_frontend.py`・`test_rust_core_only.py` へ移した |
| `migration/route_plan.json`・`PYTHON_REMOVAL_STEP7.md`・`.github/scripts/golden_files.py` | どちらが答えるかの割り当て・段の記録・生の Python で流す試験の一覧。どれも済んだ |
| Rust の、Python へ渡していた物（`run_state.json`・`alerts_spool.jsonl`） | 書く相手・読む相手がいない |
| `desktop/tools/gen_mlib_names.py` | 消した `lib/navi_mlib.py` から表を作る道具。表（`libnames.rs`）は Rust の側が元になった |
| 試験の部品の Flask | 使わない（要る物は `tests/requirements.txt` の 2 つ） |

## 3. 残した物と理由

| 対象 | 理由 |
|---|---|
| `tests/ui-proposals/` | 画面の案と採点の記録（CLAUDE.md の 3 が定める） |
| `tests/tools/fakedate.*` | 写しを録り直すとき、日付で答えが変わらないかを確かめる |
| `desktop/tools/jikki_check.cmd` | 実機チェック |
| `desktop/tools/gen_casefold.py`・`gen_pychar.py`・`clippy-windows.sh` | Rust の表を作る道具・Windows 向けの確かめ |
| `config/NAVIAP/`・`assets/empty.accdb`・`config/app_settings.template.sqlite3`・`samples/` | 製品か試験が読む |
