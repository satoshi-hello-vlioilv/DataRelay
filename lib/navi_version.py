"""このアプリの版。

ここは処理からも画面からも見られる小さな定数だけ。更新履歴と同梱仕様書は
changelog.toml（navi_changelog.py が読む）にある ―― 3000行余りの読みものなので、それを必要としない経路
（抽出ワーカー）が読み込まずに済むように分けてある。
"""
APP_VERSION='2.179.0'; APP_VERSION_TITLE='期間指定つきの分割も、Rust のワーカーが受け持つようにした（分割の片が、RNE を開いた直後に相対期間を自分で当てる）'; APP_RELEASED_AT='2026-12-15'
BUILD_VERSION=f'{APP_VERSION}-web'
