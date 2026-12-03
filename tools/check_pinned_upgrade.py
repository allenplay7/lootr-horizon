"""Run the migration fixture through the exact Horizon source's offline DataFixer."""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import tomllib

from sdk import REV, ROOT, install


def run(command, cwd, **kwargs):
    return subprocess.run(command, cwd=cwd, check=True, **kwargs)


def packages(lockfile):
    with lockfile.open("rb") as source:
        packages = tomllib.load(source)["package"]
    return {
        (p["name"], p["version"], p.get("source"), p.get("checksum"))
        for p in packages
        if p["name"] != "lootr-fixture-datafixer"
    }


def host_patches(horizon):
    with (horizon / "Cargo.toml").open("rb") as source:
        patches = tomllib.load(source)["patch"]["crates-io"]
    lines = ["", "[patch.crates-io]"]
    for name, spec in patches.items():
        if set(spec) != {"path"}:
            raise SystemExit(f"Unsupported Horizon Cargo patch: {name}")
        path = (horizon / spec["path"]).resolve(strict=True)
        if not path.is_relative_to(horizon):
            raise SystemExit(f"Horizon Cargo patch escapes the pinned checkout: {name}")
        lines.append(f"{json.dumps(name)} = {{ path = {json.dumps(path.as_posix())} }}")
    return "\n".join(lines) + "\n"


def check(horizon, java_inputs):
    actual = run(["git", "rev-parse", "HEAD"], horizon, capture_output=True, text=True)
    if actual.stdout.strip() != REV:
        raise SystemExit("Horizon source must be at the repository's pinned revision")
    run(["git", "diff", "--quiet", "HEAD", "--"], horizon)
    install()
    preflight = ROOT / "tools/save-preflight/Cargo.toml"
    source = ROOT / "tools/save-preflight/fixtures/offline_upgrader.rs"
    cargo = ["cargo", "+1.99.1"]
    compiler = run(["rustc", "+1.99.1", "-vV"], ROOT, capture_output=True, text=True)
    target_triple = next(line.removeprefix("host: ") for line in compiler.stdout.splitlines()
                         if line.startswith("host: "))
    with tempfile.TemporaryDirectory(prefix="lootr-datafixer-build-") as directory:
        root = Path(directory)
        (root / "src").mkdir()
        shutil.copyfile(source, root / "src/main.rs")
        lock = root / "Cargo.lock"
        horizon_lock = horizon / "Cargo.lock"
        shutil.copyfile(horizon_lock, lock)
        world = json.dumps((horizon / "crates/horizon-world").as_posix())
        (root / "Cargo.toml").write_text(
            '[package]\nname = "lootr-fixture-datafixer"\n'
            'version = "0.1.0"\nedition = "2024"\n\n'
            f"[dependencies]\nhorizon-world = {{ path = {world} }}\n"
            + host_patches(horizon),
            encoding="utf-8",
        )
        # Cargo prunes unused host packages and adds the fixture executable.
        # Every dependency it selects must still match the host lock.
        run(
            [*cargo, "metadata", "--format-version=1", "--filter-platform", target_triple],
            root, stdout=subprocess.DEVNULL,
        )
        if not packages(lock) <= packages(horizon_lock):
            raise SystemExit("Fixture dependencies differ from the pinned Horizon lock")
        target = root / "target"
        executable = target / target_triple / "debug" / (
            "lootr-fixture-datafixer.exe" if os.name == "nt" else "lootr-fixture-datafixer"
        )
        build_env = {**os.environ, "CARGO_PROFILE_DEV_DEBUG": "0", "CARGO_INCREMENTAL": "0"}
        run([*cargo, "build", "--locked", "--target", target_triple, "--target-dir", str(target)],
            root, env=build_env)
        env = {**os.environ, "LOOTR_FIXTURE_DATAFIXER": str(executable)}
        run(
            [*cargo, "test", "--locked", "--manifest-path", str(preflight),
             "pinned_offline_datafix_then_lootr_overlay", "--", "--ignored", "--nocapture"],
            ROOT, env=env,
        )
        if java_inputs is not None:
            from java_save_fixture import generate

            world, pos = generate(java_inputs, root / "java-game-test")
            env.update(LOOTR_JAVA_FIXTURE=str(world), LOOTR_JAVA_FIXTURE_POS=pos)
            run(
                [*cargo, "test", "--locked", "--manifest-path", str(preflight),
                 "upstream_java_gametest_then_lootr_overlay", "--", "--ignored", "--nocapture"],
                ROOT, env=env,
            )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("horizon_source", type=Path, help="a clean checkout of the pinned Horizon source")
    parser.add_argument("--java-fixture-inputs", type=Path,
                        help="directory of the six documented Java fixture JARs, never a save")
    args = parser.parse_args()
    check(args.horizon_source.resolve(strict=True), args.java_fixture_inputs)
