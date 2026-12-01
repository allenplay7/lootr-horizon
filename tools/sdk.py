"""Install the checksum-pinned upstream source SDK used by the Rust workspace."""
import argparse
import hashlib
import io
import json
import lzma
from pathlib import Path
import tarfile
import tempfile

ROOT = Path(__file__).resolve().parents[1]
REV = "0b14f8acfd97fa2c750e42795249dcc981178ca4"
SHA256 = "adc9463456ce33b35839fed2e13ba76f76a4ecc0b0f98cc7bad0092bdf6a80b8"
SDK_INPUTS = ROOT / "reference/horizon-sdk"
INDEX_SHA256 = "8482bb2b749f16b67025ffce3610ca139978bd4497a480093715117e3f8e0234"


def verified(data, expected, name):
    if hashlib.sha256(data).hexdigest() != expected:
        raise ValueError(f"Horizon SDK checksum mismatch for {name}")
    return data


def unpack(data, destination):
    with tarfile.open(fileobj=io.BytesIO(data), mode="r:xz") as bundle:
        bundle.extractall(destination, filter="data")


def package_sdk(project):
    """Prepare the pinned CLI's project-local SDK and build-data caches in a fresh staging tree."""
    index_bytes = verified((SDK_INPUTS / "sdk.json").read_bytes(), INDEX_SHA256, "sdk.json")
    index = json.loads(index_bytes)
    if index["build"]["commit"] != REV:
        raise ValueError("Horizon SDK index names a different revision")

    def asset(name, data):
        return verified(data, index["assets"][name]["sha256"], name)

    api = asset("api-source.tar.xz", (SDK_INPUTS / "api-source.tar.xz").read_bytes())
    build = asset("build-data.tar.xz", (SDK_INPUTS / "build-data.tar.xz").read_bytes())
    surface = asset("surface.json", lzma.decompress((SDK_INPUTS / "surface.json.xz").read_bytes()))
    # Publish the cache only once every input and both extractions succeeded.
    with tempfile.TemporaryDirectory(dir=project) as temp:
        stage = Path(temp) / ".horizon"
        sdk = stage / "sdk"
        cache = stage / "cache" / REV
        unpack(api, sdk / "api")
        unpack(build, cache / "build-data")
        for directory in (sdk, cache):
            (directory / "sdk.json").write_bytes(index_bytes)
            (directory / "surface.json").write_bytes(surface)
            (directory / "build").write_bytes(REV.encode("ascii"))
        stage.rename(project / ".horizon")


def install(archive=None):
    base = ROOT / ".horizon/sdk"
    dest = base / "api"
    stamp = base / "api-source.sha256"
    if (dest / "crates/horizon-mod-api/Cargo.toml").is_file() and stamp.is_file():
        if stamp.read_text().strip() == SHA256:
            return dest
    if dest.exists():
        raise SystemExit(f"Unrecognized SDK at {dest}. Move it before installing the pinned SDK.")
    source = archive or SDK_INPUTS / "api-source.tar.xz"
    data = verified(source.read_bytes(), SHA256, source.name)
    base.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=base) as temp:
        extracted = Path(temp) / "api"
        unpack(data, extracted)
        if not (extracted / "crates/horizon-mod-api/Cargo.toml").is_file():
            raise SystemExit("SDK archive lacks horizon-mod-api")
        extracted.rename(dest)
    stamp.write_text(SHA256 + "\n")
    return dest


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--archive", type=Path, help="use a cached copy of api-source.tar.xz")
    print(install(parser.parse_args().archive))
