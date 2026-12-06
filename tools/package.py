"""Build a checked native or WebAssembly package with the pinned Horizon CLI."""
import argparse
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import tempfile
import tomllib
import zipfile

from sdk import ROOT, REV, package_sdk

RUNTIME_DIRS = ("src", "assets", "data")
METADATA = ("Cargo.toml", "Cargo.lock", "LICENSE", "LICENSE-Lootr", "NOTICE.md")
REQUIRED_RUNTIME = {
    "src/lib.rs", "src/storage.rs", "src/lifecycle.rs", "src/advancements.rs",
    "src/timer_feedback.rs", "src/container_sounds.rs", "src/private_transfer.rs", "src/claim_feedback.rs",
    "data/lootr/horizon/block/lootr_chest.json", "assets/lootr/lang/en_us.json",
    *(f"data/lootr/advancement/{name}.json"
      for name in ("root", "1chest", "trapped_chest", "1barrel", "1shulker",
                   "10loot", "25loot", "50loot", "100loot")),
}
WASM_HEADER = b"\0asm\x01\0\0\0"


def stage_wasm(stage):
    """Move the build pin to the location the CLI expects for guest mods."""
    manifest_path = stage / "horizon-mod.toml"
    original = manifest_path.read_text(encoding="utf-8")
    parsed = tomllib.loads(original)
    native = parsed.pop("native", {})
    if native.get("horizon") != REV or "wasm" in parsed:
        raise ValueError("expected the native manifest pinned to the bundled SDK")
    header, marker, _ = original.rpartition("\n[native]\n")
    if not marker or tomllib.loads(header) != parsed:
        raise ValueError("could not remove the native section without changing other metadata")
    manifest_path.write_text(header.rstrip() + "\n", encoding="utf-8", newline="\n")
    cargo = stage / "Cargo.toml"
    with cargo.open("a", encoding="utf-8", newline="\n") as file:
        file.write(f'\n[package.metadata.horizon]\nsdk = "{REV}"\n')


def package_digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def validate_report(report, manifest, digest, *, wasm):
    expected = {
        "id": manifest["id"],
        "version": manifest["version"],
        "kind": "mod" if wasm else "native-mod",
        "sha256": digest,
    }
    if not wasm:
        native = manifest["native"]
        expected["game"] = native["game"]
        expected["api"] = f"native-1/{native['horizon']}/{native['mixins']}"
    else:
        expected["api"] = manifest["api"]
        expected["side"] = manifest["side"]
        expected["capabilities"] = manifest["capabilities"]
    if report.get("ok") is not True or not isinstance(report.get("report"), dict):
        raise ValueError("Horizon did not report a valid package")
    for key, value in expected.items():
        if report["report"].get(key) != value:
            raise ValueError(f"Horizon reported unexpected package {key}")


def validate_contents(archive, stage, *, wasm):
    runtime = {
        path.relative_to(stage).as_posix(): path
        for directory in RUNTIME_DIRS
        for path in (stage / directory).rglob("*")
        if path.is_file()
    }
    if missing := REQUIRED_RUNTIME - runtime.keys():
        raise ValueError(f"required runtime files missing from staged source: {sorted(missing)}")
    with zipfile.ZipFile(archive) as contents:
        names = contents.namelist()
        if len(set(names)) != len(names):
            raise ValueError("package contains duplicate entry names")
        expected = {"horizon-mod.toml", "uses.json", *METADATA, *runtime}
        if wasm:
            expected.add("mod.wasm")
        if set(names) != expected:
            missing, extra = sorted(expected - set(names)), sorted(set(names) - expected)
            raise ValueError(f"unexpected archive files (missing={missing}, extra={extra})")
        for name, path in runtime.items():
            if contents.read(name) != path.read_bytes():
                raise ValueError(f"packaged runtime file differs from source: {name}")
        if wasm:
            with contents.open("mod.wasm") as module:
                if module.read(len(WASM_HEADER)) != WASM_HEADER or not module.read(1):
                    raise ValueError("package has no compiled WebAssembly module")


def package(cli, *, wasm=False):
    manifest = tomllib.loads((ROOT / "horizon-mod.toml").read_text(encoding="utf-8"))
    if manifest["native"]["horizon"] != REV:
        raise ValueError("The manifest and SDK use different Horizon revisions")
    with tempfile.TemporaryDirectory(prefix="lootr-package-") as work:
        stage = Path(work) / "source"
        stage.mkdir()
        for name in RUNTIME_DIRS:
            shutil.copytree(ROOT / name, stage / name)
        for name in ("horizon-mod.toml", *METADATA):
            shutil.copyfile(ROOT / name, stage / name)
        if wasm:
            stage_wasm(stage)
        package_sdk(stage)

        flags = ["--wasm"] if wasm else []
        subprocess.run([cli, "build", *flags], cwd=stage, check=True)
        archive = stage / "target" / "horizon-mod" / f"{manifest['id']}.hmod"
        report = subprocess.check_output([cli, "check", str(archive), "--json"], cwd=stage, text=True)
        digest = package_digest(archive)
        validate_report(json.loads(report), manifest, digest, wasm=wasm)
        validate_contents(archive, stage, wasm=wasm)
        print(report.strip(), flush=True)

        if not wasm:
            unpacked = Path(work) / "unpacked"
            with zipfile.ZipFile(archive) as contents:
                contents.extractall(unpacked)
            package_sdk(unpacked)
            subprocess.run([cli, "check"], cwd=unpacked, check=True)

        suffix = "-wasm" if wasm else ""
        output = ROOT / "dist" / f"{manifest['id']}-{manifest['version']}{suffix}.hmod"
        output.parent.mkdir(exist_ok=True)
        shutil.copyfile(archive, output)
    if package_digest(output) != digest:
        raise ValueError("the copied package does not match the checked archive")
    output.with_suffix(".hmod.sha256").write_text(f"{digest}  {output.name}\n", encoding="ascii")
    print(f"{output.name}  SHA-256 {digest}", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", default=shutil.which("cargo-horizon-mod"),
                        help="Official cargo-horizon-mod from the pinned Horizon revision")
    parser.add_argument("--wasm", action="store_true",
                        help="build a separate compiled WebAssembly .hmod")
    args = parser.parse_args()
    if not args.cli:
        parser.error("install the pinned CLI or pass --cli")
    package(str(Path(args.cli).resolve()), wasm=args.wasm)
