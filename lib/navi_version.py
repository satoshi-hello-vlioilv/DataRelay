"""このアプリの版。サーバー（desktop/core/src/version.rs・desktop/server/src/update.rs）と、配る道具（.github/scripts/release.py）が、字として読む。

置き場の版を見分ける決まり（2.0.0 から）がこのファイルを読むので、名前と 1 行目の書き方は変えない。更新履歴は changelog.toml。
"""
APP_VERSION='2.262.0'; APP_VERSION_TITLE='ブラウザーから版を替えられるようにし、アドレスの案内と打ち込みを足した'; APP_RELEASED_AT='2026-12-27'
BUILD_VERSION=f'{APP_VERSION}-web'
