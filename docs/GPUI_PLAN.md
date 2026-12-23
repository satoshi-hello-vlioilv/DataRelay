# DataRelay の GPUI 化の計画（第 1 段: 調べと土台）

> 2026-12-13 作成（版 2.156.0）。利用者の指示は「バックエンドが全て Rust になったら、GPUI 化のステップに移行して続ける」。
> 手引き `docs/GPUI_PORTING_GUIDE.md` の版・設定に従う。数は 2026-12-13 の main（版 2.154.0）を数えた値で、行数は目安。**分からないことは「分からない」と書く。**

## 1. いまの姿（数えた事実）

| 層 | 場所 | 規模 | 役割 |
|---|---|---|---|
| 画面（Web） | `templates/index.html` | 443 行 | 8 つの面（section）と 16 のダイアログ（dialog）のひな形 |
| | `static/app.js` | 7,307 行・`/api/…` 117 本を呼ぶ | 全画面のふるまい（1 ファイル） |
| | `static/viewer-model.js` | 332 行 | データ表示の計算（絞り込み・集計） |
| | `static/app.css` | 3,605 行 | 見た目（色は `:root` の 10 色が土台） |
| 窓（Rust・Tauri） | `desktop/src/*.rs` | 約 3,300 行（main.rs 1,086・release 562・locate 420・router 402・sidecar 374・install 322・shadow 185・update 116・frame 88） | 窓・通知領域の常駐・1 つだけ起動・起動画面・配る版へそろえる・自己更新・ファイル選択・中身の起動と監督 |
| 中身（Rust） | `desktop/core` | 全 141 ルートを受け持つ（`migration/route_plan.json`。Python が答えるのは 0 本） | 業務の処理 |
| 自己診断 | `desktop/src/selftest.js` 501 行・`desktop/selftest_runner.py` 292 行 | | 本物の WebView の中から主な操作を流す |

### 面とダイアログ（`templates/index.html`）

| 面（section） | `app.js` の主な範囲（行・目安） | 役割 | 主な `/api/…` | 状態の多さ |
|---|---|---|---|---|
| `jobs`（対象の一覧） | 104〜1480（まとめて変更・列・グループ・選択・ドラッグ）ほか | 登録した対象の一覧・実行・グループ・列の設定 | config・run・execution-queue・status・alerts ほか | **多い**（選択・並び・グループ・実行の進み具合） |
| `calendar` | 2348 前後 | 予定のカレンダー | calendar・schedule-preview | 中 |
| `viewer`（データ表示） | 3335〜4096 前後＋`viewer-model.js` | データ一覧・集計表・グラフ | data-viewer/… | **多い**（条件・列・ピボット） |
| `layouts`（読取マスタ） | 4788〜5410 | 固定長テキストの切り方 | text-layouts・text-preview | 多い |
| `mqueries`（クエリ） | 6620〜 | Power Query（M の式） | m-queries・m-query/… | 多い |
| `joins`（ファイル結合） | 5410〜6049 | 複数ファイルをキーでつなぐ | join-… | 多い |
| `paths`（共通設定） | 1497〜1800・1802〜2000・6049〜6620 | 置き場・Navigator API・配布と更新 | machine-paths・navigator-api…・release/… | 中 |
| `logs`（ログ・診断） | 2001〜2183 | 実行の記録・事前診断・アプリ監視 | log・validate・desktop-status | 中 |

ダイアログ 16: `alert` `login` `def` `def-pick` `mq-adv` `mq-op` `mq-rep` `mq-build` `col` `bulk` `group` `diagnostic` `waiting` `version` `progress` `cal-day`。
ほかに、実行キュー・失敗の知らせ・データの鮮度・実績の推移・速さを測る統合パネル・RNE の調査（`insp-panel`）・配布の帯（`release-banner`）が、面をまたいで出る。

## 2. 方針

### 2.1 見た目は「同じ意味で 1 対 1 に写す」（案出しは要らない）

CLAUDE.md §3（5 案以上を別のエージェントが採点）は「見た目を**変える**改良」に適用する。この段の GPUI 化は、Web 版と同じ見た目・同じ意味で写す移行なので、**案出しは行わない**。写した結果の確かめは、Web 版の画像と並べて見て、寸法・色・並びが合っているかで行う。
ただし、GPUI で写せない・写すと崩れる物（`position: sticky`・`overflow:auto` の入れ子・`backdrop-filter` など）は、手引きの「CSS の配置の決まりは見た目で合わせず、同じ意味の書き方に 1 対 1 で写す」に従う。**見た目を変える改良に踏み込む場合だけ**、§3 の手順（5 案以上・別のエージェントが採点・95 点を目指し 80 点以上で決める）を使い、比べた画像を `tests/ui-proposals/` に残す。

