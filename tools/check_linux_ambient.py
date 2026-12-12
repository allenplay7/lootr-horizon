"""Replay the private ambient cue packet checks on two real loopback clients."""
import argparse
import json
from pathlib import Path
import re
import shutil
import struct
import tempfile
import time

import check_linux_gameplay as game

SITE_COORDINATES = tuple(map(int, game.SITE.split()))
DISTANT_VANILLA = "13 100 2"
UNOPENED = "lootr:unopened"
REFRESH = "lootr:refresh_hint"
DECAY = "lootr:decay_hint"
CUES = (UNOPENED, REFRESH, DECAY)
PARTICLES = {UNOPENED: "enchant", REFRESH: "happy_villager", DECAY: "smoke"}
CONFIG = (
    "convert_on_chunk_load=false\nambient_unopened_particles=true\n"
    "ambient_timer_particles=true\nrefresh_ticks=14400\ndecay_ticks=7200\n"
    "refresh_all=false\ndecay_all=false\n"
)


def cue_payload(packet):
    if (packet.get("state"), packet.get("dir"), packet.get("name")) != ("play", "s2c", "custom_payload"):
        return None
    data = bytes.fromhex(packet["data"])
    for cue in CUES:
        channel = cue.encode("ascii")
        prefix = bytes([len(channel)]) + channel  # All three identifiers fit a one-byte VarInt.
        if data.startswith(prefix):
            return cue, data[len(prefix):]
    return None


def parse_gametime(response):
    match = re.fullmatch(r"The game time is ([0-9]+) tick\(s\)", response)
    game.require(match is not None, f"Unexpected game time response: {response}")
    return int(match[1])


def rendered_window(client, before, expected):
    status = client.ask("status")
    game.require(status.get("renderer"), "Ambient particle probe requires an active renderer")
    after = {key.removeprefix("minecraft:"): count for key, count in status["particles"].items()}
    if before is None:
        return after
    increased = {kind for kind in PARTICLES.values() if after.get(kind, 0) > before.get(kind, 0)}
    want = {PARTICLES[expected]} if expected else set()
    game.require(increased == want, f"Local particle engine expected {want}, produced {increased}")
    return after


def cue_window(server, root, label, expected, *, graphical=None, muted_refresh=False):
    """Take a fresh window after the server and both clients settle."""
    time.sleep(0.5)
    paths = [root / name / f"{label}-packets.jsonl" for name in game.PLAYERS]
    starts = [len(path.read_bytes().rpartition(b"\n")[0].splitlines()) for path in paths]
    before = {name: rendered_window(graphical[name][0], None, None) for name in game.PLAYERS} if graphical else {}
    def tick():
        return parse_gametime(game.console(server, "time query gametime"))
    until = tick() + 160  # Two complete sampling cycles, even on a slow host.
    game.wait(lambda: tick() >= until, f"{label} ambient sample window", timeout=45)
    time.sleep(0.2)  # Allow the last packet to reach the capture file.
    for name, path, start, want in zip(game.PLAYERS, paths, starts, expected, strict=True):
        lines = path.read_bytes().rpartition(b"\n")[0].splitlines()[start:]
        actual = set()
        for line in lines:
            if (receipt := cue_payload(json.loads(line))) is not None:
                cue, payload = receipt
                game.require(payload == struct.pack(">iii", *SITE_COORDINATES) + b"minecraft:overworld",
                             f"{label}, {name}: {cue} contains an unexpected position or extra data")
                actual.add(cue)
        game.require(actual == ({want} if want else set()),
                     f"{label}, {name}: expected {want}, got {sorted(actual)}")
        if graphical:
            local = None if muted_refresh and name == game.PLAYERS[0] and want == REFRESH else want
            rendered_window(graphical[name][0], before[name], local)
            print(f"{label}: {name} packet={want}, local particle={PARTICLES.get(local)}", flush=True)


def near(server, players):
    for i, name in enumerate(game.PLAYERS):
        x = 4.5 + i
        game.console(server, f"tp {name} {x} 100 2.5")
        client, _ = players[name]
        game.wait(lambda: abs((client.ask("state").get("player") or {}).get("position", [0])[0] - x) < 0.5,
                  f"{name} near the cue test barrel")


