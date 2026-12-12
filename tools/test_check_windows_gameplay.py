from pathlib import Path
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch
from zipfile import ZipFile

from check_windows_gameplay import prepare_packages, run


class WindowsFixtureInputs(unittest.TestCase):
    def test_invalid_java_export_is_refused_before_building_or_creating_an_instance(self):
        with tempfile.TemporaryDirectory() as folder, patch("check_windows_gameplay.install_distribution") as install:
            root = Path(folder)
            resources, export, output = root / "resources", root / "generated", root / "output"
            for path in (resources, export, output):
                path.mkdir()
            for name in ("horizon-prepare.json", "horizon-resources.json", "data"):
                (resources / name).touch()
            with self.assertRaisesRegex(RuntimeError, "must contain fixture.json"):
                run(SimpleNamespace(resources=resources, java_migration_fixture=export, output_dir=output))
            self.assertEqual(list(output.iterdir()), [])
            install.assert_not_called()

    @staticmethod
    def wasm(path, version):
        with ZipFile(path, "w") as archive:
            archive.writestr("horizon-mod.toml", f'id = "lootr"\nversion = "{version}"\n')
            archive.writestr("mod.wasm", b"\0asm\1\0\0\0")
        return path

    def test_mixed_upgrade_installs_old_native_and_keeps_candidate_wasm(self):
        with tempfile.TemporaryDirectory() as folder, patch("windows_native_fixture.Builder") as builder:
            root = Path(folder)
            candidate = self.wasm(root / "lootr-new.hmod", "0.4.5")
            baseline = root / "prior-released-native.hmod"
            baseline.write_bytes(b"native source archive stub")
            builds = {"server": (None, None, "0.4.4"), "client": (None, None, "0.4.4")}
            builder.return_value.install.return_value = builds
            cfg = SimpleNamespace(candidate=candidate, baseline=baseline, native=False, baseline_native=True)
            args = SimpleNamespace(native_builds={})
            packages = prepare_packages(cfg, args, root)
            builder.assert_called_once_with(root / "sdk")
            builder.return_value.install.assert_called_once_with(baseline, root / "baseline")
            self.assertEqual(args.native_builds, {baseline: builds})
            self.assertEqual(packages["candidate"]["type"], "wasm")
            self.assertEqual(packages["baseline"]["type"], "native")
            self.assertEqual(packages["baseline"]["version"], "0.4.4")
            self.assertNotEqual(packages["baseline"]["sha256"], packages["candidate"]["sha256"])

    def test_same_version_cannot_be_used_as_upgrade_evidence(self):
        with tempfile.TemporaryDirectory() as folder, patch("windows_native_fixture.Builder") as builder:
            root = Path(folder)
            cfg = SimpleNamespace(candidate=self.wasm(root / "a.hmod", "0.4.5"),
                                  baseline=self.wasm(root / "b.hmod", "0.4.5"),
                                  native=False, baseline_native=False)
            with self.assertRaisesRegex(ValueError, "two different archive versions"):
                prepare_packages(cfg, SimpleNamespace(native_builds={}), root)
            builder.assert_not_called()