### 2.2 画面から中身を呼ぶ口は 1 つ（`Backend`）

画面は `/api/…` と同じ JSON を、HTTP ではなく関数で呼ぶ（`desktop/ui/src/backend.rs`）。中身は同じプロセスの `datarelay-core`（`Core::handle`）。本物の窓も、窓を出さずに描く撮影の道具も、同じ `Backend` を通す。呼ぶのは裏の糸で、画面の糸を止めない。実行・キュー・影実行のように時間のかかる物は、これまでどおり「始めて、進み具合を聞きに行く」形のまま。

### 2.3 画面ごとに「model（答えを読む）」と「view（描く）」を分ける

`desktop/ui/src/screens/<画面>.rs`。model は GPUI を使わない純粋な関数（`parse`・`sections` など）で、`cargo test` で確かめる。view は model を描くだけ。色・字の大きさは `theme.rs`（`app.css` の `:root` を写した値）だけが持つ。

### 2.4 Cargo の分け方（土台で決めたこと）

GPUI は Rust 1.100 以上が要り（手引き）、窓（`desktop/`）は `rust-version = "1.90"` の Tauri。**別の Cargo の作業場（`desktop/ui`、自前の `[workspace]` と `Cargo.lock` と `rust-toolchain.toml`）に分けた**。理由: 窓の版・`Cargo.lock` を巻き込まないこと（窓は動いたまま少しずつ置き換えるため）。窓側の `desktop/Cargo.toml` には `exclude = ["ui"]` を足した。`datarelay-core` は `path = "../core"` で両方から使う（core の最低版は 1.90 のまま、1.100.1 でもそのまま組める）。
窓を GPUI に置き換え終えたら、窓の側（Tauri）を外して、この分け方を 1 つにまとめる（§3 の段 6）。

## 3. 移す順番（段）

小さく独立していて状態の少ない物から。各段は 1 PR で、既存の Tauri の窓は**動いたまま**（画面は段ごとに 2 つの窓で共存はしない。GPUI の画面が揃うまで本番の窓は Web のまま）。

| 段 | 内容 | 確かめ方 |
|---|---|---|
| 1（この PR） | 計画・土台（`desktop/ui`・`Backend`・窓を出さずに描く道具・CI の確かめ）。最初の画面は「版と更新履歴」 | PNG（手元・CI）・`cargo test` |
| 2 | 共通の部品（見出し帯・札・ボタン・開閉・縮み方の共通書き方 Squeeze・`vbar_auto`・ダイアログの枠）。小さな画面（`alert`・`group`・`waiting`・`login`・`diagnostic`） | PNG を Web 版と並べる |
| 3 | 中規模の面（`logs`・`calendar`・`paths`） | PNG・自己診断（GPUI 版） |
| 4 | 大きな面（`jobs`・`viewer`・`layouts`・`mqueries`・`joins`）と、跨る物（実行キュー・進み具合・速さを測る・RNE の調査・配布の帯） | PNG・自己診断 |
| 5 | 窓: GPUI の窓（通知領域・1 つだけ起動・常駐・ファイル選択・保存・エクスプローラーで開く）と、起動画面（CLAUDE.md §3 の手順で作り直す） | 自己診断（Xvfb）・**実機** |
| 6 | Tauri・WebView・`static/`・`templates/`・Python の撤去、配る zip・更新・`install_local.cmd`・自己診断の作り替え | CI（Windows）・**実機** |

## 4. 今の窓が持つ物の置き換え先

