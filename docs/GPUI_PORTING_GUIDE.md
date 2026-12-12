# GPUI化の手引き（実装の環境とトラブル事例）

> 2026-12-12 作成。この文書は DefectTrace・LotScope・DataRelay・WaveLog・NLogStudio の 5 つのリポジトリに同じ内容で置いています（元は Claude Doc の同じ題の文書）。直すときは 5 つをそろえてください。
> パスや命令は DefectTrace の例です。ほかのリポジトリでは、そのリポジトリの置き場と命令に読み替えます。

この手引きは、Rust の GPUI で画面を作るときに要る環境（ツールと依存の版・OS ごとの準備・Cargo の設定・窓を出さずに描く仕組み・CI）と、組み立ての途中で起きたトラブルと解き方をまとめたものです。事例は DefectTrace の GPUI 化（版 5.0.0。PR #19 を 2026-12-12 にマージ）と、LotScope の試作から取っています。どの順で進めるか・何を合格とするかは作業ごとの指示に従うので、ここには書きません。

## ツールと依存の版

GPUI はまだ 0.x で、版ごとに使い方が変わりうるので、Rust・GPUI・部品集の版はすべて固定します。手元と CI は同じ版にします。

- **Rust 1.100.1。** GPUI 0.3 系は Rust 1.97 では組めなかった（LotScope の試作）。CI は `dtolnay/rust-toolchain@1.100.1`（components に rustfmt・clippy）、Cargo.toml は `rust-version = "1.100"`。
- **GPUI と部品集（`[dependencies]`）:**

```toml
gpui = { package = "gpui-pre", version = "=0.3.16" }
gpui_platform = { package = "gpui-pre-platform", version = "=0.3.16", default-features = false, features = ["font-kit", "wayland", "x11"] }
gpui-component = "=0.13.0"
gpui-kit-assets = { version = "=0.13.0", default-features = false, features = ["gpui-pre"] }
```

- **窓を出さずに描く道具（`[dev-dependencies]`）:**

```toml
gpui_platform = { package = "gpui-pre-platform", version = "=0.3.16", default-features = false, features = ["font-kit", "wayland", "x11", "test-support"] }
gpui_wgpu = { package = "gpui-pre-wgpu", version = "=0.3.16" }
image = { version = "0.25", default-features = false, features = ["png"] }
```

- `gpui` は crates.io の写し `gpui-pre` を使う。`gpui-component` は日本語の IME が使える入力欄・選ぶ欄・つまみなどの部品集、`gpui-kit-assets` はその部品の絵（入力欄の消す × など）。
- 絵の拡大などで `image` を使うときは、GPUI が使っている物と同じ版（0.25）にそろえると、新しい箱が増えない。

## OS ごとの準備

### Linux（手元・CI）

- **作るための部品:** `libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libx11-xcb-dev libxcb-xkb-dev libvulkan-dev mesa-vulkan-drivers libasound2-dev libfontconfig1-dev libfreetype-dev pkg-config xvfb`
- **画面の無い所で窓を出す:** Xvfb の上で、Vulkan の描き手 lavapipe（`mesa-vulkan-drivers`）を使って描ける。起動は `xvfb-run -a <exe>`。
- **日本語の字:** 撮影には IPA フォント（`fonts-ipafont`）を使う。DefectTrace は環境変数 `DT_UI_FONT` で字を替えられるようにした。

### Windows

- WebView2 は要らない（GPUI が直接描く）。exe のアイコンと版の情報は `embed-resource` で埋め込む。
- `#[cfg(windows)]` のコードは Linux の確かめではコンパイルされない。変えたときは `rustup target add x86_64-pc-windows-msvc` のうえで `cargo clippy --target x86_64-pc-windows-msvc --all-targets -- -D warnings` も通す。
- Windows の手元で組み立てる手順（Visual Studio の部品など）は記録が無く、分からない。DefectTrace は Windows の組み立てを CI に任せている。

## Cargo の設定

```toml
# 試験・開発でも画像の処理は速く。依存（GPUI など）のデバッグ情報は持たない
[profile.dev.package."*"]
opt-level = 3
debug = false

[profile.release]
opt-level = 3
lto = true
codegen-units = 1
strip = true
panic = "abort"
```

