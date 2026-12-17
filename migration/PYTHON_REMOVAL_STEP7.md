# 段 7（窓から Python を外す）（2.190.0・2.191.0 で準備・自己診断、**2.197.0 で既定を「Python が居ない形」に切り替えた**）

PYTHON_REMOVAL.md の 9 節の段 7 は、窓が Python を探す・部品（pip）を入れる・中身（sidecar）を起こす、をやめる段。
2.190.0・2.191.0 で「Python が居ない形」を選べるようにして自己診断を通し、**2.197.0 で既定をその形にした**（実機で Rust のワーカーの DLL 読み込み〈2.194.0〉・設定の写しの同時起動〈2.195.0〉が直ったことを、利用者が確かめたため）。
配る版は利用者が選ぶ（自動では入らない）ので、版ごと戻せる。逃げ道として、環境変数 `DATARELAY_PYTHON_MODE=python` と書いた PC だけ、これまでどおり Python が居る形で動く（**段 8 で配る zip から Python を外すときに、この逃げ道も消す**）。

## 0. 2.197.0 の切り替え（これが今の姿）

| 項目 | 中身 |
|---|---|
| 既定 | 窓は Python を探さず・pip を入れず・中身（sidecar）を起こさず・見張りも付けない。Python のワーカーも起こさない。Python が答える所は決めた失敗（503 `python_off`。文は下の 4 節） |
| 逃げ道 | 環境変数 `DATARELAY_PYTHON_MODE=python`（大小・前後の空白は問わない）。選び方は `worker.rs` の `python_off()`／`is_off` の 1 か所 |
| ACCESS | Python 無しでも書けるよう、`DATARELAY_ACCDB` の既定を **Rust**（`accdb.rs`）にした。`python` と書いた PC だけ Python。**実機の ACE では未確認**（失敗時は `accdb.rs` の文で画面に出る） |
| 自己診断 | 型 `off`・`off-close`・`off-local`・`off-update`・`off-release` は環境変数を付けずに流す（既定そのものを確かめる）。`full`・`close`・`restart`・`local`・`update`・`release`・`rust`・`rust-close`・`python` は `DATARELAY_PYTHON_MODE=python`（逃げ道の形）で流す |
| 試験 | `tests/__init__.py` が、Python の試験の既定を「Python が居る形・ACCESS は Python」に固定する（偽の Python のワーカーを使う試験のため。既定そのものは `tests/test_python_off.py`・`tests/test_worker_default.py`・`cargo test` が見る） |

以降の 1〜3 節は、2.190.0・2.191.0 のときの記録（切り替えの名前は `=off` と書いてあるが、今は未指定がその形。`=off` と書いても同じ）。

## 1. 何を足したか

| 項目 | 中身 |
|---|---|
| 切り替え | （既にある `DATARELAY_PYTHON` は「使う Python の場所」で別物。名前がぶつからないよう `_MODE` を付けた）環境変数 `DATARELAY_PYTHON_MODE=off`（`desktop/core/src/worker.rs` の `PYTHON_SWITCH`。読むのは `python_off()` の 1 か所） |
| 窓（`desktop/src/main.rs` の `start`） | `off` のとき: Python を探さない・部品を入れない・中身を起こさない・見張り（`watch`）を付けない。画面の「準備」の段は「使いません（Python 無しの形）」と出す |
| 中身へ回る道 | `Supervisor::without_python`。問い合わせは `503`・`kind=python_off`・文「この機能は Python 無しでは未対応です…」の**決めた失敗**で返す（画面のエラー表示に出る）。静的ファイル・Rust が答える API は変わらない |
| ワーカー | `Worker::spawn` が Python のワーカーを断る（Rust のワーカーは動く）。ACCESS は既定が Python なので、`DATARELAY_ACCDB=rust` を付けない限り断られる |
| 記録 | 起動時の `WORKER_DEFAULTS` の末尾に `python=on`／`python=off`。`BACKEND_RUNTIME python=off` も残す |
| 試験 | `cargo test`: `worker`（切り替えの読み方・Python のワーカーを断る）、`sidecar`（起こせず `python_off`・待っても直らない種類）、`router`（中身へ回る道が 503 になり、静的ファイルと Rust の答えは変わらない）。`tests/test_python_off.py`: 切り替えの名前が 1 か所だけにあること・既定は変わらないこと |

**消していないもの**: 配る zip・Python のファイル・退避口（`DATARELAY_*_WORKER=python`・`DATARELAY_RUNNER=python`）。段 8 以降。

## 2. この形での自己診断（Linux・WebKitGTK・`DATARELAY_PYTHON_MODE=off`）（2.191.0 で通した）

2.190.0 では 4 つ＋後始末の 1 つが不合格だった。手元で再現して原因を 1 つずつ確かめた結果、**窓の不具合ではなく、期待値と画面の表示**だった。

