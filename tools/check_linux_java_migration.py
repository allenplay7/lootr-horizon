"""Verify a checked upstream-Java save export on pinned Horizon."""
import argparse
from collections import Counter
from functools import partial
from itertools import permutations, product
import json
from pathlib import Path
import re
import shutil
import tempfile
import time

import check_linux_gameplay as game
from java_save_fixture import OFFLINE_NAMES, offline_uuid

DEPLETED, STOCKED = OFFLINE_NAMES
TRIAL_ENTRANCE = "minecraft:chests/trial_chambers/entrance"
TRIAL_INTERSECTION_CHEST = "minecraft:chests/trial_chambers/intersection"
TRIAL_INTERSECTION_BARREL = "minecraft:chests/trial_chambers/intersection_barrel"
VILLAGE_FISHER = "minecraft:chests/village/village_fisher"
VILLAGE_SNOWY_HOUSE = "minecraft:chests/village/village_snowy_house"
VILLAGE_SHEPHERD = "minecraft:chests/village/village_shepherd"
VILLAGE_MASON = "minecraft:chests/village/village_mason"
VILLAGE_BUTCHER = "minecraft:chests/village/village_butcher"
WOODLAND_MANSION = "minecraft:chests/woodland_mansion"
BASTION_TREASURE = "minecraft:chests/bastion_treasure"
BASTION_STABLE = "minecraft:chests/bastion_hoglin_stable"
END_CITY = "minecraft:chests/end_city_treasure"
JUNGLE_TEMPLE = "minecraft:chests/jungle_temple"
SINGLE_CHESTS = (TRIAL_INTERSECTION_CHEST, JUNGLE_TEMPLE)
OVERWORLD, NETHER, END = "minecraft:overworld", "minecraft:the_nether", "minecraft:the_end"
WATER_BUCKET = "minecraft:water_bucket"
CAKE = "minecraft:cake"
SOUP, BOWL = "minecraft:beetroot_soup", "minecraft:bowl"
SHEARS, SEEDS = "minecraft:shears", "minecraft:pumpkin_seeds"
FLOWER_POT = "minecraft:flower_pot"
# These are the exact saved values from the Java GameTest, not random table rolls.
END_CITY_GEAR = (
    ("sword", 1550, 239, ("sharpness", 4), ("looting", 3)),
    ("helmet", 352, 154, ("aqua_affinity", 1), ("respiration", 3)),
    ("chestplate", 517, 229, ("protection", 4), ("unbreaking", 3)),
    ("leggings", 484, 214, ("fire_protection", 3), ("mending", 1)),
    ("boots", 418, 184, ("feather_falling", 4), ("depth_strider", 3)),
    ("shovel", 1550, 239, ("efficiency", 5), ("silk_touch", 1)),
)
END_CITY_TRIMS = {
    "diamond_helmet": ("quartz", "spire", False),
    "diamond_chestplate": ("diamond", "ward", True),
    "iron_helmet": ("gold", "coast", True),
    "iron_chestplate": ("emerald", "silence", False),
}
COMMON_CLAIM = Counter({
    "minecraft:diamond_pickaxe": 1, "minecraft:bucket": 16, "minecraft:enchanted_book": 1,
})
EXPECTED = {
    TRIAL_ENTRANCE: COMMON_CLAIM + Counter({
        "minecraft:trial_key": 1, "minecraft:stick": 5, "minecraft:wooden_axe": 1,
        "minecraft:honeycomb": 8, "minecraft:arrow": 10,
    }),
    TRIAL_INTERSECTION_CHEST: COMMON_CLAIM + Counter({
        "minecraft:diamond_block": 1, "minecraft:emerald_block": 3, "minecraft:diamond_axe": 1,
        "minecraft:diamond_pickaxe": 1, "minecraft:diamond": 2, CAKE: 4,
        "minecraft:amethyst_shard": 20, "minecraft:iron_block": 2,
    }),
    TRIAL_INTERSECTION_BARREL: COMMON_CLAIM + Counter({
        "minecraft:diamond_axe": 1, "minecraft:diamond_pickaxe": 1, "minecraft:diamond": 3,
        "minecraft:compass": 1, "minecraft:bucket": 2, "minecraft:golden_axe": 1,
        "minecraft:golden_pickaxe": 1, "minecraft:bamboo_planks": 15, "minecraft:baked_potato": 10,
    }),
    VILLAGE_FISHER: COMMON_CLAIM + Counter({
        "minecraft:emerald": 1, "minecraft:cod": 3, "minecraft:salmon": 3,
        WATER_BUCKET: 3, "minecraft:barrel": 3, "minecraft:wheat_seeds": 3, "minecraft:coal": 3,
    }),
    VILLAGE_SNOWY_HOUSE: COMMON_CLAIM + Counter({
        SOUP: 1, "minecraft:blue_ice": 1, "minecraft:snow_block": 1, "minecraft:furnace": 1,
        "minecraft:snowball": 7, "minecraft:potato": 7, "minecraft:bread": 4,
        "minecraft:beetroot_seeds": 5, "minecraft:emerald": 4, "minecraft:coal": 4,
    }),
    VILLAGE_SHEPHERD: COMMON_CLAIM + Counter({
        SHEARS: 1, "minecraft:white_wool": 8, "minecraft:black_wool": 3, "minecraft:gray_wool": 3,
        "minecraft:brown_wool": 3, "minecraft:light_gray_wool": 3, "minecraft:emerald": 1,
        "minecraft:wheat": 6,
    }),
    VILLAGE_MASON: COMMON_CLAIM + Counter({
        FLOWER_POT: 1, "minecraft:clay_ball": 3, "minecraft:stone": 1, "minecraft:stone_bricks": 1,
        "minecraft:bread": 4, "minecraft:yellow_dye": 1, "minecraft:smooth_stone": 1,
        "minecraft:emerald": 1,
    }),
    VILLAGE_BUTCHER: COMMON_CLAIM + Counter({
        "minecraft:emerald": 1, "minecraft:porkchop": 3, "minecraft:wheat": 3, "minecraft:beef": 3,
        "minecraft:mutton": 3, "minecraft:coal": 3,
    }),
    WOODLAND_MANSION: COMMON_CLAIM + Counter({
        "minecraft:chainmail_chestplate": 1, "minecraft:vex_armor_trim_smithing_template": 1,
        "minecraft:lead": 1, "minecraft:enchanted_golden_apple": 1, "minecraft:music_disc_13": 1,
        "minecraft:music_disc_cat": 1, "minecraft:name_tag": 1, "minecraft:diamond_hoe": 1,
        "minecraft:diamond_chestplate": 1, "minecraft:melon_seeds": 4, "minecraft:pumpkin_seeds": 4,
        "minecraft:beetroot_seeds": 4, "minecraft:gunpowder": 8, "minecraft:rotten_flesh": 8,
        "minecraft:string": 8, "minecraft:coal": 4,
    }),
    BASTION_TREASURE: COMMON_CLAIM + Counter({
        "minecraft:netherite_upgrade_smithing_template": 1, "minecraft:snout_armor_trim_smithing_template": 1,
        "minecraft:netherite_ingot": 1, "minecraft:quartz": 23, "minecraft:diamond": 6,
        "minecraft:ancient_debris": 2, "minecraft:netherite_scrap": 1, "minecraft:diamond_sword": 1,
        "minecraft:spectral_arrow": 25, "minecraft:gilded_blackstone": 15, "minecraft:magma_cream": 8,
    }),
    BASTION_STABLE: COMMON_CLAIM + Counter({
        "minecraft:glowstone": 6, "minecraft:soul_sand": 7, "minecraft:crimson_nylium": 7,
        "minecraft:crimson_fungus": 7, "minecraft:crimson_roots": 7, "minecraft:leather": 3,
        "minecraft:snout_armor_trim_smithing_template": 1, "minecraft:netherite_upgrade_smithing_template": 1,
        "minecraft:golden_axe": 1, "minecraft:saddle": 1, "minecraft:golden_carrot": 17,
        "minecraft:cooked_porkchop": 5, "minecraft:gold_nugget": 8,
    }),
    END_CITY: COMMON_CLAIM + Counter({
        f"minecraft:{material}_{kind}": 1
        for material in ("diamond", "iron") for kind, *_ in END_CITY_GEAR
    }) + Counter({
        "minecraft:spire_armor_trim_smithing_template": 64, "minecraft:beetroot_seeds": 64,
        "minecraft:diamond_horse_armor": 1, "minecraft:iron_horse_armor": 1,
        "minecraft:golden_horse_armor": 1,
    }),
    JUNGLE_TEMPLE: COMMON_CLAIM + Counter({
        "minecraft:wild_armor_trim_smithing_template": 2, "minecraft:bamboo": 7,
        "minecraft:gold_ingot": 5, "minecraft:iron_ingot": 4, "minecraft:bone": 6,
        "minecraft:rotten_flesh": 3, "minecraft:emerald": 2, "minecraft:saddle": 1,
        "minecraft:iron_horse_armor": 1, "minecraft:golden_horse_armor": 1,
        "minecraft:diamond_horse_armor": 1,
    }),
}


