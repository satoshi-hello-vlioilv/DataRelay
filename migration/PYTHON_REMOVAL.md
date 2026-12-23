# Python を外すための棚卸し（2.155.0）

全 141 本のルートは Rust（`desktop/core` と窓）が受け持つようになった（`migration/route_plan.json` に `python` は 0 本）。
それでも Python は次の形で今も動いている。ここでは **Python が居なくなると何が困るか** を、漏れなく数えて分け、外す手順の案を書く。

この文書は **棚卸し（現状の把握）と手順の案** で、Python はまだ外していない。「分からない」と書いた所は、推測で埋めていない。

## 0. 読み方と数え方の注意

- 区分
  - **A** … 通常の使い方では起きない。Python が落ちる（500）・Python 固有の例外の文・Python と同じ字を作れない値、のための分岐。Python が居なくなると「Python の答えと同じ」を目指す理由が消えるので、**Rust が自分で決めた失敗の答え（400 など）を返す**だけでよい。
  - **B** … Rust に足せば Python への回りを消せる。見積り（S: 半日〜1 日／M: 数日／L: 1 週間以上。**私見**で、測ってはいない）を付けた。
  - **C** … 実機のデータ・実物（Navigator の DLL・ACCESS の COM・共有フォルダー）が無いと、決められない・確かめられない。
- （2.188.0 で数え直した。試験と説明の行を除いた分岐の行は 1003 行・74 ファイル。形ごとの数と、理由が書かれた行が 4% しかないことは `migration/PASS_INVENTORY.md`。以下の 951 か所は 2.155.0 の数え方）
- `Pass`/`Unsure` の文字は、`desktop/core/src` の **64 ファイル・951 か所**（`grep -c 'Pass\b\|Unsure'`）に出る。ただし**説明の文（`//`・`//!`）や、`Pass` を返す関数の名前の出現も含む**ので、「Python へ回る分岐が 951 本ある」ではない。分岐の数は、実機で実際に回った回数を数えるのが確かだ（8 節）。
- 分類は、各ファイルの先頭の説明（`//!`）と、`Pass` の行の説明（`//`）を読んで付けた**推定**。分岐を 1 本ずつ実行して確かめてはいない。
- `Pass` は値を持たない型（`config::Pass`）なので、**どの理由で回ったかは記録に残らない**。記録に残るのは「どのルートが回ったか」（`FALLBACK_TO_PYTHON … kind=passed`）まで。

## 1. 結論（先に）

| 区分 | 内容 | 件数・大きさ |
|---|---|---|
| **最大の依存** | Python の**ワーカー**（`lib/api_worker.py`）。対象の実行は既定でこれを起こす | 6 種のうち、Rust に同じ物があるのは 3 種（job・split_part・inspect）。**既定は Rust（2.176.0〜）**。`=python` で戻せる（2 節） |
| B（機能が無い） | 手元の対象（テキスト・結合・クエリ）の**実行**、後処理・同時出力・分割・ACCESS を含む対象のワーカー、EXCEL の書き出し、DLL 診断、クエリの材料の場所 | 9 件（3 節） |
| A（Python 固有の値） | 設定・予定・登録の読み方、数の読み方、辞書でない本文 など | 大半（4 節）。**確かめれば消せる** |
| C（実機が要る） | Navigator の DLL を Rust のワーカーで動かす・ACCESS の COM・共有フォルダー | 4 件（5 節） |
| 窓・配布・試験 | Python を探す・pip・配る zip・退避口・CI・試験 | 6 節 |

**Python を外す最短の道は、ワーカーの置き換え**（3 節の B-1〜B-4）。ルートの `Pass` は大半が A で、ワーカーが片づけば残りは小さい。

## 2. Python のワーカー（最大の依存）

`lib/api_worker.py` は payload を見て 6 種の作業をする。Rust の側（`--navi-worker` を持つ窓の exe）に同じ物があるかを調べた。

| 種類（`WORKER_SPAWN mode=`） | 起こす所 | Rust の同じ物 | 既定でどちらが動くか |
|---|---|---|---|
| `job`（対象 1 件） | `board.rs`（launch）・`racers.rs` | `inspectrun::job_main`（`jobrun.rs`） | **Rust（2.176.0〜の既定。`DATARELAY_JOB_WORKER=python` で Python へ戻す）**。さらに `jobrun::route` が断る対象は Python（値ごとの出し分けのうち並列でもまとめて 1 回でもない取り方・Rust の M が読めない後処理・ACCESS で `DATARELAY_ACCDB=rust` が無いとき。後処理・同時出力は 2.169.0・2.170.0、分割で取る対象は 2.173.0、期間指定つきの分割は 2.179.0 から Rust）。断ると `JOB_WORKER_PYTHON job=… 理由=…` を記録する |
| `split_part`（分割の 1 パート） | `splitrun.rs`・`splitbatch.rs`・`racers.rs` | `inspectrun::split_part_main` | **Rust（2.176.0〜の既定。`DATARELAY_SPLIT_WORKER=python` で戻す）** |
| `inspect`（RNE の読み取り） | `inspectroutes.rs`・`inspecttask.rs` ほか | `inspectrun::worker_main` | **Rust**（窓の exe を `current_exe()` で起こす。Python のワーカーは使わない） |
| `local`（テキスト・結合・クエリの手元の対象 1 件） | `board.rs`（launch_local） | **無い**（`navi_textrun.run_local_in_worker`・`navi_mrun`・`navi_orderrun` に当たる物が Rust に無い。`grep` で確かめた） | **Python のみ** |
| `diag`（DLL の診断） | `navidiag.rs`（run_worker） | **無い**（`app.process_api_diag` に当たる物が無い） | **Python のみ** |
| `query_inputs`（クエリの対象が読む材料の場所） | `runner.rs`（mquery_inputs） | **無い**（`navi_mrun.job_inputs`。M の式の処理系は `core/src/mlang` にあるが、材料の場所を返す口は無い。**移せるかは分からない**） | **Python のみ** |

> Python のワーカーは `from app import …`（`app.py`）を読む。Python を外すなら、ワーカーが借りている `app.py` の関数（`process_api_parallel_job`・`process_split_part`・`process_catalog_inspect`・`process_api_diag`・`navi_login` など）の Rust 版が、すべて要る。

この棚卸しで足した記録 **`WORKER_SPAWN mode=<種類> by=python|rust count=N`**（`worker.rs`。最初の 1 回と、その後は 100 回ごと）で、実機でどの種類が Python で動いたかを数えられる。`desktop/tools/fallback_report.py` の 5 番目の節に出る。

## 3. B: Rust に足せば消せる（見積りは私見）

| # | 内容 | 場所・根拠 | 見積り |
|---|---|---|---|
| B-1 | **手元の対象（テキスト・結合・クエリ）の実行**（`local` ワーカー）。※テキストは 2.157.0、**結合・クエリは 2.166.0** で `localrun.rs`（結合は `joinrun::write_intermediate`、クエリは `queryrun.rs`）に移した（2.176.0〜は既定で Rust。`DATARELAY_LOCAL_WORKER=python` で戻す）。EXCEL・ACCESS の材料の結合、「どちらも全部残す」、固定長の相対の場所、正規表現の区切り、64MB 超の CSV、Rust の M が読めない式は Python のワーカーのまま。後処理は 2.170.0、同時出力は 2.186.0 で Rust が受け持つ（B-2）。中間 CSV を作る・材料を待つ・実行の記録を作る | `textread.rs` の先頭「実行は、まだ Python が受け持つ」。読む側（プレビュー）は Rust にある。`navi_textrun.py` 324 行・`navi_mrun.py` 983 行・`navi_orderrun.py` | L |
| B-2 | **対象 1 件のワーカーの置き換え**: 分割で取る対象を、Rust のワーカーで流す。※同時出力（値ごとでない対象）は 2.169.0、**後処理と、値ごとに分けて出す対象の同時出力は 2.170.0**、**分割で取る対象（期間指定のない物。`jobsplit.rs`）は 2.173.0** で `postrun.rs`・`finish.rs`・`variantfile.rs` に移した（2.176.0〜は既定で Rust。`DATARELAY_JOB_WORKER=python` で戻す）。**期間指定つきの分割は 2.179.0 で `splitpart.rs` に移した**（片が RNE を開いた直後に `periodrun::apply_dynamic_period` で当てる）。**手元の対象（テキスト・結合・クエリ）の同時出力は 2.186.0 で `localrun.rs` が仕上げ〈`finish::finish`〉へ `Extras` を渡す形で移した**（ACCESS を含むものだけ Python）。残りは Rust の M が読めない式のクエリを後処理に選んだ対象 | `jobrun::route` の `plan_run_split`（分割で取る対象のうち、`DATARELAY_SPLIT_WORKER=python` の PC は Python のワーカー）。分割で取る道は `jobsplit.rs`（片を同時に動かして 1 本にまとめ、仕上げ〈`finish.rs`〉へ渡す。失敗したら分割なしでやり直す）が、`splitrun.rs`・`splitmerge.rs`・`splitpart.rs`・`runsplit.rs` をつなぐ。期間指定つきの片も `splitpart.rs` が自分で期間を当てる（2.179.0〜）。 | S〜M |
| B-3 | **DLL の診断**（`diag` ワーカー） | **済（2.158.0。2.176.0〜は既定で Rust。`DATARELAY_DIAG_WORKER=python` で戻す）**。`diagworker.rs`。実機で確かめて既定を Rust にした | 済 |
| B-4 | **クエリの材料の場所**（`query_inputs`） | **済（2.158.0。2.176.0〜は既定で Rust。`DATARELAY_QUERY_WORKER=python` で戻す）**。`queryinputs.rs`。`mlang` だけで返せた。Rust が読めない式（`DocErr::Unsupported`）は Python のワーカーへ聞き直す。実機で確かめて既定を Rust にした | 済 |
| B-5 | **EXCEL（.xlsx）の書き出し・見出しの読み取り**（`openpyxl` の `navi_book.py`・`app.py` の 2 か所）。※**2.171.0 で一部を移した**: 出力の見出しの読み取り（`mlang/xlsx.rs` の `header_names`。文字のセルだけの 1 行目のとき。それ以外は Python）と、集計表の EXCEL への書き出し（`viewer.rs` の `pivot_xlsx`）。ワーカーの EXCEL の書き出し（`export::write_xlsx_direct`）は、元から openpyxl を使わず Rust にある。**2.174.0 で読取マスタ・結合マスタの EXCEL 持ち出し・取り込みを移した**（`book.rs`。書き出しは見出しの体裁〈太字・色・塗り・縦中央・見出しの固定・絞り込み・列の幅〉と「このファイルについて」まで同じに組み、取り込みは `mlang/xlsx.rs` の `text_sheet_rows` で読む。小数・真偽・日付のセル・見出しの重なり・空の文字のセル・使っている範囲の外のセル・読めないブック・正規表現の区切り・FULL JOIN・数式に化ける `=` 始まりなど、Python と同じと言い切れない形は答えず Python へ回す）。**残り**: EXCEL の材料の結合、EXCEL のプレビュー（行の中身）とシート名の画面（`app.py` 5763 行・`navi_web.py` 2865 行）、`navi_book.sniff`（どの画面からも呼ばれていないので、Python を外す段で消す） | `viewer.rs`（EXCEL の書き出しは Python）・`book.rs`（マスタの EXCEL の出し入れ）・`masters.rs`・`joinrun.rs`（EXCEL の材料）・`inspectroutes.rs`（出力が XLSX のときの見出し）。素の XLSX を書く部分は `export.rs` に既にある | M〜L（見た目の整え方〈`openpyxl.styles`〉の再現が大きい） |
| B-6 | **設定の取り込み・移行を Python が先にした形**（`config::settled` が偽のとき） | `config.rs`・`writer.rs`。`settings_init.rs`（`init_settings_db` の Rust 版）が読む前に `ensure` するので、通常は偽にならないはず。**偽になる残りの場面は分からない** → 実機の記録で確かめる | S（要確認） |
| B-7 | **3 択の既定**（手元との違いを添える・開き直してよいか）と、**設定の移行**（共有の設定から手元へ移す） | `defaults.rs`・`defaultsapply.rs` の先頭の説明 | M |
| B-8 | **標本抽出**（値の種類が 5000 を超える列は `Random(20260808)` で抽出） | **済（2.180.0）**。`pyrandom.rs`（Python の `random.Random` の再現）と `rowplan.rs`（標本の残し方）。2 の 32 乗行を超える出力だけは Python のまま | 済 |
| B-9 | **近くを探す**（`find_nearby_file` の歩く順）・**正規表現の区切り**（Python の `re`）・**FULL OUTER JOIN**（Python の SQLite の版）・**出力ファイルから後処理の見本を読む道**。※**期間指定つきの値ごとの数えは 2.185.0 で `variantscount.rs` に移した**（`periodrun` で期間を当て、条件欄のキーを外したあと実行の直前に読み戻す。残りの 4 つは、`re`・SQLite の版・`rglob` の歩く順の再現が要る） | `validate.rs`・`diag.rs`・`textread.rs`・`masters.rs`・`joinrun.rs`・`variantscount.rs`・`postpreview.rs` | 各 S〜M |

## 4. A: Python 固有の値（Python が居なければ、決めて断るだけ）

`Pass` の大半は、次の形。Python が落ちる（500）・例外の文が決まらない・同じ字を作れない場合に、決められないので Python へ回している。

| ふるまい | 例（場所） |
|---|---|
| 64 ビットに収まらない数・`NaN`・19 桁以上の数字 | `config.rs`（`Json::Unsure`）・`runs.rs`・`post.rs`・`variantsroutes.rs` |
| 全角・上付き・丸数字などの Unicode の数字（`isdigit`/`int`） | `rnelayout.rs`・`bundle.rs`・`textread.rs`・`axisplan.rs` |
| 本文が辞書でない・鍵が字でない・辞書の鍵にできない値（Python は `.get` や `dict()` で落ちる） | `usersroot.rs`・`variantsroutes.rs`・`defaultswrite.rs`・`masters.rs`・`diag.rs`・`schedule.rs` |
| `csv.Error`（1 欄が 131072 字を超える）・SQLite のバイト列・数でない小数 | `viewer.rs`・`splitdata.rs` |
| cp932 で読めない・書けない・ファイルが開けない（例外の文） | `splitmerge.rs`・`textread.rs` |
| `Path('')`・OS の言い方の違いで時刻や文を作れない | `viewer.rs`・`defaultswrite.rs` |

Python が居ない世界では、これらは「Python と同じ答えを返す」目標が無くなる。**手順の案**: ① 実機の記録（`FALLBACK_TO_PYTHON … kind=passed`）で、通常の使い方で回っていないルートを確かめる → ② `Pass` を「400/500 とそれらしい文」に置き換える（ルートごとに試験を足す）→ ③ 最後に `Pass` の型そのものを消す。

## 5. C: 実機が要る

| # | 内容 | 確かめ方 |
|---|---|---|
| C-1 | Rust のワーカー（`DATARELAY_JOB_WORKER=rust`・`DATARELAY_SPLIT_WORKER=rust`）が本物の Navigator の DLL で動くか。偽の DLL（`fakenavi`）では確かめてある | 実機で環境変数を付けて実行し、`JOB_WORKER_PYTHON` と結果を比べる |
| C-2 | ACCESS（`DATARELAY_ACCDB=rust`）の COM での書き込み。CI の Windows ランナーに ACE があったかは**ログから分からない**（2.153.0 の報告） | 実機で出力して `.accdb` が開けるか |
| C-3 | 共有フォルダー（UNC）への書き込み・読み取り・配布の置き場 | 実機の運用 |
| C-4 | `DATARELAY_SHADOW=1` での Rust と Python の答えの食い違い（読み取りのルートのみ） | 8 節 |

## 6. 窓・配布・試験の Python 前提

| 場所 | 内容 | 外すとき |
|---|---|---|
| `desktop/src/locate.rs` | Python を探す（`python_candidates`・`python`）・`requirements_file`・`install_requirements`（pip・最大 900 秒） | 不要になる |
| `desktop/src/main.rs` | `find_python`（見つからないと画面に出して止まる）→ `Supervisor`（`sidecar.rs`）で `sidecar.py` を子プロセスとして起こす | Python が無くても起動する形にする |
| `desktop/src/sidecar.rs` | パイプの枠で Python に問い合わせる。`runner_wanted()`（`DATARELAY_RUNNER=python` の退避口） | 退避口ごと消す |
| `desktop/src/router.rs`・`core/src/routes.rs` | Rust が答えなかった問い合わせ（`Reason::Unported`・`Passed`）を Python へ回す。回りは `FALLBACK_TO_PYTHON` に記録 | 回り先が無くなる → A の置き換え後に消す |
| `desktop/core/src/cleanup.rs`・`instance.rs`・`releasepub.rs`・`releasestatus.rs`・`releaseset.rs`・`residency.rs`・`restart.rs`・`inspecttask.rs` | `ask_peer`（Python に聞く）。`cleanup.rs`・`instance.rs`・`releaseset.rs` は、Python が居なければ Rust だけで答える形にした（2.154.0）。ほかは Python が持つ状態を読む部分（リリースの進み具合・裏で走っている物・調べものを Python へ聞き直す形）で、**Python が居ないときの答えを 1 つずつは確かめていない** | Python を外すと読み先が無くなる。置いている最中の状態などを Rust だけに持てているか、1 つずつ確かめる |
| `config/requirements.txt` | Flask・pywin32（Windows）・openpyxl | 不要になる |
| `.github/scripts/release.py` | 配る zip を作る（アプリのフォルダー一式＋exe）。zip に `app.py`・`lib/`・`sidecar.py` などが入る | zip から Python 一式を外す |
| `.github/workflows/desktop.yml` | `setup-python`・`pip install -r config/requirements.txt`・`python -m unittest discover`・自己診断 | 試験を Rust へ移すまで残す |
| `install_local.cmd`・`desktop/selftest_runner.py` | Python 前提（自己診断の runner は Python） | 同上 |
| `tests/` | Python の試験は `tests/*.py` で 148 ファイル。このうち `datarelay-core` を呼ぶ（Rust との突き合わせの）ファイルは 14（`grep -l datarelay-core`）。残りは Python の中身（`app`・`lib`）だけを試す物（数は `grep` で数えただけで、1 本ずつ確かめてはいない） | 突き合わせの基準が Python なので、**Python を外す前に「期待値」を固定（記録）する**必要がある（9 節） |

## 7. 退避口と並べて比べる仕組みの現状

- `DATARELAY_RUNNER=python`（`sidecar.rs`）: 実行役を Python に戻す。既定は Rust。自己診断に `python` の型がある。
- `DATARELAY_{JOB,SPLIT,LOCAL,DIAG,QUERY}_WORKER`: 未指定なら Rust（2.176.0〜）。`python` と書くと、その種類だけ Python のワーカーへ戻る（逃げ道）。起動のとき app.log に `WORKER_DEFAULTS` で現状を残す。
- `DATARELAY_ACCDB=rust`: ACCESS の COM 書き出しを Rust にする。実機の ACE が未確認のため、既定は Python のまま。
- `DATARELAY_ACCDB=rust`: ACCESS の書き込みを Rust の COM にする（同上）。
- `DATARELAY_SHADOW=1`（`desktop/tools/shadow_on.cmd`・`shadow.rs`）: Rust が答えた**読み取りだけ**の問い合わせ（GET と、プレビュー系の POST）を Python にも聞き、食い違いを `SHADOW_MATCH`/`SHADOW_DIFF` に残す。書き込み・実行は 2 度流さないので比べない。`/api/instance`・`/api/background-tasks` などの変わる物と、`core-only` のルートは比べない。
- 集計: `python desktop/tools/fallback_report.py <app.log …>`（2.155.0 で、ワーカーの節を足した）。

