"""Check and optionally package the standalone disposable structure-policy probe."""
import argparse
from pathlib import Path
import shutil
import subprocess
import tempfile
import zipfile

from sdk import ROOT, package_sdk


def run(cli):
    with tempfile.TemporaryDirectory(prefix="lootr-structure-policy-probe-") as work:
        stage = Path(work) / "probe"
        shutil.copytree(ROOT / "tests/fixtures/structure-policy-probe", stage)
        shutil.copyfile(ROOT / "LICENSE", stage / "LICENSE")
        package_sdk(stage)
        commands = (
            ["rustfmt", "+1.99.1", "--check", "--edition", "2024", "src/lib.rs"],
            ["cargo", "+1.99.1", "clippy", "--all-targets", "--locked", "--", "-D", "warnings"],
            ["cargo", "+1.99.1", "test", "--locked"],
            ["cargo", "+1.99.1", "check", "--locked", "--target", "wasm32-unknown-unknown"],
        )
        for command in commands:
            subprocess.run(command, cwd=stage, check=True)
        if cli:
            subprocess.run([cli, "build"], cwd=stage, check=True)
            archive = stage / "target/horizon-mod/lootr_structure_policy_probe.hmod"
            subprocess.run([cli, "check", str(archive), "--json"], cwd=stage, check=True)
            with zipfile.ZipFile(archive) as package:
                if package.read("src/lib.rs") != (stage / "src/lib.rs").read_bytes():
                    raise SystemExit("Packaged probe source does not match checked source")
            destination = ROOT / "dist" / archive.name
            destination.parent.mkdir(exist_ok=True)
            shutil.copyfile(archive, destination)
            print(destination)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", type=Path, help="also build with the pinned cargo-horizon-mod")
    cli = parser.parse_args().cli
    run(str(cli.resolve(strict=True)) if cli else None)
