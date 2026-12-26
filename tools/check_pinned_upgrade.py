"""Run the migration fixture through the exact Horizon source's offline DataFixer."""
import argparse
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import tomllib
from uuid import UUID

from sdk import REV, ROOT, install
from java_save_fixture import FIXTURE_DIMENSIONS, opener_controls


# Keep the historical DataFixer pins available for reproducing prior results.
NOVEMBER_HORIZON = "0b14f8acfd97fa2c750e42795249dcc981178ca4"
DECEMBER_HORIZON = "11cd4438f756aa5ed1fb90802dfde0cf7a9e38be"
DECEMBER_25_HORIZON = "0342a42bd8279d6d5ba4b06ef6f3271b797f5667"
VALIDATION_DATA_VERSIONS = {
    NOVEMBER_HORIZON: 5023,
    DECEMBER_HORIZON: 5023,
    DECEMBER_25_HORIZON: 5141,
}
VALIDATION_REVISIONS = tuple(VALIDATION_DATA_VERSIONS)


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


def timer_evidence(output, timed):
    prefix = "LOOTR_FIXTURE_TIMERS="
    rows = [line.removeprefix(prefix) for line in output.splitlines() if line.startswith(prefix)]
    if not timed:
        if rows:
            raise SystemExit("An untimed fixture emitted timer evidence")
        return None
    match = re.fullmatch(r"([0-9]{1,19}),([0-9]{1,19}),([0-9]{1,19})", rows[0]) if len(rows) == 1 else None
    if match is None:
        raise SystemExit("Timed fixture must emit one checked destination timer checkpoint")
    clock, refresh, decay = map(int, match.groups())
    if refresh > 2**63 - 1 or decay != clock or not 1 <= refresh - clock <= 1200:
        raise SystemExit("Invalid destination timer checkpoint")
    return {"refresh_initial_delay_ticks": 1200, "decay_due": True,
            "destination_game_time": clock, "refresh_at": refresh, "decay_at": decay}


def verify_horizon_source(horizon, revision):
    if revision not in VALIDATION_REVISIONS:
        raise SystemExit("The selected revision is not a supported migration validation host")
    actual = run(["git", "rev-parse", "HEAD"], horizon, capture_output=True, text=True)
    if actual.stdout.strip() != revision:
        raise SystemExit(f"Horizon source must be at the selected revision {revision}")
    run(["git", "diff", "--quiet", "HEAD", "--"], horizon)


