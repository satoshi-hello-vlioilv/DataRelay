"""このアプリの版。

ここは処理からも画面からも見られる小さな定数だけ。更新履歴と同梱仕様書は
changelog.toml（navi_changelog.py が読む）にある ―― 3000行余りの読みものなので、それを必要としない経路
（抽出ワーカー）が読み込まずに済むように分けてある。
"""
APP_VERSION='2.230.0'; APP_VERSION_TITLE='EXCEL・ACCESS の出力の表示・結合・後処理の下読みを、Rust だけで読めるようにした（旧 Python に任せたまま残っていた所の埋め戻し）'; APP_RELEASED_AT='2026-12-23'
BUILD_VERSION=f'{APP_VERSION}-web'
