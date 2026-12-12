"""Exercise pinned Lootr archives on a real Windows Horizon loopback fixture."""
import argparse
import json
import os
from pathlib import Path
import shutil
import tempfile
from types import SimpleNamespace
from zipfile import ZipFile

import check_linux_gameplay as gameplay
import check_linux_ambient as ambient
import check_linux_java_migration as migration
from check_windows_runtime import fetch
from sdk import REV

NIGHTLY = "nightly-2026-12-06-11cd443"
WINDOWS_BYTES = 84_028_751
WINDOWS_SHA256 = "1a0dd54a0746cdd0a5495f98ce4a5249e8b25e6e3fe67228a18b2ea8ae8cbde8"


def install_distribution(root):
    if not REV.startswith(NIGHTLY.rsplit("-", 1)[1]):
        raise ValueError("Refresh the signed Windows distribution pin before running this fixture")
    archive = root / "horizon-windows-x64.zip"
    fetch(f"https://dl.playhorizon.dev/{NIGHTLY}/{archive.name}", archive,
          WINDOWS_BYTES, WINDOWS_SHA256)
    with ZipFile(archive) as package:
        package.extractall(root)
    directory = root / "horizon-windows-x64"
    for member in ("horizon-client.exe", "horizon-wasm-std.wasm"):
        if not (directory / member).is_file():
            raise RuntimeError(f"Pinned Windows distribution lacks {member}")
    return directory


def prepare_packages(cfg, args, output):
    packages = {}
    archives = {"candidate": cfg.candidate}
    if cfg.baseline:
        archives["baseline"] = cfg.baseline
    if cfg.native or cfg.baseline_native:
        from windows_native_fixture import Builder
        builder = Builder(output / "sdk")
    for name, archive in archives.items():
        native = cfg.native or (name == "baseline" and cfg.baseline_native)
        if native:
            options = {"claim_gestures": True} if getattr(cfg, "claim_gestures", False) and name == "candidate" else {}
            args.native_builds[archive] = builder.install(archive, output / name, **options)
            version = args.native_builds[archive]["server"][2]
        else:
            version = gameplay.version(archive)
        packages[name] = {"sha256": gameplay.digest(archive), "version": version,
                          "type": "native" if native else "wasm"}
    if cfg.baseline and packages["candidate"]["version"] == packages["baseline"]["version"]:
        raise ValueError("An upgrade requires two different archive versions")
    return packages


def run(cfg):
    for marker in ("horizon-prepare.json", "horizon-resources.json", "data"):
        if not (cfg.resources / marker).exists():
            raise ValueError(f"Missing prepared resource {marker}")
    java_fixture = cfg.java_migration_fixture
    checked = migration.checked_export(java_fixture, cfg.output_dir) if java_fixture else None
    output = Path(tempfile.mkdtemp(prefix="lootr-winplay-", dir=cfg.output_dir))
    print(f"Windows disposable fixture output: {output}", flush=True)
    try:
        # The Windows SDK uses the same entry executable for client and dedicated mode.
        distribution = output if cfg.native else install_distribution(output)
        args = SimpleNamespace(windows_runtime=distribution, candidate=cfg.candidate,
                               resources=cfg.resources, native_builds={}, radius=cfg.radius,
                               claim_view=cfg.claim_view, claim_gestures=cfg.claim_gestures,
                               barrel_viewers=cfg.barrel_viewers,
                               looted_advancements=getattr(cfg, "looted_advancements", False),
                               sound_probe=cfg.sound_probe)
        gameplay.configure_sound_probe(args)
        scenario = gameplay.scenario
        if cfg.ambient_probe:
            args.start_capture = gameplay.load_capture_decoder(cfg.ambient_probe)
            args.offscreen_players = gameplay.PLAYERS
            scenario = ambient.scenario
        packages = prepare_packages(cfg, args, output)
        if checked:
            manifest, before = checked
            receipt = migration.replay(args, output, java_fixture, manifest, before, packages,
                                       package_type="native" if cfg.native else "wasm", platform="windows-x64")
            print(json.dumps(receipt), flush=True)
            return
        scenario(args, output / "fresh")
        passed = ["fresh"]
        if cfg.baseline:
            scenario(args, output / "upgrade", cfg.baseline)
            passed.append("upgrade")
    except Exception:
        for log in sorted(output.glob("*/*/*.log")):
            print(f"\n{log.relative_to(output)}", flush=True)
            print("\n".join(log.read_text(errors="replace").splitlines()[-100:]), flush=True)
        raise
    finally:
        for folder in output.glob("*/*/.horizon-cache"):
            shutil.rmtree(folder)
    receipt = {"host": REV, "platform": "windows-x64", "package_type": "native" if cfg.native else "wasm",
               "players": 2, "authentication": "offline-loopback", "passed": passed, "radius_checked": cfg.radius,
               "claim_view_checked": cfg.claim_view, "claim_gestures_checked": cfg.claim_gestures,
               "barrel_viewers_checked": cfg.barrel_viewers,
               "looted_advancements_checked": getattr(cfg, "looted_advancements", False),
               "private_ambient_particles_checked": bool(cfg.ambient_probe),
               "container_sound_receipts_checked": bool(cfg.sound_probe), "packages": packages}
    (output / "result.json").write_text(json.dumps(receipt, indent=2) + "\n")
    print(json.dumps(receipt), flush=True)


