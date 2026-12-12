"""Smoke-test the exact Windows SDK client in a disposable runner profile."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tarfile
import tempfile
from zipfile import ZipFile

from sdk import INDEX_SHA256, REV, SDK_INPUTS, verified

TARGET = "x86_64-pc-windows-gnu"
# These runtime dependency pins come from launcher/src/rust_toolchain.rs
# at the same Horizon revision as the SDK, not from machine-wide PATH.
RUST_RELEASE = "https://static.rust-lang.org/dist/2026-10-15"
RUST_STD_SHA = "6546651238a3ac092b763511be524ca6eda6103e5d47342416923be1b3ce837c"
MINGW_URL = ("https://github.com/brechtsanders/winlibs_mingw/releases/download/"
             "16.2.0posix-23.1.3-14.0.0-msvcrt-r3/"
             "winlibs-x86_64-posix-seh-gcc-16.2.0-mingw-w64msvcrt-14.0.0-r3.zip")
MINGW_SHA = "62af32ea58acdea1318ea5dd8eb7017eaee694dd40b269d52a59c769dcfefb82"


def fetch(url, output, size, digest):
    subprocess.run([
        "curl.exe", "--fail", "--location", "--silent", "--show-error",
        "--max-time", "240", "--max-filesize", str(size), "--output", str(output), url,
    ], check=True)
    with output.open("rb") as data:
        if hashlib.file_digest(data, "sha256").hexdigest() != digest or output.stat().st_size != size:
            raise ValueError(f"Wrong size or checksum for {output.name}")


def smoke(root):
    index = json.loads(verified((SDK_INPUTS / "sdk.json").read_bytes(), INDEX_SHA256, "sdk.json"))
    if index["build"]["commit"] != REV or index["toolchain"]["rust"] != "1.99.1":
        raise ValueError("Windows runtime prerequisites need a fresh check for this SDK revision")
    name = f"runtime-{TARGET}.tar.xz"
    archive = root / name
    expected = index["assets"][name]
    fetch(f"https://dl.playhorizon.dev/sdk-{REV}/{name}", archive, expected["size"], expected["sha256"])
    install = root / "runtime"
    with tarfile.open(archive, "r:xz") as contents:
        contents.extractall(install, filter="data")
    metadata = json.loads((install / "horizon-prebuilt.json").read_text())
    if (metadata["commit"], metadata["target"], metadata["side"]) != (REV, TARGET, "client"):
        raise ValueError("Wrong Horizon runtime identity")
    deps = install / "deps"

    name = f"rust-std-{index['toolchain']['rust']}-{TARGET}.tar.gz"
    std = root / name
    fetch(f"{RUST_RELEASE}/{name}", std, 44_957_351, RUST_STD_SHA)
    with tarfile.open(std, "r:gz") as contents:
        libraries = [row for row in contents.getmembers() if row.isfile()
                     and re.fullmatch(r"std-[0-9a-f]+\.dll", Path(row.name).name)]
        if len(libraries) != 1:
            raise ValueError("Expected exactly one Rust standard library DLL")
        dll = libraries[0]
        with contents.extractfile(dll) as source, (deps / Path(dll.name).name).open("xb") as out:
            shutil.copyfileobj(source, out)

    mingw = root / "mingw.zip"
    fetch(MINGW_URL, mingw, 277_203_392, MINGW_SHA)
    with ZipFile(mingw) as contents:
        for name in ("libgcc_s_seh-1.dll", "libwinpthread-1.dll"):
            with contents.open(f"mingw64/bin/{name}") as source, (deps / name).open("xb") as out:
                shutil.copyfileobj(source, out)

    home = root / "profile"
    home.mkdir()
    env = os.environ | {
        "PATH": str(deps) + os.pathsep + os.environ["PATH"],
        "HORIZON_HOME": str(home), "APPDATA": str(home), "LOCALAPPDATA": str(home),
    }
    client = install / "bin/horizon-client.exe"
    launch = subprocess.run([str(client), "--launch-api"], cwd=home, env=env, timeout=30,
                            check=True, capture_output=True, text=True, encoding="utf-8")
    reply = json.loads(launch.stdout)
    if (reply["minecraft"] != index["build"]["game"]
            or index["content_api"] not in reply["content"]["mod"]["api"]
            or reply["content"]["native_mod"]["exact_build"] is not True):
        raise ValueError("Windows executable reports the wrong Minecraft or mod API")
    print(f"Windows Horizon SDK {REV} reports Minecraft {reply['minecraft']} "
          f"and mod API {index['content_api']}; no world or mod was opened.", flush=True)


if __name__ == "__main__":
    if os.name != "nt":
        raise SystemExit("Run the executable smoke test on Windows")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--scratch", type=Path, required=True)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="lootr-win-", dir=args.scratch) as directory:
        smoke(Path(directory).resolve())
