"""このアプリの版。

ここは処理からも画面からも見られる小さな定数だけ。更新履歴と同梱仕様書は
changelog.toml（navi_changelog.py が読む）にある ―― 3000行余りの読みものなので、それを必要としない経路
（抽出ワーカー）が読み込まずに済むように分けてある。
"""
APP_VERSION='2.178.0'; APP_VERSION_TITLE='GPUI 化の第 5 段の一部: ログの絞り込み・消す・その他・監視の小窓、予定表の日付の詳細・停止中のしるし・対象の絞り込み、入力欄に gpui-component を採用'; APP_RELEASED_AT='2026-12-15'
BUILD_VERSION=f'{APP_VERSION}-web'
