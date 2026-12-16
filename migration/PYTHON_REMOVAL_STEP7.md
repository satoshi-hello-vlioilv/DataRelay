# 段 7（窓から Python を外す）の準備（2.190.0）

PYTHON_REMOVAL.md の 9 節の段 7 は、窓が Python を探す・部品（pip）を入れる・中身（sidecar）を起こす、をやめる段。
戻しにくい段なので、先に「Python が居ない形」を**選べるだけ**にして、何が落ちるかを見える形にした。**既定は変えていない**（Python が居る今のまま）。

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

## 2. この形での自己診断（Linux・WebKitGTK・`DATARELAY_PYTHON_MODE=off`）

`python desktop/selftest_runner.py desktop/target/debug/DataRelay --wrap "dbus-run-session -- xvfb-run -a" --modes full,close,restart,local`（環境変数を付けて）。

| 型 | 結果 |
|---|---|
| full | 69 項目が合格。不合格は下の 4 つ |
| local | full と同じ 4 つが不合格（ほかは合格） |
| close | 「終わったあと Python が残っていない」「常駐の理由が無い」「× で窓が終わる」は合格。「終わる前に後始末を頼んだ」が不合格 |
| restart | 流し切れなかった（待ちが終わらず、こちらで打ち切った）。「中身を落として起こし直す」前提の型なので、Python が居ない形では意味がない |
| update・release | この PR では流していない（Python が居ない形は未確認） |

不合格の中身（**直していない。段 7 の本番で、試験の側を Python 無しの前提に直すか、機能を Rust に作る**）:

1. 窓が中身の様子を答える（アプリ監視）: `alive=false pid=null`（中身が居ないので当然）
2. 画面の監視欄が「正常」と出す: 「起こし直し中」と出る（同上。Python が居ない形の表示を決める必要がある）
3. ブラウザ版の受け口（心拍・閉じる知らせ）が無い: 3 本とも 503。元は「Python の受け口が無い」ことの確認で、`python_off` の 503 になるため食い違う（試験の期待値の問題。機能の欠けではない）
4. 窓の終了コード 0: 1。終わるときに中身へ後始末を頼む道（`/api/app-cleanup` の Python 側の返事）が無いため。終わる前の後始末の記録（`APP_EXIT_PREPARE`）が出ていない点と同じ原因とみているが、**確かめていない**

## 3. この形で落ちる機能

Rust が答えない道（中身＝Python へ回る道）が落ちる。**全部を数え切れていない**ので、分かる範囲で分ける。

### 3-1. 実機で使っている証拠が要るもの（Python 無しにしてよいかは、使用の実績で決める）

- ACCESS（accdb）の読み書き: 既定が Python（`DATARELAY_ACCDB=rust` は ACE の確認前）。Python 無しの形では `=rust` を付けない限り使えない
- EXCEL の素材の結合・見本の表示（openpyxl の見た目の再現が Rust に無い）
- Power Query（M の式）で Rust が読めない書き方の後処理
- 区切り文字に正規表現（Python の `re`）を使う列分割
- `FULL OUTER JOIN` を含む結合（SQLite の版の違い）
- 近くのファイルを探す `find_nearby_file`（`diag.rs`）・出力ファイルから読む後処理の見本（`postpreview.rs`）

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

環境変数 `DATARELAY_PYTHON` を外す（または `off` 以外にする）と、今までどおり Python が居る形で起動する。
