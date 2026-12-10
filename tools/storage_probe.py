"""Check or package the disposable storage probe. The probe is never bundled with Lootr."""
import argparse
from pathlib import Path
import shutil
import subprocess
import tempfile
import zipfile

from sdk import REV, ROOT, package_sdk


def run(cli, wasm=False):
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
            if wasm:
                manifest = stage / "horizon-mod.toml"
                manifest.write_text(manifest.read_text().partition("[native]")[0].rstrip() + "\n")
                with (stage / "Cargo.toml").open("a", encoding="utf-8") as metadata:
                    metadata.write(f'\n[package.metadata.horizon]\nsdk = "{REV}"\n')
            subprocess.run([cli, "build", *(["--wasm"] if wasm else [])], cwd=stage, check=True)
            archive = stage / "target/horizon-mod/lootr_storage_probe.hmod"
            subprocess.run([cli, "check", str(archive), "--json"], cwd=stage, check=True)
            with zipfile.ZipFile(archive) as package:
                for required in (
                    "src/lib.rs",
                    "src/loot_adapter.rs",
                    "src/packets.rs",
                    "src/rollback.rs",
                    "src/stocked_swap.rs",
                    "src/view_only.rs",
                    "data/lootr_storage_probe/horizon/block/sync_control.json",
                ):
                    if package.read(required) != (stage / required).read_bytes():
                        raise ValueError(f"Packaged probe does not match checked input: {required}")
                if wasm:
                    with package.open("mod.wasm") as module:
                        if module.read(8) != b"\0asm\x01\0\0\0":
                            raise ValueError("Packaged probe has an invalid Wasm module header")
            name = f"{archive.stem}-wasm{archive.suffix}" if wasm else archive.name
            destination = ROOT / "dist" / name
            destination.parent.mkdir(exist_ok=True)
            shutil.copyfile(archive, destination)
            print(destination)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", type=Path, help="also build with the pinned cargo-horizon-mod")
    parser.add_argument("--wasm", action="store_true", help="package the Wasm probe instead of native source")
    args = parser.parse_args()
    if args.wasm and not args.cli:
        parser.error("--wasm requires --cli")
    run(str(args.cli.resolve(strict=True)) if args.cli else None, args.wasm)
