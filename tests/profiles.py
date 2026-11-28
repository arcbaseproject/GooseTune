import os
import runpy
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

api = runpy.run_path("tools/goosetune-profile")

class Profiles(unittest.TestCase):
    def test_custom_round_trip(self):
        with tempfile.TemporaryDirectory() as tmp, patch.dict(os.environ, XDG_CONFIG_HOME=tmp):
            profile = dict(name="Capture", governor="performance")
            api["store"](profile)
            self.assertEqual(api["get"]("Capture"), profile)
            with self.assertRaises(FileExistsError):
                api["store"](profile)
            api["store"](dict(profile, governor="powersave"), edit=True)
            self.assertEqual(api["get"]("Capture")["governor"], "powersave")
            self.assertEqual(api["preview"](profile, Path(tmp)), [])

    def test_paths_and_values(self):
        for name, governor in [("../invalid", "powersave"), ("A", "foo"), ("Balanced", "performance")]:
            with self.assertRaises(ValueError):
                api["store"](dict(name=name, governor=governor))

if __name__ == "__main__":
    unittest.main()
