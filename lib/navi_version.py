"""このアプリの版。

ここは処理からも画面からも見られる小さな定数だけ。更新履歴と同梱仕様書は
changelog.toml（navi_changelog.py が読む）にある ―― 3000行余りの読みものなので、それを必要としない経路
（抽出ワーカー）が読み込まずに済むように分けてある。
"""
APP_VERSION='2.174.0'; APP_VERSION_TITLE='読取マスタ・結合マスタの EXCEL の出し入れ（持ち出し・取り込み）を Rust が受け持つ（既定の動きは変えない）'; APP_RELEASED_AT='2026-12-15'
BUILD_VERSION=f'{APP_VERSION}-web'
