# 要らなくなったファイルの片づけ（棚卸し）

2.161.0。リポジトリが追跡している 470 ファイルを調べ、「もう要らない」と**証拠で言える**ものだけを消した。
基準は「どこからも参照されていないこと」。Python 側（`app.py`・`lib/`・`sidecar.py`・`static/`・`templates/`・`config/`・`tests/`・`.github/`・`install_local.cmd`・配る zip を作る `.github/scripts/release.py`）はまだ動いているので、消さない。迷うものは消さずに「利用者が決める」に書いた。

## 1. 調べ方

- 参照の証拠は `git grep`（コード・設定・workflow・試験・文書・`install_local.cmd`・`release.py` の zip 対象）。
- `.gitignore` が既に除いている物（`__pycache__/`・`*.pyc`・設定・exe）の追跡漏れを調べた（`__pycache__`・`.pyc`・`.log`・`.bak`・`.orig`・`.tmp` の追跡は 0 件）。
- Rust は全 `.rs` が `mod` で宣言されているか、bin の入口であることを確かめた（宣言の無いファイルは 0）。
- Rust の `pub fn` 1079 個（`desktop/core/src`・`desktop/src`・`desktop/fakenavi/src`）を、定義以外に 1 回も現れない名前で絞った → 1 件。
- 分からないこと: Python の未使用コード（関数・変数）は調べていない（vulture などの道具がこの環境に入っていない）。また、今回はファイルの片づけで、Python の関数の削除はしていない。

## 2. 消したもの

| 対象 | 大きさ | 参照の証拠 | 判定 |
|---|---|---|---|
| `desktop/core/src/paths.rs` の `Bases::detect`（関数 1 つ。ファイルではなくコード 13 行） | 13 行 | 定義の 1 か所以外に、`desktop/` の全 `.rs`・試験・文書のどこにも `Bases::detect`／`paths::detect` が無い。`cargo build`・`clippy -D warnings`・`cargo test` が通る | 消す |

## 3. 残すもの（参照が見つかった・まだ使っている）

| 対象 | 大きさ | 参照の証拠 | 判定 |
|---|---|---|---|
| `docs/SHARED_READ.md` | 5.8 KB | `localcopy.rs`・`publish.rs`・`lib/navi_*.py` のコメントが参照 | 残す |
| `docs/GPUI_PORTING_GUIDE.md` | 12 KB | GPUI 化の手引き。この先の作業で使う | 残す |
| `config/docs/Navigator_API.md` | 60 KB | `tests/test_rust_core_only.py`・`tests/test_save_repeat.py`・changelog が参照 | 残す |
| `migration/FEASIBILITY.md`・`PYTHON_REMOVAL.md` | 216 KB・21 KB | 移行の記録。毎 PR で更新している | 残す |
| `migration/SHADOW_GUIDE.md` | 4 KB | `desktop/tools/shadow_on.cmd`・`shadow_off.cmd`・`PYTHON_REMOVAL.md` が参照（実機の手順書） | 残す |
| `desktop/splash/index.html` | 8.9 KB | `main.rs`・`release.rs`・`router.rs`・`releasepub.rs` が参照 | 残す |
| `static/viewer-model.js` | 24 KB | `static/app.js`・`templates/index.html`・試験が参照 | 残す |
| `static/favicon.svg`・`favicon.ico` | — | `templates/index.html`・`tests/test_rust_favicon.py` | 残す |
| `desktop/tools/gen_casefold.py`・`gen_mlib_names.py`・`gen_pychar.py` | 2〜4 KB | Rust の表を作る道具。Rust の生成物のコメントと試験が参照 | 残す |
| `desktop/tools/shadow_on.cmd`・`shadow_off.cmd`・`fallback_report.py`・`clippy-windows.sh` | — | CLAUDE.md・`SHADOW_GUIDE.md` が参照 | 残す |
| `samples/*`（14 ファイル） | — | 全部が試験・`samples/README.md`・既定の取り込みから参照。配る zip には入らない（`tests/test_package.py` の `NOT_SHIPPED`） | 残す |
| `config/README.md`・`config/requirements.txt` | — | workflow・README・`locate.rs`・`main.rs`・`selftest.js` が参照 | 残す |
| `config/app_settings.template.sqlite3` | 64 KB | 設定の雛形。起動時に複製 | 残す |
| `assets/empty.accdb` | 272 KB | ACCESS 出力の雛形 | 残す |
| `config/NAVIAP/*/SymNaviA.dll`（4 つ） | — | `app.py`・`config.rs`・`naviscan.rs`・`diagworker.rs`・雛形 DB が参照 | 残す |
| `desktop/icons/icon.ico`・`icon.png` | 29 KB（png） | `icon.png` の参照は `desktop/tauri.conf.json` だけ。窓（Tauri）を外す段（GPUI 化）まで残す | 残す |
| `lib/*.py`（42 ファイル）・`app.py`・`sidecar.py`・`templates/`・`static/` | — | 全モジュールが `app.py`／`sidecar.py`／他の `lib` から import されている（最小でも 1 か所）。Python を外す段 7・8（`PYTHON_REMOVAL.md` 9 節）まで残す | 残す |
| `desktop/` の全 `.rs` | — | `mod` で宣言済み（`navi/cat.rs`・`cp.rs`・`di.rs` は `navi.rs:788-790`、`bin/datarelay-core.rs` は bin の入口） | 残す |
| `tests/fixtures/cast_date.RNE`・`cond_date.RNE`（29 KB ほか） | — | `tests/test_cond_period.py` が使う | 残す |
| `tests/parity/accdb_types.json`・`cases.json` | — | `accdb.rs`・`tests/test_rust_accdb.py`・`test_rust_parity.py`・`test_rust_serve.py`・`routes.rs` が参照 | 残す |
| `tests/ui-proposals/`（53 ファイル） | — | CLAUDE.md の 3 が定める改良案の記録（`app.py`・`static/app.js` のコメントも参照）。`.js`／`.json` の対 | 残す |