def all_stacks(snbt):
    """Read only fixture inventories, where the host prints count before id."""
    stacks = re.findall(r'\bcount: (\d+), (?:Slot: \d+b, )?id: "([a-z0-9_./:-]+)"', snbt)
    game.require(len(stacks) == len(re.findall(r'\bid: "', snbt)), f"Unreadable stack in: {snbt}")
    counts = Counter()
    for amount, item in stacks:
        game.require(int(amount) > 0, f"Invalid stack in: {snbt}")
        if item in (WATER_BUCKET, CAKE):
            game.require(int(amount) == 1, f"Stacked {item} in: {snbt}")
        counts[item] += int(amount)
    return counts


def check_exact_components(snbt, item, choices):
    """Match precisely one known fixture stack regardless of printed field ordering."""
    fields = "|".join(re.escape(", ".join(parts)) for option in choices for parts in permutations(option))
    shape = (r'\{components: \{(?:' + fields
             + r')\}, count: 1, (?:Slot: \d+b, )?id: "' + re.escape(item) + r'"\}')
    game.require(len(re.findall(shape, snbt)) == 1, f"Saved {item} changed: {snbt}")


def check_intersection_axe(snbt):
    fields = ('"minecraft:enchantments": {"minecraft:sharpness": 5}', '"minecraft:damage": 1000')
    check_exact_components(snbt, "minecraft:diamond_axe", [fields])


