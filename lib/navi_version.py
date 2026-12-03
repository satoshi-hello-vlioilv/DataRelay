"""このアプリの版。

ここは処理からも画面からも見られる小さな定数だけ。更新履歴と同梱仕様書は
changelog.toml（navi_changelog.py が読む）にある ―― 3000行余りの読みものなので、それを必要としない経路
（抽出ワーカー）が読み込まずに済むように分けてある。
"""
APP_VERSION='2.53.0'; APP_VERSION_TITLE='Python に残っていた版・仕様書の受け口を消した（Rust だけが答える）'; APP_RELEASED_AT='2026-12-03'
BUILD_VERSION=f'{APP_VERSION}-web'
