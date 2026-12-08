import hashlib
import io
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch
import zipfile

import check_published_release as checker

VERSION = "0.4.3"
PIN = "0b14f8acfd97fa2c750e42795249dcc981178ca4"
MIXINS = "e59da9094f0c2fdda6c627fe9eff22dec6a906f0"
CORE = 'id = "lootr"\nversion = "0.4.3"\napi = "0.2"\nside = "both"\ncapabilities = ["registries"]\n'
NATIVE = f'[native]\ngame = "26.3"\nhorizon = "{PIN}"\nmixins = "{MIXINS}"\n'
EXPECTED = {"id": "lootr", "version": VERSION, "api": "0.2", "side": "both",
            "capabilities": ["registries"],
            "native": {"game": "26.3", "horizon": PIN, "mixins": MIXINS}}
NAME = "lootr-0.4.3.hmod"
WASM_NAME = "lootr-0.4.3-wasm.hmod"


def archive(manifest, *, build_pin=None, wasm=None):
    data = io.BytesIO()
    with zipfile.ZipFile(data, "w") as output:
        output.writestr("horizon-mod.toml", manifest)
        if build_pin:
            output.writestr("Cargo.toml", f'[package.metadata.horizon]\nsdk = "{build_pin}"\n')
        if wasm is not None:
            output.writestr("mod.wasm", wasm)
    return data.getvalue()