def check_mansion_mail(snbt):
    fields = ('"minecraft:enchantments": {"minecraft:protection": 4}', '"minecraft:damage": 97')
    trim = 'material: "minecraft:copper"', 'pattern: "minecraft:vex"'
    choices = [(*fields, '"minecraft:trim": {' + ", ".join(order) + '}')
               for order in permutations(trim)]
    check_exact_components(snbt, "minecraft:chainmail_chestplate", choices)


def check_end_city_gear(snbt, *, trimmed):
    for kind, diamond_damage, iron_damage, first, second in END_CITY_GEAR:
        for material, damage in (("diamond", diamond_damage), ("iron", iron_damage)):
            item = f"{material}_{kind}"
            hidden = ["minecraft:enchantments"] if material == "diamond" else []
            groups = [
                [f'"minecraft:damage": {damage}'],
                ['"minecraft:enchantments": {' + ", ".join(
                    f'"minecraft:{key}": {level}' for key, level in order) + '}'
                 for order in permutations((first, second))],
            ]
            if trimmed and item in END_CITY_TRIMS:
                metal, pattern, hide_trim = END_CITY_TRIMS[item]
                trim = (f'material: "minecraft:{metal}"', f'pattern: "minecraft:{pattern}"')
                groups.append(['"minecraft:trim": {' + ", ".join(order) + '}'
                               for order in permutations(trim)])
                if hide_trim:
                    hidden.append("minecraft:trim")
            if hidden:
                # The host may omit an explicit false default when encoding the component.
                choices = []
                for order in permutations(hidden):
                    ids = "hidden_components: " + json.dumps(order)
                    choices.extend((ids, "hide_tooltip: 0b, " + ids, ids + ", hide_tooltip: 0b"))
                groups.append(['"minecraft:tooltip_display": {' + keys + '}' for keys in choices])
            check_exact_components(snbt, f"minecraft:{item}", product(*groups))


