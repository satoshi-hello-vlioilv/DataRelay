"""このアプリの版。

ここは処理からも画面からも見られる小さな定数だけ。更新履歴と同梱仕様書は
changelog.toml（navi_changelog.py が読む）にある ―― 3000行余りの読みものなので、それを必要としない経路
（抽出ワーカー）が読み込まずに済むように分けてある。
"""
APP_VERSION='2.198.0'; APP_VERSION_TITLE='置き場の既定の設定を新しい PC の最初に当てる手順（defaults_tick）を Rust へ移した。Python が居ない形でも、新しく写した PC に既定が入る'; APP_RELEASED_AT='2026-12-17'
BUILD_VERSION=f'{APP_VERSION}-web'
