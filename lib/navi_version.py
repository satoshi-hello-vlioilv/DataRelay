"""このアプリの版。

ここは処理からも画面からも見られる小さな定数だけ。更新履歴と同梱仕様書は
changelog.toml（navi_changelog.py が読む）にある ―― 3000行余りの読みものなので、それを必要としない経路
（抽出ワーカー）が読み込まずに済むように分けてある。
"""
APP_VERSION='2.214.0'; APP_VERSION_TITLE='ACCESS（accdb）出力が止まったとき、20 分も待たずに止まった段を言って終わるようにした（段ごとの経過を app.log へ・時間の上限・自分が起こした Access の後始末）'; APP_RELEASED_AT='2026-12-18'
BUILD_VERSION=f'{APP_VERSION}-web'
