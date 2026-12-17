"""段 7: 「Python が居ない形」が既定（2.197.0〜）。逃げ道は DATARELAY_PYTHON_MODE=python。切り替えの置き方を固定する。

Rust 側の動き（中身へ回る道が決めた失敗で返る・Python のワーカーを断る）は cargo test が見る。
ここでは「切り替えの名前は 1 か所で定義し、python と書いた時だけ Python が居る形」ことと、文書が揃っていることを見る。
"""
import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CORE = ROOT / "desktop" / "core" / "src"
SWITCH = "DATARELAY_PYTHON_MODE"


class PythonOffTest(unittest.TestCase):
    def test_switch_is_defined_once_in_worker_rs(self):
        defs = []
        for p in sorted((ROOT / "desktop").rglob("*.rs")):
            if "target" in p.parts:
                continue
            for n, line in enumerate(p.read_text(encoding="utf-8").splitlines(), 1):
                if re.search(rf'"{SWITCH}"', line):
                    defs.append(f"{p.relative_to(ROOT)}:{n}")
        self.assertEqual(len(defs), 1, defs)
        self.assertTrue(defs[0].endswith(f"worker.rs:{defs[0].split(':')[-1]}") and "core" in defs[0], defs)

    def test_default_is_off_only_python_switches_back(self):
        src = (CORE / "worker.rs").read_text(encoding="utf-8")
        m = re.search(r"fn is_off\([^)]*\)[^{]*\{(.*?)\n\}", src, re.S)
        self.assertIsNotNone(m, "is_off が見つからない")
        self.assertIn('!value.is_some_and(', m.group(1), "未指定は Python が居ない形")
        self.assertIn('eq_ignore_ascii_case("python")', m.group(1), "python と書いた時だけ Python が居る形")

    def test_step7_document_exists_and_names_the_switch(self):
        doc = (ROOT / "migration" / "PYTHON_REMOVAL_STEP7.md").read_text(encoding="utf-8")
        self.assertIn(SWITCH + "=python", doc)
        for head in ("実機で使っている証拠が要るもの", "利用者の判断が要るもの", "分からないこと"):
            self.assertIn(head, doc)


if __name__ == "__main__":
    unittest.main()