| 今（Tauri 窓） | GPUI 化のあと | 備考 |
|---|---|---|
| 通知領域のアイコン・隠す/出す・常駐（`residency` を聞く） | GPUI（`gpui_platform`）には通知領域の API が見当たらない（**確認していない**）。Windows の API（`windows` crate の `Shell_NotifyIconW`）を `#[cfg(windows)]` で直接呼ぶ案。実機が要る | `#[cfg(windows)]` なので `clippy-windows.sh` も通す |
| 1 つだけ起動（`tauri-plugin-single-instance`） | 名前付きミューテックス＋既存の窓へ渡す（手引きの「前の窓が印を握ったまま」の事例に注意） | 更新の通しで回数試験（手引きは 6 回） |
| 起動画面（splash） | GPUI の窓で描く（段 5。§3 の手順で作り直し） | 画面を作り直す依頼は別に出ている |
| 配る版へそろえる・自己更新・入れ替え | 窓から GPUI を外した後も `release.rs`・`update.rs`・`install.rs` は、そのまま使う（Tauri に依らない部分が多い。**どこまで依存しているかは未確認**） | 段 5 で洗い出す |
| ファイル/フォルダー選択・保存ダイアログ（`tauri-plugin-dialog`） | `rfd` などで置き換える（**未選定・未確認**） | 実機が要る |
| エクスプローラーで開く（`tauri-plugin-opener`） | `open` 相当の Windows の API | |
| 通知（`tauri-plugin-notification`） | Windows のトースト（**未選定**） | 実機が要る |
| 自己診断（本物の WebView の中から JS で操作） | 窓の中から操作を流して結果ファイルへ書く作りに（手引き: `DATARELAY_SELFTEST=<結果のファイル>` のような環境変数）。`selftest_runner.py` の型（full・close・restart・local・update・release）を保つ | Xvfb の上 |
| 設定の引き継ぎ（WebView2 の localStorage） | WebView2 の LevelDB（`%LOCALAPPDATA%\local.datarelay.desktop\EBWebView`）から、列の表示・幅などを 1 回だけ新しい置き場へ移す（手引きの `webstore.rs` の例）。**どの鍵を覚えているかは app.js を段 3〜4 で数える** | 本物の LevelDB で試す |

## 5. 土台（この PR で作った物）と、手元で確かめたこと

- `desktop/ui`（`datarelay-ui`）: `backend.rs`（中身を関数で呼ぶ）・`theme.rs`・`scene.rs`・`screens/version.rs`・`examples/shoot.rs`。
- 手元（Linux・Rust 1.100.1）の確認: `cargo build`・`fmt --check`・`clippy -D warnings`・`test` が通る。`shoot` が窓を出さずに 2160×1440（利用者の PC・125%）と 1920×1080（フル HD・125%）の PNG を撮る。日本語の字は IPAGothic（環境変数 `DATARELAY_UI_FONT`）。
- 撮った PNG（`/api/version` の本物の答えから描く）は、中身の版・題名・日付・件数・節の見出し・項目が、Web 版の `loadVersion`/`renderChangelog` と同じ並びで出る。段 2（2.164.0）で、ダイアログの枠と背面・閉じる ×・「すべて開く／最新だけ開く」（`VersionView::set_all_open`。押すと開閉する）・`.version-modal` の幅と帯を共通部品（`desktop/ui/src/parts.rs`）で写した。**まだ写していない物**: 閉じる × の押下（窓を持つ段 5 で、窓の閉じる処理とつなぐ）。
- 未確認: Windows での組み立て（CI に任せる）・Windows 実機での描画の速さと見た目。

## 6. 実機で利用者にお願いすること（段 5 以降）

いまの段では、お願いすることはありません。段 5（GPUI の窓）に入る前に、次を伺う予定です。
1. 通知領域のアイコンと常駐の動き（隠す・出す・終了）。
2. ファイル選択・保存ダイアログ・トースト通知。
3. 日本語入力（IME）の動き（入力欄が多いため）。

## 段 2 の結果（2.164.0）

- 共通の部品 `desktop/ui/src/parts.rs`: ボタン 4 種（主・副・字だけ・取り消せない操作。`small` は表の中の小さい物）・閉じる ×・札・入力欄の見た目・見出し/中身/足元の枠（`modal`）・背面つきの置き方（`dialog`）。縮み方は `squeeze`（縮んでよい）・`keep`（縮めない）・`ellipsis`（字を … で縮める）の 3 つ。縦の送りの棒は `VBar`（はみ出すときだけ幅 8px を取る。描くたびに `settle` ではみ出しの変化を見て描き直す）。
- 小さな画面 5 つ（`screens/` の `alert`・`group`・`waiting`・`login`・`diagnostic`）と、版の画面の作り直し。読み取り（model）は GPUI なしで試験する。Web 版との並べ画像は f6189a8 の `tests/ui-compare/gpui-stage2/`（左が Web、右が GPUI。1728×1152・倍率 1.25）。
- 差（意図した物・環境の物）: Linux の撮影は IPAGothic で、太字が出ない・字の幅が Web（Chromium の代替字体）と少し違う。待ちの輪は止めた絵。入力欄は見た目だけ（入力は段 5）。知らせ・事前診断・接続の中身は、アプリのフォルダーを持つ中身（`Core` に runner が要る問い合わせ）につなぐ段 3 まで見本の JSON から描く。