def read_fixture(folder):
    manifest = json.loads((folder / "fixture.json").read_text())
    table = manifest.get("loot_table")
    expected_kind = "chest" if table in SINGLE_CHESTS else "barrel"
    expected_dimension = END if table == END_CITY else (
        NETHER if table in (BASTION_TREASURE, BASTION_STABLE) else OVERWORLD)
    game.require(manifest.get("disposable_fixture") is True
                 and manifest.get("horizon_revision") == game.REV
                 and manifest.get("source") == "Minecraft Java 1.21.1 with Lootr Fabric 1.11.38.127"
                 and manifest.get("lootr_kind") == expected_kind
                 and manifest.get("dimension") == expected_dimension
                 and isinstance(manifest.get("loot_table"), str)
                 and manifest["loot_table"] in EXPECTED
                 and (table != END_CITY or type(manifest.get("armor_trims")) is bool)
                 and manifest.get("offline_names") == list(OFFLINE_NAMES)
                 and manifest.get("owners") == {"depleted": str(offline_uuid(DEPLETED)),
                                                "pickaxe": str(offline_uuid(STOCKED))},
                 "Pass an unedited disposable Java migration fixture export for a supported table")
    for key in ("lootr_container", "vanilla_chest"):
        pos = manifest.get(key)
        game.require(isinstance(pos, list) and len(pos) == 3 and all(type(x) is int for x in pos),
                     f"Invalid generated holder position: {key}")
    return manifest


def fingerprint(folder):
    paths = sorted(folder.rglob("*"))
    game.require(not any(is_link(path) for path in [folder, *paths]), "Fixture export contains a link")
    return {str(path.relative_to(folder)): game.digest(path) for path in paths if path.is_file()}


def is_link(path):
    return path.is_symlink() or path.is_junction()


def checked_export(folder, output_dir):
    game.require(not output_dir.is_relative_to(folder), "Output must be outside the retained export")
    before = fingerprint(folder)
    game.require("fixture.json" in before and str(Path("test-world/level.dat")) in before,
                 "The generated export must contain fixture.json and test-world/level.dat")
    return read_fixture(folder), before


def coords(pos):
    return " ".join(map(str, pos))


def fixture_console(server, dimension, command):
    if dimension != OVERWORLD:
        command = f"execute in {dimension} run {command}"
    return game.console(server, command)


def load_holders(server, manifest):
    console = partial(fixture_console, server, manifest["dimension"])
    for key in ("lootr_container", "vanilla_chest"):
        x, _, z = pos = manifest[key]
        console(f"forceload add {x} {z}")
        game.wait(lambda: "Test passed" in console(f"execute if loaded {coords(pos)}"),
                  f"upgraded {key} chunk loads", 45)


def jungle_hoppers(manifest):
    x, y, z = manifest["lootr_container"]
    vx, vy, vz = manifest["vanilla_chest"]
    return coords((x, y - 1, z)), coords((x, y + 1, z)), coords((vx, vy - 1, vz))


