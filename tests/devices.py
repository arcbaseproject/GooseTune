import runpy
import tempfile
import unittest
from pathlib import Path

api = runpy.run_path("helper/goosetune_devices.py")

class Devices(unittest.TestCase):
    def test_supported_and_restore(self):
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            path, options, _ = api["permitted"](base, "epp", "policy0")
            path.parent.mkdir(parents=True)
            path.write_text("balance_power")
            options.write_text("performance balance_power")
            rows = []
            api["apply"](base, ["epp", "policy0", "performance"], rows, lambda: None, "fixture")
            self.assertEqual(path.read_text(), "performance")
            e = rows[-1]
            api["set_value"](base, e["kind"], e["device"], e["target"], e["before"])
            self.assertEqual(path.read_text(), "balance_power")

    def test_brackets(self):
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            path, _, _ = api["permitted"](base, "thp", "system")
            path.parent.mkdir(parents=True)
            path.write_text("always [madvise] never")
            self.assertEqual(api["inspect"](base, "thp", "system")[1:], ("madvise", ["always", "madvise", "never"]))
            with self.assertRaises(ValueError):
                api["set_value"](base, "thp", "system", "always", "never")
            with self.assertRaises(ValueError):
                api["permitted"](base, "scheduler", "../../bad")

if __name__ == "__main__":
    unittest.main()
