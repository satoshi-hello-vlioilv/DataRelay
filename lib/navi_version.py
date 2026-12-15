"""このアプリの版。

ここは処理からも画面からも見られる小さな定数だけ。更新履歴と同梱仕様書は
changelog.toml（navi_changelog.py が読む）にある ―― 3000行余りの読みものなので、それを必要としない経路
（抽出ワーカー）が読み込まずに済むように分けてある。
"""
APP_VERSION='2.180.0'; APP_VERSION_TITLE='行分割の下調べの標本抽出（種類が 5000 を超える列）を Rust でも Python と同じ標本にする'; APP_RELEASED_AT='2026-12-15'
BUILD_VERSION=f'{APP_VERSION}-web'
