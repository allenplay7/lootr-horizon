"""Exercise pinned Lootr archives on a real Windows Horizon loopback fixture."""
import argparse
import json
import os
from pathlib import Path
import shutil
import tempfile
from types import SimpleNamespace
from zipfile import ZipFile

import check_linux_gameplay as gameplay
from check_windows_runtime import fetch
from sdk import REV

NIGHTLY = "nightly-2026-12-06-11cd443"
WINDOWS_BYTES = 84_028_751
WINDOWS_SHA256 = "1a0dd54a0746cdd0a5495f98ce4a5249e8b25e6e3fe67228a18b2ea8ae8cbde8"


def install_distribution(root):
    if not REV.startswith(NIGHTLY.rsplit("-", 1)[1]):
        raise ValueError("Refresh the signed Windows distribution pin before running this fixture")
    archive = root / "horizon-windows-x64.zip"
    fetch(f"https://dl.playhorizon.dev/{NIGHTLY}/{archive.name}", archive,
          WINDOWS_BYTES, WINDOWS_SHA256)
    with ZipFile(archive) as package:
        package.extractall(root)
    directory = root / "horizon-windows-x64"
    for member in ("horizon-client.exe", "horizon-wasm-std.wasm"):
        if not (directory / member).is_file():
            raise RuntimeError(f"Pinned Windows distribution lacks {member}")
    return directory


def run(cfg):
    for marker in ("horizon-prepare.json", "horizon-resources.json", "data"):
        if not (cfg.resources / marker).exists():
            raise ValueError(f"Missing prepared resource {marker}")
    packages = {"candidate": {"sha256": gameplay.digest(cfg.candidate),
                               "version": gameplay.version(cfg.candidate)}}
    if cfg.baseline:
        packages["baseline"] = {"sha256": gameplay.digest(cfg.baseline),
                                "version": gameplay.version(cfg.baseline)}
        if packages["baseline"]["version"] == packages["candidate"]["version"]:
            raise ValueError("An upgrade requires two different archive versions")
    output = Path(tempfile.mkdtemp(prefix="lootr-winplay-", dir=cfg.output_dir))
    print(f"Windows disposable fixture output: {output}", flush=True)
    try:
        distribution = install_distribution(output)
        args = SimpleNamespace(windows_runtime=distribution, candidate=cfg.candidate,
                               resources=cfg.resources)
        gameplay.scenario(args, output / "fresh")
        passed = ["fresh"]
        if cfg.baseline:
            gameplay.scenario(args, output / "upgrade", cfg.baseline)
            passed.append("upgrade")
    except Exception:
        for log in sorted(output.glob("*/*/*.log")):
            print(f"\n{log.relative_to(output)}", flush=True)
            print("\n".join(log.read_text(errors="replace").splitlines()[-100:]), flush=True)
        raise
    finally:
        for folder in output.glob("*/*/.horizon-cache"):
            shutil.rmtree(folder)
    receipt = {"host": REV, "platform": "windows-x64", "package_type": "wasm",
               "players": 2, "authentication": "offline-loopback", "passed": passed,
               "packages": packages}
    (output / "result.json").write_text(json.dumps(receipt, indent=2) + "\n")
    print(json.dumps(receipt), flush=True)


if __name__ == "__main__":
    if os.name != "nt":
        raise SystemExit("Run this fixture on the Windows runner")
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("candidate", "baseline", "resources", "output-dir"):
        parser.add_argument("--" + key, type=Path, required=key != "baseline")
    options = parser.parse_args()
    for key, path in vars(options).items():
        if path is not None:
            setattr(options, key, path.resolve(strict=True))
    run(options)