## 段 3 の結果（2.168.0）

- 移した画面: 「ログ・診断」の実行の記録（`screens/logs.rs`）と「カレンダー」（`screens/calendar.rs`）。Web との並べ画像は f6189a8 の `tests/ui-compare/gpui-stage3/shots/`（`web-*` が Web、`gpui-*` が GPUI。1728×1152 と 1536×864、倍率 1.25）。Web 側の撮り方は `tests/ui-compare/gpui/web_shoot.mjs`（見本の JSON は `fixtures/`）。比べ終わった画像は 2.231.0 で消した（下の各段の画像は、コミット f6189a8 を開けば見られる）。
- ログの読み分けは `screens/logmodel.rs`（app.js の `logparse` の写し）。GPUI なしで試験でき、Web 版の JS が出した答え（`tests/parity/gpui_logmodel.json`。作り直しは `UPDATE_GOLDEN=1 python -m unittest tests.test_gpui_logmodel`）と同じことを見張る。
- 窓につないだ物: 待ちの輪の回転（`with_animation`）・閉じる ×（`parts::Closed` の通知）・カレンダーの ‹ 今日 › と表示の切り替え（`/api/calendar?year=&month=` を読み直す）・ログの「報告用にコピー」「全文コピー」・実行の選択と「失敗だけ」。`Backend` は `path?query` を分けて渡し、`Backend::with_program` でアプリのフォルダーを持つ `Core` を使える。
- まだ移していない物（段 4 の一部で、アプリバー右の実行ボタン群は移した）: 日付の詳細の窓、停止中の予定のしるし、対象の絞り込み、ログの「消す」・種類／レベル／検索の絞り込みの動き・「その他」、診断と監視の小窓、入力欄の入力、ログ行の仮想化（今は 2000 行まで）、アプリバー右の実行ボタン群。
- 差（環境の物）: Linux の撮影は IPAGothic で太字が出ない。枠の中の札・チップの高さが Web より少し高い。**Windows での描画と字体は未確認**。

## 段 4 の結果（2.172.0。一部）

- 移した物: アプリバー（`screens/appbar.rs`。Web の `header.appbar` と `loadStatus`・`paintSchedPause`・`renderBgTasks`・`loadAlerts`・`paintUpdateBadge`・`paintExitMode` の写し）。題名・版の札・「更新 休止中」・面の切り替え、右の道具〈自動実行を 1 時間止める／止めている札（再開の時刻・残り・止める長さ・再開）・実行の状態・裏の調べもの（輪が回る）・失敗の知らせ・全件実行・終了とその選択〉。窓の幅が 1600px 以下なら止めている札の「（残り N分）」を出さない（app.css と同じ）。`parts::app_frame` は帯を受け取る形にし、カレンダー・ログの撮影用の枠も本物の帯を使う。
- つないだ物: `Appbar::reload(&Backend, now)` が `/api/schedule-preview`・`/api/status`・`/api/alerts`・`/api/background-tasks`・`/api/release/brief`・`/api/version` を読み直す。押したことは `AppbarEvent`（`cx.emit`）で知らせ、窓（段 5）が受けて面の切り替え・実行・終了をする。文言と時刻の言い方の決まりは単体の試験（`appbar::tests`。Web の `nextRunLabel`・`pauseWhenText`・`fmtSeconds` と同じ決まりを手で写して確認）で見張る。
- Web との並べ画像: f6189a8 の `tests/ui-compare/gpui-stage4/shots/`（`web-appbar-pc.png`・`gpui-appbar*-{pc,fhd}.png`。1728×1152 と 1536×864、倍率 1.25）。
- **今回は移していない**（段 4 の残り。優先順は Web の使う頻度の見立て）: カレンダーの日付の詳細の窓・停止中の予定のしるしと凡例・対象の絞り込み、ログの「消す」と種類／レベル／検索の絞り込みの動き・「その他」・アプリ監視と診断の小窓、入力欄の入力（gpui-component の採否を先に決める）。
- 差（環境の物）: Linux の撮影は IPAGothic で太字が出ない。**Windows での描画と字体は未確認**。裏の調べものの輪の回りかた（アニメーション）は静止画では確かめていない。

