from pathlib import Path
import tempfile
import unittest

from linux_native_fixture import stage_claim_gesture_probe


class ClaimGestureStaging(unittest.TestCase):
    def test_probe_changes_only_the_staged_client_source(self):
        code = "#[api::horizon_mod]\nimpl Hooks for Lootr {}\n"
        with tempfile.TemporaryDirectory() as scratch:
            root = Path(scratch)
            clean = root / "original"
            stage = root / "staged"
            for folder in [clean, stage]:
                folder.mkdir()
                (folder / "lib.rs").write_text(code, encoding="utf-8")
            stage_claim_gesture_probe(stage)
            self.assertEqual((clean / "lib.rs").read_text(encoding="utf-8"), code)
            self.assertFalse((clean / "claim_gesture_probe.rs").exists())
            self.assertIn("claim_gesture_probe::tick(host)", (stage / "lib.rs").read_text(encoding="utf-8"))
            self.assertTrue((stage / "claim_gesture_probe.rs").is_file())
            with self.assertRaisesRegex(ValueError, "Cannot attach"):
                stage_claim_gesture_probe(stage)