def setup_jungle_hoppers(console, manifest):
    extract, insert, control = jungle_hoppers(manifest)
    for pos in (extract, insert, control):
        console(f"setblock {pos} minecraft:hopper[facing=down]")
    game.require("Replaced" in console(f"item replace block {insert} container.0 with minecraft:lapis_lazuli"),
                 "The insertion probe must carry one marker towards the private chest")
    game.wait(lambda: all_stacks(console(f"data get block {control} Items")) == {"minecraft:iron_ingot": 2},
              "the vanilla hopper transfers both of the ordinary chest's ingots", 30)


def check_state(server, manifest, *, unopened, used=False, hoppers=False):
    console = partial(fixture_console, server, manifest["dimension"])
    site, vanilla = (coords(manifest[k]) for k in ("lootr_container", "vanilla_chest"))
    table = manifest["loot_table"]
    stocked = EXPECTED[table]
    if table in SINGLE_CHESTS:
        for pos, block in ((site, "lootr:lootr_chest"), (vanilla, "minecraft:chest")):
            game.require("Test passed" in console(f"execute if block {pos} {block}[type=single]"),
                         "The migrated and ordinary chests must stay separate and single")
    for name in OFFLINE_NAMES:
        key = f"lootr_player_{offline_uuid(name).hex}"
        claim = console(f"data get block {site} {key}")
        inventory = game.console(server, f"data get entity {name} Inventory")
        game.require("entity data: [" in inventory, f"Cannot read inventory for {name}: {inventory}")
        if name == STOCKED and unopened:
            game.require(all_stacks(claim) == stocked, f"Wrong migrated claim: {claim}")
        else:
            game.require(claim.endswith("block data: {}"), f"Claim is not exactly empty: {claim}")
        expected = stocked if name == STOCKED and not unopened else Counter()
        if expected and used:
            if table == VILLAGE_SNOWY_HOUSE:
                expected = expected - Counter({SOUP: 1}) + Counter({BOWL: 1})
            elif table == VILLAGE_SHEPHERD:
                expected = expected + Counter({SEEDS: 4})
        game.require(all_stacks(inventory) == expected, f"Wrong inventory for {name}: {inventory}")
        if name == STOCKED and table == TRIAL_INTERSECTION_BARREL:
            check_intersection_axe(claim if unopened else inventory)
        if name == STOCKED and table == TRIAL_INTERSECTION_CHEST:
            stacks = claim if unopened else inventory
            check_exact_components(stacks, "minecraft:diamond_axe", [('"minecraft:damage": 1000',)])
            check_exact_components(stacks, "minecraft:diamond_pickaxe", [('"minecraft:damage": 900',)])
        if name == STOCKED and table == WOODLAND_MANSION:
            check_mansion_mail(claim if unopened else inventory)
        if name == STOCKED and table == BASTION_TREASURE:
            check_exact_components(claim if unopened else inventory, "minecraft:diamond_sword",
                                   [('"minecraft:damage": 125',
                                     '"minecraft:enchantments": {"minecraft:sharpness": 4}')])
        if name == STOCKED and table == BASTION_STABLE:
            check_exact_components(claim if unopened else inventory, "minecraft:golden_axe",
                                   [('"minecraft:enchantments": {"minecraft:efficiency": 4}',)])
        if name == STOCKED and table == END_CITY:
            check_end_city_gear(claim if unopened else inventory, trimmed=manifest["armor_trims"])
        if name == STOCKED and table == VILLAGE_SHEPHERD:
            check_exact_components(claim if unopened else inventory, SHEARS,
                                   [(f'"minecraft:damage": {98 if used else 97}',)])
    game.require(console(f"data get block {site} lootr_table_seed").endswith("-4000000000L"),
                 "Migrated signed seed changed")
    if table in (END_CITY, JUNGLE_TEMPLE):
        game.require(console(f"data get block {site} lootr_table").endswith(f'"{table}"'),
                     "Migrated loot table changed")
    vanilla_items = console(f"data get block {vanilla} Items")
    vanilla_expected = {} if hoppers else {"minecraft:iron_ingot": 2}
    game.require(all_stacks(vanilla_items) == vanilla_expected
                 and "Test passed" in console(f"execute if block {vanilla} minecraft:chest"),
                 "The adjacent vanilla chest changed")
    if hoppers:
        extract, insert, control = jungle_hoppers(manifest)
        for pos, expected in ((extract, Counter()), (insert, Counter({"minecraft:lapis_lazuli": 1})),
                              (control, Counter({"minecraft:iron_ingot": 2}))):
            reply = console(f"data get block {pos} Items")
            game.require("block data: [" in reply and all_stacks(reply) == expected,
                         f"Wrong hopper inventory at {pos}: {reply}")
    game.require("Test failed" in console(
        f"execute positioned {site} if entity @e[type=minecraft:item,distance=..10]"),
        "Unexpected loose items at the migrated holder")