## 段 5 の結果（2.178.0。一部）

- 移した物: ログの種類・レベル・検索の絞り込み（Web の `logMatches`）、「消す」（選んだ実行・見えている行・古い行・全部・ローテーション。Web と同じ文言で先に確かめる）、「その他」、アプリ監視の小窓。予定表の日付の詳細の窓（予定・定期・実績。編集・今すぐ・削除・この日の実績を全削除・単発の追加）、停止中の予定のしるしと凡例、対象の絞り込み。
- つないだ物: `/api/log/{clear,delete-lines,delete-old,rotate}`・`/api/run-history/delete`・`/api/schedule/quick-add`・`/api/calendar`。窓へは `LogsEvent`・`CalendarEvent`（`cx.emit`）で知らせる。共通の浮き物は `parts.rs`（`popover`・`menu_item`・`confirm_layer`・`toast_layer`）。
- **gpui-component の採否: 採用**（`=0.13.0`）。理由: 日本語の入力（IME）を含む入力欄の部品をライブラリが持ち、自前で書くより確か。gpui-pre 0.3.16 とそのままビルドでき、窓の根を `gpui_component::Root` で包むだけで済んだ。ただし **実機の IME の動き（変換中の下線・候補窓の位置）は Windows で未確認**。
- Web との並べ画像: f6189a8 の `tests/ui-compare/gpui-stage5/shots/`（1728×1152 と 1536×864、倍率 1.25）。
- 差: 縞の塗りは GPUI に無く、停止中のチップは単色の薄紫。暗幕のぼかし無し。Linux の撮影は IPAGothic で太字が出ない。Web の `<select>`・`confirm()`・`<input type=time>` は自前の浮き物・確かめの窓・文字入力に置き換えた。
- **未移行**: 「↓ エラー・注意へ」の移動、チップを押して編集（日付の窓の「編集」で代用）、ログ行の仮想化、ログイン・グループ画面の入力欄、診断の実行（`LogsEvent::Diagnose` を出すだけ）。**Windows での字体・IME・実描画は未確認**。→ 下の「段 5 の残りの結果」で移した。

## 段 5 の残りの結果（2.181.0）

- 移した物: ログ行の描画を `gpui::list`（見えている行だけを描く）に替え、2000 行で打ち切る表示をやめた（`LogsView::sync_lines` が、実行・絞り込み・読み直しが変わったときだけ出す行を作り直す。送りの棒は `parts::ListBar`）。「↓ エラー・注意へ」（`LogsView::next_issue`。押すたびに次のエラー・注意の行へ移って光らせる）。診断の実行（`LogsView::run_diagnostic` が `POST /api/validate` を裏の糸で呼び、帯の札と字を替え、`LogsEvent::Diagnosed` で窓へ知らせる。答えは `last_diagnostic`、結果の窓は `diagnostic::parse`）。予定表の予定の札を押すと編集（`CalendarEvent::EditJob`）。接続情報（`LoginView`）とグループ（`GroupView`）の入力欄を本物にし、押した物を `LoginEvent`・`GroupEvent` で知らせる。
- Web との差: 光らせる行は、行の中の輪（Web の `outline`）。行の高さは折り返しで違うので、「真ん中へ」は行の頭へ送ってから見える高さの半分だけ戻す（`scrollIntoView({block:'center'})` の近似）。棒の長さは、測った行だけで決まるので、送ると少し伸び縮みする。
- Web との並べ画像: f6189a8 の `tests/ui-compare/gpui-stage6/shots/`（`gpui-*`・`web-*`。1728×1152 と 1536×864、倍率 1.25）。
- **未確認**: Windows での字体・IME・実描画。Linux の撮影（IPAGothic）では、入力欄の中の下線「_」が欠ける（`DejaVu Sans` では出る。原因は未調査）。Windows の字体で出るかは未確認。
- **まだ窓の側が未結線**: 診断の結果の窓を開く（`Diagnosed` を受けて `DiagnosticView` を出す）、接続情報・グループの保存の実行（`LoginEvent::Save`・`GroupEvent::Done` を受けて `POST /api/login` などを呼ぶ）、予定の札の `EditJob` で編集の窓を開く。これらは窓（`Root`）を持つ段で結ぶ。→ 下の「窓側のつなぎの結果（2.183.0）」で、窓の外枠（`Shell`）につないだ（予定の編集は外の窓への知らせまで）。

