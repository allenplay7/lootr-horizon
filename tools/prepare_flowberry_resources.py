"""Prepare a disposable 26.3 resource fixture from the upstream signed pins."""
from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import subprocess
import tempfile
from zipfile import ZipFile

NIGHTLY = "nightly-2026-12-06-11cd443"
WINDOWS_SHA = "1a0dd54a0746cdd0a5495f98ce4a5249e8b25e6e3fe67228a18b2ea8ae8cbde8"


def fetch(url, path, digest, algo):
    path.parent.mkdir(parents=True, exist_ok=True)
    subprocess.run(["curl.exe", "--fail", "--location", "--silent", "--show-error",
                    "--retry", "1", "--max-time", "150", "--output", str(path), url], check=True)
    with path.open("rb") as fd:
        if hashlib.file_digest(fd, algo).hexdigest() != digest:
            raise ValueError(f"{path.name} did not match its upstream digest")


def metadata(path):
    return json.loads(path.read_text(encoding="utf-8"))


def prepare():
    persistent = Path(os.environ["GITHUB_WORKSPACE"]).parent / "lootr-fixtures"
    persistent.mkdir(exist_ok=True)
    output = persistent / (NIGHTLY + "-resources")
    if output.exists():
        raise RuntimeError("A previous resource directory exists. It will not be overwritten.")
    with tempfile.TemporaryDirectory(prefix="lootr-prep-", dir=os.environ["RUNNER_TEMP"]) as w:
        work = Path(w)
        java_archive = work / "jdk25.zip"
        fetch("https://github.com/adoptium/temurin25-binaries/releases/download/"
              "jdk-25.0.5.1%2B2/OpenJDK25U-jdk_x64_windows_hotspot_25.0.5.1_2.zip",
              java_archive, "849d380ab0a64d9098e7d3a2de28beb73841c3b255c8284f019ccd8748c5eb5b", "sha256")
        java_dir = work / "jdk"
        with ZipFile(java_archive) as package:
            package.extractall(java_dir)
        java_home, = (p for p in java_dir.iterdir() if (p / "bin/java.exe").is_file())
        subprocess.run([str(java_home / "bin/java.exe"), "-version"], check=True)
        artifact = work / "horizon-windows-x64.zip"
        fetch(f"https://dl.playhorizon.dev/{NIGHTLY}/{artifact.name}", artifact, WINDOWS_SHA, "sha256")
        with ZipFile(artifact) as package:
            package.extractall(work)
        release = work / "horizon-windows-x64"
        pin = metadata(release / "research-lock.json")["minecraft"]
        version = pin["version"]
        if version != "26.3":
            raise ValueError("Expected the matching Horizon resource version")
        home = work / "minecraft"
        meta = home / "version.json"
        stamp = pin["manifest_sha1"]
        fetch(f"https://piston-meta.mojang.com/v1/packages/{stamp}/{version}.json",
              meta, stamp, "sha1")
        manifest = metadata(meta)
        jobs = []
        for kind in ("client", "server"):
            a = manifest["downloads"][kind]
            if a["sha1"] != pin[kind + "_sha1"]:
                raise ValueError(f"Wrong {kind} jar")
            jobs.append((a["url"], home / f"{kind}.jar", a["sha1"], "sha1"))
        for row in manifest["libraries"]:
            a = row.get("downloads", {}).get("artifact")
            if not a or any(p in a["path"] for p in ("natives-linux", "natives-macos", "-osx-", "linux-aarch", "windows-arm")):
                continue
            rel = PurePosixPath(a["path"])
            if rel.is_absolute() or ".." in rel.parts:
                raise ValueError("Invalid library path in pinned index")
            jobs.append((a["url"], home / "libraries" / rel, a["sha1"], "sha1"))
        asset = manifest["assetIndex"]
        assets = home / "assets"
        asset_index = assets / "indexes" / (asset["id"] + ".json")
        jobs.append((asset["url"], asset_index, asset["sha1"], "sha1"))
        with ThreadPoolExecutor(max_workers=8) as pool:
            list(pool.map(lambda job: fetch(*job), jobs))
        objects = metadata(asset_index)["objects"]
        names = {obj["hash"] for key, obj in objects.items()
                 if any(word in key for word in ("/lang/", "/font/", "/panorama"))}
        with ThreadPoolExecutor(max_workers=8) as pool:
            list(pool.map(lambda digest: fetch(
                f"https://resources.download.minecraft.net/{digest[:2]}/{digest}",
                assets / "objects" / digest[:2] / digest, digest, "sha1"), names))

        # Use a new sibling directory so failed preparation is never ready for use.
        with tempfile.TemporaryDirectory(prefix="prepare-", dir=persistent) as temp:
            prepared = Path(temp) / "new"
            subprocess.run([str(release / "horizon-prepare.exe"), "--prepare", "--root", release,
                            "--version-json", meta, "--client-jar", home / "client.jar",
                            "--server-jar", home / "server.jar", "--libraries-dir", home / "libraries",
                            "--assets-dir", assets, "--java-home", java_home, "--output", prepared],
                           cwd=release, timeout=660, check=True,
                           env=os.environ | {"JAVA_HOME": str(java_home)})
            if not all((prepared / name).exists() for name in
                       ("horizon-resources.json", "horizon-prepare.json", "data")):
                raise RuntimeError("Expected prepared resource outputs are missing")
            prepared.rename(output)
    print("Prepared private Minecraft 26.3 fixture data on the Windows runner.", flush=True)


if __name__ == "__main__":
    prepare()