def check(horizon, java_inputs, fixture_export=None, fixture_owners=None, fixture_timers=False,
          fixture_container="chest", fixture_table="simple_dungeon", fixture_entity_refusal=False,
          fixture_filled_map=False, fixture_treasure_map=False, fixture_dimension="overworld",
          *, horizon_revision=REV, fixture_reference_refusal=False, fixture_armor_trims=False,
          fixture_loaded_crossbow=False, fixture_multishot_crossbow=False, fixture_lodestone_compass=False,
          fixture_packed_shulker=False, fixture_signed_book=False,
          fixture_patterned_banner=False, fixture_firework_rocket=False, fixture_firework_star=False,
          fixture_patterned_shield=False, fixture_dyed_shulker=False, fixture_dyed_leather=False, fixture_throwable_potions=False,
          fixture_drink_and_arrows=False):
    verify_horizon_source(horizon, horizon_revision)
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
        core = json.dumps((horizon / "crates/horizon-core").as_posix())
        (root / "Cargo.toml").write_text(
            '[package]\nname = "lootr-fixture-datafixer"\n'
            'version = "0.1.0"\nedition = "2024"\n\n'
            f"[dependencies]\nhorizon-world = {{ path = {world} }}\n"
            f"horizon-core = {{ path = {core} }}\n"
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
             "pinned_offline_datafix_", "--", "--ignored", "--nocapture"],
            ROOT, env=env,
        )
        if java_inputs is not None:
            from java_save_fixture import OFFLINE_NAMES, default_owners, generate

            owners = fixture_owners or default_owners()
            controls = opener_controls(owners)
            historic, visual = controls.values()
            world, pos = generate(java_inputs, root / "java-game-test", owners, fixture_timers,
                                  fixture_container, fixture_table, dimension=fixture_dimension,
                                  with_unclaimed_entity=fixture_entity_refusal,
                                  with_filled_map=fixture_filled_map,
                                  with_treasure_map=fixture_treasure_map,
                                  with_reference_inventory=fixture_reference_refusal,
                                  with_armor_trims=fixture_armor_trims,
                                  with_loaded_crossbow=fixture_loaded_crossbow,
                                  with_multishot_crossbow=fixture_multishot_crossbow,
                                  with_lodestone_compass=fixture_lodestone_compass,
                                  with_packed_shulker=fixture_packed_shulker,
                                  with_signed_book=fixture_signed_book,
                                  with_patterned_banner=fixture_patterned_banner,
                                  with_firework_star=fixture_firework_star,
                                  with_firework_rocket=fixture_firework_rocket,
                                  with_patterned_shield=fixture_patterned_shield,
                                  with_dyed_shulker=fixture_dyed_shulker,
                                  with_dyed_leather=fixture_dyed_leather,
                                  with_throwable_potions=fixture_throwable_potions,
                                  with_drink_and_arrows=fixture_drink_and_arrows)
            checked = root / "checked-world"
            env.update(LOOTR_JAVA_FIXTURE=str(world), LOOTR_JAVA_FIXTURE_POS=pos,
                       LOOTR_FIXTURE_EMPTY=owners[0].hex, LOOTR_FIXTURE_STOCKED=owners[1].hex,
                       LOOTR_FIXTURE_HISTORIC=historic.hex, LOOTR_FIXTURE_VISUAL=visual.hex,
                       LOOTR_FIXTURE_CHECKED_WORLD=str(checked),
                       LOOTR_FIXTURE_TIMERS="yes" if fixture_timers else "no",
                       LOOTR_FIXTURE_ENTITY_REFUSAL="yes" if fixture_entity_refusal else "no",
                       LOOTR_FIXTURE_REFERENCE_REFUSAL="yes" if fixture_reference_refusal else "no",
                       LOOTR_FIXTURE_FILLED_MAP="yes" if fixture_filled_map else "no",
                       LOOTR_FIXTURE_TREASURE_MAP="yes" if fixture_treasure_map else "no",
                       LOOTR_FIXTURE_ARMOR_TRIMS="yes" if fixture_armor_trims else "no",
                       LOOTR_FIXTURE_LOADED_CROSSBOW="yes" if fixture_loaded_crossbow else "no",
                       LOOTR_FIXTURE_MULTISHOT_CROSSBOW="yes" if fixture_multishot_crossbow else "no",
                       LOOTR_FIXTURE_LODESTONE_COMPASS="yes" if fixture_lodestone_compass else "no",
                       LOOTR_FIXTURE_PACKED_SHULKER="yes" if fixture_packed_shulker else "no",
                       LOOTR_FIXTURE_DYED_SHULKER="yes" if fixture_dyed_shulker else "no",
                       LOOTR_FIXTURE_DYED_LEATHER="yes" if fixture_dyed_leather else "no",
                       LOOTR_FIXTURE_THROWABLE_POTIONS="yes" if fixture_throwable_potions else "no",
                       LOOTR_FIXTURE_DRINK_AND_ARROWS="yes" if fixture_drink_and_arrows else "no",
                       LOOTR_FIXTURE_SIGNED_BOOK="yes" if fixture_signed_book else "no",
                       LOOTR_FIXTURE_PATTERNED_BANNER="yes" if fixture_patterned_banner else "no",
                       LOOTR_FIXTURE_FIREWORK_STAR="yes" if fixture_firework_star else "no",
                       LOOTR_FIXTURE_FIREWORK_ROCKET="yes" if fixture_firework_rocket else "no",
                       LOOTR_FIXTURE_PATTERNED_SHIELD="yes" if fixture_patterned_shield else "no",
                       LOOTR_FIXTURE_CONTAINER=fixture_container,
                       LOOTR_FIXTURE_DIMENSION=FIXTURE_DIMENSIONS[fixture_dimension],
                       LOOTR_FIXTURE_TABLE=fixture_table)
            verified = subprocess.run(
                [*cargo, "test", "--locked", "--manifest-path", str(preflight),
                 "upstream_java_gametest_then_lootr_overlay", "--", "--ignored", "--nocapture"],
                cwd=ROOT, env=env, stdout=subprocess.PIPE, text=True, encoding="utf-8",
            )
            print(verified.stdout, end="", flush=True)
            verified.check_returncode()
            if fixture_entity_refusal or fixture_reference_refusal:
                return
            timers = timer_evidence(verified.stdout, fixture_timers)
            if fixture_export is not None:
                verify_horizon_source(horizon, horizon_revision)
                x, y, z = map(int, pos.split(","))
                manifest = {
                    "disposable_fixture": True,
                    "horizon_revision": horizon_revision,
                    "horizon_data_version": VALIDATION_DATA_VERSIONS[horizon_revision],
                    "source": "Minecraft Java 1.21.1 with Lootr Fabric 1.11.38.127",
                    "dimension": FIXTURE_DIMENSIONS[fixture_dimension],
                    "lootr_container": [x, y, z],
                    "lootr_kind": fixture_container,
                    "loot_table": f"minecraft:chests/{fixture_table}",
                    "vanilla_chest": [x + (-1 if x & 15 == 15 else 1), y, z],
                    "owners": {"depleted": str(owners[0]), "pickaxe": str(owners[1])},
                    "offline_names": list(OFFLINE_NAMES) if fixture_owners is None else None,
                    "opener_controls": {name: str(uuid) for name, uuid in controls.items()},
                    "timers": timers,
                    "filled_map_slot": 26 if fixture_filled_map or fixture_treasure_map else None,
                    "buried_treasure_map": fixture_treasure_map,
                    "armor_trims": fixture_armor_trims,
                    "loaded_crossbow": fixture_loaded_crossbow,
                    "multishot_crossbow": fixture_multishot_crossbow,
                    "lodestone": [x + (-5 if x & 15 > 10 else 5), y, z] if fixture_lodestone_compass else None,
                    "packed_shulker": fixture_packed_shulker,
                    "dyed_shulker": fixture_dyed_shulker,
                    "dyed_leather": fixture_dyed_leather,
                    "throwable_potions": fixture_throwable_potions,
                    "drink_and_arrows": fixture_drink_and_arrows,
                    "signed_book": fixture_signed_book,
                    "patterned_banner": fixture_patterned_banner,
                    "firework_star": fixture_firework_star,
                    "firework_rocket": fixture_firework_rocket,
                    "patterned_shield": fixture_patterned_shield,
                }
                if fixture_container == "chest":
                    manifest["lootr_chest"] = [x, y, z]
                fixture_export.mkdir()  # Exclusive. Never merge into an existing world.
                shutil.copytree(checked, fixture_export / "test-world")
                (fixture_export / "fixture.json").write_text(json.dumps(manifest, indent=2) + "\n",
                                                             encoding="utf-8")
                print(f"Exported disposable Horizon test world to {fixture_export}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("horizon_source", type=Path, help="a clean checkout of the pinned Horizon source")
    parser.add_argument("--horizon-revision", choices=VALIDATION_REVISIONS, default=REV,
                        help="check the current SDK host by default or select a historical host")
    parser.add_argument("--java-fixture-inputs", type=Path,
                        help="directory of the six documented Java fixture JARs, never a save")
    parser.add_argument("--export-fixture", type=Path,
                        help="a new directory in which to retain the verified disposable Horizon world")
    parser.add_argument("--fixture-owners", type=UUID, nargs=2, metavar=("DEPLETED", "PICKAXE"),
                        help="two distinct disposable-test owner UUIDs, in that order")
    maps = parser.add_mutually_exclusive_group()
    maps.add_argument("--fixture-filled-map", action="store_true",
                      help="write one plain filled map and its real Java map data")
    maps.add_argument("--fixture-treasure-map", action="store_true",
                      help="write one Red X buried-treasure map and its real Java map data")
    parser.add_argument("--fixture-timers", action="store_true",
                        help="add an upstream future refresh and a due decay to the fixture")
    refusal = parser.add_mutually_exclusive_group()
    refusal.add_argument("--fixture-reference-refusal", action="store_true",
                         help="verify refusal of a real Java custom-chest reference inventory")
    refusal.add_argument("--fixture-entity-refusal", action="store_true",
                        help="require a refusal for one real, unclaimed Java Lootr minecart")
    parser.add_argument("--fixture-container", choices=("chest", "trapped-chest", "barrel", "shulker"),
                        default="chest", help="upstream Lootr container type to generate")
    parser.add_argument("--fixture-dimension", choices=tuple(FIXTURE_DIMENSIONS), default="overworld",
                        help="Java world dimension in which to write the two test containers")
    parser.add_argument("--fixture-table",
                        choices=("simple_dungeon", "abandoned_mineshaft", "desert_pyramid", "ancient_city",
                                 "end_city_treasure", "jungle_temple", "ruined_portal", "bastion_other",
                                 "bastion_treasure", "bastion_hoglin_stable",
                                 "buried_treasure", "shipwreck_supply", "shipwreck_map", "pillager_outpost",
                                 "underwater_ruin_big", "underwater_ruin_small",
                                 "village/village_weaponsmith", "village/village_fisher", "village/village_snowy_house",
                                 "village/village_shepherd",
                                 "village/village_mason", "village/village_butcher",
                                 "nether_bridge", "stronghold_library",
                                 "stronghold_corridor", "trial_chambers/entrance", "trial_chambers/corridor",
                                 "trial_chambers/intersection", "trial_chambers/intersection_barrel",
                                 "trial_chambers/supply",
                                 "woodland_mansion"),
                        default="simple_dungeon", help="pending loot table and saved stack fixture")
    parser.add_argument("--fixture-armor-trims", action="store_true",
                        help="give four saved End City armor stacks vanilla trims")
    charged = parser.add_mutually_exclusive_group()
    charged.add_argument("--fixture-loaded-crossbow", action="store_true",
                        help="load the saved Bastion crossbow with one plain arrow")
    charged.add_argument("--fixture-multishot-crossbow", action="store_true",
                         help="load the Bastion Multishot crossbow with one paid arrow and two intangible copies")
    parser.add_argument("--fixture-lodestone-compass", action="store_true",
                        help="add a tracked compass bound to a separate vanilla lodestone to the stronghold library fixture")
    parser.add_argument("--fixture-drink-and-arrows", action="store_true",
                        help="save one extended Water Breathing potion and three extended Weakness arrows")
    parser.add_argument("--fixture-throwable-potions", action="store_true",
                        help="save one Splash Potion of long Weakness and one Lingering Potion of Slow Falling")
    parser.add_argument("--fixture-dyed-leather", action="store_true",
                        help="save a worn, dyed Protection II leather chestplate")
    parser.add_argument("--fixture-dyed-shulker", action="store_true",
                        help="save a light blue shulker box with three ordinary stacks")
    parser.add_argument("--fixture-packed-shulker", action="store_true",
                        help="add a shulker box with three ordinary stacks to the stronghold library fixture")
    parser.add_argument("--fixture-patterned-shield", action="store_true",
                        help="save one worn shield with a blue base and three vanilla layers")
    parser.add_argument("--fixture-firework-star", action="store_true",
                        help="save two matching firework stars through Java Lootr")
    parser.add_argument("--fixture-firework-rocket", action="store_true",
                        help="save two identical crafted-style firework rockets through Java Lootr")
    parser.add_argument("--fixture-patterned-banner", action="store_true",
                        help="save one blue banner with three vanilla layers through Java Lootr")
    parser.add_argument("--fixture-signed-book", action="store_true",
                        help="add a resolved signed book with two plain pages to the stronghold library fixture")
    args = parser.parse_args()
    if (args.export_fixture or args.fixture_owners or args.fixture_timers or args.fixture_entity_refusal
        or args.fixture_reference_refusal or args.fixture_armor_trims or args.fixture_loaded_crossbow
        or args.fixture_multishot_crossbow or args.fixture_lodestone_compass or args.fixture_packed_shulker
        or args.fixture_signed_book
        or args.fixture_patterned_banner or args.fixture_firework_star or args.fixture_firework_rocket or args.fixture_patterned_shield
        or args.fixture_dyed_shulker or args.fixture_dyed_leather or args.fixture_throwable_potions
        or args.fixture_drink_and_arrows
        or args.fixture_filled_map or args.fixture_treasure_map or args.fixture_container != "chest"
        or args.fixture_table != "simple_dungeon" or args.fixture_dimension != "overworld"
        ) and not args.java_fixture_inputs:
        parser.error("fixture options require --java-fixture-inputs")
    if args.fixture_armor_trims and args.fixture_table != "end_city_treasure":
        parser.error("--fixture-armor-trims requires --fixture-table end_city_treasure")
    if args.fixture_loaded_crossbow and args.fixture_table != "bastion_other":
        parser.error("--fixture-loaded-crossbow requires --fixture-table bastion_other")
    if args.fixture_multishot_crossbow and args.fixture_table != "bastion_other":
        parser.error("--fixture-multishot-crossbow requires --fixture-table bastion_other")
    if args.fixture_lodestone_compass and (args.fixture_table != "stronghold_library" or args.fixture_dimension != "overworld"):
        parser.error("--fixture-lodestone-compass requires the Overworld stronghold_library fixture")
    if args.fixture_drink_and_arrows and args.fixture_table != "stronghold_corridor":
        parser.error("--fixture-drink-and-arrows requires --fixture-table stronghold_corridor")
    if args.fixture_throwable_potions and args.fixture_table != "stronghold_library":
        parser.error("--fixture-throwable-potions requires --fixture-table stronghold_library")
    if args.fixture_dyed_leather and args.fixture_table != "stronghold_library":
        parser.error("--fixture-dyed-leather requires --fixture-table stronghold_library")
    if args.fixture_dyed_shulker and args.fixture_table != "stronghold_library":
        parser.error("--fixture-dyed-shulker requires --fixture-table stronghold_library")
    if args.fixture_packed_shulker and args.fixture_table != "stronghold_library":
        parser.error("--fixture-packed-shulker requires --fixture-table stronghold_library")
    if args.fixture_patterned_shield and args.fixture_table != "stronghold_library":
        parser.error("--fixture-patterned-shield requires --fixture-table stronghold_library")
    if args.fixture_firework_star and args.fixture_table != "stronghold_library":
        parser.error("--fixture-firework-star requires --fixture-table stronghold_library")
    if args.fixture_firework_rocket and args.fixture_table != "stronghold_library":
        parser.error("--fixture-firework-rocket requires --fixture-table stronghold_library")
    if args.fixture_patterned_banner and args.fixture_table != "stronghold_library":
        parser.error("--fixture-patterned-banner requires --fixture-table stronghold_library")
    if args.fixture_signed_book and args.fixture_table != "stronghold_library":
        parser.error("--fixture-signed-book requires --fixture-table stronghold_library")
    if args.fixture_dimension != "overworld" and (
        args.fixture_filled_map or args.fixture_treasure_map or args.fixture_entity_refusal
        or args.fixture_reference_refusal
    ):
        parser.error("map and refusal fixtures require the Overworld")
    if (args.fixture_filled_map or args.fixture_treasure_map) and args.fixture_table in (
        "end_city_treasure", "ruined_portal"
    ):
        parser.error("these equipment fixtures use slot 26 and cannot also carry a map")
    if (args.fixture_entity_refusal or args.fixture_reference_refusal) and args.export_fixture:
        parser.error("an unsupported-holder fixture must not be exported")
    if args.fixture_owners and (len(set(args.fixture_owners)) != 2 or any(not u.int for u in args.fixture_owners)):
        parser.error("fixture owners must be distinct non-nil UUIDs")
    if args.fixture_owners:
        try:
            opener_controls(args.fixture_owners)
        except ValueError as problem:
            parser.error(str(problem))
    if args.export_fixture and (args.export_fixture.exists() or args.export_fixture.is_symlink()):
        parser.error("the fixture export directory already exists")
    check(args.horizon_source.resolve(strict=True), args.java_fixture_inputs,
          args.export_fixture, args.fixture_owners, args.fixture_timers, args.fixture_container,
          args.fixture_table, args.fixture_entity_refusal, args.fixture_filled_map,
          args.fixture_treasure_map, args.fixture_dimension, horizon_revision=args.horizon_revision,
          fixture_reference_refusal=args.fixture_reference_refusal, fixture_armor_trims=args.fixture_armor_trims,
          fixture_loaded_crossbow=args.fixture_loaded_crossbow,
          fixture_multishot_crossbow=args.fixture_multishot_crossbow,
          fixture_lodestone_compass=args.fixture_lodestone_compass,
          fixture_packed_shulker=args.fixture_packed_shulker,
          fixture_signed_book=args.fixture_signed_book,
          fixture_patterned_banner=args.fixture_patterned_banner,
          fixture_firework_rocket=args.fixture_firework_rocket,
          fixture_firework_star=args.fixture_firework_star,
          fixture_patterned_shield=args.fixture_patterned_shield,
          fixture_dyed_shulker=args.fixture_dyed_shulker,
          fixture_dyed_leather=args.fixture_dyed_leather,
          fixture_throwable_potions=args.fixture_throwable_potions,
          fixture_drink_and_arrows=args.fixture_drink_and_arrows)