def private_menu_matches(menu, expected):
    # The headless menu inspector returns only occupied slots.
    if menu.get("screen") != "inventory" or menu.get("carried") is not None:
        return False
    slots = [slot for slot in menu["slots"] if 300 <= slot["slot"] < 327]
    if len({slot["slot"] for slot in slots}) != len(slots):
        return False
    contents = Counter()
    for slot in slots:
        stack = slot["stack"]
        if stack["count"] <= 0:
            return False
        contents[stack["item"]] += stack["count"]
    return contents == expected


def open_both(server, players, manifest, *, withdraw, stocked=False):
    dimension = manifest["dimension"]
    console = partial(fixture_console, server, dimension)
    x, y, z = pos = manifest["lootr_container"]
    site = coords(pos)
    kind = manifest["lootr_kind"]
    # Do not fill over the Jungle Temple extraction hoppers under the chest row.
    floor_start = z + 1 if manifest["loot_table"] == JUNGLE_TEMPLE else z - 2
    console(f"fill {x-2} {y-1} {floor_start} {x+2} {y-1} {z+3} minecraft:stone")
    console(f"fill {x-2} {y} {z+1} {x+2} {y+2} {z+3} minecraft:air")
    for name in OFFLINE_NAMES:
        client, _ = players[name]
        game.console(server, f"gamemode creative {name}")
        console(f"tp {name} {x+0.5} {y} {z+1.6} 180 40")

        def arrives():
            value = client.ask("state")
            at = (value.get("player") or {}).get("position") or (0, 0, 0)
            return value.get("screen") == "playing" and value.get("dimension") == dimension and all(
                abs(actual - expected) < .5 for actual, expected in zip(at, (x+.5, y, z+1.6)))

        game.wait(arrives, f"{name} reaches the migrated fixture")
        game.console(server, f"gamemode survival {name}")
        game.wait(lambda: client.ask("state").get("gamemode") == "survival", f"{name} enters Survival")
        game.wait(lambda: client.request(f"block {site}").get("block") == f"lootr:lootr_{kind}",
                  f"{name} receives the migrated {kind}")

        def open_menu():
            if client.ask("state").get("screen") == "container":
                return True
            result = client.request(f"interact {site}")
            if result.get("screen") == "container":
                return True
            # Let the teleport settle on the server before another interaction.
            time.sleep(0.6)
            return False

        game.wait(open_menu, f"{name} opens their migrated private claim")
        table = manifest["loot_table"]
        if table in (END_CITY, JUNGLE_TEMPLE):
            expected = EXPECTED[table] if name == STOCKED and stocked else Counter()
            game.wait(lambda: private_menu_matches(client.ask("menu"), expected),
                      f"{name} sees only the expected private stacks")
        if withdraw:
            game.withdraw(players[name])
        client.ask("close")
        # Move out of the ray used by the other player.
        console(f"tp {name} {x-1.5} {y} {z+2.5}")


