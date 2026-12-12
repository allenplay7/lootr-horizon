"""Install trusted native Lootr packages against the pinned Windows API SDK."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import tarfile
from zipfile import ZipFile

from check_windows_runtime import MINGW_SHA, MINGW_URL, RUST_RELEASE, RUST_STD_SHA, TARGET, fetch
from linux_native_fixture import TEMPLATE, digest, extract_package, render_entry, sdk_index, stage_claim_gesture_probe
from sdk import REV

RUST_VERSION = "1.99.1"
COMPONENTS = {
    "rustc": (161_274_138, "43b17e9a9134ea72562bfbb23728a830f671ea9be1db6a72597a8d240e986b35"),
    "rust-std": (44_957_351, RUST_STD_SHA),
    "rust-mingw": (9_594_887, "30263d7bb4fd0bf63a153afe36d7fc102f929a7d42781651c6b3a03a414ba428"),
}


class Builder:
    def __init__(self, root):
        root.mkdir()
        self.index = sdk_index()
        self.compiler = self.index["toolchain"]["rust"]
        if self.compiler != RUST_VERSION:
            raise ValueError("Refresh the Windows compiler pins for this Horizon SDK")
        for kind in ("runtime", "api"):
            name = f"{kind}-{TARGET}.tar.xz"
            asset = self.index["assets"][name]
            archive = root / name
            fetch(f"https://dl.playhorizon.dev/sdk-{REV}/{name}", archive, asset["size"], asset["sha256"])
            with tarfile.open(archive, "r:xz") as package:
                package.extractall(root / kind, filter="data")
            archive.unlink()
        self.api, self.runtime = root / "api", root / "runtime"

        sysroot = root / "rust"
        for component, (size, checksum) in COMPONENTS.items():
            dist = f"{component}-{self.compiler}-{TARGET}"
            archive = root / f"{dist}.tar.gz"
            fetch(f"{RUST_RELEASE}/{archive.name}", archive, size, checksum)
            with tarfile.open(archive, "r:gz") as package:
                package.extractall(root, filter="data")
            extracted = root / dist
            component_dirs = [path for path in extracted.iterdir()
                              if path.is_dir() and (path.name == component or path.name == f"{component}-{TARGET}")]
            if len(component_dirs) != 1:
                raise ValueError(f"Unexpected Rust component layout in {archive.name}")
            for subdir in ("bin", "lib"):
                files = component_dirs[0] / subdir
                if files.is_dir():
                    shutil.copytree(files, sysroot / subdir, dirs_exist_ok=True)
            shutil.rmtree(extracted)
            archive.unlink()
        mingw_zip = root / "mingw.zip"
        fetch(MINGW_URL, mingw_zip, 277_203_392, MINGW_SHA)
        with ZipFile(mingw_zip) as package:
            package.extractall(root)
        mingw_zip.unlink()
        self.mingw = root / "mingw64/bin"
        self.std = sysroot / "lib/rustlib" / TARGET / "lib"
        self.rustc = sysroot / "bin/rustc.exe"
        self.deps = self.runtime / "deps"
        self.env = os.environ | {
            "PATH": os.pathsep.join(map(str, (self.mingw, self.std, os.environ["PATH"]))),
        }
        reported = subprocess.check_output([self.rustc, "-vV"], env=self.env, text=True).strip()
        details = json.loads((self.runtime / "horizon-prebuilt.json").read_text())
        if ((details.get("commit"), details.get("side"), details.get("target"))
                != (REV, "client", TARGET) or details["rustc"].strip() != reported):
            raise ValueError("Windows runtime does not match the pinned revision and compiler")
        for pattern, directory in (("std-*.dll", self.std), ("libgcc_s_seh-1.dll", self.mingw),
                                   ("libwinpthread-1.dll", self.mingw)):
            matches = list(directory.glob(pattern))
            if len(matches) != 1:
                raise ValueError(f"Missing or ambiguous Windows runtime dependency {pattern}")
            shutil.copy2(matches[0], self.deps)

    def install(self, archive, output, *, claim_gestures=False):
        package = output / "horizon-native-mods/lootr"
        version = extract_package(archive, package, self.index)
        staged = output / "staged"
        shutil.copytree(package / "src", staged)
        source = staged / "lib.rs"
        if claim_gestures:
            stage_claim_gesture_probe(staged)
        identity, entry = render_entry((self.api / TEMPLATE).read_text(), version, self.compiler)
        (staged / "__horizon_entry.rs").write_text(entry)
        with source.open("a") as code:
            code.write('\n#[allow(unsafe_code)]\n#[path = "__horizon_entry.rs"] mod __horizon_entry;\n')
        library = output / "lootr_horizon.dll"
        subprocess.run([
            self.rustc, "--edition=2024", "-C", "prefer-dynamic", "-C", "opt-level=3",
            "-C", f"linker={self.mingw / 'gcc.exe'}", "-C", "metadata=lootr",
            "--crate-type=dylib", "--crate-name=lootr_horizon",
            *(f"-Ldependency={path}" for path in (self.api / "deps", self.api / "host", self.deps, output)),
            f"-Lnative={self.api / 'native'}",
            f"--extern=mod_api={self.deps / 'mod_api.dll'}",
            f"--extern=mod_vocab={self.deps / 'mod_vocab.dll'}",
            "-o", library, source,
        ], env=self.env, check=True)
        executable = output / "horizon-client.exe"
        shutil.copy2(self.runtime / "bin/horizon-client.exe", executable)
        (output / "native-mods.json").write_text(json.dumps({"libraries": [{
            "file": library.name, "kind": "mod", "mod": "lootr",
            "sha256": digest(library), "identity": identity,
        }]}))
        return {side: (executable, self.deps, version) for side in ("server", "client")}
