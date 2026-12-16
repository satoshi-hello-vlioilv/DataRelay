# デスクトップ版（Tauri / Rust / Python）への移行の検証

> 2.15.0 から、業務の処理も Rust へ移している（§14）。§2 の「業務の処理は Python のまま」はそこで改めた。

いまの形（Flask が 127.0.0.1:5031 で待ち受け、ブラウザで開く）から、Defect-Pitch-Analyzer（DPA）の版 2.0.0 と同じ形
（Tauri の窓＋Python を標準入出力でつなぐ・ポートなし）へ移せるかを、**実装に入る前に**確かめた記録。
この文書は「何を移せるか・どこへ移すか・何で確かめたか・何が分からないか・どう進めるか」を残す。

- 検証のときの試作は、第1段階（1.95.0）で本番の `desktop/`（窓）と `sidecar.py`（窓口）になった（§10）。評価は `tests/` と `desktop/selftest_runner.py`。
- 第2段階（1.96.0）でブラウザ版の起動の仕組みを外し、入口を `DataRelay.exe` だけにした。main に入ると Release に配る zip を置く（§11）。
- 結果（2026-10-02）: **全92ルートと、ルート以外の仕組みのすべてに移行先があり、移せないと分かった機能は無い。**
  ポートなしの窓口は全ルートで今と同じ答えを返し（Linux・Windows）、Tauri の試作は常駐・保存・ファイル選択・終わり方を
  本物の WebView2 の中で確かめた。ただし社内の PC・本物の Navigator サーバーと Access でしか確かめられない項目が残る（§7）。

---

## 1. 移す理由 ―― ポートとブラウザが起こしていたこと

| 起きたこと | それを抑えるために足した仕組み |
|---|---|
| ランチャーが自分自身（127.0.0.1:5031）への確認を社内プロキシへ送って失敗し、動いているサーバーを起動 40 秒後に止めていた（1.92.1） | ランチャー・本体・停止ツールのプロキシを通さない問い合わせ、待ち受けの直接確認 |
| 心拍（ブラウザからの生存信号）がスリープ・裏のタブの凍結で止まり、待機しているだけでサーバーが落ちた（1.90.1） | 「閉じた」という明示の知らせだけで終える決まり、閉じた記録の期限と掃除 |
| タブを閉じたかどうかをサーバーが知る手段が無い | 心拍・`pagehide` の知らせ・猶予・監視スレッド（`heartbeat_watchdog`） |
| 答えなくなったのか落ちたのかが分からない | 自分自身への HTTP の確認（`self_probe`）とスレッドの書き出し |
| 古いサーバーがポートを掴んで残る・ほかのプログラムがポートを使っている | `launch_guard.py`・`stop_app.bat`・`process_manager.py`・起動前のポート確認 |
| 起動を待つ画面がポートを推し量る | `loading.html`・`start.vbs`（574 行）の起動確認 |
| 「終了」を押してもタブはブラウザが閉じさせない | 終わり方の選択（1.77.0）・閉じられないときの案内 |

どれも「ポートを開いて、別のプログラム（ブラウザ）から問い合わせる」ことから来ている。デスクトップ版ではポートそのものを無くし、
窓を閉じたことは窓（Rust）が直接受け取る。**ハートビートは要らなくなる**（利用者の判断どおり）。

一方で **常駐（タスクバーの通知領域に入れて、自動実行をバックグラウンドで続ける）は必要な機能として残す**。
いまは心拍を引き金にしているが、機能としては心拍と別物で、デスクトップ版では「× を押したときに Rust が Python へ理由を聞く」形になる（§3・検証2で確認）。

## 2. 役割の分け方（得意な分野ごと）

| 受け持つもの | 何を | 理由 |
|---|---|---|
| **Rust**（Tauri の exe） | 窓・通知領域のアイコン・常駐（隠す・出し直す）・1つだけ起動・起動と終了・静的ファイル（HTML・JS・CSS）・ファイル/フォルダーの選択・保存ダイアログ・エクスプローラーで開く・中身（Python）の監督と起こし直し | OS の窓・プロセス・ファイルを直接扱える。止まらない・残らないことを型と所有で保証しやすい。いまは pywin32・tkinter・VBScript・バッチに分かれている仕事が1か所にまとまる |
| **Python**（いまの `app.py`・`lib/`） | 業務の処理のすべて ―― Navigator API（SymNaviA.dll・ワーカーで隔離）・DDE・ACCESS（COM）・出力と公開・分割・読取/結合マスタ・スケジューラー・設定DBの同期・常駐の理由の判定 | 試験と実運用で固めた処理。DLL（ctypes）・DDE・COM（pywin32）は Python に実績がある。書き直す利点より危うさが大きい |
| **画面**（WebView2） | いまの HTML/JS/CSS | 変えない。問い合わせは `fetch('/api/...')` のまま。心拍まわりだけ外す |

Flask は**残すが、サーバーとしては使わない**。URL の振り分けと答えの組み立て（WSGI）として、窓口がプロセスの中で直接呼ぶ。
92 本のルートの書き方・試験はそのまま使える。

## 3. つなぎ方（ポートなし）

```
 WebView2（画面）
   │ fetch("/api/...")  … 置き場は http://datarelay.localhost/（Windows）・datarelay://localhost/（ほか）
   ▼
 Rust: 自前の仕組み "datarelay" を受ける（router.rs）
   ├─ /・/static/…                → ディスクから直接（Python の起動を待たずに画面が出る）
   ├─ /api/pick-file・pick-folder  → 窓のダイアログ（いまの tkinter）
   ├─ /api/open-path               → 窓が開く（いまの os.startfile）
   ├─ 答えが「保存してください」   → 窓の保存ダイアログで受けて書く（画面へは 204）
   └─ それ以外                     → 中身へ渡す
                                      │ 標準入出力の枠（frame.rs ⇄ sidecar.py。DPA と同じ形）
                                      ▼
                                Python: Flask のアプリを WSGI のまま呼ぶ（いまと同じ答え）
                                      └─ 抽出ワーカー（api_worker.py）は子プロセス（いまと同じ）

 × を押す → Rust が Python に「常駐を続ける理由」（実行中・キュー・自動実行の予定・影実行）を聞く
            ├─ 理由あり → 窓を隠し、通知領域に残る（Python はそのまま自動実行を続ける）
            └─ 理由なし → 終わる（Rust が Python の入力を閉じる → Python は自分で終わる）
```

- **枠**: ヘッダー JSON 1行（`len` が本文のバイト数）＋本文そのまま。base64 にしないので ZIP・EXCEL・大きな一覧でも膨らまない。
- **標準出力の保護**: 窓口は fd 1 を標準エラーへ向け直す。本体・抽出ワーカーが `print` しても枠に混ざらない（検証1で確認）。
- **終わり方**: Rust が強制終了されても OS がパイプを閉じるので、Python は入力の終わりを見て自分で終わる。心拍で推し量る必要が無い。
- **1つだけ起動**: 2つめの exe は前の窓を前に出して終わる（常駐で隠れていても出す）。ポートを見て止め直す仕組みが要らない。

## 4. 全機能の移行先

### 4.1 ルート（URL 表の 92 本。`migration/route_plan.json`）

| 領域 | 本数 | 移行先 |
|---|---:|---|
| 実行・キュー・予定（実行・中断・キュー・状態・知らせ・再試行・カレンダー・予定） | 17 | Python のまま |
| 読取マスタ・結合マスタ（固定長テキスト・結合・下読み・出し入れ） | 17 | Python のまま |
| 設定・対象の登録（設定・検査・パス・出力の可否・ファイル名・期間・RNEの形） | 14 | Python のまま |
| RNE の調査・分割（調べもの・列/行の分け方・影実行） | 13 | Python のまま |
| ログ・仕様書・版 | 8 | Python のまま |
| Navigator API の診断（DLL の探索・選択・要件） | 5 | Python のまま |
| 持ち出し・持ち込み（一式 ZIP） | 3 | Python のまま（保存は窓のダイアログ・受け取りはそのまま） |
| データビュワー（一覧・集計の書き出し） | 3 | Python のまま（EXCEL の保存は窓のダイアログ） |
| 画面（`/`・`/static/…`・`/favicon.ico`） | 3 | **Rust**（静的なファイル。`index.html` には差し込みが1つも無い） |
| OS 連携（ファイル選択・フォルダー選択・エクスプローラー） | 3 | **Rust**（tkinter・os.startfile の置き換え） |
| 起動・常駐・終了 | 6 | 心拍 2 本は**外す**。常駐の理由は Python、隠す・出すは Rust、終了は「Python が後始末 → Rust が終える」 |
| **計** | **92** | Python のまま 81・Rust 8・分担 1・外す 2 |

割り当てが URL 表と食い違えば `tests/test_route_plan.py` が落ちる（ルートを足して割り当てを書き忘れることを防ぐ）。

### 4.2 ルート以外の仕組み

| 仕組み | いま | 移行先 | 確かめたこと |
|---|---|---|---|
| スケジューラー・実行の受け付け（`scheduler`・`command_dispatcher`） | app.py のスレッド | Python のまま（窓口の中で同じスレッドを起こす） | 常駐中も Python が答え続ける（検証2） |
| 抽出ワーカー（`api_worker.py`・DLL の隔離・bit 数の一致） | 子プロセス | Python のまま | 窓口の中から起こした子が標準出力へ書いても枠が壊れない（検証1） |
| Navigator API（SymNaviA.dll・ctypes） | ワーカーの中 | Python のまま | 呼び出し方は変わらない。実機の確認は §7 |
| DDE 互換方式（SymNavi.exe・pywin32・窓を隠す） | 本体 | Python のまま | 同上 |
| ACCESS 出力（COM・ADODB） | 本体 | Python のまま | 同上 |
| CSV・TXT・EXCEL・SQLite3 の出力と公開（共有への安全な差し替え・保留） | 本体 | Python のまま（Rust へ移す候補 §8） | 出力そのものは窓口を通らない |
| 設定 DB の同期（共有のマスター ⇄ 手元の写し） | 本体のスレッド | Python のまま | 設定の保存・読み戻し（検証1・検証2） |
| 通知領域のアイコン（`tray_icon.py`・pywin32） | 本体のスレッド | **Rust**（Tauri の tray-icon） | アイコンがある・開く・常駐（検証2） |
| 常駐の判断（`residency_reason`） | 心拍の監視が呼ぶ | 理由の判定は Python、隠す・出すは Rust | × で隠れる・開くと戻る・理由が無ければ終わる（検証2） |
| ハートビート・閉じたタブの判定・自分への疎通確認 | 本体のスレッド・画面 | **外す** | ― |
| 起動と停止（`start.vbs`・`start.bat`・`start_app.py`・`launch_guard.py`・`loading.html`・`stop_app.bat`・`process_manager.py`） | VBScript・バッチ・Python | **Rust の exe に置き換えて外す** | 1つだけ起動・終わり方（検証2・DPA で実証） |
| ファイル選択（tkinter）・エクスプローラー（os.startfile） | 本体 | **Rust** | 答えの形 `{"path": …}` が同じ（検証2） |
| ダウンロード（`location.href` で ZIP・EXCEL） | ブラウザの保存 | **Rust の保存ダイアログ** | 日本語の保存名で壊れずに保存（検証2） |
| ファイルの受け取り（`<input type=file>`・multipart） | ブラウザ | WebView2 のまま | multipart がそのまま届く（検証1） |
| 異常終了の記録（`crash.log`・faulthandler） | 本体 | Python のまま＋Rust 側の記録を足す | ― |
| 画面の覚え（localStorage） | `navi-exit-mode` の1項目だけ | 窓の設定へ（終わり方の選択は常駐の仕組みと一緒に Rust が持つ） | 置き場が変わると localStorage は引き継がれない（DPA と同じ。1項目なので控えの仕組みは要らない） |

## 5. 評価関数（何で確かめたか）

| 物差し | 確かめること | 結果（2026-10-02） |
|---|---|---|
| `tests/test_sidecar_parity.py`（検証1・6件） | URL 表の**全 92 ルート**と場面の問い合わせを、本物の子プロセスの窓口（パイプの枠）と Flask への直接の両方へ同じ順に送り、状態・種類・中身を突き合わせる。場面: 日本語のパス・日本語の問い合わせ文字列・約 1MB の日本語の本文・cp932 の固定長テキストの下読み・ZIP の書き出しと持ち込み（multipart・バイナリ）・EXCEL の書き出し・設定の保存と読み戻し・40 本同時。あわせて、窓口の子プロセスの print が枠を壊さない・壊れた枠で止まらない・入力を閉じれば自分で終わる | **104 件すべて一致**・6 件合格（Linux・Windows） |
| 試作（いまの `desktop/`）の自己診断（検証2・18 項目） | 本物の WebView の中から: 画面・静的ファイル（Rust）・API（Python）・日本語のパス・約 1MB の POST・40 本同時・速さ・ZIP と EXCEL の保存（窓の保存ダイアログ・日本語の名前）・ファイル/フォルダー選択・エクスプローラー（窓）・通知領域のアイコン・予定を入れて × → 窓が隠れて常駐・常駐中も Python が答える・アイコンから開くと戻る | Linux（WebKitGTK）・Windows（WebView2）とも**18 項目すべて合格**。保存した ZIP・EXCEL は壊れていない |
| 同（閉じるだけの型） | 常駐の理由が無いまま × → 窓も Python も終わる | 終了コード 0・起動から終わりまで **2 秒**（Windows 2.7 秒）・Python は残らない |
| `cargo test`（6 件） | 枠の往復（改行・NUL・日本語）・切れた枠・振り分け（静的・窓・Python）・`..` で外へ出ない・保存名（`filename*=UTF-8''…` の日本語）・保存の受け止め | すべて合格 |
| `tests/test_route_plan.py`（4 件） | URL 表のすべてのルートに移行先があり、余分な割り当てが無く、窓へ移す・外すものには理由が書いてある | すべて合格 |
| `.github/workflows/desktop-poc.yml` | Windows（WebView2・pythonw）で上のすべて（Python の試験・cargo test・release ビルド・自己診断2種・Python が残らない） | **すべて合格**（§5.1） |

評価の途中で、評価そのものの誤りを4つ見つけて直した（どれも窓口の違いではなかった。4つめは §5.1）:

1. ログの件数が 1 行違った → ルートの一覧を取る補助のプロセスが、片方の置き場に終了時のログを書いていた。補助には別の置き場を使わせた。
2. 裏で走る調べものの数・ログの本文が違った → 直前に起こしたスレッドが終わったかどうかの違い。聞く前に両方の裏が落ち着くのを待つ形にし、
   ログは pid・ミリ秒・スレッドの行の順序を除いた「何の記録が何件か」で比べた。
3. 子プロセスの print の試験が、子を窓口の中でなく評価の側から起こしていて何も確かめていなかった → 窓口の中から起こす試験だけを残した。

揃えて比べた値は「その時刻・その置き場・そのプロセスでしか決まらないもの」だけ（時刻・pid・作業フォルダー・取り込みで振られる uuid・実行キューの番号）。

速さ（参考・Linux の WebKitGTK・1回の問い合わせの平均）: Python が答える API 約 1.2ms、Rust が返す部品 約 2.5ms。どちらも数 ms で、操作で分かる差ではない。

### 5.1 Windows（WebView2）の結果

`.github/workflows/desktop-poc.yml`（windows-latest・Python 3.12 64bit・Rust 1.99・WebView2 は Edge 153）。2026-10-02 の実行で**すべての手順が合格**。

| 手順 | 結果 |
|---|---|
| Python の試験（`tests/` 全部。検証1の全ルートの突き合わせを含む） | 合格 |
| `cargo test --locked`・`cargo build --release --locked` | 合格 |
| 自己診断（本物の WebView2・ポートなし・**pythonw で窓なし**） | **18 項目すべて合格**。速さは Python の API 5.3ms・Rust の部品 7.5ms（CI の機械はばらつきが大きく、どちらが速いとは言えない。どちらも数 ms） |
| 自己診断（閉じるだけの型） | 理由が無いまま × → **2.7 秒で終了コード 0、Python は残らない** |

Windows で初めて分かったこと:

- 1回目と2回目の実行は、検証1の `/api/log` の1行だけが不一致で止まった。違っていたのは、Navigator API の診断に起こした子プロセスの
  番号（`pid=7288` と `pid=1588`）。DLL を実際に読みに行く Windows でだけ出る行で、評価が揃えていたのは記録の頭の `[pid 3093]` の形だけだった。
  窓口の違いではなく評価の揃え方の漏れで、`pid=` の形も揃えるように直した（番号以外が違えば不一致になることも試験で確かめる）。
- CI の機械には Navigator の依存 DLL が無いので、同梱の `SymNaviA.dll`（64bit）は読み込みに失敗する。そのとき**窓口の中から起こした診断の子プロセスが
  理由を返して終わり、アプリ（窓口）は動き続けた**（`API_DIAG_WORKER returncode=2` のあとも答え続けている）。1.92.0 で入れた「DLL を本体から追い出す」隔離が、
  デスクトップ版の形でもそのまま効いている。

## 6. 外せるもの

| もの | 行数 |
|---|---:|
| `start.vbs`・`start.bat`・`start_app.py`・`stop_app.bat`・`loading.html` | 884 |
| `lib/launch_guard.py`・`lib/process_manager.py`・`lib/tray_icon.py` | 461 |
| app.py の心拍の監視・自分への確認・通知領域・常駐の出入り（12 関数） | 213 |
| 心拍・閉じる知らせ・常駐の受け口、起動前のポート確認、画面の心拍の表示 | （移行の実装で数える） |
| **計** | **少なくとも 1,558** |

## 7. 分からないこと・実機で確かめること

ここに挙げたものは、この環境（Linux）と GitHub Actions の Windows 機では確かめられない。

| 項目 | 何が分からないか | 確かめ方 |
|---|---|---|
| 署名の無い exe | 社内の PC で SmartScreen・AppLocker に止められないか。**特に共有フォルダー（BOX）上の exe を直接起動したとき**に警告が出るか。**分からない** | 実機で exe を置いて起動する。止められるなら、exe だけ手元（%LOCALAPPDATA%）に置き、中身は共有を読む形にする（1.97.0 で用意した。§12）。**手元の exe が許されるかも分からない**（AppLocker の既定の決まりは利用者のフォルダーの exe も止める） |
| WebView2 の実行環境 | Windows 11 には標準で入っている。入っていない PC では窓が開かない。**社内の PC の状態は分からない** | 実機で起動する |
| Navigator API・DDE・ACCESS | 呼び出し方は変わらないが、親が launch_guard から exe に変わる。環境変数・作業フォルダー・窓なし（CREATE_NO_WINDOW）が同じに引き継がれるかを、**本物の Navigator サーバーと Access で**確かめる必要がある | 実機で RNE を1本（API）・1本（DDE）・ACCESS 出力を1本、デスクトップ版から流す |
| 実際のダイアログ・通知 | 自己診断ではダイアログを出せない（押す人がいない）ので、決めた場所へ保存して確かめた。本物のダイアログの見た目・初期フォルダー・ファイルの種類の絞り込みは**確かめていない** | 実機で操作する |
| 常駐中の通知（バルーン） | いまは pywin32 で「常駐しています」と知らせている。Tauri の通知（tauri-plugin-notification）は試作に入れていない | 実装のときに足して実機で見る |
| 夜間の自動実行 | 窓を隠したまま数時間〜一晩、スケジューラーが動き続けるか（スリープ復帰を含む） | 実機で一晩置く |

## 8. 進め方（段階）

**第1段階: 窓口と窓（業務の処理は1行も変えない）**
1. 窓口（`sidecar.py`）を直下に置く。起動して裏で始めること（スケジューラー・実行の受け付け・作業フォルダーの掃除・設定の移行）を
   `app.py` の `__main__` から1つの関数へ切り出し、ブラウザ版と窓口の両方から呼ぶ（DPA の `boot.py` と同じ）。
2. Rust の exe を `desktop/` に置く（試作を土台にする）。Python の探し方は `start.vbs` と同じにする（DPA の `locate.rs`）。
3. **DPA と違うところ**: 中身（Python）が止まったら、**次の問い合わせを待たずにすぐ起こし直す**。
   DataRelay ではスケジューラーが Python の中にあり、窓を隠して常駐しているあいだは問い合わせが来ない ―― DPA と同じ
   「次の問い合わせで起こし直す」では、常駐中に止まると自動実行が朝まで止まったままになる。
4. 終了は「Python が後始末（キューを空に・実行中なら中断・ワーカーと非表示の SymfoNavi を止める・設定を書き出す）して
   答える → Rust が終える」にする。いまの `shutdown_app`・`request_shutdown_from_tray` の後始末をそのまま使い、`os._exit` だけ外す。
   （試作の「終了」は入力を閉じるだけで、この後始末を呼んでいない。）
5. 常駐の理由は専用の問い合わせにする（試作は既存の `/api/heartbeat-status` の一部を読んだ）。
6. 移行の間は**両方を配る**（DPA と同じ）。デスクトップ版で困らないことが実機で確かめられてから第2段階へ。

**第2段階: 起動の仕組みを外す**（1.96.0 で実装。§11）
- §6 のものを外す。画面から心拍・閉じる知らせ・接続が切れた表示を外す。
- 当初は「デスクトップ版で困らないことが実機で確かめられてから」としていたが、利用者の判断で先に進めた。§7 の実機の確認は残っている（§11 の「残っていること」）。

**第3段階: Rust へ移す候補（同じ入力で同じ答えになることを試験で示せるときだけ）**

| 候補 | 利点 | 気をつけること |
|---|---|---|
| 中間 CSV の解析と XLSX・CSV の書き出し | 6 万行×178 列で解析 2.84 秒（実測）。Rust なら数分の1になる見込み。メモリも減る | 文字コードの判定順・桁数の過不足の扱い・集計表の見出しの畳み方（`navi_crosstab`）を同じにする。いまの試験（`test_crosstab.py` の評価）で突き合わせる |
| 公開（共有フォルダーへの安全な差し替え・保留の適用・世代の控え） | ファイルの扱いは Rust が得意。使用中のときの待ちと再試行を型で書ける | 共有が遅いとき・使用中のときの扱いを変えない |
| 共有のファイルを手元へ写してから読む（`navi_localcopy`） | 同上 | 写しの置き場・上限を変えない |

移さないもの: Navigator API の呼び出し（ctypes・ワーカーでの隔離。DLL の文字列の受け渡しは `[要確認]` のまま Rust から呼ぶ利点が無い）、
DDE・ACCESS（pywin32）、分割の設計・読取/結合マスタ・スケジュールの規則（試験と実運用で固めた業務の処理で、Python のままで遅くない）。

## 9. 作り方・配り方の変化

- **作る**: `cargo build --release`（Windows では Rust と Visual Studio の C++ ビルドツールが要る）。CI（Windows）が作って自己診断する。
  main に入ったものは Release（`v{版}`）に `DataRelay.zip`（フォルダー一式＋exe）と `DataRelay.exe` を置く（1.96.0・§11）。
- **置く**: `DataRelay.exe` を `app.py` のフォルダーに置く（exe は自分の場所から上へたどって `app.py` を探す）。共有上の exe が止められるなら §7 のとおり手元に置く。
- **Python**: いまと同じ（各 PC に Python と `config/requirements.txt` の部品）。部品が無ければ exe が初回に `pip install --user` する（1.96.0。start.vbs の役目）。増える要件は WebView2 だけ。Python を同梱する（embeddable）かは別に決める。
- **中身の更新**: Python の部分はいまと同じく共有のファイルを置き換える。exe は動いている間は上書きできない（Windows の決まり）ので、exe の更新は全員が閉じてから。

## 10. 第1段階の実装（1.95.0）

§8 の第1段階を実装した。業務の処理（抽出・出力・分割・マスタ・スケジュールの規則）は1行も変えていない。

| もの | 中身 |
|---|---|
| `sidecar.py` | 窓口（検証1の試作を本番に）。`app.boot_app('desktop')` で裏の処理を起こしてから「準備できた」を知らせる |
| `app.py` の `boot_app(mode)` | 起動して裏で始めることを1か所に切り出した。ブラウザ版（`__main__`）とデスクトップ版の両方が呼ぶ。心拍の監視・自分への疎通確認・pywin32 の常駐アイコンはブラウザ版だけ |
| `app.py` の `prepare_exit` | 終わる前の後始末（キュー・中断・ワーカーと非表示の SymfoNavi・設定の書き出し）を1つにまとめた。画面の「終了」・通知領域の「終了」・デスクトップ版の窓の「終了」が同じものを使う |
| `/api/residency`・`/api/app-cleanup` | 常駐を続ける理由／os._exit しない後始末。デスクトップ版の窓が使う |
| `lib/navi_instance.py` | 中身を利用者ごとに1つにする錠（下の「実装で分かったこと」1） |
| `desktop/` | 窓（検証2の試作を本番に）。起動画面・Python の探し方（`locate.rs`）・止まったらすぐ起こし直す監督・終了時の後始末・常駐の通知・窓の記録（`desktop.log`）・`/` と静的ファイル |
| `static/app.js` | デスクトップ版では心拍・閉じる知らせ・閉じるときの確認を出さない。「終了」「タスクバーへ」は窓に任せる |
| `desktop/selftest_runner.py`・`.github/workflows/desktop.yml` | 自己診断の3つの型（全体・閉じるだけ・起こし直し）を、手元（Linux）と CI（Windows）で同じ物差しで流す |

実装で分かったこと（検証では見えていなかったもの）:

1. **ブラウザ版とデスクトップ版を同時に起こすと、自動実行が二重に走る**。移行の間は両方を配るのに、スケジューラーを持つ中身が2つ動いてしまう
   （DPA にはスケジューラーが無いので起きなかった）。`boot_app` の最初に OS のファイルロック（利用者ごと）を取り、取れなければ起動しない。
   ブラウザ版はログに残して止まり、デスクトップ版は起動画面に「ブラウザ版がすでに動いています（pid・いつから）」と出す。プロセスが落ちても OS が錠を外す（`tests/test_instance.py`）。
2. **× で終わったあと、中身（Python）がときどき残った**（2回に1回）。原因は2つの重なり: (a) 窓の終わり方が中身の値を「捨てる」だけで、
   ほかの糸が値を持っていると入力を閉じる・待つ・止めるが走らなかった (b) 中身は入力が閉じたあとの設定の書き出しに上限が無く、そこで止まると誰も止めない。
   窓は値の持ち主に関わらず必ず「入力を閉じる → 3 秒待つ → 止める」を行い、中身は書き出しを 3 秒で打ち切るようにした。直したあと、閉じるだけの型を 10 回続けて流して 10 回とも合格。
3. **起こし直しは、見張りより先に画面の問い合わせが起こすことがある**（どちらが先でも結果は同じ）。どの道で起こしても窓の記録に残るよう、起こすたびに記録する形にした。

評価（2026-10-02・Linux）: Python の試験 40 件・`cargo test` 11 件・自己診断（全体 24 項目・閉じるだけ 4 項目・起こし直し 6 項目）すべて合格。ブラウザ版の起動・終了も確かめた。
Windows（WebView2）は `.github/workflows/desktop.yml` で同じものを回す。

§7 の「実機で確かめること」はそのまま残っている（社内 PC の署名なし exe・本物の Navigator サーバーと Access・一晩の常駐）。

## 11. 第2段階の実装（1.96.0）

§8 の第2段階を実装した。業務の処理（抽出・出力・分割・マスタ・スケジュールの規則）は1行も変えていない。

| 外したもの | 引き継いだ先 |
|---|---|
| `start.vbs`・`start.bat`（Python を探す・Flask が無ければ pip で入れる） | 窓の `locate.rs`（Flask を読める Python を選ぶ。無ければ起動画面を出したまま `pip install --user -r config\requirements.txt` して探し直す） |
| `start_app.py`・`lib/launch_guard.py`（作業場所の準備・多重起動の防止・起動待ち）・`loading.html` | 窓（1つだけ起動・起動画面）と `sidecar.py`（作業場所）。中身を1つにする錠（`navi_instance`）は残した ―― 古い版のフォルダーに残ったブラウザ版から起こされた中身も止めるため |
| `stop_app.bat`・`lib/process_manager.py` | 画面の「終了」・通知領域の「終了」（窓が後始末を頼んでから終わる） |
| `lib/tray_icon.py`（pywin32 の通知領域・知らせのバルーン） | 窓の通知領域。**知らせ（抽出の失敗など）の通知**は窓が `/api/alerts` を 5 秒ごとに見て出す |
| app.py の心拍の監視・自分への疎通確認・常駐の出入り・ポートでの起動 | 窓（× を受け取る・中身を見張って起こし直す）。常駐の理由の判定（`residency_reason`）は Python に残した |
| 受け口 `/api/heartbeat`・`/api/heartbeat-status`・`/api/browser-closing` | 外した。画面の「アプリ監視」は窓の `/api/desktop-status`（中身の pid・Python・起こし直しの回数）を見る |
| 受け口 `/api/shutdown-app`・`/api/stay-resident`・`/api/pick-file`・`/api/pick-folder`・`/api/open-path`・`GET /` | 窓が受け持つので、中身からは外した（呼ばれない tkinter・os._exit を残さない） |
| 画面のブラウザ版の分岐（心拍・閉じる知らせ・タブを閉じる工夫・閉じる前の確認・常駐の案内） | 外した。画面はデスクトップ版だけの形 |

