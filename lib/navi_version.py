"""このアプリの版。

ここは処理からも画面からも見られる小さな定数だけ。更新履歴と同梱仕様書は
changelog.toml（navi_changelog.py が読む）にある ―― 3000行余りの読みものなので、それを必要としない経路
（抽出ワーカー）が読み込まずに済むように分けてある。
"""
APP_VERSION='2.169.0'; APP_VERSION_TITLE='ふつうの 1 本の実行で、同時出力（主の形式のあと、同じ中間データから残りの形式も作って公開）を Rust のワーカーが受け持つ（既定は Python のまま）'; APP_RELEASED_AT='2026-12-13'
BUILD_VERSION=f'{APP_VERSION}-web'
