"""このアプリの版。

ここは処理からも画面からも見られる小さな定数だけ。更新履歴と同梱仕様書は
changelog.toml（navi_changelog.py が読む）にある ―― 3000行余りの読みものなので、それを必要としない経路
（抽出ワーカー）が読み込まずに済むように分けてある。
"""
APP_VERSION='2.199.0'; APP_VERSION_TITLE='配る zip から Python を外した。戻したいときは配る版を前の版へ選び直す（窓が新しいアプリのフォルダーの印を見分ける・旧い exe 向けの目印だけ残す）'; APP_RELEASED_AT='2026-12-17'
BUILD_VERSION=f'{APP_VERSION}-web'
