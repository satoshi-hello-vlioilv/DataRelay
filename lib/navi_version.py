"""このアプリの版。サーバー（desktop/core/src/version.rs・desktop/server/src/update.rs）と、配る道具（.github/scripts/release.py）が、字として読む。

置き場の版を見分ける決まり（2.0.0 から）がこのファイルを読むので、名前と 1 行目の書き方は変えない。更新履歴は changelog.toml。
"""
APP_VERSION='2.259.0'; APP_VERSION_TITLE='デスクトップ版だけの画面と受け口を片づけた'; APP_RELEASED_AT='2026-12-26'
BUILD_VERSION=f'{APP_VERSION}-web'
