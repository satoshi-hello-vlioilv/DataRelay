"""写し取った答え（tests/golden.py）を使う試験ファイルの名前（tests.test_xxx）を、1 行に 1 つ出す（段 9h）。
CI の Windows が「写しの道」と「生の Python の道」を、写しのある試験ファイルだけで並走させるのに使う。
Linux 以外でまるごと生の Python と比べる試験ファイル（golden.OS_BOUND の値が None）は、「写しの道」の手順がすでに同じ比べ方で流しているので、Linux 以外では出さない。"""
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent.parent
sys.path.insert(0, str(ROOT / "tests"))
import golden  # noqa: E402

PAT = re.compile(r"^\s*(import golden\b|from golden import|import materials\b)", re.M)


def main():
    # 写し（tests/parity の expected・golden_m・materials の <試験ファイル名>.json.gz）がある試験ファイル。
    # 試験の基底クラスの側で写しを使う物（test_rust_usersroot を継ぐ 13 本ほか）も、import の有無でなくこれで数える
    stems = {q.name[: -len(".json.gz")] for d in ("expected", "golden_m", "materials") for q in (ROOT / "tests" / "parity" / d).glob("*.json.gz")}
    done = set() if sys.platform.startswith("linux") else {m for m, only in golden.OS_BOUND.items() if only is None and not golden.nt_path(m).exists() and not golden.nt_path(m, ROOT / "tests" / "parity" / "materials").exists()}
    names = []
    for p in sorted((ROOT / "tests").glob("test_*.py")):
        if p.stem in done:
            continue
        if p.stem in stems or PAT.search(p.read_text(encoding="utf-8")):
            names.append("tests." + p.stem)
    sys.stdout.write("\n".join(names) + "\n")


if __name__ == "__main__":
    main()
