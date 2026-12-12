"""Build native and Wasm Lootr milestone candidates on Flowberry Windows."""
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import zipfile


source = Path(sys.argv[1]).resolve(strict=True)
sys.path.insert(0, str(source / "tools"))
from sdk import REV, package_sdk

cli = shutil.which("cargo-horizon-mod")
if not cli:
    raise RuntimeError("The pinned cargo-horizon-mod is not installed on Flowberry")

version = "0.4.7-rc.1"
output = Path(os.environ["RUNNER_TEMP"]) / "lootr-milestone-candidates"
if output.exists():
    shutil.rmtree(output)
output.mkdir()


def replace_version(path):
    text = path.read_text()
    changed, count = re.subn(r'(?m)^version = "0\.4\.6"$', f'version = "{version}"', text, count=1)
    if count != 1:
        raise ValueError(f"Expected one Lootr version in {path}")
    path.write_text(changed)


for mode, wasm in (("native", False), ("wasm", True)):
    stage = output / mode
    stage.mkdir()
    for name in ("src", "assets", "data"):
        shutil.copytree(source / name, stage / name)
    for name in ("Cargo.toml", "Cargo.lock", "horizon-mod.toml", "LICENSE", "LICENSE-Lootr", "NOTICE.md"):
        shutil.copyfile(source / name, stage / name)
    replace_version(stage / "Cargo.toml")
    replace_version(stage / "horizon-mod.toml")
    if wasm:
        manifest = stage / "horizon-mod.toml"
        manifest.write_text(manifest.read_text().partition("[native]")[0].rstrip() + "\n")
        with (stage / "Cargo.toml").open("a", encoding="utf-8") as metadata:
            metadata.write(f'\n[package.metadata.horizon]\nsdk = "{REV}"\n')
    lock = stage / "Cargo.lock"
    lock_text = lock.read_text()
    old = 'name = "lootr-horizon"\nversion = "0.4.6"'
    if lock_text.count(old) != 1:
        raise ValueError("Expected one Lootr package entry in Cargo.lock")
    lock.write_text(lock_text.replace(old, f'name = "lootr-horizon"\nversion = "{version}"'))
    package_sdk(stage)
    command = [cli, "build"] + (["--wasm"] if wasm else [])
    subprocess.run(command, cwd=stage, check=True)
    archive = stage / "target/horizon-mod/lootr.hmod"
    subprocess.run([cli, "check", str(archive), "--json"], cwd=stage, check=True)
    with zipfile.ZipFile(archive) as package:
        manifest = package.read("horizon-mod.toml").decode()
        if f'version = "{version}"' not in manifest:
            raise ValueError("Candidate package has the wrong version")
        compiled = "mod.wasm" in package.namelist()
        if compiled != wasm:
            raise ValueError(f"Wrong package kind for {mode}")
    name = f"lootr-{version}{'-wasm' if wasm else ''}.hmod"
    shutil.copyfile(archive, output / name)
    print(name, REV, flush=True)
