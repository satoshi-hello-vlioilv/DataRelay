"""Python の文字の判定（str.isalpha など）を、Rust の表（desktop/core/src/pychar_tables.rs）として書き出す。

M 言語の字句解析（desktop/core/src/mlang/lex.rs）が、Python の navi_m.tokenize と同じ字の仕分けをするための表。
Rust 標準の char::is_alphabetic などは、Python の isalpha と対象の範囲が違う（Unicode の性質が別）ので使わない。
Unicode の版は、この表を作った Python のもの（pychar_tables.rs の先頭に書く）。
使い方（リポジトリの直下から）: python3.12 desktop/tools/gen_pychar.py（配る Python と CI の版。Unicode の版がずれると突き合わせの試験が割れる）
"""
import sys
import unicodedata
from pathlib import Path

OUT = Path(__file__).resolve().parent.parent / 'core' / 'src' / 'pychar_tables.rs'
SURR = range(0xD800, 0xE000)


def cps():
    for cp in range(0x110000):
        if cp not in SURR:
            yield cp


def ranges(pred):
    out, start, prev = [], None, None
    for cp in cps():
        if pred(chr(cp)):
            if start is None:
                start = cp
            prev = cp
        elif start is not None:
            out.append((start, prev))
            start = None
    if start is not None:
        out.append((start, prev))
    return out


def digit_runs():
    """isdigit の字 → NFKC のあとに int() が読む1つの数字の値。連続して1ずつ増えるところをまとめる。"""
    items = []
    for cp in cps():
        c = chr(cp)
        if not c.isdigit():
            continue
        n = unicodedata.normalize('NFKC', c)
        if len(n) != 1:
            continue            # ⑴ のように (1) になる字。int() は読めない（ValueError）。表に入れない
        try:
            v = int(n)
        except ValueError:
            continue            # int() が読めない（Python では ValueError）。表に入れない
        if not 0 <= v <= 9:
            raise SystemExit(f'1桁でない数字: U+{cp:04X}')
        items.append((cp, v))
    runs = []
    for cp, v in items:
        if runs and cp == runs[-1][1] + 1 and v == runs[-1][2] + (cp - runs[-1][0]):
            runs[-1][1] = cp
        else:
            runs.append([cp, cp, v])
    return [tuple(r) for r in runs]


def emit(name, doc, rs, third=False):
    ty = '(u32, u32, u8)' if third else '(u32, u32)'
    lines = [f'/// {doc}', f'pub const {name}: &[{ty}] = &[']
    row = []
    for r in rs:
        row.append('(' + ', '.join(str(x) for x in r) + ')')
        if len(row) == 6:
            lines.append('    ' + ', '.join(row) + ',')
            row = []
    if row:
        lines.append('    ' + ', '.join(row) + ',')
    lines.append('];\n')
    return '\n'.join(lines)


def main():
    cat_extra = ('Mn', 'Mc', 'Pc', 'Cf')
    parts = [
        '//! 生成物（desktop/tools/gen_pychar.py）。手で直さない。Python の str.isalpha などと同じ字の仕分けの表。\n',
        f'/// 表を作った Python の Unicode の版。\npub const UNICODE_VERSION: &str = "{unicodedata.unidata_version}";\n',
        emit('ALPHA', 'str.isalpha()', ranges(str.isalpha)),
        emit('DIGIT', 'str.isdigit()', ranges(str.isdigit)),
        emit('DECIMAL', 'str.isdecimal()', ranges(str.isdecimal)),
        emit('NUMERIC', 'str.isnumeric()', ranges(str.isnumeric)),
        emit('SPACE', 'str.isspace()', ranges(str.isspace)),
        emit('ID_EXTRA', 'unicodedata.category が Mn・Mc・Pc・Cf', ranges(lambda c: unicodedata.category(c) in cat_extra)),
        emit('UNASSIGNED', 'unicodedata.category が Cn（この版で割り当てが無い。新しい版の Python との突き合わせでは除く）', ranges(lambda c: unicodedata.category(c) == 'Cn')),
        emit('DIGIT_VALUE', 'isdigit の字を NFKC にして int() が読む値（開始・終了・開始の値。1ずつ増える連なり）', digit_runs(), third=True),
    ]
    OUT.write_text('\n'.join(parts), encoding='utf-8', newline='\n')
    print(OUT, OUT.stat().st_size, 'bytes', file=sys.stderr)


main()
