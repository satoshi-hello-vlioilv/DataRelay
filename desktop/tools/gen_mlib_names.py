"""M の標準関数・定数の名前の一覧（lib/navi_mlib.py の library()）と、名前空間の一覧（navi_m._namespaces）を、
Rust の表（desktop/core/src/mlang/libnames.rs）として書き出す。

Rust の評価器は、まだ移していない標準の関数を呼ばれたら Python に回す（Unsupported）。そのために「Python にある名前」の一覧が要る。
名前を足したり消したりしたら、この表を作り直す（tests/test_rust_mlib.py が、いまの Python と同じかを見張る）。
使い方（リポジトリの直下から）: python3.12 desktop/tools/gen_mlib_names.py
"""
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent.parent
sys.path.insert(0, str(ROOT / 'lib'))
import navi_m  # noqa: E402
import navi_mlib  # noqa: E402

OUT = ROOT / 'desktop' / 'core' / 'src' / 'mlang' / 'libnames.rs'


def table(name, doc, items):
    lines = [f'/// {doc}', f'pub const {name}: &[&str] = &[']
    row = []
    for x in items:
        row.append('"' + x.replace('\\', '\\\\').replace('"', '\\"') + '"')
        if len(row) == 6:
            lines.append('    ' + ', '.join(row) + ',')
            row = []
    if row:
        lines.append('    ' + ', '.join(row) + ',')
    lines.append('];\n')
    return '\n'.join(lines)


def main():
    names = sorted(navi_mlib.library())
    spaces = sorted(navi_m._namespaces())
    text = '\n'.join([
        '//! 生成物（desktop/tools/gen_mlib_names.py）。手で直さない。Python の M の標準の関数・定数の名前と、名前空間の一覧。\n',
        table('LIBRARY_NAMES', 'navi_mlib.library() の名前（関数・定数・型。並びは文字の順）', names),
        table('NAMESPACES', 'navi_m._namespaces()（「関数「…」はこのアプリではまだ使えません」と言う名前空間）', spaces),
    ])
    OUT.write_text(text, encoding='utf-8', newline='\n')
    print(OUT, len(names), len(spaces), file=sys.stderr)


main()