## 4. 利用者が決めるもの

| 対象 | 大きさ | 事情 | 提案 |
|---|---|---|---|
| `tests/ui-proposals/2026-10-variant-publish.py`（13.5 KB）・`...-proto.py`（4 KB）・`2026-10-variant-publish.json`（23 KB。`.js` の対が無い） | 計 41 KB | 記録の形が他（`.js`+`.json`）と違い、`app.py:4127` のコメントが「案の比べ方」として名前だけ参照している。unittest は集めない（`test_` が無い） | 記録として残すのが無難。消すなら `app.py:4127` のコメントも直す |
| `/home/user/DataRelay` 直下の `Config/`・`__pycache__/` | — | リポジトリの外（`.gitignore` 済みで追跡されていない）。手元だけの物 | この PR の範囲外。手元で消してよいかは利用者が決める |

## 5. 試験ファイルの棚卸し（試験の件数: 消す前 1030 → 消した後 1030（unittest が実際に流した件数。`def test` の数は 1017 で、サブテストなどの差））

`tests/` の `test_*.py` は 150 ファイル・1030 件（unittest の実行数。`def test…` の行は 1017）。次の 4 つの基準で調べた結果、**消してよい試験は見つからなかった**。

| 基準 | 調べ方 | 結果 |
|---|---|---|
| (a) 重複 | 150 ファイルの全試験メソッドの本文（空白を除く、150 字超）を突き合わせ | 同じ本文の試験は 0 組 |
| (b) この PR で消す物だけを試験する試験 | 消したのは `Bases::detect` だけ。これを呼ぶ試験は無い（`git grep` 0 件） | 0 件 |
| (c) 使われない試験データ・補助 | `tests/` 直下は `__init__.py`・`fixtures/`・`parity/`・`ui-proposals/` のみ。`fixtures`・`parity` の各ファイルは試験が参照（3 節） | 0 件 |
| (d) 常に skip される試験 | skip 条件 17 か所を確かめた（下） | 0 件 |

(d) の skip 条件（どれも、どこかの環境では動く）:

- Windows の CI でだけ動く: `test_release.py:366`（pywin32）、`test_rust_login.py:225`・`test_secret.py:98`（win32）、`test_rust_inspectroutes.py:175,323,373`・`test_rust_variantscount.py:203`・`test_rust_shortcut.py:164`（nt）。
- Linux でだけ動く: `test_rust_inspectrun.py:116`（nt では skip）、`test_period_point.py:73`（linux か win32 なら動く）。
- 道具があれば動く: `test_brand.py:50`（Pillow）、`test_rust_mxlsx.py:579,590,601`（xlsxwriter・LibreOffice）、`test_security.py:205`（node）、`test_rust_mfiles.py:167`・`test_rust_naviscan.py:178`・`test_rust_releasedir.py:58`（環境による条件）。
- Linux の手元は `skipped=10`。どれも Windows の CI か道具のある環境で動くため、消さない。

なお `test_rust_*.py`・`tests/parity/` は、Rust が Python と同じ答えかを確かめる**唯一の証拠**なので、今回は対象外。固める案は `PYTHON_REMOVAL.md` の 11 節に書いた。

## 6. 結論

- 消したもの: `Bases::detect`（コード 13 行）だけ。**ファイルの削除は 0、試験の削除は 0。**
- 追跡中のファイルはどれも、まだどこかから参照されている。大きく減らせるのは Python を外す段（`PYTHON_REMOVAL.md` 9 節の 7・8・9）で、そのときは `app.py`・`lib/`・`sidecar.py`・`static/`・`templates/` と、Python との突き合わせ試験をまとめて消せる。
