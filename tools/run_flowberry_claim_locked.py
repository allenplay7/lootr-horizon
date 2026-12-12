"""Run checkout tests with only pinned, disposable Windows tools."""
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tempfile

checkout = Path(sys.argv[1]).resolve(strict=True)
sys.path.insert(0, str(checkout / "tools"))
from check_windows_runtime import RUST_RELEASE, TARGET, fetch
from windows_native_fixture import Builder

with tempfile.TemporaryDirectory(prefix="lootr-test-", dir=os.environ["RUNNER_TEMP"]) as folder:
    work = Path(folder)
    builder = Builder(work / "pin")
    name = f"cargo-{builder.compiler}-{TARGET}"
    archive = work / f"{name}.tar.gz"
    fetch(f"{RUST_RELEASE}/{archive.name}", archive, 18_659_998,
          "57e54617be4420dbb967ca8293f5ace7168104ac12efa9dc7c5c3bda112f8b36")
    with tarfile.open(archive, "r:gz") as package:
        binaries = [m for m in package.getmembers() if m.isfile() and m.name.endswith("/bin/cargo.exe")]
        if len(binaries) != 1:
            raise ValueError("Expected exactly one official cargo.exe")
        with package.extractfile(binaries[0]) as source, (work / "cargo.exe").open("xb") as target:
            shutil.copyfileobj(source, target)
    env = builder.env | {
        "RUSTC": str(builder.rustc),
        "RUSTDOC": str(builder.rustc.with_name("rustdoc.exe")),
        "CARGO_HOME": str(work / "cargo-home"),
        "CARGO_TARGET_DIR": str(work / "target"),
        "CARGO_INCREMENTAL": "0",
        "CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER": str(builder.mingw / "gcc.exe"),
    }
    for command in ([sys.executable, "tools/sdk.py"],
                    [sys.executable, "-m", "unittest", "discover", "-s", "tools", "-p", "test_check_*.py"],
                    [work / "cargo.exe", "test", "--locked"]):
        subprocess.run(command, cwd=checkout, env=env, check=True)
