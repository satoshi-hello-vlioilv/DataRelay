# Rust の「Python へ回す」分岐の棚卸し（段 6 の最初の一歩・2.188.0）

`migration/PYTHON_REMOVAL.md` の 4 節（A: Python 固有の値）と 9 節の段 6（**A の置き換え**: `Pass` を、Rust が決めた失敗の答えに替える）を進めるための、分岐の数え直しと分け方。
**この版で置き換えたのは 1 か所だけ**（6 節）。ほかは分けただけで、まだ触っていない。段 7（窓から Python を外す）以降は、実機の確認が済むまで進めない。

## 1. 数え直し（`python migration/tools/count_pass.py`）

PYTHON_REMOVAL.md の 0 節の「951 か所」は、説明の行・試験・`Pass` を返す関数の名前の出現を含んでいた。試験の節（`#[cfg(test)]` 以降）と説明の行（`//`）を除き、`Reply::pass()` も足して数え直した。

| 形 | 行数 | 意味 |
|---|---:|---|
| `Err(Pass)` を直接返す | 264 | その場で「Rust では決められない」と返す。理由を知っているのはここ（と書いた人）だけ |
| `.ok_or(Pass)`（無いときに回す） | 218 | 値が無い・取れないときに回す。多くは「鍵が無い」「型が違う」の入り口 |
| `Reply::pass()`（受け口が回す） | 131 | 受け口（`post_xxx`）が `Pass` を受けて Python へ回す所。**上の 2 つの結果であって、別の原因ではない** |
| `map_err(..Pass)`・`=> Pass` など | 170 | 下の関数の失敗を回しに直す所（途中の伝え） |
| `Unsure`（読み方が決まらない値） | 94 | JSON の数・NaN など。`config::Json::Unsure` を `Pass` に直す所が大半 |
| その他の `Pass`（型・use・引数・戻り値の型） | 126 | 分岐ではない（型の名前の出現） |

合計 1003 行（74 ファイル）。**分岐の数ではなく、行の数**（1 本の分岐が複数の行に出る。`Reply::pass()` は `Err(Pass)` の結果）。

### 分からないこと（推測で埋めない）

- **理由の説明が付いた行は 40 行（4.0%）だけ**。残りの 96% は、その分岐がなぜ Python へ回すのかが、コードから機械的には読み取れない（`Pass` は値を持たない型なので、理由は記録にも残らない）。
- 40 行の分け方は 2〜4 節。**ほかの 96% は A（決めた失敗にできる）か B/C か、1 本ずつ読まないと決められない**。
- 実機で実際に回った回数（`FALLBACK_TO_PYTHON … kind=passed` の記録）は、まだ手元に無い。通常の使い方で回っていない分岐かどうかは、それで確かめる（PYTHON_REMOVAL.md の 8 節）。

## 2. (a) 機械的に「決めた失敗の答え」へ置き換えられるもの

Python が**例外で落ちる（Flask の 500）形**。Python と同じ番号（500）を返し、文は Rust が 1 つに決める（Python の例外の文・Flask の HTML の頁は真似られない）。試験は「Python の答えと同じ」ではなく「決めた答え」で固定する（前提として、Python が 500 で落ちることだけを確かめる）。

| 形 | 場所（`desktop/core/src/` のファイル:行。理由が書かれている分） |
|---|---|
| 本文が辞書でない真の値（`.get` で落ちる） | `usersroot.rs`（**この版で置き換えた**）、`places.rs`・`routes.rs`（元から決めた答え。この版で共通の `Reply::body_not_dict()` にまとめた）、`viewer.rs:449`、`rnemaster.rs:244`、`splitdata.rs:73`、`poststeps.rs:471`・`:492`、`config.rs:514` |
| 辞書の鍵にできない値（並び・辞書。unhashable） | `diag.rs:73`・`:158`、`schedule.rs:284` |
| `Path(数)`・`json.loads(数)`・`enumerate(字・数)` など型違い | `diag.rs:321`、`schedule.rs:407`、`writer.rs:377`、`masters.rs:803`・`:811`、`splittrial.rs:559` |
| `IndexError`・0 での割り算 | `splitmerge.rs:234`・`:277`、`rowplan.rs:318`、`axisplan.rs:108` |
| 大きな数を渡して落ちる | `writer.rs:172` |
| 読めないファイルで 500 | `favicon.rs:24` |

