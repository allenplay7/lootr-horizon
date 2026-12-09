"""Verify published Lootr release assets against the verified pre-upload digests."""

import argparse
import hashlib
import io
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import tomllib
from urllib.error import URLError
from urllib.parse import quote, urlsplit
from urllib.request import HTTPRedirectHandler, Request, build_opener
import zipfile

from sdk import ROOT

REPO = "allenplay7/lootr-horizon"
GITHUB = "https://github.com"
RELEASE_HOSTS = {"github.com", "release-assets.githubusercontent.com",
                 "objects.githubusercontent.com"}
MAX_PACKAGE_BYTES = 64 * 1024 * 1024
MAX_SIDECAR_BYTES = 4096
MAX_MANIFEST_BYTES = 64 * 1024
WASM_HEADER = b"\x00asm\x01\x00\x00\x00"
VERSION = re.compile(r"(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)"
                     r"(?:-[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?"
                     r"(?:\+[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?")
DIGEST = re.compile(r"[0-9a-fA-F]{64}")


def expected_digest(value):
    if not DIGEST.fullmatch(value):
        raise ValueError("Expected a 64-digit SHA-256 recorded before publication")
    return value.lower()


def read_bounded(stream, limit, name):
    data = stream.read(limit + 1)
    if len(data) > limit:
        raise ValueError(f"Asset exceeds the supported size: {name}")
    return data


def check_download_url(url):
    parts = urlsplit(url)
    if (parts.scheme != "https" or parts.hostname not in RELEASE_HOSTS
            or parts.username is not None or parts.password is not None
            or parts.port not in (None, 443)):
        # Never include temporary signed redirects in a report.
        raise ValueError("Release asset redirected outside the GitHub HTTPS asset hosts")


