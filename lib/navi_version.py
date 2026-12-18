"""このアプリの版。

ここは処理からも画面からも見られる小さな定数だけ。更新履歴と同梱仕様書は
changelog.toml（navi_changelog.py が読む）にある ―― 3000行余りの読みものなので、それを必要としない経路
（抽出ワーカー）が読み込まずに済むように分けてある。
"""
APP_VERSION='2.207.0'; APP_VERSION_TITLE='ACCESS 出力の既定の道を、Python が実機で動かしていた道（Access 本体を起こす DAO）にした。使えないときだけ、これまでの ADO へ自動で後退する'; APP_RELEASED_AT='2026-12-18'
BUILD_VERSION=f'{APP_VERSION}-web'
