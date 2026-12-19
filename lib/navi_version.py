"""このアプリの版。

ここは処理からも画面からも見られる小さな定数だけ。更新履歴と同梱仕様書は
changelog.toml（navi_changelog.py が読む）にある ―― 3000行余りの読みものなので、それを必要としない経路
（抽出ワーカー）が読み込まずに済むように分けてある。
"""
APP_VERSION='2.218.0'; APP_VERSION_TITLE='ACCESS 出力で、取り込みの型変換エラーの表（bulk_インポートエラー）ができたら成功にせず失敗として知らせるようにし、列の型と値の種類を app.log に残すようにした（原因は実機でしか確定できない）'; APP_RELEASED_AT='2026-12-19'
BUILD_VERSION=f'{APP_VERSION}-web'
