"""このアプリの版。

ここは処理からも画面からも見られる小さな定数だけ。更新履歴と同梱仕様書は
changelog.toml（navi_changelog.py が読む）にある ―― 3000行余りの読みものなので、それを必要としない経路
（抽出ワーカー）が読み込まずに済むように分けてある。
"""
APP_VERSION='2.131.0'; APP_VERSION_TITLE='公開（隠しファイルへ書き切って差し替える・保留・控え・指紋）を Rust へ移した（まだ呼ばれない部品）'; APP_RELEASED_AT='2026-12-11'
BUILD_VERSION=f'{APP_VERSION}-web'
