import json
from pathlib import Path
import tempfile
import unittest
from zipfile import ZipFile

from check_linux_gameplay import REV, TARGET, digest, runtime, version


class LinuxFixtureInputs(unittest.TestCase):
    def test_runtime_checks_revision_platform_and_side(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            client = root / TARGET
            (client / "bin").mkdir(parents=True)
            (client / "bin/horizon-client").touch()
            metadata = client / "horizon-prebuilt.json"
            valid = {"commit": REV, "target": TARGET, "side": "client"}
            metadata.write_text(json.dumps(valid))
            self.assertEqual(runtime(root, server=False), client)
            for wrong in ({"commit": "other"}, {"side": "server"}, {"target": "other"}):
                with self.subTest(wrong=wrong):
                    metadata.write_text(json.dumps(valid | wrong))
                    with self.assertRaisesRegex(RuntimeError, "Wrong Horizon build"):
                        runtime(root, server=False)

    def test_package_reads_declared_lootr_version_and_requires_wasm(self):
        with tempfile.TemporaryDirectory() as folder:
            archive = Path(folder) / "renamed.hmod"
            with ZipFile(archive, "w") as bundle:
                bundle.writestr("horizon-mod.toml", 'id = "lootr"\nversion = "0.4.5"\n')
                bundle.writestr("mod.wasm", b"\0asm\1\0\0\0")
            self.assertEqual(version(archive), "0.4.5")
            self.assertRegex(digest(archive), r"^[a-f0-9]{64}$")
            with ZipFile(archive, "w") as bundle:
                bundle.writestr("horizon-mod.toml", 'id = "lootr"\nversion = "0.4.5"\n')
                bundle.writestr("mod.wasm", b"not wasm")
            with self.assertRaisesRegex(RuntimeError, "Invalid Wasm package"):
                version(archive)


if __name__ == "__main__":
    unittest.main()
