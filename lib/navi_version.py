"""このアプリの版。

ここは処理からも画面からも見られる小さな定数だけ。更新履歴と同梱仕様書は
changelog.toml（navi_changelog.py が読む）にある ―― 3000行余りの読みものなので、それを必要としない経路
（抽出ワーカー）が読み込まずに済むように分けてある。
"""
APP_VERSION='2.195.0'; APP_VERSION_TITLE='並列ラインが同時に起きても、設定の手元の写しを整える手順が「database is locked」で失敗せず、使用中の写しを取り上げない'; APP_RELEASED_AT='2026-12-17'
BUILD_VERSION=f'{APP_VERSION}-web'