## 窓側のつなぎの続きの結果（2.187.0）

- つないだ物（`desktop/ui/src/shell.rs`）: 予定表の「今すぐ」（`CalendarEvent::RunJob` → `POST /api/run`。並列ライン数は `/api/config` の `settings.api_parallel_lines`〔既定 12、1〜24〕。知らせの言葉は Web の `runJobs` と同じ）、アプリバーの「全件実行」「1時間止める」「再開」（`/api/run`・`/api/schedule-pause`。「1時間止める」は、止めている間はその再開時刻から、そうでなければ今から 1 時間）、診断の「候補 N件」（新しい面 `screens/candidates.rs`。Web の `showPathResult` の 3 つの姿。診断の窓は後ろへ回し、閉じると戻る。「このパスへ修正」は `/api/apply-path-suggestion`）。アプリバーのほかの押下は `ShellEvent::Appbar` で外の窓へ知らせる。
- 作っていない物と理由: **対象の編集の窓**（Web の `#editor` は「基本と入出力」「抽出期間」「値ごとに分ける」「後処理」「ファイル名」など多くの項目を持ち、1 つの版で作ると確かめきれない。別の段で、項目ごとに分けて作る。それまで `ShellEvent::OpenJobEditor` で外の窓へ渡す形のまま）、**終了の流れ**（確認の窓と停止・終了の送信。`AppbarEvent::Exit` は外の窓へ）、**実行中の待ち窓**。実際の窓（Tauri）の置き換えは、手引き §6 のとおり、利用者に確かめてから。
- 気づいた物: 「1時間止める」の「今」は、アプリバーが最後に読み込んだ時刻（読み込みの間隔だけ古いことがある）。**Windows での字体・IME・実描画は未確認**。
- Web との並べ画像: f6189a8 の `tests/ui-compare/gpui-stage8/shots/`（1728×1152 と 1536×864、倍率 1.25）。

## 窓側のつなぎの結果（2.183.0）

- 作った物: `desktop/ui/src/shell.rs` の `Shell`（窓の外枠）。画面どうしは知り合わず、押された物の知らせ（`LogsEvent::Diagnosed`・`DiagnosticEvent::OpenLogin`・`LoginEvent`・`GroupEvent`・`CalendarEvent::EditJob`）を受けるのはここだけ。中身（`Backend`）は裏の糸で呼ぶ。
- 決まり: 小窓は同時に 1 つ（出ている間は後ろを押せない）。保存・取り込みは答えの `ok` で閉じる／断られたら窓は開けたまま、窓の赤い字と知らせに同じ文を出す（`loginAfterSave` と同じ）。答えが返るまでの 2 度目は受け付けない。「Navigator は使わない」は `POST /api/login/decline`（読めなくても閉じる）。グループは `Shell::ask_group(model, on_done)`（`askGroup` と同じに、名前が決まったときの動きを呼び出し側が渡す。キャンセルでは呼ばない）。予定表の「編集」は `ShellEvent::OpenJobEditor(job の id)` で外の窓へ知らせる。小窓が出ている間の知らせは上の中央（Web の `dialog #toast`。`parts::toast_layer_top`）。
- 窓の中でも通す形: 窓つきの試験（`HeadlessAppContext`）で外枠を動かす（`shell::tests`。保存先は試験専用の空のフォルダー。本物の接続情報に触れない）。
- Web との並べ画像: f6189a8 の `tests/ui-compare/gpui-stage7/shots/`（`gpui-*`・`web-*`。1728×1152 と 1536×864、倍率 1.25）。場面は「診断が終わった姿」「保存を断られた姿」「グループの窓」。Web の背面は薄くぼかす（`backdrop-filter: blur(2px)`）が、GPUI は色の重ねだけ。Linux の撮影は IPAGothic で、太字が出ない。
- **今回もつないでいない物**: 対象の編集の窓（GPUI にまだ無い。`OpenJobEditor` を外の窓が受ける形まで）、予定表の「今すぐ」（`CalendarEvent::RunJob`）、アプリバーの押下（`AppbarEvent`）、候補の窓（「候補 N件」）。これらと、実際の窓（Tauri の置き換え。段 5）で `Shell` を使うところが次。**Windows での字体・IME・実描画は未確認**。
- 既存との差（気づいた物。直していない）: 共通の知らせ `parts::toast_layer` は下の中央だが、Web の `#toast` は右下（右 22px・下 68px）。小窓の外の知らせは、この差が残っている。
