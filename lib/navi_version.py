"""このアプリの版。

ここは処理からも画面からも見られる小さな定数だけ。更新履歴と同梱仕様書は
changelog.toml（navi_changelog.py が読む）にある ―― 3000行余りの読みものなので、それを必要としない経路
（抽出ワーカー）が読み込まずに済むように分けてある。
"""
APP_VERSION='2.201.0'; APP_VERSION_TITLE='出力形式の既定を Parquet にし、並びを Parquet・SQLite3・TXT・CSV・EXCEL・ACCESS にそろえ、データビューワーで Parquet を読めるようにした'; APP_RELEASED_AT='2026-12-18'
BUILD_VERSION=f'{APP_VERSION}-web'