| 不合格だったもの | 原因 | 直し方 |
|---|---|---|
| 窓が中身の様子を答える（アプリ監視）`alive=false` | 中身が居ないので当然 | off の形だけ「`python_off=true` で `alive=false`」を期待する。窓の答え（`/api/desktop-status`）に `python_off` を足した |
| 画面の監視欄が「正常」でなく「起こし直し中」 | 画面が「中身が答えない＝起こし直し中」としか描けず、利用者に故障と誤解させる（**表示の不具合**）。放っておくと 3 回で「応答なし」の知らせも出る | `static/app.js`: `python_off` のときは「Python 無し」と出し、往復の問い合わせ・知らせを出さない。off の形だけ「Python 無し」を期待する |
| ブラウザ版の受け口 3 本が 404 でなく 503 | 窓が持たない道は中身へ回り、中身が居ないので 503（`python_off`）。決めた答え | off の形だけ 503 を期待する（それ以外は 404 のまま） |
| 窓の終了コード 1 | `selftest_finish` は結果が 1 つでも不合格なら 1 を返すだけ。上の 3 つが原因 | 上の直しで 0 になった |
| 終わる前に後始末を頼んだ（close） | `APP_EXIT_PREPARE source=desktop-close` は **Python（app.py）だけが書く行**。窓の後始末（`CLEANUP done still_running=false`）は出ている | off の形だけ、`desktop.log` の `CLEANUP done still_running=false` と、Python の行が無いことを見る |

型の結果（Linux・off の形）:

| 型 | 結果 |
|---|---|
| `off`（full を off で） | すべて合格 |
| `off-close` | すべて合格 |
| `off-local` | すべて合格 |
| restart | 流さない。「中身（Python）を外から落として起こし直す」前提の型で、中身が居ない形では意味がない（窓が起こし直す相手が居ない） |
| update・release | 手元で流す型。off の形では流していない（CI の既定の型にも入れていない。CI の時間が増えるため。必要になったら `--modes` で足せる） |

CI（`desktop.yml`）の自己診断の既定の型には `off` を 1 つだけ足した。環境変数なしの形の型（full・close・restart・local・update・release・rust・rust-close・python）の期待値は変えていない。

## 3. この形で落ちる機能

Rust が答えない道（中身＝Python へ回る道）が落ちる。**全部を数え切れていない**ので、分かる範囲で分ける。

### 3-1. 実機で使っている証拠が要るもの（Python 無しにしてよいかは、使用の実績で決める）

- ACCESS（accdb）の書き出し: 2.197.0 から既定が Rust（Python 無しでも書ける）。**実機の ACE で確かめていない**。ACCESS からの読み込み（材料としての読取）は Rust が答えない道があれば Python 無しの形で落ちる（分かる範囲は PASS_INVENTORY.md）
- EXCEL の素材の結合・見本の表示（openpyxl の見た目の再現が Rust に無い）
- Power Query（M の式）で Rust が読めない書き方の後処理
- 区切り文字に正規表現（Python の `re`）を使う列分割
- `FULL OUTER JOIN` を含む結合（SQLite の版の違い）
- 近くのファイルを探す `find_nearby_file`（`diag.rs`）・出力ファイルから読む後処理の見本（`postpreview.rs`）

- **置き場の既定の設定を、新しい PC の最初に当てる手順**（`lib/navi_web.py` の `defaults_tick`。起動の少しあとと配る版を確かめるたびに Python の裏の仕事 `release_watch_loop` が呼ぶ）: Python が居ない形（2.197.0〜の既定）では走らない。すでに設定を持つ PC は影響を受けない（手元に対象があるので）が、**配る zip で新しく写した PC では、最初の既定の設定が入らない**（自己診断の `off-release` で「対象 0 件のまま」を確かめている〈`［既知の未対応］`の確かめ〉）。画面の「既定の設定」からの手動の適用（`POST /api/defaults/apply`）は Rust が答える。段 8 の前に、この手順を Rust へ移すこと（移したら自己診断の `［既知の未対応］` が落ちるので、Python が居る形の期待〈対象 6 件・既定の RNE・data.json の印〉に揃える）

### 3-2. 利用者の判断が要るもの

- 例外で落ちる分岐の文（Python の例外の文・Flask の HTML の頁）を、Rust の決めた文（JSON の 500）に替えてよいか（PASS_INVENTORY.md の (a)(b)）
- 大きなファイルを丸ごと読まない上限・SQLite の `?` の数の上限・途中まで書いてから落ちる保存の扱い
- 全角の数字など、Python の `isdigit` と `int` の食い違い
- Python 無しにしたあと、ここまでの機能が使えなくなることを許すか（上の 3-1 のどれを先に Rust へ作るか）

### 3-3. 分からないこと

- 「Python へ回す」分岐 743 か所のうち、理由が書かれていない 309 か所は、何の機能が落ちるか分からない（PASS_INVENTORY.md の 5 節）
- 機能ごとの落ちる・落ちないの正確な一覧は、`DATARELAY_PYTHON_MODE=off` で全画面を実際に操作して確かめるまで作れない。この PR では作っていない
- 窓の組み込みの `--jikki-check`（`jikki::main`）は Python を使う。この形では使えない（直していない）
- `core.set_peer` が中身へ聞く口（開き直してよいかの判定など）は、この形では 503 の JSON を受け取る。それが判定にどう効くかは**確かめていない**

## 4. 戻し方

2.197.0 から、Python が居る形が逃げ道。環境変数 `DATARELAY_PYTHON_MODE=python` を付けて起こし直す（配る版を前の版に戻してもよい）。
Python 無しで当たったときの画面の文（`worker.rs` の `PYTHON_OFF_MESSAGE`）は、次の行動が分かるよう「これまでの形（Python が居る形）で使うには、環境変数 DATARELAY_PYTHON_MODE に python と書いて、DataRelay を起こし直してください。」で終わる。
