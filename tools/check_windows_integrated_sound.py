"""Verify the integrated Windows client's own sound-event playback on a disposable world."""

import argparse
from contextlib import contextmanager
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import time

import check_linux_gameplay as game
from sdk import REV, ROOT
from windows_native_fixture import Builder


@contextmanager
def integrated(executable, deps, resources, home, label):
    endpoint = home / "control.json"
    endpoint.unlink(missing_ok=True)
    env = os.environ | {
        "HORIZON_HOME": str(home), "APPDATA": str(home / "appdata"),
        "LOCALAPPDATA": str(home / "localappdata"), "HORIZON_NO_AUDIO": "1",
        "PATH": os.pathsep.join((str(deps), os.environ["PATH"])),
    }
    command = [executable, "--resources", resources, "--control-socket", endpoint,
               "--world", "Fixture", "--game-dir", home, "--home", home,
               "--developer-single-player", "--creative", "--test-terrain",
               "--offscreen", "--no-pause", "--width", "640", "--height", "480"]
    path = home / f"{label}.log"
    with path.open("w") as log:
        proc = subprocess.Popen(command, cwd=home, env=env, stdin=subprocess.DEVNULL,
                                stdout=log, stderr=subprocess.STDOUT)
        client = None
        try:
            def ready():
                game.require(proc.poll() is None, f"Integrated client exited: {proc.returncode}")
                return game.Control(endpoint) if endpoint.is_file() else None

            client = game.wait(ready, "integrated client control endpoint", 150)
            game.wait(lambda: client.ask("state").get("screen") == "playing", "local fixture world", 150)
            game.wait(lambda: client.ask("status").get("renderer"), "integrated offscreen renderer", 30)
            yield client
            client.ask("quit")
            proc.wait(timeout=60)
            game.require(proc.returncode == 0, f"Integrated save failed: {proc.returncode}")
        finally:
            if client is not None:
                client.close()
            if proc.poll() is None:
                proc.kill()
                proc.wait()


def heard(client):
    counts = client.ask("status")["heard"]
    return tuple(sum(n for key, n in counts.items() if key.removeprefix("minecraft:") == f"block.barrel.{edge}")
                 for edge in ("open", "close"))


def play_barrel(client, site, block_id):
    x, y, z = map(int, site.split())
    target = (x + .5, y, z + 1.6)
    client.ask(f"chat /tp @s {target[0]} {target[1]} {target[2]} 180 40")

    def arrived():
        position = (client.ask("state").get("player") or {}).get("position")
        return position and all(abs(a - b) < .3 for a, b in zip(position, target, strict=True))

    game.wait(arrived, f"local player approaches {site}")
    before = heard(client)
    game.wait(lambda: client.ask("state").get("screen") == "container"
              or client.request(f"interact {site}").get("screen") == "container", f"open local barrel {site}")
    game.wait(lambda: heard(client) == (before[0] + 1, before[1]), "integrated local open sound")
    game.wait(lambda: client.request(f"block {site}").get("block") == block_id, f"local barrel type {block_id}")
    client.ask("close")
    game.wait(lambda: heard(client) == (before[0] + 1, before[1] + 1), "integrated local close sound")
    time.sleep(.35)
    game.require(heard(client) == (before[0] + 1, before[1] + 1), "Integrated client played a duplicate cue")


def run(candidate, resources, output_dir):
    output = Path(tempfile.mkdtemp(prefix="lootr-win-local-sound-", dir=output_dir))
    print(f"Disposable integrated sound fixture: {output}", flush=True)
    home = output / "profile"
    shutil.copytree(ROOT / "tests/fixtures/custom-loot-pack", home / "saves/Fixture/datapacks/lootr_qa")
    (home / "horizon-mods.txt").write_text("mod.lootr:true\n")
    (home / "config").mkdir()
    (home / "config/lootr-server.conf").write_text("convert_on_chunk_load=false\n")
    builder = Builder(output / "sdk")
    executable, deps, _ = builder.install(candidate, output / "installed")["client"]
    try:
        for label in ("fresh", "restart"):
            with integrated(executable, deps, resources, home, label) as client:
                game.require(heard(client) == (0, 0), "Integrated local barrel sound replayed on launch")
                if label == "fresh":
                    client.ask("chat /tp @s 4.5 101 2.5")
                    client.ask("chat /fill 0 99 -3 12 99 6 minecraft:stone")
                    client.ask("chat /fill 0 100 -3 12 104 6 minecraft:air")
                    client.ask(f"chat /setblock {game.VANILLA} minecraft:barrel[facing=east]")
                    client.ask(f"chat /item replace block {game.VANILLA} container.0 with {game.CONTROL_LOOT}")
                    client.ask(f'chat /setblock {game.SITE} minecraft:barrel[facing=east]'
                               f'{{LootTable:"lootr_qa:chests/sample",LootTableSeed:{game.SEED}L}}')
                    client.ask("chat /gamemode survival")
                play_barrel(client, game.VANILLA, "minecraft:barrel")
                play_barrel(client, game.SITE, "lootr:lootr_barrel")
                print(f"{label}: the integrated player received one local open and close per barrel", flush=True)
    except Exception:
        for log in sorted(home.glob("*.log")):
            print(f"\n{log.name}\n" + "\n".join(log.read_text(errors="replace").splitlines()[-100:]), flush=True)
        raise
    print(json.dumps({"host": REV, "mode": "windows-native-integrated-local-events", "passed": ["fresh", "restart"],
                      "candidate_sha256": game.digest(candidate), "physical_audio": False}), flush=True)


if __name__ == "__main__":
    if os.name != "nt":
        raise SystemExit("Use the Flowberry Windows runner")
    parser = argparse.ArgumentParser(description=__doc__)
    for argument in ("candidate", "resources", "output-dir"):
        parser.add_argument("--" + argument, type=Path, required=True)
    args = parser.parse_args()
    run(args.candidate.resolve(strict=True), args.resources.resolve(strict=True), args.output_dir.resolve(strict=True))
