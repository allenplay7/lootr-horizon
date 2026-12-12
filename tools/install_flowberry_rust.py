"""Install pinned Windows GNU Rust on Flowberry without relying on WSL bash."""
import hashlib
import os
from pathlib import Path
import re
import subprocess
import urllib.request
from zipfile import ZipFile


target = "x86_64-pc-windows-gnu"
base = f"https://static.rust-lang.org/rustup/dist/{target}/rustup-init.exe"
root = Path(os.environ["RUNNER_TEMP"]) / "lootr-rustup"
root.mkdir(exist_ok=True)
installer = root / "rustup-init.exe"
checksum = urllib.request.urlopen(base + ".sha256", timeout=60).read().decode().strip().split()[0]
if not re.fullmatch(r"[0-9a-f]{64}", checksum):
    raise ValueError("Invalid official rustup checksum response")
with urllib.request.urlopen(base, timeout=180) as response:
    installer.write_bytes(response.read())
if hashlib.sha256(installer.read_bytes()).hexdigest() != checksum:
    raise ValueError("rustup-init.exe does not match its official SHA-256")
subprocess.run([
    installer,
    "-y",
    "--no-modify-path",
    "--profile", "minimal",
    "--default-host", target,
    "--default-toolchain", "1.99.1",
], check=True)
cargo_bin = Path.home() / ".cargo/bin"
subprocess.run([cargo_bin / "rustup.exe", "target", "add", "wasm32-unknown-unknown",
                "--toolchain", "1.99.1"], check=True)
subprocess.run([cargo_bin / "rustup.exe", "component", "add", "rust-src",
                "--toolchain", "1.99.1"], check=True)
subprocess.run([cargo_bin / "rustc.exe", "+1.99.1", "-vV"], check=True)

mingw_url = ("https://github.com/brechtsanders/winlibs_mingw/releases/download/"
             "16.2.0posix-23.1.3-14.0.0-msvcrt-r3/"
             "winlibs-x86_64-posix-seh-gcc-16.2.0-mingw-w64msvcrt-14.0.0-r3.zip")
mingw_sha256 = "62af32ea58acdea1318ea5dd8eb7017eaee694dd40b269d52a59c769dcfefb82"
mingw_archive = root / "mingw.zip"
subprocess.run(["curl.exe", "--fail", "--location", "--silent", "--show-error",
                "--max-time", "300", "--max-filesize", "277203392",
                "--output", mingw_archive, mingw_url], check=True)
with mingw_archive.open("rb") as archive_data:
    mingw_digest = hashlib.file_digest(archive_data, "sha256").hexdigest()
if mingw_archive.stat().st_size != 277_203_392 or mingw_digest != mingw_sha256:
    raise ValueError("MinGW archive does not match the pinned SHA-256")
with ZipFile(mingw_archive) as package:
    package.extractall(root)
gcc = root / "mingw64/bin/gcc.exe"
if not gcc.is_file():
    raise ValueError("Pinned MinGW archive lacks gcc.exe")
with Path(os.environ["GITHUB_PATH"]).open("a") as path_file:
    path_file.write(str(cargo_bin) + "\n")
    path_file.write(str(gcc.parent) + "\n")
with Path(os.environ["GITHUB_ENV"]).open("a") as env_file:
    env_file.write(f"CC={gcc}\n")
    env_file.write(f"CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER={gcc}\n")
