"""このアプリの版。

ここは処理からも画面からも見られる小さな定数だけ。更新履歴と同梱仕様書は
changelog.toml（navi_changelog.py が読む）にある ―― 3000行余りの読みものなので、それを必要としない経路
（抽出ワーカー）が読み込まずに済むように分けてある。
"""
APP_VERSION='2.197.0'; APP_VERSION_TITLE='窓の既定を「Python が居ない形」に切り替えた。ACCESS の書き出しも既定を Rust にした（戻す環境変数は DATARELAY_PYTHON_MODE=python・DATARELAY_ACCDB=python）'; APP_RELEASED_AT='2026-12-17'
BUILD_VERSION=f'{APP_VERSION}-web'
