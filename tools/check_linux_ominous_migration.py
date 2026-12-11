"""Check the verified migration stack in a disposable real Horizon world."""
import argparse
import json
from pathlib import Path
import re
import tempfile

import check_linux_gameplay as game
from java_save_fixture import offline_uuid

BOTTLE = "minecraft:ominous_bottle"
AMPLIFIER = "minecraft:ominous_bottle_amplifier"
EFFECT = "minecraft:bad_omen"
PREFIX = "LOOTR_FIXTURE_OMINOUS="


def migrated_stack(log):
    rows = [line.removeprefix(PREFIX) for line in log.read_text().splitlines() if line.startswith(PREFIX)]
    game.require(rows == [f"{BOTTLE},3,3"], "Need one passing offline migrated-bottle receipt")
    item, count, amplifier = rows[0].split(",")
    return item, int(count), int(amplifier)


def state(server, count, amplifier, *, stocked, consumed=False):
    a, b = game.PLAYERS
    game.require(game.claim(server, a) == "{}", "Spent player claim changed")
    saved = game.claim(server, b)
    if stocked:
        verify_bottles(saved or "", count, amplifier)
    else:
        game.require(saved == "{}", f"Stocked owner's claim did not stay emptied: {saved}")
    inv_a = game.console(server, f"data get entity {a} Inventory")
    inv_b = game.console(server, f"data get entity {b} Inventory")
    game.require(inv_a.count(game.LOOT) == 1 and "count: 1" in inv_a and BOTTLE not in inv_a,
                 f"Other owner's inventory changed: {inv_a}")
    if stocked:
        game.require(inv_b.endswith("[]"), "Owner obtained loot before opening the migrated claim")
    else:
        verify_bottles(inv_b, count - int(consumed), amplifier)
    game.require(game.console(server, f"data get block {game.SITE} lootr_table_seed").endswith(f"{game.SEED}L"),
                 "Saved loot seed changed")
    ordinary = game.console(server, f"data get block {game.VANILLA} Items")
    game.require(ordinary.count(game.CONTROL_LOOT) == 1 and "count: 1" in ordinary,
                 "Ordinary barrel inventory changed")
    game.require("Test failed" in game.console(
        server, f"execute positioned {game.SITE} if entity @e[type=minecraft:item,distance=..15]"),
        "Unexpected item entity near the migrated claim")


def verify_bottles(value, count, amplifier):
    game.require(value.count(BOTTLE + '"') == 1 and re.search(rf"\bcount: {count}(?![0-9])", value)
                 and re.search(rf'"{AMPLIFIER}": {amplifier}(?![0-9])', value), f"Migrated bottle stack changed: {value}")


def effects(server, owner):
    return game.console(server, f"data get entity {owner} active_effects")


def check_effect(server, owner, amplifier):
    return EFFECT in (active := effects(server, owner)) and f"amplifier: {amplifier}" in active


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("candidate", "datafix-log", "resources", "rust-lib"):
        parser.add_argument("--" + name, type=Path, required=True)
    loader = parser.add_mutually_exclusive_group(required=True)
    loader.add_argument("--runtime-dir", type=Path)
    loader.add_argument("--native-sdk-dir", type=Path)
    parser.add_argument("--output-dir", type=Path, default=Path(tempfile.gettempdir()))
    args = parser.parse_args()
    for key, path in vars(args).items():
        if path is not None:
            setattr(args, key, path.resolve(strict=True))
    args.baseline = None
    item, count, amplifier = migrated_stack(args.datafix_log)
    root = Path(tempfile.mkdtemp(prefix="lootr-ominous-", dir=args.output_dir))
    print(f"Disposable output: {root}", flush=True)
    packages = game.prepare_package_inputs(args, root)
    world = root / "world"
    port = game.initialize_world(world)
    (world / "server/config/lootr-server.conf").write_text("convert_on_chunk_load=false\n")
    a, b = game.PLAYERS

    with game.phase(args, world, port, "write-migrated-claim", args.candidate) as (server, players):
        game.setup(server)
        for name in game.PLAYERS:
            game.open_claim(server, players, name)
            if name == a:
                game.withdraw(players[name])
            players[name][0].ask("close")
        game.check_state(server, second_spent=False)
        key = f"lootr_player_{offline_uuid(b).hex}"
        game.console(server, f"data remove block {game.SITE} {key}")
        stack = f'{{id:"{item}",count:{count},components:{{"{AMPLIFIER}":{amplifier}}}}}'
        game.console(server, f'data merge block {game.SITE} {{{key}:{{"0":{stack}}}}}')
        state(server, count, amplifier, stocked=True)

    with game.phase(args, world, port, "withdraw-and-drink", args.candidate) as (server, players):
        state(server, count, amplifier, stocked=True)
        for name in game.PLAYERS:
            game.open_claim(server, players, name)
            game.withdraw(players[name])
            players[name][0].ask("close")
        state(server, count, amplifier, stocked=False)
        game.script_step(players[b], {1: ["look 0 -80"], 3: ["mouse right down"],
                                     37: ["mouse right up"]}, 42)
        # Stop holding any consumable before an interaction can fall
        # through to item use. The player will reopen the barrel empty-handed.
        players[b][0].ask("select 2")
        game.wait(lambda: check_effect(server, b, amplifier), "only stocked owner receives Bad Omen IV")
        game.require(EFFECT not in effects(server, a), "The other player gained the owner's effect")
        state(server, count, amplifier, stocked=False, consumed=True)

    with game.phase(args, world, port, "reopen-after-restart", args.candidate) as (server, players):
        state(server, count, amplifier, stocked=False, consumed=True)
        players[b][0].ask("select 2")
        for name in game.PLAYERS:
            game.open_claim(server, players, name)
            game.withdraw(players[name])
            players[name][0].ask("close")
        state(server, count, amplifier, stocked=False, consumed=True)
        game.require(check_effect(server, b, amplifier) and EFFECT not in effects(server, a),
                     "Bad Omen IV did not stay with its owner across restart")

    report = {"host": game.REV, "packages": packages,
              "package_type": "native" if args.native_sdk_dir else "wasm", "players": 2, "source_version": 3955,
              "migrated_bottles": count, "amplifier": amplifier, "remaining": count - 1}
    (root / "result.json").write_text(json.dumps(report, indent=2) + "\n")
    print("PASS owner-only withdrawal, Bad Omen IV, exact remaining stock and restart", flush=True)


if __name__ == "__main__":
    main()