def consume_snowy_house_soup(server, pair):
    client, _ = pair

    def food():
        return (client.ask("state").get("player") or {}).get("food", 20)

    game.console(server, f"effect give {STOCKED} minecraft:hunger 10 255 true")
    game.wait(lambda: food() <= 12, "stocked owner is hungry enough for the soup")
    game.console(server, f"effect clear {STOCKED} minecraft:hunger")
    time.sleep(0.2)
    before = food()
    client.ask(f"select {SOUP}")
    game.script_step(pair, {1: ["look 0 -80"], 3: ["mouse right down"], 37: ["mouse right up"]}, 42)
    game.wait(lambda: food() == before + 6, "vanilla beetroot soup restores exactly six food points")


def try_shepherd_pumpkin(server, manifest, players, *, first):
    x, y, z = manifest["lootr_container"]
    px, pz = x - 3, z + 2
    pumpkin = coords([px, y, pz])
    client, _ = players[STOCKED]

    def has_block(block):
        return "Test passed" in game.console(server, f"execute if block {pumpkin} minecraft:{block}")

    if first:
        game.console(server, f"setblock {px} {y-1} {pz} minecraft:stone")
        game.console(server, f"fill {px} {y+1} {pz} {px} {y+2} {pz} minecraft:air")
        game.console(server, f"setblock {pumpkin} minecraft:pumpkin")
        game.require(has_block("pumpkin"), "The ordinary pumpkin was not placed")
    else:
        game.require(has_block("carved_pumpkin"), "The carved vanilla pumpkin did not persist")
    game.console(server, f"tp {DEPLETED} {x+1.5} {y} {z+2.5}")
    game.wait(lambda: client.request(f"block {pumpkin}").get("block") ==
              ("minecraft:pumpkin" if first else "minecraft:carved_pumpkin"),
              "stocked client receives the vanilla pumpkin")
    client.ask(f"select {SHEARS}")
    client.request(f"interact {pumpkin}")
    if first:
        game.wait(lambda: has_block("carved_pumpkin"), "the migrated shears carve the ordinary pumpkin")
    else:
        game.script_step(players[STOCKED], {}, 15)
    selector = "@e[type=minecraft:item,distance=..4]"

    def collect_seeds():
        # Move the host-spawned items within pickup range. Do not create or clear any drops.
        game.console(server, f"execute positioned {pumpkin} run tp {selector} {STOCKED}")
        inventory = game.console(server, f"data get entity {STOCKED} Inventory")
        return all_stacks(inventory).get(SEEDS) == 4

    game.wait(collect_seeds, "only four ordinary pumpkin seeds are picked up")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("candidate", "fixture", "resources", "rust-lib"):
        parser.add_argument("--" + name, type=Path, required=True)
    loader = parser.add_mutually_exclusive_group(required=True)
    loader.add_argument("--runtime-dir", type=Path)
    loader.add_argument("--native-sdk-dir", type=Path)
    parser.add_argument("--output-dir", type=Path, default=Path(tempfile.gettempdir()))
    args = parser.parse_args()
    game.require(not is_link(args.fixture), "Fixture export contains a link")
    for key, path in vars(args).items():
        if path is not None:
            setattr(args, key, path.resolve(strict=True))
    manifest, before = checked_export(args.fixture, args.output_dir)
    root = Path(tempfile.mkdtemp(prefix="lootr-java-migration-", dir=args.output_dir))
    print(f"Disposable output: {root}", flush=True)
    args.baseline = None
    packages = game.prepare_package_inputs(args, root)
    replay(args, root, args.fixture, manifest, before, packages,
           package_type="native" if args.native_sdk_dir else "wasm", platform="linux-x64")