- `debug = false` を入れないと、試しの exe が 1 GB を超える（下のトラブル事例）。自分の箱のデバッグ情報は残る。

## 窓を出さずに描く仕組み（撮影・試験）

画面の確かめのために、窓を出さずに描いて PNG にする道具を作ると、手元でも CI でも同じ画面を撮れます。DefectTrace の `desktop/ui/examples/shoot.rs` の作り:

- GPUI の窓を出さない仕組み（HeadlessAppContext）に、上の dev-dependencies（test-support・`gpui-pre-wgpu`）を使う。
- 大きさは「論理の大きさ × 表示倍率」で描く（例: 2160×1440・125% の PC は、論理 1728×1152 を 1.25 倍）。撮る大きさは指示に合わせる。
- 場面ごとに新しい窓で撮り、前の場面の状態を持ち越さない。場面の状態は画面の各ファイルの `scenes()` が作る。
- 窓だけが答えること（更新・配布・ショートカットなど）は、作り物の答え（`examples/fake.json`）で返す。
- 部品の絵（`gpui-kit-assets`）は、窓と撮影の道具の両方に渡す。片方だけだと × などが描かれない。

画面から中身を呼ぶ口を 1 つにして（DefectTrace は `api.rs` の `Backend`。`/api/…` と同じ JSON を HTTP ではなく関数で呼ぶ）、本物の窓は「窓のこと＋中身」、撮影の道具は「作り物の窓＋中身」を渡すと、同じ画面のコードを両方で使える。呼ぶのは裏の糸で、画面の糸を止めない。

## CI の設定

### Linux

1. 上の部品を `apt-get install` する。
2. `dtolnay/rust-toolchain@1.100.1`（rustfmt・clippy）と `Swatinem/rust-cache@v2`（workspaces に Cargo の場所）。
3. `cargo fmt --check` → `cargo build --locked` → `cargo clippy --locked --all-targets -- -D warnings` → `cargo test --locked`。
4. 本物の窓での自己診断: 環境変数（DefectTrace は `DT_SELFTEST=<結果のファイル>`）で起動すると、窓の中から主な操作を流して結果を書いて終わる作りにし、`timeout 240 xvfb-run -a <exe>` で流して結果のファイルを読む。
5. 更新の通しのように窓を開き直す試験も `xvfb-run -a` で流す。

### Windows

- 同じ版の Rust で組み立て、同じ自己診断を流す。PowerShell で結果のファイルができるまで待ち、無ければ失敗にする。
- 配る ZIP もここで作る。
- 走らせる場所を `paths`（例: `desktop/**`・`program/**`）で絞ると、文書だけの変更では走らない。

### 書き方の注意

- 手順の名前に「: 」があると YAML として読めず、CI そのものが動かない。名前は引用符で囲む。日本語の手順名では特に注意。
- 結果は終了コードと「test result」の行で読む。最後の 1 行だけで判断しない。

## 構築時のトラブル事例と解き方

### 環境・組み立て・CI

| 起きたこと | 原因 | 解き方 |
| --- | --- | --- |
| GPUI 0.3 系が組めない | Rust 1.97 は古い（LotScope の試作） | Rust 1.100.1 に固定し、手元と CI を同じ版にする |
| Linux で窓が出ない | `gpui_platform` に x11 が無い（試作） | features に x11・wayland・font-kit を入れる |
| CI で字の仕組みが組めない | fontconfig・freetype が無い | `libfontconfig1-dev libfreetype-dev pkg-config` を入れる |
| CI が動いていなかった | 手順の名前の「: 」で YAML が読めない | 名前を引用符で囲む |
| 入力欄の × などの絵が出ない | 部品の絵を渡していない | `gpui-kit-assets` を窓と撮影の道具の両方に渡す |
| 試しの exe が 1 GB を超え、更新の通しで ZIP の上限に掛かる | 依存のデバッグ情報 | `[profile.dev.package."*"] debug = false` |
| 1 つだけ起動のせいで、更新の通しが 5 回中 3 回落ちる（壊れた版から戻して開き直した窓が消える） | 前の窓が印を握ったまま、次の窓が先に起きる | 終わる前に印を手放し、渡されて開いた窓は印が空くまで最大 15 秒待つ。直した後は 6 回中 6 回通った |