**次の置き換えの候補（同じ形が残っている所）**: 「本文が辞書でない真の値」は、本文を読む入口が `body_silent`・`body_json`・`json_or_empty`・`data_of`・各ファイルの自前の読み方に分かれて、14 か所ほどある（`grep -rn '辞書でない' desktop/core/src`）。入口を 1 つにまとめてから置き換えると、1 PR で全部を決められる（今回は `Reply::body_not_dict()` までで止めた）。

## 3. (b) 利用者の判断が要るもの（Python を外すと挙動が変わる）

| 形 | 場所 | 何が変わるか |
|---|---|---|
| 途中まで書いてから Python が落ちる | `masters.rs:875`（新しい名前が重なる → 2 件目の保存で落ちる） | Python は 1 件目を書いたあとで落ちる。Rust が「重なりは書かずに断る」と決めると、書き残しが無くなる（良い方向の変更だが、画面の見え方が変わる） |
| 大きなファイルを丸ごと読まない | `joinplan.rs:449`、`joinrun.rs:142` | 大きさの上限は性能の判断。Python が回しているので、Rust だけでは決められない（上限を決める） |
| SQLite の `?` の数の上限 | `edits.rs:320` | Python の SQLite とは上限が違う。Rust の SQLite の上限で決めてよいかの判断 |
| 辞書の引き当てが決まらない型 | `bundle.rs:129` | どの型が来うるか、実機のデータで確かめてから |

## 4. (c) 今は触れないもの

| 形 | 場所 | 理由 |
|---|---|---|
| 全角・上付き・丸数字などの数字（`isdigit` が真で `int` が落ちる） | `config.rs:899`、`edits.rs:313`、`bundle.rs:200`、`textread.rs:386`、`rnelayout.rs:214` | **日本語の利用者が全角の数字を打つことはありうる**。決めた答えにすると画面の言葉が変わるので、実機の記録で回っているか確かめてから |
| 環境で違う時刻の書き方・パス | `axisplan.rs:149`（`strftime('%Y')` の 0 埋め）、`viewer.rs:293`・`:356`（`Path('')`）、`viewer.rs:151`（`csv.Error`） | Windows の実機でしか確かめられない |
| 64 ビットを超える整数 | `writer.rs:112` | Python も渡せない形。決める前に、実際に出る場面があるかを確かめる |
| 2 の 32 乗行を超える出力 | `rowplan.rs:73` | 乱数の再現が複数語になる（2.180.0 の既知の制限） |
| Python が受け持つ機能（Python を外す前にまず Rust に作る） | `diag.rs:273`・`:293`（`find_nearby_file`）、`postpreview.rs:81`（出力ファイルから読む道） | 置き換えではなく B（機能が無い）。PYTHON_REMOVAL.md の 3 節 |

## 5. (d) 理由が書かれていない 96%

1 本ずつ読んで 2〜4 のどれかに分けるのが次の仕事。**そのための土台として、`Pass` に理由（列挙型）を持たせる**案を 7 節に書いた（まだ作っていない。1000 行ほどを触るので、利用者の判断を仰ぐ）。

## 6. この版で置き換えたもの

- `POST /api/users-root`（`usersroot.rs`）の本文が辞書でない真の値（`[1]`・`"abc"`・`5`・`true`）。**以前**: Rust は Python へ回し、Python が `.get` で落ちて 500（Flask の HTML の頁）。**いま**: Rust が決めた 500（`{"ok": false, "error": "問い合わせの本文が辞書ではありません"}`）を返す。置き場には触らない。
- 文と番号は、元から決めてあった `places.rs`・`routes.rs` の答えと同じ。3 か所が同じ文字を別々に持たないよう、`Reply::body_not_dict()`（`http.rs`）に 1 つにまとめた（挙動は変わらない）。
- 試験: `tests/test_rust_usersroot.py` の `test_non_dict_body_is_a_decided_failure`。前提として Python が同じ本文で 500 になることを確かめ（Python の答えと同じ番号）、Rust の答えは「決めた答え」で固定し、置き場に何も残らないことを Python と並べて確かめる。以前の `test_python_only_bodies` から、この本文の確認だけを外した（ほかの 2 つの形は引き続き回す）。変異（決めた答えを `Err(Pass)` に戻す）で落ちることを確かめた。
- **画面に出る違い**: Flask の HTML の 500 頁が、JSON の 500 になる。画面（`static/app.js` の 6385 行）は `{value: …}`（辞書）しか送らないので、通常の使い方では起きない。起きたときは、HTML だと `.json()` が読めず「変えられませんでした」の既定の言葉、JSON だと `error` の文が出る。

