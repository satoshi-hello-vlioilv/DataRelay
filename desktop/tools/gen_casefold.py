"""Python の str.casefold() を、Rust の表（desktop/core/src/casefold_tables.rs）として書き出す。

M の「大文字小文字を無視する」比べ方（Comparer.OrdinalIgnoreCase・IgnoreCase を名前に含む比べ方・List.Contains などの ci）が、Python の casefold と同じにするための表。
Rust 標準の to_lowercase は casefold と違う（ß → ss・ς → σ・ﬁ → fi など。表に無い字は自分自身）ので使わない。
casefold が自分自身にならない字だけを、字の番号順に並べる。Unicode の版は、この表を作った Python のもの。
使い方（リポジトリの直下から）: python3.12 desktop/tools/gen_casefold.py（配る Python と CI の版。版がずれると突き合わせの試験が割れる）
"""
import unicodedata
from pathlib import Path

OUT = Path(__file__).resolve().parent.parent / 'core' / 'src' / 'casefold_tables.rs'
SURR = range(0xD800, 0xE000)


def rust_str(s):
    return '"' + ''.join(c if (c.isprintable() and c not in '"\\' and ord(c) < 0x80) else '\\u{%x}' % ord(c) for c in s) + '"'


def main():
    rows = []
    for cp in range(0x110000):
        if cp in SURR:
            continue
        c = chr(cp)
        f = c.casefold()
        if f != c:
            rows.append((cp, f))
    lines = ['//! 生成物（desktop/tools/gen_casefold.py）。手で直さない。Python の str.casefold() と同じ字の畳み方の表（自分自身になる字は入れない）。',
             '', '/// 表を作った Python の Unicode の版。', '#[allow(dead_code)]', f'pub const UNICODE_VERSION: &str = "{unicodedata.unidata_version}";', '',
             '/// (字の番号, 畳んだあとの文字)。字の番号順。', 'pub const CASEFOLD: &[(u32, &str)] = &[']
    lines += [f'    ({cp}, {rust_str(f)}),' for cp, f in rows]
    lines.append('];')
    OUT.write_text('\n'.join(lines) + '\n', encoding='utf-8')
    print(len(rows), 'entries ->', OUT)


main()
