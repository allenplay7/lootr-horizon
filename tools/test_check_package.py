"""Exercise package checks without rewriting a checkout or booting Horizon."""
from pathlib import Path
import tempfile
import tomllib
import unittest
import warnings
import zipfile

from package import (
    METADATA, REQUIRED_RUNTIME, WASM_HEADER, package_digest, stage_wasm,
    validate_contents, validate_report,
)
from sdk import REV, ROOT


class PackageChecks(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name)
        self.source = self.root / "source"
        self.files = {
            **{name: b"runtime bytes" for name in REQUIRED_RUNTIME},
            **{name: b"fixture metadata" for name in (*METADATA, "horizon-mod.toml", "uses.json")},
        }
        for name in REQUIRED_RUNTIME:
            path = self.source / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(self.files[name])
        self.archive = self.root / "fixture.hmod"
        self.manifest = tomllib.loads((ROOT / "horizon-mod.toml").read_text(encoding="utf-8"))

    def bundle(self, entries):
        with zipfile.ZipFile(self.archive, "w") as bundle:
            for name, data in entries.items():
                bundle.writestr(name, data)

    def test_only_the_staged_manifest_loses_native_metadata_and_keeps_the_pin(self):
        paths = "horizon-mod.toml", "Cargo.toml"
        originals = {name: (ROOT / name).read_bytes() for name in paths}
        for name in paths:
            (self.source / name).write_bytes(originals[name])

        stage_wasm(self.source)

        expected = self.manifest.copy()
        del expected["native"]
        self.assertEqual(tomllib.loads((self.source / paths[0]).read_text()), expected)
        cargo = tomllib.loads((self.source / paths[1]).read_text())
        self.assertEqual(cargo["package"]["metadata"]["horizon"]["sdk"], REV)
        for name in paths:
            self.assertEqual((ROOT / name).read_bytes(), originals[name])

    def test_archive_flavors_are_not_interchangeable(self):
        self.bundle(self.files)
        validate_contents(self.archive, self.source, wasm=False)
        with self.assertRaisesRegex(ValueError, "missing=.*mod.wasm"):
            validate_contents(self.archive, self.source, wasm=True)

        self.bundle({**self.files, "mod.wasm": WASM_HEADER + b"\0\x02\x01x"})
        validate_contents(self.archive, self.source, wasm=True)
        with self.assertRaisesRegex(ValueError, "extra=.*mod.wasm"):
            validate_contents(self.archive, self.source, wasm=False)

    def test_rejects_absent_release_resource_even_if_archive_agrees(self):
        name = "data/lootr/advancement/1chest.json"
        del self.files[name]
        (self.source / name).unlink()
        self.bundle(self.files)
        with self.assertRaisesRegex(ValueError, "required runtime files missing"):
            validate_contents(self.archive, self.source, wasm=False)

    def test_rejects_spurious_or_changed_runtime_files(self):
        self.bundle({**self.files, "assets/lootr/lang/en_us.json": b"changed"})
        with self.assertRaisesRegex(ValueError, "differs from source"):
            validate_contents(self.archive, self.source, wasm=False)
        self.bundle({**self.files, "saves/level.dat": b"fixture only"})
        with self.assertRaisesRegex(ValueError, "extra=.*saves/level.dat"):
            validate_contents(self.archive, self.source, wasm=False)

    def test_rejects_empty_and_invalid_wasm_members(self):
        for member in [b"", WASM_HEADER, b"not wasm"]:
            with self.subTest(member=member):
                self.bundle({**self.files, "mod.wasm": member})
                with self.assertRaisesRegex(ValueError, "no compiled WebAssembly"):
                    validate_contents(self.archive, self.source, wasm=True)

    def test_rejects_duplicate_archive_entries(self):
        self.bundle(self.files)
        with warnings.catch_warnings():
            warnings.simplefilter("ignore", UserWarning)
            with zipfile.ZipFile(self.archive, "a") as bundle:
                bundle.writestr("horizon-mod.toml", b"second value")
        with self.assertRaisesRegex(ValueError, "duplicate entry"):
            validate_contents(self.archive, self.source, wasm=False)

    def test_cli_report_is_bound_to_the_checked_file_and_build_flavor(self):
        self.bundle(self.files)
        digest = package_digest(self.archive)
        native = self.manifest["native"]
        report = {
            "id": self.manifest["id"], "version": self.manifest["version"], "sha256": digest,
            "kind": "native-mod", "game": native["game"],
            "api": f"native-1/{native['horizon']}/{native['mixins']}",
        }
        validate_report({"ok": True, "report": report}, self.manifest, digest, wasm=False)
        for key in ("id", "version", "sha256", "kind", "game", "api"):
            with self.subTest(key=key), self.assertRaisesRegex(ValueError, f"unexpected package {key}"):
                validate_report({"ok": True, "report": {**report, key: "wrong"}},
                                self.manifest, digest, wasm=False)
        with self.assertRaisesRegex(ValueError, "unexpected package kind"):
            validate_report({"ok": True, "report": report}, self.manifest, digest, wasm=True)
        guest = {**report, "kind": "mod", "api": self.manifest["api"],
                 "side": self.manifest["side"], "capabilities": self.manifest["capabilities"]}
        validate_report({"ok": True, "report": guest}, self.manifest, digest, wasm=True)
