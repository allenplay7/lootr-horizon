import json
from pathlib import Path
import tempfile
import tomllib
import unittest
from zipfile import ZipFile, ZipInfo

from linux_native_fixture import extract_package, native_version, render_entry, REV, sdk_index
from sdk import ROOT


class NativeFixtureTests(unittest.TestCase):
    def setUp(self):
        self.index = sdk_index()
        with (ROOT / "horizon-mod.toml").open("rb") as manifest:
            self.manifest = tomllib.load(manifest)
        self.version = self.manifest["version"]

    def test_requires_api_only_lootr_for_exact_game_and_mixins(self):
        self.assertEqual(native_version(self.manifest, self.index), self.version)
        for key, value in (("game", "other"), ("horizon", "other"), ("mixins", "other"),
                           ("mixin", [{"source": "extra"}])):
            with self.subTest(key=key):
                native = self.manifest["native"] | {key: value}
                with self.assertRaisesRegex(ValueError, "pinned Horizon"):
                    native_version(self.manifest | {"native": native}, self.index)
        with self.assertRaises(ValueError):
            native_version(self.manifest | {"version": 'bad"version'}, self.index)

    def test_package_reads_native_version_and_refuses_paths_before_writing(self):
        manifest = self.manifest.copy()
        native = manifest.pop("native")
        text = "\n".join(f"{k} = {json.dumps(v)}" for k, v in manifest.items())
        text += "\n[native]\n" + "\n".join(f"{k} = {json.dumps(v)}" for k, v in native.items())
        with tempfile.TemporaryDirectory() as folder:
            archive = Path(folder) / "fixture.hmod"
            out = Path(folder) / "installed"

            def make(extra=None):
                with ZipFile(archive, "w") as package:
                    package.writestr("horizon-mod.toml", text)
                    package.writestr("Cargo.toml", '[package]\nedition="2024"\n'
                                                   '[dependencies.horizon-mod-api]\npath="local"\n')
                    package.writestr("src/lib.rs", "fn hooks() {}")
                    if extra:
                        # Force the raw member name into the ZIP. A string argument to
                        # writestr normalizes backslashes on Windows before writing.
                        info = ZipInfo(extra)
                        info.filename = extra
                        package.writestr(info, "not valid")

            for path in ("../outside", "/absolute", "src\\bad", "src/../skip", "src/split\x00name", "mod.wasm"):
                with self.subTest(member=path):
                    make(path)
                    with ZipFile(archive) as package:
                        self.assertEqual(package.infolist()[-1].orig_filename, path)
                    with self.assertRaises(ValueError):
                        extract_package(archive, out, self.index)
                    self.assertFalse(out.exists())
            make()
            self.assertEqual(extract_package(archive, out, self.index), self.version)
            self.assertEqual((out / "src/lib.rs").read_text(), "fn hooks() {}")

    def test_generated_entry_requires_each_pinned_marker_once(self):
        template = " ".join(f"/* {m} */" for m in (
            "MOD_ENTRIES", "BUILT_MODS", "MOD_SLOTS", "MOD_REDIRECTS", "NATIVE_BUILD"))
        identity, entry = render_entry(template, "0.4.5", "1.99.1")
        self.assertEqual(identity, f"{REV} lootr 0.4.5 1.99.1")
        self.assertIn('"lootr" => crate::hooks', entry)
        self.assertIn('version: "0.4.5", side: mod_api::Side::Both', entry)
        self.assertIn(identity, entry)
        self.assertNotIn("/*", entry)
        with self.assertRaises(ValueError):
            render_entry(template + "/* NATIVE_BUILD */", "0.4.5", "1.99.1")
