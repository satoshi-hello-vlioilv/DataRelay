"""写し取った答え（tests/golden.py）を使う試験ファイルの名前（tests.test_xxx）を、1 行に 1 つ出す（段 9h）。
CI の Windows が「写しの道」と「生の Python の道」を、写しのある試験ファイルだけで並走させるのに使う。"""
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent.parent
PAT = re.compile(r"^\s*(import golden\b|from golden import|import materials\b)", re.M)


def main():
    names = []
    for p in sorted((ROOT / "tests").glob("test_*.py")):
        if PAT.search(p.read_text(encoding="utf-8")):
            names.append("tests." + p.stem)
    sys.stdout.write("\n".join(names) + "\n")


if __name__ == "__main__":
    main()
