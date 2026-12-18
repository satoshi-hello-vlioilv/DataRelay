"""このアプリの版。

ここは処理からも画面からも見られる小さな定数だけ。更新履歴と同梱仕様書は
changelog.toml（navi_changelog.py が読む）にある ―― 3000行余りの読みものなので、それを必要としない経路
（抽出ワーカー）が読み込まずに済むように分けてある。
"""
APP_VERSION='2.203.0'; APP_VERSION_TITLE='実機チェックを強化した（ジョブや DLL の読み込みが失敗したら「問題あり」と出す。Python を使わず、同梱の確認用のジョブ・DLL・記録の失敗の行を確かめる）'; APP_RELEASED_AT='2026-12-18'
BUILD_VERSION=f'{APP_VERSION}-web'
