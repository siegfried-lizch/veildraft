"""合成输入和性能判定的快速回归。无需装载模型。"""
from contextlib import redirect_stdout
from io import StringIO
import json
from pathlib import Path
import runpy
from tempfile import TemporaryDirectory
from types import SimpleNamespace
import unittest

BENCH = runpy.run_path(str(Path(__file__).with_name("precision-bench.py")))


class PrecisionBenchmark(unittest.TestCase):
    def test_unique_windows(self):
        text = "".join(BENCH["clause"](i) for i in range(500))
        self.assertEqual(len(text), 50000)
        self.assertEqual(len({text[i:i+124] for i in range(0, len(text), 100)}), 500)

    def setUp(self):
        folder = TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.path = Path(folder.name) / "times.jsonl"
        self.args = SimpleNamespace(smoke=False, mixed=False, formats=["txt"])
        self.rows = [
            dict(rep=i, kind="txt", side=side, rev=side, cold=cold, mixed=False,
                 source="正文", recognition="命中", masked="遮罩", chars=50000,
                 tp=1500, fp=0, fn=0, fragments=1, windows=500, ort_calls=500,
                 ms=120 if side == "before" else 100, ort_ms=90)
            for i in range(3) for side in ("before", "after") for cold in (True, False)
        ]

    def verify(self, copies=1):
        self.path.write_text("".join(json.dumps(r) + "\n" for r in self.rows), encoding="utf8")
        with redirect_stdout(StringIO()):
            BENCH["summarize"](self.args, [self.path] * copies)

    def test_requires_improvement_in_both_medians(self):
        self.rows[-1]["ms"] = 500
        self.verify()
        self.rows[-5]["ms"] = 120
        with self.assertRaises(SystemExit):
            self.verify()

    def test_rejects_incomplete_or_duplicated_runs(self):
        with self.assertRaises(ValueError):
            self.verify(2)
        self.rows.pop()
        with self.assertRaises(ValueError):
            self.verify()

    def test_rejects_changes_in_results_or_workload(self):
        for field, value in [("recognition", "偏移"), ("source", "变更"), ("rev", "变更"),
                             ("masked", "变更"), ("ort_calls", 499), ("fn", 1), ("ms", 0)]:
            with self.subTest(field=field):
                original = self.rows[-1][field]
                self.rows[-1][field] = value
                with self.assertRaises(ValueError):
                    self.verify()
                self.rows[-1][field] = original


if __name__ == "__main__":
    unittest.main()
