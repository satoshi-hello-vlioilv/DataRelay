"""このアプリの版。

ここは処理からも画面からも見られる小さな定数だけ。更新履歴と同梱仕様書は
changelog.toml（navi_changelog.py が読む）にある ―― 3000行余りの読みものなので、それを必要としない経路
（抽出ワーカー）が読み込まずに済むように分けてある。
"""
APP_VERSION='2.172.0'; APP_VERSION_TITLE='GPUI 化の第 4 段として、アプリバー（右の実行の状態・自動実行の停止・失敗の知らせ・終了ほか）を Web と 1:1 で描く'; APP_RELEASED_AT='2026-12-13'
BUILD_VERSION=f'{APP_VERSION}-web'
