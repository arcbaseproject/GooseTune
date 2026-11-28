import runpy
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

api = runpy.run_path("helper/goosetune-helper")
transaction = api["transaction"]

class Governors(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.state = self.root / "state"
        self.state.mkdir()
        for name in ("policy0", "policy1"):
            policy = self.root / name
            policy.mkdir()
            (policy / "scaling_available_governors").write_text("powersave performance")
            (policy / "scaling_governor").write_text("powersave")

    def apply(self, mode):
        transaction(mode, self.root, self.state)

    def test_round_trip(self):
        self.apply("performance")
        self.assertEqual((self.root / "policy1/scaling_governor").read_text(), "performance")
        self.apply("restore")
        self.assertEqual((self.root / "policy1/scaling_governor").read_text(), "powersave")

    def test_one_policy_restore(self):
        self.apply("performance")
        transaction("restore", self.root, self.state, "policy0")
        self.assertEqual((self.root / "policy0/scaling_governor").read_text(), "powersave")
        self.assertEqual((self.root / "policy1/scaling_governor").read_text(), "performance")
        self.apply("restore")
        self.assertEqual((self.root / "policy1/scaling_governor").read_text(), "powersave")

    def test_allowlist(self):
        with self.assertRaises(ValueError):
            self.apply("../foo")
        self.assertFalse((self.state / "history.json").exists())

    def test_failure_rolls_back(self):
        original = api["write"]
        def fail_second(path, value):
            if path.parent.name == "policy1" and value == "performance":
                raise OSError("fixture failure")
            original(path, value)
        with patch.dict(transaction.__globals__, write=fail_second):
            with self.assertRaises(OSError):
                self.apply("performance")
        self.assertEqual((self.root / "policy0/scaling_governor").read_text(), "powersave")

    def test_unsupported(self):
        for p in self.root.glob("policy*/scaling_available_governors"):
            p.write_text("powersave")
        with self.assertRaises(ValueError):
            self.apply("performance")

if __name__ == "__main__":
    unittest.main()