実装で分かったこと（1.95.0 のデスクトップ版に潜んでいた不具合）:

1. **窓の「エクスプローラーで開く」「ファイル選択」が相対パス・`<PC>` を直していなかった**。設定のパスはアプリフォルダー基準の相対（`.\output`）や `<PC>` のことがあり、
   窓の作業フォルダー基準で読まれて「出力先が見つかりません」・初期フォルダーが効かない、になっていた（ブラウザ版は Python の `resolve_path` を通していた）。
   自己診断がダイアログを出せないため、パスを直す前に答えを返していて見逃していた。窓は `/api/path-convert` に聞いて直す（決まりは `resolve_path` だけが持つ）。
   自己診断に相対パス・`<PC>` を渡す項目を足し、直す前は3項目とも不合格になることを確かめてから直した。
2. **知らせの Windows 通知が出ていなかった**。`add_alert` は pywin32 の通知領域アイコン経由で通知していたが、デスクトップ版ではそのアイコンを起こさない。窓が出す形にした。
3. **Python が複数ある PC で Flask の無い方を選ぶことがあった**（1.95.0 の Windows の CI で見つけて直した。`py -3` が最新版を指すため）。

配り方（`.github/workflows/desktop.yml` の `release`）:

- main に入るたびに、Windows で試験・exe・自己診断を通したものだけを Release `v{版}` に置く。`DataRelay.zip`（`git archive` ＋ exe）と `DataRelay.exe`。
- zip に入れないもの（試験・exe の作り方・移行の記録・見本・CI）は `.gitattributes` の `export-ignore` にだけ書く。`tests/test_package.py` が、起動に要るものが入り、入れないものが入らないことを見る。
- ファイル名に版を入れない（最新版の取り先 `releases/latest/download/DataRelay.zip` をいつも同じにするため）。版を上げずに main が進んだら、その版の Release をタグごと作り直す（配る zip とタグの指すコミットを食い違わせない）。
- exe・中身・更新履歴の版の数字が揃っていることも試験で見る（Release のタグは中身の版で付ける）。

評価（2026-10-02・Linux）: Python の試験 50 件・`cargo test` 14 件・自己診断（全体 25 項目・閉じるだけ 4 項目・起こし直し 7 項目）すべて合格。
移行先の表の試験（`tests/test_route_plan.py`）は、中身の URL 表と窓の振り分けの両方と突き合わせる形にした。外す前の中身に当てると、外すべきルートと窓へ移したのに残るルートで落ちる。
Flask の無い Python だけの状態から、窓が部品を入れて起動し、自己診断が全部合格することも確かめた。

残っていること: §7 の実機の確認（社内 PC での署名の無い exe・本物の Navigator サーバーと Access・一晩の常駐）。
ブラウザ版という逃げ道は無くなったので、署名の無い exe が社内の PC で止められる場合に備えて、exe だけを手元（%LOCALAPPDATA%）に置く形を 1.97.0 で用意した（§12）。

## 12. exe だけを手元に置く形（1.97.0）

共有フォルダー上の exe が社内の設定で止められる場合（§7）の逃げ道。exe だけを手元に置き、アプリの中身は共有から読む。

| もの | 中身 |
|---|---|
| `install_local.cmd`（配る zip に入る） | exe を `%LOCALAPPDATA%\DataRelay\bin` に写し、隣の `DataRelay.program.txt` に共有のアプリのフォルダーを書き、デスクトップとスタートメニューにショートカットを作る。`/remove` で消す。start.vbs が共有から動いていた実績があるので、スクリプトなら共有から動く見込み（exe より止められにくい）。UTF-8・CRLF（`.gitattributes` で変換しない）。日本語は echo・rem の1行にだけ書く（括弧の塊の中の日本語は崩れることがある） |
| 窓の `locate.rs` | アプリのフォルダーを探す順に「exe の隣の `DataRelay.program.txt`」を足した（DATARELAY_PROGRAM の次、exe の上をたどるより先）。共有に届かなければ、場所と確かめることを起動画面に出す |
| 窓の `update.rs` | 手元の exe は起動のたびに、共有の版（`lib/navi_version.py`）と自分の版を比べる。食い違えば共有の `DataRelay.exe` で自分を入れ替えて起こし直す（動いている exe は消せないが名前は変えられるので、`DataRelay.old.exe` へよけてから置く）。窓を作る前に行うので、1つだけ起動の仕組みとぶつからない。入れ替えたあとの起動では、もう一度は入れ替えない（版が食い違う置き方でも回り続けない）。共有を前の版へ戻したときも共有に合わせる |
| 画面の「アプリ監視」 | 「exe の置き場」（手元／アプリのフォルダー）と、入れ替えたときはどの版からかを出す |

確かめ方（`desktop/selftest_runner.py` に2つの型を足した。CI の Windows で毎回流す）:

- `local`: Windows では本物の `install_local.cmd /quiet /noshortcut` で手元に置き（`LOCALAPPDATA` は作業用の場所へ向ける）、その exe が共有のアプリで全体の自己診断に通る。
- `update`: 手元の exe に古い版のふり（自己診断のときだけ効く `DATARELAY_SELFTEST_PRETEND_VERSION`）をさせて起動 → 共有の exe で入れ替えて起こし直し → 入れ替わった exe が全体の自己診断に通る。入れ替えが1回で止まること、入れ替わった exe が入れ替えたことを知っていること（通知・アプリ監視）も見る。
- `tests/test_package.py`: 配る zip に `install_local.cmd` が入ること、CRLF・BOM なし・goto の行き先がすべてあること・日本語が括弧の塊に無いこと、スクリプトが書くファイル名と窓が読むファイル名が同じこと。

分からないこと: 社内の PC で `%LOCALAPPDATA%` の下の exe が許されるか。AppLocker の既定の決まりは Program Files と Windows の下だけを許すので、利用者のフォルダーの exe も止められることがある。
そのときは、管理者に「`%LOCALAPPDATA%\DataRelay\bin\DataRelay.exe` を許す」決まり（パスまたはハッシュ）を足してもらうか、署名を付けるかを決める必要がある。

## 13. 配布の仕組み（1.98.0・WaveLog の配布管理を取り入れた）

別リポジトリ WaveLog の配布管理（版を置き場に残す・配る版を決める・起動時に自動でそろえる・アドレスだけで新しい PC へ配る・
起動アイコンの申し出・各 PC の版の一覧）を、DataRelay の作りに合わせて取り入れた。

