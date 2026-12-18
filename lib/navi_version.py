"""このアプリの版。

ここは処理からも画面からも見られる小さな定数だけ。更新履歴と同梱仕様書は
changelog.toml（navi_changelog.py が読む）にある ―― 3000行余りの読みものなので、それを必要としない経路
（抽出ワーカー）が読み込まずに済むように分けてある。
"""
APP_VERSION='2.208.0'; APP_VERSION_TITLE='段 9b の直し: 写し取った Python の答えから、作業フォルダーの絶対パスを取り除いた（試験の直し。画面と動きは変えていない）'; APP_RELEASED_AT='2026-12-18'
BUILD_VERSION=f'{APP_VERSION}-web'
