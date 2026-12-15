"""このアプリの版。

ここは処理からも画面からも見られる小さな定数だけ。更新履歴と同梱仕様書は
changelog.toml（navi_changelog.py が読む）にある ―― 3000行余りの読みものなので、それを必要としない経路
（抽出ワーカー）が読み込まずに済むように分けてある。
"""
APP_VERSION='2.173.0'; APP_VERSION_TITLE='分割で取る対象を、Rust のワーカーが受け持てるようにする（片を同時に動かして 1 本へ結合し、失敗したら分割なしでやり直す）'; APP_RELEASED_AT='2026-12-15'
BUILD_VERSION=f'{APP_VERSION}-web'
