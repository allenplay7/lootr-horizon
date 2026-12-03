"""Check or package the disposable storage probe. The probe is never bundled with Lootr."""
import argparse
from pathlib import Path
import shutil
import subprocess
import tempfile
import zipfile

from sdk import ROOT, package_sdk


def run(cli):
    with tempfile.TemporaryDirectory(prefix="lootr-storage-probe-") as work:
        stage = Path(work) / "probe"
        shutil.copytree(ROOT / "tests/fixtures/storage-probe", stage)
        shutil.copyfile(ROOT / "LICENSE", stage / "LICENSE")
        package_sdk(stage)
        commands = [
            ["rustfmt", "+1.99.1", "--check", "--edition", "2024", "src/lib.rs"],
            ["cargo", "+1.99.1", "clippy", "--all-targets", "--locked", "--", "-D", "warnings"],
            ["cargo", "+1.99.1", "test", "--locked"],
            ["cargo", "+1.99.1", "check", "--locked", "--target", "wasm32-unknown-unknown"],
        ]
        for command in commands:
            subprocess.run(command, cwd=stage, check=True)
        if cli:
            subprocess.run([cli, "build"], cwd=stage, check=True)
            archive = stage / "target/horizon-mod/lootr_storage_probe.hmod"
            subprocess.run([cli, "check", str(archive), "--json"], cwd=stage, check=True)
            with zipfile.ZipFile(archive) as package:
                for required in (
                    "src/packets.rs",
                    "src/rollback.rs",
                    "data/lootr_storage_probe/horizon/block/sync_control.json",
                ):
                    package.getinfo(required)
            destination = ROOT / "dist" / "lootr_storage_probe.hmod"
            destination.parent.mkdir(exist_ok=True)
            shutil.copyfile(archive, destination)
            print(destination)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", type=Path, help="also build with the pinned cargo-horizon-mod")
    args = parser.parse_args()
    run(str(args.cli.resolve()) if args.cli else None)
