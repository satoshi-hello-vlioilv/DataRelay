"""Pass / Unsure の分岐を、次の 6 つに分けて数える（段 6。migration/PASS_INVENTORY.md の 8 節）。

  a  決めた失敗の答えにできる候補（Python が落ちる＝500 になる形）。置き換える前に「Python が同じ入力で落ちる」ことを試験で確かめる
  b  利用者の判断が要る（Python の例外の文を真似られない入出力の失敗。文を決める必要がある）
  c  今は触らない（Rust に機能が無い・Windows の実機でしか確かめられない・字や数の細かい違い・Core が置き場を持たない試験の場面）
  r  経路の伝え（分岐ではない。Unsure を文や JSON に写しているだけの行・型の定義）
  ?  分からない（上のどれにも言い切れない。1 本ずつ読む）

規則は上から順に当て、最初に合った所に入れる。**規則は字の形で決めた粗い分け**で、a は「候補」。
使い方: python migration/tools/classify_pass.py [--list a|b|c|r|?]   （リポジトリの直下から）
"""
import json, pathlib, re, subprocess, sys
from collections import Counter

CORE = pathlib.Path('desktop/core/src')
BRANCH = re.compile(r'Err\(Pass\)|ok_or\(Pass\)|ok_or_else\(\|\|\s*Pass\)|\bUnsure\b|map_err\([^)]*Pass|=> Pass\b')

# (分け, 形, 一行の根拠)。上から順
RULES = [
    ('r', r'^\s*(///|//)|^Unsure,|Unsure\s*=>|\(\w+Err::Unsure\)\s*=>|Err\(\w+::Unsure\)\s*=>|ExportErr::Unsure =>|MergeErr::Unsure\) =>|"unsure"',
     '経路の伝え: Unsure を文・JSON・上位の型へ写しているだけ'),
    ('a', r'Some\(v\) if (!)?pyish::truthy\(&?v\) => (return )?Err\(Pass\)|Some\(v\) if pyish::truthy\(&?v\) => Err\(Pass\)|Some\(x\) if pyish::truthy\(x\) => return Err\(Pass\)|let Value::Object\(\w+\) = \w+ else \{ return Err\(Pass\) \}|as_object\(\)\.ok_or\(Pass\)|as_array\(\)\.ok_or\(Pass\)|Ok\(_\) => return Err\(Pass\)|Value::Array\(_\) \| Value::Object\(_\) => Err\(Pass\)|Some\(_\) => (return )?Err\(Pass\)',
     '候補: 辞書・並び・字でない値を、Python は `.get`・添字・反復で落とす（500）。Python の前提を試験で確かめてから置き換える'),
    ('c', r'core\.(bases|program_root|config_dir|runner|home_dir|host_name)\(\)\.ok_or\(Pass\)|config::rne_path\([^)]*\)\.ok_or',
     '今は触らない: Core が置き場を持たない場面（単体の試験）の入口。本番では None にならない（確かめていない）'),
    ('c', r'regex|FULL|find_nearby|peer_alive|"mquery"|Unsupported',
     '今は触らない: Rust に機能が無い（B。Python の細部を再現してから）'),
    ('c', r'is_numeric|is_ascii|isdigit|strftime|int_or|int_opt|parse_int|as_f64|parse\(\)|parse_from_str|from_f64|is_u64|\.clamp|N_BIG|long_number',
     '今は触らない: 字・数の細かい違い（全角数字・大きな数・環境で違う書き方）。Windows の実機で確かめるまで決めない'),
    ('b', r'map_err\(\|_\| (Pass|\w+Err::Unsure)\)|map_err\(\|_\| \w+Err::Unsure\)|read_dir|std::fs::|Connection::open|prepare\(|execute|\.commit\(\)|\.transaction',
     '利用者の判断: ファイル・SQLite の失敗。Python の例外の文は真似られない。文を決めるか、回し続けるかを伺う'),
]


def sites():
    for p in sorted(CORE.rglob('*.rs')):
        src = p.read_text(encoding='utf-8')
        i = src.find('#[cfg(test)]')
        for n, l in enumerate((src if i < 0 else src[:i]).splitlines(), 1):
            s = l.strip()
            if s.startswith('//') or re.match(r'(use |type )', s):
                continue
            if re.search(r'\bPass\b|\bUnsure\b', l) and BRANCH.search(l):
                yield p.relative_to(CORE).as_posix(), n, s


def classify(code):
    for cls, pat, why in RULES:
        if re.search(pat, code):
            return cls, why
    return '?', '分からない: 1 本ずつ読む'


def main():
    want = sys.argv[sys.argv.index('--list') + 1] if '--list' in sys.argv else None
    tally, reasons = Counter(), {}
    for f, n, code in sites():
        cls, why = classify(code)
        tally[cls] += 1
        reasons[cls] = why
        if want == cls:
            print(f'{f}:{n}\t{code[:150]}')
    if want:
        return
    total = sum(tally.values())
    for cls in 'abcr?':
        print(f'{cls}\t{tally[cls]}\t{reasons.get(cls, "")}')
    print(f'計\t{total}')


if __name__ == '__main__':
    main()