## 8. 実機でお願いすること

**（2.203.0 で、実機チェックは Python と比べる物から、Python を使わず「失敗を見落とさず、合格か問題ありを出す」物に変わった。次の段落は 2.202.0 までの説明で、段 5 の確認は済んでいる）** **いちばん簡単な道（2.162.0〜）: 実機チェック 1 回**。`desktop\tools\jikki_check.cmd` を実行して数分待つ（DataRelay を開いているなら、通知領域のアイコンの右クリック「実機チェック」でも同じ）。登録した対象を Python と Rust の両方のワーカーで流して出力の中身を自動で比べ、「全部 OK」か「この件が違う（何行目・何列目）」と、**次にすること**の 1 行を出す。出力は手元の一時フォルダーで、本番の出力・設定は書き換えない。全部 OK なら、下の記録集め（1〜4）を待たずに、段 5（ワーカーの既定を Rust にする）へ進んでよい。Rust 未対応の対象（手元の対象の同時出力・Rust の M が読めない後処理など）は「Rust 未対応」に分けて出る（違いではない。Python のワーカーで動く）。

下の記録集め（1〜4）は、ふだんの使い方の中で起きる問い合わせの食い違いを見るために、続けてよい。

**ふだんどおり使うだけ**で足りる。次の順で、Python を外す根拠が溜まる。

1. `desktop\tools\shadow_on.cmd` を実行して、DataRelay を開き直す（食い違いの記録を始める。画面は遅くならない。止めるのは `shadow_off.cmd`）。
2. いつもどおり、対象の実行（できれば 後処理・同時出力・分割・値ごと・テキスト・結合・クエリ・ACCESS を含む物を 1 回ずつ）と、画面の操作をする。
3. 数日〜1 週間後、`<この PC>\logs\app.log`（と `app.log.1` など）を渡す、または次を実行して出力を渡す。
   `python desktop\tools\fallback_report.py <この PC>\logs\app.log`
4. 見る所:
   - 1・2 節: **実際に Python へ回ったルート**（A の分岐が通常の使い方で起きるか）
   - 4 節: **食い違いが 0 のまま回数を重ねたルート**（Rust を既定にしてよい根拠）
   - 5 節（新）: **Python のワーカーで動いた種類**（`WORKER_SPAWN`。0 回の種類は、Python を外しても困らない）
   - `JOB_WORKER_PYTHON` の行（`grep JOB_WORKER_PYTHON app.log`。どの対象がなぜ Python のワーカーへ回ったか）

別に、**実機で試して知らせてほしいこと**（C）: ① `DATARELAY_JOB_WORKER=rust` を付けて普通の対象を 1 つ実行し、結果が同じか ② `DATARELAY_ACCDB=rust` を付けて ACCESS 出力が開けるか（手順は PR #199） ③ `DATARELAY_DIAG_WORKER=rust` を付けて、設定画面の「DLL を調べる」の結果が、付けないときと同じか ④ `DATARELAY_QUERY_WORKER=rust` を付けて、クエリの対象が別の対象の出力を材料に待つ（結合の待ち合わせ）か。

## 9. Python を外す手順の案（段）

| 段 | 内容 | 確かめ方 |
|---|---|---|
| 1 | **実機の記録を溜める**（8 節）。この文書の分類を、記録で確定する（A/B/C の組み替え） | 実機 |
| 2 | B-3（DLL 診断）・B-4（クエリの材料）を移す。`diag`・`query_inputs` ワーカーを Rust にする（**2.158.0 で済。既定は Python のまま**） | CI（偽の DLL で突き合わせ）＋実機 |
| 3 | B-1（手元の対象の実行）を移す。`local` ワーカーを Rust にする（最大の塊。テキスト・結合・クエリを分けて 3 PR 程度）。**テキスト 2.157.0・結合とクエリ 2.166.0 で済み**（残りは上の例外と B-2） | CI（Python との突き合わせ）＋実機 |
| 4 | B-2（後処理・同時出力は 2.170.0、分割で取る対象は 2.173.0 までに済。**期間指定つきの分割は 2.179.0 で済。手元の対象の同時出力は 2.186.0 で済。残りは Rust の M が読めない式の後処理**ほか）と B-5（EXCEL）を移す | CI＋実機 |
| 5 | **済み（既定を切替、逃げ道あり）**（2.176.0。job・split・local・diag・query の 5 種の既定を Rust に。`=python` で戻す。`DATARELAY_ACCDB` は実機の ACE が未確認のため既定のまま Python） | 実機（済） |
| 6 | **A の置き換え**: `Pass` を、Rust が決めた失敗の答えに替える。試験は「Python の答え」ではなく「決めた答え」で固定。**2.188.0 で最初の一歩**: 分岐の棚卸しと (a)(b)(c) の分け方は `migration/PASS_INVENTORY.md`、置き換えたのは `POST /api/users-root` の「本文が辞書でない」だけ（残りは同文書の 2〜4 節） | CI |
| 7 | **窓から Python を外す**: `find_python`・pip・`Supervisor`・`sidecar.py` の起動をやめ、Python が居ない形で全部の自己診断（full・close・restart・local・update・release）を通す。`DATARELAY_RUNNER=python` の退避口を消す。**2.190.0 で準備・2.191.0 で自己診断を通し、2.197.0 で既定を「Python が居ない形」に切り替えた**（逃げ道は `DATARELAY_PYTHON_MODE=python`。段 8 まで残す。ACCESS の既定も Rust にした〈実機の ACE は未確認〉。落ちる機能と自己診断の結果は `migration/PYTHON_REMOVAL_STEP7.md`） | CI（自己診断）＋実機 |
| 8 | **配る zip から Python 一式を外す**（`app.py`・`lib/*.py`・`sidecar.py`・`config/requirements.txt`・`install_local.cmd` の Python 前提）。`.github` の `setup-python`・pip を外す。**2.199.0（段 8a）で、配る zip から Python を外した**（`.gitattributes` の export-ignore。旧い exe〈2.198.0 以前〉が app.py・sidecar.py でフォルダーを見分けるため、中身の無い 1 行の目印だけを `release.py` が足す。窓の見分けは `lib/navi_version.py`＋`templates/index.html`〈`locate.rs` の `PROGRAM_MARKERS`〉。圧縮後 約 1.27 MB → 約 0.58 MB）。`setup-python`・pip と目印の 2 ファイルは、段 9（試験の整理）のあとで外す | CI＋実機（新しい PC で入れる） |
| 9 | **試験の整理**: Python との突き合わせの基準（`app.py`）が無くなるので、期待値を記録（固定）して残し、Python 側の試験を外す。突き合わせの道具（`probe`・`parity`）の扱いを決める **2.200.0（段 9a）で最初の 1 まとまり**: M 言語の突き合わせ 20 本（`tests/test_rust_m*.py` のうち `meval` の `both`・`check` だけを使う物）を、Python を流さず `tests/parity/golden_m/*.json.gz`（写し取った Python の答え）で比べる形にした。残りは 11 節の「9a の記録」。**2.206.0（段 9b）で、ルート・ワーカーの突き合わせ 12 本**（設定・実行・分割・値ごと・期間の系）**を、同じ仕組み〈`tests/golden.py` に共通化〉で `tests/parity/expected/*.json.gz` の写し取った答えと比べる形にした**。範囲と残りは 11 節の「9b の記録」。**2.210.0（段 9c）で、Python の関数を直に呼ぶ・Python の台本を流す 13 本**（分割・行の軸・値ごと・出力・読み取り・M の構文と演算）**を、同じ仕組みで写し取った答えと比べる形にした**。全残りの棚卸しと次の順番は 11 節の「9c の記録」。**2.215.0（段 9f）で、試験の材料〈設定の写し〉を Python 無しで置く道具〈`tests/materials.py`〉を作り、設定の写しを 1 回の呼び出しで作る易しい 14 本の Python 側を写しに置き換えた**。記録と残りは 11 節の「9f の記録」〈11.9〉。**2.222.0（段 9i）で、持ち出しの JSON を使う defaults 系 3 本・画面の下読み・実ファイルの木を読む M の式・偽の DLL へつなぐ Navigator API・手元のテキストの実行の 7 本を写しに置き換えた**。範囲と残り〈`jobrun`・`postrun`・`mxlsx`・`sidecar_parity`〉は 11 節の「9i の記録」〈11.12〉。**2.223.0（段 9j）で、偽の DLL へつなぐ対象 1 件の実行〈`jobrun`〉と後処理の実行〈`postrun`〉の Python 側を写しに置き換え、窓口の枠〈`frame.rs`〉の Rust 単体試験を足した**。残りと `sidecar_parity` の対応表は 11.13 | CI |
| 10 | 起動画面を作り直す（CLAUDE.md の 3）。**2.209.0 で済**（7 案・2 回の採点。記録は `tests/ui-proposals/2026-12-splash.json`） | 画面の評価 |

段 5 までは Python が居るまま戻せる。段 7 から先は戻しにくいので、**段 5 の実機の確認が通るまで進めない**。

## 10. 分からないこと

- B-2 で、後処理・同時出力・分割・値ごとの対象を Rust のワーカーへ流すのに、足りない部品がどれだけあるか（`jobrun::eligible` が断る理由の裏にある、`poststeps`・`finish`・`variantsrun` の足りない所）。
- B-6（`config::settled` が偽のまま残る場面）が、実際にあるか。
- A の分岐が、通常の使い方で一度も回らないか（実機の記録が要る）。
- Python を外した後の、リリースの進み具合・「裏で走っている物」の状態（Python が持っていた分）の持ち方。
- CI の Windows ランナーに ACE（ACCESS のデータベースエンジン）があるか（ACCESS の試験の出力が CI のログに残らないため。2.153.0 の報告）。

## 11. 突き合わせ試験の固め方（案。実装はしていない）

9 節の段 9 は「期待値を記録して残し、Python 側の試験を外す」。そのとき、どの試験をどう固めるかの案。**2.162.0 の時点では、1 件も消していない**（Python が動いており、これらが「Rust は Python と同じ」の唯一の証拠なため）。

### 11.1 種類（`tests/test_rust_*.py` 113 ファイルと `tests/test_sidecar_parity.py`。`import`・呼び出しの文字列からの**おおまかな**仕分けで、1 件ずつ読んだ数ではない）

| 種類 | ファイル数 | 例 | 中身 |
|---|---|---|---|
| ① `app.py`（Flask）の答えと、`datarelay-core`（`core_exe`）の答えを並べる | 45 | `rust_config`・`rust_run`・`rust_writes`・`rust_parity` | ルートごとの JSON の突き合わせ |
| ② M 言語（`lib/navi_m*.py`）と Rust の評価器を並べる | 21＋7（exe も呼ぶ） | `rust_meval`・`rust_mlib`・`rust_mxlsx` | 式・値・誤りを同じ入力で比べる |
| ③ `lib/navi_*.py`（M 以外）と Rust を並べる | 20＋7 | `rust_post`・`rust_validate`・`rust_navi` | 後処理・検証・配置などの純関数 |
| ④ `app.py` だけを Python 側として呼ぶ（Rust は別の入口） | 9 | `rust_defaults`・`rust_diag` | 設定・診断の答え |
| ⑤ `app.py`＋`sidecar.py` | 2 | `rust_releasepub`・`sidecar_parity` | 公開・サイドカー |
| ⑥ その他（Python を呼ばない。Rust の単独の確かめ） | 2 | `rust_casefold`・`rust_exit` | 表・終了コード |

分からないこと: ①〜⑥ の境目は文字列の見つけ方による。段 9 に着く前に、1 ファイルずつ読んで確定する。

### 11.2 固め方の案

共通の考え方: **「Python の答え」を 1 回だけ記録して JSON にし、Rust の試験はそれを読んで比べる。** 記録は Python が居る今のうちに道具で作る（段 9 の前に）。

| 種類 | 固め方 | 注意 |
|---|---|---|
| ① ルート | `tests/parity/cases.json` に既にある入力に、Python の答え（JSON）を足した `tests/parity/expected/<ルート>.json` を作る。Rust の試験は入力を送り、記録と比べる | 時刻・乱数・一時フォルダーの名前は、比べる前に決まった形に直す（今の試験が既に直している物を流用） |
| ② M 言語 | 試験が作る入力（`random` で作る分は種を固定済みか確かめる）と Python の答えを `tests/parity/m/<名前>.jsonl` に 1 行 1 件で記録。Rust の試験は入力を読んで答え、行と比べる | 件数が多い（`rust_mxlsx` 23 件など）。サイズが大きければ、入力の生成を残して答えだけ記録する |
| ③ lib の純関数 | ② と同じ形（入力→期待値の JSONL）。入力の数が少ないものは、試験の中に期待値を直接書いてもよい | Python が落ちる入力は「Rust も同じ誤りを返す」と決めて記録（段 6 と同じ） |
| ④ ⑤ | ① と同じ。サイドカーは入出力の形（stdin/stdout）を記録 | — |
| ⑥ | 何もしない（そのまま残す） | — |

手順の案: (1) 記録を作る道具（今の試験の「Python 側の呼び出し」を、記録に書き出す形にしただけの物）を `tests/` の外ではなく `desktop/tools/` に作る。(2) 記録を Git に入れ、Rust の試験（`cargo test`）が読む形に替える。(3) 記録で通ることを確かめてから、Python 側の呼び出しと `lib`・`app.py` を消す（段 7・8）。(4) 記録が古くなる（Rust の答えを意図して変えた）ときは、道具で作り直さず、変えた理由を PR に書いて手で直す。

件数は大きいので、1 回ではなく種類ごとの PR に分けるのが安全（①→②→③ の順。⑥ は最後）。

### 11.3 9a の記録（2.200.0）

- **やったこと**: `tests/test_rust_meval.py` の `both`（M の式を Rust と Python に流して比べる口）を、写し取った答えを読む形にした。鍵は頼み（式の並び・now・TZ・row_cap）の SHA-256。Python は `DATARELAY_GOLDEN=record` を付けたときだけ起こす（取り直す道具としてコードは残した）。`both` を借りている 20 本（mbinary・mbuild・mcalendar・mclock・mconvert・mcsvjson・mdatefmt・mdatetext・meval・mignorecase・mlist・mmisc・mnumfmt・mrecord・mtable・mtemporal・mtext・mtypes・munavailable・mvalues。66 試験）は、試験の中身を変えずにこの形になった。写した答えは約 0.6 MB（gzip）。写した答えが無い試験（`mfiles`・`mxlsx`・`mlib` など、実ファイルに依る物）は、これまでどおり Python を流す。見張りは `tests/test_golden_m.py`。
- **守りが減らないことの確かめ**: Rust の `Text.Upper` を小文字へ・`Number.Round` の既定の丸めを変える・`Date.IsInCurrentMonth` を壊す、の 3 つをわざと入れ、`mtext`・`mvalues`・`mclock` が赤くなることを確かめた（戻して緑）。
- **減る守り**: (1) Python の `lib/navi_m*.py` を直したとき、Rust との食い違いが自動では出ない（写した答えは古いまま）。段 8a で配る zip から外れ、Python 側は以後直さない前提。(2) 式の並びや now・TZ を試験で変えると、鍵が合わず「写し取った答えが無い」で赤くなる（取り直しが要る）。(3) **写した答えを使うのは Linux だけ**（`_use_gold`）。Windows の CI は、これまでどおり生の Python と比べる（#238 の Windows CI で、sin の最後の 1 ビット・fsum の最後の 1 ビット・errno の文言〈`(34, 'Result too large')`〉の 3 件が、Linux〈glibc〉の答えと割れたため。Windows の答えは手元で確かめていない）。つまり Windows では固定の期待値の守りはまだ効かず、setup-python を外すには、OS 依存の答え（`mathfn.rs` の libm の関数・`list.rs` の fsum と標準偏差の errno 文言・`numfmt.rs` の丸め）を OS ごとに写すか、最後の数ビットの許容と文言の正規化へ替える必要がある（9b 以降）。(4) 写した答えは Python 3.12 で取った答え（Python 3.13 は Unicode 15.1 などで答えが違う所があり、基準は 3.12 のまま）。
- **残り**: `mdoceval`・`mdocument`・`mlib`（`m_libnames`）・`mfiles`・`mfolder`・`mxlsx`（実ファイル・LibreOffice に依る）・`mlex`・`mops` と、①〜⑤ の他の約 90 本。`setup-python`・pip・Python の試験を CI から外すのは、全部が固定の期待値になり、Rust 側の試験（`cargo test`）へ移したあと。

### 11.4 9b の記録（2.206.0）

