"""このアプリの版。

ここは処理からも画面からも見られる小さな定数だけ。更新履歴と同梱仕様書は
changelog.toml（navi_changelog.py が読む）にある ―― 3000行余りの読みものなので、それを必要としない経路
（抽出ワーカー）が読み込まずに済むように分けてある。
"""
APP_VERSION='2.177.0'; APP_VERSION_TITLE='試験機の Python に pip が無いと、部品の導入の試験が落ちる件の原因を突き止め、確かめられない旨を書いて抜けるようにした（製品の動きは変えない）'; APP_RELEASED_AT='2026-12-15'
BUILD_VERSION=f'{APP_VERSION}-web'
