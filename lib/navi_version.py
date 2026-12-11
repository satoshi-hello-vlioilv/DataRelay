"""このアプリの版。

ここは処理からも画面からも見られる小さな定数だけ。更新履歴と同梱仕様書は
changelog.toml（navi_changelog.py が読む）にある ―― 3000行余りの読みものなので、それを必要としない経路
（抽出ワーカー）が読み込まずに済むように分けてある。
"""
APP_VERSION='2.135.0'; APP_VERSION_TITLE='行を分ける軸の割り当てと、実行直前の軸の読み直し（値や期間を片へ配る）を Rust へ移した（まだ呼ばれない部品）'; APP_RELEASED_AT='2026-12-11'
BUILD_VERSION=f'{APP_VERSION}-web'
