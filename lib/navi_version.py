"""このアプリの版。

ここは処理からも画面からも見られる小さな定数だけ。更新履歴と同梱仕様書は
changelog.toml（navi_changelog.py が読む）にある ―― 3000行余りの読みものなので、それを必要としない経路
（抽出ワーカー）が読み込まずに済むように分けてある。
"""
APP_VERSION='2.193.0'; APP_VERSION_TITLE='出力形式に Parquet を足した。BI・分析ツールで読めるファイル（.parquet）を、既存の形式と同じく単独でも同時出力でも出せる'; APP_RELEASED_AT='2026-12-16'
BUILD_VERSION=f'{APP_VERSION}-web'
