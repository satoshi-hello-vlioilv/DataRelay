"""このアプリの版。

ここは処理からも画面からも見られる小さな定数だけ。更新履歴と同梱仕様書は
changelog.toml（navi_changelog.py が読む）にある ―― 3000行余りの読みものなので、それを必要としない経路
（抽出ワーカー）が読み込まずに済むように分けてある。
"""
APP_VERSION='2.176.0'; APP_VERSION_TITLE='ワーカーの既定を Rust に切り替える（DATARELAY_*_WORKER は未指定なら Rust、=python で Python へ戻す。ACCESS の書き出しは既定のまま Python）'; APP_RELEASED_AT='2026-12-15'
BUILD_VERSION=f'{APP_VERSION}-web'
