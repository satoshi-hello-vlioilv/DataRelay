"""このアプリの版。

ここは処理からも画面からも見られる小さな定数だけ。更新履歴と同梱仕様書は
changelog.toml（navi_changelog.py が読む）にある ―― 3000行余りの読みものなので、それを必要としない経路
（抽出ワーカー）が読み込まずに済むように分けてある。
"""
APP_VERSION='2.110.0'; APP_VERSION_TITLE='配布の ZIP を検めて版として置く 3 ルート（inspect・publish・progress）を Rust へ移した'; APP_RELEASED_AT='2026-12-08'
BUILD_VERSION=f'{APP_VERSION}-web'
