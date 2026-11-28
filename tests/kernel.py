import runpy
import tempfile
import unittest
from pathlib import Path

api = runpy.run_path("helper/goosetune_kernel.py")

class Kernel(unittest.TestCase):
    def test_restore(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            live = root / "vm/swappiness"
            live.parent.mkdir()
            live.write_text("60")
            journal = []
            write = lambda path, value: path.write_text(value)
            api["apply"]("vm.swappiness", "40", True, root, root, journal, lambda: None, write)
            self.assertEqual(live.read_text(), "40")
            api["restore"](journal[0], root, root, write)
            self.assertEqual(live.read_text(), "60")
            self.assertFalse(list(root.glob("*.conf")))

    def test_range_and_conflicts(self):
        with self.assertRaises(ValueError):
            api["validate"]("kernel.randomize_va_space", "0")
        with self.assertRaises(ValueError):
            api["validate"]("vm.swappiness", "201")
        with tempfile.TemporaryDirectory() as tmp:
            unrelated = Path(tmp) / "config"
            unrelated.write_text("admin setting")
            with self.assertRaises(ValueError):
                api["owned"](unrelated, "vm.swappiness")
            link = Path(tmp) / "link"
            link.symlink_to(unrelated)
            with self.assertRaises(ValueError):
                api["owned"](link, "vm.swappiness")
if __name__ == "__main__":
    unittest.main()