- **やったこと**: 9a の `_use_gold` 系（写しを読む・Linux だけ・取り直しは `DATARELAY_GOLDEN=record`）を、`tests/golden.py` に共通化した。M 言語の `both`（`test_rust_meval.py`）もこれを使う（鍵の作り方は 9a と同じなので、`golden_m` の写しは作り直していない）。ルート・ワーカーの試験は、Python 側を流す所を `golden.answer(__name__, タグ, 頼み, 一時フォルダー, live)` に包み、写し取った答えが使えるとき（Linux・写しがある・取り直しでない）は `live`（Python を流す関数）を呼ばずに写しを返す。写しが無い・Windows・取り直すときは、これまでどおり `live` で生の Python を流す。置き場は `tests/parity/expected/<試験ファイル名>.json.gz`（12 本で約 134 KB）。鍵は「タグ・頼み〈一時フォルダーの名前は `<T>` に直す〉・流す Python の台本の SHA-256」。共通の道具は次の 4 つ: `answer`（上の分岐）・`rt`（タプルを配列に、bytes を印つきの文字に往復して、Rust 側の値を写しと同じ形にそろえる）・`fs_state`（置いたファイルの中身の控えを鍵に入れる。出力の CSV・接続情報で Python の答えが変わる試験用）・`dirs=True`（Python が先に作ったフォルダーを、写しを使うときも作り直す。`test_rust_parity` の `exists` の答えが、先に流した Python の残したフォルダーで変わるため）。同じ頼みで答えが割れたら、取り直しを断る（頼みに入っていない状態がある印）。見張りは `tests/test_golden_expected.py`（12 本それぞれに写しがある・写しだけで試験がある・道具の動き）。
- **今回の範囲（12 ファイル）**: `test_rust_parity`（全ルートの突き合わせ。495 件を 1 回で写した）・`test_rust_variantfile`（値ごとの変換→公開）・`test_rust_variantsperiod`・`test_rust_periodrun`（期間指定。純関数の `PureRulesParityTest` も）・`test_rust_inspectrun`（RNE の読み取り）・`test_rust_splitpart`（分割の 1 片）・`test_rust_axisnow`（行の軸の選び方・実行の直前の割り当て）・`test_rust_splitrun`・`test_rust_axisplan`・`test_rust_variantcond`、と、`test_rust_config` の関数ごとの突き合わせ 1 本・`test_rust_writes` の `from_iso` 1 本。置き換えた Python 側の試験は 0 本（消した試験は 0 本。基準だけ置き換えた）。
- **今回は Python のままの所**: (1) 設定の写し（SQLite）を **Python が作る**試験（`MAKE`・`test_rust_save` の `py()` を借りる物。`test_rust_config` のルート・`test_rust_save`・`test_rust_writes` の残り・`test_rust_run`・`test_rust_runner`・`test_rust_serve`・`test_rust_schedule`・`test_rust_masters`・`test_rust_defaults` など）。ここでは Python は答えを出すだけでなく、試験の材料（Rust が読む写し）を作る役なので、答えを写すだけでは外せない。次は、材料の写し自体を固定のファイルにする段が要る。(2) `import app` した関数を直接呼ぶ物（`splitmerge`・`rowaxis`・`axisblock`・`rowplan` など）は、今回の `answer` でそのまま置ける形だが、範囲を区切るため次へ回した。(3) 置き換えた 12 本の中でも、`axisnow`・`splitrun` が Rust 側の材料として呼ぶ `app.save_rne_timing`（速さの控えを置く）、`splitrun` の競争（実測の速さで勝ち負けが決まるので写せない）、`splitpart` の `WorkerCommandTest`（Python 自身の振る舞い）は、これまでどおり Python を流す。(4) ②③④⑤ 種の残り（`rust_mlib`・`rust_mxlsx` など）。
- **守りが減らないことの確かめ**: Rust をわざと壊し（`axisplan.rs` の中央値の下限・`naming.rs` の `format_custom_datetime`・`period.rs` の月の期間の始まり・`export.rs` の出力形式不一致の文・`variantcond.rs` の「サーバー側では絞れません」・`axisnow.rs` の「行の軸を読み直せませんでした」・`inspectrun.rs` の「接続情報が登録されていません」・`schedule.rs` の `from_iso` の時）、写しで比べる試験が赤くなることを確かめた（axisplan 2・parity 1・variantsperiod 1・periodrun 3・config 1・variantfile 1・splitpart 1・variantcond 1・axisnow 2・inspectrun 1・splitrun 3・writes 1 件が赤）。戻して緑。なお `publish.rs` の世代数の境目を 1 ずらした変異は、`test_rust_variantfile` の見本（3 回流して世代数 3）では差が出ず、赤くならなかった（この変異は 9b の前から同じ。見本が境目に届いていない）。
- **減る守り**: (1) Python（`app.py`・`lib/navi_*.py`）を直しても、Rust との食い違いが自動では出ない（写しは古いまま。段 8a 以降、Python 側は直さない前提）。(2) 頼みや台本（`PY_RUNNER` など流す Python の文字）を変えると鍵が合わず、「写し取った Python の答えがありません」で赤くなる（`DATARELAY_GOLDEN=record` でその試験ファイルを丸ごと流して取り直す）。偽の DLL（`desktop/fakenavi`）の作りを変えても鍵は変わらない（Python の答えは写しのまま）ので、偽の DLL を変えたときは取り直しの要否を自分で見る。(3) 写した答えは **Python 3.12・Linux（glibc）の答え**。**Windows では写しを使わず、生の Python と比べる**（写しの OS 依存は 9a の記録の (3) と同じ。今回の 12 本で Windows の答えは手元で確かめていない）。(4) 同じ頼みの答えを 2 回写して割れたら取り直しを断るが、頼みに入らない状態（時刻・乱数）で答えが変わる試験は、今回の 12 本には無かった。
- **残り**: 上の「Python のままの所」(1)〜(4)。`setup-python`・pip・Python の逃げ道の撤去は、この段の範囲に入れない（全種が固定の期待値になり、Rust 側の試験へ移したあと）。
- **9b の直し（2.208.0）**: 2.206.0 の写し（`test_rust_parity`）に、写した作業フォルダーの絶対パス（21 か所）が残っていた。別の作業フォルダー・別の PC で流すと必ず赤くなる欠陥だった（Windows の CI は写しを使わないので見えなかった）。`tests/golden.py` の `tok`/`untok` が、作業フォルダー（`<R>`）とその親（`<P>`）も、`/` の形・`\\` の形（答えが Windows の書き方に直す物がある）で記号に直す・戻すようにし、写しを取り直した。「絶対→相対」の 1 件は、相対の書き方（`..\\` の数）が置き場の深さで変わるので、基準から辿った先で比べる（`cases.json` の `resolve_value`。Linux だけ）。見張り（`test_recordings_hold_no_environment_paths`）が、写しの全件（`golden_m` も）を走査して、絶対パス・ホーム・一時フォルダー・利用者名・PC 名があれば赤にする。別の名前・別の深さのフォルダーで、置き換えた 12 ファイルと golden 系 76 件が通ることを確かめた。

### 11.5 9c の記録（2.210.0）

- **全残りの棚卸し（おおまかな仕分け。ファイルの文字からの数で、1 件ずつ読んだ数ではない。`tests/test_rust_*.py` 120 本＋`test_sidecar_parity.py`）**

| 群 | 本数 | 難しさ・次の手 |
|---|---|---|
| 済み（9a の M 言語 20 本ほか `both` を借りる物・9b の 12 本・今回 9c の 13 本） | 約 50 | — |
| ① `import app`・`lib/navi_*.py` を**直に呼ぶ**純関数（入力を作って答えを比べる）。今回の 13 本はここ | 残り約 20 | **易**。`golden.answer` に包むだけ。残りは `test_rust_core_only`・`diagworker`・`inspect`・`jobrun`・`localrun`・`log`・`login`・`navi`・`navistatus`・`paths`・`publish`・`release*`（5 本）・`shortcut`・`parquet`・`favicon`・`mlex` など。偽の DLL・時計・環境変数を差し替える物は、頼み（鍵）に入れる材料が増えるので中。 |
| ② 設定の写し（SQLite）を **Python が作る**（`MAKE`・`test_rust_save` の `py()`。ルートの突き合わせ） | 約 44 | **難**。Python は答えだけでなく試験の**材料**（Rust が読む設定の写し）を作る。答えを写すだけでは外せない。**材料そのものを固定ファイルにする**段が先に要る（設定の写し 1 つを、個人・業務名を含まない形で `tests/parity/` に置き、`twin`・`paths` の要領で複製して使う）。`axisblock`・`save`・`config`・`writes`・`serve`・`runner`・`run`・`schedule`・`validate`・`viewer`・`variantscount`・`splittrial*`・`splitbatch`・`runsplit` など。材料を固定すれば、あとは ① と同じ。 |
| ③ Python の台本を subprocess で流す（`casefold` など） | 数本 | 易〜中。 |
| ④ Python を呼ばない（`exit`・`naviscan`・`postrun`・`settings_race`） | 4 | 何もしない（そのまま）。 |
| ⑤ `test_sidecar_parity.py`（`app.py`＋`sidecar.py`） | 1 | 中。標準入出力の形を写す。 |

  順番は ① の残り（数回に分けて 10〜15 本ずつ）→ ② の材料の固定（まず設定の写しの見本 1 つ）→ ② の本体 → ③⑤。`setup-python`・pip の撤去は、全部が済み、Windows でも写しが使える（9a の記録の (3)）ようになってから。
- **今回の範囲と理由（13 本）**: ① のうち、材料を Python が作らず、入力が乱数・固定の表で決まり、**1 PR でレビューできる量**に収まる物。`test_rust_variantsplit`・`rowaxis`・`rowplan`・`splitmerge`・`splitdata`・`splitmodel`（分割・行の軸の純関数と、結合・実測）、`racers`・`variantsrun`・`finishvariants`（Python の台本を流して、見本のワーカーを起こす親・値ごとの仕上げ）、`export`・`extract`（出力の書き出し・中間 CSV の読み取り）、`mparse`・`mops`（M の構文解析・値と演算。`lib/navi_m.py`）。置き換えた Python 側の試験は 0 本（基準だけ置き換えた）。写しは 25 本で約 1.2 MB（gzip。9b の 12 本は約 134 KB）。
- **共通化したこと（新しい道具は作っていない）**: `tests/golden.py` に `file_sha`（読ませるファイルの中身の控え。SQLite は表の定義と行〈型つき〉で控え、Python・SQLite の版で変わるファイルの形に依らない）を足しただけ。あとは 9b の `answer`・`rt`・`fs_state` を使った。`import app` の読み込みは、写しが使えるときは起こさない（遅延）。
- **9c で分かった落とし穴**: (1) 写しは辞書の鍵を並べ替えて保存するので、答えを `json.dumps` した文字（鍵の順に依る）で比べる試験は、`sort_keys=True` にする（`finishvariants` の `lastof`）。(2) 複数の値が同時に進む物の、更新の**途中**は流すたびに違う。写しには、比べる分（最初・最後・値ごとの最後・数）だけを残す（残すと、取り直すたびに写しが割れる）。(3) 頼みの鍵に入れる「置いた材料の控え」を、Python が自分で書き足すフォルダー（`local`・`data` の app.log など）まで数えない（`fs_state(skip=…)`）。
- **守りが減らないことの確かめ**: Rust をわざと壊し（`rowaxis.rs` の理由の文・`splitmerge.rs` の見出しの食い違いの文・`splitmodel.rs` の見込みの係数・`export.rs` の列上限の文・`mlang/ops.rs` の型名・`rowplan.rs` の数の判定・`racers.rs` の中断の文と終了コードの文・`splitdata.rs` の合計バイト・`mlang/parse.rs` の `optional`・`variantsplit.rs` の空の行の数・`extract.rs` の空欄の名・`finishvariants.rs` の線の数）、写しで比べる試験が赤くなること（rowaxis 2・splitmerge 1・splitmodel 2・export 1・mops 2・rowplan 5・racers 3・splitdata 2・mparse 1・variantsplit 2・extract 2・finishvariants 7・variantsrun 1 件）を確かめた。戻して緑。写しを 1 件壊しても赤（`splitmerge`）。写しの全件を取り直し（Python 3.12・Linux）、`finishvariants` の途中の更新だけ割れたので上の (2) の形に直し、2 回続けて取り直して同じ中身（バイト単位）になることを確かめた。別の名前・別の深さのフォルダー（`…/deep/a/b/zz-other`）へ写しても通る。
- **減る守り**: 9a・9b の記録の (1)〜(4) と同じ（Python を直しても食い違いが自動では出ない・頼みや台本を変えると取り直しが要る・写しは Python 3.12・Linux〈glibc〉の答え・**Windows では写しを使わず生の Python で比べる**）。今回の 13 本の Windows の結果は、CI を待つ（手元では確かめていない）。
- **残り**: 上の表の ①〜⑤。

### 11.6 9d の記録（2.212.0）

- **棚卸しの見直し（11.5 を最新に。ファイルの中を読んで確かめた物。`tests/test_rust_*.py` 120 本）**
  - 9a の M 言語 20 本・9b の 12 本・9c の 13 本に、今回 9d の 12 本が加わり、Python 側を写しに置き換えた試験ファイルは計 57 本（`login`・`diagworker`・`accdb` は一部だけ。下記）。`mlib` は 9a の「残り」だった（名前の一覧の突き合わせだけ Python の台本を流していた）が、関数の答えは `meval` の `both` を借りていたのに `golden_m` に写しが無く、生の Python を流していた。今回、名前の一覧を `expected` に、関数の答えを `golden_m/test_rust_mlib` に写した。
  - **今回外した物と理由**: `test_rust_core_only` の `test_python_no_longer_has_these_routes`（Python の受け口の一覧を見る確かめ。Rust との突き合わせではなく Python 自身の性質なので、写すと「写しが常に正しい」だけの空の試験になる。Python を外すときに試験ごと消す）、`test_rust_parquet` の `PythonKnowsTheFormat`（同じく Python 自身の振る舞い。Rust の側は Python に頼らない）、`test_rust_publish`（Python の側が作業フォルダーの控えと更新時刻まで比べる。時刻の出し方を試験から直す必要があり、今回の量に収まらない）。`fieldshape`・`nondict` は Python を呼ばない。
  - **材料を Python が作る部分は、今回も生の Python のまま**（②。11.5 のとおり、先に設定の写しを固定ファイルにする段が要る）: `diagworker` の `QueryInputsTest`（Python が `m_queries` の SQLite と ID を作り、Rust がそれを読む）、`login` の `scenario`（Python が設定の初期状態を作る）、`accdb` の `CapabilitiesParityTest` など `DefaultsParityTest` を借りる部分。これらを含む試験ファイルは、置き換えた部分だけ写しで比べ、残りは生の Python を流す（`test_golden_expected` の NAMES には入るが、`login`・`diagworker`・`accdb` は一部）。
  - **残り（11.5 の表の更新）**: ① の残りは `publish`・`navi`（`py_api` を通す偽の DLL 越しの呼び出し）・`jobrun`・`localrun`（Python のワーカーを流す）・`shortcut`・`favicon`・`residency`・`releaseset`・`releasestatus`・`releasewatch`・`releasepub`・`defaults*`（`test_rust_save` の `py()`・`ASK` 系の道具を借りる物は ②）・`mfiles`・`mfolder`・`mxlsx`・`mbundle`・`mpreview`（実ファイル・LibreOffice に依る）。② は約 44 本のまま、③⑤ も変わらない。