def scenario(args, root, archive=None):
    a, b = game.PLAYERS
    port = game.initialize_world(root)
    config = root / "server/config/lootr-server.conf"
    graphics = bool(getattr(args, "offscreen_players", ()))

    def check(server, players, label, expected, *, muted_refresh=False):
        cue_window(server, root, label, expected, graphical=players if graphics else None,
                   muted_refresh=muted_refresh)

    if archive:
        with game.phase(args, root, port, "baseline", archive) as (server, players):
            game.setup(server)
            game.open_claim(server, players, a)
            game.withdraw(players[a])
            players[a][0].ask("close")
            game.require(game.claim(server, a) == "{}" and game.claim(server, b) is None,
                         "The baseline should have exactly one spent claim")
    config.write_text(CONFIG)
    phase = "upgrade" if archive else "fresh"
    with game.phase(args, root, port, phase, args.candidate, capture=True) as (server, players):
        if not archive:
            game.setup(server)
            game.console(server, f"lootr prepare {game.SITE}")
            near(server, players)
            check(server, players, phase, (UNOPENED, UNOPENED))
            game.require(all(game.claim(server, name) is None for name in game.PLAYERS),
                         "Unopened cues created a claim")
            game.open_claim(server, players, a)
            game.withdraw(players[a])
            players[a][0].ask("close")
        result = game.console(server, f"lootr schedule-refresh {game.SITE}")
        game.require("Scheduled Lootr refresh" in result, result)
        deadline = game.console(server, f"data get block {game.SITE} lootr_refresh_at")
        near(server, players)
        check(server, players, phase, (REFRESH, UNOPENED))
        game.console(server, f"gamemode spectator {a}")
        check(server, players, phase, (None, UNOPENED))
        game.console(server, f"gamemode survival {a}")
        # A is now next to ordinary storage and outside the private barrel's
        # range. That ordinary barrel must not acquire a Lootr hint or claim.
        game.require("Changed" in game.console(server, f"setblock {DISTANT_VANILLA} minecraft:barrel"),
                     "Could not place the distant ordinary barrel")
        game.require("Replaced" in game.console(
            server, f"item replace block {DISTANT_VANILLA} container.0 with {game.CONTROL_LOOT}"),
            "Could not stock the distant ordinary barrel")
        game.console(server, f"tp {a} 13.5 100 3.5")
        check(server, players, phase, (None, UNOPENED))
        near(server, players)
        game.console(server, f'data merge block {game.SITE} {{lootr_generation:"fixture-invalid"}}')
        check(server, players, phase, (None, UNOPENED))
        game.open_claim(server, players, b)
        players[b][0].ask("close")
        game.check_state(server, second_spent=False)

    if graphics:
        client_config = root / a / "config/lootr-client.conf"
        client_config.parent.mkdir(exist_ok=True)
        client_config.write_text("unopened_particles=true\nrefresh_particles=false\ndecay_particles=true\n")
    with game.phase(args, root, port, "restart", args.candidate, capture=True) as (server, players):
        near(server, players)
        check(server, players, "restart", (None, None))
        game.require(game.console(server, f"data get block {game.SITE} lootr_generation")
                     .endswith('"fixture-invalid"'), "Unreadable generation was overwritten")
        game.console(server, f"data merge block {game.SITE} {{lootr_generation:42L}}")
        check(server, players, "restart", (REFRESH, REFRESH), muted_refresh=graphics)
        result = game.console(server, f"lootr schedule-decay {game.SITE}")
        game.require("Scheduled Lootr decay" in result, result)
        check(server, players, "restart", (DECAY, DECAY))
        game.require(game.console(server, f"data get block {game.SITE} lootr_refresh_at") == deadline,
                     "The saved refresh deadline was changed")
        game.check_state(server, second_spent=False)
        for name in game.PLAYERS:
            game.open_claim(server, players, name)
            game.withdraw(players[name])
            players[name][0].ask("close")
        game.check_state(server, second_spent=True)

    with game.phase(args, root, port, "final-restart", args.candidate) as (server, players):
        game.check_state(server, second_spent=True)
        for name in game.PLAYERS:
            game.open_claim(server, players, name)
            game.withdraw(players[name])
            players[name][0].ask("close")
        game.check_state(server, second_spent=True)
        game.require("Test passed" in game.console(server, f"execute if block {DISTANT_VANILLA} minecraft:barrel"),
                     "The distant vanilla barrel was converted")
        ordinary = game.console(server, f"data get block {DISTANT_VANILLA} Items")
        game.require(ordinary.count(game.CONTROL_LOOT) == 1 and "count: 1" in ordinary,
                     "The distant vanilla barrel inventory changed")
    print("PASS", phase, "ambient isolation, save integrity and restart", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("candidate", "resources", "rust-lib", "capture-source"):
        parser.add_argument("--" + name, type=Path, required=True)
    loader = parser.add_mutually_exclusive_group(required=True)
    loader.add_argument("--runtime-dir", type=Path, help="Pinned runtime directories for Wasm")
    loader.add_argument("--native-sdk-dir", type=Path, help="Pinned runtime and API SDK archives for native")
    parser.add_argument("--baseline", type=Path)
    parser.add_argument("--output-dir", type=Path, default=Path(tempfile.gettempdir()))
    args = parser.parse_args()
    for key, path in vars(args).items():
        if path is not None:
            setattr(args, key, path.resolve(strict=True))
    if args.runtime_dir:
        game.runtime(args.runtime_dir, server=True)
        game.runtime(args.runtime_dir, server=False)
    args.start_capture = game.load_capture_decoder(args.capture_source)
    modes = [("fresh", None)]
    if args.baseline:
        modes.append(("upgrade", args.baseline))
    root = Path(tempfile.mkdtemp(prefix="lootr-ambient-", dir=args.output_dir))
    print(f"Disposable output: {root}", flush=True)
    inputs = game.prepare_package_inputs(args, root)
    for name, archive in modes:
        scenario(args, root / name, archive)
        for profile in ("server", *game.PLAYERS):
            cache = root / name / profile / ".horizon-cache"
            if cache.is_dir():
                shutil.rmtree(cache)
    result = {"host": game.REV, "authentication": "offline-loopback", "players": 2,
              "package_type": "native" if args.native_sdk_dir else "wasm",
              "packages": inputs, "passed": [name for name, _ in modes]}
    (root / "result.json").write_text(json.dumps(result, indent=2) + "\n")


if __name__ == "__main__":
    main()
