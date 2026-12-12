"""Build trusted Lootr native sources against the pinned Horizon Linux API SDK."""
import hashlib
import json
from pathlib import Path, PurePosixPath
import re
from shutil import copy2, copytree
import subprocess
import tarfile
import tomllib
from zipfile import ZipFile

from sdk import INDEX_SHA256, REV, SDK_INPUTS, verified

TARGET = "x86_64-unknown-linux-gnu"
TEMPLATE = "native_mod_entry.rs.template"


def digest(path):
    with path.open("rb") as data:
        return hashlib.file_digest(data, "sha256").hexdigest()


def sdk_index():
    data = verified((SDK_INPUTS / "sdk.json").read_bytes(), INDEX_SHA256, "sdk.json")
    index = json.loads(data)
    if index["build"]["commit"] != REV:
        raise ValueError("Horizon SDK index names a different revision")
    return index


def native_version(manifest, index):
    expected = {"game": index["build"]["game"], "horizon": REV, "mixins": index["mixins"]["rev"]}
    version = manifest.get("version")
    if (manifest.get("id") != "lootr" or manifest.get("side") != "both"
            or manifest.get("api") != index["content_api"] or manifest.get("native") != expected
            or not isinstance(version, str) or not re.fullmatch(r"[0-9A-Za-z][0-9A-Za-z.+-]*", version)):
        raise ValueError("Expected an API-only Lootr native archive for the pinned Horizon build")
    return version


def extract_package(archive, destination, index):
    with ZipFile(archive) as package:
        names = set()
        for item in package.infolist():
            # ZipInfo.filename is normalized on Windows and truncated at NUL.
            # Validate the original central-directory name before extracting.
            raw = item.orig_filename.rstrip("/")
            if (item.filename != item.orig_filename or not raw or any(part in {"", ".", ".."} for part in raw.split("/"))
                    or "\\" in raw or ":" in raw or raw in names):
                raise ValueError(f"Invalid package member: {item.filename!r}")
            names.add(raw)
        if not {"Cargo.toml", "src/lib.rs", "horizon-mod.toml"}.issubset(names) or "mod.wasm" in names:
            raise ValueError("The archive is not a native Lootr source package")
        manifest = tomllib.loads(package.read("horizon-mod.toml").decode())
        version = native_version(manifest, index)
        cargo = tomllib.loads(package.read("Cargo.toml").decode())
        if (cargo["package"].get("edition") != "2024"
                or set(cargo.get("dependencies", {})) != {"horizon-mod-api"}
                or PurePosixPath(cargo.get("lib", {}).get("path", "src/lib.rs")) != PurePosixPath("src/lib.rs")):
            raise ValueError("Unsupported native crate layout or runtime dependencies")
        package.extractall(destination)
    return version


def render_entry(template, version, compiler):
    identity = f"{REV} lootr {version} {compiler}"
    rows = {
        "MOD_ENTRIES": '"lootr" => crate::hooks,',
        "BUILT_MODS": f'mod_api::__private::native::BuiltMod {{ id: "lootr", version: "{version}", side: mod_api::Side::Both }},',
        "MOD_SLOTS": "",
        "MOD_REDIRECTS": "",
        "NATIVE_BUILD": identity,
    }
    for marker, replacement in rows.items():
        literal = f"/* {marker} */"
        if template.count(literal) != 1:
            raise ValueError(f"Unexpected SDK entry template, missing unique {marker}")
        template = template.replace(literal, replacement)
    return identity, template


def stage_claim_gesture_probe(staged):
    """Attach a client input hook to temporary compiler inputs, never to an archive."""
    source = staged / "lib.rs"
    anchor = "impl Hooks for Lootr {"
    code = source.read_text(encoding="utf-8")
    if code.count(anchor) != 1 or "fn client_tick_post(" in code:
        raise ValueError("Cannot attach the disposable client input probe")
    copy2(Path(__file__).with_name("claim_gesture_probe.rs"), staged)
    hook = """
    fn client_tick_post(&self, host: &mut dyn api::ClientHost, _: &mut api::ClientTickPostEvent) {
        claim_gesture_probe::tick(host);
    }
"""
    source.write_text(code.replace(anchor, anchor + hook) + "\nmod claim_gesture_probe;\n",
                      encoding="utf-8")


class Builder:
    def __init__(self, sdk_dir, workspace):
        self.index = sdk_index()
        compiler = self.index["toolchain"]["rust"]
        self.rustc = ["rustc", "+" + compiler]
        compiler_report = subprocess.check_output([*self.rustc, "-vV"], text=True).strip()
        self.sides = {}
        self.compiler = compiler
        for side in ("client", "server"):
            base = workspace / side
            platform = TARGET + ("-server" if side == "server" else "")
            for kind in ("runtime", "api"):
                name = f"{kind}-{platform}.tar.xz"
                archive = sdk_dir / name
                if digest(archive) != self.index["assets"][name]["sha256"]:
                    raise ValueError(f"Horizon SDK checksum mismatch for {name}")
                output = base / kind
                output.mkdir(parents=True)
                with tarfile.open(archive, "r:xz") as bundle:
                    bundle.extractall(output, filter="data")
            runtime, api = base / "runtime", base / "api"
            details = json.loads((runtime / "horizon-prebuilt.json").read_text())
            if ((details.get("commit"), details.get("side"), details.get("target"))
                    != (REV, side, TARGET) or details["rustc"].strip() != compiler_report):
                raise ValueError(f"Runtime or compiler identity mismatch for {side}")
            self.sides[side] = runtime, api

    def install(self, archive, workspace, *, claim_gestures=False):
        installs = {}
        for side, (runtime, api) in self.sides.items():
            output = workspace / side
            package = output / "horizon-native-mods/lootr"
            version = extract_package(archive, package, self.index)
            staged = output / "staged"
            # The adjacent installed artifact stays byte-identical to the archive.
            # Only the isolated compiler input receives the SDK entry module.
            copytree(package / "src", staged)
            source = staged / "lib.rs"
            if claim_gestures and side == "client":
                stage_claim_gesture_probe(staged)
            identity, entry = render_entry((api / TEMPLATE).read_text(), version, self.compiler)
            (staged / "__horizon_entry.rs").write_text(entry)
            with source.open("a") as code:
                code.write('\n#[allow(unsafe_code)]\n#[path = "__horizon_entry.rs"] mod __horizon_entry;\n')
            library = output / "liblootr_horizon.so"
            deps = runtime / "deps"
            subprocess.run([
                *self.rustc, "--edition=2024", "-C", "prefer-dynamic", "-C", "opt-level=3",
                "-C", "metadata=lootr", "-C", "link-arg=-Wl,-rpath,$ORIGIN",
                "--crate-type=dylib", "--crate-name=lootr_horizon",
                *(f"-Ldependency={folder}" for folder in (api / "deps", api / "host", deps, output)),
                f"--extern=mod_api={deps / 'libmod_api.so'}",
                f"--extern=mod_vocab={deps / 'libmod_vocab.so'}",
                "-o", library, source,
            ], check=True)
            executable = output / "horizon-client"
            copy2(runtime / "bin/horizon-client", executable)
            (output / "native-mods.json").write_text(json.dumps({"libraries": [{
                "file": library.name, "kind": "mod", "mod": "lootr",
                "sha256": digest(library), "identity": identity,
            }]}))
            # Use this side's exact runtime dylibs, not the fresh Cargo SDK build.
            installs[side] = executable, deps, version
        return installs