## 7. 次の一歩の案

1. **`Pass` に理由を持たせる**（`Pass` を `Pass(Why)` の列挙型にし、`FALLBACK_TO_PYTHON` の記録に理由を残す）。実機の記録で「通常の使い方で回っていない分岐」が分かるようになる。1000 行ほどを触るので、**まず 1〜2 ファイルで形を決める**。
2. 本文を辞書で読む入口を 1 つにまとめ、「辞書でない真の値」の 14 か所ほどを一度に置き換える（2 節の候補）。
3. (b) の判断（3 節）を利用者に伺う。

## 8. 分け直し（2.189.0）

`python migration/tools/classify_pass.py`（`--list a|b|c|r|?` で一覧）が、字の形の規則で 743 か所（試験と説明の行を除く分岐）を分ける。**規則は粗い。a は「候補」であって、置き換えてよいと決まったものではない**（置き換える前に、Python が同じ入力で落ちることを 1 つずつ試験で確かめる）。

| 分け | 数 | 根拠（一行） |
|---|---|---|
| (a) 決めた失敗の答えの候補 | 96 | 辞書・並び・字でない値を、Python は `.get`・添字・反復で落とす（500）。呼び手（画面）が辞書しか送らないかは、まだ個別に確かめていない |
| (b) 利用者の判断 | 167 | ファイル・SQLite の失敗（`map_err(\|_\| Pass)`）。Python の例外の文（OSError・sqlite3.Error）を Rust は真似られない。文を決めるか、回し続けるかの判断 |
| (c) 今は触らない | 136 | Core が置き場を持たない場面の入口（`bases()`・`program_root()`）、Rust に機能が無い（正規表現の区切り・FULL JOIN・`find_nearby_file`）、全角数字・大きな数・`strftime` など環境で違う細部 |
| 経路の伝え | 35 | `Unsure` を文や JSON に写しているだけの行・型の定義。分岐ではない |
| 分からない | 309 | 規則で言い切れない。1 本ずつ呼び手と Python 側を読む（ファイル別では `schedule.rs`・`config.rs` が各 22、`inspectroutes.rs` 19、`diag.rs` 15 …） |

- 数え方の違い: 3 節までの「1003 行」は `Reply::pass()`（131・分岐の結果）と型名の出現（126）を含む。ここは分岐の行（743）だけ。
- **「分からない」が 41%**。推論で埋めていない。次の版で、ファイルごとに読んで規則を足す（規則の足し方と数は、この道具の出力で見える）。
- (a) 候補の 96 のうち、置き換え済みは 2 か所（`usersroot.rs`・2.188.0、`viewer.rs` の `answer_export_pivot`・2.189.0）。残りの本文の入口は 7 節 2 のとおり、入口を 1 つにしてから一度に置き換える方が、同じ試験を 14 回書くより少なく済む。
- 利用者に伺う (b) の中身: ①ファイル・SQLite の失敗を、決めた文の 500 にしてよいか（画面に出る文が Python の英語の例外文から変わる）、②Python へ回し続ける場合、Python を外す日にその失敗はどうなるか。

### 8-1. この版で置き換えたもの

- `POST /api/data-viewer/export-pivot`（`viewer.rs` の `answer_export_pivot`）の本文が辞書でない真の値。以前は Python へ回り、Python が `data.get` で落ちて 500（Flask の HTML の頁）。以後は `Reply::body_not_dict()` の JSON の 500。
- 試験: `tests/test_rust_viewer.py` の `test_export_pivot_non_dict_body_is_a_decided_failure`。Python が同じ本文で 500 になる前提と、偽の本文（null・0・空の並び）が Python と同じ 400 のままであることを確かめる。元の `Err(Pass)` に戻すと落ちる（確かめ済み）。

## 9. 段 6 の続き（2.192.0）: 本文が辞書でない真の値を、48 の道でまとめて決めた失敗の答えにした

7 節の 2 を実行した。本文を辞書で読む入口が受け口ごとに散らばっていた（14 か所ほど）ので、次の 2 つに 1 つずつまとめた。

