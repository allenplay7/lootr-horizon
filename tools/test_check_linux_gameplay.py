import json
from pathlib import Path
import tempfile
from types import SimpleNamespace
import unittest
from zipfile import ZipFile

from check_linux_gameplay import REV, TARGET, digest, runtime, version, prepare_package_inputs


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

    def test_shared_input_preparation_distinguishes_wasm_baseline_versions(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            candidate, baseline = root / "candidate.hmod", root / "baseline.hmod"
            for archive, release in ((candidate, "0.4.5"), (baseline, "0.4.4")):
                with ZipFile(archive, "w") as bundle:
                    bundle.writestr("horizon-mod.toml", f'id = "lootr"\nversion = "{release}"\n')
                    bundle.writestr("mod.wasm", b"\0asm\1\0\0\0")
            args = SimpleNamespace(candidate=candidate, baseline=baseline, native_sdk_dir=None)
            self.assertEqual(prepare_package_inputs(args, root), {
                "candidate": {"version": "0.4.5", "sha256": digest(candidate)},
                "baseline": {"version": "0.4.4", "sha256": digest(baseline)},
            })
            args.baseline = candidate
            with self.assertRaisesRegex(RuntimeError, "two distinct Lootr versions"):
                prepare_package_inputs(args, root)


if __name__ == "__main__":
    unittest.main()
