"""Capture the same private barrel from two actual offscreen Windows clients."""

import argparse
import hashlib
import json
import os
from pathlib import Path
from types import SimpleNamespace

import check_linux_gameplay as game
from windows_native_fixture import Builder
from sdk import REV

HOLDER = "LootrC"  # The wire profile name is limited to 16 characters.
POSITIONS = {"front": (7.25, 100, 0.5), "side": (4.5, 100, 3.25)}
HEADER = b"\x89PNG\r\n\x1a\n"


def capture(server, player, client, face, destination):
    x, y, z = POSITIONS[face]
    game.console(server, f"tp {player} {x} {y} {z}")

    def arrived():
        state = client.ask("state")
        position = (state.get("player") or {}).get("position")
        return position and all(abs(want - got) < 0.06 for want, got in zip((x, y, z), position))

    game.wait(arrived, f"{player} camera at the {face}")
    client.ask("look-at 4.5 100.5 0.5")
    game.wait(lambda: client.ask("status").get("renderer"), f"{player} started rendering", 30)
    client.ask(f"screenshot {destination}")
    game.wait(destination.is_file, f"{player} wrote a screenshot")
    image = destination.read_bytes()
    game.require(image.startswith(HEADER) and len(image) > 1000, f"Invalid screenshot {destination.name}")
    game.console(server, f"tp {player} 12.5 100 5.5")
    return hashlib.sha256(image).hexdigest()


def run(candidate, resources, root):
    for marker in ("horizon-prepare.json", "horizon-resources.json", "data"):
        game.require((resources / marker).exists(), f"Missing prepared resource {marker}")
    root.mkdir()
    frames = root / "screenshots"
    frames.mkdir()
    runtime = Builder(root / "sdk")
    build = runtime.install(candidate, root / "installed")
    args = SimpleNamespace(candidate=candidate, resources=resources, windows_runtime=root,
                           native_builds={candidate: build}, offscreen_players=game.PLAYERS)
    world = root / "world"
    port = game.initialize_world(world)
    (world / "server/config/lootr-server.conf").write_text("convert_on_chunk_load=false\n")
    receipts = {}
    try:
        with game.phase(args, world, port, "render", candidate) as (server, players):
            game.setup(server)
            a, b = game.PLAYERS
            game.open_claim(server, players, a)
            game.withdraw(players[a])
            players[a][0].ask("close")
            game.require(game.claim(server, a) == "{}" and game.claim(server, b) is None,
                         "Need one spent owner and one unclaimed observer for the side-by-side view")
            game.console(server, "time set noon")
            game.console(server, "weather clear 6000")
            with game.launch(args, world / HOLDER, "opener", candidate, port=port, name=HOLDER) as opener:
                game.wait(lambda: opener.ask("state").get("screen") == "playing", "headless opener joined", 150)
                game.console(server, f"effect give {HOLDER} minecraft:invisibility 9999 0 true")
                game.console(server, f"tp {HOLDER} 4.5 100 -1.2")
                game.barrel_state(server, players, False)
                for opened in (False, True):
                    if opened:
                        def opened_menu():
                            if opener.ask("state").get("screen") == "container":
                                return True
                            return opener.request(f"interact {game.SITE}").get("screen") == "container"

                        game.wait(opened_menu, "headless opener holds the barrel menu")
                        game.barrel_state(server, players, True)
                    phase = "open" if opened else "closed"
                    for face in POSITIONS:
                        for identity, player in (("claimed", a), ("unclaimed", b)):
                            name = f"{phase}-{face}-{identity}.png"
                            receipts[name] = capture(server, player, players[player][0], face, frames / name)
                opener.ask("close")
                game.barrel_state(server, players, False)
            game.require(game.claim(server, a) == "{}" and game.claim(server, b) is None,
                         "Capturing the images affected private claims")
            game.require("minecraft:diamond" in game.console(server, f"data get block {game.VANILLA} Items"),
                         "Vanilla control lost its diamond")
    except Exception:
        for log in sorted(world.glob("*/*.log")):
            print(f"\n{log.relative_to(world)}", flush=True)
            print("\n".join(log.read_text(errors="replace").splitlines()[-100:]), flush=True)
        raise
    (frames / "receipt.json").write_text(json.dumps({
        "host": REV, "candidate_sha256": game.digest(candidate), "windows": True,
        "capture_mode": "offscreen", "frames": receipts,
    }, indent=2) + "\n")
    print(f"Captured {len(receipts)} graphical frames in {frames}", flush=True)


if __name__ == "__main__":
    if os.name != "nt":
        raise SystemExit("Run the offscreen fixture on the Windows runner")
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ["candidate", "resources", "output"]:
        parser.add_argument(f"--{key}", required=True, type=Path)
    options = parser.parse_args()
    run(options.candidate.resolve(strict=True), options.resources.resolve(strict=True),
        options.output.resolve())
