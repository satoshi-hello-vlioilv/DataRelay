"""このアプリの版。

ここは処理からも画面からも見られる小さな定数だけ。更新履歴と同梱仕様書は
changelog.toml（navi_changelog.py が読む）にある ―― 3000行余りの読みものなので、それを必要としない経路
（抽出ワーカー）が読み込まずに済むように分けてある。
"""
APP_VERSION='2.141.0'; APP_VERSION_TITLE='値ごとに並列で分けて出す回も、Rust のワーカーが値ごとの子のワーカーを起こして取れるようにした（DATARELAY_JOB_WORKER=rust の申し出をした PC だけ）'; APP_RELEASED_AT='2026-12-12'
BUILD_VERSION=f'{APP_VERSION}-web'