| WaveLog | DataRelay での形 | 置き換えた理由 |
|---|---|---|
| 置き場の既定は決まった共有の字（`\\nlmsrvngy03\…`） | **アプリのフォルダーそのもの**（共有の設定・`config\local.json` で変えられる） | 職場ごとの共有の字を持たずに済む。皆が使ってきた共有の `DataRelay.exe` がそのまま配る入口になり、アドレスを配り直さなくてよい |
| `db`・`config` を版から外す（最上位の項目ごと） | 最上位の項目ごと。ただし `config` は**1段下**で数える（`config/rne`・`config/NAVIAP` …） | DataRelay の `config\` は配る物（RNE の見本・DLL・requirements）と、その PC の控え（install.json など）が同居する |
| `install.json` でマスター DB の置き場を渡す | `install.json` で**データの基準**（共有のアプリのフォルダー）を渡す。既定は置き場そのもの | 設定のマスター（`Config\app_settings.sqlite3`）も、設定に書いた相対パス（`.\config\symnavim.conf` など）も、共有のアプリのフォルダーを基準にしてきた。写しから動かしても同じ場所を指す必要がある（`navi_paths.data_root`） |
| 版ごとの写し `desktop\<印>\WaveLog.exe` と入口 | 写しのフォルダーの `DataRelay.exe` を直に起動（版ごとの写しは作らない） | WaveLog の写しは共有の exe を掴まないための物。DataRelay はアプリごと写すので共有の exe を掴まない。動いている exe は名前を変えて退ける（Windows で許される） |
| Python と並べて配る版を読み、違えば本物の Python の PID を止めてから入れ替える | 配る版を読んでから Python を起こす（3秒で打ち切り） | 入れ替える前に止める物が無くなり、PID を見張る仕組み（proc.rs）が要らない。共有に届く日は数十ミリ秒 |
| `--lnk`（COM の IShellLink を窓が呼ぶ） | Python（pywin32 の WScript.Shell）。決め方は `navi_shortcut.py`、シェルは差し替えられる | pywin32 はもともと要る部品。Linux でも偽のシェルで決め方を試験できる |
| 窓の版はコミットで名乗る | 窓の版は `Cargo.toml` の版（試験で APP_VERSION と一致させている） | すでに版をそろえる試験がある |
| `close.rs`（× の確認） | 取り入れない | DataRelay の × は常駐の判断を持つ（別の仕組み） |

DataRelay だけで足したもの:

- **開いたままの PC への知らせ**: 自動実行のために常駐したまま何日も開き直さないことがある。10分おきに配る版を読み、新しい版が配られたら画面の上の帯と Windows の通知で知らせ、帯の「開き直す」で後始末をしてから新しい版で開き直す（実行中・キュー・影実行・版を置いている最中は断る）。
- **前の窓の終わりを待つ錠**: 開き直す・exe が変わって開き直すとき、新しい窓は `--after-pid` を付けて起こされ、前の窓が持つ錠（`%LOCALAPPDATA%\DataRelay\runtime\window.lock`）が空くまで待つ（std の `File::try_lock`。落ちても OS が外す）。
- **退く前の exe の道を覚える**: 入れ替えで動いている exe が `.update\<版>.old\` へ退くと、Linux では OS が退いた先を答える（自己診断で見つけた）。起動の最初に聞いた道を使う（`locate::exe()`）。
- **前の版にだけあった項目も片付ける**: 最後にそろえた版の目録の控え（`.update\applied.json`）を残し、次の版に無い項目も退ける。
- **写していない形からの移り**: 共有から直に動かす形・install_local.cmd で exe だけ手元に置いた形でも、置き場に配る版があれば写しへ渡す。

置き場の中身（`lib/navi_release.py` が書き、窓の `release.rs` が読む）:

| もの | 書き手 | 中身 |
|---|---|---|
| `versions\<版>\` と `manifest.json` | 画面「配布と更新」（ZIP から置く） | 版の中身と、全ファイルの道・大きさ・sha256・入れ替える項目 |
| `release.json` | 画面（この版を配る） | 配る版・決めた人と時刻・前の版 |
| `DataRelay.exe` | 画面（配る版を決めると、その版の exe を写す） | 配る入口 |
| `install.json` | 同上 | 新しい PC へ渡すデータの基準（自分のプロファイルの下なら `%USERPROFILE%\…`） |
| `fleet\<PC>-<利用者>.json` | 各 PC の中身（配り始めてから・10分おき） | その PC の版・置き方・最後に名乗った時刻 |

写しの `config\` の小さな控え（どれもその PC のもの）: `install.json`（窓だけが書く・データの基準と入れた元）、`update.json`（中身だけが書く・共有の設定の置き場）、`local.json`（人が書く・この PC だけの上書き）。

確かめ方:

- `tests/test_data_root.py`: データの基準の決める順・相対パス・`%USERPROFILE%` への直し方。app.py を本当に読み込み、マスターと相対パスがデータの基準に付いていくこと（直す前の版では落ちることを確かめた）。
- `tests/test_release.py`: ZIP を置く（目録の sha256・`config` は1段下・同じ版は断る・書きかけを残さない）、配る版・入口・渡す設定・前の版へ戻す、置き場の決める順、各 PC の名乗り、起動アイコン（偽のシェルで、作る・向け直す・断る・名前がぶつかる）。
- `desktop/src/release.rs`・`install.rs` の単体試験: 配る版へそろえる・データを触らない・壊れた版では何も入れ替えない・途中で失敗したら戻す・写したアプリだけそろえる・入口の見分け・写す先の名前・錠。
- 自己診断の `release` の型（`desktop/selftest_runner.py`）: 作業ツリーから配る zip を作って2つの版を置き、本物の exe で 入口から写す → 次の版へそろえる（exe も変わり、前の窓の終わりを待って開き直す）→ 前の版へ戻す → 画面から開き直す、を通す。写しの中では `selftest.js` が、データの基準・相対パス・各 PC の名乗り・上の帯の答えを確かめる。Linux では別に立てた Xvfb の上で流す。

分からないこと（実機で確かめる）:

- 社内の PC で `%USERPROFILE%\DataRelay\DataRelay.exe`（利用者のフォルダーの exe）が AppLocker に止められないか（§12 と同じ問い）。
- BOX Drive の上の置き場で、別の PC が入口を開いている最中に「この版を配る」を押したとき、入口の置き換えが断られるか（断られたら画面が理由を出し、もう一度押せばよい作り）。
- Windows の CI では `release` の型を流すが、本物の BOX Drive・UNC の遅さでは確かめていない。

## 14. Rust を主にする移行（2.15.0〜）

§2 では「業務の処理は Python のまま」と決めた。2.15.0 から、利用者の判断で **Rust を主にして作り直す**。
動く版を保ったまま、画面の問い合わせ（ルート）を1本ずつ Rust へ移し、全部を移し終えたら Python を外す。

移す理由（Python が残っていることで利用者の PC に起きていること）:

- PC に Python を入れておく要がある（実機の報告では Microsoft Store 版の Python 3.12）
- 初回の起動で `pip install` により Flask・openpyxl・pywin32 を入れている（社内のプロキシ・権限で失敗しうる）
- 処理が「窓（Rust）→ 中身（Python）→ ワーカー（Python）」の3段になっている

形:

| 置き場 | 受け持つもの |
|---|---|
| `desktop/`（窓・Tauri） | 窓・通知領域・常駐・配布と更新・ファイル選択。問い合わせは まず中身の Rust の側に聞き、答えられなければ Python へ回す（`router.rs`。答えた側を `X-DR-By: core／python` で名乗る） |
| `desktop/core/`（中身の Rust の側・`datarelay-core`） | Rust へ移した業務の処理。Tauri に依らない（窓なしで試験できる）。ルートの表は `src/routes.rs` の `ROUTES` |
| `app.py`・`lib/`（Python） | まだ移していない業務の処理。**移したルートの受け口も、振る舞いの基準として最後の段まで残す** |

確かめ方（評価関数）:

- `tests/test_rust_parity.py`: 同じ問い合わせを Python（Flask の受け口）と Rust（`datarelay-core answer`）へ送り、番号と本文の JSON を比べる。
  場合は `tests/parity/cases.json` と、試験の中で作る組み合わせ（2.15.0 は抽出期間の 400 余り）。移したルートが1件も比べられていなければ止める。
  わざと Rust の答えを崩すと違いを捕まえること（2.15.0 で 121 件）を確かめてある。
- `tests/test_rust_paths.py`（2.16.0）: フォルダーの状態で答えが変わる決まり（データの基準の決める順・置き場の直し方・相対パスの基準に無い物をほかの基準から使う）を、いろいろな状態を作って Python の関数と Rust の関数（`datarelay-core call`）の両方へ問い、600 件余りで比べる。
- `tests/test_rust_login.py`（2.17.0）: 状態のあるルート（接続情報の登録・変更・削除）は、Python と Rust に別々の置き場を同じ状態から用意し、同じ手順を流して1手ずつ比べる。Rust が書いた置き場を Python が読めること、Windows では本物の資格情報マネージャーで互いに読み書きできることも確かめる。
- `tests/test_rust_log.py`（2.18.0）: 記録の読み出しは、Python が動いている間も記録を書くので同じ置き場では比べられない。見本の置き場を別に作り、Python には読む場所だけをそこへ向けさせて読み比べる（`cases.json` の `covered_elsewhere` に書き、ルートの見張りが数える）。
- `tests/test_rust_config.py`（2.19.0）: 設定の読み出しは、関数ごと（欄の整え方・ファイル名の型・strftime）に決まった種で作った 5,000 件余りの値で比べ、
  ルートは設定の写しの見本を Python 自身に作らせて決まった日時で読み比べる。Python が落ちる値・いま Python が読めば写しを替える場合は、
  Rust が答えない（Python へ回す）ことも確かめる。わざと崩すと捕まえること（既定値1つ・書式1つ）を確かめてある。
- `tests/test_rust_masters.py`（2.20.0）: マスタの一覧は値で、持ち出しのファイルは中身のバイト列・Content-Type・Content-Disposition まで比べる。画面の選択肢の言葉（読み方・型・結合の種類）は Python の表を写した物で、1字違えば捕まえることを確かめてある。
- `tests/test_rust_schedule.py`（2.21.0）: 予定の決まりを、いろいろなルール（型・時刻・曜日・月日・特定日に数・字・真偽・並びが混ざる物）と日時で比べ、予定・実行の記録・一時停止の見本で3本の受け口を読み比べる。曜日の数え方をわざと崩すと捕まえることを確かめてある。
- `tests/test_rust_save.py`（2.22.0）: 同じ写しを2つ用意し、同じ保存の手順（変わった値・対象の追加と削除・古い版・形の違う本文）を Python と Rust に流して、答え・写しの中身・書き戻したマスターを比べる。書き戻しの写しは、ほかの接続が書いている最中でもひとそろいになることも確かめる。JSON の区切り・マスターの置き換えをわざと崩すと捕まえることを確かめてある。
- `tests/test_route_plan.py`: `route_plan.json` の `core` と Rust の表（`ROUTES`）が食い違わないこと。
- 自己診断（`selftest.js`）: 本物の WebView の中で、移したルートを `core` が答えること。
- CI は Rust を作ってから Python の試験を流す（突き合わせが `datarelay-core.exe` を使う）。

Python の振る舞いに合わせるもの（`desktop/core/src/pyish.rs`）: `int()`（前後の空白・全角の数字・数字の間の `_`・小数の切り捨て）、
`str(v or '')`、`bool()`、`str.strip()`、正規表現の `\d`・`\s`（Python 3.12 と同じ Unicode 15.0）。日付は Python の date と同じく 1〜9999 年で、
範囲を出る計算は Python と同じく失敗（500）にする。Flask の失敗の本文は HTML なので、失敗の場合は番号だけを比べる。

設定の読み出しで Python に合わせるもの（2.19.0）: `str()`・`repr()`（並び・辞書の中の字。辞書の鍵は JSON の字の並びを保つ〈serde_json の preserve_order〉）、
`for x in v`（字は1字ずつ・辞書は鍵）、`dict(v)`、`json.loads`、`Path.name・stem・suffix`、`datetime.strftime`（%f・%z・%Z は Python が置き換え、
残りは C ロケールの strftime。Windows〈UCRT〉は知らない書き方を ValueError にし、glibc はそのまま出す。%C・%Y の桁と NUL の扱いも OS で違うので、OS ごとに合わせる。
%c は両方とも `%a %b %e %H:%M:%S %Y`〈Windows の CI で確かめた〉）。
分かっている違い: `repr()` の「印字できる字か」は、制御文字・空白の仲間・書式の字・私用の字で見る（Unicode の未割り当ての字は見分けない）。
手元の写しの壊れの検査（PRAGMA quick_check）は、起動時に Python が行う（Rust は読めなければ Python へ回す）。
Windows（UCRT）の strftime の、手元（Linux）で動かせない所は Windows の CI で確かめた: 1000 年より前の年は %Y・%G を 4 桁・%C を 2 桁で出す・
末尾の %・知らない書き方は ValueError・NUL 文字はそのまま出る・書式に書いた %y は 1900 年より前なら ValueError（%D などの中の %y には掛からない）。
Windows は、ほかのプロセスが開いているファイルを置き換えられない。Rust が設定の写し・マスターを読む数ミリ秒と、Python の取り込み・書き戻し
（os.replace）が重なっても落とさないよう、Python の置き換えは少し待ってやり直す（app.replace_retry）。

データを言語に依らない形へ: Python のコードに書いていた読みもの（更新履歴・仕様書の一覧）は `lib/changelog.toml` へ移し、Python と Rust が同じ物を読む（Rust は exe を作るときに取り込む）。

進め方（段）:

| 段 | 中身 | 状態 |
|---|---|---|
| 1 | 土台（core・突き合わせ・振り分け）と最初のルート（版と更新履歴・期間の試算） | 2.15.0 |
| 2 | 置き場とデータの基準の決め方（paths.rs。窓の release.rs・locate.rs も同じ物を使う）・仕様書・パスの変換・ユーザーの置き場の表示。関数ごとの突き合わせ（tests/test_rust_paths.py） | 2.16.0 |
| 2b | 認証情報（Navigator の接続情報。secret.rs・login.rs）と、設定の手元の写しを読む（settings.rs・読むだけ）。状態のある手順の突き合わせ（tests/test_rust_login.py） | 2.17.0 |
| 2c | 記録の読み出し（applog.rs。GET /api/log）と、Rust の中身の行を同じ app.log へ同じ形で書く。見本の置き場で読み比べる（tests/test_rust_log.py） | 2.18.0 |
| 3a | 設定の読み出し（config.rs・naming.rs。GET /api/config）。いま Python が読めば写しを替える場合（マスターのほうが新しい・別のマスターの写し・表の形が古い・移行がまだ）と、Python でしか同じに読めない値（壊れた JSON・NaN・64 ビットを超える数・バイナリ）は Python へ回す（`Reply::pass`） | 2.19.0 |
| 3b | 読むだけの受け口のうち、設定の写しの読み方（config::read）で答えられる物: 読取マスタ・結合マスタの一覧と、マスタの持ち出し（JSON・.pq。masters.rs）。EXCEL の持ち出しは出力の段まで Python へ回す。持ち出しは中身のバイト列まで比べる（tests/test_rust_masters.py） | 2.20.0 |
| 3c | 予定の決まり（schedule.rs: next_occurrence・expand_rule_occurrences・一時停止・前回の実行）と、予定を読む受け口（予定の一覧・カレンダー・実行の傾向）。曜日・日の値は数として等しければ当たる（1・1.0・True）など Python の読み方に合わせ、関数ごとに 1,400 件余りで比べる（tests/test_rust_schedule.py） | 2.21.0 |
| 3d | 書き手が2つ（Python と Rust）でも壊れない土台と、設定の保存（writer.rs。PUT /api/config）。版の確かめ・書き込み・版の上げを1つの取引（BEGIN IMMEDIATE）で行い、マスターへの書き戻しは SQLite のバックアップの仕組みで写す（Python の書き戻しも app.snapshot_db に替えた）。取り込み・表の形の整え（init_settings_db）は Python のまま（データの置き場の引っ越しが Python の読み込みの中にあるため）。写しを替える場合は Python へ回す（tests/test_rust_save.py） | 2.22.0 |
| 3e | 画面からの書き込み（edits.rs・masters.rs）: 一覧の列の決め方・カレンダーからの1回実行ルール・自動実行の一時停止・読取マスタと結合マスタの保存・マスタ3種の削除。どれも writer::transact の1つの取引で「読む → 直す → 書く」を行う。Python でしか同じに決められない物（正規表現の区切り・FULL JOIN・全角の数字・時差付きの時刻）は Python へ回す。同じ写しを2つ用意して、同じ書き込みの手順を両方に流して比べる（tests/test_rust_writes.py） | 2.23.0 |
| 3f | 画面の受け口のうち、移した部品で答えられる物: ファイル名の試し表示（POST /api/preview-filename。naming.rs。RNE の更新・作成時刻は OS ごとに Python と同じ物を読む）と、カレンダーの実施記録の削除（POST /api/run-history/delete）。tests/test_rust_writes.py で比べる | 2.24.0 |
| 4a | テキストの読み取り（textread.rs）: 読取マスタの下読み（POST /api/text-preview）と区切りの見当付け（POST /api/text-sniff）。文字コードは Python の codecs と同じ字にする（cp932 は CPython の読み方で、全部の2バイトの組を比べる）。行の分け方（字で開く・バイトで開く）・囲み・型も Python と同じ。乱数の読取マスタとファイルで比べる（tests/test_rust_text.py）。比べている途中で、数の列が符号だけのとき Python が落ちる不具合を見つけて直した | 2.26.0 |
| 4b | 結合マスタの組み立ての助けのうち、設定から答える物（joinplan.rs）: つなぐ相手の候補（GET /api/join-candidates）・材料を作る対象（POST /api/join-order）・写しの片づけ（POST /api/join-cache/clear）。前回の出力・次に作る名前・追加の形式・相対の出力先を Python と同じ決まりで引く（tests/test_rust_join.py）。ファイルの中身を読む受け口（join-source・join-keys・join-preview）は、データビュワーと同じ読み手を使うので出力の段で移す | 2.27.0 |
| 4c | データビュワー（viewer.rs・localcopy.rs）: CSV・TXT・SQLite3 の出力を、公開先を手元へ写してから読む（docs/SHARED_READ.md の R1〜R9。写しの名前は Python と同じ SHA-1 で、写しを使い回せる）。CSV は CPython の _csv.c と同じ順で読む（乱数の字で csv.reader と比べる）。ルートの表を「最初に当たったルートだけが答える」に直した（Flask と同じ）。EXCEL・ACCESS と、値ごとに分けて出す対象（variant_jobs）は Python へ回す（tests/test_rust_viewer.py） | 2.28.0 |
| 4d | 値ごとに分けて出す対象の、値ごとのファイルの決め方（variants.rs: navi_variants.plan・render_path_template・variant_jobs・viewer_files）と、それを使うデータビュワー（一覧の files・?value= の選び方）。名前と置き場の決め方は乱数の型で Python と比べる（tests/test_rust_config.py）。同じ名前になる値（道が決まらず Python は Path('') を見る）は Python へ回す（tests/test_rust_viewer.py） | 2.29.0 |
| 4e | 結合の材料1つの見出し・件数・先頭の数行（POST /api/join-source。joinplan.rs）と、組み立てのための見本の写し（localcopy.rs の sample: CSV・TXT・固定長は先頭 4MB を行の切れ目で、囲みが開いたままなら1行戻して切る。SQLite3 は丸ごと。写しの名前と控えの .json は Python と同じで使い回せる）。下読み（textread.rs の preview_text）を共通にした。EXCEL・ACCESS は写す前に Python へ回す（tests/test_rust_join.py） | 2.30.0 |
| 4f | 結合の処理（joinrun.rs）: 材料の読み込み（read_source・load_sources）・SQL の組み立て（build_sql。出す列の既定・鎖の前のほうのキー）・つなぎ目ごとの一致（join_stats）を Python と同じ SQL でメモリ上の SQLite に流し、結合の下読み（POST /api/join-preview）とキーの見当（POST /api/join-keys。値の重なり・種類の多さ・名前の近さの順）を答える。組み立て中は手元の写し（sampled_recipe）から読む。キーの見当は乱数のデータで Python と比べる（同じ順位の組は Python の並びが決まらないので外す）。EXCEL・ACCESS の材料と FULL OUTER JOIN は Python へ回す（tests/test_rust_join.py・tests/test_rust_config.py） | 2.31.0 |
| 4g | マスタの取り込み（POST /api/text-layouts/import・POST /api/join-recipes/import。masters.rs）の JSON の持ち出しファイル（印の確かめ・1件ずつの検査・同じ名前の置き換え。保存は画面からの保存と同じ道）と、集計表の書き出し（POST /api/data-viewer/export-pivot。viewer.rs）の CSV・TXT（csv.writer の QUOTE_MINIMAL と同じ囲み。乱数の字で比べる）。問い合わせの ?key= の読み方を Ask::arg にまとめた。EXCEL・multipart・JSON として読めない本文は Python へ回す（tests/test_rust_writes.py・tests/test_rust_viewer.py） | 2.32.0 |
| 5a | 設定と記録から答える診断（diag.rs）: データの新しさ（GET /api/freshness。予定の間隔・実績の間隔の中央値・既定の3日から「古い」を見分け、失敗・共有先へ反映できていない・遅れ・まだ無いの順に並べる）・場所の確かめ（POST /api/path-check。探した場所の並びも）・候補で設定を直す（POST /api/apply-path-suggestion。置き場の中なら .\… で持つ）。実行の状態・待機キュー・知らせ・裏の仕事は Python の中の状態なので、実行を移す段で一緒に移す。近くを探す（find_nearby_file。歩く順が Python の版で違う）は Python へ回す（tests/test_rust_diag.py） | 2.33.0 |
| 5b | このPCでの場所（GET /api/machine-paths。diag.rs）: 場所の設定ごとの役割（いま要る・欠けたときだけ使う・使わない）と状態（在る・書けるか・別の利用者のフォルダー・<PC>・symnavim.conf を読めるか）、固定の場所、このPCの名前（Windows は GetComputerNameExW。Python の socket.gethostname と同じ）。symnavim.conf の書き方の誤り（configparser の例外の文）は Python へ回す。出力でできること（GET /api/output-capabilities）は Python の部品の有無を答えるので Python のまま（tests/test_rust_diag.py） | 2.34.0 |
| 5c | 手元の対象（テキスト・結合・Power Query）をワーカーで1件通す型（lib/api_worker.py の local・navi_textrun.run_local_in_worker）。その場で流すときと同じ記録の作り方（local_outcome・local_failure）と同じ工程の書き方（navi_lanerun.local_lane_say）を共有し、ワーカーは設定DBへ書かず（記録は答えの record で親へ返す）、材料の待ち合わせもしない（親が受け持つ）。Rust の実行役が、どの対象もプロセスとして起こせるようにする下ごしらえ（tests/test_local_worker.py） | 2.35.0 |
| 5d-1 | 実行の記録（runs.rs: record_job_run と、RNE・手元のワーカーの答えから記録と画面の1行を作る決まり）とワーカーの見守り（worker.rs: payload.json を書いて lib/api_worker.py を起こし、status.json を読み、result.json を受け取る。時間切れ・落ちたときは Python と同じ言い方の失敗にし、Windows は taskkill /T で子ごと止める）。まだ使わない（実行の切り替えは 5e）。Python の本物の並列の親を偽のワーカーで流して記録と画面の1行を比べ、本物のワーカーで手元の対象も流す（tests/test_rust_runner.py） | 2.36.0 |
| 5d-2 | ラインの割り当ての決まり（lane.rs: navi_lane の build_plan・ready・unreachable・names_of・blocking_names・local_lines・plan_text・wait_text と、navi_order の order_jobs・upstream_of・wait_reasons・publishing_now・reason_text）。時計もスレッドも持たない純粋な決まりで、黒板（5d-3）が使う。乱数の計画 600 件・待ち合わせ 300 件を Python と比べ、書きかけの印（.incoming）は本物のファイルで比べる（tests/test_rust_config.py・tests/test_rust_runner.py） | 2.37.0 |
| 5d-3 | 実行の黒板（board.rs: LaneBoard・run_api_process_batch・_local_lane・run_lanes と同じ決まりで、1回の実行を最後まで回す）。材料のそろった物から空いたラインへ配り（lane.rs）、RNE は前回の 行×列 が大きい物（実績の無い物はさらに先）から少しずつずらして起こし、材料が失敗した物は先に落とした物を名指しして走らせず、輪は登録の早い物の待ちを解く。手元の対象は別の実行・別の PC の材料を待ち（待ちきれなければ走る）、走っている間の手動の実行は同時に流す数（cap）まで合流させ、中止は子ごと止めて中断として残す。Python と違い手元の対象もワーカー（段 5c の local）で流すので、スレッドを分けずに1本の輪（tick）で回す。画面の状態は _publish_locked と同じ鍵。まだ使わない（実行の切り替えは 5e）。偽のワーカーで順序・失敗の連鎖・重い順・同時数・合流・輪・中止・材料の待ちを確かめる（tests/test_rust_runner.py） | 2.38.0 |
| 5d-4 | RNE 単位の控え（runs.rs: record_rne_run〈時間帯・曜日・PC の名前・CPU の数・分け方・内訳。RNE ごとに直近 2000 件〉・save_column_cache〈列名が取れなかったら書かない〉・save_rne_timing〈実行・保存がどちらも 0 なら書かない〉と、その鍵〈実体の道を OS の流儀で揃えた字〉・指紋〈更新日時のナノ秒・大きさ〉）。黒板は RNE が終わるたびに Python と同じ条件で書く（実績は成否とも、列名は成功して持ち帰ったとき、所要時間は成功して分割していないとき）。材料の関係（joinplan::dependencies: 結合マスタの材料を、どの対象が作るか。持ち主の表は /api/join-order と共有）。クエリ（mquery）の材料は M の式を読むので、クエリの対象が入る実行は段 6 まで Python へ回す。CPU の数は Windows が GetActiveProcessorCount(全部のプロセッサー群)、Linux が /sys の online（Python の os.cpu_count と同じ）（tests/test_rust_runner.py・tests/test_rust_join.py） | 2.39.0 |
| 5e-1 | 実行の指令の待機キュー・知らせ・取り直し（commands.rs: enqueue_command〈有効な対象だけ・並列ライン数を 1〜上限に〉・queue_snapshot〈流している指令を先頭に、合流した対象もその行へ〉・待機キューの消す・動かす・中止で空にする、add_alert〈直近 50 件・中身は 400 字まで〉・知らせの読み出しと既読、schedule_retry〈待つのは 1〜180 分・回数は 0〜5 回。使い切ったら知らせだけ〉・due_retries・retry_view、after_command〈共有先へ反映できなかった対象は成功でも知らせる・中止は失敗として知らせない・取り直すのは自動実行だけで合流した対象は外す〉）。まだ使わない。同じ操作の並びを Python の本物の関数と受け口（execution-queue・alerts・retries・run/cancel）と Rust に当てて答えを比べる（tests/test_rust_commands.py）。受け口とスケジューラーを移して実行を切り替えるのは 5e-2（予定実行が Python の待機キューへ積むので、受け口だけ先に移すと実行役が2つになるため、元の 5f と合わせる）。2.40.1 で Python に足した「待機キューに並んだ手動の指令を、走っている実行へ毎秒合流させる」（app.absorb_waiting・command_absorber）も 5e-2 で一緒に移す | 2.40.0 |
| 5e-2a | 実行の受け付けと流す役（runner.rs: enqueue〈手動はまず走っている実行へ合流〉・absorb_waiting〈並んだ手動の指令を先頭から空きしだい合流。追い越さない〉・dispatch_one〈指令を1つ最後まで流して after_command〉・process〈状態の初め・材料を作る側を先に〈order_jobs〉・RNE があれば接続情報〈置き場 → symnavim.conf〉を読み、無ければ NO_LOGIN_MESSAGE で止める・黒板〈board.rs〉を輪で回し、画面の状態へ写す・材料の待ちは別の実行と予定〈lane::wait_reasons〉〉・finish_batch〈正常終了・N件失敗しました・中断されました の言い方〉・cancel・enqueue_due_retries）。受け口・流す役・見張りが同じ持ち物（State）を見る。鍵の順は 状態 → 黒板 に揃え、黒板を握っている間（tick の中）は状態の鍵を取らない。Power Query の対象が設定にあると材料の関係を決められないので引き受けない（切り替えの段で Python へ回す）。まだ使わない。偽のワーカーで、正常終了・1件ずつ入れた実行の合流・自動実行の失敗と取り直し・接続情報なし・中止・Power Query を確かめ、わざと壊して落ちることも確かめた（tests/test_rust_run.py） | 2.41.0 |
| 5e-2b | 予定実行の巡回（scheduler.rs: schedule_key〈毎日・平日・毎月〈-1 は月末〉・日付・一定間隔〈区切りの番号。その PC の時刻帯〉。予定時刻からの猶予〈最低 1 分〉のうちは同じ鍵〉・tick〈再開の時刻が過ぎた一時停止を解いて知らせる・取り直しを先に〈schedule-retry:回数〉・鍵を進めて時刻が来た対象をまとめて1つの指令に〈schedule-batch:件数〉・一定間隔は初めて見た区切りを済んだことに・一時停止中は飛ばして鍵だけ進める〉・missed〈実行中に猶予の切れた予定〉・予定の状態の読み書き）。runner.rs の取り直しの入れ方を Python と同じ schedule-retry:回数 に直した（5e-2a の enqueue_due_retries を巡回へ移した）。まだ使わない。同じ写しに同じ順で巡回・取り直し・一時停止・洗い出しを当てて Python と答え・待機キュー・予定の状態・知らせを比べ、ルールの鍵は 17 通り × 9 時刻 × 猶予 2 通りで比べる。わざと壊して落ちることも確かめた（tests/test_rust_scheduler.py） | 2.42.0 |
| 5e-2c-1 | Rust の実行役を Python が知る土台。実行役が Rust のとき（DATARELAY_RUNNER=rust）だけ働き、既定では何も変わらない。(1) 実行の様子: Rust が run_state.json〈running・pending・completed・total・at〉を変わるたびに、待つ間も 2 秒おきに書き（runner.rs publish_state）、Python が app.run_active() で読む。再開の保留・ログの付け替えと削除の拒否・記録の付け替えの拒否・常駐の判断・通知領域の文言が、この1つの関数を通る。更新が 30 秒止まれば窓が落ちたとみて走っていないことにする。置き換えの瞬間に読めない Windows の共有違反は、短く待ってやり直す。(2) 知らせ: Python が積んだ知らせ〈新しい版が配られた・既定の設定を入れた〉を spool〈alerts_spool.jsonl〉へ足し、Rust が名前を付け替えて取り込む。(3) 材料の関係: 流す対象だけで引く〈Python も流す対象だけ見る〉。Power Query の対象は、材料の場所を lib/api_worker.py の query_inputs に聞く〈同時に起こして待つ〉。流せない・空きが無いあいだは、聞くワーカーを起こさない〈待つ間じゅう Python を起動し続けない〉。合流の計画は状態の鍵を握らずに立て、確定だけ鍵の中で行う。(4) 実行役が Rust のとき Python は、実行を流す係を起こさず、予定の巡回はログの付け替えだけにする。5e-2a の「Power Query があると引き受けない」を、ワーカーに聞く形に改めた。まだ窓には載せない（5e-2c-2）。Python の試験〈tests/test_external_runner.py〉と Rust の試験〈tests/test_rust_run.py〉で、わざと壊して落ちることを確かめた | 2.43.0 |
| 5e-2c-2 | Rust の実行役を窓に載せる（DATARELAY_RUNNER=rust のときだけ。既定は Python のまま）。(1) 受け口（serve.rs）: POST /api/run・/api/run/<job_id>・/api/run/cancel・GET /api/execution-queue・DELETE と POST …/move・GET /api/status・GET /api/alerts・POST /api/alerts/ack・POST /api/retries/cancel。実行役を載せていなければ Python へ回す。載せているのに Python へ回ると、流す係のいない待機キューに黙って積まれて消えるので、Python の enqueue_command は断って理由を返す。(2) 裏の係（runner.rs spawn_background）: 実行を流す係・予定の巡回〈3 秒あと、15 秒おき。実行中は見送り、手が空いたところで猶予切れを知らせる〉。(3) 終わる前の後始末（prepare_exit）: 待機キューを空にし、予定を受けず、走っていれば中断してワーカーごと止め、止まるまで待つ。窓の終了・開き直しが Python の後始末より先に呼ぶ。(4) 作業の置き場（staging_folder）: ASCII で書ける場所を順に探す〈C:\ の直下を本人だけにする手当ては未移植〉。(5) 合流の瞬間に画面の状態へ反映、手元のラインの札を「終了」に直す〈Python の手元のラインは抜けるとき書く〉。同じ設定の写しへ、何も走っていないときの 12 件の問い合わせを Python と Rust に当てて答えを比べ、本物の手元の対象を1件流した締めの状態〈鍵の集合・値〉も比べる〈食い違いを1つ見つけて直した〉。窓なしの口〈datarelay-core answer〉に実行役を載せられる〈tests/test_rust_serve.py〉。本物の窓の自己診断に rust・rust-close の型を足した | 2.44.0 |
| 5e-2d | Rust の実行役を既定にする。窓の runner_wanted を、DATARELAY_RUNNER=python のときだけ偽にする〈既定は Rust〉。中身を起こすときに同じ値を渡す〈sidecar.rs〉。窓なしの Python〈python app.py・試験〉は、窓が値を渡さないので従来どおり Python。自己診断の full・close・restart・local・update は既定の実行役で流れ、rust・rust-close は指定なし〈既定〉で確かめ、python の型で退避口〈窓は実行役を起こさない〉を確かめる。**未確認**: 実機の Navigator（RNE）での実行・Windows の共有違反・C:\\DataRelayWork の手当て・py ランチャーの引数をワーカーへ渡すこと | 2.45.0 |
| 5f-1 | ログの付け替え・空にする・行の削除をRustへ（POST /api/log/clear・rotate・delete-lines・delete-old。実行役が Rust のときだけ。載せていなければ Python）。**前提の整理**: Python が app.log を開いたまま書く〈logging.FileHandler〉と、窓が付け替え・書き直しをするとき Windows が断る。そこで Python の書き方を、書くたびに開いて閉じ、1回の書き込み〈O_APPEND〉で足す形〈navi_log.AppendHandler〉に変えた〈Rust の applog.write は元から同じ形〉。実行中は 409〈runner.is_running〉。読めない入力〈days が文字・lines が文字列でない〉は Python へ回して同じ答え〈500 など〉にする。違い: Python は付け替えの前に、省略で溜めた最後の1行を書き出す〈flush_log〉。Rust は Python の中身に触れないので、その1行は付け替えのあとの新しい app.log に出る。試験: tests/test_log_handler.py〈掴みっぱなしでないこと・並列で行が混ざらないこと。FileHandler へ戻すと落ちる〉、tests/test_rust_logedit.py〈同じ見本の写し2つへ同じ問い合わせを当てて答えと置き場を比べる。比較を逆にする・押し出しを1つ誤る変異で落ちることを確認〉。**未確認**: Windows での付け替え〈CI の Windows で、開いて閉じる形でも他のプロセスが書く最中に名前を変えられること〉 | 2.46.0 |
| 6-1 | M 言語の処理系を Rust へ移す（段 6）。第1回は字句解析〈desktop/core/src/mlang/lex.rs。navi_m.tokenize・_read_text・_read_number・_text_escape〉。**字の仕分け**: Python の isalpha・isdigit・isdecimal・isnumeric・isalnum・isspace・unicodedata.category〈Mn・Mc・Pc・Cf〉は Rust 標準と対象の範囲が違う〈上付きの数字・一部の結合文字など〉ので、Python から表を生成して持つ〈desktop/tools/gen_pychar.py → pychar_tables.rs。Python 3.12・Unicode 15.0〉。数字は NFKC のあと int() が読む値まで表にする〈⑴ のように読めない字は表に入れず ValueError と答える〉。**数**: 整数は i64 に収まらなければ桁の字〈Python の bigint〉、小数は 2^53 未満の整数なら整数にそろえる〈navi_m.num〉。位置は字〈コードポイント〉の番号。#(D800) のようなサロゲートは Rust の字で表せないので Unsupported〈Python へ回す〉。試験: tests/test_rust_mlex.py〈全コードポイントで表を比べる・手書きの式 129 件・無作為な式 6000 件で字句と誤り〈文・行・桁〉を比べる。連結記号を外す・2^53 の境界をずらす変異で落ちることを確認〉。まだ誰も使わない〈次は構文解析〉 | 2.47.0 |
| 6-2 | M 言語の構文解析をRustへ〈desktop/core/src/mlang/parse.rs。navi_m.Parser 全体: 文書・section・式・演算子の優先順位・関数・let・if・try・フィールド・項目・射影・リスト・レコード・型〉。式の木は Python の tuple の木と同じ並びで持つ〈Node::to_json〉。位置〈let のステップの範囲・section の式の文字と始まり〉は字〈コードポイント〉の番号。深い入れ子〈300 超〉は Python の RecursionError に当たるので Unsupported〈Python へ回す前提〉。**Python の不具合を直した**: type nullable Int64.Type が、全体で共有している名前の型〈_NAMED_TYPES〉を書き換え、あとの Int64.Type まで nullable にしていた〈複製してから nullable にする〉。試験: tests/test_rust_mparse.py〈手書きの式 330 件・字句の試験の式・字句の部品を無作為に並べた式 8000 件で、木と誤り〈文・行・桁〉を比べる。足し算の記号の取りこぼし・optional という名のフィールドの扱いの変異で落ちることを確認〉。まだ誰も使わない〈次は評価〉 | 2.48.0 |
| 6-3 | M 言語の評価の土台: 値と基本の演算〈desktop/core/src/mlang/value.rs・ops.rs。navi_m の type_name・is_type・equal・compare・sort_key・truthy・_arith・concat・_not・_neg・item_of〈リスト〉・field_of〈レコード〉・project〈レコード〉・_show〉。値は null・真偽・整数〈i128。Python の bigint のうち i128 を超える計算は Unsupported〉・小数・字・リスト・レコード・型。日付・時刻・期間・表・関数・バイナリ・遅延〈Thunk〉は次の段。**Python と同じにしたこと**: 整数と小数は丸めずに厳密に比べる〈2^53+1 は 2^53.0 と等しくない〉。NaN が絡む大小は 0〈Python は a<b も a>b も偽〉。整数どうしの割り算は Python は丸めを1度にするので、2^53 以上は Unsupported。0 で割ると、0/0 と NaN は NaN・正は +inf・負は -inf〈0 の符号は見ない〉。同じ名前のフィールドが重なるレコードは、あとの位置の値〈Python の {n: i}〉。誤りの文は message・reason まで同じ。試験: tests/test_rust_mops.py〈56 個の値の総当たり 3,136 組×〈等しい・大小・四則・&〉と単項・型の判定・x{…}・x[…]・x[[…]]・並べ替え 3,000 件。整数と小数の厳密な比べ・0 で割る向き・レコードの名前の集まりの変異で落ちることを確認。NaN の符号ビットは機械の演算で揺れるので、NaN どうしは同じとして比べる〉。まだ誰も使わない | 2.49.0 |
| 6-4 | M 言語の評価器の本体〈desktop/core/src/mlang/eval.rs・value.rs。navi_m.compile_node・call・error_record・Thunk・Env・MFunction〉。Python と同じ作りで、式の木を「環境を受け取って値を返す関数〈Rc<dyn Fn>〉」に直してから動かす。let のステップとレコードのフィールドは遅延〈Thunk。1回だけ求めて覚える。誤りも覚える。循環は「自分自身を参照しています」〉。誤りは Python と同じく共有の値〈Rc<RefCell>〉で、どのステップ・クエリで起きたかは最初に気づいた let が書く〈MErr.where_text〉。同じ名前のフィールドのレコードは、使わない枝でも compile 時に誤り。meta は右側を直さない。try は式の評価中の誤りも受ける。深さの上限〈40〉を超えると Unsupported〈Python は RecursionError〉。ドットを含む名前〈Table.* など〉は、名前空間の一覧〈navi_mlib 由来〉が要るので Unsupported〈標準の関数の段で〉。ops.rs は遅延を求めてから比べる形に直した〈equal は誤りを返しうる〉。**既知の限り**: Thunk は評価が済むと中身〈環境への参照〉を手放して循環を切るが、使われなかったステップは、その評価が終わるまで環境を持ち続ける〈評価1回ぶんの小さな漏れ〉。試験: tests/test_rust_meval.py〈手書き 242 件・無作為な式 5,000 件で、結果・誤りの文・理由・詳細・ステップを Python と比べる。let を遅延にしない・ステップを書かない・null の or・同じ名前のフィールドを実行時に回す、の4つの変異で落ちることを確認。try の中の誤りを取りこぼす不具合を試験が見つけた〉 | 2.50.0 |
| 6-5 | M の標準の関数を Rust へ〈第1回。desktop/core/src/mlang/library.rs・libnames.rs〉。**登録の仕組み**: Rust の関数〈Native〉は、引数を求めた値で受け、足りない分は null で埋める〈Python の call と同じ〉。別名は同じ関数を指し、誤りの文の頭の名前は最初の名前。Python の例外〈TypeError・ValueError・OverflowError〉は「関数名: 理由」の M の誤りになるので、同じ文を返す。**名前の一覧**: Python の library() の名前 511 件と名前空間 90 件を生成して持つ〈desktop/tools/gen_mlib_names.py。Python 3.12〉。Rust がまだ持たない名前は Unsupported〈Python へ回す〉、Python にも無い名前は Python と同じ誤り〈名前空間なら「まだ使えません」〉。名前を足し引きしたら表を作り直す〈tests/test_rust_mlib.py が見張る〉。**移した物**: 定数〈#infinity・#nan・Number.PI・E・Epsilon・MaxValue・MinValue・±Infinity・NaN〉、Logical.FromText・ToText、Number.Abs・Sign・Sqrt・IsNaN・IsEven・IsOdd・Mod・IntegerDivide・BitwiseAnd・BitwiseOr・Factorial・Power〈整数の冪だけ〉。libm に頼る関数〈Exp・Ln・Log・Sin など。Windows の CRT と結果の最後の桁がずれうる〉と、変換の部品〈navi_mconv〉に頼る関数は、あとの段。**Python の弱点**: Number.Factorial・Power に大きな整数を渡すと、Python は巨大な計算で終わらない〈試験の入力から除いた。Rust は Unsupported〉。試験: tests/test_rust_mlib.py〈名前の一覧が Python と同じ・移した関数を値の総当たり〈最大 1,027 組×関数〉で結果と誤りを比べる。負の数の IsOdd・NaN の Sign・Mod の誤りの文・名前の欠けの変異で落ちることを確認〉 | 2.51.0 |
| 6-6 | M の数の変換と丸めを Rust へ〈desktop/core/src/mlang/conv.rs。navi_mconv の culture・parse_number・to_number・round_number・round_direction・round_toward_zero・_quantize〉。**文字の正規化**: parse_number は文字全体を NFKC にする〈全角の数字・記号を半角へ〉。Rust 標準に無いので unicode-normalization を足した〈Cargo.toml。Unicode の版は Python 3.12 の 15.0 と、この部品の版でずれうる〉。**丸め**: Python の Decimal(repr(x)).quantize と同じ。有効桁 28 に収まらなければ丸めずに元の値を返す〈整数 29 桁・1.23e26 を 2 桁へ、など〉。桁数の絶対値が 100000 を超えると Python は scaleb で落ちるので Unsupported。モードは 0=Up・1=Down・2=AwayFromZero・3=TowardZero・4=ToEven〈x の符号で HalfUp・HalfDown を入れ替える〉。NaN は NaN、±inf は元の値。**文化圏**: 桁区切り・小数点・通貨記号だけ〈日付の書式はあとの段〉。名前が合わなければ言語の頭〈ja・en・de・fr〉、それも無ければ ja-JP。**移した関数**: Number.From・Decimal.From・Double.From・Single.From・Percentage.From、Int64.From 系〈Int32・Int16・Int8・Byte〉、Currency.From、Number.FromText、Number.Round・RoundUp・RoundDown・RoundTowardZero・RoundAwayFromZero。試験: tests/test_rust_mlib.py〈約 5,700 件の呼び出しを Python と比べる。偶数丸め・NFKC・有効桁 28・負のかっこ の変異で落ちることを確認。フランス語の桁区切りの文字を変えても結果は変わらない〈その前に空白がすべて取り除かれる〉〉 | 2.52.0 |
| 7-0 | Python の整理の第1回〈使われていない定義だけ〉。静的な検査〈vulture〉の 493 件のうち、リポジトリ全体〈試験・画面・Rust・文書を含む〉で参照がゼロの物を1件ずつ確かめ、消せる物だけ消した〈plan_grid_split・_spawn_split_parts・SPLIT_FILTER_TOO_LONG_MARKS・BOOK_FORMATS・BOOK_FORMAT_LABEL・MODE_LABEL・RANGE_LABEL・SCOPE_NAMES・navi_m.type_of・navi_mrun._m_name・navi_join の run_recipe の別名〉。検出の大半〈Flask のルート・M の関数表の登録〉は名前で呼ばれる誤検出で、消さない。Rust へ移した処理の Python 側は、回し先〈Rust が答えられない入力〉・退避口〈DATARELAY_RUNNER=python〉・突き合わせの基準として使うので残す。それらを消す段は、最終段〈段 7〉か、基準を「記録した期待値」に置き換えたあと | 2.49.1 |
| 7-1 | Python 側を消す第1回〈版・仕様書の3ルート〉。route_plan に行き先 core-only〈Rust だけが答える〉を足し、GET /api/version・/api/docs・/api/docs/<doc_id> の Python の受け口を消した。生きた Python との突き合わせは、元のファイル〈lib/navi_version.py・仕様書の置き場〉から作る期待値の試験〈tests/test_rust_core_only.py〉に置き換え、改行の統一・存在しない仕様書も確かめる。残り: 設定の写し〈Python が作る app_settings.sqlite3〉の作成を Rust へ移したうえで、それに頼る約50ルートの Python 側を消す | 2.53.0 |
| 7-2 | Python の片付けの根拠を測る〈Python へ回った問い合わせの記録〉。窓が Rust で答えなかった /api/ の問い合わせを、行き先ごとに数えて app.log へ残す〈`FALLBACK_TO_PYTHON method=GET route=/api/x kind=unported\|passed count=N`。unported は表に無いルート、passed は表にあるルートが Rust では決められないと回した物。最初の 1 回と、その後は 100 回ごと。数える行き先は 500 種まで〉。集計は desktop/tools/fallback_report.py〈実際に Python へ回ったルート・移したのに回った物・まだ Python が受け持つのに一度も出なかった物〉。**使い方**: 利用者の PC で何日か使ったあとの app.log〈と app.log.1 など〉を渡す。**使い道**: 「passed」が出たルートは、Rust が決められない形が実際に起きたので、その形を移すか、Python を残す。「出なかった」ルートは、消す候補〈これだけでは消す根拠にしない〉。Python の静的な未使用の検査〈名前で参照されない関数・クラス。デコレーターつきを除く〉は、本番から参照の無い物が 6 件・48 行だけで、片付けの本体はルートの Python 側である。突き合わせ: tests/test_fallback_report.py〈記録の読み方・プロセスごとの数え直し・表との突き合わせ〉・routes.rs の単体試験〈未移植と回しの見分け・100 回ごと・上限〉 | 2.93.0 |
| 7-3 | 実行の記録の書式を Python と同じに直す・起動画面の文言から Python を外す〈利用者のログで気づいた不備〉。**記録**: Rust の実行役が書く COMMAND_QUEUE_ENQUEUE・START・JOIN・JOIN_WAITING と、取り直しの RETRY_* の行が、対象の名前を Rust の内部の書式〈`jobs=Array [String("A")]`〉・id を引用符つきで書いていた。Python と同じ `jobs=[\'A\']`・`id=<素の字>` にし、Python にある `lines=`・`into=`・`trigger=`・`remaining=` も足した〈tests/test_rust_serve.py が書式を見張る〉。**起動画面**: 駅の名前「Python を探す」を「実行環境を探す」に、窓が送る詳細の文〈Flask・Python〉から名前を外した。実体の場所は画面に出さず、記録〈desktop.log の BACKEND_RUNTIME〉に残す。止まったときの説明〈Python を入れてください〉は、いまも Python が要るので残す〈Python を外す段で、駅ごと無くす〉。**方針の決定〈利用者〉**: Python と同じ文面を作れない入力〈壊れた JSON・画面が送らない形〉は、Python の例外の文を再現せず、Rust の一般的なエラーで返す。Python を外す段で、回し先〈Pass〉を Rust の一般的なエラーへ置き換える | 2.94.0 |
| 7-4 | 並べて比べる〈実機での確かめ。「完全な Rust 化」の土台〉。利用者の PC で `DATARELAY_SHADOW=1` で起動すると〈desktop/tools/shadow_on.cmd で入れ、shadow_off.cmd で止める。DataRelay を開き直すと効く〉、窓が Rust で答えた**読み取りだけ**の問い合わせ〈GET と、プレビュー系の POST。保存・取り込み・実行・消去は比べない〉を、別の糸で Python にも聞いて、答えを比べ、結果を app.log へ残す〈`SHADOW_MATCH route=… count=N`・`SHADOW_DIFF route=… count=N path=$.a rust=… python=…`。最初の 1 回と 100 回ごと、食い違いは最初の 5 回と 100 回ごと〉。画面の答えは待たせない〈待ちの列は 64 件まで。いっぱいなら、その回は比べない〉。**誤検出を避ける**: 食い違ったら 400 ミリ秒おいて両方に聞き直し、2 回目も違うときだけ食い違いにする〈保存してすぐ消すなど、答えが遅れるあいだに状態が変わった物を除く。手元の窓の試験で実際に出た〉。測った時間〈elapsed・timing など〉・鍵の並び・1 と 1.0 の書き方は違いに数えない。読むたびに変わる物〈記録・状態・待機キュー・知らせ〉・書き出し・Python 側を消した〈core-only〉ルートは比べない〈tests/test_fallback_report.py が core-only の揃いを見張る〉。集計は desktop/tools/fallback_report.py の「4. 並べて比べた結果」。**使い方**: 利用者の PC で何日か使い、app.log を渡して集計する。食い違いが 0 のまま十分な回数を重ねたルートは、Rust を既定にしてよい根拠になる。Navigator の DLL・RNE の Rust 版も、この道で確かめる。手元の窓〈Linux〉の自己診断では、25 ルートが一致〈食い違い 0〉。selftest_runner.py は DATARELAY_SHADOW=1 のとき、比べた記録を出す | 2.95.0 |
| 7-5 | Navigator API を呼ぶ Rust の層〈段 N1a。「完全な Rust 化」の Navigator 側の土台〉。**偽の DLL**〈desktop/fakenavi。cdylib。SymNaviA.dll と同じ名前の関数を `extern "system"` で公開し、決まった答えを返して、呼ばれた順序と引数を FAKENAVI_TRACE に 1 行 1 件の JSON で記録する。パスワードは伏せる。ログオンは利用者 ok・パスワード pw だけが通る／RNE は実在すれば開ける・broken を含む名前は CATALOG の失敗・silent を含む名前はサーバーのメッセージが空の失敗／実行は 3 行・2 列／保存は見出し＋受け取った行／打ち切りは、受け取った分だけを書く〈マニュアル 5.3.6〉〉と、**Rust の読み込み層**〈desktop/core/src/navi.rs。libloading で名前から引く。Python の NavigatorApi と同じ操作〈セッションを開く・閉じる／RNE を開く・閉じる／実行／1 行だけ受けて見出しを得る／転送せず実行／打ち切り／行数・列数／CSV・TXT・XLSX・XLS の保存〉・同じエラーの文〈rc・名前・サーバーのメッセージ。メッセージが空なら「(なし)」。16 進の負数は Python と同じ `-1`〉。文字は ANSI〈Windows は OS のコードページ＝Python の mbcs。それ以外は cp932〉で、直せない字は失敗〉。**突き合わせ**: tests/test_rust_navi.py が、Python の NavigatorApi と Rust を同じ偽の DLL へ向けて、同じ操作の並びを流し、呼び出しの順序と引数・操作ごとの結果と失敗の文・保存したファイルの中身を比べる〈毎回新しいプロセスで流す。偽の DLL の世界はプロセスごとに新しい〉。CI の Windows では、偽の DLL が本物の `.dll` になり、Python の WinDLL〈Windows の呼び出し規約〉で読まれる。変異試験 11 件を検出〈1 件は最初の試験データでは生き残り、メッセージが空の失敗を足して検出〉。**まだ**: 管理ポイント・期間・データ項目・列分割・行の条件〈N1b・N1c〉・診断〈DLL を探す・調べる。N2〉・抽出〈N3〉。実機の確認は、これらを使う窓を DATARELAY_SHADOW=1 で起動して並べて比べる | 2.96.0 |
| 7-6 | 時間型の管理ポイントと期間を、Navigator API の Rust の層へ〈段 N1b-1。**navi/cp.rs**〉。移したもの: `get_time_control_point`〈名前で 条件→表側→表頭 の順に探す・名前なしは時間フィールド、それも無ければ RNE の時間型から単位に合う物を選ぶ〉・`list_time_control_points`・`control_point_by_place`・`pick_time_point`・`get_name_cp`・`get_period`・`change_period`・`apply_period`〈変える前と後を読み戻す〉。**出力文字列の読み方**〈`_out_string`/`_decode_out`/`_plausible`/`_readable_span`。DLL は名前や期間に、自前の領域のアドレスを書くことも、渡した入れ物へ直接書くこともあり、形だけでは見分けられない。ポインタらしい形で、その番地が実際に読めて、中身が名前として通るときだけポインタとして読む。読めない番地を読むとプロセスごと落ちるので、読む前に読める範囲を確かめる〈Windows は VirtualQuery・Linux は /proc/self/maps〉。メモリの読み方は差し替えられる〈`Mem`〉ので、判定だけをバイト列で突き合わせられる〉。**文字コード**は `Codec`〈書く・読む・厳密に読む〉にまとめた。Python の cp932 は単独の 0x80・0xA0・0xFD〜0xFF も読む〈U+0080・U+F8F0・U+F8F1〜U+F8F3〉が、encoding_rs は失敗にするので、その 5 つだけ合わせた〈最初に「読めない」と思い込んで外していたのを、突き合わせで見つけて直した〉。試験: 偽の DLL に管理ポイントを足し〈名前の返し方はポインタ・バッファ・書かない・制御文字入りの 4 通り／期間は from がポインタ・to がバッファ／RNE の名前で 時間フィールドあり・時間型なし・条件欄に時間型が 2 つ〉、操作の並びを両方へ流して答え・失敗の文・呼び出しの順序と引数・記録を比べる。判定は約 1,600 件のバイト列〈バッファ形・ポインタ形・乱数〉、選び方は約 1,500 件を Python と突き合わせる。ミューテーション 22 個を入れて、21 個を検出、1 個〈rc が OK でハンドルが 0 のときの扱い〉は偽の DLL にその場面が無く生き残ったので、場面を足して検出するようにした。カテゴリ・行の条件〈N1b-2〉、データ項目・列分割〈N1c〉は次。 | 2.97.0 |
| 7-7 | 管理ポイントのカテゴリと、行分割の絞り込みを、Navigator API の Rust の層へ〈段 N1b-2。**navi/cat.rs**〉。移したもの: `reload_categories`〈全値型は読み込むまで 0 件。通る形を順に試し、NAVI_ERROR_OVER8000 は形の問題ではないので打ち切る〉・`category_number`・`list_categories`〈名前として通らない値は飛ばす〉・`probe_category_prefix`・`list_control_points`〈カテゴリも読む。一覧にできない軸は先頭一致で読めるかを 1 回だけ確かめる〉・`axis_categories`・`control_point_handle`〈場所と並び順で引き当て、名前が食い違うときだけ名前引き〉・`apply_row_categories`〈4 つの渡し方を、確からしい順に試して、通った形を持ち帰る。最後の片が、調べたときに無かった値を引き取る〉・`change_condition_cp`・`apply_row_period`。試験: 偽の DLL に、全値型〈支店・明細番号・備考・状態〉と、絞り込みの通り方が違う軸を足し〈支店=まとめて・得意先=区切りなしの 1 件ずつ・備考=条件指定だけ・区分=どれも通らない〉、操作の並びを両方へ流して、答え・失敗の文・呼び出しの順序と引数を比べる。ミューテーション 30 個を入れて、27 個を検出、3 個〈読み込めなかった文・月度か年月日かの判定・条件指定の target〉は場面が足りず生き残ったので、場面を足して検出するようにした〈検出は計 30 個〉。**直した欠陥**: 文字列を読むとき、領域の終わりまで〈最大 4096 バイト〉を一括で写していたため、読む先が自分のヒープだと、写し先に新しく確保した領域が写し元の範囲と重なりうる。最初の NUL までを 1 バイトずつ読む形に直した〈Python は先頭の NUL までしか使わないので、答えは同じ〉。データ項目・列分割・行の条件〈N1c〉は次。 | 2.98.0 |
| 7-8 | データ項目・列分割・条件の差し替えを、Navigator API の Rust の層へ〈段 N1c。**navi/di.rs**。これで Navigator API の呼び出しの層は、Python の NavigatorApi と同じ範囲がそろった〉。移したもの: `list_data_items`〈データ→条件の順。名前が読めなかった理由を数えて `di_diag` に残す〉・`get_name_di`・`field_number`・`get_data_item`〈同名は order で指す〉・`remove_data_item`・`classify_columns`・`column_layout`・`apply_column_split`〈1 件でも外せなければ止める。項目間演算に使われている列は、言い換えを付けて知らせる〉・`change_condition_di`〈12 引数〉・`get_condition_di`・`change_cond_period`・`cond_period_forms`〈日付の書き方 5 通りと、以降・以前を期間で渡す形。同じ形は 1 回だけ〉・`apply_cond_period`〈いまの条件を読んで日付の書き方を決め、通る形を順に試し、通った形を持ち帰る〉・`row_condition_forms`・`apply_row_condition`〈条件欄を先に探す〉・`relax_condition`。日付の書き方は、既に移した `period.rs`〈parse_date・format_like〉を使う。試験: 偽の DLL に、データ項目〈売上・数量・単価／受注日・営業所・区分〉と、条件の通り方が項目ごとに違う場面〈受注日=0 埋めの日付だけ・営業所=一致＋キーだけ・区分=下限を含める形だけ・単価=どれも通らない・数量=項目間演算で削除できない〉、項目の数や項目が取れない RNE を作り、操作の並びを両方へ流して、答え・失敗の文・呼び出しの順序と引数を比べる。ミューテーション 44 個を入れて、すべて検出〈最初は 3 個が生き残り、場面を足して検出するようにした〉。**確かめられていないこと**: 「DLL がその関数を公開していない」場合の分岐〈`has` が偽〉は、偽の DLL が全関数を公開しているため、試験が通らない。実機のログと並べて比べる段〈N5〉で確かめる。次は、この層を使う側〈実行・診断・候補探し・分割計画〉を移す〈N2〜N4〉。 | 2.99.0 |
| 7-9 | DLL の探索と素性の判定〈DLL を読み込まない部分〉を Rust へ〈段 N2a。**naviscan.rs**。ルートへの組み込み〈GET /api/navigator-api/requirement・POST search-roots・scan・select〉は次〉。移したもの: `pe_bits`〈PE ヘッダーの machine〉・`pe_exports`〈エクスポート表を読み込まずに解析。名前の終わりが無いものが 1 つでもあれば全体を空にする。壊れて件数が巨大なときは、名前の表が終わりまで来たところで打ち切る〈Python は 0 を読み続けるので、ここだけ意図して違える〉〉・`describe_dll_folder`〈`^(debugdll\|dll)vc(\d+)(x64)?$`。`\d` は Unicode の 10 進数字〉・`dll_requirement`・`required_runtime_dlls`・`missing_vc_runtime`〈Windows だけ〉・`is_network_path`〈UNC・`\\?\UNC\`・割り当てたドライブ〈Windows の GetDriveTypeW〉〉・`dll_refusal`・`default_search_roots`・`scan_dll_roots`〈名前ではなくファイルで探す。深さ `max_depth` のフォルダーの中のファイルまで見る〉・`candidate_dlls`〈手動指定の DLL を最優先、使えるローカルの DLL があれば共有側に触れない〉。bit 数は「DLL を読み込むプロセスの幅」〈Python では Python の bit 数・Rust の窓では窓の bit 数。実機はどちらも 64 bit〉。試験: 合成した PE〈正常・32bit・arm64・壊した形・乱数で壊した 300 件〉と、DLL を置いた木〈64bit・32bit・壊れた物・深い所・大文字小文字違い・同じ場所の別の DLL〉を、Python と Rust の両方へ流して比べる。ミューテーション 36 個を入れて、すべて検出〈最初は 4 個が生き残り、場面を足して検出するようにした。うち 1 個は、Python が `Path('A/.')` を `A` に正規化するのに Rust が `A/./…` のまま扱っていた実際の食い違いで、直した〉。**確かめられていないこと**: Windows でだけ動く部分〈ドライブがネットワークか・Visual C++ ランタイムの有無〉は Linux で試験できない。Windows の CI と実機で確かめる。 | 2.100.0 |
| 7-10 | Navigator API の探索の 4 ルートを Rust へ〈段 N2a-2。**navidiag.rs**〉。GET /api/navigator-api/requirement〈どの DLL が要るか・探す範囲〉・POST search-roots〈範囲と深さを保存。深さは 1〜6 に収め、読めなければ 3。`credential_status` は消す〉・POST scan〈範囲を歩く〉・POST select〈選んだ DLL の道を保存し、診断の覚え〈runtime/api_diagnostic_cache.json〉を消す〉。DLL は読み込まない〈読み込む GET /api/navigator-api-status は、落ちたとき中身ごと消えないよう別のプロセスで読む仕組みが要るので、N2b で移す〉。Python へ回す本文: 辞書でない本文・並びでない `roots`〈字・辞書〉・入れ子の値・巨大な深さ・字でない `path`。試験: 同じ設定の写しを 2 つ用意し、28 件の問い合わせを Python と Rust へ流して、答えと設定の中身を比べる〈`elapsed` は測った値なので比べない〉。**確かめられていないこと**: Windows 固有の道の扱いは、Linux で試験した範囲のみで、CI で確かめる。 | 2.101.0 |
| 7-11 | Navigator API の診断の結果の解釈を Rust へ〈段 N2b-1。**navistatus.rs**〉。`dll_diagnostic_issues`〈画面に出す問題の一覧。必要な DLL を先頭に置き、見つからない・bit 数が合わない・読み込めない・ランタイム不足・公開関数の件数を足す〉・`api_readiness`〈使えるか・何が足りないかの 5 項目〈本体・bit 数・ランタイム・必要な関数・探す範囲〉の判定。画面は同じ判定をそのまま出す〉。辞書を受けて辞書を返すだけの関数なので、ルートへの組み込みは N2b-2〈DLL を読み込む別のプロセス・診断の覚え・GET /api/navigator-api-status〉で行う。試験: 乱数で作った 3,000 件〈探した結果 0〜4 件・bit 数 16/32/64/128・公開関数・必要な条件〉を Python と Rust へ流して比べる〈Python の側は、navi_diag.py から 2 つの関数をソースのまま取り出して動かす。アプリ本体を読み込まない〉。ミューテーション 32 個のうち 31 個を検出〈最初は 1 個が生き残り、bit 数の入力を足して検出。残る 1 個は到達できない分岐の同値変更〈読み込めていないとき、本体の項目は必ず warn か ng になるので、「原因を特定できませんでした」は Python でも出ない〉〉。 | 2.102.0 |
| 7-12 | Navigator API の状態の診断ルート（GET /api/navigator-api-status）を Rust へ〈段 N2b-2。**navidiag.rs**〉。診断結果の覚え〈署名つき・失敗は 30 秒だけ・探し方を変えれば無効〉・失敗したときの組み立て〈候補の DLL・エクスポート表をファイルから読む〉・問題の一覧・準備状況・記録の行を Rust が受け持つ。DLL を読み込む作業は Python のワーカーのまま〈Python 撤去の段で Rust の読み込みへ置き換える〉。本物のワーカー（失敗）と決まった結果のワーカー（成功・異常終了）で Python と突き合わせ、変異試験で覚えの期限・探し方・署名・?full=1 を確かめた。Windows で実際に DLL を読み込む道は手元では確かめていない | 2.103.0 |
| 7-13 | RNE の配置を読む 2 ルート（POST /api/rne-shape・POST /api/period-targets）を Rust へ〈段 N3a。**rnelayout.rs**〉。RNE を cp932 の行に分け〈NUL は '|'〉、物の番号・名前・配置表（LDT・LRT・LCT・LWT）から表側・表頭・データ項目を、条件欄（LDDO）から日付の項目・値・範囲の形を読む〈lib/navi_crosstab.py の read_rne_layout・read_conditions・describe〉。Python の `isdigit`・`int` が受ける Unicode の数字は Rust で同じに決められないので Python へ回す。見本と変異 300 通りで突き合わせ、変異試験 28 件のうち 23 件を試験が検出（試験を足して増やした）。残りは、同値の変更 4 件〈行の端の添字 2 件・値の前後の空白を落とす所・必ず真になる比較〉と、ビルドできない変更 1 件 | 2.104.0 |
| 7-14 | ユーザーの置き場を変える POST /api/users-root を Rust へ〈段 R1。**usersroot.rs・release.rs**〉。置き場に届くか〈`navi_release.reachable`。3 秒・1.5 秒で打ち切る〉・置き方〈installed・app・dev〉の判定を足し、値をプロファイルの下なら `%USERPROFILE%` へ直して保存、いまあるユーザーのフォルダーを新しい置き場へ写し〈あちらに無い分だけ〉、`config\install.json` の `users_root` を書く。見る側の GET は前から Rust〈places.rs〉。試験ごとに小さなアプリの場所と置き場を作って Python と突き合わせ、変異試験で届くか・同じ場所か・写す条件・dry・開き直しを確かめた〈生き残りは、Linux では変わらない `%USERPROFILE%` の直しと、起きない失敗の分岐〉 | 2.105.0 |
| 7-15 | 置き場の既定の設定を読む 2 ルート（GET /api/defaults・GET /api/defaults/offer）を Rust へ〈段 R2。**defaults.rs**〉。置き場の `defaults\`〈manifest・部分ごとの JSON・settings・rne〉を読み、件数と名前・共通設定の項目・書いてはいけない理由・手元の印・手元の登録の名前を返す。起動時の 3 択は、聞かない場合〈種類なし・既定なし・答え済み・手元が空〉だけ Rust が答え、3 択を出す場合は Python へ回す。持ち出しの部分ごとの中身を作る処理を共通の関数にし〈bundle.rs の part_payload〉、持ち出しと同じ物を使う。変異試験 25 件で確かめ、生き残った 4 件は試験を足して検出 | 2.106.0 |
| 7-16 | 置き場の既定の設定を書く 3 ルート（POST /api/defaults/save・remove-items・delete）を Rust へ〈段 R3。**defaultswrite.rs**〉。今の設定から選んだ項目で既定を作る〈対象は名前で選び、対象が使う RNE は一緒に入れて `.\rne\<名前>` に直す。同じ名前の別の RNE は `_2`〉・項目の取り外し〈対象を外すと予定と使われなくなった RNE も外す〉・削除。置き場へは、途中のフォルダーへ書いてから名前を替える〈失敗したら元へ戻す〉。作ったPCは手元の印 `data.json` の `ack` を更新する。変異試験 20 件のうち 18 件を検出〈残りは、結果が変わらない 2 件〉 | 2.107.0 |
| 7-17 | 開き直してよいかの判定と、既定の 3 択の判定を Rust へ〈段 R4。**restart.rs・defaults.rs**〉。`GET /api/release/restart-check`〈実行中・実行キューの待ち・分け方を試している最中・版を置いている最中の順で断る〉と、`GET /api/defaults/offer` の 3 択を出す場面〈既定と手元の仕分け: 同じ・違う・既定だけ・手元だけ。id・書き出した時刻・古い書き方の抽出期間は見ない。RNE は sha256〉。分け方を試している最中・版を置いている最中は Python が持つ状態なので、窓が Rust から中身へ聞ける口〈`Core::set_peer`〉を足し、Python 自身の `/api/background-tasks`・`/api/release/progress` で知る〈Python を外す段で Rust 自身の状態に替える〉。変異試験 11 件のうち生き残った 4 件は試験を足して検出 | 2.108.0 |
| 7-18 | 既定の設定を手元へ当てる POST /api/defaults/apply を Rust へ〈段 R5。**defaultsapply.rs**〉。3 つの当て方〈overwrite＝add+change・add＝add・keep＝何もしない〉で、当てる前に手元の設定の控え〈`data\backup\<時刻>-<当て方>`。マスターの DB と RNE。10 個まで〉を取り、読取マスタ・結合マスタ・クエリ・対象・予定・共通設定・RNE を名前で突き合わせて当てる。差分追加は足した対象の予定だけ。手元の印に `ack`・`lastMode`・`pending` を残す。共有の設定を手元へ移す migrate は Python へ回す。取り込みの部品〈jobs_import・merge_jobs・merge_schedules・masters の取り込み〉は持ち込みと共通。変異試験 20 件のうち 18 件を検出〈残りは結果が変わらない 2 件〉 | 2.109.0 |
| 7-19 | 配布の ZIP を検めて版として置く 3 ルート（POST /api/release/inspect・publish・GET /api/release/progress）を Rust へ〈段 R6。**releasepub.rs**〉。ZIP の頭〈lib/navi_version.py のあるフォルダー。浅い順〉を決め、置き場・PC ごとの物〈install・local・update・data・versions・fleet・defaults〉と SKIP〈__pycache__・.update・.git〉・危ない道を外し、欠かせない物と版の字を確かめて、`versions/.<版>.<pid>.tmp` へ書いてから名前を替える〈sha256 は写しながら数える。目録は manifest.json〉。置く作業は裏の糸で、進み具合は問い合わせて読む〈Rust で置いた物だけ Rust が答え、無ければ Python〉。ZIP は既存の最小の部品〈保存・deflate〉で読み、読めない形・壊れた ZIP は Python へ回す。開き直してよいかの判定〈restart.rs〉は、Rust が置いている最中も見る。変異試験で、深さの違う頭・同名のファイル・.. を含む道・記録の印・古い書きかけの片付けまで確かめた | 2.110.0 |
| 7-20 | 配る版を決める POST /api/release/set と、置いた版を消す POST /api/release/remove-version を Rust へ〈段 R7。**releaseset.rs**〉。置いてある版〈目録の版が名前と合う物だけ〉から選び、`release.json`〈前の版を控える〉を途中のファイル経由で書き、配る入口〈置き場の直下の DataRelay.exe。同じ中身なら写さない〉と新しい PC へ渡す設定〈install.json〉を置く。置けなかった理由は知らせとして返す〈配る版は決まる〉。決めたあとは、中身〈Python〉の「配る版を読み直す」へ口を通して頼む〈Watch の状態は Python が持つ〉。消すほうは、配る版は消さず、名乗りの新しい順に動いている PC を返す〈epoch が整数でない名乗りは Python へ回す〉。**置き場を変える POST /api/release/dir は Python のまま**〈中身だけが持つ相対パスの基準 navi_paths.set_place を書き換えるため。Python を外す段で、Rust の基準の持ち方と一緒に移す〉。変異試験で、前の版の控え・名乗りの順・版の突き合わせ・読み直しの頼みまで確かめた | 2.111.0 |
| 7-21 | 起動アイコンの 3 ルート（GET /api/shortcut・POST /api/shortcut/make・POST /api/shortcut/decline）を Rust へ〈段 R8。**shortcut.rs・shortcut_win.rs**〉。決め方〈どの .lnk が「この exe を指す」「古い DataRelay を指す」か・場所ごとの数え方・向け直す場所の絞り込み・使われていない名前〈DataRelay.lnk → DataRelay (2).lnk〉・断りの覚え方〈local\runtime\shortcut.json〉・指す exe の決め方〈dev＝作らない／installed＝写しの exe／それ以外は DATARELAY_EXE か app の exe〉〉は、シェルを差し替えられる形〈`Shell`〉で持つ。本物の .lnk は Windows の IShellLinkW・IPersistFile・SHGetFolderPathW を直に呼ぶ〈`windows` 0.62。日本語の名前でも化けない〉。試験は、.lnk の中身が行き先の字だけの偽のシェル〈環境変数 DATARELAY_FAKE_SHELL。Python は WindowsShell を差し替える〉で Python と比べ、本物の部品は Windows の CI で、Rust が作った .lnk を Python が・Python が作った .lnk を Rust が読む相互の試験で確かめる。並びにできない where・retarget は Python へ回す。変異試験で、名前の選び方・向け直しの絞り込み・断りの取り消し・引用符・拡張子・並び順まで確かめた | 2.112.0 |
| 7-22 | 配布と更新の画面の全部 GET /api/release/status を Rust へ〈段 R9。**releasestatus.rs**〉。置き場〈local → 共有の設定 → 入れた元 → アプリ。versions を選んだときの直しの理由も〉に 3 秒で届くかを確かめ、読めるときは古い書きかけを片付ける。置いてある版は、目録が名前と合う物だけを数として新しい順に〈1.10.0 は 1.9.0 より新しい。-rc1 のような数でない欠片は 0〉、各 PC の名乗りは新しい順に〈age・stale・outdated〉、紛れた版〈versions\<版>\versions\<別の版>〉、入口と渡す設定、開き直してよいか〈restart.rs〉、起動アイコンを聞くか〈shortcut.rs の offer〉、置いている最中の進み具合〈Rust で置いた物があればそれ、無ければ口で Python に聞く〉を 1 つにまとめる。名乗りの epoch が整数でない・files が数のような、Python の読み方が決まらない形は Python へ回す。**GET /api/release/brief・POST /api/release/check は、Watch〈10 分おきに配る版を読み直す・知らせを 1 回だけ出す状態〉が Python にあるのでまだ Python**。変異試験で、並べ方・先頭の 0・数でない欠片・古い書きかけの片付け・outdated・pending・隠れた版・files の数え方・相対パスの基準まで確かめた | 2.113.0 |
| 7-23 | GET /favicon.ico を Rust へ〈段 R10。**favicon.rs**〉。static\\favicon.ico → static\\favicon.svg → アプリの直下の favicon.ico の順に最初にある物を返し〈Content-Type は image/x-icon・image/svg+xml、Cache-Control は public, max-age=86400〉、どれも無ければ 404〈空〉。読めない物は Python へ回す | 2.114.0 |
| 7-24 | 実行役の設定の読み方を直した〈利用者の「並列が少しずつしか動かない」の報告から〉。`api_worker_stagger_ms`〈ラインを起こす間隔。既定 700 ミリ秒〉と `api_worker_timeout_minutes`〈ワーカーの時間制限。既定 120 分〉は、Python が `int(settings.get(k, 既定) or 0)` と読むので、**キーがあって 0・空・null なら 0**〈ずらさない・無制限〉、キーが無いときだけ既定。Rust は 0 を既定へ戻していた。`num_zero` を足し、偽のワーカーの起動時刻を計る試験〈0 ならほぼ同時・1000 ミリ秒なら 1 秒ずつ〉で確かめる。**今後、設定の数の読み方を移すときは「0 に意味がある設定か」を先に見る** | 2.115.0 |
| 7-25 | **実機の並べ比べで見つかった食い違いを直した**〈利用者の PC の GET /api/machine-paths。「テキストの基本フォルダー」の役割が Rust は required、Python は fallback〉。原因は `paths::is_absolute`〈Windows〉が、`/` で書いた絶対パス〈`D:/data/a.csv`・`//srv/share/a`〉を、`\\` に直さずに根を見ていたこと。pathlib は Windows で `/` を `\\` にそろえてから根を見る。`is_absolute_nt` に直し、Python〈PureWindowsPath〉の判定の表を単体試験にした。診断の突き合わせの試験〈パスの書き方 32 通り〉は、Windows の CI でこの食い違いを再現した。**今後、パスの判定を移すときは、`/` 区切りと UNC の書き方を表にして確かめる** | 2.116.0 |
| 7-26 | RNE の控え一式 POST /api/rne-master と、使えない軸の取り消し POST /api/rne-master/clear-blocks を Rust へ〈段 R11。**rnemaster.rs**〉。設定の写しの表 rne_columns・rne_timing・split_plans・rne_axis_blocks・rne_runs と、軸の調査の控え〈<このPC>\\runtime\\split_baseline\\<RNE名>_<鍵の SHA-1 の前 16 字>\\axes.json〉を読んで、状態〈fresh・stale・none・missing。控えを取った時の更新日時と大きさを、いまのファイルと比べる〉・列・使える軸〈期間・値の数・8000 件以内・条件式の長さ〉・速さ・分け方の割り当て〈実測の速さの大きい順。列・行・行×列〉・使えない軸・実績の集計〈最大 400 件を読み、一覧は 60 件〉を返す。SHA-1 は、使える部品が無いので小さな実装を持ち、既知の値と hashlib で確かめた。**書くのは Python（調べる側）だけ**で、ここは読む〈取り消しだけ書く〉。辞書でない控え・数の job_id は Python へ回す。変異試験 20 件を全部検出 | 2.117.0 |
| 7-27 | 次に実行したらどの形で取るか POST /api/run-split-state を Rust へ〈段 R12。**runsplit.rs**〉。動作〈自動・常に・競争・使わない〉×分け方〈自動・列・行・行×列〉×ライン数〈競争は最低3本で1本を残す〉×XLSX〈自動では分割しない〉×列定義の控え〈なし・古い〉×同名の列〈列を使う形は不可、行分割だけ見る〉×割り当ての控え〈列の顔ぶれ・片数・速さの基準〉×集計表を、保存済みの控えだけで判定する。速さの基準は「常に・競争」では見ない。同点は先に出た物。読めない控え・数の job_id は Python へ回す。変異試験 14 件を全部検出 | 2.118.0 |
| 7-28 | RNE を開いて中身を読み取る処理〈app.py の process_catalog_inspect〉を、Navigator の Rust の層へ〈段 N3b-1。**inspect.rs**〉。読めるのは 管理ポイント〈points・time_points〉・データ項目と分割できる列〈items〉・行を絞れる軸〈axes〉・軸の値〈axis_values〉と、列分割の対応可否。DLL を開く・ログオン・つなぐ部分と、落ちても本体が生き残る別プロセスの仕組みは、呼ぶ側〈次の段〉の仕事。値ごとの件数〈variant_count〉・所要時間の測定〈timing〉は Python のまま。まだどのルートにもつないでいない。試験: tests/test_rust_inspect.py が偽の DLL へ、Python の本物の process_catalog_inspect と Rust に同じ問いを流して答えの辞書を丸ごと比べる〈7 種類の RNE × 読む種類 5 通り × 名前を読む／読まない・既知の列名 3 通り・軸 6 通り × 件数の上限 2 通り〉。変異試験 15 件のうち 13 件を検出。**確かめられていないこと**: 公開関数が無い場合の分岐と、ちょうど 6 値の軸〈偽の DLL に場面が無い〉は、実機の並べ比べ〈N5〉で確かめる。画面のログ行〈ROW_AXIS など〉の文面は比べていない | 2.119.0 |
| 7-29 | 追加のデータソースへつなぐ処理〈connect_data_source。Oracle・SQL Server・RDA・PostgreSQL 系・リソース・認証なし。種類は前後の空白と大文字小文字を無視〉を Navigator の Rust の層へ〈段 N3b-2a。**navi.rs**〉。つなぐ前にセッションが要る。DLL が公開していない関数・分からない種類は、Python と同じ文で失敗する。接続の一覧の組み立て〈data_source_profiles〉も Rust へ〈**inspect.rs**。Oracle の指定が無ければ、Navigator の認証を 1 回だけ流用する指定を先頭へ足す〉。まだどのルートにもつないでいない。試験: tests/test_rust_navi.py が偽の DLL へ 21 通りの接続を流して、答え・失敗の文・呼び出しの順序と引数を比べる〈偽の DLL は Resource・NoAuth を公開していないので、「公開していない」分岐も比べられた〉。接続の一覧は tests/test_rust_inspect.py が 10 通りの保存内容で Python と比べる。変異試験 15 件を全部検出。**確かめられていないこと**: resource_kind が数字でないときの文〈偽の DLL に Resource が無いので、手前の「公開していない」で止まる〉・実機でのつながり方 | 2.120.0 |
| 7-30 | RNE の中身を別のプロセスで読み取る仕組みを Rust に作った〈段 N3b-2b。**inspectrun.rs**〉。**子**〈`--navi-worker <payload.json>`。結果は環境変数 NAVI_WORKER_RESULT の場所へ。終了コードは成功 0・失敗 2。datarelay-core と製品の窓の実行ファイルの両方が入り口を持つ。窓のほうは、入れ替え・前の窓の待ち・窓の錠より前に抜けるので、窓の仕組みに触れない〉: 接続情報を置き場から読む〈無ければ設定の symnavim.conf〉・SymNaviA.dll の候補を優先順に並べ、断る・bit 数が違う・無い物は飛ばして読み込む〈1 つも読めなければ、必要な条件と探した範囲・飛ばした理由を並べた文で失敗〉・セッションを開く・接続の一覧のとおりにデータソースへつなぐ・RNE のあるフォルダーへ移って開く・inspect.rs で読む・RNE とセッションを閉じる〈失敗しても必ず〉。パスワードは payload に書かない。**親**〈run_inspect_worker〉: 子を起こし、時間切れは中止、結果を書く前に落ちたら名前なしで 1 回だけやり直す、2 回落ちたら crashed で返す、作業フォルダーは必ず片付ける。まだどのルートにもつないでいない。試験: tests/test_rust_inspectrun.py が、偽の DLL へ Python の本物の process_catalog_inspect〈DLL を読み込む入り口だけ偽の DLL へ差し替え〉と Rust の別プロセスで同じ問いを流し、答えと呼び出しの順序・引数を比べる。親の側は作り物の実行ファイル〈Linux のシェルスクリプト〉で、結果・やり直し・2 回落ちる・時間切れ・起こせない・片付けを確かめる。変異試験 19 件のうち 18 件を検出〈最初は 6 件が生き残り、場面を足して検出。この過程で、上限の設定が数の字のとき Python は読むが Rust は読まなかった食い違いと、上限が読めない失敗のとき Rust が RNE とセッションを閉じていなかった食い違いを見つけて直した〉。**確かめられていないこと**: RNE のあるフォルダーへ移る処理〈偽の DLL の出力に表れない〉・DLL の探し方の突き合わせ〈Python が Windows でしか動かない。Windows の CI だけが確かめる〉・読み込めないときの OS の文面〈Windows と Rust で違う〉 | 2.121.0 |
| 7-31 | 対象の RNE から時間型の管理ポイントとデータ項目を読む POST /api/period-control-points を Rust へ〈段 N3b-3。**inspectroutes.rs**〉。RNE を開く作業は、窓とは別の Rust のプロセス〈7-30〉。直近の出力ファイルの見出し〈CSV・TXT・SQLite3〉も Rust が読み、読めたら列の控えへ残す〈列分割の割り当てに使う〉。CSV の読み方は Python の csv と同じ〈引用符・区切り・空の行・行の終わり。最初の 1 回分〈8192 バイト〉で決まらない長い見出しは Python へ回す〉、符号化は BOM 付き UTF-8・CP932・UTF-8 の順〈末尾の字が途中で切れていても、見出しが読み終わっていれば誤りにしない〉。**出力が xlsx のときは、子を起こす前に Python へ回す**〈見出しを Rust ではまだ読めない〉。試験: tests/test_rust_inspectroutes.py が、見出し読みを 250 件超〈符号化・引用符・区切り・壊れた並び・長い見出し・SQLite3 の表の選び方〉で Python と比べる。ルートの手前で終わる場面〈RNE の指定が無い・見つからない・接続情報が無い〉は Python と比べる。偽の DLL を通る場面は Rust だけで流して、答えの形・名前付きの数・列の控え・既知の列名で変わる外せる列を確かめる。DLL を通る場面の Python との突き合わせは、Python の NavigatorApi が Windows でしか動かないので Windows の CI だけが確かめる。変異試験 22 件のうち 17 件を検出〈同じ動きの変異 3 件・偽の DLL では起こせない場面 2 件を除く〉。**確かめられていないこと**: Windows の CI での DLL を通る突き合わせ〈初めて動く〉・子が結果を書かずに落ちたときの答え〈親の試験で確かめた〉・写せなかったときの文 | 2.122.0 |
| 7-32 | 列分割の下調べ POST /api/column-plan と、分割の効き目を見積もる計算を Rust へ〈段 N3b-4。**inspectroutes.rs・splitmodel.rs・splitdata.rs**〉。**見積もり**〈splitmodel〉: 固定列と分割できる列のデータ量・1 パートが運ぶ量・分割したときの所要時間の見込み〈縮むのは転送・保存だけ〉・データ量から見た上限〈1 パートあたり最低 0.1MB が下限〉・効果が最大になる分割数〈実測の裏付け・回線の空き・データ量の上限〉・見込みの内訳・錨の列の選び方〈貪欲な集合被覆〉。丸めは Python の round〈表せる値どおり・ちょうど半分は偶数へ〉、float の // と round() の偶数丸めまで同じ。**実測と重み**〈splitdata〉: 実測の試行〈競争・行分割・行×列の回は除く〉・回線の空き・向かない RNE の印を設定の写しから読む。出力ファイルの列ごとのデータ量と埋まりは、CSV・TXT〈csv.reader と同じ読み方。引用符・空の行・\r の行の終わり・項目の長さの上限〉と SQLite3 を 1 回の走査で数える。**ルート**〈inspectroutes〉: 列は 控え → 直近の出力ファイルの見出し の順に入手。分類が控えに在れば RNE を開かない〈無い・取り直し・更新された、のときは別の Rust のプロセスで調べる〉。分類と条件欄の項目を控えへ保存し、保存した控えを読み直してから、見込み・推奨・次に実行したらどの形で取るか〈7-27〉を答える。出力が xlsx のときは Python へ。試験: 見積もりは乱数 2 万件超を Python の同じ関数と比べる。実測と重みは乱数の DB と、符号化・引用符・空の行・行の終わり・長すぎる項目・SQLite の型を変えたファイルで比べる〈この過程で、末尾が字の途中で切れたファイルの符号化の選び方の食い違いを見つけて直し、見出し読みと同じ 1 か所にまとめた〉。ルートは、控えから答える場面を Python と丸ごと比べ、RNE を開く場面は同じ理由で止まることを比べ、偽の DLL を通る場面は Rust だけで流して保存まで確かめる。変異試験: 見積もり 18 件・ルート 15 件を検出。**確かめられていないこと**: Windows の CI での DLL を通る突き合わせ〈初めて動く〉・RNE を開く場面で、出力の分類が空のとき・設定の既定値〈anchor の本数・ラインの数〉の場面・同名の列がある xlsx の出力 | 2.123.0 |
| 7-33 | 行分割の下調べ POST /api/row-split-plan と、行分割の軸を選ぶ規則・候補探しの計算を Rust へ〈段 N3b-5。**rowaxis.rs・rowplan.rs・inspectroutes.rs**〉。**軸を選ぶ規則**〈rowaxis〉: その軸で行を分けられるか〈期間・8000 件超・値の数・条件式の長さ〈9000 字・2500 件〉。使えない理由の文は画面にそのまま出る〉・軸の並べ方〈表側 → 表頭 → 条件〉・決め方 4 通り〈表側の 1 番目・番号・名前・散らばり。空の行がある軸は選ばない・過去に拒否された軸は外す〉。**計算**〈rowplan〉: 出力ファイルから列ごとの値の分布を数え〈CSV・TXT・SQLite3。5000 種を超える列は Python の乱数の標本なので Python が答える〉、軸の散らばり〈いちばん多い値の割合・空の行〉と、分け方の候補を求める〈範囲で区切る列は数字だけなら数として並べる〈18 桁まで〉・値を組に配る列・NaviChangeConditionDI へ渡す引数・良い順に 8 件〉。**ルート**: 軸は別の Rust のプロセスで読み〈ログイン情報が無ければ理由を添える〉、散らばりは出力ファイルを直接〈写しを作らず〉読み、候補は写しを読む。軸の一覧を控えへ残す〈axes.json〉。転送なしの実行で内訳を測る probe は Python へ。試験: 軸を選ぶ規則は乱数 1 万件超を Python と比べる。候補探しは乱数の出力 160 件と、桁数・値の種類の境目・候補の件数の境目で比べる。ルートはログイン情報が無い場面を Python と丸ごと比べ、偽の DLL を通る場面は Rust だけで流して一覧の保存まで確かめる。変異試験 22 件のうち 20 件を検出〈残りは同じ動きの変異 1 件と、出力の列名と一致する軸が偽の DLL に無い場面 1 件〉。**確かめられていないこと**: Windows の CI での DLL を通る突き合わせ〈初めて動く〉・空の行がある軸を「使えない」にする処理〈偽の DLL の軸が出力の列名と一致しない〉・probe | 2.124.0 |
| 7-34 | 値ごとに分けて出す見込み POST /api/variants/preview を Rust へ〈段 N3b-6。**variantsroutes.rs**〉。編集中の対象を受け取り、RNE の条件欄の項目といまのキー〈rnelayout の Cond に keys・code・id を足した〉・表側・値ごとに作るファイルの道〈variants.rs の variant_jobs を使う〉・数えた結果の控え〈対象の番号の sha1 の前半 16 字のファイル。新しい・古い・無いを RNE の指紋と期間指定で決める〉・取り方〈まとめて1回・値ごとに並列。出てきた値すべては常にまとめて1回〉・並列ライン数の見込み・名前の衝突の知らせを返す。RNE を読むだけで、Navigator にもサーバーにも触れない。控えの JSON は、更新時刻のナノ秒が 19 桁の字なので、字の外だけで 19 桁以上の数字を探す〈字の中なら答える〉。試験: 条件欄・表側・控え〈新しい・古い・項目違い・期間違い・値が空・壊れた物〉・取り方・設定・数字の書き方を Python と丸ごと比べる。変異試験 24 件のうち 22 件を検出〈残りは整えた設定では起こせない場面と同じ動きの場面〉。**確かめられていないこと**: 日付の変数（{date} など）を含むファイル名の型〈Python は datetime.now()、Rust は固定の時刻でないと比べられない〉・値ごとに数える POST /api/variants/count と裏で走らせる inspect-task〈次の段〉 | 2.125.0 |
| 7-35 | 出てきた値を数える POST /api/variants/count を Rust へ〈段 N3b-7。**variantscount.rs**〉。条件欄の絞り込みを外して 1 回問い合わせ、中間 CSV から分ける項目の値ごとの行数を数える〈navi_variants.count_csv と同じ。符号化は CP932 → BOM 付き UTF-8 → UTF-8 の順。空のマスは上の値を引き継ぐ。行が短くて引き継ぎを書き戻せなければ Python と同じ IndexError の文〉。DLL に触る部分〈ワーカーの variant_count〉は、窓とは別の Rust のプロセスで動かす〈inspectrun.rs の worker に足した〉。RNE の条件欄のキーがあれば絞り込みを外し、キーの値しか返らなければ外せていないかもしれない〈relax_unsure〉。数えた結果は、7-34 の控えの置き場へ書く。期間指定が有効な対象は、期間を当てて読み戻す処理が Rust に無いので Python へ回す。偽の DLL に、保存する中身を指定する環境変数 FAKENAVI_SAVE_FILE を足した。試験: count_csv を乱数 150 件を含めて Python と比べる。DLL に届かない場面は丸ごと比べ、DLL を通る場面は Rust だけで流す〈Python との突き合わせは Windows の CI だけ〉。変異試験 13 件のうち 12 件を検出〈残りは、偽の DLL では起こせない場面〉。**確かめられていないこと**: Windows の CI での DLL を通る突き合わせ〈初めて動く〉・外す条件の形が実機でどちらになるか〈偽の DLL は最初の形を受け付ける〉・期間指定が有効な対象〈Python〉・裏で走らせる inspect-task〈次の段〉 | 2.126.0 |
| 7-36 | 実行ワーカーの最初の塊: 分割の 1 パート〈app.process_split_part。段 N4-1。**splitpart.rs**〉。担当外の列を外す・行の軸〈カテゴリ・期間〉や行の条件で絞る・問い合わせを実行して CSV へ保存する・「ほぼ全件が返った」ときの失敗〈見込みの 1.5 倍・全体の 95%・総行数が無いとき〉・条件式が長すぎる失敗の印〈KVR52020・NAVI_ERROR_EXECMD〉・工程の様子〈NAVI_WORKER_STATUS〉を、Python と同じ答え・同じ呼び出しの順序で返す。窓の実行ファイルの --navi-worker が `split_part` の payload を受け付ける。Python の親〈_spawn_racers〉は split_worker_command で起こし方を選ぶ: 環境変数 DATARELAY_SPLIT_WORKER=rust を付けた PC だけ Rust〈既定は Python。実機で確かめてから既定にする〉。窓の実行ファイルが無い・分割の 1 片ではない・期間指定が有効な対象は Python。試験: 本物の process_split_part と Rust を偽の DLL へ流し、答え・CSV・呼び出しの記録・工程の様子を比べる〈Linux でも動く〉。変異試験 12 件のうち 10 件を検出〈残り 2 件は Rust の単体試験〉。**確かめられていないこと**: 実機の DLL での挙動〈偽の DLL は条件式が長すぎる失敗を返さない〉・期間指定が有効な対象〈Python〉・本体の実行と競走〈次の塊〉 | 2.127.0 |
| 7-37 | 出力の書き出し〈app.export_data・navi_output・navi_xlsx。段 N4-2。**export.rs**〉。見出しと本体を、SQLite3〈列の型・型を決めた列の空欄は未入力・索引 4 つまで・_更新情報〉・CSV・TXT〈BOM 付き UTF-8・QUOTE_MINIMAL・行の終わりは \r\n〉・XLSX〈ZIP/XML の直接組み立て・inline string・数値と日付の型・列数の検査〉へ書く。形式と拡張子の食い違い・列数の上限〈SQLite は実行中の版に聞く・Excel 16,384・Access 255〉を、書く前に同じ文で断る。失敗したときに残るファイルの形〈表を作る文は確定・行の挿入からあとは巻き戻る〉まで同じ。ACCESS は COM なので Python のまま。Unicode の数字など Python と同じに決められない値は Unsure で返し、呼ぶ側が Python へ回す。**まだ実行から呼ばれない**〈実行ワーカーを Rust へ移す段で使う〉。試験: Python の本物の export_data と Rust に同じ入力を渡し、書いたファイルの中身〈SQLite の表・CSV のバイト・XLSX の各ファイル〉を比べる〈乱数 400 件＋断る場面〉。変異試験 22 件のうち 21 件を検出。**確かめられていないこと**: 実機の Excel で XLSX が開けること〈Python と同じ XML なので同じはず〉・中間 CSV を読む処理〈read_extract。集計表の見出しを畳む。次〉 | 2.128.0 |
| 7-38 | 中間 CSV を読む〈app.read_extract・_stream_csv_extract・unique_headers と、navi_crosstab の header_shape・flatten_header・block_suffixes・columns_consistent。段 N4-3。**extract.rs**〉。明細は 1 行目が見出し・「集計表」指定の表頭なし RNE は先頭 1 行を読み飛ばす・表頭のある RNE は段になった見出しを 1 段に畳む〈データ項目の名前＋#＋ブロックの表頭の値。ブロックは同じ項目名が 2 度目に出たところで切り替わる。表頭が 2 段以上なら「／」でつなぐ。空は「空欄」・重なれば連番で、本物の値と衝突する連番は飛ばす〉。文字コードは何で書いたかが分かっていればそれを先に、次に CP932・BOM 付き UTF-8・UTF-8。本体は見出しの数に揃える〈足りなければ空・余れば切る〉。件数と列数を確かめる〈集計表は「表側＋データ項目」でも通す〉。どの文字コードでも読めないファイルは Python が出す文が読み進めた位置で変わるので Python へ回す。**まだ実行から呼ばれない**〈実行ワーカーを Rust へ移す段で使う〉。試験: Python の本物の read_extract と Rust に同じ CSV を渡して見出しと本体を比べる〈明細・集計表・文字コード・検査。集計表は乱数 150 件〉。変異試験 20 件すべて検出。**確かめられていないこと**: 実機の集計表の見出し〈Python と同じ手順なので同じはず〉・読み進めた位置が入る文字コードの失敗の文 | 2.129.0 |
| 7-39 | 期間指定の適用と読み戻し〈app.apply_dynamic_period・apply_cond_period・_period_readback・_cond_readback・ensure_period_before_execute と、navi_period.resolve_cond_item・cond_readback。段 N4-4。**periodrun.rs**〉。管理ポイント〈時間型〉の期間を差し替える当て方〈navi の apply_period〉と、条件欄の日付の項目へ範囲を当てる当て方〈navi の apply_cond_period〉を、対象の期間指定から選んで当てる。当てる先の決め方〈保存した名前・日付の項目が 1 つなら自動・別の名前が残っていれば差し替え・絞れない・無い〉、変える前と後の読み戻し〈月度は YYYYMM・年月日は YYYYMMDD の数字だけで比べる。全角の数字も残す〉、実行の直前の確かめ直し〈期間が元に戻っていたらもう一度当てる〉、読み戻しが合わなくても止めずに注意を記録する〈PERIOD_STOP_ON_MISMATCH=False〉まで同じ。**まだ実行から呼ばれない**〈実行ワーカーを Rust へ移す段で使う。これで、期間指定が有効な対象を Python へ回していた 3 か所〈variants/count・split_part・timing〉の条件が外せる〉。試験: 偽の DLL へ Python の本物の apply_dynamic_period と Rust を流し、結果・失敗の文・呼び出しの記録を比べる〈Linux でも動く〉。判定と決め方は乱数 1700 件で Python の関数と比べる。変異試験 22 件のうち 18 件を検出〈残りはログにしか出ない分岐と同じ動き〉。**確かめられていないこと**: 実機で NaviGetPeriod が変えた後の期間を返すか〈いまは読み戻しが合わなくても止めない〉・Python の読み戻しの記録の文との一致〈記録の文は比べていない〉 | 2.130.0 |
| 7-40 | 公開〈lib/navi_publish.py。段 N4-5。**publish.rs**〉。できあがったファイルを、公開先の横の隠しファイル〈.<名前>.<プロセス番号>.incoming〉へ書き切り、大きさを照合してから rename で一気に差し替える。目印を出してから 3 秒は置き換えない〈共有の写し方の約束 W2〉。使用中〈PermissionError・Windows の 5・32・33〉は、だんだん間隔を空けて 20 秒まで粘り、粘り尽くしたら新しいファイルを更新保留〈*.pending_*〉として残す〈古い保留は消す。保留は常に最新の 1 件〉。保留の版は目印の名前へ移してから入れる〈約束 W1〉。差し替える前に控えを取り〈成功した控えは取り直さない。置き場が使えなければ手元へ逃がし、それも駄目なら控えを諦める〉、世代と日数〈generations・days・両方〉で整理する。保留の適用〈次の実行のはじめ。最新の 1 件だけ入れ、残りは消す。使用中なら据え置き〉、抽出結果の指紋〈sha1。公開先が当時のままか〉も同じ。時間の決まりは Timing で渡す〈試験では短くする〉。**まだ実行から呼ばれない**〈実行ワーカーを Rust へ移す段で使う〉。glob の特殊文字を含む名前は Python と同じに決められないので Python へ回す。試験: 同じ中身の作業場所 2 つに同じ公開を流し、返り値と、公開先・控え・保留・指紋のファイルの並び〈名前・大きさ・中身・更新時刻〉を比べる。使用中は Linux では起こせないので、差し替えを最初の何回か PermissionError にして真似る。変異試験 24 件のうち 15 件を検出〈残りは同じ動きになる防御的な分岐〉。**確かめられていないこと**: Windows の共有での実際の使用中〈WinError 5・32・33 の違い〉・ネットワーク共有での rename の原子性〈Python の os.replace と同じ呼び出しなので同じはず〉 | 2.131.0 |
| 7-41 | ふつうの 1 本の実行〈lib の _process_api_job_once のうち、分割・変数展開・後処理・Access・追加形式を使わない道。段 N4-6。**jobrun.rs**〉。出力名 → 出力の約束 → 保留の適用 → RNE → レイアウト → 期間 → 実行 → 受信〈XLSX は直接、だめなら CSV〉→ 同じ中身なら更新しない → 抽出の読み込み・書き出し → 公開 → 結果、の順は Python と同じ。ワーカーの入り口は、ジョブの指定で振り分け、対象外は断る。**まだ親の実行から呼ばれない**。試験: 本物の Python と Rust に同じジョブを流し、結果・ファイルの並び・板の最後・DLL の呼び出しを比べる。変異試験 11 件のうち 2 件を検出〈残りは効かない既定値・同じ動きの分岐・秒数と途中経過・使用中と 0 件を起こせない見本〉。**確かめられていないこと**: XLSX 直接受信時の列名・0 件の拒否・Windows での動作 | 2.132.0 |
| 7-42 | 親から Rust のワーカーを呼ぶ〈board.rs の start_rne・worker.rs。段 N4-7。**jobrun::route**〉。環境変数 DATARELAY_JOB_WORKER=rust を申し出た PC だけ、ふつうの 1 本を --navi-worker で動かす〈既定は Python のワーカー〉。回す・回さないは起こす前に決める〈jobrun::eligible に加え、分割で取るかをワーカーの中と同じ plan_run_split で先に見る。回さない理由は JOB_WORKER_PYTHON として記録〉。payload の rust_worker を見て worker.rs が起こし方を切り替える。試験: 判定 6 件〈回す 2・回さない 4〉と、親と同じ起こし方で公開まで通ること。起こし方の分岐を外すと落ちることを確認。**確かめられていないこと**: 本物の親の実行を通した流し〈複数ライン・中止・時間切れ〉・Windows での動作 | 2.133.0 |
| 7-43 | 分割した片の割り当てと結合〈app.py の _split_part_specs・merge_row_parts・merge_column_parts・_merge_split_results。段 N4-8。**splitmerge.rs**〉。片の割り当て〈列・行・行×列を 1 か所で〉、行の片は見出し 1 回で縦に積む、列の片は全片に共通する列で突き合わせて横につなぐ〈並び順の復元・同名の列・キーが一意でない・行集合の食い違い〈SplitRowsetMismatch として別に返す〉〉、行×列は行の組ごとに列を結んでから縦に積む。cp932 で読めない・書けない・ファイルを開けないは Python へ回す。**まだ実行から呼ばれない**。試験: 同じ片のファイルを別々の場所へ置いて Python の本物と流し、戻り値・失敗の文・書き出したファイルのバイト列を比べる。変異試験 13 件のうち同じ動きの 3 件を除き検出。**確かめられていないこと**: Windows・大きなファイルでの速さ | 2.134.0 |
| 7-44 | 行を分ける軸の割り当てと読み直し〈app.py の balance_values・split_period_range・axis_usable_parts・plan_axis_split・resolve_axis_now・_prepare_row_parts。段 N4-9・N4-10。**axisplan.rs・axisnow.rs**〉。値は重みが揃うように組へ〈重みの無い値は中央値〉・期間は等分〈月度指定はその形のまま〉。実行の直前に軸と値を読み直す〈名前で決まっていて事前の情報があれば読み直さずその軸だけ・使えなければ選び直す・顔ぶれの変化を記録・値を読み切れなければ中止〉。**まだ実行から呼ばれない**。試験: axisplan は乱数の入力でも Python と比べる。axisnow は偽の DLL へ本物の Python〈読み取りを同じプロセスの process_catalog_inspect に差し替え〉と Rust を流して比べる。**確かめられていないこと**: 軸の値を読み切れない場合・Windows での動作 | 2.135.0 |
| 7-45 | 分割した片を同時に起こして集める道〈app.py の block_row_axis・drop_split_plans・_spawn_racers・run_split_extraction・run_race_extraction。段 N4-11〜N4-13。**axisblock.rs・racers.rs・splitrun.rs**〉。拒否された軸の記録と割り当ての取り下げ、片の同時実行〈同時数・時間制限・先着で打ち切り・中止〉、分割抽出と競争。Python の本物の関数と、偽の DLL・見本のワーカーで比べて一致。競争で分割側が勝つ場面と列分割の通しは未確認。まだ実行から呼ばない | 2.136.0 |
| 7-46 | 値ごとに分ける取り方の親〈lib/navi_variants.py の split_csv・need_relax・relax_hint・relaxed・summary、app.py の _variants_in_parallel・_variants_result・_variant_item・_variant_state。段 N4-14・N4-15。**variantsplit.rs・variantsrun.rs**〉。中間 CSV の値ごとの振り分け、条件を外す判定、結果の要約、値ごとにワーカーを起こして集める親。Python の本物の関数と、乱数の CSV・見本のワーカーで比べて一致。**確かめられていないこと**: 失敗時に途中まで書いたファイル・「まとめて 1 回」の取り方・Windows での動作。まだ実行から呼ばない | 2.137.0 |
| 7-47 | 値 1 つぶんの変換と公開・値ごとの鍵〈app.py の _variant_file・_finish_core（同時出力を除く）・_TurnGate・_ShareGate。段 N4-16。**finish.rs・gates.rs・variantfile.rs**〉。仕上げ（変換 → 公開 → 指紋）を 1 本の実行と値ごとで共通にし、値 1 つぶんの仕事と、同時に作るときの番の鍵・共有の鍵を移した。Python の本物の _variant_file と、4 形式・前回と同じなら更新しない・保留・控え・0 件・形式の食い違いで比べて一致。**確かめられていないこと**: 複数の値を同時に動かした突き合わせ・後処理や同時出力を伴う値・Windows での動作。まだ実行から呼ばない | 2.138.0 |
| 7-48 | 値ごとに分ける「まとめて 1 回」の取り方〈app.py の _variant_conditions・_finish_variants。段 N4-17・N4-18。**variantcond.rs・finishvariants.rs**〉。問い合わせ条件の絞り込み（外す・表側を指定の値だけにする）と、まとめて受け取った中間 CSV を値ごとに分けて変換・公開する親。偽の DLL と Python の本物の関数で比べて一致。**確かめられていないこと**: 後処理・同時出力を伴う値・同時に進むときの更新の順・実行の流れへのつなぎ込み・Windows での動作。まだ実行から呼ばない | 2.139.0 |
| 7-49 | Rust のワーカーが値ごとに分けて出す回（まとめて 1 回）を最後まで取る〈app.py の process_api_parallel_job の前半・_process_api_job_once の値ごとの分岐。段 N4-19。**jobrun.rs**〉。出し先・RNE のキー・表側の位置の決定、問い合わせ条件の絞り込み、まとめて 1 回の受け取り、値ごとの変換・公開を、実行の流れにつないだ。偽の DLL と Python の本物の関数で比べて一致。値ごとに並列・後処理・同時出力は Python のワーカーのまま。**確かめられていないこと**: 本物の Navigator・同時に進むときの更新の順の細部・Windows での動作。DATARELAY_JOB_WORKER=rust の申し出をした PC だけ | 2.140.0 |
| 7-50 | Rust のワーカーが値ごとに並列で分けて出す回を取る〈app.py の _variants_in_parallel の呼び出し側。段 N4-20。**jobrun.rs**・variantsrun.rs〉。親のワーカーが値ごとの子を自分と同じ実行ファイル（--navi-worker）で起こし、子は親が決めた条件の差し替え（_cond_override）を受け取ってまとめて 1 回と同じ道を値 1 つで通る。偽の DLL と Python の本物の関数（子も Python）で比べて一致。後処理・同時出力は Python のワーカーのまま。**確かめられていないこと**: 本物の Navigator・同時に複数の値が進むときの更新の順・時間制限での打ち切り・Windows での動作。DATARELAY_JOB_WORKER=rust の申し出をした PC だけ | 2.141.0 |
| 7-51 | 事前診断 POST /api/validate を Rust の中身が答える〈lib/navi_web.py の validate。**validate.rs**〉。DLL・ランタイム・接続情報・RNE の基本フォルダー・RNE／結合／テキストの対象・同時出力・ACCDB の空テンプレートを、Python と同じ順・同じ文で並べる。クエリの対象がある・RNE が見つからない〈find_nearby_file〉ときは Python へ回す。Flask の窓口と Rust の答え口で答え全体を比べて一致。**確かめられていないこと**: ランタイム不足・合わない bit の DLL しか無いとき・本物の Navigator・Windows での動作 | 2.142.0 |
| 7-52 | 置き場を変える前の確かめ POST /api/release/dir（dry）を Rust が答える〈desktop/core/src/releaseset.rs。入力した場所を versions が直下に並ぶ置き場の根へ直す〈paths::release_root・直した理由〉・自分のプロファイルの下を %USERPROFILE% へ直す〈portable〉・届くか〈1.5 秒で打ち切る〉・空にしたときの置き場〈共有の設定は見ない〉・versions の場所〉。**移さなかった物**: 配る版を読み直す状態 GET /api/release/brief・POST /api/release/check〈最後に読んだ版・届いたかは Python のメモリ。読み直しは新しい版の知らせ add_alert と一緒に Python が回す〉と、POST /api/release/dir の保存〈navi_paths.set_place が Python の相対パスの基準を書き換える〉は、実行・知らせの状態を移す段で一緒に移す。残りの Python のルートは 15 本。突き合わせ: tests/test_rust_releasedir.py〈同じ問い合わせを Python と Rust に流して比べる。変異試験 9 件をすべて検出〉。**確かめられていないこと**: Windows での動作 | 2.143.0 |
| 7-55 | 配る版を読み直す係 GET /api/release/brief・POST /api/release/check を Rust が答える〈desktop/core/src/releasewatch.rs。最後に読んだ結果〈Watch.last〉と知らせ済みの版を Core が持つ。読み直し〈置き場を決める・控え config\\update.json を写す・配る版を読む・各 PC の名乗り fleet\\ を書く・新しい版を 1 回だけ知らせる〉・10 分おきの糸〈起動の 15 秒後から〉・brief の開き直してよいか／起動アイコンを聞くか〉。知らせは実行役の一覧へ積むので、**実行役が Rust のときだけ**答え、そのとき Python の読み直しの糸は止める〈app.py の release_watch_loop〉。POST /api/release/set のあとの読み直しも Rust が行う。**移さなかった物**: GET /api/instance〈instance_id は Python の中身を起こすたびに変わる値で、窓の自己診断の restart の型が「中身が起こし直されたか」を見分けるのに使う。窓の Rust が答えると起こし直しが見えなくなるので、中身〈Python〉を外す段で窓自身の名乗りへ替える〉と、POST /api/release/dir の保存〈navi_paths.set_place が Python の相対パスの基準を書き換える〉。残りの Python のルートは 13 本〈この PR の前は 15 本〉。突き合わせ: tests/test_rust_releasewatch.py。**確かめられていないこと**: Windows での動作・実機での 10 分おきの読み直し | 2.146.0 |
| 7-56 | 「分け方を試す」の選択肢 GET /api/split-trial/options と、測り始める前に断る POST /api/split-trial-batch を Rust が答える〈desktop/core/src/splittrial.rs。列・行・行×列のどれが測れるかを、控え〈列・軸の調査・速さ・実績・使えない軸・基準〉と直近の出力から、理由と見込みの倍率つきで返す。始める前に断る 3 つ〈対象が無い・測るものが無い・9 本以上〉も〉。**移さなかった物**: 測り始めてから先〈影実行 _split_trial_run と、Python のメモリにある進み具合 split_batch_state・split_trial_state、その状態を読み書きする GET /api/split-trial-batch/status・POST /api/split-trial-batch/stop〉。影実行は列の重みの測定・錨の選択・基準との突き合わせ・片の競争を含み、まだ Rust に無いので、進み具合だけを Rust に作っても書く者がいない入れ物になる。**確かめられていないこと**: Windows での動作 | 2.147.0 |
| 7-57 | 調べもの POST/GET /api/inspect-task/<種類>・POST /api/inspect-task/all を Rust が受け持つ〈desktop/core/src/inspecttask.rs。調べものの状態（走っているか・進み・結果・失敗の文・対象と RNE の名前・見込みと実測・「RNEを調査」の歩みと控え）を Core が持ち、調べる中身は登録済みの口〈period-control-points・column-plan・row-split-plan・variants/count〉を呼ぶ。その口が Python へ回す形のときは中身〈Python〉の同じ口へ本文ごと聞き直す〈Peer が本文と状態の番号を扱う形になった〉。辞書でない本文は Python へ回し、その種類は次に始めるまで読む側も Python へ回す。`running_entries` を、あとで GET /api/background-tasks を移す段のために出した〉。GET /api/column-split-trial/status は影実行の状態〈Python のメモリ〉を読むので影実行の口と一緒に移す段まで Python。試験: tests/test_rust_inspecttask.py〈同じ問い合わせと待ちを Python と Rust に流して比べる・偽の DLL を通る流れは Rust だけ〉。**確かめられていないこと**: Windows の実機での動作 | 2.148.0 |
| 7-58 | 常駐の理由 GET /api/residency と、裏で走っているもの GET /api/background-tasks を Rust が答える〈desktop/core/src/residency.rs。Python の residency_reason・tray_status_text・background_tasks と同じ答え。実行役（Rust）の実行中・待ち・有効な予定を見て、分け方を試す物と設定の書き戻しの件数は中身（Python）へ聞く。実行役が Python のときは回す。POST /api/app-cleanup は未〉 | 2.149.0 |
| 7-59 | 影実行（分け方を試す）POST /api/split-trial-batch の始める部分・GET /api/split-trial-batch/status・POST /api/split-trial-batch/stop・GET /api/column-split-trial/status を Rust が答える〈desktop/core/src/splitbatch.rs・splittrialrun.rs・splitfiles.rs。影実行 _split_trial_run を丸ごと移し〈列分割・行分割・行×列の計画・片の並列実行・結合・突き合わせ・split_trials／split_plans／基準の記録〉、進み具合 split_batch_state・split_trial_state を Core が持つ。実行役が Rust のときだけ Rust が始め、Python が実行役のときは始めるのも状態も Python。走っているかを返す splitbatch::running・running_entries を用意〉。Python の stale_baseline が存在しない鍵を読んで常に偽になる癖は、そのまま写した。突き合わせ: tests/test_rust_splittrialrun.py〈偽の DLL で基準・列・行・止まる場面・変異〉・tests/test_rust_splitbatch.py〈状態〉。本物の Navigator・Windows 実機は未確認 | 2.150.0 |
| 7-60 | 出力が使えるかの答え GET /api/output-capabilities を Rust が返す〈desktop/core/src/accdb.rs。SQLite・CSV・TXT・XLSX は exe が内蔵で書くので常に使える。ACCESS〈.accdb〉は ADODB.Connection を起こせて〈Windows だけで確かめる。Linux は使えない〉、空のテンプレートが在るときだけ使える。設定の置き場所が文字でないときは Python へ回す〉と、**ACCESS 出力の下準備**〈書き出す中身の決まりを COM から切り離した純粋な関数: 列の型の対応・テーブルを作る DDL・schema.ini の行。COM の薄い層 com_probe は Windows だけ〉。**利用者の答え**: ACCESS 出力は今も使っているので、出力は残す〈Python を外すときは Rust から COM で行う〉。**移さなかった物**: ACCESS へ書く本体〈テンプレートの複製・Access.Application を起こす・DDL・取り込み・遅い道の ADODB〉は Python〈pywin32〉のまま。実機・Windows の CI でしか確かめられないので、確かめられる所から入れる。突き合わせ: tests/test_rust_accdb.py〈型の表 tests/parity/accdb_types.json を Python と Rust の両方が同じ表で比べる・output-capabilities は形式の並びと SQLite/CSV/TXT の ok とテンプレートが無いときの accdb を比べる〉。**確かめられていないこと**: Windows の実機で ACCESS が起こせること・COM の薄い層の動き | 2.151.0 |
| 7-61 | ACCESS（.accdb）出力の書き込み本体を Rust の COM で〈desktop/core/src/accdb.rs の write。環境変数 DATARELAY_ACCDB=rust のときだけ Rust が書き、既定は Python のまま〈実機で確かめるまで切り替えない〉。流れ: 空テンプレートの複製 → bulk.csv〈cp932〉と schema.ini を書く → ADODB〈ACE の OLEDB 16.0→12.0〉で DROP/CREATE → INSERT INTO … SELECT * FROM [Text;…].[bulk#csv] で一括取り込み → 件数の確かめ〈合わなければ出力を消して失敗〉。Python の Access.Application＋TransferText の道と、失敗時の Recordset.AddNew の道は使わない〈Jet の SQL の文字は 255 字まで〉。bulk.csv・schema.ini・DDL は COM から切り離した純粋な関数で、Python と同じ式を試験に書いてバイト列まで突き合わせた〈tests/test_rust_accdb.py の PrepareParityTest・300 通り〉。Rust の cp932 を Python と同じバイト列にそろえた〈navi::cp932_encode。cp932_diff.rs の表。0〜U+2FFFF 全部を Python と突き合わせ〉。Windows の CI は ACE があれば実際に書いて件数を確かめる〈accdb::tests::ace_roundtrip〉。**未確認**: 実機の動き。jobrun は DATARELAY_ACCDB=rust のとき ACCESS の対象も Rust のワーカーで取る〉 | 2.153.0 |
| 7-62 | Python を外す準備: 終わる前の後始末 POST /api/app-cleanup・中身の名乗り GET /api/instance・置き場の保存 POST /api/release/dir（dry でないとき）を Rust が答える〈desktop/core/src/cleanup.rs・instance.rs・releaseset.rs。後始末は `Core::cleanup`（実行役の中断・分け方を試す測りの停止・中身が居ればその持つ分・裏の書き戻し）で、窓の終了もこれを呼ぶ。名乗りと保存は、中身（Python）が居るあいだは Python が答え〈`Core::peer_alive`。Python だけの起こし直しを見分ける・Python のメモリの相対パスの基準を書き換えるため〉、居なければ Rust が答える。instance_id はプロセスが起きるたびに変わる値。置き場の保存は設定へ書いて窓の読む控え config\update.json へ写す〈Rust は基準の置き場をこの控えから毎回決める〉。調べものと影実行の子のプロセスを止める口は無い〉。突き合わせ: tests/test_rust_exit.py〈鍵と値・起きるたびに変わる id・後始末の答えと待つ秒の癖・保存の答えと控えの中身〉。ルートの数は変わらない（ただし Python が居ないときの答えを持つ） | 2.154.0 |
| 7-63 | Python を外すための棚卸し〈migration/PYTHON_REMOVAL.md。Python のワーカー 6 種のうち Rust にあるのは 3 種・手元の対象の実行などは Rust に無いこと、Pass の分類（A/B/C）、窓・配布・試験の Python 前提、外す手順の案を書いた〉と、起こしたワーカーの種類の記録〈core/src/worker.rs の WORKER_SPAWN。fallback_report.py の 5 番目の節〉。ルートの数は変わらない。突き合わせ: tests/test_fallback_report.py〈ワーカーの記録の読み方・節〉 | 2.155.0 |
| 7-64 | 手元のテキストから作る対象の実行〈desktop/core/src/localrun.rs。`local` ワーカーのテキスト。環境変数 DATARELAY_LOCAL_WORKER=rust のときだけ Rust のワーカーが動かす。既定は Python。結合・クエリ・後処理・同時出力・正規表現の区切り・ACCESS は Python のまま〉。tests/test_rust_localrun.py で Python のワーカーと答えを突き合わせた | 2.157.0 |
| 7-65 | Python を外す準備（B-3・B-4）: DLL 診断ワーカー〈lib/api_worker.py の diag・app.process_api_diag・NavigatorApi.info〉とクエリの材料の場所ワーカー〈query_inputs・navi_mrun.job_inputs〉を Rust のワーカーでも行えるようにした〈desktop/core/src/diagworker.rs・queryinputs.rs。窓の exe の `--navi-worker` の入り口に diag・query_inputs の枝を足した。選ぶのは環境変数 DATARELAY_DIAG_WORKER=rust・DATARELAY_QUERY_WORKER=rust で、既定は Python のまま〈実機で確かめるまで切り替えない〉。診断は inspectrun::open_navi を open_navi_traced に分け、候補ごとの結果〈attempts: refused・bit_mismatch・not_found・loaded・load_error〉を残す。結んだ関数の名前は navi.rs の ALWAYS_BOUND・BOUND_IF_EXPORTED〈NavigatorApi._bind の bound と同じ〉。材料の場所は Node::to_json の木を歩き、File.Contents・Folder.Files・Folder.Contents の最初の引数の文字を、expand → resolve_path で絶対の道にする。Rust が担当しない式〈DocErr::Unsupported〉は unsupported を立てて返し、親の runner::mquery_inputs は Python のワーカーへ回す〉。突き合わせ: tests/test_rust_diagworker.py〈本物の NavigatorApi.__init__ を Linux で動かす〈WinDLL→CDLL・os.name だけ差し替え〉・偽の DLL・変異を入れて落ちることも確かめた〉。**未確認**: 本物の DLL・Windows の道。ルートの数は変わらない | 2.158.0 |
| 7-66 | GPUI 化の第 1 段: 計画（docs/GPUI_PLAN.md）と、窓を出さずに画面を描く土台〈desktop/ui。別の Cargo の作業場・Rust 1.100.1・gpui-pre =0.3.16。Backend・theme・最初の画面「版と更新履歴」・examples/shoot.rs〉。いまの窓と画面は変えない | 2.160.0 |
| 7-67 | Rust が Python へ回した理由を記録に残す〈設定の読み出し CONFIG_READ_PASSED・「既定から外す」DEFAULTS_PASSED。Windows の CI だけで時々落ちる試験の原因をつかむため。答えは変えない。Linux では揺れを再現できず、原因は未確認〉 | 2.161.0 |
| 7-68 | 要らなくなったファイルの片づけ（`migration/CLEANUP.md`）。消したのは未使用の `Bases::detect` だけ。突き合わせ試験の固め方の案（`PYTHON_REMOVAL.md` 11 節） | 2.162.0 |
| 7-70 | GPUI 化の第 2 段: 共通の部品〈desktop/ui/src/parts.rs。ボタン・札・枠・縮み方の 3 つの書き方・VBar〉と小さな 5 画面〈実行の知らせ・グループ・待ち・接続・事前診断〉、版の画面を共通部品で作り直し。Web 版との並べ画像を tests/ui-compare/gpui-stage2 に。Windows の描画と字は未確認。窓と画面（Web）は変えていない。 |
| 7-71 | 実機チェック〈案 A・ボタン 1 つ。desktop/core/src/jikki.rs・jikkicmp.rs・`DataRelay.exe --jikki-check`・desktop/tools/jikki_check.cmd・通知領域のメニュー「実機チェック」〉。登録した対象を Python のワーカーと Rust のワーカー〈全 DATARELAY_*_WORKER・DATARELAY_ACCDB を rust〉で流し、出力〈CSV・TXT・SQLite3・XLSX・ACCESS〈ACE で CSV に書き出して〉〉を中身で比べ、OK・違う〈何行目・何列目〉・Rust 未対応・チェックしないを日本語の一覧にする。本番の出力・設定は書かない〈出力・控え・作業は手元の一時フォルダー〉。Rust が断る対象は流さない。違いが出たら Python をもう 1 回流し、Python どうしで違えば「チェックしない」。Python を外す前の「実機の確かめ」〈PYTHON_REMOVAL.md の段 1・5〉を、記録集めから 1 回の操作に替える | 2.165.0 |
| 7-72 | 手元の対象の結合・クエリを Rust のワーカーへ〈desktop/core/src/localrun.rs の続き・joinrun.rs の実行側〈write_intermediate・route〉・新しい queryrun.rs〈write_intermediate・cell_text・route〉〉。結合〈CSV・TXT・SQLite3・固定長の材料。メモリ上の SQLite で Python と同じ SQL〉とクエリ〈Rust の M で評価。誤りのセルは空・入れ子は型の名前・列の型は式と中身から〉の中間 CSV を作り、仕上げは入力の種類によらず 1 本。EXCEL・ACCESS の材料・「どちらも全部残す」・固定長の相対の場所・正規表現の区切り・64MB 超の CSV・Rust の M が読めない式は Python のワーカー〈route が起こす前に断る〉。DATARELAY_LOCAL_WORKER=rust のときだけ〈既定は Python〉。Python との突き合わせは tests/test_rust_localrun.py〈結合 7・クエリ 5〉 | 2.166.0 |
| 7-78 | 分割で取る対象を Rust のワーカーが受け持つ〈desktop/core/src/jobsplit.rs〔accepts・take・how・label・fields〕と jobrun.rs〔`route` が、期間指定のない対象・DATARELAY_SPLIT_WORKER=python でない PC〔2.176.0 から未指定は Rust〕では断らなくなった。`inner` が、片を同時に動かして 1 本の CSV へ結合し、その CSV を中間データとして仕上げ〔finish.rs〕へ渡す。失敗・判断のつかない結果は `SPLIT_RUN_FALLBACK` を記録して「分割なしで再実行」にし、1 本で取り直す〕。片の割り当て・実行・結合・競争は既存の splitrun.rs・splitpart.rs・splitmerge.rs・racers.rs をそのまま使う〉。tests/test_rust_jobrun.py に、行 2 分割・3 分割〈結果・公開先と控えの中身・進み具合の板・結果の 1 行・分割の欄を Python と比べる〉・分割で転んだ回の「分割なしでやり直す」・親が回す先の見分け〈DATARELAY_SPLIT_WORKER=python・期間指定・使わない設定〉を足し、やり直しを外す・結果の 1 行の分割の言葉を消す変異で落ちることを確かめた〈失敗の作り方は、全体の行数の控えが無いことで、Windows でも必ず転ぶ形〉。実機チェックで「Rust 未対応」と出る対象が減る〈jikki.rs は jobrun::route を使う〉。既定の動きは変えない。**今回の範囲**: 期間指定のない分割〔列・行・行×列・競争〕。**次の段**: 期間指定つきの分割〈片が Python のワーカーで期間を当てる道〉・手元の対象の同時出力・Rust の M が読めない式のクエリを後処理に選んだ対象・B-5〈EXCEL の読取マスタ・結合マスタ〉。未確認: 本物の DLL・共有フォルダー・Windows 実機での分割。 |
| 7-79 | 読取マスタ・結合マスタの EXCEL の出し入れを Rust へ〈desktop/core/src/book.rs。書き出しは見出しの体裁・見出しの固定・絞り込み・列の幅・「このファイルについて」まで openpyxl と同じに組み、取り込みは mlang/xlsx.rs の text_sheet_rows〈1 行目＝見出し・文字と整数のセルだけ〉で読んで JSON と同じ門を通す。tests/test_rust_book.py が openpyxl で読み直して比べ、変異検査で見張る。小数・真偽・日付のセル、見出しの重なり、空の文字のセル、使っている範囲の外、読めないブック、正規表現の区切り、FULL JOIN、= 始まりなどは Python へ回す〉。Windows の Excel で開いた見え方は未確認。残り: EXCEL の材料の結合・プレビューとシート名の画面。 |
| 7-77 | GPUI 化の第 4 段の一部: アプリバー〈desktop/ui/src/screens/appbar.rs。実行の状態・自動実行の停止札・失敗の知らせ・裏の調べもの・全件実行・終了を Web と 1:1 で描き、/api/status ほか 6 本の読み直しと押した通知〈AppbarEvent〉をつなぐ。parts::app_frame は帯を外から受け取る形に〉。Web との並べ画像は tests/ui-compare/gpui-stage4/。日付の詳細の窓ほかは未移植、Windows の描画・字体は未確認〈docs/GPUI_PLAN.md「段 4 の結果」〉。 |
| 7-76 | EXCEL（.xlsx）の出力の見出しの読み取りと、集計表の EXCEL への書き出しを Rust が受け持つ〈`mlang/xlsx.rs` の `header_names`（`sheet_titles` と同じ確かめを通ったブックの、選んだシートの 1 行目。文字のセルだけで、空・制御文字・`_x` を含む文字が無いときだけ答え、それ以外は Python〈openpyxl〉へ回す）・`inspectroutes.rs` の `read_header_names`・`viewer.rs` の `pivot_xlsx`〈`export::write_xlsx_direct` を一時ファイルへ書いて返す〉〉。tests/test_rust_inspectroutes.py に XLSX の見出しの突き合わせ〈シートの選び方・文字の種類・数や日付が混じる形・1 行目の無い形・隠れたシート・飾り文字・このアプリが書く XLSX〉、tests/test_rust_viewer.py に集計表の EXCEL の突き合わせ〈ZIP の中の部品を 1 つずつ〉を足し、シートの選び方と書き出しのシート名を変える変異で落ちることを確かめた。既定の動きは変えない。未確認: Windows の Excel で開いたときの見え方・本物の共有フォルダー。残り（B-5）: 読取マスタ・結合マスタの EXCEL 持ち出し・取り込み〈`openpyxl.styles`〉、EXCEL の材料の結合、EXCEL のプレビューとシート名の画面。 | 2.171.0 |
| 7-91 | 手元の対象（テキスト・結合・クエリ）の同時出力を Rust のワーカーが受け持つ〈PYTHON_REMOVAL.md の B-2 の残り。`localrun.rs` の `route` が「同時出力がある対象は Python」と断っていたのをやめ、`finish_local` が仕上げ（`finish::finish`）へ `Extras`〔主と重ならない形式・変換の作業場所・刻み〕を渡す（`publish_extras` は 2.169.0 で済み）。結果の 1 行は `finish::extra_format_note` を、更新保留の後・後処理の前に足す（Python の `local_outcome` と同じ順）。進み具合の板に「同時出力」を出す。断るのは、形式を決められない対象と、ACCESS を含む対象〔Rust が Access を起こさない PC〕だけ〉。試験: `tests/test_rust_localrun.py` に、テキスト・クエリの同時出力〔形式の組み合わせ・重なりと読めない形式を落とす〕・控えと保留・前回と同じでも止めない・公開先をフォルダーにして 1 つが公開できないとき〔OS ごとの形も確かめる〕・後処理との組み合わせを、公開先と控えの中身まで Python と丸ごと比べる。実機チェックの試験（`tests/test_jikki_check.py`）は、「Rust 未対応」の見本を ACCESS の同時出力から正規表現の区切りの読取マスタへ替えた〔実機チェックは ACCESS を Rust 側で確かめる設定で見分けるため、同時出力の ACCESS はもう未対応にならない〕。実機のネットワーク共有での確かめは実機チェック | 2.182.0 |
| 7-92 | GPUI 化の窓側のつなぎの続き〈desktop/ui。外枠 `Shell` が、予定表の「今すぐ」〔`CalendarEvent::RunJob` → `POST /api/run`。実行中は空きラインで即実行・待ちならキュー N番。Web の `runJobs` と同じ言葉〕、アプリバーの「全件実行」「1時間止める」「再開」〔`AppbarEvent` → `/api/run`・`/api/schedule-pause`。ほかの押下は `ShellEvent::Appbar` で外の窓へ〕、診断の「候補 N件」〔新しい面 `screens/candidates.rs`。パス確認結果の 3 つの姿〔候補あり・見つからない・見つかった〕。「このパスへ修正」は `/api/apply-path-suggestion`〕をつないだ。診断の窓は候補の窓の間だけ後ろへ回し、閉じると戻る。Web との並べ画像は tests/ui-compare/gpui-stage8/shots/〉。窓つきの試験 6 件＋部品の試験。**確かめられていないこと・作っていないこと**: Windows の字体・IME・描画、対象の編集の窓、終了の流れ、実行中の待ち窓、実際の窓〔Tauri の置き換え〕へのつなぎ | 2.187.0 |
| 7-93 | 段 6 の最初の一歩〈`migration/PASS_INVENTORY.md`・`migration/tools/count_pass.py`。Rust の「Python へ回す」分岐を数え直し〔試験と説明の行を除いて 1003 行・74 ファイル。理由が書かれた行は 40 行（4%）だけ〕、(a) 決めた失敗の答えにできる・(b) 利用者の判断が要る・(c) 今は触れない に分けた。置き換えたのは `POST /api/users-root` の「本文が辞書でない真の値」だけ〔Python は `.get` で落ちて 500。Rust は決めた 500 を返す。`Reply::body_not_dict()` に `places.rs`・`routes.rs` の同じ答えもまとめた〕。試験は「決めた答え」で固定し、前提として Python が 500 になることだけを確かめる〔決めた答えを `Err(Pass)` に戻すと落ちる〕。残り: 分けた 96% は理由が書かれておらず未分類〔分からない〕。実機の `FALLBACK_TO_PYTHON` の記録がまだ無い。Windows の CI は未確認〉 | 2.188.0 |
| 7-90 | 期間指定つきの「出てきた値を数える」を Rust のワーカーが受け持つ〈PYTHON_REMOVAL.md の B-9。`variantscount.rs` の `count_variant_values` が、問い合わせの前に `periodrun::apply_dynamic_period` で相対期間（管理ポイント・条件欄の日付）を当て、条件欄の絞り込みを外したあと、実行の直前に `periodrun::ensure_period_before_execute` で読み戻して確かめる（Python の `app.count_variant_values` と同じ順序）。`answer_count` の「期間指定が有効なら Python」を外した。当てられない期間は数えずに失敗を返す〉。Python との突き合わせは `tests/test_rust_variantsperiod.py`〔偽の DLL へ同じ問い合わせを流し、答えと呼び出しの順序・引数を比べる。変異 4 件を検出、1 件は到達しない道〔`Unsure`〕で同じ答え〕。実機の Navigator での確かめは実機チェック | 2.185.0 |
| 7-88 | GPUI 化の窓側のつなぎ〈desktop/ui/src/shell.rs（新規）。窓の外枠 `Shell` が、画面の知らせ〔`LogsEvent::Diagnosed`・`DiagnosticEvent::OpenLogin`・`LoginEvent`・`GroupEvent`・`CalendarEvent::EditJob`〕を受けて、中身〔`Backend`〕を裏の糸で呼び、小窓〔事前診断結果・接続情報・グループ〕を同時に 1 つだけ出し入れする。保存・取り込みは答えの `ok` で窓を閉じる／赤い字と知らせに同じ文を出して開けたまま、二重押しは受け付けない。「使わない」は decline。グループは `ask_group(model, on_done)`。予定の編集は `ShellEvent::OpenJobEditor` で外の窓へ。小窓の中の知らせは上の中央〔Web の `dialog #toast`。`parts::toast_layer_top`〕。事前診断結果の「接続情報を開く」と足元の「閉じる」を押せるようにした。Web との並べ画像は tests/ui-compare/gpui-stage7/shots/〉。窓を出さずに外枠を動かす試験 10 件〔変異 2 件を検出〕。**確かめられていないこと**: Windows の字体・IME・描画、対象の編集の窓・予定の「今すぐ」・アプリバーの押下・実際の窓〔Tauri の置き換え〕へのつなぎ | 2.183.0 |
| 7-86 | GPUI 化の第 5 段の残り〈desktop/ui。ログ行を `gpui::list` で見えている分だけ描く〔2000 行の打ち切りをやめる〕・「↓ エラー・注意へ」〔押すたびに次のエラー・注意の行へ。光らせる。最後の次は最初〕・診断の実行〔`POST /api/validate` を裏の糸で呼び、帯の札と字を替え `LogsEvent::Diagnosed` で知らせる〕・予定の札から編集〔`CalendarEvent::EditJob`〕・接続情報とグループの入力欄〔gpui-component の入力部品。`LoginEvent`・`GroupEvent`〕。Web との並べ画像は tests/ui-compare/gpui-stage6/shots/〉。Windows の字体・IME・描画は未確認、診断の結果の窓を開く・保存の実行は窓の側が未結線 | 2.181.0 |
| 7-83 | GPUI 化の第 5 段の一部〈desktop/ui。ログの種類・レベル・検索の絞り込みと「消す」〔選んだ実行・見えている行・古い行・全部・ローテーション。Web と同じ確かめの文言〕・「その他」・アプリ監視の小窓、予定表の日付の詳細の窓・停止中のしるしと凡例・対象の絞り込み・単発の追加。入力欄は gpui-component 0.13.0 を採用〔IME は実機で未確認〕。Web との並べ画像は tests/ui-compare/gpui-stage5/shots/〉。Windows の字体・IME・描画は未確認、ログ行の仮想化は未移行 | 2.178.0 |
| 7-85 | 行分割の下調べの標本抽出を Rust でも Python と同じにする〈PYTHON_REMOVAL.md の B-8。**desktop/core/src/pyrandom.rs**〔Python の `random.Random(seed)`＝MT19937 の再現。`init_by_array` の種の混ぜ方・`genrand_uint32`・`randrange` の棄却〔`getrandbits` の右シフトと「n 以上なら引き直し」〕。2 の 32 乗行以上は再現せず Python へ〕と、**rowplan.rs**〔`column_counts` を `column_dists` に変え、列ごとの分布を「正確な数え上げ」か「標本」で持つ。種類が 5000 を超えた時点で最初の 4000 種＋その 1 件を標本にし、以降は `randrange(seen)` が 4000 未満のときだけ入れ替える〔Python の `sample_limit` の癖まで同じ〕。乱数は全列で 1 つを共有して、行の順・列の順に引く。標本の `range_cuts` は、並べたあと隣り合う同じ値をまとめて数え、全体の行数へ引き伸ばす〕。標本の列は軸の散らばり・重みを測らず〔Python も counts を持たない〕、管理ポイントとしては候補に出さない〉。試験: 乱数の並びと randrange を Python の値と比べる単体試験、種類が 5000・5001・5002・9000・14000 の出力〔CSV・TXT・SQLite3・同名の列・数として並べる列・同じ値が並ぶ標本〕で、軸の散らばりと分け方の候補を Python と丸ごと比べる。変異 8 件〔標本の上限・入れ替えの境目・`seen` の引き方・種・最初の標本の件数・同じ値のまとめ・先頭の取り方・乱数の棄却〕を全部検出。**確かめられていないこと**: Windows の CI での突き合わせ〔初めて動く〕・実機の出力ファイルでの標本の一致 | 2.180.0 |
| 7-81 | ワーカーの既定を Rust に切り替える〈PYTHON_REMOVAL.md の 9 節の段 5。実機チェックで問題なしの報告を受けて。`worker.rs` の `rust_chosen`〔`DATARELAY_{JOB,SPLIT,LOCAL,DIAG,QUERY}_WORKER` は未指定なら Rust、`python` だけ Python。全部の読み方をここ 1 つに集約〕。Rust が受け持たない対象は従来どおり自動で Python〔`JOB_WORKER_PYTHON`・`LOCAL_WORKER_PYTHON`・`unsupported`〕。`DATARELAY_ACCDB` は実機の ACE が未確認のため既定のまま Python。起動時に app.log へ `WORKER_DEFAULTS`。tests/__init__.py は試験の既定を python に固定し、tests/test_worker_default.py が「生の読み方を足す変異」で落ちることと既定の Rust を見張る〉。未確認: 実機での長い運用。 | 2.176.0 |
| 7-82 | 試験の「時々落ちる」の原因の特定〈`locate::tests::installs_requirements_and_reports_failure`。PATH の先頭が pip の無い仮想環境の Python（`/root/venv312`）だと、空の一覧でも `No module named pip` で必ず終了コード 1、そうでなければ必ず通る。負荷や並列とは関係が無かった。pip の無い Python のときは、確かめられない旨を出して抜ける。製品の `install_requirements` は変えない〉。Windows の CI（pip のある Python）は CI で確かめる |
| 7-84 | 期間指定つきの分割を Rust のワーカーが受け持つ〈`splitpart.rs` が、RNE を開いた直後に `periodrun::apply_dynamic_period` で相対期間を当てる（Python の `process_split_part` と同じ順序。実行の直前の確かめ直しはしない）。`splitrun::payload_of`・`jobsplit::accepts`・`app.split_worker_command` から「期間指定は Python」の振り分けを外した。`DATARELAY_SPLIT_WORKER=python` の PC は従来どおり Python〉。Python との突き合わせは `tests/test_rust_splitpart.py`。実機の Navigator での確かめは実機チェック |
| 7-74 | GPUI 化の第 3 段: 実行の記録〈desktop/ui/src/screens/logs.rs。ログの読み分けは logmodel.rs で Web 版 app.js の logparse と同じ答え。tests/parity/gpui_logmodel.json と tests/test_gpui_logmodel.py で見張る〉と予定表〈calendar.rs。‹ 今日 › で /api/calendar を読み直す〉を Web と 1:1 で描き、待ちの輪の回転・閉じる ×・クリップボードへのコピーを窓へ接続。Backend は query 付きの呼び出しとアプリのフォルダー付き Core に対応。Web との並べ画像は tests/ui-compare/gpui-stage3/。未移植と未確認〈Windows の描画・字体〉は docs/GPUI_PLAN.md の「段 3 の結果」。 |
| 8-1 | 設定の写しを整える手順を Rust へ〈desktop/core/src/settings_init.rs。app.init_settings_db・_settings_schema・ensure_schema_upgrades・ensure_settings_migrations〉。雛形・旧い置き場からのマスター作成、別のマスターの写し（.other.bak）・壊れた写し（.broken）の退避、版（無ければ更新時刻）で新旧を決める取り込み、表の作成（settings_schema.sql は app.py から写した）・列の追加・split_plans の鍵の作り直し・設定値の移行〈並列ライン数 6→12・上限 8→24。移行済みの印〉、マスターが無ければ書き戻して作る。設定を読む・書く受け口〈config::read_with・writer::transact〉が最初に1度だけ呼ぶので、写しが整っていなくても Python へ回さず Rust が整えて答える。Python との突き合わせ〈tests/test_rust_settings_init.py。同じ初めの状態 20 通りを両方へ流し、表の形・中身・控えのファイル名・持ち主の記録を比べる〉。「整っていなければ Python へ回す」と確かめていた 7 件の試験は、Rust が整えて答える形へ書き換えた。旧い config.json の取り込み〈migrate_legacy_settings。設定が空のときだけ・控え config.migrated.json は上書きしない〉も Rust へ。残り: Python が起動で行うその他の整え | 2.54.0 |
| 6-7 | M の文字の関数を Rust へ〈desktop/core/src/mlang/text.rs。Text.Length・Upper・Lower・Proper・Trim 系・Clean・Contains/StartsWith/EndsWith・Start・End・Middle・Range・At・Replace・ReplaceRange・RemoveRange・Insert・Remove・Select・Split・SplitAny・Combine・PadStart/PadEnd・Repeat・Reverse・ToList・PositionOf・PositionOfAny・Before/After/BetweenDelimiters の 35 個〉。字は Python の str と同じコードポイントで数え、スライスの負の数・範囲外の扱い・Python の例外の文〈「関数名: 理由」〉・変換の順序〈None の判定と int() の前後〉を合わせた。比べ方〈comparer〉が関数の物・1字でない埋め字・非文の挿入など、Python の TypeError の文を同じにできない物は Unsupported〈Python へ回す〉。突き合わせ: tests/test_rust_mtext.py〈26,838 通り、うち 23,672 通りを比べた。変異試験で4か所の改変を検出〉。Text.From・Format・NewGuid・Binary 系は、文化圏の書式・バイナリ型が要るので後の回 | 2.55.0 |
| 6-8 | M のリストの関数の前半を Rust へ〈desktop/core/src/mlang/list.rs。List.Count・NonNullCount・IsEmpty・First・Last・FirstN・LastN・Skip〈RemoveFirstN〉・RemoveLastN・Range・Select・Transform・TransformMany・Accumulate・Generate・Reverse・Combine・Zip・Numbers・Positions・RemoveNulls・RemoveRange・InsertRange・ReplaceRange・ReplaceValue・Repeat・Single・SingleOrDefault・AnyTrue・AllTrue・MatchesAll・MatchesAny・Split・Alternate の 34 個〉。鍵〈_key〉・並べ替え〈sort_key〉・合計〈math.fsum〉・日付を使わない物。要素は求めずにそのまま持ち回り、関数を呼ぶ物は eval::call を使う。進まずに止まらなくなる呼び方〈Alternate の count+repeat_interval が 0 以下〉は Unsupported、空のリストを桁違いに繰り返す呼び方は Python と同じ OverflowError の文。突き合わせ: tests/test_rust_mlist.py〈11,234 通り、うち 11,043 通りを比べた。変異試験で改変を検出〉。残り: Distinct・Contains 系・PositionOf 系・RemoveItems・Union・Intersect・Difference〈鍵〉、Sort・Max・Min・Sum・Average・Median・Mode・StandardDeviation〈並べ替え・合計〉、日付の並び | 2.56.0 |
| 6-9 | M のリストの関数の残りを Rust へ〈desktop/core/src/mlang/list.rs。鍵〈_key〉を使う 12 個: Distinct・IsDistinct・Contains・ContainsAny・ContainsAll・PositionOf・PositionOfAny・RemoveItems〈RemoveMatchingItems〉・Union・Intersect・Difference・ReplaceMatchingItems。合計・並べ替え 11 個: Sum・Product・Average・Median・Mode・StandardDeviation・Max・Min・MaxN・MinN・Sort〉。鍵は Python の等価関係〈true と 1 は別・1 と 1.0 は同じ・並びが違うレコードは同じ〉を文字列にして持ち、NaN・型・関数は Unsupported。合計は CPython の math.fsum の手順〈部分和・半分に丸める向き・無限大と NaN・あふれ〉を写した。標準偏差の二乗は x*x と最後の1桁が違う場合があるので、libm の pow を std::hint::black_box 経由で呼ぶ。並べ替えは安定で、reverse=True も同じ鍵の並びを保つ。比べ方が関数の物・並べ方を決める2引数の関数・日付・期間は Unsupported〈Python へ回す〉。突き合わせ: tests/test_rust_mlist.py〈関数の組合せ 約 2.1 万通り＋fsum の乱数 600 並び。変異試験で改変を検出〉。残り: List.Dates 系・Record.*・Table.*・Date.*・Text.From/Format・Number の libm 系 | 2.57.0 |
| 6-10 | M のレコードの関数を Rust へ〈desktop/core/src/mlang/record.rs。Record.Field・FieldOrDefault・FieldNames・FieldValues〈ToList〉・FieldCount・HasFields・AddField・SelectFields・RemoveFields・RenameFields・ReorderFields・TransformFields・Combine・FromList の 15 個。ToTable・FromTable はテーブルと一緒に後の回〉。フィールドの値は求めずに持ち回り、同じ名前が重なるレコードは Python の MRecord に合わせる〈組のリストを渡す物は畳まず、辞書を渡す物〈TransformFields・Combine〉は最初の位置・あとの値〉。値を名前で引く物は、あとの値。名前の指定は字・整数・真偽・小数・null を Python の str() と同じに字にし、リスト・レコードなど repr が要る物は Unsupported。突き合わせ: tests/test_rust_mrecord.py〈11,912 通り、うち 9,678 通りを比べた。変異試験で改変を検出〉。突き合わせの変換〈probe.rs〉が、レコードの値を名前で引かず位置で読んでいたので、Python の v.get(n) と同じに直した | 2.58.0 |
| 6-11 | M の日付・時刻・期間の値と演算を Rust へ〈desktop/core/src/mlang/temporal.rs。Value に Date・DateTime・DateTimeZone〈局所の日時＋UTC からの秒〉・Time・Duration〈マイクロ秒の整数〉を足した〉。Python の datetime・timedelta と同じ決まり: 年は 1〜9999、日付＋期間は日の部分だけ〈切り捨てず床〉、時刻＋期間は 24 時間で回り〈2000-01-01 に足して時刻だけ取る〉、タイムゾーン付きどうしの引き算・比べは瞬間で、並べ替えは timestamp()〈浮動小数。2^53 マイクロ秒を超える遠い年は 2 度丸めを避けて Unsupported〉。期間 × 数・÷ 数は _divide_and_round〈ちょうど半分は偶数へ〉と float.as_integer_ratio を使い、日数が 999999999 を超えれば「範囲を超えました」。コンストラクターは #date・#datetime・#datetimezone・#time・#duration。ValueError の文〈year 0 is out of range・month must be in 1..12・day is out of range for month・hour must be in 0..23 …〉・秒の小数のマイクロ秒への丸め〈round は偶数へ〉を合わせた。小数の期間・タイムゾーンのずれが ±24 時間を出る・C の int を超える値は Unsupported。突き合わせ: tests/test_rust_mtemporal.py〈18,453 通り、うち 18,062 通りを比べた。変異試験で改変を検出〉。突き合わせの変換〈probe.rs・test_rust_meval.py〉に日付・時刻・期間の出力を足した。次回: Date.*・Time.*・Duration.*・DateTime.* の関数〈文化圏の書式・現地の時刻帯が要る From・ToText・FromText は後〉 | 2.59.0 |
| 6-12 | M のテーブルの値と、作る・形を知る関数を Rust へ〈desktop/core/src/mlang/value.rs の MTable・table.rs〉。Value::Table〈列名・行・列の型。セルは求めずに持ち、誤りのセルも持てる〉と、行の読み〈番号・キーのレコード。一致なし・複数のときの文〉・列の読み〈t[列]〉・等しさ・型の判定・str〈<table N行×M列>〉。関数: #table〈Table.FromRows。引数の並びが逆の2つを Python と同じ見分け方で〉・FromRecords・FromColumns・FromValue・ColumnNames・ColumnCount・RowCount〈ApproximateRowCount〉・IsEmpty・HasColumns・Column・ToRows・ToRecords・ToColumns・TransformRows・ColumnsOfType・Schema の 17 個。列名が重なれば誤り〈MTable の検査〉。FromList〈分割関数が要る〉・ToList〈結合関数が要る〉は後の回。突き合わせ: tests/test_rust_mtable.py〈3,600 通り、うち 3,492 通りを比べた。変異試験で改変を検出〉。突き合わせの変換〈probe.rs・test_rust_meval.py〉にテーブルの出力を足した | 2.60.0 |
| 6-13 | M のテーブルの列の関数を Rust へ〈desktop/core/src/mlang/table.rs。Table.SelectColumns・RemoveColumns・RenameColumns・ReorderColumns・TransformColumnNames・PrefixColumns・DuplicateColumn・AddColumn・AddIndexColumn・TransformColumns・CombineColumns・SplitColumn の 12 個。TransformColumnTypes は文化圏の変換器〈navi_mconv の converter〉が要るので後〉。**誤りのセル**: Value::ErrorCell〈force すると誤りになる。navi_m.ErrorCell〉と、誤りの「もとの場所」〈MErrData.origin。いま求めているステップを thread_local の STEP に持ち、Thunk::get が出入りで入れ替える。where_text に「（もとは…で起きた誤り）」を足した〉。セルの計算 _cell は、失敗を ErrorCell にして残す〈Python の _cell と同じ〉。突き合わせ: tests/test_rust_mtable.py〈テーブル全体で 15,722 通り、うち 12,808 通りを比べた。入力に誤りのセルを含める。変異試験で改変を検出〈同じ結果になる等価な改変を除く〉〉 | 2.61.0 |
| 6-14 | M のテーブルの行の関数を Rust へ〈desktop/core/src/mlang/table.rs。Table.SelectRows・FirstN〈Top〉・LastN・Skip〈RemoveFirstN〉・RemoveLastN・Range・RemoveRows・AlternateRows・ReverseRows・Repeat・First・Last・FirstValue・SingleRow・InsertRows・RemoveRowsWithErrors・SelectRowsWithErrors・ReplaceErrorValues・ReplaceValue・FillDown・FillUp・Sort・Distinct・IsDistinct・MatchesAllRows・MatchesAnyRows・FindText・Max・Min・Split の 29 個〉。Sort は Python と同じ「並べ方の指定を後ろから順に安定に並べる」手順〈指定が2引数の関数のときは Python の並べ方に依るので Unsupported〉。Max・Min は Sort に [指定, 1 か 0] を渡す Python と同じ作り〈誤りの文の関数名は呼んだ名前〉。Distinct は List の鍵を行ごとに連ねる。列が無い表への InsertRows は要素を読まない、進まずに終わらない AlternateRows は Unsupported、といった Python の細部も合わせた。突き合わせ: tests/test_rust_mtable.py の行の部分〈5,572 通り、うち 5,374 通りを比べた。変異試験で改変を検出〉 | 2.62.0 |
| 6-15 | M のテーブルの見出し・転置・結合・展開・グループ化・ピボットを Rust へ〈desktop/core/src/mlang/table.rs。Table.PromoteHeaders・DemoteHeaders・Transpose・Combine〈`&` の表どうしも〉・ExpandTableColumn・ExpandRecordColumn・ExpandListColumn・AggregateTableColumn・NestedJoin・Join・Group・Unpivot・UnpivotOtherColumns・Pivot の 14 個。結合・グループ化・ピボットの鍵は List の _key を行ごとに連ねる〉。NestedJoin・Join の kind 別の行の作り方、Group の Local〈隣り合う同じ鍵だけまとめる〉・Global、Pivot の「列の値が多すぎます」誤りのセル、Combine の列の型の引き継ぎ〈全部の表で同じ型のときだけ〉を Python と同じに。Unpivot の存在しない列の誤りは Python が集合の順で返す〈順が決まらない〉ので、複数あれば Unsupported。比べ方が関数の物・PromoteAllScalars の書式〈Text.From〉・Pivot の文でない値の名前は Unsupported。突き合わせ: tests/test_rust_mtable.py の見出し〜ピボットの部分〈5,093 通り、うち 3,946 通りを比べた。変異試験で改変を検出。生き残ったのは結果が変わらない等価な改変だけ〉 | 2.63.0 |
| 6-16 | M の定数・比べ方・分け方・まとめ方・置き換え方を Rust へ〈desktop/core/src/mlang/build.rs。Order.*・定数、Comparer.Ordinal/FromCulture/Equals、Splitter.* 9 個、Combiner.* 3 個、Replacer.*、Table.FromList/ToList〉。関数の比べ方を取る List.Max/Min・Sort は Unsupported。突き合わせ: tests/test_rust_mbuild.py〈5,299 通り、うち 4,803 通りを比べた。変異試験で改変を検出〉 | 2.64.0 |
| 6-17 | M の日付・時刻・期間の部品と暦の計算を Rust へ〈desktop/core/src/mlang/calendar.rs。Date.Year/Month/Day/DayOfYear/QuarterOfYear/DaysInMonth/IsLeapYear・StartOf*/EndOf*〈Month/Year/Quarter/Day/Week〉・AddDays/Weeks/Months/Quarters/Years・DayOfWeek/WeekOfYear/WeekOfMonth、DateTime.Date/Time、DateTimeZone.RemoveZone/ZoneHours、Time.Hour/Minute/Second/StartOfHour、Duration.Days〜TotalSeconds、Date/DateTime/Time.ToRecord〉。タイムゾーン付きの StartOf/EndOf が時差を落とす Python の挙動、9999 年 12 月の DaysInMonth の誤り、Add*Months の月末寄せを Python と同じに。現在の時刻・文化圏・文字変換・年の範囲外・型違い〈AttributeError〉は Unsupported。突き合わせ: tests/test_rust_mcalendar.py。変異試験で改変を検出〈月末寄せの改変は結果が Unsupported になるだけの等価〉 | 2.65.0 |
| 6-18 | M の日付・日時・時刻・期間への変換と期間の文字を Rust へ〈desktop/core/src/mlang/convert.rs。Date.From・DateTime.From・Time.From〈日付・日時・時刻どうしと整数の通し番号〉、Duration.From・FromText〈期間の文字 d.hh:mm:ss.fff の読み取りを ASCII だけ Python の正規表現と同じに〉・ToText、Date.FromRecord〉。文字から日付・日時・時刻を読む処理〈文化圏・書式〉・小数の通し番号〈丸め〉・DateTimeZone.From〈実行 PC の時差〉・Unicode の数字や空白を含む期間の文字は Unsupported。突き合わせ: tests/test_rust_mconvert.py〈1,567 通り、うち 1,338 通りを比べた。変異試験で改変を検出。生き残ったのは結果が変わらない等価な改変だけ〉 | 2.66.0 |
| 6-19 | M の日付・時刻の書式と文化圏の曜日・月の名前を Rust へ〈desktop/core/src/mlang/datefmt.rs。Date/DateTime/DateTimeZone/Time.ToText〈書式の字 yyyy・MMMM・dddd・h・tt・f・F・zzz・g・引用・逃がし、標準の 1 字 d・D・t・T・g・G・f・F・M・Y・s・u・o、文化圏の既定の書式、`書式 or 文化圏` の選び方〉、Date.DayOfWeekName・MonthName、Text.From〈日付・時刻・期間・文・真偽・null〉。文化圏の表は ja-JP・en-US・en-GB・de-DE・fr-FR。convert.rs・build.rs の期間の文字・to_text もここを使う〉。数の書式〈Text.From の数〉・書式が文でも null でもない値・日付でない値は Unsupported。突き合わせ: tests/test_rust_mdatefmt.py〈5,767 通り、うち 5,190 通りを比べた。変異試験で改変を検出。生き残ったのは結果が変わらない等価な改変〈時差は 60 秒の倍数〉だけ〉 | 2.67.0 |
| 6-20 | M の数の書式を Rust へ〈desktop/core/src/mlang/numfmt.rs。Number.ToText、Text.From の数。標準の書式 N・F・P・C・D・E・X・G・R〈精度 0〜99〉、自分で書く書式〈0・#・,・.・%・‰・'…'・\x・';' の正負ゼロ〉、素の形〈1E-05 など〉、NaN・∞。丸めは conv.rs の Dec〈Decimal の ROUND_HALF_UP〉。`書式 or 文化圏` の選び方は日付と同じ〉。有効桁 28 に収まらない物・2^53 以上の整数の割り算・書式が文でも null でもない値・Unicode の数字を含む書式は Unsupported。突き合わせ: tests/test_rust_mnumfmt.py〈13,318 通り以上、うち 12,559 通り以上を比べた。変異試験で改変を検出。生き残ったのは結果が変わらない等価な改変〈D の桁の最小・2 区切りのときの負の判定〉だけ〉 | 2.68.0 |
| 6-21 | M の文字から日付・日時・時刻を読む処理を Rust へ〈desktop/core/src/mlang/datetext.rs。Date.FromText・DateTime.FromText・Time.FromText、Date.From・DateTime.From・Time.From の文の分。Python の正規表現〈先頭固定・先頭から探す・後戻り〉を同じ答えの手順に書き直した: 年が先〈2024-01-02・2024年1月2日・20240102〉・年が後ろ〈文化圏の並び〉・年と月だけ・2 桁の年・月の名前〈ja・en・de・fr の月と略称〉・時刻〈午前午後・AM/PM・a.m./p.m.・時分秒・小数の秒〉。書式の指定〈[Format="yyyyMMdd", Culture=…]〉は書式の字を数字の並びに直して全体一致〈後戻り付き〉〉。「10月1日」〈今年を使う〉・ASCII 以外の十進数字・書式が文でない値は Unsupported。NFKC は unicode-normalization。突き合わせ: tests/test_rust_mdatetext.py〈7,000 通り以上。変異試験で改変を検出。生き残ったのは結果が変わらない等価な改変〈À の範囲の端・hh の名前〉だけ〉 | 2.69.0 |
| 6-22 | M の列の型の変換を Rust へ〈Table.TransformColumnTypes〈desktop/core/src/mlang/table.rs〉と、型ごとの変換 `convert_to`〈convert.rs。text・number〈Int64 系は偶数丸め・Currency は 4 桁・Percentage〉・date・datetime・time・duration・logical・any 系・その他の型の検査〉。変換できないセルは誤りのセルとして残す〈null と誤りのセルは飛ばす〉。文化圏と MissingField の指定。型の名前 Int64.Type など 31 個を定数に〈build.rs〉。to_number に日付・日時・時刻・期間の通し番号への変換を足した〈conv.rs〉。巨大な通し番号で chrono が panic しないよう範囲外を Unsupported に〉。突き合わせ: tests/test_rust_mtypes.py〈3,247 通り、うち 3,084 通りを比べた。変異試験で改変を検出。生き残ったのは結果が変わらない等価な改変〈誤りのセルを飛ばす分岐〉だけ〉 | 2.70.0 |
| 6-23 | M の小さな関数を Rust へ〈desktop/core/src/mlang/misc.rs。Record.ToTable・FromTable〈名前の重複を畳まない〉、Lines.FromText〈str.splitlines〉・ToText、Character.FromNumber・ToNumber、Logical.From〈convert.rs の to_logical〉、List.Dates・DateTimes・Durations・Times〈`s + i * step`。temporal の add_dur を使い、範囲外は Unsupported。個数が 0 以下なら型に関わらず空のリスト〉、Text.Format〈`#{n}`・`#[名前]` を Python の正規表現どおりに。リストの負の添字・index-sized integer を超える添字の誤りの文〉、そのまま返す Value.RemoveMetadata・Table.Buffer・List.Buffer・Binary.Buffer・Table.StopFolding・Table.ConformToPageReader〉。単独のサロゲート・ASCII 以外の数字・文でない書式・100 万を超える個数は Unsupported。突き合わせ: tests/test_rust_mmisc.py〈3,000 通り以上、うち 2,200 通り以上を比べた。変異試験で改変を検出。生き残ったのは結果が変わらない等価な改変だけ〉 | 2.71.0 |
| 6-24 | M の数学関数と値・型の問い合わせを Rust へ〈desktop/core/src/mlang/mathfn.rs: Number.Sin・Cos・Tan・Atan・Exp・Ln・Log10・Log。C の libm〈Python の math と同じ〉を `black_box` 越しに呼ぶ。sin 系の無限大は math domain error、exp の桁あふれは math range error、Ln・Log10 は 0 以下を誤りにせず -∞・NaN、Log は 0 以下を math domain error。底が 1〈ZeroDivisionError の文が版で違う〉・底が数でない値は Unsupported。values.rs: Value.Is・As・Type・Equals・NullableEquals・Compare・ReplaceType・Metadata・FromText〈数 → 日時 → 真偽 → 文の順〉、Type.Is・TableColumn・ListItem・NonNullable、Error.Record、Diagnostics.Trace、Function.Invoke・InvokeAfter〉。型でない値を型として渡す入力〈Python は AttributeError〉は Unsupported。突き合わせ: tests/test_rust_mvalues.py〈7,100 通り以上、うち 6,300 通り以上を比べた。変異試験で改変を検出。生き残ったのは結果が変わらない等価な改変〈NaN の対数の分岐〉だけ〉 | 2.72.0 |
| 6-25 | M の「いま」に依る関数を Rust へ〈desktop/core/src/mlang/clock.rs。DateTime.LocalNow・FixedLocalNow、DateTimeZone.LocalNow・FixedLocalNow・UtcNow・FixedUtcNow・From、Date.IsInCurrentMonth・IsInCurrentYear・IsInPreviousMonth、DateTime.IsInPreviousNDays。「いま」は固定できる〈`clock::set_now`。Python の Host(now=…) に当たる。試験と下読みで使う〉。固定がなければこの PC の現地時刻〈秒まで〉。現地の時差は chrono::Local の「UTC → 時差」だけを使い、前後 1 日の時差を候補に検算して選ぶ〈直接「現地時刻 → 時差」を引くと、切り替えの境目ちょうどで Python と食い違った〉。曖昧な 1 時間は早い方〈Python の fold=0〉、存在しない時刻・1971 年より前・2038 年以降は Unsupported〉。試験 `tests/test_rust_meval.py` の both に now・tz を足した〈Python は Host(now=…)・M_NOW、Rust は m_eval の now。TZ は POSIX だけ〉。突き合わせ: tests/test_rust_mclock.py〈10 の時差 × 19 の時刻。夏時間の前後を含む。変異試験で改変を検出。生き残ったのは結果が変わらない等価な改変〈日数の上限の桁〉だけ〉 | 2.73.0 |
| 6-26 | M の大文字小文字を無視する比べ方を Rust へ〈casefold〈desktop/core/src/casefold.rs。表は desktop/tools/gen_casefold.py が作る casefold_tables.rs〈1,530 字。Python 3.12 の Unicode 15.0〉。ß → ss・ﬁ → fi・ς → σ など Python の str.casefold() と同じ〉。Comparer.OrdinalIgnoreCase・Comparer.FromCulture(…, 真)〈build.rs の comparer〉。名前に IgnoreCase を含む比べ方を渡したときだけ、文を casefold で畳んで比べる〈Python の _ignore_case・_key(v, ci)〉: List.Distinct・IsDistinct・Contains・ContainsAny・ContainsAll・PositionOf・PositionOfAny・RemoveItems・RemoveMatchingItems・Union・Intersect・Difference〈list.rs の key_with〉、Text.Contains・StartsWith・EndsWith・PositionOf〈text.rs〉、Table.Distinct・Join・NestedJoin・Group〈table.rs。Join 系は比べ方のリストのどれかが IgnoreCase なら無視する・Group はリストを使わない〉。これまで IgnoreCase の比べ方はすべて Python へ回していた〉。突き合わせ: tests/test_rust_casefold.py〈Unicode の全部の字 1,112,064 字と、複数字に広がる字の並びを Rust と Python で畳んで比べる〉、tests/test_rust_mignorecase.py〈27,000 通り以上。変異試験で改変を検出〉 | 2.74.0 |
| 6-27 | Power Query のクエリの集まりを Rust へ〈desktop/core/src/mlang/document.rs。navi_m.Query・read_queries・Document: 貼り付けた式を、section の文書・`// 名前` の行で区切った複数のクエリ・1 本のクエリに読み分ける〈区切りの前に式があればコメント扱い・区切りで読めないときは全体を 1 本として読み直し・同じ名前は誤り〉。名前・主のクエリ〈参照されていない・補助でも関数でもない最後〉・補助クエリ〈is_helper_name の正規表現〉・種類・適用したステップとその式の場所〈貼り付けた全体の中の位置〉・つながり・足りない名前〈木歩きの規則は missing_names と同じ〉・「取り出した表」を使うか。名前が id の束縛・欄・引数〈Python の汎用の木歩きが id の節と取り違える〉・クエリが無い section の主のクエリ〈IndexError〉は Unsupported。評価〈evaluate〉は次の回〉。突き合わせ: tests/test_rust_mdocument.py〈手で書いた 130 余りの文書と、評価器の試験の 240 の式。変異試験で改変を検出。生き残ったのは結果が変わらない等価な改変〈区切りの `///`・1 本のときの名前・section の見分け・型の名前の除外〉だけ〉 | 2.75.0 |
| 3 の残り | クエリの保存（M の式を読むので段 6 と一緒に）、マスタの取り込み・出力でできること（EXCEL・pywin32 を使うので段 4 と一緒に）、RNE を読む受け口（期間の対象・RNE の形・値ごとの試し表示。RNE の読み方と一緒に段 5 で）、記録の消去と付け替え（実行中かを見るので実行と一緒に）、スケジューラーと実行の記録（実行の待ち行列・実行中かどうか・取り直しと一体なので、実行の段 4・5 と一緒に移す） | これから |
| 3 | 画面の読み書き（対象・設定・カレンダー）とスケジューラー | これから |
| 4 | テキスト読取・結合・並べ替え・出力（xlsx・SQLite・ACCDB） | これから |
| 5 | Navigator API（DLL・ワーカー） | これから（実機で確かめる） |
| 6 | Power Query（M 言語） | これから |
| 7 | Python を外す（サイドカー・pip・Python の検出） | これから |

分からないこと（実機で確かめる）: Navigator の DLL と Access（COM）は、この開発の環境では動かせない。Windows 向けのコンパイルと静的な試験までは手元で確かめ、動くかは段ごとに実機で確かめる。

## 付録: 実装の中身

| ファイル | 中身 |
|---|---|
| `sidecar.py` | 窓口。DPA の `program/sidecar.py` と同じ枠の形 |
| `desktop/src/frame.rs` | 枠の読み書き（DPA と同じ） |
| `desktop/src/locate.rs` | アプリのフォルダ・Python・作業場所の探し方（ブラウザ版と同じ決まり） |
| `desktop/src/sidecar.rs` | 中身の起動・問い合わせ・監督（止まったらすぐ起こし直す・終わるときは必ず止める） |
| `desktop/src/router.rs` | 振り分け（画面のひな形・静的ファイル・窓の操作・保存の受け止め・それ以外は中身へ） |
| `desktop/src/main.rs` | 窓・起動画面・通知領域・× の判断・終了の後始末・ダイアログ・通知・自己診断 |
| `desktop/src/selftest.js` | 本物の WebView の中から確かめる自己診断 |
| `desktop/selftest_runner.py` | 自己診断の3つの型を外から流す係 |
| `migration/route_plan.json` | 94 ルートの移行先 |

自己診断の流し方:

```
cd desktop && cargo build
python desktop/selftest_runner.py desktop/target/debug/DataRelay --wrap "dbus-run-session -- xvfb-run -a"   # Linux
python desktop/selftest_runner.py desktop/target/release/DataRelay.exe                                      # Windows
```
| 6-28 | Power Query のクエリの一覧・保存・取り込みを Rust が答える〈desktop/core/src/mqueries.rs。GET /api/m-queries〈使っている対象・中のクエリ名・出す既定のクエリ・読めない式の理由〉・POST /api/m-queries〈式を読んで確かめて保存。同じ名前は断る〉・POST /api/m-queries/import〈JSON の持ち出しと式そのもののテキスト〉。masters.rs の upsert に「書く前の確かめ」を足し、取り込みを受け取る・読む・保存するの3段に分けて共用。EXCEL・.odc・JSON として読めない文・新しい名前が重なる取り込み・パスの区切りを含むファイル名は Python へ回す〉。突き合わせ: tests/test_rust_mqueries.py〈同じ手順を両方に流して答え・写し・マスターを比べる。変異試験 26 件をすべて検出〈初回は 2 件が生き残り、入力を足して検出〉〉 | 2.76.0 |
| 6-29 | 後処理の言葉の表と、繰り返し列の展開の候補探しを Rust が答える〈desktop/core/src/post.rs。navi_post の OPS・AGGS・GROUP_AGGS〈GET /api/post/meta〉と、find_repeats・repeat_by_layout・repeat_problems・repeat_summary〈POST /api/m-query/repeat〉。手順の整え方は config.rs〈2.8.0〜〉。M の式への組み立て〈compile〉は、使う受け口〈add-step・to-query〉の段で移す。番号が 64 ビットを超える列名・NUL を含む列名・int() が読めない指定〈Python は layout_error の文を返す〉・位置が重なる型〈Python の set の順は実行ごとに変わる〉は Python へ回す〉。突き合わせ: tests/test_rust_post.py〈手で書いた 60 余りの場合と、乱数の列名 400 通り。変異試験 34 件のうち 31 件を検出。生き残った 3 件は結果が変わらない同値の改変〈フィルター後の少なさの判定・番号の長さの比較・範囲の端。範囲の端は 20 万通りの探索でも差が出なかった〉〉 | 2.77.0 |
| 6-30 | 後処理の手順を M の式に直して足す部分を Rust が答える〈desktop/core/src/poststeps.rs。navi_post の式への組み立て〈m_text・m_name・m_ref・_field・各手順の式・繰り返し列の展開の長い式・ステップ名の重なり避け〉と、足りないところの言葉〈step_problems・problems〉、navi_mrun.add_step〈let の最後のステップのあとに足す・let でなければ「ソース」に包む・足したあとも読めるか確かめる〉・post_starter。POST /api/m-query/add-step と POST /api/post/to-query〈名前が重なれば「 (2)」〉。辞書でない手順・後処理は Python へ回す〉。突き合わせ: tests/test_rust_poststeps.py〈全部の手順 17 種×書き方の違う式 23 種と乱数 300 通りで、足した式を一字ずつ比べる。変異試験 32 件のうち 28 件を検出。生き残った 4 件は同値の改変〈手順の整形で列名の前後の空白は取れている・in の直後が単語の字なら式が読めない・in の前のコンマは式が読めない・手順が 1 つ以上あれば空にならない〉〉 | 2.78.0 |
| 6-31 | 「フォルダーから作る」の式の組み立てを Rust が答える〈desktop/core/src/folderquery.rs。navi_mrun.build_folder_query〈Folder.Files・直下のファイル・拡張子と隠しファイルと ~$ の除外・ファイル名の絞り込み・Excel.Workbook の先頭シートか指定シート・ファイル名の列の有無〉と POST /api/m-query/build〈旗は JSON の false のときだけ「しない」〉。フォルダーの中を調べる /api/m-query/folder と、見本のファイルの候補を出す /api/m-query/samples は、ファイルを読んで評価するので、表を読む段で移す〉。突き合わせ: tests/test_rust_mfolder.py〈フォルダー 10 種×シート×絞り込み、旗 8 種の組み合わせなど 340 通り余りで式を一字ずつ比べる。変異試験 14 件をすべて検出〈初回は 1 件が生き残り、入力を足して検出〉〉 | 2.79.0 |
| 6-32 | M の「このアプリでは使えない口」を Rust へ〈desktop/core/src/mlang/unavailable.rs。navi_msource._unsupported の 29 の名前〈Web.Contents・Web.Page・OData.Feed・SharePoint.*・Sql.*・Oracle.Database・Odbc.*・OleDb.*・Access.Database・AnalysisServices.Database・PowerBI.Dataflows・Exchange.Contents・ActiveDirectory.Domains・Salesforce.Data・Pdf.Tables・Xml.*・Hdfs.Files・AzureStorage.Blobs・Python.Execute・R.Execute・Html.Table・Parquet.Document〉。引数 0〜12 個を受け〈13 個以上は多すぎる〉、引数は求めずに名前を挙げて断る〉。残りの未移植の名前は 18 個〈ファイル・フォルダー・Excel・CSV・JSON・バイナリの口と、乱数・GUID・Expression.*〉。突き合わせ: tests/test_rust_munavailable.py〈29 の名前×呼び方 40 通り近く。変異試験 7 件をすべて検出〉 | 2.80.0 |
| 6-33 | M のバイナリ値を Rust へ〈Value::Binary〈バイト列〉。desktop/core/src/mlang/binary.rs。#binary〈base64 の文か 0〜255 の並び〉・Binary.FromText・Binary.Length・Text.FromBinary〈文字コード指定があればそれ、無ければ BOM → UTF-8 → cp932〉・Text.ToBinary・Lines.FromBinary。文字コードの番号は navi_mlib._codec の表〈utf-8・utf-16-le/be・ascii・cp1252・cp932・utf-32-le・euc_jp・iso2022_jp〉。型の名前は binary・等しいかはバイトの比較・大小は比べられない・Text.From は base64。決められない場合は Python へ回す〈euc_jp・iso2022_jp の非 ASCII・utf-32 の壊れたバイト・cp932・cp1252 への非 ASCII の書き出し・崩れた base64・範囲外のバイト・並びなどの文字コード番号〉〉。残りの未移植の名前は 12 個〈File.Contents・Folder.Files・Folder.Contents・Excel.Workbook・Excel.CurrentWorkbook・Csv.Document・Json.Document・乱数 3・Expression.* 2〉。試験の道具の出力の切り方も直した〈JSON の最後の行を splitlines で切ると、U+2028 で割れる〉。突き合わせ: tests/test_rust_mbinary.py〈3,100 通り余りと、乱数のバイト列 400 通りで、全部の文字コードを比べる。変異試験 37 件のうち 36 件を検出〈初回は 3 件が生き残り、入力を足して 2 件を検出。残る 1 件は、M の数は整数で表せる小数を整数にそろえるので現れない入力〉。Text.From〈バイナリ〉が base64 になる差は、この試験が見つけた〉 | 2.81.0 |
| 6-34 | M の Csv.Document・Json.Document を Rust へ〈desktop/core/src/mlang/csvjson.rs。CSV は CPython の csv.reader〈Modules/_csv.c の状態遷移。方言は excel〉と同じ区切り方〈StringIO の行の分け方・引用符・二重の引用符・引用符のあとの字・欄の中の改行・入力の終わりの読みかけの欄・空の行〉。区切り〈既定はカンマ・複数字は split・QuoteStyle.None は split〉・Columns〈数・名前の並び・重なる名前は誤り〉・Encoding〈binary.rs の _decode〉。JSON は正しい形だけを読む〈数・エスケープ・サロゲートの組・重なるキーは最初の位置に最後の値〉。崩れた JSON・NaN・Infinity・18 桁を超える整数・入れ子 150 超・lone surrogate・csv が受けない区切り・NUL・131072 字を超える欄は Python へ回す。下読みの行数の上限〈Host.row_cap〉は、評価の外側の文脈〈Host〉を移す段で足す〉。残りの未移植の名前は 10 個〈File.Contents・Folder.Files・Folder.Contents・Excel.Workbook・Excel.CurrentWorkbook・乱数 3・Expression.* 2〉。突き合わせ: tests/test_rust_mcsvjson.py〈4,600 通り近くの CSV・JSON の入力と、乱数 900 通り。変異試験 33 件のうち同値と判断した 3 件〈空の行は行の終わりの印があるので無い・直後の resize が切り詰める・整数の桁の上限は同じ値を返す余裕〉を除いて検出。突き合わせは「Rust が答えた物」だけを比べるので、Rust が答えるべき入力で逃げる退行を見つけるため、よくある形は Rust が答えることを別に確かめる試験を足した〉 | 2.82.0 |
| 6-35 | M のファイルを読む口を Rust へ〈desktop/core/src/mlang/files.rs・host.rs。File.Contents〈場所の確かめ・無ければ DataSource.NotFound〉・Folder.Files〈os.walk と同じ順: 大文字小文字を無視した名前順・下のフォルダーは深さ優先・リンクの先には入らない・読めない物は読み飛ばし〉・Folder.Contents〈直下。フォルダーの Content は遅延の表〉。表の形は Python と同じ〈Content・Name・Extension・Date accessed・Date modified・Date created・Attributes〈Content Type・Kind・Size・ReadOnly・Hidden・System・Directory・Archive・Device・Normal・Temporary〉・Folder Path〉。時刻は fromtimestamp(t).replace(microsecond=0)〈この PC の現地時刻。マイクロ秒の偶数丸めで切り上がる場合も同じ〉。作成日時は Windows では作成された時刻・Linux では inode の変更時刻。属性は Windows ではファイルの属性・Linux では名前の先頭の「.」と access(W_OK)〈libc〉。値の型 MBinary を、場所からの遅延読み込みにした〈中身は読むときに初めて読む〉。評価の外側の文脈 host.rs〈場所の読み替え。無ければそのまま〉を足した。Python と同じに決められない場合は Python へ回す〈pathlib が整える場所の書き方・名前が UTF-8 でない・大文字小文字だけが違う名前・1971 年より前と 2038 年以降の時刻・読めないファイル・Windows でも Linux でもない OS〉〉。残りの未移植の名前は 7 個〈Excel.Workbook・Excel.CurrentWorkbook・乱数 3・Expression.* 2〉。突き合わせ: tests/test_rust_mfiles.py〈実ファイルの木を一時のフォルダーに作り、時差の違う 6 つの TZ・夏時間の境目の時刻で比べる。最終アクセス時刻は、読む式が動かすので、読まない試験と読む試験を分けた〉。変異試験 30 件のうち、同値の 1 件〈偶数丸め: 10 億台の秒の double では、小数部がちょうど 0.5 マイクロ秒の値を作れない〉を除いて検出〈区切りの足し方は、単体の試験で検出〉。Windows の判定〈pathlib のきれいな場所・ファイルの属性・作成日時・リンク〉は、手元の Linux では動かせないので、Windows の CI が確かめる〉 | 2.83.0 |
| 6-36 | M の Excel.Workbook・Excel.CurrentWorkbook を Rust へ〈desktop/core/src/mlang/xlsx.rs・xmlmini.rs・zipmini.rs。Python の速い読み口 navi_mxlsx と同じ読み方だけを移す: ZIP〈保存・deflate。CRC・名前の食い違い・暗号・ZIP64 などは Python へ〉、XML〈名前空間・実体・CDATA・コメント。DOCTYPE・UTF-8 以外・壊れた形は Python へ〉、日付の書式の判定〈openpyxl の is_date_format・is_timedelta_format と、東アジア版の組み込み書式〉、シリアル値の変換〈from_excel の丸め・1900 年の閏年の補正・1904 年起点・範囲外は #VALUE!〉、t="d" の ISO 8601、共有文字・インライン文字、使っている範囲、テーブル、名前付き範囲〈「シート!範囲」の形だけ。式は Python へ〉。見出しの昇格は Table.PromoteHeaders と共通の関数にし、PromoteAllScalars の数・日付の見出しも文字にできるようにした。下読みの上限〈Host.row_cap〉と開いたブックの控えは、評価の外側の文脈を移す段で足す〉。残りの未移植の名前は 5 個〈乱数 3・Expression.* 2〉。突き合わせ: tests/test_rust_mxlsx.py〈openpyxl・LibreOffice・手で組んだ XML・乱数のブック。変異試験 109 件のうち、同値と判断した物〈止めた印の中身・到達しないシートの有無・秒の小数の丸め・足りない側の割り算の偶数丸め・divmod の負の側と床の補正・共有文字の負の番号〉を除いて検出〉 | 2.84.0 |
| 6-37 | M の評価の外側の文脈 Host を Rust へ〈desktop/core/src/mlang/host.rs。場所の読み替え〈6-35〉に、下読みの行数の上限〈row_cap。0・無しは上限なし〉・省いたことの書き留め〈notes。同じ文は 1 回〉・読んだフォルダーの記録〈files_read。Folder.Files のみ〉を足した。`begin`〜`end` の間だけ働く〈Python で Host が渡されている間に当たる〉。Csv.Document〈行を上限で止める〉・Excel.Workbook〈シート・テーブル・名前付き範囲の先頭の行だけ読む〉が使う。開いたブックの控え〈Host.cache〉は持たない〈同じ式の中で同じブックを読み直すだけで答えは変わらない〉。file_cap は Python でも使われていないので移さない。突き合わせの Python 側は、評価ごとに Host を渡す形にし、答えに notes・files を添えて比べる。tests/test_rust_mxlsx.py・test_rust_mcsvjson.py・test_rust_mfiles.py に試験を足し、変異試験 8 件はすべて検出〉。残りの未移植の名前は 5 個〈乱数 3・Expression.* 2〉。 | 2.85.0 |
| 6-38 | M のクエリの集まりの評価 Document.evaluate を Rust へ〈desktop/core/src/mlang/document.rs の `Document::evaluate`。主のクエリ〈名前なし・空の名前〉・名前を指したクエリ・ステップまでの値〈let の外側の各ステップ。先に全ステップを組む〉・外から渡す値〈取り出した表。渡されないときは理由を言って止める〉・無いクエリの誤り〈あるのは …〉・誤りの query〈最初に気づいたクエリ〉。クエリどうしの参照・循環は遅延の値〈Thunk〉が受け持つ。評価の外側の文脈は 6-35・6-37 の host.rs〉。残りの未移植の名前は 5 個〈乱数 3・Expression.* 2〉。突き合わせ: tests/test_rust_mdoceval.py〈77 事例。変異試験 12 件のうち、何も変えない 2 件と、整形で置き換えられなかった 2 件を除いて検出〉 | 2.86.0 |
| 6-39 | 画面「フォルダーから作る」の調べを Rust が答える〈desktop/core/src/folderquery.rs。POST /api/m-query/folder: フォルダーの中の Excel〈rglob と同じく下のフォルダーまで・リンクのフォルダーには入らない・拡張子 .xlsx .xlsm の大小を問わず・~$ 始まりを除く・名前の大文字小文字を無視した並び・先頭 200 件〉と、先頭 5 ブックのシート名〈ブックの中の XML から。openpyxl が読むのと同じ条件〈[Content_Types].xml のブックの部品〉を確かめる〉。POST /api/m-query/samples: サンプル ファイルのクエリの最後のステップ〈…{番号}[Content]〉を探して、元の表のファイルを並べる〈Rust の M で評価。下読みの行数の上限 1000・場所の読み替え。式の文字の位置は貼り付けた文字のまま〉〉。Python と同じと言い切れない場合は Python へ回す〈読めない・壊れたブック・pathlib が整える場所・大文字小文字だけが違う名前・値の文字にする形が決まらない物・誤りのセル〉。残りの Python のルートは 55 本。突き合わせ: tests/test_rust_mfolder.py〈Flask の窓口と Rust の答え口に同じ問い合わせ。変異試験 18 件のうち、同値の 3 件〈使われない列名・先頭の空白・何もしない行〉を除いて検出〉 | 2.87.0 |
| 6-40 | 画面の式の下読み POST /api/m-query/preview を Rust が答える〈desktop/core/src/mpreview.rs。クエリの並び〈ステップ・つながり・種類・ステップの場所・補助〉・足りない名前の知らせ・選んだクエリとステップ・評価〈Rust の M。場所の読み替えと下読みの行数の上限 1000 の文脈を渡す〉・先頭 200 行・列の型〈M の型 → 出力の型。型の無い列は中身から〉・誤りのセル〈数と、セルに出す形〉・誤りの場所〈クエリ・ステップ・もとの場所・書き方の誤りの行と桁〉・かかった時間。Python は評価が戻ると文脈を外すので、そのあとで求めるセルは文脈なし〈場所を読み替えず、行数の上限も無い〉。ここも同じに外す。取り出した表を使う後処理の式〈見本が要る〉・64 ビットに収まらない数は Python へ回す〉。MType::name を足した。残りの Python のルートは 52 本。突き合わせ: tests/test_rust_mpreview.py〈Flask の窓口と Rust の答え口に同じ問い合わせ 150 件余り。窓口が navi_mrun.datetime を差し替えて isinstance の判定が変わるので、この試験では差し替えない。変異試験 20 件のうち、同値の 2 件を除いて検出〉 | 2.88.0 |
| 6-41 | 後処理の下読み POST /api/post/preview を Rust が答える〈desktop/core/src/postpreview.rs。見本の控え〈この PC の runtime/post_sample/<対象の id>.json〉を読み、列の型に戻して M の表にする〈整数・数・日付・日時は Python の int・float・datetime.fromisoformat と同じ読み方。空のセルは null。戻せなければ文字のまま〉・手順を式に組む〈poststeps の compile_steps〉・手順の番号から止まるステップを決める・手順ごとの表の大きさと列と型〈step_info〉・クエリを選ぶ後処理〈出す名前は query_out → クエリの既定〉・見本の説明〈input〉・見本が無いときの言葉〈no_sample〉。評価と答えの組み立ては m-query/preview〈6-40〉の mpreview を、「取り出した表」の入力つきで使う。見本の控えが無く後処理が掛かっていない対象は、出力ファイルから読む道〈app.viewer_files・read_preview_data〉なので Python。数字で始まって形が合わない日付・非 ASCII の数字・文字でないセルは Python〉。mlang に py_int・py_float を足した。残りの Python のルートは 51 本。突き合わせ: tests/test_rust_mpostpreview.py〈Flask の窓口と Rust の答え口に同じ問い合わせ 180 件余りと、文字 52 種の型戻し。変異試験 27 件のうち、同値の 3 件〈手順の番号の上限・止まった手順の境・何もしない行〉を除いて検出〉 | 2.89.0 |
| 6-42 | 登録内容の持ち出し GET /api/bundle/info・GET /api/bundle/export を Rust が答える〈desktop/core/src/bundle.rs。部分〈対象の登録・予定・読取マスタ・結合マスタ・クエリ〉の選び方・対象の絞り込み〈使う読取マスタ・結合マスタ・クエリだけに〉・id を落として名前で結び直す〈layout_name・recipe_name・mquery_name・post.query_name〉・予定の整え方〈normalize_rule。Python の int・isdigit・正規表現の読み方を、26 通りの入力と答えの組で確かめる〉・manifest・README・ZIP〈Rust が deflate で作る。zipmini.rs に書き出しを足した。Python の zipfile が読める形〉・ファイル名〈1 つだけなら部分の名前・対象を選べばその名前〉。本文のバイト列を試験で比べるため、答え口の出力に body_b64 を添えた〉。持ち込み POST /api/bundle/import は、書き込みを移す段で。残りの Python のルートは 51 本。突き合わせ: tests/test_rust_mbundle.py〈ZIP の中の名前と JSON の中身を比べる。変異試験 20 件のうち、同値の 1 件を除いて検出〉 | 2.90.0 |
| 6-43 | 登録内容の持ち込み POST /api/bundle/import を Rust が答える〈desktop/core/src/bundle.rs。一式の ZIP〈zipmini で読む。覚書がなくても、入っているファイルの名前と印から読む〉でも部分の JSON でも受け、?parts= で選んだ部分だけを入れる。読取マスタ・結合マスタ・クエリは masters の取り込みを共有〈merge_items を切り出した〉、対象は名前で突き合わせて足す・置き換える〈同じ名前が複数あれば登録順に 1 件ずつ当てる・予定は消さない・使う読取マスタ・結合マスタ・クエリは名前で結び直し、無ければ覚書〉、予定は対象の名前で結び直す。件数の上限〈対象 2000・予定 200〉。読めるかどうかの決定は、書き込みの前にすべて済ませる〈途中で Python へ回して二重に書かないため〉。ZIP・JSON として読めない形・multipart・件数の型が決まらない形は Python へ回す。答え口の入力に body_b64 を添えた〉。残りの Python のルートは 50 本。突き合わせ: tests/test_rust_mbundle.py〈同じ手順を別々の写しへ流して答えと写しの中身を比べる。変異試験 37 件を検出〉 | 2.91.0 |
| 6-44 | 画面の下読み POST /api/m-query/preview が、「取り出した表」を使う式〈後処理に使うクエリ〉でも答える〈desktop/core/src/postpreview.rs の inputs_for が post_inputs_for と同じ。対象を指定すればその対象の見本、無ければこのクエリを後処理に使っている対象のうち見本の控えがあるもの。見本の説明〈input_sample〉も同じ。見本が見つからない・出力ファイルから読む道は Python へ回す〉。ルートの数は変わらない〈50 本〉。突き合わせ: tests/test_rust_mpreview.py〈見本を置いて、対象の指定・クエリからの探し方・見本の無い対象・先頭の対象に控えが無いとき次の対象へ。変異試験 12 件のうち、同値の 1 件を除いて検出〉 | 2.92.0 |
| 7-73 | ふつうの 1 本の実行の同時出力（主の形式の公開のあと、同じ中間データから残りの形式も作って公開）を Rust のワーカーが受け持つ〈desktop/core/src/finish.rs の `publish_extras`・`extra_format_note`・`Extras`。`jobrun::eligible` が、値ごとに分けて出す対象でない同時出力の対象を断らなくなった。形式ごとに 保留の適用 → 変換 → 公開で、1 つ転んでも残りは続ける。同時出力があるときは直接 XLSX にせず、前回と同じなら更新しないも止める〉。tests/test_rust_jobrun.py に、結果・同時出力の行・公開先と控え・進み具合の板・偽の DLL の呼び出し・結果の 1 行の突き合わせ〈形式の組み合わせ・控えと保留・失敗〉を足し、保留の適用を抜く変異で落ちることを確かめた。既定は Python のまま〈DATARELAY_JOB_WORKER=rust で選ぶ〉。未確認: 本物の DLL・Windows 実機・ACCESS の同時出力。 | 2.169.0 |
| 7-75 | 後処理（取り出した表に M の式を当ててから変換へ渡す）と、値ごとに分けて出す対象の同時出力を Rust のワーカーが受け持つ〈desktop/core/src/postrun.rs〔run_post・post_process・save_post_sample・summary・note〕と finish.rs の `finish`〔後処理 → 変換 → 公開。手順もクエリで選ぶ形も当てる。XLSX は直接受信せず CSV を通す〕。`jobrun::eligible` と `localrun::route` は、Rust の M が読めない後処理だけを断る。値ごとのファイル〈variantfile.rs〉も後処理と同時出力を通す〉。tests/test_rust_postrun.py〔ふつうの 1 本・値ごと・親の振り分け・中身の固定・突き合わせが盲目でないこと〕と tests/test_rust_localrun.py〔手元の対象〕・test_rust_variantfile.py で、Python との結果・公開先・進み具合の板・偽の DLL の呼び出しを突き合わせた。既定は Python のまま〈DATARELAY_JOB_WORKER=rust で選ぶ〉。分割で取る対象は次の段。未確認: 本物の DLL・Windows 実機。 | 2.170.0 |