if __name__ == "__main__":
    if os.name != "nt":
        raise SystemExit("Run this fixture on the Windows runner")
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("candidate", "baseline", "resources", "output-dir"):
        parser.add_argument("--" + key, type=Path, required=key != "baseline")
    parser.add_argument("--native", action="store_true", help="install both archives as native")
    parser.add_argument("--baseline-native", action="store_true",
                        help="install the prior native release before upgrading to Wasm")
    parser.add_argument("--radius", action="store_true",
                        help="also run the operator radius and sparse loaded-chunk checks")
    parser.add_argument("--claim-view", action="store_true",
                        help="also verify read-only operator claim snapshots")
    parser.add_argument("--claim-gestures", action="store_true",
                        help="attach a native test-only client for advanced snapshot gestures")
    parser.add_argument("--barrel-viewers", action="store_true",
                        help="verify public barrel occupancy with two independent players")
    parser.add_argument("--looted-advancements", action="store_true",
                        help="verify first-claim statistics and the 10-container milestone")
    parser.add_argument("--sound-probe", type=Path,
                        help="directory with the pinned Horizon sound capture inputs")
    parser.add_argument("--ambient-probe", type=Path,
                        help="use the pinned packet decoder and graphical clients to test private particles")
    parser.add_argument("--java-migration-fixture", type=Path,
                        help="replay a generated disposable Java upgrade export instead of a new world")
    options = parser.parse_args()
    if options.java_migration_fixture and any((options.baseline, options.sound_probe, options.ambient_probe,
                                               options.radius, options.claim_view, options.barrel_viewers,
                                               options.looted_advancements)):
        parser.error("replay a Java migration export separately from other optional fixtures")
    if options.java_migration_fixture and migration.is_link(options.java_migration_fixture):
        parser.error("fixture export must not be a symlink or junction")
    if options.ambient_probe and any((options.sound_probe, options.radius, options.claim_view,
                                      options.barrel_viewers, options.looted_advancements)):
        parser.error("check ambient particles in separate disposable worlds from other optional fixtures")
    optional = sum(bool(value) for value in (options.barrel_viewers, options.claim_view,
                                              options.looted_advancements, options.sound_probe,
                                              options.ambient_probe))
    if optional > 1:
        parser.error("check barrel viewers, claim views, sounds, ambient cues and milestones separately")
    if options.claim_gestures and (not options.claim_view or not options.native):
        parser.error("--claim-gestures requires --claim-view and --native")
    if options.baseline_native and (options.baseline is None or options.native):
        parser.error("--baseline-native requires --baseline and a Wasm candidate")
    for key, path in vars(options).items():
        if isinstance(path, Path):
            setattr(options, key, path.resolve(strict=True))
    run(options)
