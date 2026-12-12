"""このアプリの版。

ここは処理からも画面からも見られる小さな定数だけ。更新履歴と同梱仕様書は
changelog.toml（navi_changelog.py が読む）にある ―― 3000行余りの読みものなので、それを必要としない経路
（抽出ワーカー）が読み込まずに済むように分けてある。
"""
APP_VERSION='2.149.0'; APP_VERSION_TITLE='常駐の理由（GET /api/residency）と、裏で走っているもの（GET /api/background-tasks）を、Rust の中身が答えるようにした'; APP_RELEASED_AT='2026-12-12'
BUILD_VERSION=f'{APP_VERSION}-web'
