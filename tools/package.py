"""Build and check the native source package with the pinned official CLI."""
import argparse
import hashlib
from pathlib import Path
import shutil
import subprocess
import tempfile
import tomllib
import zipfile

from sdk import ROOT, REV, package_sdk


def package(cli):
    manifest = tomllib.loads((ROOT / "horizon-mod.toml").read_text())
    if manifest["native"]["horizon"] != REV:
        raise ValueError("The manifest and SDK use different Horizon revisions")
    with tempfile.TemporaryDirectory(prefix="lootr-package-") as work:
        stage = Path(work) / "source"
        stage.mkdir()
        for name in ("src", "assets", "data"):
            shutil.copytree(ROOT / name, stage / name)
        for name in ("Cargo.toml", "Cargo.lock", "horizon-mod.toml", "LICENSE", "LICENSE-Lootr", "NOTICE.md"):
            shutil.copyfile(ROOT / name, stage / name)
        package_sdk(stage)
        subprocess.run([cli, "build"], cwd=stage, check=True)
        archive = stage / "target" / "horizon-mod" / f"{manifest['id']}.hmod"
        subprocess.run([cli, "check", str(archive), "--json"], cwd=stage, check=True)
        unpacked = Path(work) / "unpacked"
        with zipfile.ZipFile(archive) as contents:
            for name in (
                "horizon-mod.toml", "src/lib.rs", "src/storage.rs", "src/lifecycle.rs",
                "src/advancements.rs", "src/ambient.rs", "src/barrel_view.rs",
                "src/claim_feedback.rs",
                "src/claim_view.rs", "src/container_sounds.rs", "Cargo.lock", "LICENSE", "LICENSE-Lootr", "NOTICE.md",
                "data/lootr/horizon/block/lootr_chest.json", "assets/lootr/lang/en_us.json",
                *(f"data/lootr/advancement/{name}.json"
                  for name in ("root", "1chest", "trapped_chest", "1barrel", "1shulker",
                               "10loot", "25loot", "50loot", "100loot")),
            ):
                contents.getinfo(name)
            contents.extractall(unpacked)
        package_sdk(unpacked)
        subprocess.run([cli, "check"], cwd=unpacked, check=True)
        output = ROOT / "dist" / f"{manifest['id']}-{manifest['version']}.hmod"
        output.parent.mkdir(exist_ok=True)
        shutil.copyfile(archive, output)
    digest = hashlib.sha256(output.read_bytes()).hexdigest()
    output.with_suffix(".hmod.sha256").write_text(f"{digest}  {output.name}\n", encoding="ascii")
    print(f"{output.name}  SHA-256 {digest}", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", default=shutil.which("cargo-horizon-mod"),
                        help="Official cargo-horizon-mod from the pinned Horizon revision")
    args = parser.parse_args()
    if not args.cli:
        parser.error("install the pinned CLI or pass --cli")
    package(str(Path(args.cli).resolve()))
