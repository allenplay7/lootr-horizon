"""Build native and Wasm Lootr milestone candidates on Flowberry Windows."""
import os
import hashlib
from pathlib import Path
import shutil
import subprocess
import sys
import tomllib
import zipfile


source = Path(sys.argv[1]).resolve(strict=True)
sys.path.insert(0, str(source / "tools"))
from sdk import REV, package_sdk

cli = shutil.which("cargo-horizon-mod")
if not cli:
    raise RuntimeError("The pinned cargo-horizon-mod is not installed on Flowberry")

manifest = tomllib.loads((source / "horizon-mod.toml").read_text())
crate = tomllib.loads((source / "Cargo.toml").read_text())
version = manifest["version"]
if crate["package"]["version"] != version:
    raise ValueError("Cargo and Horizon manifest versions differ")
output = Path(os.environ["RUNNER_TEMP"]) / "lootr-milestone-candidates"
if output.exists():
    shutil.rmtree(output)
output.mkdir()

for mode, wasm in (("native", False), ("wasm", True)):
    stage = output / mode
    stage.mkdir()
    for name in ("src", "assets", "data"):
        shutil.copytree(source / name, stage / name)
    for name in ("Cargo.toml", "Cargo.lock", "horizon-mod.toml", "LICENSE", "LICENSE-Lootr", "NOTICE.md"):
        shutil.copyfile(source / name, stage / name)
    if wasm:
        manifest = stage / "horizon-mod.toml"
        manifest.write_text(manifest.read_text().partition("[native]")[0].rstrip() + "\n")
        with (stage / "Cargo.toml").open("a", encoding="utf-8") as metadata:
            metadata.write(f'\n[package.metadata.horizon]\nsdk = "{REV}"\n')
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
    candidate = output / name
    shutil.copyfile(archive, candidate)
    digest = hashlib.sha256(candidate.read_bytes()).hexdigest()
    candidate.with_suffix(".hmod.sha256").write_text(f"{digest}  {name}\n", encoding="ascii")
    print(name, REV, digest, flush=True)