class PublishedReleaseTests(unittest.TestCase):
    def setUp(self):
        self.files = {}
        self.native = self.add(NAME, archive(CORE + NATIVE))
        self.reads = []

    def add(self, filename, data):
        digest = hashlib.sha256(data).hexdigest()
        self.files[filename] = data
        self.files[f"{filename}.sha256"] = f"{digest}  {filename}\n".encode()
        return digest

    def read(self, version, name, limit):
        self.assertEqual(version, VERSION)
        self.reads.append(name)
        return checker.read_bounded(io.BytesIO(self.files[name]), limit, name)

    def test_native_only_checks_just_the_published_pair(self):
        result = checker.verify(VERSION, EXPECTED, self.native.upper(), None, self.read)
        self.assertEqual(list(result), ["native"])
        self.assertEqual(result["native"]["sha256"], self.native)
        self.assertEqual(self.reads, [f"{NAME}.sha256", NAME])
        self.assertTrue(result["native"]["checksum"].endswith(f"/v{VERSION}/{NAME}.sha256"))

    def test_both_variants_each_need_their_own_pair(self):
        wasm = self.add(WASM_NAME, archive(CORE, build_pin=PIN, wasm=checker.WASM_HEADER + b"\0"))
        result = checker.verify(VERSION, EXPECTED, self.native, wasm, self.read)
        self.assertEqual(set(result), {"native", "wasm"})
        self.assertEqual(result["wasm"]["sha256"], wasm)
        names = [NAME, WASM_NAME]
        self.assertEqual(self.reads, [n for name in names for n in (name + ".sha256", name)])

    def test_a_consistently_replaced_archive_and_sidecar_do_not_pass(self):
        self.add(NAME, archive(CORE + NATIVE + '\n# replaced\n'))
        with self.assertRaisesRegex(ValueError, "Published checksum differs"):
            checker.verify(VERSION, EXPECTED, self.native, None, self.read)

    def test_replaced_archive_or_misnamed_sidecar_cannot_pass(self):
        original = self.files[NAME]
        self.files[NAME] = b"replaced"
        with self.assertRaisesRegex(ValueError, "Package SHA-256 differs"):
            checker.verify(VERSION, EXPECTED, self.native, None, self.read)
        self.files[NAME] = original
        self.files[NAME + ".sha256"] = f"{self.native}  {WASM_NAME}\n".encode()
        with self.assertRaisesRegex(ValueError, "does not name exactly"):
            checker.verify(VERSION, EXPECTED, self.native, None, self.read)

    def test_manifest_rejects_wrong_version_host_and_archive_kind(self):
        for body, wasm, diagnostic in (
            (archive(CORE.replace(VERSION, "0.4.2") + NATIVE), False, "unexpected version"),
            (archive(CORE + NATIVE.replace("26.3", "26.2")), False, "intended Horizon build"),
            (archive(CORE), True, "compiled WebAssembly"),
            (archive(CORE, build_pin=MIXINS, wasm=checker.WASM_HEADER + b"\0"), True, "wrong SDK pin"),
            (archive(CORE, build_pin=PIN, wasm=b"not Wasm"), True, "module header"),
        ):
            with self.subTest(diagnostic=diagnostic):
                with self.assertRaisesRegex(ValueError, diagnostic):
                    checker.check_archive(body, VERSION, EXPECTED, wasm=wasm)

    def test_duplicate_manifest_fails_even_with_a_matching_download_and_sidecar(self):
        data = io.BytesIO()
        with zipfile.ZipFile(data, "w") as output:
            output.writestr("horizon-mod.toml", CORE + NATIVE)
            with self.assertWarns(UserWarning):
                output.writestr("horizon-mod.toml", CORE + NATIVE)
        digest = self.add(NAME, data.getvalue())
        with self.assertRaisesRegex(ValueError, "duplicate entries"):
            checker.verify(VERSION, EXPECTED, digest, None, self.read)

    def test_wrong_tag_never_fetches_assets(self):
        with self.assertRaisesRegex(ValueError, "source manifest"):
            checker.verify("../latest", EXPECTED, self.native, None, self.read)
        self.assertEqual(self.reads, [])

    def test_directory_requires_both_regular_files(self):
        with tempfile.TemporaryDirectory() as work:
            folder = Path(work)
            read = checker.directory_reader(folder)
            (folder / (NAME + ".sha256")).write_bytes(self.files[NAME + ".sha256"])
            with self.assertRaisesRegex(ValueError, "Missing regular downloaded asset"):
                checker.verify(VERSION, EXPECTED, self.native, None, read)
            (folder / NAME).write_bytes(self.files[NAME])
            self.assertIn("native", checker.verify(VERSION, EXPECTED, self.native, None, read))

    def test_bounded_reads_and_single_exact_checksum_record(self):
        self.assertEqual(checker.read_bounded(io.BytesIO(b"abcd"), 4, NAME), b"abcd")
        with self.assertRaisesRegex(ValueError, "exceeds"):
            checker.read_bounded(io.BytesIO(b"abcde"), 4, NAME)
        binary = f"{self.native} *{NAME}\r\n".encode()
        self.assertEqual(checker.sidecar_digest(binary, NAME), self.native)
        with self.assertRaisesRegex(ValueError, "does not name exactly"):
            checker.sidecar_digest(binary * 2, NAME)

    def test_registry_checks_the_verified_bytes_and_distinguishes_both_variants(self):
        wasm = self.add(WASM_NAME, archive(CORE, build_pin=PIN, wasm=checker.WASM_HEADER + b"\0"))
        paths = []

        def registry(argv, **kwargs):
            path = Path(argv[2])
            paths.append(path)
            is_wasm = path.name == WASM_NAME
            kind = "mod" if is_wasm else "native-mod"
            self.assertEqual(argv, ["registry-cli", "check", str(path), "--kind", kind, "--json"])
            self.assertEqual(path.read_bytes(), self.files[path.name])
            report = {"id": "lootr", "version": VERSION, "kind": kind, "wasm": is_wasm,
                      "sha256": wasm if is_wasm else self.native, "size": len(self.files[path.name]),
                      "game": None if is_wasm else "26.3"}
            return subprocess.CompletedProcess(argv, 0, json.dumps({"ok": True, "report": report}))

        with patch.object(checker.subprocess, "run", side_effect=registry):
            result = checker.verify(VERSION, EXPECTED, self.native, wasm, self.read,
                                    registry_cli=Path("registry-cli"))
        self.assertEqual([path.name for path in paths], [NAME, WASM_NAME])
        self.assertTrue(all(not path.exists() for path in paths))
        self.assertEqual(result["native"]["registry"]["kind"], "native-mod")
        self.assertIs(result["wasm"]["registry"]["wasm"], True)

    def test_registry_rejection_or_wrong_digest_cannot_be_reported_as_verified(self):
        report = {"id": "lootr", "version": VERSION, "game": "26.3", "kind": "native-mod",
                  "wasm": False, "sha256": "0" * 64, "size": len(self.files[NAME])}
        for code, payload, message in (
            (1, {"ok": False, "error": "invalid package"}, "invalid package"),
            (0, {"ok": True, "report": report}, "different package facts"),
        ):
            with self.subTest(message=message):
                run = subprocess.CompletedProcess([], code, json.dumps(payload))
                with patch.object(checker.subprocess, "run", return_value=run):
                    with self.assertRaisesRegex(ValueError, message):
                        checker.verify(VERSION, EXPECTED, self.native, None, self.read,
                                       registry_cli=Path("registry-cli"))

    def test_registry_never_reads_bytes_that_failed_sha256(self):
        self.files[NAME] = b"replaced"
        with patch.object(checker.subprocess, "run") as run:
            with self.assertRaisesRegex(ValueError, "Package SHA-256 differs"):
                checker.verify(VERSION, EXPECTED, self.native, None, self.read,
                               registry_cli=Path("registry-cli"))
        run.assert_not_called()

    def test_downloads_refuse_non_github_or_non_https_redirects(self):
        checker.check_download_url(checker.release_url(VERSION, NAME))
        checker.check_download_url("https://release-assets.githubusercontent.com/example")
        for url in ("http://github.com/test", "https://evil.example/file",
                    "https://github.com:8080/file", "https://user@github.com/file",
                    "https://github.com.evil.example/file"):
            with self.subTest(url=url):
                with self.assertRaisesRegex(ValueError, "GitHub HTTPS asset hosts"):
                    checker.check_download_url(url)


if __name__ == "__main__":
    unittest.main()
