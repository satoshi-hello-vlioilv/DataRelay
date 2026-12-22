"""このアプリの版。

ここは処理からも画面からも見られる小さな定数だけ。更新履歴と同梱仕様書は
changelog.toml（navi_changelog.py が読む）にある ―― 3000行余りの読みものなので、それを必要としない経路
（抽出ワーカー）が読み込まずに済むように分けてある。
"""
APP_VERSION='2.226.0'; APP_VERSION_TITLE='新しい版の知らせと配布の画面を LotScope の方式にした（版の横の「更新あり」・裏での取り込み・推奨の版）'; APP_RELEASED_AT='2026-12-22'
BUILD_VERSION=f'{APP_VERSION}-web'
