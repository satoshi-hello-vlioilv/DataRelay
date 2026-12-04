"""このアプリの版。

ここは処理からも画面からも見られる小さな定数だけ。更新履歴と同梱仕様書は
changelog.toml（navi_changelog.py が読む）にある ―― 3000行余りの読みものなので、それを必要としない経路
（抽出ワーカー）が読み込まずに済むように分けてある。
"""
APP_VERSION='2.70.0'; APP_VERSION_TITLE='M の列の型の変換（Table.TransformColumnTypes）と型の名前（Int64.Type など）を Rust に用意した（まだ使っていない）'; APP_RELEASED_AT='2026-12-04'
BUILD_VERSION=f'{APP_VERSION}-web'
