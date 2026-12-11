"""Replay the private ambient cue packet checks on two real loopback clients."""
import argparse
import json
from pathlib import Path
import re
import runpy
import shutil
import struct
import subprocess
import tempfile
import time

import check_linux_gameplay as game

SITE_COORDINATES = tuple(map(int, game.SITE.split()))
DISTANT_VANILLA = "13 100 2"
UNOPENED = "lootr:unopened"
REFRESH = "lootr:refresh_hint"
DECAY = "lootr:decay_hint"
CUES = (UNOPENED, REFRESH, DECAY)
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


def cue_window(server, root, label, expected):
    """Take a fresh window after the server and both clients settle."""
    time.sleep(0.5)
    paths = [root / name / f"{label}-packets.jsonl" for name in game.PLAYERS]
    starts = [len(path.read_bytes().rpartition(b"\n")[0].splitlines()) for path in paths]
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


def near(server, players):
    for i, name in enumerate(game.PLAYERS):
        x = 4.5 + i
        game.console(server, f"tp {name} {x} 100 2.5")
        client, _ = players[name]
        game.wait(lambda: abs((client.ask("state").get("player") or {}).get("position", [0])[0] - x) < 0.5,
                  f"{name} near the cue test barrel")


def scenario(args, root, archive):
    a, b = game.PLAYERS
    port = game.initialize_world(root)
    config = root / "server/config/lootr-server.conf"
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
    with game.phase(args, root, port, phase, args.candidate,
                    start_capture=args.start_capture) as (server, players):
        if not archive:
            game.setup(server)
            game.console(server, f"lootr prepare {game.SITE}")
            near(server, players)
            cue_window(server, root, phase, (UNOPENED, UNOPENED))
            game.require(all(game.claim(server, name) is None for name in game.PLAYERS),
                         "Unopened cues created a claim")
            game.open_claim(server, players, a)
            game.withdraw(players[a])
            players[a][0].ask("close")
        result = game.console(server, f"lootr schedule-refresh {game.SITE}")
        game.require("Scheduled Lootr refresh" in result, result)
        deadline = game.console(server, f"data get block {game.SITE} lootr_refresh_at")
        near(server, players)
        cue_window(server, root, phase, (REFRESH, UNOPENED))
        game.console(server, f"gamemode spectator {a}")
        cue_window(server, root, phase, (None, UNOPENED))
        game.console(server, f"gamemode survival {a}")
        # A is now next to ordinary storage and outside the private barrel's
        # range. That ordinary barrel must not acquire a Lootr hint or claim.
        game.require("Changed" in game.console(server, f"setblock {DISTANT_VANILLA} minecraft:barrel"),
                     "Could not place the distant ordinary barrel")
        game.require("Replaced" in game.console(
            server, f"item replace block {DISTANT_VANILLA} container.0 with {game.CONTROL_LOOT}"),
            "Could not stock the distant ordinary barrel")
        game.console(server, f"tp {a} 13.5 100 3.5")
        cue_window(server, root, phase, (None, UNOPENED))
        near(server, players)
        game.console(server, f'data merge block {game.SITE} {{lootr_generation:"fixture-invalid"}}')
        cue_window(server, root, phase, (None, UNOPENED))
        game.open_claim(server, players, b)
        players[b][0].ask("close")
        game.check_state(server, second_spent=False)

    with game.phase(args, root, port, "restart", args.candidate,
                    start_capture=args.start_capture) as (server, players):
        near(server, players)
        cue_window(server, root, "restart", (None, None))
        game.require(game.console(server, f"data get block {game.SITE} lootr_generation")
                     .endswith('"fixture-invalid"'), "Unreadable generation was overwritten")
        game.console(server, f"data merge block {game.SITE} {{lootr_generation:42L}}")
        cue_window(server, root, "restart", (REFRESH, REFRESH))
        result = game.console(server, f"lootr schedule-decay {game.SITE}")
        game.require("Scheduled Lootr decay" in result, result)
        cue_window(server, root, "restart", (DECAY, DECAY))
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
    git = ["git", "-C", args.capture_source]
    head = subprocess.check_output([*git, "rev-parse", "HEAD"], text=True).strip()
    game.require(head == game.REV, "Packet capture must use the pinned Horizon source revision")
    subprocess.run([*git, "diff", "--quiet", "HEAD", "--", "tools/net_capture.py",
                    "crates/horizon-protocol/src/ids.rs"], check=True)
    args.start_capture = runpy.run_path(str(args.capture_source / "tools/net_capture.py"))["start_background"]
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
