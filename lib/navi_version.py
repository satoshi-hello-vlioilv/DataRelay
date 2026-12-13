"""このアプリの版。

ここは処理からも画面からも見られる小さな定数だけ。更新履歴と同梱仕様書は
changelog.toml（navi_changelog.py が読む）にある ―― 3000行余りの読みものなので、それを必要としない経路
（抽出ワーカー）が読み込まずに済むように分けてある。
"""
APP_VERSION='2.168.0'; APP_VERSION_TITLE='ログと予定表を GPUI へ移した（GPUI 化の段 3。実行の記録と予定表を Web と 1:1 で描き、待ちの輪を回し、閉じる × を窓につないだ）'; APP_RELEASED_AT='2026-12-13'
BUILD_VERSION=f'{APP_VERSION}-web'
