"""このアプリの版。

ここは処理からも画面からも見られる小さな定数だけ。更新履歴と同梱仕様書は
changelog.toml（navi_changelog.py が読む）にある ―― 3000行余りの読みものなので、それを必要としない経路
（抽出ワーカー）が読み込まずに済むように分けてある。
"""
APP_VERSION='2.171.0'; APP_VERSION_TITLE='EXCEL の出力の見出しの読み取りと、集計表の EXCEL への書き出しを Rust が受け持つ（既定の動きは変えない）'; APP_RELEASED_AT='2026-12-13'
BUILD_VERSION=f'{APP_VERSION}-web'
