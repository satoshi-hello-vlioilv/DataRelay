"""このアプリの版。

ここは処理からも画面からも見られる小さな定数だけ。更新履歴と同梱仕様書は
changelog.toml（navi_changelog.py が読む）にある ―― 3000行余りの読みものなので、それを必要としない経路
（抽出ワーカー）が読み込まずに済むように分けてある。
"""
APP_VERSION='2.166.0'; APP_VERSION_TITLE='手元の対象の「結合」と「クエリ」を Rust のワーカーで流せるようにした（既定は Python のまま。DATARELAY_LOCAL_WORKER=rust のときだけ）'; APP_RELEASED_AT='2026-12-13'
BUILD_VERSION=f'{APP_VERSION}-web'