- **番人**（`routes.rs` の `DICT_BODY_ROUTES` と `Core::route`）: 表にある道は、受け口に渡す手前で本文を見て、辞書でない真の値（並び・数・字・真）なら `Reply::body_not_dict()`（500）を返す。表の値は `get_json(force=…)` の force（JSON でない Content-Type でも読む道か）。
- **読み方**（`writer::body_object(ask, force)`）: 偽の値・読めない本文は空の辞書。辞書でない真の値は番人が先に答えるので、ここへは来ない（来たら Python へ回す）。`releasepub`・`defaultswrite`・`navidiag`・`variantsroutes`・`rnelayout`・`masters` の 6 つの同じ関数と、`edits`・`config`・`joinplan`・`joinrun`・`defaultsapply` の書き写し 9 か所を、これに置き換えて消した。

### 9-1. 前提の確かめ（Python が同じ入力で必ず落ちるか）

48 の道すべてに、本文 `[1]`・`"abc"`・`5`・`true` を送り、Python が 500 を返すことを `tests/test_rust_nondict.py` で確かめた（表を試験が読むので、表に足した道は自動で確かめられる）。受け口のソース（`lib/navi_web.py`・`app.py`）で、本文の読み取りが他の判定より前にあることも 1 本ずつ読んだ。

表に**入れなかった**道（Python が落ちない、または前提が成り立たない）:

| 道 | Python の答え | 理由 |
|---|---|---|
| `/api/split-trial-batch/stop`・`/api/release/check`・`/api/log/clear`・`/api/log/rotate`・`/api/login/delete`・`/api/join-cache/clear`・`/api/shortcut/decline`・`/api/validate`・`/api/run/cancel`・`/api/retries/cancel` | 200 | 本文を使わない |
| `/api/shortcut/make`・`/api/defaults/save`・`/api/defaults/delete`・`/api/bundle/import`・`/api/run`・`/api/run/<job_id>` | 400 | 辞書でない本文を 400 で断る（番号が違う。別の決め直しになる） |
| `/api/text-layouts` `/api/join-recipes` `/api/m-queries` と各 `/import` | 本文で 500・400・200 が割れる | 同じ道で入力により答えが違う。決めた答え 1 つでは足りない |
| `/api/inspect-task/<kind>` | 500（`column`） | 知らない `<kind>` は 200 を先に返すので、番人は置けない（`/api/inspect-task/all` だけ表に入れた） |
| `/api/login`・`/api/login/import`・`/api/login/decline` | 500（Rust も既に 500） | 既に決めた答えがある（文は別）。今回は触らない |

### 9-2. 試験

`tests/test_rust_nondict.py`: ①前提: 表の全部の道で Python が 4 つの本文に 500、②Rust が決めた 500 と決めた文、③force の印が Python と合う（`Content-Type: text/plain` で、force の道だけ落ちる）、④偽の値（null・0・空の並び・空の字）は決めた答えにしない。表から道を外す・force の印を変えると落ちる（確かめ済み）。

### 9-3. 数

`classify_pass.py`: (a) 96 → 82、全体 743 → 729。`count_pass.py`: 分岐の行 1003 → 988。（本文の入口の複製を消した分。受け口の中の `Err(Pass)` のうち、番人より先に本文を見ない物は残っている。）

### 9-4. 置き換えなかったもの（(a) の残り 82）

未確認のまま、**分からない**。推論で埋めていない。

- 辞書でない**項目**（並びの中の要素・辞書の値）が Python で落ちる形（`diag.rs`・`splittrial.rs`・`writer.rs` の `enumerate`、`defaults.rs` など）: 入力ごとに Python の答え（500・400・正常）が割れる。今回の番人は本文の最上位だけ。
- 辞書の鍵が unhashable・IndexError・ZeroDivision（`diag.rs`・`schedule.rs`・`splitmerge.rs`・`rowplan.rs`・`axisplan.rs`）: Python の落ち方を 1 本ずつ作って確かめる必要がある。次の版。
- (b) は触っていない（利用者の判断待ち）。

## 10. 段 6 の続き（2.196.0）: 本文の項目の形が違うとき（Python が必ず落ちる形）を、15 の道で決めた失敗の答えにした

9 節は本文の最上位（辞書かどうか）まで。ここは、本文は辞書だが**ある項目の形**で Python が落ちる場合。(a)「辞書でない項目」の残りのうち、**道が決まり・Python が入力だけで必ず落ちると確かめられた物**を、同じ番人の形（`routes.rs`）で決めた 500 にした。

