"""Deterministic tests only. No device or build required."""
from copy import deepcopy
from pathlib import Path
import runpy
import unittest
from unittest.mock import patch

path = Path(__file__).with_name("bench-workspace.py")
bench = runpy.run_path(str(path))
compare = bench["compare"]


class Measurements(unittest.TestCase):
    def setUp(self):
        self.report = dict(
            conditions=dict(version=1, lock=bench["digest"](bench["ROOT"] / "flake.lock"),
                            runner=bench["digest"](path), workload="unit", count=20,
                            state="uncontrolled", pair=1, load="idle", target="a"*40),
            samples={"unit": [dict(ok=True, phases={"unit": i}, wall_ms=i+1,
                                   child_cpu_ms=1, max_child_kib=123)
                              for i in range(1, 21)]})

    def test_distribution(self):
        result = compare(self.report, deepcopy(self.report))["baseline"]["unit"]
        self.assertEqual(result["unit_ms"], dict(n=20, median=10.5, p95=19))
        self.assertEqual(result["completed_per_second"], 20000/230)

    def test_failures(self):
        self.report["samples"]["unit"][0]["ok"] = False
        stats = bench["summary"](self.report)["unit"]
        self.assertEqual(stats["failures"], 1)
        self.assertEqual(stats["wall_ms"]["n"], 19)
        self.assertEqual(stats["completed_per_second"], 19000/230)
        with self.assertRaises(ValueError):
            compare(self.report, self.report)

    def test_malformed(self):
        for key, value in [("ok", 1), ("wall_ms", True), ("wall_ms", float("nan")),
                           ("wall_ms", 0), ("child_cpu_ms", float("inf")),
                           ("max_child_kib", -1), ("phases", {}), ("phases", {"unit": 4}),
                           ("phases", {"unit": -1}), ("unexpected", "private")]:
            bad = deepcopy(self.report)
            bad["samples"]["unit"][0][key] = value
            with self.subTest(key=key), self.assertRaises(ValueError):
                compare(bad, bad)
        self.report["samples"]["unit"].pop()
        with self.assertRaises(ValueError):
            compare(self.report, self.report)
        with self.assertRaises(ValueError):
            bench["unique"]([("ok", True), ("ok", False)])

    def test_conditions(self):
        for key, value in dict(load="paired", pair=2, target="b"*40, workload="instrument",
                               state="warm", count=0, lock="", runner=None).items():
            other = deepcopy(self.report)
            other["conditions"][key] = value
            with self.subTest(key=key), self.assertRaises(ValueError):
                compare(self.report, other)

    def test_android_allowlist(self):
        with patch("subprocess.Popen") as launch:
            for action in ("stop", "provision", "emulator", "unit --extra"):
                with self.assertRaises(ValueError):
                    bench["android"](action, 1)
            launch.assert_not_called()


if __name__ == "__main__":
    unittest.main()