- **今回の範囲と理由（12 本）**: 入力が乱数（種を固定）・固定の表で決まり、Python の側が in-process の純関数か、1 回の台本で答えが決まる物。`navistatus`（診断の解釈）・`mlex`（字句解析と文字の表）・`mlib`（名前の一覧）・`casefold`・`paths`（置き場・道の読み方 500 件超）・`log`（記録の読み出し）・`inspect`（RNE の読み取りと接続の組み立て）・`diagworker`（DLL の診断）・`accdb`（出力の下準備と cp932）・`login`（symnavim.conf の読み方）・`mdocument`・`mdoceval`（M のクエリの集まり）。写しは約 255 KB（gzip。`mlib` の関数の答え 16 KB は `golden_m`）。置き換えた Python 側の試験は 0 本（基準だけ置き換えた）。
- **共通化したこと（新しい道具は作っていない）**: `tests/golden.py` は変えていない（`answer`・`rt`・`fs_state`・`tok`/`untok`）。`casefold` の全字の比べは、畳むと字が変わる字だけを写し（約 1,500 字。ほかは同じ字のまま）、`accdb` の cp932 は書ける字の 16 進だけを写した（書けない字は表に無い＝書けない）。全部を写すと 1 MB を超えるため。
- **9d で分かった落とし穴**: (1) 頼みの鍵に入れる「置いたファイルの中身の控え」が、中身に一時フォルダーの道を含む（`local.json` など）と、流すたびに鍵が変わって写しが引けない（`paths`）。道を `<T>` に直してから控える。(2) 「~」を展開する試験は、この PC のホームの道を答えに残す。HOME・USERPROFILE を一時フォルダーの下へ向ける（Linux のみ。Windows は生の Python のまま）。ただし、そのフォルダー名を `home` にすると、環境の道の見張り（`/home/`）に掛かるので `homedir` にした。(3) 流すたびに答えが変わる物（`Text.NewGuid()`・`Number.Random()`）の Python の答えを写すと、取り直すたびに写しが割れる。比べに使わない問いは、Rust だけに問う形にした（`mlib` の `test_unported_names_go_to_python`）。
- **守りが減らないことの確かめ**: Rust をわざと壊し（`navistatus.rs` の「DLLが見つかりません」・`mlang/lex.rs` の「コメント /* が閉じていません」・`mlang/libnames.rs` の `#date`・`casefold.rs` の畳み方・`paths.rs` の `expand`・`applog.rs` の `matched`・`inspect.rs` の時間型の絞り込み・`diagworker.rs` の選んだ理由の文・`accdb.rs` の `DOUBLE`・`secret.rs` の `parse_conf` の誤りの文・`mlang/document.rs` の「同じ名前のクエリが2つあります」「クエリ「…」がありません」）、写しで比べる 12 本が赤くなることを確かめた（navistatus 1・mlex 3・mlib 1・casefold 2・paths 1・log 3・inspect 1・diagworker 1・accdb 1・login〈ConfReadTest〉1・mdocument 1・mdoceval 1 件）。戻して緑。写しの全件を取り直し（Python 3.12・Linux）、2 回続けて同じバイトになることを確かめた（`mlib` の `golden_m` 側も。最初は `Text.NewGuid()` の乱数で割れたので、上の (3) の形に直した）。別の名前・別の深さのフォルダー（`…/deep/a/b/zz-other`）へ写しても通る。
- **減る守り**: 9a〜9c の記録の (1)〜(4) と同じ（Python を直しても食い違いが自動では出ない・頼みや台本を変えると取り直しが要る・写しは Python 3.12・Linux〈glibc〉の答え・**Windows では写しを使わず生の Python で比べる**）。今回の 12 本の Windows の結果は、CI を待つ（手元では確かめていない）。`paths`・`diagworker`・`log` は Windows の道・errno の書き方・実時間に依る所があるが、Windows は生の Python のままなので、これまでと同じ答えで比べる。
- **残り**: 上の「残り」。`setup-python`・pip の撤去は、全部が済み、Windows でも写しが使えるようになってから。

### 11.7 9f への下調べ: ② の材料づくり（`MAKE`/`py_make`/`local_export`）を固定ファイルにする設計案（案。実装と、設計を直した所は 11.9）

- **いまの材料づくり**: ② の試験は、小さなアプリの場所を作ったあと、Python を 1 回起こして設定の写し（SQLite）を作る。`tests/test_rust_config.py` の `MAKE`（`app.init_settings_db()`→`app._save_local(cfg)`→任意の `INSERT`〈`sql`〉→`app.flush_local_to_master()`）で、手元の写し（`<NAVI_LOCAL_ROOT>/cache/app_settings.sqlite3`）と共有のマスター（`<NAVI_CONFIG_DIR>/app_settings.sqlite3`）の 2 つができる。Rust はこれを読む（Python の答えを比べる試験でも、Python が答える側と Rust が答える側の両方に同じ写しを置く）。`py_make`（`usersroot`・`defaults` ほか）・`py()`（`test_rust_save`）・`local_export`（`MAKE` のあとに `/api/bundle/export` を呼んで、既定の JSON 群〈`jobs.json` など〉を作る。`defaultsapply`・`defaultstick`・`defaults` の `test_offer_diff_buckets` の材料）がこの口。`MAKE`/`py_make` を使うファイルは 39 本。
- **材料の種類（頼みの数は、試験の中にある表なので少ない）**: (a) 設定 `cfg`: 基本の `full_cfg('')`〈約 18 本が使う〉と、その変形〔`jobs=[]`〈手元が空〉・`cfg_with_rne(root)`〈RNE の実在パスを含む〉・`update_dir` を足した物・クエリだけの物〕。(b) 追加の SQL `sql`: `layout_sql()`〈読取 2・結合 1・クエリ 1〉・`m_queries` の 1 行・実行履歴など。(c) `local_export` の出力（手元の持ち出し JSON 一式）。材料の中身は**試験の側の純粋なデータ**（`full_cfg`・`layout_sql` は Python を呼ばない）で、Python のアプリを呼ぶのは `MAKE` の 1 か所だけ。
- **置き場と引き方**: `tests/parity/materials/` に置く。鍵は `golden.key_of(cfg, sql)`（`<T>` 直しをしてから）で、`materials/<鍵の先頭 16 字>/local.sqlite3.gz`・`master.sqlite3.gz`（(c) は `export.json.gz`）。`py_make(name, cfg, sql)` は、Linux・写しがある・記録でないときは、2 つの SQLite を `<name>/local/cache/` と `<name>/data/Config/`（`env()` が指す場所）へ**解いて置く**だけにし（`twin`・`paths` の複製と同じ形）、無ければ生の `MAKE` を流す（Windows・記録時）。Rust の側は今のまま、置かれた写しを読む。
- **控え方（決まった中身にする）**: 取り直しは Python 3.12・Linux で、`DATARELAY_GOLDEN=record` の道具から。時刻（`updated_at` など）は `app.datetime` を固定の `Fixed` に差し替え（`ASK` と同じ）、新しく振る id は `uuid.uuid4` を番号つきの固定値に差し替えて作る。それでも SQLite のファイルのバイトが 2 回で割れるなら、ファイルでなく**行の控え**〈`golden.file_sha` が控えている「表の定義＋型つきの行」の形。JSON〉を置いて、使うとき `sqlite3`（標準）で組み立てる。2 回続けて同じバイトになることを確かめる（9a〜9e と同じ）。`COMPUTERNAME` など環境に依る値は、取るときに固定する（マスターの控えに PC 名を残さない）。
- **利用者名・業務名・絶対パスを混ぜない**: 材料の値は試験の見本（`D:\out`・`PC1`・`受注`・`u@pc` など）だけで、作業フォルダーの道は `<T>` に直して保存し、置くとき（`UPDATE` ではなく、文字を差し替えて組み立てる）に戻す。`tests/test_golden_expected.py` の環境パス見張りを `tests/parity/materials/` にも広げ（SQLite は解いた文字・行で走査）、`/home/`・`/root/`・`/tmp/`・`.claude`・利用者名・PC 名・モデル名があれば赤にする。
- **順番**: 9f-1 `usersroot` 群〈今回 9e で Python 側の答えを写しにした 12 本の Rust 側の材料。`py_make(name+'rs')` だけが残っている〉→ 9f-2 `config`・`save`・`writes`・`run`・`runner` など ②。`local_export` は 9f-1 の最後。材料が固定になれば、`import app`・`ASK` の Python 起動は、Windows（生の Python）・記録時だけになる。
- **減る守り・分からないこと**: (1) 材料を作る `app._save_local`・`flush_local_to_master` を直しても、固定の材料は古いまま（Python を直さない前提。段 8 以降）。(2) SQLite のファイルのバイトが Python/SQLite の版で変わる懸念は、行の控えに切り替えれば避けられるが、Rust が読む「ファイルの形」（ページサイズ・ジャーナル）の試験としては、組み立てた SQLite が実物と同じ形か別に確かめる要がある。(3) 材料の数は実測していない（頼みを列挙する道具を、9f の最初に作って数える）。

### 11.8 9e の記録（2.213.0）

- **棚卸しの見直し（11.6 の「残り」を、ファイルの中を読んで最新に）**: 9a〜9d で Python 側を写しに置き換えた試験ファイルは計 57 本。今回 14 本（と accdb の出力の可否の部分）が加わり計 71 本。残りの ① は次のとおり。
  - `mfiles`・`mxlsx`・`mfolder`・`mbundle`・`mpreview`: 実ファイル・openpyxl 製のブックに依る。**`mfiles` は一覧の `Date created`・`Date accessed`（作った時刻・最後に読んだ時刻）を Python と並べて比べており、値が流すたびに変わるので、そのままでは写せない**（9f 以降で「ファイルの実際の時刻から期待値を試験の側で作る」形に替える）。`mxlsx` はブックの中身の控え（zip の中の時刻は流すたびに変わる）の作り方を決める要がある。
  - `navi`・`jobrun`・`localrun`・`postrun`・`sidecar_parity`: 偽の DLL の呼び出しの記録・Python のワーカーの起動・設定の写しの材料づくり（`localrun` は `app.py` で設定を作る）が混ざる。材料の固定（9f）のあと。
  - `parquet`: Python に突き合わせる物が無い（`PythonKnowsTheFormat` は Python 自身の性質）。
  - ② 約 44 本はそのまま（11.7）。③⑤ も変わらない。
- **今回の範囲と理由（14 本）**: `tests/test_rust_usersroot.py` の `UsersRootParityTest` を継ぐ 13 本（`releasepub`・`releaseset`・`releasedir`・`releasestatus`・`releasewatch`・`shortcut`・`favicon`・`residency`・`defaults`・`defaultswrite`・`defaultsapply`・`defaultstick`・`exit`。基底の口を直すと、同じ基底を借りる `accdb` の出力の可否〈`CapabilitiesParityTest`〉も写しを要するので、あわせて写した）と `publish`。基底を継ぐ物は、比べる口が基底の 3 つ（`defaults.both`・`releasepub.go`・`shortcut.duel`）に集まっており、そこを 1 か所ずつ直せば全部が写しで比べられる。残りの ① より先に入れた理由は、(1) 口が少なく、レビューが 1 つの仕組みで済む、(2) Python 側の「材料」は Rust 側に置く物と同じなので、Python 側の材料づくり（`py_make(name+'py')`）と Python の起動を省けて試験が速くなる（この群の写しの取り直しは 1 周約 2 分半、写しでの実行は約 1 分強）、(3) 11.7 の設計の最初の対象（9f-1）がこの群。
- **共通化したこと（新しい道具は作っていない。`tests/golden.py` は変えていない）**: `UsersRootParityTest` に `gold_case`（Python の答えを決める頼みの全部。問い合わせの並び・環境変数〈置き場の指し方・利用者名など〉・Python が動く前の置き場の中身の控え・設定の材料〈cfg・sql・旗〉・指す zip の中身）、`gold_answers`（Python の答えの並び。比べる前の印〈`mask`〉を当てた形で写す）、`gold_side`（Python が動いたあとの値。置き場の残り・設定の中身）を足した。どれも `golden.answer` を呼ぶだけ。写しを使うときは Python 側の材料づくり・起動を省く。写しは継いだ試験ファイルごと（`tests/parity/expected/test_rust_<名前>.json.gz`）。
- **`publish` の更新時刻の扱い（先に決めた）**: 公開・控えの整理は更新時刻まで比べる（元は秒まで一致）。絶対の時刻は流すたびに変わり写せないので、**流した時刻 t0 からの秒数**で持つ。試験が置いた時刻（t0 から日数をさかのぼる）をそのまま残した物は、秒数まで比べる（控えの「何日前」の判定を決める）。公開が「いま」付けた物は t0 の前後 1 時間以内を `now` の 1 つの印にする（秒の境目で 1 秒ずれる不安定さも消える。「残したか、いま付けたか」は区別できる）。指紋のファイル名（公開先の道の指紋）は印にして、中身を比べる（名前の付け方は、読み戻す `unchanged` が確かめる）。
- **9e で分かった落とし穴**: (1) 鍵に入れる「置いた物の控え」は、流すたびに変わる物を直す（名乗りの時刻はいまからの時間数に・書き出しの時刻と乱数 id は印に・書きかけの名前に入るプロセス番号は `<pid>`）。(2) 試験自身が答えに入れる印が写しの印（`<T>`）とぶつかると戻し間違えるので、別の印（`<top>`）にした。(3) 偽のホームの名前 `Users` が環境パスの見張り（`/Users/`）に掛かる。両側に同じ印（`<Users>`）を当てる。(4) Python が書いた物を直に読んでいた確かめ（`releasewatch` の `update.json`）は、Rust 側の物を読む形に直した（突き合わせは tree の比べで済んでいる）。(5) 設定の中身の整え（更新時刻・乱数 id・予定の並び）は、写す前に済ませる（`calm`）。
- **守りが減らないことの確かめ**: Rust をわざと壊し（`residency.rs` の「自動実行の予定あり」・`releasepub.rs` の「ZIP が選ばれていません」・`releaseset.rs` の「消せません」の文・`shortcut.rs` の作る途中の木の文・`favicon.rs` の候補の名前・`defaults.rs` の書けない理由の文・`defaultswrite.rs` の「既定の設定がありません」・`defaultsapply.rs` の「当て方が分かりません」と「既定の設定から始めました」・`releasewatch.rs` の知らせの題・`releasestatus.rs` の `outdated`・`paths.rs` の「2つ上」の文・`publish.rs` の世代数の境目〈`<` を `<=`〉・`cleanup.rs` の `still_running`）、写しで比べる 14 本が赤くなることを確かめた（publish 1・releasepub 1・releaseset 1・releasedir 2・releasestatus 4・releasewatch 1・shortcut 2・favicon 1・residency 1・defaults 1・defaultswrite 2・defaultsapply 1・defaultstick 2・exit 1 件）。戻して緑。写しを 1 件壊しても赤（`residency`）。9b で赤くならなかった `publish.rs` の世代数の境目は、今回の `publish` で赤くなる（世代数 1・3・10 の組み合わせを持つため）。写しの全件を 2 回続けて取り直し、15 ファイル（14 本と accdb）とも同じバイトになった。別の名前・別の深さのフォルダーでも通る。
- **減る守り**: 9a〜9d の記録の (1)〜(4) と同じ。加えて、(5) Python 側の材料づくり（`py_make`・`local_export`）は、`local_export` を使う試験（`defaultsapply`・`defaultstick`・`defaults`/`defaultswrite` の `test_offer_diff_buckets`）では生の Python のまま。(6) 頼みに入っていない Python 側の状態（`app.py`・`lib`・`templates`・`static` のコード）は鍵に入れていない。直したら取り直す。(7) **Windows は写しを使わず生の Python で比べる**。今回の 14 本の Windows の結果は CI を待つ（手元では確かめていない）。Windows の目で見直した所: 時刻の比べ（`snapshot` の t0 からの秒数）・`<pid>` 直し・指紋のファイル名の直し・`\` の道〈`gold_sha`・`mask`〉。
- **残り**: 上の「棚卸しの見直し」。

### 11.9 9f の記録（2.215.0）

- **11.7 の設計から直した所（実装して分かったこと）**:
  1. **材料はファイルでなく中身の控え**にした（設計案の「行の控え」の側）。実測で、同じ中身の手元の写しとマスターでも SQLite のファイルのバイトは割れる（先頭の変更カウンターなどが違う）。控えは、`sqlite_master` の定義（`sqlite_sequence` を除く）・表ごとの行（`rowid` の順・型のまま。bytes は印つきの文字）・`sqlite_sequence`・`user_version` の JSON で、置くときは標準の `sqlite3` だけで組み立てる。置き場の指し方〈`<名>.master.txt`・手元とマスターの更新時刻を同じに〉も、Python の書き戻しと同じにする。
  2. **鍵と置き場**は設計の「`materials/<鍵の先頭 16 字>/…`」ではなく、**試験ファイルごと**（`tests/parity/materials/<試験ファイル名>.json.gz`。鍵は 9a〜9e と同じ `golden.key_of`・`golden.answer(..., store=)`）にした。`golden.py` の本体は変えず、新しい道具は `tests/materials.py` だけ（`golden.py` に足したのは、答えに入るアプリの版を `<V>` に直す印だけ。下の (7)）。
  3. **材料だけでなく「Python の答え」と「Python が動いたあとの設定の写し」も同じ道**（`SaveParityTest.py` が `gold_py` を見て `materials.gold_py` を通る）にした。多くの試験が、Python が動いたあとの写しを `dump(...)` で読んで Rust と比べるため、材料だけ固定しても Python を外せない。鍵は、台本の文字・入力・引数・動く前の置き場の中身（設定の写し 2 つの控えと、ほかのファイルの名前と中身〈zip は中の名前と中身。名前に入る道の指紋は印〉。置き場の外の入力は `gold_dirs`）。**記録のときは、Python が置き場に設定の写し・記録以外のファイルを足したら止める**（足す呼び出しは、この道では写せない）。
  4. **取り直しを決まった中身にする**: 取り直しの Python には、`app.datetime` を 2026-11-01T00:00:00 に固定する前置きと、`uuid.uuid4` を番号つきの固定値にする前置きを足す（流す Python のコードそのものは変えない）。番号の始まりは**呼び出しごとに違う値**（台本・入力から決める）。同じ始まりだと、先に作った写しの id と、あとで新しく振る id がぶつかる（`<new1>` が `<new21>` になって割れた）。
  5. **Rust の core が同じ設定を作れるか**: `datarelay-core init-settings` は、表の形（空の写し）を Python 無しで作れる（`tests/test_golden_materials.py` で、写しの表・列の名前と突き合わせた）。一方、対象・予定・マスタの中身を書く保存の道〈`writer.rs`〉で材料を作ると、試験が確かめる Rust 自身で Rust への入力を作る形になり、突き合わせの意味が薄れる。そこで中身は、Python が作った物を写し取って固定する道を選んだ（`tests/test_golden_materials.py` が、写しの基本の設定が「いまの Python が同じ手順で作る物」と同じ中身であることを見張る。`app.py`・雛形を直したのに取り直さないと赤くなる）。
- **範囲（14 本と、基底の 13 本の Rust 側）と選んだ理由**: 設定の写しを **1 回の呼び出しで作り、答えを 1 回の呼び出しで取る**（`self.py(MAKE…)`・`self.py(ASK…)` の組）、Python が置き場にファイルを足さない、実時間の待ち・ワーカー・DLL・保管庫を使わない物から。`axisblock`・`post`・`poststeps`・`mpostpreview`・`mqueries`・`navidiag`・`scheduler`・`validate`・`commands`・`rnelayout`・`variantspreview`・`rnemaster`・`runsplit`・`splittrial`（計 158 件の答え。材料 88 件）。9e の継ぎ先 13 本は、基底の `py_make` を写しから置くようにして、Rust 側の材料づくりの Python 起動を無くした（Python の答えの写しは 9e のまま。**写し直したが、版の印を除いて同じ中身**）。Python（flask 無し）が居なくても、27 ファイルの 130 試験が通る（生の Python で約 255 秒だった物が約 68 秒）。写し: 材料 27 ファイルで約 110 KB・答えは全体で約 1.85 MB（上限 2 MB に近い。次の回で上限を見直す）。
- **9f で分かった落とし穴**: (1) 試験が置く RNE の更新時刻は、設定の写しの材料（指紋）と鍵に入るので、決めた値にする（`materials.settime`。`rnelayout`・`rnemaster`・`runsplit`・`splittrial`）。(2) 控えのディレクトリの名前に入る道の SHA-1 の先頭 16 字（`split_baseline/<名>_<指紋>`）は、一時フォルダーで変わるので印にする。(3) xlsx など zip の中の時刻は、流すたびに変わる（中の名前と中身で控える）。(4) Python の答えに入る実測（`elapsed`・`timing`）・時計からの経過（`age_minutes`）は、試験の比べでは見ない物に限り、写すときに 0 にする（`gold_calm`。`mpostpreview`・`splittrial`）。(5) 試験ファイルに別の試験の class を取り込んでいると、その class の写しは取り込み先でなく**元のファイル名**で書かれる。取り直しは、置き換えた試験の全ファイルを**1 回の実行で**流す。(6) 一時フォルダーの外に `mkdtemp` で置く入力は、鍵が流すたびに変わる（`mpreview` は一時フォルダーの下へ直したが、一覧の作った時刻が変わるので 9f では外した）。(7) **答えに入るアプリの版**（`build_version`・`appVersion` など）は、版を上げるたびに写しが古くなる。9e の 4 本〈`defaultswrite`・`exit`・`releasestatus`・`releasewatch`〉は、main の 2.214.0 の時点で、写しが 2.213.0 のまま古くなっていた（Linux の写しの試験だけが赤く、Windows の CI は生の Python なので気づけなかった）。`golden.tok`・`untok` が版を `<V>` に直すようにして、版を上げても写しを取り直さなくてよい形にした（その 4 本の写しは、版の印だけが変わった）。
- **守りが減らないことの確かめ**: Rust をわざと壊し（`axisblock.rs` の 400 字の切り・`mqueries.rs` の式の上限・`commands.rs` の知らせの文・`rnemaster.rs` の `stale` の鍵・`navidiag.rs` の文・`validate.rs` の項目名・`post.rs` の手順の名前・`postpreview.rs` の文・`scheduler.rs` の知らせの題・`splittrial.rs` の見込みの文・`runsplit.rs` の文・`rnelayout.rs` の文・`variantsroutes.rs` の既定の言い方）、置き換えた 14 本がすべて赤くなった（共有部分で複数の本が赤くなる）。写し〈答え〉を 1 件壊しても赤（`axisblock`）、材料を 1 件壊しても赤（`navidiag`）。取り直しは 2 回続けて同じバイト（`mpostpreview`・`splittrial` が実測で割れた所を (4) で直したあと）。別の名前・別の深さのフォルダーでも通る。辞書の鍵の並びには依らない（写しは鍵を並べ替えて保存し、そのまま比べる）。
- **減る守り**: 9a〜9e の記録の (1)〜(4)・(6) と同じ。加えて、(5) 材料は取った時点の `app.py`・既定の雛形の中身（直しても古いまま。`test_golden_materials` が基本の設定だけ見張る。変えたら取り直す）。(6) 鍵に入れない Python 側の状態〈`app.py`・`lib`・`templates` のコード、置き場の外の入力のうち `gold_dirs` で指さない物〉。(7) **Windows は写しを使わず生の Python で比べる**。この 14 本と材料の道具の Windows の結果は CI を待つ（手元では確かめていない）。Windows の目で見直した所: 写しの道は Linux だけ（`golden.use_gold`）・Windows と記録でないときは道具を通さず従来どおり流す・`<V>` は写す側の直しで生の値には触れない・`os.utime` の更新時刻の固定は Windows でも動く・新しい道具の試験は、写しを使う物を Linux だけにした。
- **9f の範囲外で見つけたこと（直していない）**: 9b・9c で写した 3 本 — `test_rust_parity` の「期間の試算」・`test_rust_splitpart` の `test_period`・`test_rust_variantsperiod` の `test_point_period` — は、答えが**実行した日**で変わる（相対期間）ので、写した日（2026-12-18）と違う日に Linux で写しと比べると赤くなる（手元で 2026-12-19 に流して確かめた。Windows の CI は生の Python 同士なので気づけない）。9f の道具とは関係が無い。次の回で、試験が「いま」を決めた値にする（`DATARELAY_FIXED_NOW`・`Fixed`）か、写しの日付を印にする。
- **まだ Python を起こす所**: `local_export`〈持ち出しの JSON。`defaults` の `test_offer_diff_buckets`・`defaultsapply`・`defaultstick`〉と、`py_make` を使うが答えを写していない試験。
- **残りの順番（見込み。1 件ずつ読んではいない）**: (a) 次の回: 置き場の外の入力を `gold_dirs` で指せば足りそうな物〈`text`・`logedit`・`fieldshape`・`nondict`〉と、独自の `run_py` を `SaveParityTest.py` に寄せる物〈`masters`・`diag`〉。(b) 時刻・指紋・Python が置き場にファイルを足す物: `mpreview`・`mfiles`・`mfolder`・`mbundle`・`config` のルート・`writes`・`save`・`viewer`・`join`・`book`（ファイルの作った時刻の扱いと、書いたファイルの控えを先に決める）。(c) ワーカー・DLL・保管庫・実時間の待ちに依る物: `variantscount`・`inspectroutes`・`navistatus_route`・`run`・`runner`・`serve`・`external_runner`・`queue_join`（Python のワーカーの起動を写せる形にしてから）。(d) ③⑤ は 11.8 のとおり。`setup-python`・pip の撤去は、全部が済み Windows でも写しが使える形になってから。

### 11.10 9g の記録（2.216.0）

9f で「範囲外で見つけたこと」にした、写しの作りの欠陥（実行した日で答えが変わる・合計容量が上限に近い・写しの古さ）の後始末。道具の追加は少なく、試験の側の直しと見張りが中心。

- **(1) 実行した日で答えが変わる試験**:
  1. **原因**: 答えに今日が効く（相対期間を「いま」から当てる）3 本 — `test_rust_parity` の期間の試算・`test_rust_splitpart` の `test_period`・`test_rust_variantsperiod` の `test_point_period`（ほか同じ型の `test_cond_period`・`test_period_failures_match_python`・`test_value_is_found_with_period`）— は、写した日（2026-12-18）と違う日に Linux で写しと比べると、Rust だけが別の日の答えを返して赤くなった。Windows の CI は写しを使わず生の Python 同士なので、気づけなかった。
  2. **直し（最小の方法）**: 写しを使う Linux の道と、写し取る道だけ、「いま」を `golden.FIXED_NOW`（2026-12-18T12:00:00。写した日と同じ日なので写しの中身は変わらない）にそろえる。Rust 側は既にある `DATARELAY_FIXED_NOW`（`Core.fixed_now`。answer・`--navi-worker` が読む）を `golden.now_env(__name__)` で渡す。Python 側は、写し取るときだけ `golden.py_env(__name__)` が `DATARELAY_FIXED_NOW`・`PYTHONHASHSEED=0` と、`datetime.now()`・`today()`・`utcnow()`・`date.today()` を決める `tests/fixednow/sitecustomize.py`（`PYTHONPATH` で渡す）を足す。**Windows と写しの無い試験（生の Python）には何も足さない**（9e の `<Users>` の赤の教訓）。時計の差し替えは、元の `date`・`datetime` の値も `isinstance` が仲間と見る形にした（`datetime.date()` が返す元の値で、Python の判定が割れたため）。
  3. **M 言語の写し（`tests/test_rust_meval.py` の `both`）**: Python の例外の文に型の名前（`datetime.date`）が入るので、上の差し替えは使わず、`Host` の「いま」と、年の無い日付の文字が使う `navi_mconv.date.today()` だけを、取り直す Python の台本の中で決める。これで流すたびに変わっていた `mclock` の「いま」と、集合の並びで変わっていた `mtable` の列名（hash の種を 0 にした）が決まった。台本（`PY`）の文字が変わったので、台本の SHA-256 を鍵に入れる `mdoceval` の鍵だけ変わった（答えは同じ）。
  4. **確かめ方**: 今日をずらして流す道具 `tests/tools/fakedate.c`・`fakedate.sh`（`LD_PRELOAD`。時計と、`stat` が返す更新時刻、`utime` が書く時刻を同じだけずらす。時計だけずらすと、保管日数などファイルの時刻と「いま」を比べる試験が、実際に別の日に流したときと違う答えになり、偽の赤が出る）。写しの道の全件（写しのある 88 ファイル・426 件。見張りを含む）を、今日を 2026-12-18・2026-11-30（月末）・2026-12-31・2027-01-01（年末年始）・2027-03-01・2028-02-29（うるう日）にして流し、全部通った。直す前は、同じ流し方で 2026-12-19 に 3 件・2029-06-15 に 6 件（ほか 1 件は更新時刻をずらさない道具の偽の赤）が赤かった。
- **(3) 洗い出し**: 全写し 113 ファイル（答え 65・M 言語 21・材料 27）を、**今日を 2031-05-05 にずらして**取り直して（Python 3.12・Linux・`DATARELAY_GOLDEN=record`）、直した状態の写しとバイトで比べた。違ったのは、上の `mclock`・`mtable`（直した）と `mdoceval` の鍵だけで、ほかは今日・版・環境に依らなかった。写しの中の日付らしい文字列（約 37,000 件）の大半は、試験が決めた日付〈2026-11-01 ほか〉の定数。見張りとして次の 3 つを `tests/test_golden_expected.py` に足した: ① `tests/golden_dates.py` が数える日付らしい文字列・UNIX 秒らしい数の控え `tests/parity/dates.json`（約 28 KB）と写しが合うか〈今日が混ざると赤い。変異で確かめた〉、② アプリの版・Python の版・OS の名前が直書きされていないか、③ 下の大きさ。取り直して控えが変わるのが正しいときは `python tests/golden_dates.py --write`。
- **(2) 大きさの上限**: 答えの置き場の合計 2 MB だけだったのを、**1 本 1 MB・置き場ごと〈答え 3 MB・M 言語 1 MB・材料 1 MB〉・全部で 5 MB** に分けた（いま答え 1.85 MB・M 言語 0.63 MB・材料 0.11 MB・最大の 1 本 `rowaxis` 0.74 MB）。理由: 1 本の上限は飛び抜けて大きい 1 本が余地を食うのを防ぐ。置き場ごとは、段 9 の残り（25 本ほど。1 本 30〜100 KB）を足しても収まる 3 MB にして、合計は 5 MB で歯止めにする。圧縮の改善は見送った（`rowaxis` は gzip 前が約 14 MB の同形の掃引で、lzma なら約 0.43 MB に縮むが、全写しの形式〈`.json.gz`〉と読み書きの道具を変える割に、足りなくなる前に効かせる必要が無い）。写しは配る zip に入らない（`.gitattributes` の `/tests export-ignore`。見張りに足した）。
- **減る守り**: 写しの「いま」は 2026-12-18T12:00:00 の 1 日だけ（月末・うるう日・年始の動きは、Rust と Python が同じ日付計算かを、その日で比べる試験にはなっていない。そこは生の Python と比べる Windows の CI と、今日をずらした流し方の確認が担う）。
- **確かめていないこと**: Windows の結果（CI 待ち。Windows の目で見直した所: 時計の差し替えと日付の固定は Linux の写しの道と写し取る道だけ〈`golden.now_on`〉・生の値には掛けない）。ほかの 113 ファイル以外の試験〈写しの無い Python を流す物〉の、今日への依存は洗い出していない。


### 11.11 9h: Windows でも写しを使う（2.221.0）。差の吸収の設計

**決定（利用者）**: Windows の固定の答えは **A**＝Windows でも Linux と同じ写し（`tests/parity/expected/`・`golden_m/`・`materials/`）を使い、OS 固有の差は**比べ方**（正規化と許容幅）で吸収する。OS ごとの写し（B）は採らない。

**背景**: 9a〜9g まで、写しを使うのは Linux だけで、Windows・写し取り・写し無しは生の Python と比べていた（sin の最後の桁・errno の文言・パス区切りが OS で違うため。#238 の Windows CI で 3 件割れた）。Python を外す（`app.py`・`lib/`・`sidecar.py`・CI の setup-python/pip の撤去）と、Windows には固定の答えによる保護が無くなる。それを先に解消する。

- **設計（先に決めた物）**
  1. **口は 1 つ**: `golden.use_gold` から OS の条件を外し、環境変数 `DATARELAY_GOLDEN_USE` で道を選ぶ。未設定・`force` は、写しがあれば Windows でも Linux でも写し（`force` は CI が「写しの道」を名指しで流すための印で、既定と同じ）。`live` は、写しがあっても使わず生の Python と比べる（移行の間の並走用）。写し取る道（`DATARELAY_GOLDEN=record`）と写しの無い試験は、これまでどおり生の Python。この PR の既定は「Windows でも写しの道」。
  2. **比べる部品は 1 つ**: `tests/golden_cmp.py` の `diff(a, b)`。辞書（鍵の集合が同じ・並びは不問）・並び（長さと順番）・入れ子を再帰で比べ、**葉にだけ**許しを掛ける。型が違えば別物（整数と浮動小数、真偽と数は混ぜない）。差は {道筋, 種類, 写し側の値, 実際の値} の一覧で返す。
  3. **許しを掛ける場所**: 写しを使った試験の中の `assertEqual` だけ。`use_gold` が写しを使うと答えたとき `mark_gold()` で印を付け、`TestCase.run` が試験ごとに印を消す。取り付け（`TestCase.assertEqual` の差し替え）は、OS が Linux でないとき（`DATARELAY_GOLDEN_COMPARE=tolerant` で Linux でも掛けられる。手元で Windows の比べ方を確かめる口。`exact` で Linux でも掛けない）。**まず元の `assertEqual` を流し、割れたときだけ**許し付きで比べ直すので、緑の試験の動きは変わらず、許しは割れた差にだけ働く。Linux の道は厳密のまま。
  4. **許しの中身（3 種類。それ以外は一切許さない）**
     - (a) **浮動小数**: 相対誤差 1e-12 以内、または 0 の近く（絶対誤差 1e-15 以内）なら同じ。NaN は NaN と同じ、inf は同じ符号の inf と同じ。**根拠**: 倍精度の 1 ulp は約 2.2e-16 で、libm の差（sin・pow・exp の最後の 1〜数ビット）や `fsum` の積み上げの差は 1e-14 に収まる。1e-12 は約 4500 ulp で、これを超える差（桁の取り違え・丸めの違い・式の誤り）は拾う。0 の近くは、打ち消しで残る雑音（sin(π) ≈ 1.2e-16）を相対では比べられないので、1 に対する 1 ulp の数倍の絶対誤差にした。
     - (b) **errno・OS の文言**: `OS_TEXT_RULES`（名前・正規表現・記号）に載せた物だけを、**両側に同じ規則で**記号に直して比べる。**載せるのは、Windows の CI の実測で食い違いが出た文言だけ**で、推測では足さない（手元の Linux では、どの文言が違うか分からないため）。この PR の最初の push では空で、並走の CI が出した差を、根拠つきで 1 件ずつ足す（下の「吸収した差」）。
     - (c) **パス**: 区切り（`\` と `/`。続く区切りは 1 つに）と、頭のドライブ文字の大小だけが違うときは同じ。両側に同じ規則（`_norm_path`）を掛けて比べる（9e の `<Users>` の教訓どおり、記号化は写しを取る側〈Linux〉だけ。Windows の生の値は変形せず、比べる側で両方を同じ規則に通す）。ドライブ以外の大小文字・中身・末尾の区切りは許さない（実測で根拠が出るまで）。`tok`/`untok` の記号化（`<T>`・`<R>`・`<P>`・`<V>`）は変えていない。
  5. **入力の作り方の OS 差**: 写しの鍵は入力から作るので、Windows で入力が変わる試験（`os.name=='nt'` で strftime の未知の指定を避ける `test_rust_config` の乱数入力）は、写しの道では Linux と同じ入力を作る（`NT_LIVE`）。生の Python の道だけが Windows 用の入力。
  6. **見張り**: `tests/test_golden_cmp.py`（許容の境界・NaN・inf・入れ子・並び・鍵・型・パス・OS 文言の規則・取り付けの範囲・集める道）と、**変異**: 偽の写しと別の Python で、(1) 最後の桁と区切りだけ違う写しは tolerant で緑・exact で赤（許しを掛けた所が本当に差を拾っている）、(2) 写しを 1 件壊す（数値・文字・パスの中身・鍵の欠け）と tolerant でも赤、を確かめる。
- **並走（CI の Windows ジョブ。移行の間だけ）**: `desktop.yml` で、写しのある試験ファイル（`.github/scripts/golden_files.py` が数える 53 本）を、① 写しの道で、割れた差を 1 つで止めず全部書き出す（`DATARELAY_GOLDEN_USE=force`・`DATARELAY_GOLDEN_COLLECT=1`・`DATARELAY_GOLDEN_REPORT`。許しで救えた差も根拠として残る。差は artifact `golden-diff-windows` と実行の要約に出る）、② 全試験を既定（写しの道）で流す（本番。1 件でも割れたら赤）、③ 写しのある試験ファイルを `DATARELAY_GOLDEN_USE=live`（生の Python の道。これまで Windows で通っていた道）で流す、の 3 つを流す。①②③ がすべて通れば、写しと生の Python は Windows で一致している。③ は Python を外す段で、`setup-python`・pip と一緒に外す。
- **手元で確かめられないこと**: Windows の実測そのもの（浮動小数・errno・パス）。手元では、比べ方の単体・取り付け・変異と、Linux で Windows 風の比べ方（`tolerant`）にした全写しの試験までを確かめる。

- **並走 1 回目の結果（PR #255 の 2bd890f。Windows。ログ全文で確かめた）と、その分類**
  - ③ **生の Python の道**（写しのある 53 本・294 件）: **通った**（失敗 1 件は、変異の確認の試験が `DATARELAY_GOLDEN_USE=live` を引き継いで写しを使えなかった試験側の誤り。環境を掃除して直した）。つまり Windows の生の Python と Rust は、これまでどおり一致している。
  - ① **写しの道・差の収集**: 差 323 件（許しで救えた 267・救えない 56）。救えない 56 件は、辞書の鍵がパスで区切りだけ違う物（`PublishParityTest` 50・`VariantFileParityTest` 5 ほか）と、変異の確認の試験の自己記録 1。救えた 267 件は、すべて値の葉の区切りだけの違い（`path`。`VariantSplitParityTest` 157・`PublishParityTest` 46・`VariantFileParityTest` 28・`VariantCondParityTest` 12・`SplitMergeParityTest` 12・`FinishVariantsParityTest` 7）。
  - ② **既定（写しの道）**: 1194 件中、失敗 161・エラー 2。内訳は次のとおり。
| 種類 | 件数 | 例（実測） | 分類 | 直し |
|---|---|---|---|---|
| (1) 写しの鍵が見つからない（Windows の頼みが Linux の頼みと別の鍵になる） | 約 150 | `axisnow`・`defaults`・`shortcut`・`validate`・`publish` ほか | **吸収してよい差かは未確定**（頼みの中の何が違うかをまだ見ていない） | 鍵を探す形を足した（記号のあとの区切りをそろえる・改行の違いだけなら中身の控えをそろえる・一時フォルダーの実体の名前と大小文字）うえで、**それでも見つからない頼みは、部品ごとの控えと全文をログに出す**（`KEYDBG`）。次の回で、Linux の控えと見比べて、残った違いを 1 つずつ分類する |
| (2) `untok` が `Invalid \escape` で落ちる | 1（`test_rust_parity` の `setUpClass`） | 写しの `<R>`（Linux の / 区切りの置き場）を、Windows の `D:\a\…` にそのまま差し込み、JSON が壊れた | **写しの欠陥ではなく、道具（`untok`）の誤り** | `\` を含む書き方は JSON の書き方に直して差し込む |
| (3) 浮動小数の最後の 1 ビット | 2 試験（`Number.Sin(2.5)` の `3fe326af0dcfcab0` と `…b1`、`List.StandardDeviation` ほかの `4163785b1e99e3db` と `…dc`） | M 言語の答えは浮動小数を IEEE754 の 16 進で持つので、数の許しが届かなかった | **吸収してよい**（libm の最後の 1 ビット。1 ulp。相対誤差は約 1e-16） | 16 進の `{f: …}` を数に戻して、同じ許しで比べる |
| (4) errno 34 の文言 | 1（`List.StandardDeviation({1e-300,1e-300,1e300})`） | `(34, '…')` の括弧の中の strerror が写し（glibc）と Windows（CRT）で違う | **吸収してよい**（OS が作る文。番号 34 は同じ） | `OS_TEXT_RULES` に errno 34 の括弧の中の文だけを記号にする規則を足した。**文言そのものは、次の回のログ（`GOLDEN-DIFF`）で確かめる** |
| (5) 辞書の鍵がパスで、区切りだけ違う | 10 試験（`PublishParityTest` 8〈指紋を含む〉・`VariantFileParityTest` 2） | `'pub\\出力.sqlite3'` と `'pub/出力.sqlite3'` | **吸収してよい**（区切りだけ。値は別に厳密に比べる） | 鍵をパスの規則でそろえてから、値を比べる（鍵の違いも `path` の差として記録する） |

- **並走 2 回目の結果（PR #255 の def2954。Windows）と、その分類**
  - ③ 生の Python の道: 301 件で失敗 3 件。すべて、1 回目の直しで足した「鍵の探し方」の単体試験（`WindowsLikeKeysTest`）が、`live` では写しを使わないため落ちた試験側の誤り（`live` では飛ばす形にした）。Windows の生の Python と Rust は、引き続き一致している。
  - ① 差の収集: 差 815 件（許しで救えた 800・救えない 15）。救えた 800 件はすべて**パス区切りだけの違い**（`<T>\\rne\\cats.RNE` と `<T>/rne/cats.RNE` など）。救えない 15 件は 2 つだけ: `DiagWorkerTest`（14）と `test_fingerprints` の大きさ（1）。1 回目で出た浮動小数・errno 34・辞書の鍵のパスは、もう割れていない。
  - ② 既定: 1205 件中、失敗 92・エラー 9（1 回目は 161・2）。
| 種類 | 件数 | 実測 | 分類 | 直し |
|---|---|---|---|---|
| (a) 写しの鍵が見つからない | 91（1 回目は約 150） | `KEYDBG` を Linux の控え（同じ試験を Linux で流した部品ごとの控え）と見比べて、頼みの違いを特定した（下の 4 つ） | **頼みの入力の OS 差**。写しの欠陥でも Rust の欠陥でもない | 鍵の作り方を直した（下） |
| (b) `Invalid \escape`（`test_rust_parity` の `test_same_answers`・`test_rust_validate` の 7） | 9 | 写しの `<T>`・`<R>` を Windows の `\` 区切りで JSON に戻すと、写しの中の入れ子の JSON（本文）で `\` の数が合わず壊れた | **道具（`untok`）の欠陥** | `/` 区切りで戻す（Windows も受け付ける。Rust の `\` 区切りとの違いは、比べ方が区切りの違いとして吸収する）。`test_rust_validate` の印（`ENV`）は両方の形を直す |
| (c) `DiagWorkerTest` | 1 試験（救えない 14 件） | `dll_bits` が写しは `None`、Windows の Rust は `64`。`attempts` の数・`exports`・`bit_diagnosis` も違う | **写しが OS に依る事情を持つ**（Linux では本物の DLL を読み込めず、Windows では読める）。吸収できない | `golden.OS_BOUND` に載せ、Linux 以外では写しを使わず生の Python と比べる。Python を外すときは、この試験だけ別の守り（Rust だけの固定の期待値など）が要る |
| (d) `test_fingerprints` の大きさ | 1 | 指紋のファイルの中の公開先の絶対の道が、`\\` 区切り（Windows）と `/` 区切りで文字数が違い、大きさの数が 204 と 161 | **試験の印の不足**（道の書き方で大きさが変わる） | 両側とも道を `<T>` に直し、区切りをそろえて、大きさを数え直してから比べる |

  - **鍵が見つからなかった 6 つの原因（`KEYDBG` と Linux の控えの見比べ）と直し**
    1. 記号のあとのパス区切り: `<T>/ac3py/data` が Windows では `<T>\ac3py\data`。→ `_canon_tails`（鍵が見つからないときだけ）。
    2. 入れ子の JSON の中の置き場（`\` が 2 重・4 重）が `<T>` に直らない。→ `tok` が 4 重の形も直す。
    3. 頼みに入る環境の変数: Windows は `COMPUTERNAME`・`USERNAME` を持つ（試験が決めた物でなく、PC のもの）。→ `golden.inherited_env`（この PC がもともと持つ値と同じなら頼みに入れない。Linux では何もしない）。
    4. ファイルの並び（`fs_state`・`gold_fs`・`_others`）: Windows の `Path` は大小文字を区別せず、`config` が `DataRelay.exe` より前になり、Linux の `DataRelay.exe`、`config` の順と違った。→ 部品（`parts`）で、大小文字を区別して並べる。
    5. ファイルの中身の控え: Windows の `write_text` が改行を `\r\n` にする、中の置き場の区切りが違う。→ Linux 以外では、そのままの控えのほかに、区切りをそろえた控え・さらに改行をそろえた控えを持ち（`_Sha`）、鍵が見つからないときだけ、そろえた形でも引く。
    6. `test_rust_config` の入力に、PC の `Path.home()` が入る（Linux の写しは `/root`）。→ 写しの道で Linux 以外なら `/root`。
  - **残りの確かめ**: 上の直しで鍵が合うかは、手元（Linux）では Windows の頼みを再現できないため、**3 回目の CI で確かめる**。鍵が見つからない頼みは、引き続き `KEYDBG` で出る。

- **並走 3 回目の結果（PR #255 の 5a8618b。Windows）と、その分類**
  - ③ 生の Python の道（写しのある 452 件）: **全部通った**（skip 19）。
  - ① 差の収集: 450 件中、失敗 28・エラー 1。② 既定: 1208 件中、失敗 44・エラー 1（1 回目は 161・2、2 回目は 92・9）。
| 種類 | 件数 | 実測 | 分類 | 直し |
|---|---|---|---|---|
| (a) 鍵が見つからない: `rne_key` 系 | 約 30（rnemaster・splittrial・runsplit・axisblock・rnelayout・navidiag・variantspreview） | 試験の SQL の見本が `os.path.normcase`（Windows は小文字）を通して作られ、`fresh.RNE` が `fresh.rne` になる | **試験の作りが OS で値を変える**。Linux の鍵に合わせる読み替えは推測が多い | 該当 7 ファイルは Windows で生の Python（`OS_BOUND`）。生の道は 3 回目に全部通っている |
| (a') 鍵が見つからない: `test_rust_paths`・`test_rust_splitrun` | 4 | 頼みに、Linux の字のままの `<PC>\x`（試験が書いた字）がある。`_canon_tails` が `<PC>` も記号と見て `\` を `/` に変え、**Linux の字を壊していた** | 直し方の誤り | `_canon_tails` が直す記号を `<T>`・`<R>`・`<P>`・`<V>` 系に限った |
| (b) `DiagWorker`（whole）・`test_rust_validate`（DLL 候補の並び）・`test_rust_releasestatus` の 3（`C:\dl\x.zip` の名前取り）・`test_rust_config.test_functions`（Rust が OS の Python の strftime・basename をまねる） | 約 12 試験 | 写しが Linux の振る舞いを写している。Windows の答えが正しく違う | OS で答えが変わる | その試験だけ Windows で生の Python（`OS_BOUND` を試験名の単位に） |
| (c) `%USERPROFILE%` の略（`test_rust_exit.test_dir_save`・`test_rust_releasedir.test_dry`） | 2 | Rust は Windows でプロファイルの下の道を `%USERPROFILE%\…` と略す。写しは `C:/Users/<名>/…` | この PC の名前を含む文言 | `golden_cmp` の動的な規則（両側を `<USERPROFILE>` に） |
| (d) 名乗りのホスト名（`test_rust_releaseset` の 2） | 2 | `tester@<この PC>` と写しの `tester@vm` | 同上 | 動的な規則（`@` のあとのホスト名を `<host>` に。別の名前は別物のまま） |
| (e) `test_rust_releasewatch` の `<top>` の隠し | 1 | 隠しが `\` の形だけで、`/` の形が残る | 試験の隠し方の不足 | `as_posix()` の形も隠す |
| (f) `test_rust_parity.test_same_answers` | 1（16 件） | 辞書の比べが `==` で、assertEqual を通らず許しが掛からない。パスは `/` と `\` の 2 通り | 比べ方の取りこぼし | `golden_cmp.loose_equal`（写しを使うときだけ許し付き） |
  - **収束の判断**: 鍵が見つからない件数は 91 → 28 → 7 ファイル（3 回目の直しで 0 の見込み）まで減ったが、直しを CI で確かめるまでは収束と言えない。**診断（`ECHO`・`KEYDEBUG`・差の収集）は 4 回目の確認まで残す**。

- **並走 4 回目の結果（PR #255 の 2b17b95。Windows）と、その分類**
  - 既定: 1209 件中、失敗 9・エラー 1（3 回目は 44・1）。生の Python の道: 453 件すべて通過。差の収集: 451 件中、失敗 5・エラー 1。
| 種類 | 件数 | 実測 | 分類 | 直し |
|---|---|---|---|---|
| 鍵なし `test_rust_splitrun`（3） | 3 | 頼みは Linux の物と完全に同じ（鍵の部品の突き合わせで確認）になるのに、控えの選び方が悪かった。Python が書く CSV は Linux でも `\r\n`、`write_text` の shim だけが Windows で `\r\n` になる。全部を LF にそろえる控えだと、CSV の控えが Linux と合わなくなる | **写しの不備ではなく、鍵の探し方の不足** | 改行の控えを葉（ファイル）ごとに選び直す（`_alt_leaves`）。手元で Windows の書き方（`write_text` が `\r\n`）をまねて、鍵が合うことを確認 |
| 鍵なし `test_rust_paths` | 1 | 置いたファイルの控えが、Windows の `\r\n`・`<T>` のあとの `\\` 区切りで変わる。並びも `Path` の大小文字無視 | 同上 | `fixture_files` を `golden.text_sha`（区切り・改行をそろえた控え）と部品順の並びに |
| `test_golden_materials` の 2 | 2 | `navidiag` を `OS_BOUND` にしたため、写しそのものを読む点検が生の Python へ回った | 点検の作りの不備 | `answer(..., force=True)` で `OS_BOUND` を無視 |
| `test_rust_exit.test_dir_save` | 1 | `shortcut.available` が Windows の Rust は True、写しは False | **OS で答えが変わる** | その試験だけ生の Python（`OS_BOUND`） |
| `test_rust_releasedir.test_dry` | 1 | 無いフォルダー `a` を `a\..` で経由する道を Windows は解けず `reachable` が False | **OS の道の解き方** | その試験だけ生の Python |
| `test_rust_releaseset.test_set` | 1 | `[WinError 2] The system cannot find…` と `[Errno 2] No such file or directory` | OS の文言（実測） | `OS_TEXT_RULES` に `winerror2` を足す（単体試験つき） |
| `test_rust_parity.test_same_answers` | 1 | 「パス（絶対→相対）」が Rust は 400（写しは 200）。作業フォルダーが D:、一時フォルダーが C: で、別ドライブへは相対の道を作れない | **CI の置き場の並びによる OS の差** | 写しの道ではこの 1 件を飛ばす（生の Python との並走が確かめる） |
  - **収束の判断**: 残りは OS 依存の 3 試験と鍵の探し方の不足だけに絞れたが、直しは Windows でしか確かめられないため、診断はもう 1 回残す。

- **並走 5 回目の結果（PR #255 の baf2abb。Windows）と、診断の取り外し**
  - 既定: 1209 件中、エラー 1（`test_rust_paths` の setUpClass の鍵なし）だけ。生の Python の道は 453 件すべて通過。4 回目は失敗 9・エラー 1。
  - 原因: `install.json` の `\u4f5c`（JSON の文字の逃がし）の `\` を、`<T>` のあとの区切りと見て `/` に直していた（Linux の控えと合わない）。→ `paths` の控えは、逃がしの `\` を直さない専用の形に。
  - 失敗は残りこの 1 件の鍵の探し方だけで、本物の食い違いと OS 差の吸収漏れは無くなったので、**診断（`DATARELAY_GOLDEN_ECHO`・`KEYDEBUG`・差の収集・要約・アーティファクト）を外し**、並走は「既定（写し）」と「生の Python（写しのある試験だけ。Python を外すまでの安全網）」の 2 本にした。

- **並走 6 回目の結果（PR #255 の 2e38931。Windows）**
  - 生の Python の道は 452 件すべて通過。既定は 1214 件中、失敗 1（`test_rust_paths.test_same_answers`。638 件中 473 件が割れて見えた）。
  - 473 件のうち 468 件は、**区切り（`/` と `\`）と頼みの `==` 比べだけの差**（この試験の比べは assertEqual を通らず、許しが掛かっていなかった）。→ `golden_cmp.loose_equal`。
  - 残り 5 件は、Python の `os.path` が OS で振る舞いを変える呼び出し（Rust は動いている OS の Python をまねる）。写しは Linux の posixpath の答え。**本物の食い違いではない根拠**: 同じ呼び出しを、生の Python（Windows の ntpath）と Rust で突き合わせた並走の道が 452 件すべて通っている。
    | 呼び出し | 写し（Linux） | Rust（Windows） | 原因 |
    |---|---|---|---|
    | `release_root('C:\s\versions\2.0.0')` | 変わらず | `C:\s` | `\` を区切りと見るか（posixpath は見ない） |
    | `update_dir`（`%DR_A%\versions`） | `…\versions` を残す | `…\envA` | 同上 |
    | `expand('%%x')` | `%%x` | `%x` | ntpath は `%%` を `%` にする |
    | `expand('~')` | 試験が決めた homedir | 実際のプロファイル | Windows の試験の環境では HOME を差し替えない作り |
    | `data_root`（`~` を含む `localbom`） | 同上 | 同上 | 同上 |
  - 直し: 比べを `loose_equal` にし、この 5 件だけ、写しの道の Windows では飛ばす（`os_dependent`）。Python を外したあとの安全網は、(1) 写しの道の残り 633 件、(2) この 5 件は Rust 自身の単体試験（`cargo test`）と Windows の自己診断。生の Python の道は、Python を外すと同時になくなる。外す前に、この 5 件に当たる Rust の単体試験が Windows で走っていることを確かめる（要確認）。

- **並走 7 回目の結果（PR #255 の d200df5。Windows）と、飛ばし方の変更**
  - 生の Python の道は 452 件すべて通過。既定は 1216 件中、失敗 1（`test_rust_paths.test_same_answers`）。638 件中 3 件が割れた: `expand("~/x")`・`expand("~x")`・`py_path("//a/b")`（UNC）。いずれも Python の `os.path`・`Path` が OS で答えを変える例で、Rust は動いている OS の Python（ntpath）をまねる。
  - 5・6 回目と値を足していく直し方はモグラ叩きになるので、**関数単位の分類**に変えた（`OS_NATIVE_FNS`: `expand`・`py_path`・`resolve`・`release_root`・`update_dir`・`data_root`・`users_root`・`user_dir`）。写しの道の Windows では、この関数の呼び出しをまとめて飛ばす。
  - 洗い出し: 手元で `os.path=ntpath`・`os.sep='\\'` にして同じ 638 件を流し、答えが変わる関数を調べた（expand の `%%`・`~`、data_root の `~` が変わる。`resolve_path`・`locate`・`resolve_in` は区切りの出力が変わるだけで、試験は区切りを許す）。実測の Windows CI で、分類の外の関数に、区切り以外の差は 1 件も出ていない。
  - **安全網**: 飛ばした呼び出しは、Windows では「生の Python の道」が同じ呼び出しを Python（ntpath）と Rust で突き合わせる（試験のコードにも書いた）。Python を外すときは、この分類の関数ごとに、Windows の期待値を固定した Rust の単体試験が要る。
  - **Windows でしか確かめられない**: `Path` の Windows 側の意味・UNC は、手元（Linux）では ntpath をまねても再現できない。

### 11.12 9i: 実ファイル・偽の DLL・手元のテキストの実行・持ち出しの JSON を写しにする（2.222.0）

9h までに写しへ置き換えた物の残り（11.1 の仕分けで「材料づくりに Python が要る」「実ファイルの時刻が要る」「Python の部品を偽の DLL へつなぐ」とした物）のうち、**7 本**を置き換えた。残りは下の「残り」。

- **置き換えた 7 本と、Python の答えの取り方**
  | 試験 | 置き換えた Python 側 | 写しの置き場・鍵 |
  |---|---|---|
  | `test_rust_defaults`〈`test_offer_diff_buckets`〉・`defaultsapply`・`defaultstick`（3 本。`defaultswrite` は `defaults` の `test_offer_diff_buckets` を継ぐので、同じ写しを持つ） | `local_export`（手元の持ち出し JSON。`/api/bundle/export` を Python で流す） | `expected/<試験ファイル名>.json.gz` の `export`。鍵は設定（cfg）と追加の SQL。`DATARELAY_FIXED_NOW`・`tests/fixednow` の時計は写し取るときの Python に渡す |
  | `test_rust_mpreview` | 画面の下読み（`/api/m-query/preview`）の Python の答え | `gold_py=True` の道（9f の `materials.gold_py`）。読ませるブック・CSV を置き場の外の `mpr_books` に置き、`gold_dirs` で鍵に入れる |
  | `test_rust_mfiles` | 実ファイルの木を読む M の式（`Folder.Files`・`File.Contents`・`Csv.Document` など）の Python の答え | `golden_m/test_rust_mfiles.json.gz`。`meval` の `both` に `gold_roots`（作った木。鍵に木の控え `golden.tree_state` を入れる）を足した |
  | `test_rust_navi` | `NavigatorApi` を偽の DLL へつないで流す Python（操作の並び 1 件ごとの結果・呼び出しの記録・保存したファイル）、`_decode_out`・`pick_time_point`・`ERROR_HINTS` | `expected/test_rust_navi.json.gz`。鍵は操作の並び（置き場は `<T>`） |
  | `test_rust_localrun` | 手元のテキストから作る対象の Python のワーカー（`lib/api_worker.py` の `local`）の答え・公開先と控えの中身 | `expected/test_rust_localrun.json.gz`。鍵は payload・材料（読取マスタ・結合・クエリ）・置いた入力の木と、動かす前の置き場の木〈更新時刻は入れない〉。比べる形は試験が `<T>`・`<B>` に直してあるので `restore=False`。試験が見る結果の辞書も、秒・時刻の値は写しに残さない（取り直しで同じバイトになる） |
- **道具の追加（`tests/golden.py`）**
  1. `calm_now(v, now, minutes=60)`: 試験が作ったファイルの時刻（作成〈ctime〉・最終アクセス・読んだ時刻）は決められず流すたびに変わる。答えの中の「いま」の前後 60 分以内の日時の字（`2026/12/19 23:34:05`・`2026-12-19T23:34:05`）を `<今>` に直す。決めた時計（`FIXED_NOW`）や試験が決めた古い日付は窓の外なので残る（残る側を試験で固定した）。時は 1 桁もある（M の日時の字は `2026/12/20 0:10:02`。0 時台に流して初めて見つかり、直した）。写すとき（Python の答え）と比べるとき（Rust の答え・写し）の両方に同じ関数を掛ける。
  2. `tree_state(root, mtime, skip)`: 試験が作った入力の木（名前・種類・大きさ・更新時刻〈任意〉・中身の控え・リンク先）の控え。鍵に入れる。作った時刻は入れない。中身の控えは 9f の `text_sha`・`bytes_sha` なので、Windows の改行・区切りの差を既存の道（`_Sha` の別の控え）で吸収する。
  3. `OS_BOUND['test_rust_mfiles']=None`: ファイルの属性・リンク・作成時刻・時差は OS ごとの意味なので、Windows は写しを使わず生の Python と比べる（Linux の写しを Windows に当てない）。値の列挙はしない。
- **守る観点（置き換えても落とさないもの）**
  - defaults 系: 手元の持ち出し（対象・予定・読取マスタ・結合・クエリ）から作る既定の仕分け〔手元と同じ・違う・既定だけ・手元だけ〕と、当て方（上書き・追加・保つ）、巡回（手元が空・開き直す前の選択・違いが無い）。持ち出しの中身は、写し取った Python の答えそのもの（Rust の持ち出しとは突き合わせていない。Rust の持ち出しとの一致は `test_rust_export` の受け持ち）。
  - mpreview: 式の種類・列の型・200 行の切り詰め・複数クエリ・書き方の誤り・足りない名前・ファイルとブックを読む式・取り出した表の見本。**かかった時間は 0 に、作ったファイルの時刻は `<今>` に**そろえてから比べる。
  - mfiles: 一覧の列・並び（大文字小文字を無視した名前順・下のフォルダーは深さ優先）・拡張子・属性・更新日時（時差の違う 6 つの TZ と夏時間の境目）・リンク・隠しファイル・中身を読む関数・誤り・Unsupported の見分け。**最終アクセス時刻**は、読むたびに動くので、試験の最初に「いま」にして 1 回読んで落ち着かせ、比べるときは `<今>` にそろえる（未来の更新時刻のファイルだけは、読むたびに最終アクセス時刻が「いま」に動く）。
  - navi: Python の `NavigatorApi` が、偽の DLL へ出す呼び出しの順序・引数、結果・失敗の文（rc・名前・サーバーのメッセージ）、保存したファイルの中身、出力文字列の読み方〔ポインタ・バッファ・書かない・名前として通らない 1,600 件〕、時間型の管理ポイントの選び方〔1,500 件〕、エラーの手がかり。偽の DLL（`desktop/fakenavi`）の動きを変えたら、写しの取り直しが要る（Python の答えが偽の DLL の答えに依るため）。
  - localrun: 結果の辞書（秒・時刻を除く）・実行の記録・公開先と控えの中身・保留・同時出力・結合・クエリ・後処理・失敗の文。
- **Python を起こす所の絞り込み**: 上の 7 本で、写しが使えるとき（既定）は Python を起こさない。`navi`・`localrun` は Python の部品（`navigator_api`・`app`）を読み込む所をモジュールの先頭から `live` の中へ移した（`tests/test_golden_expected.py` が見張る）。
- **見張りの追加**: 7 本の写し（`expected` 5・`golden_m` 1・`materials` 1）の存在・形・環境の文字が残っていないこと・日付の控え（`dates.json`）・大きさの上限（既存の見張り）。`calm_now`・`tree_state` の単体試験。`local_export` が `golden.answer` を通ること。`navi`・`localrun` が先頭で Python の部品を読み込まないこと。
- **今日をずらして流した確認**: 写しの道の 7 本を、今日を 2026-12-18・2027-01-01・2028-02-29・2031-05-05 にずらして（`tests/tools/fakedate`）流し、全部通った。取り直しは 2 回続けてバイトが同じ。
- **大きさ**: 写しは全部で約 2.7〜2.8 MB（上限 5 MB）。最大の 1 本は `expected/test_rust_mpreview`（約 25 KB）。

- **残り（次の PR）と、手を付けなかった理由**
  - `test_rust_jobrun`・`test_rust_postrun`（後処理は `jobrun` の `run_one` を借りる）: 偽の DLL へ Python の `app._process_api_job_once` をつないで流し、実行ごとの結果・公開先と控えの木・進み具合の板・偽の DLL の呼び出しの記録を比べる。`run_one` 1 つに写しを付ければ済むが、(a) `pre` が Python で設定の写しを作る（分割の裏付け `seed_split`。Rust 側にも置く材料なので、材料の道具 `materials` に載せる）、(b) `test_backup_settings` が更新時刻を「いまから N 日前」にする（鍵に更新時刻を入れない `tree_state(mtime=False)` で足りるが、残す世代の数えが実時計に依らないことの確認が要る）、(c) `postrun` の `peek`（Python が公開したファイルの中身を直に読む）は、写しに公開したファイルのバイト列も入れる、が要る。
  - `test_rust_mxlsx`: openpyxl・xlsxwriter・LibreOffice が作ったブックを読ませる試験が混ざる。これらのブックは `docProps` の作成時刻や、ライブラリの版で中身が変わるので、鍵に中身の控えを入れると、版が変わるたびに写しが引けなくなる。直し方は、作ったブックを固定のファイル（`tests/parity/books/`。1 つ数 KB）として置き、Python の答えをその固定のファイルで写し取る形にする（ライブラリは作り直しのときだけ要る）。手で XML を組む `raw_book` の物と乱数で作る物は、今の `tree_state` の鍵でそのまま写せる。
  - `test_sidecar_parity`: Python の `sidecar.py`（標準入出力の枠）と Flask の直の答えを突き合わせる試験で、Rust の答えを使わない（A も B も Python）。写しにしても守る相手が Python だけになるので、**Rust 側の単体試験へ書き直す**（利用者に確認済みの方針）。守っていた観点は次の 11 件。書き直すときは、各観点が Rust のどの試験で守られるかを表にする（下の「書き直しの宿題」）。
    1. 窓口が起動して `ready`（bits・所要時間）を知らせる
    2. URL 表の全ルートを 1 回ずつ呼ぶ（書き忘れたルートがあれば不合格）
    3. 直の呼び出しと枠の呼び出しで、状態・種類・中身が同じ（その時刻・置き場でしか決まらない値だけ揃える）
    4. 意味のある問い合わせ: 日本語の本文・問い合わせ文字列・約 1 MB の本文・ZIP と XLSX の書き出し・multipart で日本語のファイル名・書いて読み戻す
    5. 同時に 40 本流しても取り違えない
    6. 入力を閉じたら窓口が自分で終わる（終了コード 0）
    7. 書き出しの保存名の比べ方（時刻は揃え、名前の違いは見逃さない）と、ログの揃え方（pid・所要時間）
    8. 壊れた枠（JSON でない行）を受けても止まらず、`bad-frame` を知らせて次に答える
    9. 窓口の子プロセスが標準出力へ大量に書いても枠が壊れない
    10. 起動・常駐の理由・後始末（`APP_START mode=desktop`・`APP_EXIT_PREPARE`・`heartbeat-watchdog` が出ない）
    11. ほかの形が動かしていれば `busy`（終了コード 2）
    - **書き直しの宿題（次の PR で調べる）**: Rust 側の窓口（`desktop/src` の枠の読み書き・`desktop/core` の `routes.rs` の URL 表・`answer` の入り口）が、観点 1・2・3（Rust の答え口が全ルートに答える）・6・8・9・10・11 のどれを、いまどの試験・自己診断で守っているかを洗い出し、守られていない観点を Rust の単体試験で足す。観点 4・5・7 は、Python 固有の比べ方の物（7）を除き、Rust の `answer` 口へ流す形で足す。
- **確かめていないこと**
  - Windows の結果（CI 待ち）。Windows の目で見直した所: `mpreview`・`navi`・`localrun` の鍵は、`golden.answer` の既存の道（`<T>` の後ろの区切りを `/` にそろえた鍵・改行の別の控え）で Linux の写しを引く。`navi` の呼び出しの記録・結果の中の置き場は、`/` 区切りで戻る置き場の形（`untok`）も `<D>` に直す。`mfiles` は Windows では生の Python と比べる（`OS_BOUND`）。ntpath をまねた入力で、鍵が Linux の写しと同じになることは確かめた（`<T>\py\x` → `<T>/py/x`）が、Windows の `Path`・UNC・短い名前（`RUNNER~1`）は手元で再現できない。
  - 写しの中の `<今>` の窓（60 分）は、Windows の NTFS の最終アクセス時刻（更新が遅れる）が窓を超える場合を確かめていない。


### 11.13 9j: 対象 1 件の実行・後処理を写しにする、窓口の枠の単体試験を足す（2.223.0）

**置き換えた試験（2 ファイル・33 本）**

| 試験 | 本数 | 置き換えた Python 側 | 写し |
|---|---|---|---|
| `jobrun` | 20（うち 3 本は下記の理由で生の Python のまま） | 本物の `app.process_api_parallel_job` を、偽の DLL へつないで流した答え | `expected/test_rust_jobrun.json.gz`（43 件） |
| `postrun` | 13 | 同じ道具 `run_one` を借りる（`gold_mod` で自分の名前の写しを引く） | `expected/test_rust_postrun.json.gz`（21 件） |

- **頼みの鍵**に入れた物: 対象・設定（パスは `<T>`）・読ませる RNE の中身の控え（`bytes_sha`）・保存 CSV の控え・流す回数・前もて（`pre`）を置いたあとの置き場の木・偽の DLL の元（`desktop/fakenavi` の `.rs`・`.toml` の控え。DLL そのものは OS ごとに別の物なので元で見る）・流す台本（`PY_RUNNER`・`SHIM`）。
- **写した形**: 結果（秒・場所を除いた形）・公開先と控えのファイル（SQLite3・XLSX は中身）・進み具合の板の最後・偽の DLL の呼び出しの記録・読める形（CSV・TXT）のファイルの中身。パスは自分で `<B>`・`<T>` に直してから写す（`restore=False`）。
- **道具**: `golden.tree_state(mtime='age')`（更新時刻を「いまから何日前」で控える。バックアップの世代・日数の試験が、流す日が変わっても同じ鍵になる）。
- **観点（落としていないもの）**: 形式（CSV・TXT・SQLite3・XLSX）・期間指定・前回と同じなら更新しない・保留の適用・控えの設定（有無・世代・日数・方式）・RNE が無い・形式の食い違い・同時出力・値ごと（まとめて・並列・すべて・行の軸）・後処理（手順・M の式・0 件・誤りのセル）と、それぞれの結果の 1 行・進み具合の板・偽の DLL への問い合わせの順序と引数。`test_pinned_contents`（期待する中身の固定）は、Python の公開ファイルの中身を写しから置き直して `peek` で読む。
- **OS で答えが変わる 1 本**: `test_extra_formats_failure`（公開先をフォルダーにして断つ。Linux は「失敗」、Windows は「更新保留」）は `os_native=True`。Linux 以外では写しを使わず、生の Python と比べる（`localrun` と同じ方式。値の列挙はしない）。
- **生の Python のまま残した 3 本**: `test_split_run`・`test_split_fallback`・`test_split_goes_to_python_unless_chosen`。分割の裏付け（列定義の控えと割り当て）を、Python（`app.save_column_cache`・`navi_split.save_split_plan`）が設定の写しへ書いて作る。Rust 側の入力も Python が作る物なので、写しにするには材料（設定の写し）を固定ファイルで置く段が先に要る（9f の `materials` の道へ、この SEED の結果を載せる）。

**Windows の差を先に減らした点検（既知の種類を当てた）**
- パスの区切り・大文字小文字: `tok` が使う置き場の形に 2・4・8・16 重の `\` を持つ（9i）。写しの中の結果の `<B>\out\out.csv` と `<B>/out/out.csv` は、`golden_cmp` の「パス」の許しで通る（`assertEqual` を通る比べ方だけ。この 2 ファイルの比べは全部 `assertEqual`）。
- 入れ子 JSON の `\`: 頼みの中の文字列は 1 重の辞書の値だけで、入れ子の本文は持たない（`localrun`・`mpreview` の件と違う）。
- 道の長さに依る位置: 結果に文字の位置・長さが出る物は無い（`spans` は `mpreview` だけ）。
- 改行: 前もての書き込みは改行を含まない。保存 CSV・RNE は `bytes_sha`。写しの CSV の中身は `\r\n` のバイトのまま置き直す（Windows でも `write_bytes`）。偽の DLL の元の `.rs` は `text_sha`（CRLF の別の控えを持つ）。
- OS の文言: Rust と Python の OS の失敗の文は「あるか」だけ比べる（元の試験のまま）。
- `os.path` の OS 別の動き: 結果の中のパスは `<B>`・`<T>` に直し、区切りの差は上の許しで通る。
- `loose_equal`: 自前の `==` 比べは無い（全部 `assertEqual`）。
- 手元の確認: 今日を 2027-03-01・2028-02-29・2031-05-05 にずらして 33 本が通る。一時フォルダーを長い道（約 120 字）にしても通る。写しを 2 回取り直して同じバイト。生の Python の道（`DATARELAY_GOLDEN_USE=live`）も通る。Windows の `Path`・UNC・短い名前は手元では再現できない。

**`sidecar_parity` の観点と、いま守っている試験の対応表**（Python の窓口 `sidecar.py` は、Python を外すと対象ごと無くなる。Rust の親側〈`desktop/src/sidecar.rs`・`frame.rs`〉と中身〈`desktop/core`〉が持つ分を調べた）

| 観点 | いま守っている物 | 状態 |
|---|---|---|
| 1 起動して `ready` を知らせる | `sidecar.rs` の `spawn` が最初の枠の `ready` を待つ。試験は Python を起こす物しか無い（`without_python_…` は起こさない側） | **段 8 で一緒に消える**: 窓口を起こす `spawn` は退避口（`DATARELAY_RUNNER=python`）の一部で、同じ文書の「`desktop/src/sidecar.rs` … 退避口ごと消す」の行のとおり退避口ごと消す。Python の窓口が無ければ `ready` を待つ相手も無い（9k で試験は足さない） |
| 2 URL 表の全ルート | `tests/test_route_plan.py`（全ルートに行き先・Rust の表との一致）・`tests/test_rust_core_only.py`・自己診断 | 守られている（Python の URL 表を使う部分は Python を外すと Rust の表だけになる） |
| 3 直と枠で答えが同じ | Rust 側は `tests/test_rust_serve.py`（窓の道と中身の道の答え）・各ルートの写しの突き合わせ（9b〜9j） | 守られている（Python 同士の比べは無くなる） |
| 4 日本語・約 1 MB・ZIP/XLSX・multipart・書いて読み戻す | **9j で足した** `frame.rs` の `large_and_binary_bodies_round_trip_unchanged`・`round_trip_with_binary_and_japanese`。書き出しの中身は `test_rust_export` など | 枠の層は守られた。ルートごとの書き出しは各ルートの試験 |
| 5 同時に 40 本 | **9j で足した** `forty_interleaved_frames_keep_their_ids_and_bodies`（枠の層）。`sidecar.rs` の待ち表（id で答えを引く）の並行の試験は無い | 枠の層は守られた。`sidecar.rs` の待ち表は退避口の一部なので**段 8 で一緒に消える**（試験は足さない） |
| 6 入力を閉じたら終わる（終了コード 0） | 自己診断の `close` 型（窓を閉じて後始末が済むこと） | 窓の側は守られている。Python の窓口の終わり方は対象が無くなる |
| 7 書き出しの保存名・ログの揃え方 | 試験の補助だけの観点（比べ方）。Python 同士の比べを外すと不要 | 対象が無くなる |
| 8 壊れた枠でも止まらず `bad-frame` を知らせる | **9j で足した** `a_non_json_header_is_an_error_not_a_panic`（読み手は誤りを返し、次の枠は読める）。**ただし `sidecar.rs` の `read_loop` は誤りで読みを終える**（Python の窓口のように次へ進まない） | 枠の層は守られた。親の `read_loop` が誤りで読みを終える動きは、窓口（`sidecar.rs`・`frame.rs`）ごと**段 8 で消える**ので、**変えない**（Python を外したあとに残らない動き） |
| 9 子プロセスが標準出力へ大量に書いても枠が壊れない | **9j で足した** `frames_survive_one_byte_reads_and_header_lookalikes`（細切れ入力・本文中のヘッダーに見える行）。子の標準出力を枠から離す部分は Python の窓口の作り | 枠の層は守られた。Python の窓口の作りは対象が無くなる |
| 10 起動の理由・後始末のログ | `desktop/selftest_runner.py` の `APP_EXIT_PREPARE source=desktop-close`・`CLEANUP done still_running=false`（Python 無し） | 守られている |
| 11 他の形が動いていれば `busy`（終了コード 2） | `desktop/src/router.rs` の `each_kind_goes_to_its_place`・`main.rs` の `busy` の返し。`sidecar.rs` の `SpawnError` の分類の単体試験は無い | `SpawnError` の `busy` の分類（`sidecar.rs`）は退避口ごと**段 8 で一緒に消える**。残る側（`router.rs` の種類の振り分け・`main.rs` の `busy` の返し）は既存の試験が守る |

**残り（次の PR）**
- `mxlsx`: openpyxl・xlsxwriter・自前の zip が作るブックのバイトが、zip の各要素の時刻（`time.localtime()`）と `docProps` の作成時刻で流すたびに変わり、`tree_state` の鍵が安定しない。ブックを決まった時刻・決まった作成日時で組む書き手（または固定ファイルに置く）にしてから写す。zip の構造そのものを見る試験（`test_zip_variants` など）は、バイトの控えを残す必要がある。
- `jobrun` の分割 3 本: 上の材料の固定が先。
- `sidecar_parity`: 9k で表の「未」を整理した（上の表。退避口ごと消えるので試験は足さない）。

**確かめていないこと**
- Windows の結果（CI 待ち）。

### 11.14 9k: mxlsx を写しに置き換える・OS で外している物の守り・段 8 を妨げる物（2.224.0）

**置き換えた物**
- `mxlsx`（23 本。1 本は LibreOffice を起こすので、写しの道では飛ばし、生の Python の道で流す）: `golden_m/test_rust_mxlsx.json.gz`（約 0.66 MB）。鍵が流すたびに変わる原因は 2 つだった。(1) ブックのバイトに「いま」が入る（zip の要素の時刻・`docProps` の作成日時）。→ 鍵は `golden.tree_state(zipmode=True)`（要素の名前・圧縮の種類・フラグ・extra・中身の SHA-256。時刻と `docProps` は入れない）で取る。(2) 式の文字に入るブックの base64（`test_in_memory_and_errors`）が、要素の時刻と zlib の圧縮で変わる。→ 自前の組み立て（`raw_book`）は要素の時刻を決めた値にして書く（`FZ`）。式に入れる 1 冊は圧縮しない（`ZIP_STORED`。zlib の版・OS で変わらない）。ほかに、試験ごとの置き場・ブックの番号（`b1.xlsx` …）を試験ごとにそろえた（流す順や、飛ばされた試験で名前が変わらない）。写しは 2 回取り直して同じバイト。生の Python の道・今日をずらした道・長い一時フォルダーでも通る。
- 写しの上限: M 言語の置き場の合計を 1 MB から 2 MB へ（mxlsx が入って約 1.3 MB。全体は約 3.5 MB で、上限 5 MB の内）。
- `xlsxwriter` が無い PC では `test_realistic_books` は飛ぶ（CI の `config/requirements.txt` にも無い）。この PC では入れて写しを取った（Windows で xlsxwriter が入っていて版が違うと、写しの鍵が合わず落ちる）。
- Windows の CI で 21 件が「写しが無い」で落ちた（写しは Linux で録り、鍵は同じはずだった）。鍵に OS で変わる物が 4 つ混ざっていた: ①式の中のブックの場所の区切り（`\` と `/`。鍵を作るときだけそろえる `golden.key_sources`）、②openpyxl が Windows でセルの中の改行を CRLF で書くこと（鍵を作るときだけ LF にそろえる `golden._xml_eol`）、③zipfile が書く「書いた OS」の印（`create_system`。Windows だけ 0。`FZ` で 3 に決める）、④大小文字だけが違う 2 つのファイル名（Windows では同じ 1 つになる）。
  - 1 回目の直しは ③ だけを手元で再現して push し、①は「式を `/` で書く」という誤った直し方だった（Windows の Rust は `/` の混ざる場所には Unsupported を返すので、17 件が落ちたまま）。2 回目は、4 つの条件をまとめて Linux でまね、CI で落ちた 21 件と同じ物が落ちることを確かめてから直した。
  - 残る宿題: Windows で `File.Contents("C:/…")` のように `/` で書いた場所は、Rust は答えず Python に任せている（`desktop/core/src/mlang/files.rs` の `clean`）。Python を外す前に答えられるようにする。

**今回の PR に入れなかった物と理由**
- 分割の裏付けを使う `jobrun` の 3 本: 裏付け（`rne_columns`・`split_plans`・`rne_timing`）の行に、RNE の道が 2 か所入る（鍵の列は `os.path.normcase(normpath(…))`、道の列は与えた形）。Linux の写しは `/` 区切りの小文字でない形で、Windows の Python は別の形（小文字・`\`）で書き、Rust もその形で引く。Windows の形を計算する根拠（Windows での実測）が手元に無く、推測で変換して置くと、Rust が裏付けを見つけられず「分割しない」道へ落ちて、試験の意味が変わる。→ **Windows の CI で Python が書いた設定の写しを取って（`DATARELAY_GOLDEN=record` を Windows で流す）、Windows 用の材料として持つ**段が先に要る。

**OS で写しの道から外している物の一覧と、Python を外したあとの守り**

| 外している物 | 外す理由 | Python を外したあとに守る物 | 状態 |
|---|---|---|---|
| `OS_BOUND` `test_rust_diagworker`（全部） | DLL の bit 数の読み方が OS で違う | `diagworker.rs` の試験 1 本（`cfg(windows)` つき）・`naviscan::pe_bits` | 部分 |
| `OS_BOUND` `test_rust_validate`（7 本） | DLL 候補の並び（Windows は x64 が先） | `naviscan.rs` の試験 3 本（道の書き方・ドライブ・verbatim）。`candidate_dlls` の並びの試験は無い | **守りなし**（候補の並び） |
| `OS_BOUND` `test_rust_releasestatus`（3 本） | `C:\dl\x.zip` の名前取り・置き場の見つけ方 | `releasestatus.rs` の `source_name_is_the_last_path_part`（`cfg!(windows)` で両方の期待値を持つ） | 名前取りは守られた。置き場の見つけ方は部分 |
| `OS_BOUND` `test_rust_config.test_functions` | Rust が、その OS の Python の `strftime`・`basename` をまねる | `config.rs` の試験は別の関数の物だけ | **守りなし**（`strftime`・`basename` の OS 別） |
| `OS_BOUND` `test_rust_mfiles`（全部） | ファイルの属性・リンク・作成時刻・時差 | `mlang/files.rs` の試験 5 本（`cfg(windows)` 7 か所） | 部分 |
| `OS_BOUND` `test_rust_exit.test_dir_save` | 配る入口のショートカットを作れるか | `shortcut.rs` の試験 2 本（`cfg(windows)` 5 か所） | 部分 |
| `OS_BOUND` `test_rust_releasedir.test_dry` | `a\..` のように無いフォルダーを経由する道を Windows は解けない | `release.rs` に試験なし | **守りなし** |
| `OS_BOUND` rne_key 系 7 ファイル（rnemaster・splittrial・runsplit・axisblock・rnelayout・navidiag・variantspreview） | 試験の SQL の見本が `normcase`（Windows は小文字）を通して作られ、鍵が OS で変わる | `runs::rne_key` に試験なし。**9k で `naviscan::norm_key` の Windows の表を足した**（`normcase(normpath)` 4 件。ntpath の答え） | 部分（`rne_key` の `resolve` 込みは守りなし） |
| `OS_NATIVE_FNS` `expand` | `%%`・`~`・`~name`・`$` の読み方が OS で違う | **9k で足した** `paths.rs` の `expand_user_nt_like_ntpath`・`expand_vars_nt_like_ntpath`（ntpath の答え。OS によらず走る） | **守られた**（`expand` の Windows の部品。`expand` 本体の `%NAME%` 先読みの順は既存の写し） |
| `OS_NATIVE_FNS` `py_path` | Path の文字が OS で違う | **9k で足した** `py_path_nt_like_purewindowspath`（PureWindowsPath の答え 29 件）。写し（`py_path_nt`）にも同じ呼び出しが入っている | **守られた** |
| `OS_NATIVE_FNS` `resolve`・`release_root`・`update_dir`・`data_root`・`users_root`・`user_dir` | 実在するフォルダー・ホームの引き方・UNC が OS で変わる | `paths.rs` の `release_root_like_python`（`/` の道だけ）・`portable_profile`・`relpath_like_python`（`!WINDOWS` だけ） | **守りなし**（Windows の期待値が無い。ntpath では計算できない〈実在・ホームに依る〉）。Windows の CI で Python が答えた値を写しにする段が要る |
| `test_rust_parity` `OS_CASES`（パス〈絶対→相対〉） | `relpath` の区切り | `paths.rs` の `relpath_like_python`（`!WINDOWS` のとき）。Windows の期待値は無い | **守りなし** |
| `os_native`（`localrun`・`jobrun` の `test_extra_formats_failure`） | 公開先をフォルダーにして断つと、Linux は「失敗」・Windows は「更新保留」（PermissionError を使用中と見る） | `publish.rs` に試験が無かった。**9k で足した**（`busy_reason` の WinError 5・32・33 の文・`is_busy`・助言。期待する文は `lib/navi_publish.py` の `BUSY_WINERROR_LABEL`。`cfg(windows)`）。フォルダーを公開先にした断ち方そのものは未 | 文は守られた。断ち方は**守りなし** |
| `test_rust_config` の `NT_LIVE`（入力の作り方） | Windows では `strftime` の未知の指定を避ける | 同上（`strftime` の OS 別は守りなし） | 守りなし |

- 9k で足した Windows の期待値は、**Windows の CI で走る `cargo test`**（`cfg(windows)` は `norm_key_like_ntpath`・`busy_reason_names_the_winerror_like_python`。手元では `sh desktop/tools/clippy-windows.sh` で型だけ通した。走らせた結果は CI 待ち）と、OS によらず走る表（`py_path_nt`・`expand_user_nt`・`expand_vars_nt`。Linux で通した）。
- 「守りなし」の物は、**Windows で Python が答えた値を写しにする段**（`DATARELAY_GOLDEN=record` を Windows の CI で流し、成果物から Windows 用の写しを取る）が、段 8 の前に要る。ntpath で計算できる物（上の 3 つの表）だけ、9k で足した。

**段 8（`app.py`・`sidecar.py`・`lib/` の撤去）を妨げる物**
`app.py`・`sidecar.py`・`lib/*.py`（`navi_version.py` を除く）を外した写しの上で全試験を流した結果（865 件を流し、落ちた物は 151 件の失敗と 166 件のエラー。読み込めずに 22 本が丸ごと落ちた）。`DATARELAY_GOLDEN_USE=live` を使わない、既定の道での結果。

〈A〉`test_rust_*`（50 ファイル。落ちた本数／全体は、その試験の中で数えた）
| 試験 | 落ちた／全体 | 何を要るか |
|---|---|---|
| `test_rust_accdb` | 7／11 | import navi_output、読む app.py |
| `test_rust_axisnow` | 1／4 | Python の台本を起こす |
| `test_rust_book` | 1／6 | import navi_book |
| `test_rust_config` | 9／10 | import app、読む app.py |
| `test_rust_core_only` | 1／5 | （上の台本） |
| `test_rust_defaults` | 7／7 | 読む app.py |
| `test_rust_defaultsapply` | 5／5 | 読む app.py |
| `test_rust_defaultstick` | 8／8 | 読む app.py |
| `test_rust_defaultswrite` | 7／5 | 読む app.py |
| `test_rust_diag` | 4／4 | import app |
| `test_rust_diagworker` | 1／4 | import app |
| `test_rust_exit` | 5／5 | 読む app.py |
| `test_rust_favicon` | 1／1 | 読む app.py |
| `test_rust_fieldshape` | 3／4 | import app |
| `test_rust_inspectroutes` | 10／14 | import app、import navi_xlsx |
| `test_rust_inspecttask` | 3／3 | import app |
| `test_rust_jobrun` | 3／20 | import app |
| `test_rust_join` | 5／5 | import app |
| `test_rust_logedit` | 9／10 | import app |
| `test_rust_login` | 2／4 | import app |
| `test_rust_masters` | 2／2 | import app |
| `test_rust_mbundle` | 8／8 | import app |
| `test_rust_mfolder` | 4／4 | import app |
| `test_rust_navidiag` | 1／2 | import navigator_api |
| `test_rust_naviscan` | 1／6 | import navigator_api |
| `test_rust_navistatus_route` | 3／3 | import app |
| `test_rust_nondict` | 3／4 | import app |
| `test_rust_parquet` | 3／4 | import navi_output |
| `test_rust_releasedir` | 4／4 | 読む app.py |
| `test_rust_releasepub` | 4／4 | 読む app.py |
| `test_rust_releaseset` | 4／4 | 読む app.py |
| `test_rust_releasestatus` | 6／6 | 読む app.py |
| `test_rust_releasewatch` | 6／6 | 読む app.py |
| `test_rust_residency` | 3／3 | 読む app.py |
| `test_rust_run` | 10／10 | import app |
| `test_rust_runner` | 11／11 | import app |
| `test_rust_save` | 3／3 | import app |
| `test_rust_schedule` | 3／3 | import app |
| `test_rust_serve` | 7／8 | import app |
| `test_rust_settings_init` | 11／11 | Python の台本を起こす、import app |
| `test_rust_shortcut` | 8／9 | 読む app.py |
| `test_rust_splitbatch` | 2／2 | import app |
| `test_rust_splitpart` | 1／7 | import app |
| `test_rust_splitrun` | 3／3 | Python の台本を起こす |
| `test_rust_splittrialrun` | 5／5 | Python の台本を起こす、import navigator_api |
| `test_rust_text` | 4／5 | import app、import navi_text |
| `test_rust_usersroot` | 4／4 | 読む app.py |
| `test_rust_variantscount` | 1／8 | import navi_variants |
| `test_rust_viewer` | 7／9 | import app |
| `test_rust_writes` | 4／5 | import app |

- **種類**: 「読む app.py」は、置き場の試験の土台が `app.py`・`lib` を偽のアプリの置き場へコピーする所と、`app.py` のソース文字を読んで Python の枝を確かめる所（`test_rust_accdb`・`test_rust_config`）。「import app（`navi_*`・`navigator_api`）」は、Python をその場で呼ぶ物で、写しに置き換えていない（`runner`・`run`・`serve`・`viewer`・`writes`・`mbundle`・`logedit`・`join`・`save`・`schedule`・`inspectroutes`・`inspecttask`・`mfolder`・`diag`・`masters`・`text`・`parquet`・`book`・`variantscount`・`navistatus_route`・`nondict`・`fieldshape`・`splitbatch`・`splitpart`）。「Python の台本を起こす」は、設定の写しを作る・分割を流す台本（`settings_init`・`splitrun`・`splittrialrun`・`axisnow` の 1 本・`core_only` の URL 表を読む 1 本）。
- **次の段（9l 以降）の順番の見当**: (1) 置き場の土台のコピーを、配る側の目印（`lib/navi_version.py`・`templates/index.html`）だけにする（約 14 ファイル。写しは取り直さない）、(2) `app.py` のソース文字を読む物は Python の枝ごと外す、(3) 「import app」の物を、材料の道具（`gold_py`・`gold_answers`）に載せて写しにする。(3) が最も大きい。

〈B〉`test_*.py`（`test_rust_` でない 37 ファイル）は、Python のアプリ自身（`app.py`・`navi_*`）を試す試験で、Rust との突き合わせではない。**段 8 で `app.py`・`lib/` と一緒に消す**（守る相手が無くなる）。残す価値のある観点（`test_golden_expected` の `navigator_api` を使う 1 本、`test_route_plan`・`test_changelog` のように Rust 側の表を読む物）は、先に Rust の試験か写しに移す。
| 試験 | 落ちた／全体 | 何を要るか |
|---|---|---|
| `test_accdb_types` | 1／4 | import navi_output |
| `test_changelog` | 1／6 | import navi_changelog |
| `test_cond_period` | 1／21 | import navi_crosstab |
| `test_crosstab` | 13／22 | import app、import navi_crosstab |
| `test_data_root` | 1／24 | import navi_paths |
| `test_defaults` | 1／7 | import navi_defaults |
| `test_external_runner` | 4／4 | import app |
| `test_frontend` | 1／28 | import navi_output |
| `test_golden_expected` | 1／33 | import navigator_api |
| `test_instance` | 1／5 | import navi_instance |
| `test_jikki_check` | 10／10 | import app |
| `test_job_groups` | 1／5 | import navi_bundle |
| `test_join_preview` | 1／3 | import navi_join |
| `test_live_join` | 10／10 | import app |
| `test_local_worker` | 1／4 | import app |
| `test_log_handler` | 3／3 | import navi_log |
| `test_mquery` | 1／59 | import navi_m |
| `test_mquery_app` | 1／9 | import app |
| `test_period` | 1／6 | import app |
| `test_period_point` | 1／8 | import navigator_api |
| `test_post` | 1／25 | import navi_m |
| `test_queue_join` | 4／4 | import app |
| `test_release` | 1／23 | import navi_release |
| `test_repeat` | 1／15 | import navi_m |
| `test_route_plan` | 1／9 |  |
| `test_save_repeat` | 1／3 | import navigator_api |
| `test_schedule_pause` | 1／8 | import app |
| `test_secret` | 1／13 | import navi_secret |
| `test_security` | 1／15 | import navigator_api |
| `test_settings_cleanup` | 3／3 | import app、読む app.py |
| `test_shared_read` | 1／14 | import navi_localcopy |
| `test_sidecar_parity` | 5／11 | import navi_instance |
| `test_text_delimited` | 1／14 | import navi_text |
| `test_text_junk` | 1／9 | import navi_text |
| `test_variants` | 1／40 | import navi_variants |
| `test_viewer_store` | 1／3 | import navi_viewer |
| `test_worker_default` | 3／7 | import app、読む app.py |


**確かめていないこと**
- Windows の結果（CI 待ち）。`cfg(windows)` の 2 本は走っていない（型は通した）。
- 上の一覧は「Python のコードを外したコピー」で既定の道を流した結果。`DATARELAY_GOLDEN_USE=live` の道は、定義上 Python が要る。

### 11.15 9l: 残っていた突き合わせ試験を写しに置き換える・段 8 で一緒に消す試験の一覧（2.229.0）

**置き換えた物**（11.14 の〈A〉の 50 ファイル）
- 置き場の試験の土台（`test_rust_usersroot` の `app_tree`）は、写しを使うときは Python のソースを使わず、配る zip と同じ形（目印の `app.py` と `lib/navi_version.py`）で組む。
- 受け口・実行・キュー・設定の試験は、`tests/materials.py` の `gold_py` に載せた。足した選び方は、足されたファイルを写す `gold_files`・読み取りの控えなど比べない物を落とす `gold_drop`・流すたびに変わる値をそろえる `gold_calm`／`gold_calm_file`・標準入力を鍵にする `gold_stdin`・いまを決める `gold_now`。
- RNE の覚え（分割の裏付け）が要る試験は `materials.seeded` で置く。写しの中の鍵 `rne_key` は、置くときにその OS の形へ書き直す（11.14 で「Windows で取る写しが先」とした `jobrun` の 3 本は、これで足りた）。
- 本物のワーカーを使う試験は、製品の既定と同じ Rust のワーカーで流す。

**途中で見つけて直した、守りになっていなかった試験**
- `test_rust_splittrialrun`: 影実行が残した記録の比べが、空どうしだった（設定の写しの拡張子と、`split_plans` の列の名前が違っていた）。直して比べ、Rust と Python が同じ記録を残すことを確かめた。
- `test_rust_splitrun.test_failures`: 所要時間の記録が、表が無くて残っていなかった。設定の写しを先に作り、記録がある形で比べる。

**`app.py`・`sidecar.py`・`lib/*.py` を外した写しで全 168 ファイルを流した結果**: 落ちたのは 47 ファイル。`test_rust_*` で落ちるのは次の 10 ファイル・15 本だけになった。どれも旧 Python の側だけを見る試験で、段 8 でソースと一緒に消す。

| 試験 | 段 8 で消す物 |
|---|---|
| `test_rust_accdb` | `AccdbTypesTest.test_python_matches_the_table`・`DaoCallsTest`（2 本。`app.py` の文を読む。Rust の側は `cargo test` が同じ記録と比べている） |
| `test_rust_config` | `ReplaceRetryTest`（2 本。Python の書き換えのやり直し） |
| `test_rust_core_only` | `test_python_no_longer_has_these_routes` |
| `test_rust_parquet` | `PythonKnowsTheFormat`（3 本） |
| `test_rust_run` | `test_run_state_is_published_for_python` |
| `test_rust_runner` | `test_real_local_worker_then_record`（Python のワーカーを起こす。Rust のワーカーの本物の実行は `test_rust_serve` が通している） |
| `test_rust_save` | `test_flush_snapshot_while_writing`（Python の持ち出し） |
| `test_rust_serve` | `test_python_refuses_to_queue_in_rust_mode` |
| `test_rust_splitpart` | `WorkerCommandTest.test_choice`（Python が起こすワーカーの選び方） |
| `test_rust_text` | `test_sign_only_number_is_not_a_crash`（Python の読み取りの直し） |

- 残りの 37 ファイルのうち 36 は、11.14 の〈B〉と同じ、Python のアプリ自身を試す物（守る相手と一緒に消す）。あと 1 つの `test_golden_expected` は、この回の見張りの直しで通るようになった。
- `test_accdb_types`・`test_changelog`・`test_frontend` は、落ちるのが 1 本ずつ（Python の側を読む 1 本）だけなので、その 1 本だけを消す。

**段 8 の前に残る物**
- `OS_BOUND` の試験（Windows の CI では生の Python と比べている）の、Windows の写し。11.14 の「守りなし」の表の物を含む。この回で、`test_rust_naviscan`・`test_rust_usersroot` の全部と、`test_rust_inspectroutes`・`test_rust_variantscount` の全部と、`navistatus_route`・`runner` の 1 本ずつが加わった。
- Windows で `/` 区切りの場所を書いた `File.Contents` に、Rust が答えること（`desktop/core/src/mlang/files.rs` の `clean`）。
- 段 6 の残り（Python へ回す分岐の後始末）。

**Windows の結果（PR #265 の 1 回目の CI）**: 写しと比べる道で 17 本が食い違い、同じ試験を生の Python と比べる道では 1 本だけが落ちた。

- 17 本は、Linux で録った答えと、Windows の答えの、場所の書き方の違い（`\\` と `/`・ドライブ名・一時フォルダーの長さ・根の無い道の扱い）。製品の答えは Windows の Python と一致している。
  その 10 ファイルと、2.230.0 で録り直した 3 ファイル（`localrun`・`mpreview`・`mpostpreview`）を `OS_BOUND` に足し、Windows の写しを録るまで生の Python と比べる。
- 残る 1 本（`test_rust_join` の下読み）は試験の作りの誤り。写しの名前を隠す置き換えを本文のまま行っていたので、Python の本文（日本語が `\\uXXXX`）では前の字とつながって見つからなかった。
  手元でも `DATARELAY_GOLDEN_USE=live` で同じ失敗を再現し、読み終えた字の中で隠す形に直して通した。**試験を変えたら、写しの道だけでなく live の道も手元で流す**。
- `OS_BOUND` のファイルは「写しの道」の手順が生の Python と比べているので、「生の Python の道」の手順からは外した（同じ比べ方を 2 度流さない）。

### 11.16 旧 Python に任せたまま残っていた所を埋める（1 回目。2.230.0）

**分かったこと**: 「同じと言い切れないときは答えず、Python へ回す」という作りは、Python を外した製品（2.199.0〜）では、そのまま「使えない」になっていた。試験は「回すこと」を正しい動きとして見張っていたので、緑のまま見えなかった。
今後は、答えないこと（状態 0）を正しいとする試験を書かない。答えられない形は、理由を画面に出す。

**この回で埋めた物**
- 表の読み手を `viewer::read_file` 1 つにした。データビュワー・結合（組み立ての下読みと実行）・後処理とクエリの下読みの見本が同じ物を使う。
- EXCEL の表示と結合（数・小数・日付・日時・時刻・時間の長さ・真偽・誤り・列と行の抜け・シートの選び方）、「どちらも全部残す」、出力ファイルから作る見本は、旧 Python の答えを録って比べ、全部一致した。
- テキストの読み取り・フォルダーの一覧・M のファイルを読む口。

**わざと旧 Python と変えた物**
- 日付のめずらしい書き方（秒の下の 7 桁目・時差つき・週の番号・時だけ）は、下読みの見本では文字のまま見せる。
- 2 の 53 乗を超える整数は、下読みの表では小数で渡す（画面の JavaScript の数と同じ精度）。
- 作りかけの手順の下読みは、500 ではなく、どこが読めないかを画面の誤りとして返す。

**残り（次の回）**
- ブックの取り込み（クエリ・読取マスタ・まとめて持ち出し）の、小数・日付・真偽のセルや見出しの重なりがある形。
- 分割の試しのまとめ実行・RNE の形・設定の読み出しの一部・置き場の確かめ・探す場所・配る版の置き場・ショートカットの、めずらしい入力。
- 行の分割・値ごとの出力・CSV の 1 欄の長さの上限で断る形。
- ワーカーの選び方に残る Python の逃げ道（環境変数）。段 8 でソースと一緒に消す。

**確かめていないこと**: 本物の ACCESS のファイルを ACE で開くこと（CI の Windows に ACE が無い。文字列の受け渡しだけを、ADO の空の表で確かめる）。