### 10-1. 仕組み

- `desktop/core/src/fieldshape.rs`: 項目の形（`Shape`）ごとの「Python が必ず落ちる値」の条件を 1 か所に持つ。偽の値（無い・null・0・空）は既定が使われるので落ちない。
- `routes.rs` の `FIELD_SHAPE_ROUTES`: 道ごとの (項目名, 形)。受け口の手前で、本文の辞書の番人（9 節）の次に当てる。force の別は `DICT_BODY_ROUTES` から借りる（JSON でない種類の本文を読まない道は、落ちない）。
- 決めた文は、項目名つきの 1 つの文（`問い合わせの「項目名」の形が正しくありません`）。Python の例外の文は真似られない。

| 形 | Python の読み方 | 落ちる値（Python が例外） | 落ちない値（決めた答えにしない） |
|---|---|---|---|
| `Dict` | `dict(v or {})` | 字・数・真、要素が長さ 2 でない並び、鍵にできない要素 | 辞書、長さ 2 の並び・2 字の字の並び |
| `HasGet` | `(v or {}).get(…)` | 辞書でない真の値（並びも） | 辞書 |
| `Iter` | `for x in (v or [])` | 数・真 | 字（1 字ずつ）・辞書（鍵）・並び |
| `SetOf` | `set(v or [])` | 数・真、並びの要素に並び・辞書 | 字・辞書・要素が並び・辞書でない並び |
| `Str` | `Path(v)` など | 字でない真の値 | 字 |
| `Int` | `int(v or 既定)` | 並び・辞書、ASCII だけの字で整数に読めない物 | 数・真・読める字。ASCII 以外の字は決めない（Python の `int` が読むかを表で言い切れないため） |

### 10-2. 置いた道（15 の道・17 の項目）

`/api/defaults/remove-items`（names）、`/api/navigator-api/search-roots`・`/scan`（roots）、`/api/log/delete-lines`（lines）、`/api/log/delete-old`（days）、`/api/run-history/delete`（ids）、`/api/alerts/ack`（ids）、`/api/m-query/repeat`（columns）、`/api/post/to-query`（post）、`/api/text-preview`・`/api/text-sniff`（layout）、`/api/join-order`（recipe）、`/api/join-keys`（recipe・index）、`/api/join-preview`（recipe・lines）、`/api/apply-path-suggestion`（candidate）。
どれも、受け口のソースを 1 本ずつ読み、**その項目を読む前に答える枝が無い**（本文を読む前後に `load()` など落ちても 500 になるだけの文しか無い）ことを確かめた。

### 10-3. 試験

`tests/test_rust_fieldshape.py`: ①表と試験の仕様が同じ道・項目・形、②落ちる値で Python が 500、Rust が決めた 500、③偽の値・読める値は決めた答えにならない（Python も 500 にならない。ログを書き換える 2 つの道は、手元の置き場で確かめられないので Rust 側だけ）、④force の別。`fieldshape.rs` の形ごとの条件も Rust の単体で固定。変異（`Iter` が字も落とす）で ③ が落ちることを確かめた。

### 10-4. 数と、置き換えなかったもの

- **分岐の行は 988、(a) は 82 のまま**。番人は受け口の手前に置いただけで、受け口の中の `Err(Pass)` は消していない（並びの対の読み方など、落ちない入力でまだ回す物が残るため）。「決めた失敗にできる入口」が増えただけで、Pass の数は減っていない。
- 決めなかった物（落ちると言い切れない・答えが割れる）:
  - `/api/post/to-query` の `steps` の要素: `dict(要素 or {})` なので、長さ 2 の並びは落ちない。要素ごとの型の判定が要る。
  - `/api/m-query/add-step` の `step`: 例外を受けて、Python の例外の文を入れた 500 を返す道（文を決めると画面の文が変わる）。(b) に近い。
  - 数の項目（`days`・`index`・`lines`）の ASCII 以外の字、巨大な数・無限大（`int(inf)` は別の例外）。
  - 保存済みの設定の中の形（`jobs` の要素が辞書でない等）: 道の本文ではなく置き場の中身で、利用者の操作では起きない。
- **分からない**: 表に入れた道以外の POST・PUT の道で、同じ形の項目があるか。全道を機械で探る試みは、実行に時間がかかる道があり 5 分で止まった（未完）。表に入れた道は、受け口の名前から項目を拾って探した物だけ。