def replay(args, root, fixture, manifest, before, packages, *, package_type, platform):
    world = root / "world"
    port = game.initialize_world(world)
    # The exported Java test world can spawn players above an unsafe column.
    with (world / "server/server.properties").open("a") as props:
        props.write("gamemode=creative\nforce-gamemode=true\n")
    shutil.copytree(fixture / "test-world", world / "server/Fixture", dirs_exist_ok=True)
    (world / "server/config/lootr-server.conf").write_text("convert_on_chunk_load=false\n")
    table = manifest["loot_table"]
    consume = table == VILLAGE_SNOWY_HOUSE
    carve = table == VILLAGE_SHEPHERD
    hoppers = table == JUNGLE_TEMPLE
    if table == END_CITY:
        with game.phase(args, world, port, "view-only", args.candidate, player_names=OFFLINE_NAMES) as (server, players):
            load_holders(server, manifest)
            check_state(server, manifest, unopened=True)
            open_both(server, players, manifest, withdraw=False, stocked=True)
            check_state(server, manifest, unopened=True)
    with game.phase(args, world, port, "withdraw", args.candidate, player_names=OFFLINE_NAMES) as (server, players):
        load_holders(server, manifest)
        check_state(server, manifest, unopened=True)
        if hoppers:
            setup_jungle_hoppers(partial(fixture_console, server, manifest["dimension"]), manifest)
            check_state(server, manifest, unopened=True, hoppers=True)
        open_both(server, players, manifest, withdraw=True, stocked=True)
        check_state(server, manifest, unopened=False, hoppers=hoppers)
        if consume:
            consume_snowy_house_soup(server, players[STOCKED])
        if carve:
            try_shepherd_pumpkin(server, manifest, players, first=True)
        if consume or carve:
            check_state(server, manifest, unopened=False, used=True)
    with game.phase(args, world, port, "restart", args.candidate, player_names=OFFLINE_NAMES) as (server, players):
        load_holders(server, manifest)
        check_state(server, manifest, unopened=False, used=consume or carve, hoppers=hoppers)
        open_both(server, players, manifest, withdraw=True)
        if carve:
            try_shepherd_pumpkin(server, manifest, players, first=False)
        check_state(server, manifest, unopened=False, used=consume or carve, hoppers=hoppers)
    game.require(fingerprint(fixture) == before, "The retained fixture input changed")
    report = {"host": game.REV, "packages": packages, "players": 2, "fixture_source": manifest["source"],
              "loot_table": table, "dimension": manifest["dimension"],
              "stocked_owner_inventory": dict(EXPECTED[table]), "restart": True,
              "package_type": package_type, "platform": platform,
              "source_export_unchanged": True, "authentication": "offline-loopback"}
    if consume:
        report["beetroot_soup_consumed"] = True
        report["vanilla_bowl_retained_after_restart"] = True
        report["stocked_owner_inventory_after_restart"] = dict(
            EXPECTED[table] - Counter({SOUP: 1}) + Counter({BOWL: 1}))
    if carve:
        report["shears_damage_after_restart"] = 98
        report["pumpkin_seeds_after_restart"] = 4
    if table == END_CITY:
        report["view_only_restart"] = True
        report["armor_trims_checked"] = len(END_CITY_TRIMS) if manifest["armor_trims"] else 0
        report["exact_gear_stacks_checked"] = 2 * len(END_CITY_GEAR)
    if hoppers:
        report["vanilla_hopper_iron_ingots"] = 2
        report["private_hoppers_unchanged_after_restart"] = True
    if table in (END_CITY, JUNGLE_TEMPLE):
        report["client_private_menu_counts_checked"] = True
    (root / "result.json").write_text(json.dumps(report, indent=2) + "\n")
    for profile in ("server", *OFFLINE_NAMES):
        cache = world / profile / ".horizon-cache"
        if cache.is_dir():
            shutil.rmtree(cache)
    print("PASS exact migrated private inventories, ordinary chest and restart", flush=True)
    return report


if __name__ == "__main__":
    main()
