"""Install pinned Windows GNU Rust on Flowberry without relying on WSL bash."""
import hashlib
import os
from pathlib import Path
import re
import subprocess
import urllib.request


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
subprocess.run([cargo_bin / "rustc.exe", "+1.99.1", "-vV"], check=True)
with Path(os.environ["GITHUB_PATH"]).open("a") as path_file:
    path_file.write(str(cargo_bin) + "\n")