### 画面の描き方

Web の画面（HTML・CSS）から移すときに起きた崩れです。

| 起きたこと | 原因 | 解き方 |
| --- | --- | --- |
| 狭い幅で、札がボタンに食い込む・行が語の途中で割れる・ブロックの下が切れる | 縮み方の決まりが部品ごとにばらばら | ブロックの枠で一律に「収まらなければ中を縦に送る」。帯・見出しは縮む順を決めた共通の書き方（Squeeze）にし、字は「…」で縮め、ボタンは縮めず、閉じる × は必ず残す |
| 絵と、その上に描く印（測った枠など）がずれ、狭い幅で絵が枠からはみ出す | 絵と印を別々の座標・倍率で描いた | 絵と印を同じ板に、同じ位置・倍率で描く |
| 送りの棒が中身に被る／常に棒の幅を取ると字が切れる | CSS の `overflow:auto` と違う決まりにした | はみ出すときだけ棒の幅を取る共通部品（vbar_auto）を作る |
| 右寄せの札が約 10px 余計に幅を取り、字が先に削られる | 字と札の間に詰め物を挟んだ | 札のまとまりを `ml_auto` で右へ寄せる（CSS の `margin-left:auto` と同じ意味） |
| 狭い欄で字が先に切れる | GPUI の行は Web より余りが少ない（Web は約 28px あった） | 余白・間を元の数に合わせ、縮めてよい字の順を決める（時刻は縮めない など） |
| 拡大した絵がぼけ、画素の形が変わる | 補間して引き伸ばした | 最近傍で引き伸ばす（`image` の Frame） |
| 欄の下が空く | 欄の高さの重みの和が 1 未満 | 重みは足して 1 になるよう正規化する |

CSS の配置の決まり（`overflow:auto`・`margin-left:auto`・字の大きさ・余白）は、見た目で合わせず、GPUI の同じ意味の書き方に 1 対 1 で写すと、崩れが繰り返さない。

### Web の画面からの引き継ぎ

- **PC に覚えていた設定:** WebView2 の画面は localStorage（DefectTrace は `%LOCALAPPDATA%\local.defecttrace.desktop\EBWebView`、中身は LevelDB）に表示列・欄の幅などを覚えていた。読むだけの読み手（`desktop/src/webstore.rs`）を作り、初めての起動で 1 回だけ新しい置き場（`%LOCALAPPDATA%\DefectTrace\ui-prefs.json`）へ移した。名前が変わった覚えは読み替える。本物の LevelDB で試した。
- **Tauri・WebView を外すとき:** 古い版が配る形を見分ける目印（DefectTrace は `program/app/static/index.html`）があれば、HTML・JS を外しても目印は消さない。

## 確かめられなかった点

- **利用者の PC（Windows）での動き。** 速さ・見た目・設定の引き継ぎは、まだ実機で確かめていない。配る ZIP もまだ作っていない。
- **Windows の手元での組み立て手順。** 記録が無く分からない（CI だけで組んでいる）。
- **macOS。** 試していないので分からない。
- **GPUI の新しい版。** 0.3.16・部品集 0.13.0 より新しい版で同じ設定が通るかは分からない。

## 出典

- DefectTrace の main（3a70fb1）: `desktop/ui/Cargo.toml`・`desktop/Cargo.toml`・`desktop/ui/examples/shoot.rs`・`desktop/ui/src/api.rs`・`desktop/src/webstore.rs`・`.github/workflows/ci.yml`・`desktop.yml`・`CLAUDE.md`
- 作業ブランチ claude/jolly-bell-kf6pfv のコミット（dae6813 から a19f6a0。特に cf51568〈字の部品〉・13a3dc1〈YAML〉・39deded〈1 つだけ起動〉・29b7329〈縮み方の共通化〉・f95e17e〈vbar_auto〉）
- DefectTrace の [PR #19](https://github.com/satoshi-hello-vlioilv/DefectTrace/pull/19)（2026-12-12 マージ）
- LotScope のロットの流れを GPUI で試作した記録（Rust の版・x11・Xvfb と lavapipe）