class GithubAssetRedirect(HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        check_download_url(newurl)
        return super().redirect_request(req, fp, code, msg, headers, newurl)


def release_url(version, name):
    return f"{GITHUB}/{REPO}/releases/download/v{quote(version, safe='')}/{name}"


def download(version, name, limit):
    url = release_url(version, name)
    check_download_url(url)
    request = Request(url, headers={"User-Agent": "lootr-horizon-release-check",
                                    "Cache-Control": "no-cache"})
    try:
        with build_opener(GithubAssetRedirect()).open(request, timeout=30) as response:
            check_download_url(response.url)
            return read_bounded(response, limit, name)
    except (URLError, OSError) as exc:
        raise ValueError(f"Could not download GitHub release asset {name}") from exc


def directory_reader(directory):
    directory = directory.resolve(strict=True)
    if not directory.is_dir():
        raise ValueError("Downloaded asset directory must be a directory")

    def read(_version, name, limit):
        path = directory / name
        if path.is_symlink() or not path.is_file():
            raise ValueError(f"Missing regular downloaded asset: {name}")
        with path.open("rb") as file:
            return read_bounded(file, limit, name)

    return read


def sidecar_digest(data, name):
    # GNU SHA format produced by package.py, with an optional binary marker.
    # Refuse multiple records or one naming a different asset.
    pattern = rb"([0-9a-fA-F]{64}) [ *]" + re.escape(name.encode("ascii")) + rb"(?:\r?\n)?"
    match = re.fullmatch(pattern, data)
    if match is None:
        raise ValueError(f"Checksum file does not name exactly {name}")
    return match[1].decode("ascii").lower()


def archive_toml(archive, name):
    with archive.open(name) as file:
        return tomllib.loads(read_bounded(file, MAX_MANIFEST_BYTES, name).decode("utf-8"))


def check_archive(data, version, manifest, *, wasm):
    with zipfile.ZipFile(io.BytesIO(data)) as archive:
        names = archive.namelist()
        if len(names) != len(set(names)):
            raise ValueError("Package contains duplicate entries")
        actual = archive_toml(archive, "horizon-mod.toml")
        for key, expected in (("id", manifest["id"]), ("version", version),
                              ("api", manifest["api"]), ("side", manifest["side"]),
                              ("capabilities", manifest["capabilities"])):
            if actual.get(key) != expected:
                raise ValueError(f"Package manifest has an unexpected {key}")
        if wasm:
            if "native" in actual or "mod.wasm" not in names:
                raise ValueError("Expected a compiled WebAssembly package")
            with archive.open("mod.wasm") as module:
                if module.read(len(WASM_HEADER)) != WASM_HEADER or not module.read(1):
                    raise ValueError("Package has no valid WebAssembly module header")
            cargo = archive_toml(archive, "Cargo.toml")
            build_pin = (cargo.get("package", {}).get("metadata", {})
                         .get("horizon", {}).get("sdk"))
            if build_pin != manifest["native"]["horizon"]:
                raise ValueError("WebAssembly source metadata has the wrong SDK pin")
        elif "mod.wasm" in names or actual.get("native") != manifest["native"]:
            raise ValueError("Native package does not match the intended Horizon build")


def check_registry(cli, data, name, version, manifest, digest, *, wasm):
    kind = "mod" if wasm else "native-mod"
    # Check exactly the bytes that just passed SHA-256, never a second read of a
    # mutable staging file or a second download from the published URL.
    with tempfile.TemporaryDirectory(prefix="lootr-registry-") as directory:
        package = Path(directory) / name
        package.write_bytes(data)
        try:
            result = subprocess.run(
                [str(cli), "check", str(package), "--kind", kind, "--json"],
                capture_output=True, text=True, encoding="utf-8", timeout=60, check=False,
            )
        except subprocess.TimeoutExpired as exc:
            raise ValueError(f"Horizon registry check timed out: {name}") from exc
    try:
        response = json.loads(result.stdout)
    except (ValueError, TypeError) as exc:
        raise ValueError(f"Horizon registry checker did not return JSON: {name}") from exc
    if not isinstance(response, dict):
        raise ValueError(f"Horizon registry checker did not return a report: {name}")
    if result.returncode or response.get("ok") is not True:
        reason = response.get("error") or f"checker exited {result.returncode}"
        raise ValueError(f"Horizon registry rejected {name}: {reason}")
    report = response.get("report")
    expected = {"id": manifest["id"], "version": version, "kind": kind,
                "wasm": wasm, "sha256": digest, "size": len(data)}
    if not wasm:
        expected["game"] = manifest["native"]["game"]
    if not isinstance(report, dict) or any(report.get(key) != value for key, value in expected.items()):
        raise ValueError(f"Horizon registry checker reported different package facts: {name}")
    return report


def verify(version, manifest, native_digest, wasm_digest, read, *, registry_cli=None):
    if not VERSION.fullmatch(version) or manifest.get("version") != version:
        raise ValueError("Use the version from the verified release source manifest")
    if manifest.get("id") != "lootr":
        raise ValueError("Expected the project's Lootr manifest")
    verified = {}
    for variant, want in (("native", native_digest), ("wasm", wasm_digest)):
        if want is None and variant == "wasm":
            continue
        want = expected_digest(want)
        suffix = "-wasm" if variant == "wasm" else ""
        name = f"lootr-{version}{suffix}.hmod"
        sidecar = read(version, f"{name}.sha256", MAX_SIDECAR_BYTES)
        listed = sidecar_digest(sidecar, name)
        if listed != want:
            raise ValueError(f"Published checksum differs from the verified pre-upload digest: {name}")
        data = read(version, name, MAX_PACKAGE_BYTES)
        actual = hashlib.sha256(data).hexdigest()
        if actual != want:
            raise ValueError(f"Package SHA-256 differs from the verified pre-upload digest: {name}")
        check_archive(data, version, manifest, wasm=variant == "wasm")
        facts = {"asset": release_url(version, name),
                 "checksum": release_url(version, f"{name}.sha256"),
                 "sha256": actual, "bytes": len(data)}
        if registry_cli is not None:
            facts["registry"] = check_registry(registry_cli, data, name, version, manifest, actual,
                                               wasm=variant == "wasm")
        verified[variant] = facts
    return verified


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--version", required=True, help="Release version without its leading v")
    parser.add_argument("--native-sha256", required=True, help="Recorded digest of the verified build")
    parser.add_argument("--wasm-sha256", help="Recorded digest if WebAssembly was also published")
    parser.add_argument("--registry-cli", type=Path,
                        help="cargo-horizon-mod executable built at the Horizon registry's pin")
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument("--download", action="store_true", help="Fetch fresh assets from GitHub")
    source.add_argument("--directory", type=Path, help="Verify files already downloaded together")
    args = parser.parse_args(argv)
    try:
        manifest = tomllib.loads((ROOT / "horizon-mod.toml").read_text(encoding="utf-8"))
        read = download if args.download else directory_reader(args.directory)
        registry_cli = args.registry_cli.resolve(strict=True) if args.registry_cli else None
        assets = verify(args.version, manifest, args.native_sha256, args.wasm_sha256, read,
                        registry_cli=registry_cli)
    except (OSError, KeyError, AttributeError, ValueError, zipfile.BadZipFile) as exc:
        print(f"Release asset verification failed: {exc}", file=sys.stderr)
        return 1
    print(json.dumps({"repository": REPO, "tag": f"v{args.version}",
                      "source": "fresh GitHub download" if args.download else "local files",
                      "assets": assets}, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
