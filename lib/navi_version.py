"""このアプリの版。

ここは処理からも画面からも見られる小さな定数だけ。更新履歴と同梱仕様書は
changelog.toml（navi_changelog.py が読む）にある ―― 3000行余りの読みものなので、それを必要としない経路
（抽出ワーカー）が読み込まずに済むように分けてある。
"""
APP_VERSION='2.116.0'; APP_VERSION_TITLE='Windows で「D:/data/a.csv」のようにスラッシュで書いた絶対パスを、名前だけと誤って読んでいた誤りを直した'; APP_RELEASED_AT='2026-12-09'
BUILD_VERSION=f'{APP_VERSION}-web'
