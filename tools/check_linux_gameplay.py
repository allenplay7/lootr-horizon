"""Exercise a Lootr package on the pinned Linux host and two headless clients."""
import argparse
from collections import Counter
from contextlib import ExitStack, contextmanager
import hashlib
import json
import os
import re
from pathlib import Path
import runpy
import shutil
import socket
import subprocess
import tempfile
import time
import tomllib
from zipfile import ZipFile

from container_sound_receipts import BLOCK_CATEGORY, container_receipts, load_sound_ids
from sdk import REV, ROOT

PLAYERS = ("LootrA", "LootrB")
SITE = "4 100 0"
VANILLA = "8 100 0"
SOUND_HOLDERS = (
    ("1 100 6", "minecraft:chest", "facing=east", "lootr:lootr_chest", "chest", -711),
    ("4 100 6", "minecraft:trapped_chest", "facing=east", "lootr:lootr_trapped_chest", "chest", -712),
    ("7 100 6", "minecraft:shulker_box", "facing=up", "lootr:lootr_shulker", "shulker_box", -713),
)
SEED = -1234567890123
LOOT = "minecraft:emerald"
CONTROL_LOOT = "minecraft:diamond"
TARGET = "x86_64-unknown-linux-gnu"
CAPTURE_INPUTS = {
    "tools/net_capture.py": "dcd5c492b7ab76afd5a4f6ac14bebfe3cfc3e8b24299927e1013b3756d64ea27",
    "crates/horizon-protocol/src/ids.rs": "3d8d58c5de5e949aca9a0fe3bad6ade35432e6395006c738c48fe3eb3fa409d6",
}


def require(condition, explanation):
    if not condition:
        raise RuntimeError(explanation)


def configure_sound_probe(args):
    if not args.sound_probe:
        return
    args.start_capture = load_capture_decoder(args.sound_probe)
    args.sound_ids = load_sound_ids(args.resources)


def load_capture_decoder(source):
    for relative, expected in CAPTURE_INPUTS.items():
        path = source / relative
        require(path.is_file() and digest(path) == expected,
                f"The packet probe needs unchanged {relative} from Horizon {REV}")
    return runpy.run_path(str(source / "tools/net_capture.py"))["start_background"]


def digest(path):
    with path.open("rb") as data:
        return hashlib.file_digest(data, "sha256").hexdigest()


def version(archive):
    with ZipFile(archive) as package:
        with package.open("mod.wasm") as payload:
            require(payload.read(8) == b"\0asm\1\0\0\0", f"Invalid Wasm package: {archive}")
        manifest = tomllib.loads(package.read("horizon-mod.toml").decode())
    require(manifest["id"] == "lootr", f"Not a Lootr package: {archive}")
    return manifest["version"]


def runtime(directory, server):
    directory = directory / (TARGET + ("-server" if server else ""))
    prebuilt = json.loads((directory / "horizon-prebuilt.json").read_text())
    require(prebuilt.get("commit") == REV and prebuilt.get("target") == TARGET
            and prebuilt.get("side") == ("server" if server else "client"),
            f"Wrong Horizon build: {directory}. Expected Linux {REV}")
    require((directory / "bin/horizon-client").is_file(), f"Missing executable: {directory}")
    return directory


def wait(test, description, timeout=20):
    expiry = time.monotonic() + timeout
    problem = ""
    while time.monotonic() < expiry:
        try:
            if result := test():
                return result
        except (OSError, ValueError) as err:
            problem = str(err)
        time.sleep(0.2)
    raise RuntimeError(f"Timed out waiting for {description} {problem}".rstrip())


class Control:
    def __init__(self, endpoint):
        info = json.loads(endpoint.read_text())
        if info["transport"] == "unix":
            self.socket = socket.socket(socket.AF_UNIX)
            self.socket.settimeout(20)
            self.socket.connect(info["path"])
        else:
            self.socket = socket.create_connection(("127.0.0.1", info["port"]), timeout=20)
        self.reader = self.socket.makefile("rb")
        try:
            self.ask("auth " + info["token"])
        except BaseException:
            self.close()
            raise

    def request(self, command):
        self.socket.sendall((command + "\n").encode())
        return json.loads(self.reader.readline())

    def ask(self, command):
        result = self.request(command)
        # Avoid printing the local control token on an authentication failure.
        label = command.split()[0] if command.startswith("auth ") else command
        require(result.get("ok") is not False and not result.get("error"), f"Control command failed: {label}")
        return result

    def close(self):
        self.reader.close()
        self.socket.close()


def console(server, command):
    return " ".join(server.ask("console " + command)["output"])


@contextmanager
def launch(args, home, label, archive, *, port=None, name=None):
    client = name is not None
    windows_runtime = getattr(args, "windows_runtime", None)
    if builds := getattr(args, "native_builds", {}).get(archive):
        executable, deps, _ = builds["client" if client else "server"]
        home.mkdir(parents=True, exist_ok=True)
    else:
        if windows_runtime:
            executable, deps = windows_runtime / "horizon-client.exe", windows_runtime
        else:
            distribution = runtime(args.runtime_dir, server=not client)
            executable, deps = distribution / "bin/horizon-client", distribution / "deps"
        (home / "horizon-mods").mkdir(parents=True, exist_ok=True)
        shutil.copyfile(archive, home / "horizon-mods/lootr.hmod")
    (home / "horizon-mods.txt").write_text("mod.lootr:true\n")
    if client:
        (home / "options.txt").write_text("wasm.compile_timeout_secs:120\n")
    endpoint = home / "control.json"
    endpoint.unlink(missing_ok=True)
    # Keep every runtime write in this new disposable profile.
    env = os.environ | {
        "HORIZON_HOME": str(home), "XDG_CONFIG_HOME": str(home / "xdg-config"),
        "XDG_DATA_HOME": str(home / "xdg-data"), "HORIZON_NO_AUDIO": "1",
    }
    env.pop("LOOTR_FIXTURE_GESTURE", None)
    if windows_runtime:
        env.update({
            "APPDATA": str(home / "appdata"), "LOCALAPPDATA": str(home / "localappdata"),
            "PATH": os.pathsep.join((str(deps), env["PATH"])),
        })
    else:
        env["LD_LIBRARY_PATH"] = f"{deps}:{args.rust_lib}"
    command = [executable, "--resources", args.resources,
               "--control-socket", endpoint]
    if client:
        if name in getattr(args, "offscreen_players", ()):
            command += ["--offscreen", "--no-pause", "--width", "640", "--height", "480"]
        else:
            command += ["--headless"]
        command += ["--game-dir", home, "--home", home,
                    "--server", f"127.0.0.1:{port}", "--name", name]
        env["HORIZON_TICK_SCRIPT"] = str(home / "input.json")
        if getattr(args, "claim_gestures", False) and archive == args.candidate and name == PLAYERS[0]:
            env["LOOTR_FIXTURE_GESTURE"] = str(home / "gesture.request")
    else:
        command += ["--dedicated", "--nogui"]
    path = home / f"{label}.log"
    with path.open("w") as log:
        proc = subprocess.Popen(command, cwd=home, env=env, stdin=subprocess.DEVNULL,
                                stdout=log, stderr=subprocess.STDOUT)
        ctl = None
        try:
            def ready():
                require(proc.poll() is None, f"{label} exited {proc.returncode}. See {path}")
                return Control(endpoint) if endpoint.is_file() else None

            ctl = wait(ready, f"{label} control endpoint. See {path}", 210)
            if not client:
                wait(lambda: "Done (" in path.read_text(errors="replace"), f"{label} startup. See {path}", 210)
            yield ctl
        finally:
            if proc.poll() is None:
                if ctl is not None:
                    try:
                        ctl.ask("disconnect" if client else "console stop")
                    except (OSError, RuntimeError, ValueError):
                        pass
                if client or ctl is None:
                    proc.terminate()
                try:
                    proc.wait(timeout=24)
                except subprocess.TimeoutExpired:
                    proc.kill()
                    proc.wait()
                    if not client:
                        raise RuntimeError(f"Server did not stop cleanly. See {path}")
            if ctl is not None:
                ctl.close()


def script_step(pair, steps, ticks):
    _, home = pair
    script = home / "input.json"
    receipt = str(time.monotonic_ns())
    script.write_text(json.dumps({"name": receipt, "ticks": ticks, "steps": steps}))
    script.with_suffix(".go").touch()
    wait(lambda: script.with_suffix(".done").read_text().strip() == receipt, f"client input in {home}")


def open_claim(server, players, name, *, side_by_side=False, site=SITE, private=True,
               blocks=("minecraft:barrel", "lootr:lootr_barrel")):
    other = next(p for p in PLAYERS if p != name)
    # For the occupancy check, place the second viewer on the east side so
    # the original viewer stays within reach without blocking the click.
    x, y, z = map(int, site.split())
    px, pz = (x + 2.4, z + 0.5) if side_by_side and name == PLAYERS[1] else (x + 0.5, z + 1.6)
    console(server, f"tp {name} {px} {y} {pz} 180 40")
    if not side_by_side:
        console(server, f"tp {other} 11.5 100 4.5")
    client, _ = players[name]

    def arrived():
        value = client.ask("state")
        pos = (value.get("player") or {}).get("position") or (0, 0, 0)
        return (value.get("screen") == "playing" and value.get("gamemode") == "survival"
                and abs(pos[0] - px) < .4 and abs(pos[2] - pz) < .4)

    wait(arrived, f"{name} near test container")
    wait(lambda: client.request(f"block {site}").get("block") in blocks,
         f"{name} received the container at {site}")

    def open_menu():
        if client.ask("state").get("screen") == "container":
            return True
        result = client.request(f"interact {site}")
        if result.get("screen") == "container":
            return True
        # Server and client may not both have processed the latest teleport yet.
        time.sleep(0.6)
        return False

    wait(open_menu, f"{name} sees its private menu")
    if private:
        require(claim(server, name, site) is not None, f"{name} did not receive a private menu")


def withdraw(pair):
    script_step(pair, {i + 2: [f"click-slot {300 + i} shift"] for i in range(27)}, 40)


def claim_key(name):
    identity = bytearray(hashlib.md5(f"OfflinePlayer:{name}".encode(), usedforsecurity=False).digest())
    identity[6] = identity[6] & 15 | 48
    identity[8] = identity[8] & 63 | 128
    return f"lootr_player_{identity.hex()}"


def claim(server, name, site=SITE):
    line = console(server, f"data get block {site} {claim_key(name)}")
    return line.split("block data: ", 1)[1] if "block data: " in line else None


def setup(server):
    require("lootr_qa" in console(server, "datapack list enabled"), "Loot table datapack not loaded")
    for i, player in enumerate(PLAYERS):
        console(server, f"gamemode creative {player}")
        console(server, f"tp {player} {4.5 + i} 105 2.5")
    time.sleep(1)
    console(server, "fill -4 99 -5 14 99 8 minecraft:stone")
    console(server, "fill -4 100 -5 14 105 8 minecraft:air")
    for i, player in enumerate(PLAYERS):
        console(server, f"tp {player} {4.5 + i} 100 2.5")
        console(server, f"gamemode survival {player}")
    result = console(server, f'setblock {SITE} minecraft:barrel[facing=east]'
                             f'{{LootTable:"lootr_qa:chests/sample",LootTableSeed:{SEED}L}}')
    require("Changed" in result, result)
    console(server, f"setblock {VANILLA} minecraft:barrel[facing=east]")
    result = console(server, f"item replace block {VANILLA} container.0 with {CONTROL_LOOT}")
    require("Replaced" in result, result)


def check_state(server, second_spent):
    a, b = PLAYERS
    require(claim(server, a) == "{}", "First claim should be exhausted")
    claim_b = claim(server, b)
    require(claim_b == "{}" if second_spent else
            claim_b is not None and claim_b.count(LOOT) == 1 and "count: 1" in claim_b,
            f"Second claim was not isolated: {claim_b}")
    for name in PLAYERS:
        inventory = console(server, f"data get entity {name} Inventory")
        got_loot = name == a or second_spent
        require((inventory.count(LOOT) == 1 and "count: 1" in inventory and CONTROL_LOOT not in inventory)
                if got_loot else inventory.endswith("[]"), f"Wrong inventory for {name}: {inventory}")
    require(console(server, f"data get block {SITE} lootr_table_seed").endswith(f"{SEED}L"), "Seed changed")
    require("Test passed" in console(server, f"execute if block {SITE} lootr:lootr_barrel"), "Barrel not converted")
    require("Test passed" in console(server, f"execute if block {VANILLA} minecraft:barrel"), "Vanilla barrel converted")
    ordinary = console(server, f"data get block {VANILLA} Items")
    require(ordinary.count(CONTROL_LOOT) == 1 and "count: 1" in ordinary, f"Vanilla inventory changed: {ordinary}")
    require("Test failed" in console(server, f"execute positioned {SITE} if entity @e[type=minecraft:item,distance=..15]"),
            "Unexpected dropped items")


def captured_container_sounds(args, root, label, site, *, near=PLAYERS, family="barrel"):
    # Sound coordinates are fixed-point eighths of blocks, at the holder center.
    point = tuple(8 * int(axis) + 4 for axis in site.split())
    if site == VANILLA:
        # The pinned vanilla east-facing barrel plays at its front face.
        point = (point[0] + 4, point[1], point[2])
    return {
        name: container_receipts(root / name / f"{label}-packets.jsonl", args.sound_ids,
                                 point if name in near else None, family)
        for name in PLAYERS
    }


def verify_sound_step(args, root, label, site, action, edge=None, *, near=PLAYERS, family="barrel"):
    def receipts():
        return captured_container_sounds(args, root, label, site, near=near, family=family)

    before = receipts()
    action()
    wanted = {
        name: count + Counter({(edge, BLOCK_CATEGORY): 1}) if edge and name in near else count
        for name, count in before.items()
    }
    if edge:
        wait(lambda: receipts() == wanted, f"one {family} {edge} on each nearby client at {site}", 6)
    time.sleep(0.5)
    actual = receipts()
    require(actual == wanted, f"Unexpected {edge or 'silent step'} sounds at {site}: {actual}, expected {wanted}")


def close_claim(players, name):
    client = players[name][0]
    client.ask("close")
    wait(lambda: client.ask("state")["screen"] == "playing", f"{name} closes their menu")


def exercise_barrel_sounds(args, root, label, server, players):
    a, b = PLAYERS

    def close(name):
        close_claim(players, name)

    def step(site, action, edge=None, *, near=PLAYERS):
        verify_sound_step(args, root, label, site, action, edge, near=near)

    step(SITE, lambda: open_claim(server, players, a), "open")
    step(SITE, lambda: open_claim(server, players, b, side_by_side=True))
    require(players[a][0].ask("state")["screen"] == "container", "The first private viewer was displaced")
    step(SITE, lambda: close(a))
    step(SITE, lambda: close(b), "close")

    # The block sound must stay at its source, not be moved toward a remote
    # observer. Compare the distant client's barrel receipts at every position.
    console(server, "fill 29 99 3 32 99 6 minecraft:stone")
    console(server, f"tp {b} 30.5 100 4.5")
    wait(lambda: abs((players[b][0].ask("state").get("player") or {}).get("position", [0])[0]
                     - 30.5) < 0.5, "second client outside barrel sound range")
    step(SITE, lambda: open_claim(server, players, a, side_by_side=True), "open", near=(a,))
    step(SITE, lambda: close(a), "close", near=(a,))

    step(VANILLA, lambda: open_claim(server, players, a, site=VANILLA, private=False), "open")
    step(VANILLA, lambda: close(a), "close")

    replacement = "12 100 0"
    command = f'setblock {replacement} minecraft:barrel[facing=east]' + (
        '{LootTable:"lootr_qa:chests/sample",LootTableSeed:-554L}'
    )
    require("Changed" in console(server, command), "Could not place the disposable replacement control")
    step(replacement, lambda: open_claim(server, players, a, site=replacement), "open")
    step(replacement, lambda: console(server, f"setblock {replacement} minecraft:stone"))
    step(replacement, lambda: close(a))
    require("Test passed" in console(server, f"execute if block {replacement} minecraft:stone"),
            "The replacement did not remain stone")
    print("Both clients received the expected barrel edges, distance silence, vanilla cues, and no stale replacement close", flush=True)


def check_extra_sound_claims(server):
    for site, _, _, converted, _, seed in SOUND_HOLDERS:
        require("Test passed" in console(server, f"execute if block {site} {converted}"),
                f"Sound fixture holder changed at {site}")
        require(console(server, f"data get block {site} lootr_table_seed").endswith(f"{seed}L"),
                f"Sound fixture seed changed at {site}")
        for name in PLAYERS:
            personal = claim(server, name, site)
            require(personal and personal.count(LOOT) == 1 and "count: 1" in personal,
                    f"Unexpected saved {name} claim at {site}: {personal}")


def setup_extra_sound_claims(server, players):
    for site, vanilla, props, converted, _, seed in SOUND_HOLDERS:
        result = console(server, f'setblock {site} {vanilla}[{props}]'
                                 f'{{LootTable:"lootr_qa:chests/sample",LootTableSeed:{seed}L}}')
        require("Changed" in result, result)
        for name in PLAYERS:
            open_claim(server, players, name, site=site, blocks=(vanilla, converted))
            close_claim(players, name)
    check_extra_sound_claims(server)


def exercise_extra_container_sounds(args, root, label, server, players):
    a, b = PLAYERS
    for site, _, _, converted, family, _ in SOUND_HOLDERS:
        # Stale occupancy must not replay across the save and process restart.
        require(not any(captured_container_sounds(args, root, label, site, family=family).values()),
                f"Unexpected {family} sound on login at {site}")
        def step(action, edge=None):
            verify_sound_step(args, root, label, site, action, edge, family=family)

        step(lambda: open_claim(server, players, a, site=site, blocks=(converted,)), "open")
        step(lambda: open_claim(server, players, b, site=site, side_by_side=True, blocks=(converted,)))
        require(all(players[name][0].ask("state")["screen"] == "container" for name in PLAYERS),
                f"Viewers did not overlap at {site}")
        step(lambda: close_claim(players, a))
        step(lambda: close_claim(players, b), "close")
        print(f"Both clients received exactly one {family} open and close at {site} ({converted})", flush=True)
    check_extra_sound_claims(server)


# The center is in chunk (-1, 0). The outer chest is two chunks east.
RADIUS_CENTER = "-1 100 0"
RADIUS_CHESTS = (("-2 100 0", -1002), ("-18 100 -1", -1018), ("18 100 0", -123418))
# An independently ticketed chest at the far-away radius-two square's corner.
SPARSE_CENTER = "1056 100 1056"
SPARSE_CHEST = ("1024 100 1024", -10241024)
LOOTED_SITES = tuple(f"{x} 100 -3" for x in range(-3, 7))



def block_is(server, pos, block):
    return "Test passed" in console(server, f"execute if block {pos} {block}")


def radius_state(server, sites):
    for pos, seed in sites:
        require(block_is(server, pos, "lootr:lootr_chest"), f"Unconverted radius fixture at {pos}")
        report = console(server, f"data get block {pos} lootr_table_seed")
        require(report.endswith(f"{seed}L"), f"Radius scan changed the saved seed at {pos}: {report}")
        report = console(server, f"data get block {pos}")
        require("lootr_player_" not in report, f"Radius scan created a claim at {pos}")
        report = console(server, f"execute positioned {pos} if entity @e[type=minecraft:item,distance=..4]")
        require("Test failed" in report, f"Radius scan left a dropped item at {pos}")


def loaded_overworld(server):
    return next(row["chunks"] for row in server.ask("server-status")["levels"]
                if row["dimension"] == "minecraft:overworld")


def exercise_sparse_radius(server):
    pos, seed = SPARSE_CHEST
    x, _, z = pos.split()
    console(server, f"forceload add {x} {z}")
    wait(lambda: "Test passed" in console(server, f"execute if loaded {pos}"),
         "independently loaded sparse fixture")
    result = console(server, f'setblock {pos} minecraft:chest'
                             f'{{LootTable:"lootr_qa:chests/sample",LootTableSeed:{seed}L}}')
    require("Changed" in result, result)

    # Wait for the preceding vanilla ticket to settle before measuring the command.
    samples = []
    def settled():
        samples.append(loaded_overworld(server))
        return len(samples) >= 5 and len(set(samples[-5:])) == 1

    wait(settled, "stable Overworld resident chunk count")
    before = samples[-1]
    result = console(server, f"lootr force-radius {SPARSE_CENTER} 2")
    match = re.search(r"Queued (\d+) new Lootr rechecks .*\((\d+) loaded in range\)", result)
    require(match is not None and 0 < int(match[1]) == int(match[2]) < 25,
            f"Sparse scan did not select only already-resident chunks: {result}")
    wait(lambda: block_is(server, pos, "lootr:lootr_chest"), "sparse corner conversion")
    radius_state(server, (SPARSE_CHEST,))
    require(loaded_overworld(server) == before, "Radius scan changed the resident chunk count")
    print(f"Sparse radius converted the corner holder, queued {match[1]}/25, and loaded no chunks",
          flush=True)


def exercise_radius(server, players):
    for pos, seed in RADIUS_CHESTS:
        x, _, z = pos.split()
        console(server, f"forceload add {x} {z}")
        wait(lambda: "Test passed" in console(server, f"execute if loaded {pos}"), f"fixture chunk {pos}")
        result = console(server, f'setblock {pos} minecraft:chest'
                                 f'{{LootTable:"lootr_qa:chests/sample",LootTableSeed:{seed}L}}')
        require("Changed" in result, result)
    guest = players[PLAYERS[1]][0]
    guest.ask(f"command lootr force-radius {RADIUS_CENTER} 2")
    wait(lambda: "unknown" in json.dumps(guest.ask("messages 20")).casefold(),
         "non-operator command refusal")
    for invalid in (0, 3):
        result = console(server, f"lootr force-radius {RADIUS_CENTER} {invalid}")
        require("requires a radius of 1 or 2" in result, result)
    result = console(server, "lootr force-radius 1000000 100 1000000 2")
    require("No chunks in the radius are loaded" in result, result)
    require(all(block_is(server, pos, "minecraft:chest") for pos, _ in RADIUS_CHESTS),
            "A refused radius command converted a chest")
    inner, outer = RADIUS_CHESTS[:2], RADIUS_CHESTS[2:]
    result = console(server, f"lootr force-radius {RADIUS_CENTER} 1")
    require("loaded in range" in result and "Queued" in result, result)
    wait(lambda: all(block_is(server, pos, "lootr:lootr_chest") for pos, _ in inner),
         "radius-one inner and diagonal conversion")
    radius_state(server, inner)
    require(block_is(server, outer[0][0], "minecraft:chest"), "Radius one reached the outer chest")
    result = console(server, f"lootr force-radius {RADIUS_CENTER} 2")
    require("loaded in range" in result and "Queued" in result, result)
    wait(lambda: block_is(server, outer[0][0], "lootr:lootr_chest"), "radius-two outer conversion")
    radius_state(server, RADIUS_CHESTS)
    print("Radius one and two selected the expected loaded holders without rolling loot", flush=True)


def score(server, holder, objective):
    result = console(server, f"scoreboard players get {holder} {objective}")
    match = re.search(r" has (-?\d+) ", result)
    return int(match[1]) if match else 0


def advancement(server, player, name):
    result = console(server, f"execute as {player} if entity @s[advancements={{lootr:{name}=true}}]")
    return "Test passed" in result


def exercise_looted_advancements(server, players):
    a, b = PLAYERS
    console(server, "scoreboard objectives add lootr_qa_looted minecraft.custom:lootr.looted")
    initial_a = score(server, a, "lootr_qa_looted")
    initial_b = score(server, b, "lootr_qa_looted")
    require(initial_a in (0, 1) and initial_b in (0, 1),
            f"Unexpected initial Lootr counts: {initial_a}, {initial_b}")
    created = 10 - initial_a
    for index, site in enumerate(LOOTED_SITES[:created]):
        result = console(server, f'setblock {site} minecraft:barrel[facing=east]'
                                 f'{{LootTable:"lootr_qa:chests/sample",LootTableSeed:{7000 + index}L}}')
        require("Changed" in result, result)
        open_claim(server, players, a, site=site)
        players[a][0].ask("close")
        claim_a = claim(server, a, site)
        require(claim_a is not None and claim_a.count(LOOT) == 1 and "count: 1" in claim_a,
                f"Milestone claim was not retained at {site}: {claim_a}")
        require(claim(server, b, site) is None, f"Milestone open created {b}'s claim at {site}")
    require(score(server, a, "lootr_qa_looted") == 10, "The first owner did not reach 10 claims")
    require(score(server, b, "lootr_qa_looted") == initial_b, "Another player's score changed")
    require(advancement(server, a, "10loot"), "The 10-container advancement was not awarded")
    require(not advancement(server, b, "10loot"), "The 10-container advancement leaked to another player")
    require("Test failed" in console(server, f"execute positioned {LOOTED_SITES[0]} "
                                             "if entity @e[type=minecraft:item,distance=..15]"),
            "Milestone opens dropped an item")
    print(f"{a} reached 10 first claims while {b} stayed at {initial_b}", flush=True)


def check_looted_advancements_after_restart(server, players):
    a, b = PLAYERS
    require(score(server, a, "lootr_qa_looted") == 10, "Lootr score did not survive restart")
    require(advancement(server, a, "10loot"), "Lootr milestone did not survive restart")
    before_b = score(server, b, "lootr_qa_looted")
    require(before_b in (0, 1) and not advancement(server, b, "10loot"),
            "Another player gained the saved milestone")
    site = LOOTED_SITES[0]
    open_claim(server, players, a, site=site)
    withdraw(players[a])
    players[a][0].ask("close")
    require(claim(server, a, site) == "{}", "The selected milestone claim was not exhausted")
    open_claim(server, players, a, site=site)
    withdraw(players[a])
    players[a][0].ask("close")
    require(score(server, a, "lootr_qa_looted") == 10,
            "Reopening an existing claim incremented the Lootr score")
    console(server, "scoreboard objectives add lootr_qa_result dummy")
    console(server, f"execute store result score #items lootr_qa_result run clear {a} {LOOT} 0")
    require(score(server, "#items", "lootr_qa_result") == 2,
            "The milestone claim duplicated or lost the withdrawn emerald")
    require("Test failed" in console(server, f"execute positioned {site} "
                                             "if entity @e[type=minecraft:item,distance=..15]"),
            "Milestone restart left a dropped item")
    print("The 10-claim milestone, score and one exact payout survived restart without duplication",
          flush=True)


def client_message(client, snippet):
    return snippet.casefold() in json.dumps(client.ask("messages 30")).casefold()


def snapshot_command(owner):
    identity = claim_key(owner).removeprefix("lootr_player_")
    return f"lootr view-claim {SITE} {identity}"


def exercise_claim_view(server, players, *, claim_gestures=False):
    a, b = PLAYERS
    inspector, owner = players[a][0], players[b][0]
    original_a, original_b = claim(server, a), claim(server, b)
    require(original_a == "{}" and original_b and LOOT in original_b,
            "Expected distinct spent and stocked claims")
    command = snapshot_command(b)
    require("require an in-game operator" in console(server, command),
            "Console was not refused")
    owner.ask(f"command {snapshot_command(a)}")
    wait(lambda: client_message(owner, "unknown"), "non-operator claim view refusal")
    require(owner.ask("state")["screen"] == "playing", "Non-operator got a menu")
    console(server, f"op {a}")
    console(server, f"tp {a} 14.5 100 4.5")
    inspector.ask(f"command {command}")
    wait(lambda: client_message(inspector, "Approach the converted Lootr container"),
         "out-of-reach operator refusal")
    require(inspector.ask("state")["screen"] == "playing", "Distant operator got a menu")
    open_claim(server, players, b)
    console(server, f"tp {a} 6.4 100 .5")
    time.sleep(0.4)

    def snapshot(audit):
        inspector.ask(f"command {command}")
        wait(lambda: inspector.ask("state")["screen"] == "container", audit)
        menu = inspector.ask("menu")
        stocked = [entry for entry in menu["slots"] if 300 <= entry["slot"] < 327]
        require(len(stocked) == 1 and stocked[0]["stack"]["item"] == LOOT
                and stocked[0]["stack"]["count"] == 1 and menu.get("carried") is None,
                f"Incorrect snapshot contents: {stocked}")
        return stocked[0]["slot"]

    slot = snapshot("in-reach operator reads B's saved claim")
    for suffix in ("", " right", " shift"):
        script_step(players[a], {2: [f"click-slot {slot}{suffix}"]}, 10)
        menu = inspector.ask("menu")
        require(menu.get("carried") is None and any(
            row["slot"] == slot and row["stack"]["item"] == LOOT and row["stack"]["count"] == 1
            for row in menu["slots"]
        ), f"Read-only click changed the cursor or snapshot: {suffix}")
        require(claim(server, a) == original_a and claim(server, b) == original_b,
                "Read-only click changed a saved claim")
        check_state(server, second_spent=False)

    if claim_gestures:
        def gesture(mode, slot):
            request = players[a][1] / "gesture.request"
            result = request.with_suffix(".result")
            result.unlink(missing_ok=True)
            pending = request.with_suffix(".pending")
            pending.write_text(f"{mode} {slot - 300}\n", encoding="ascii")
            pending.rename(request)
            wait(result.is_file, f"native client submitted {mode}")
            require(result.read_text() == "sent", f"Native client refused {mode}")
            script_step(players[a], {}, 10)
            menu = inspector.ask("menu")
            require(menu.get("carried") is None and any(
                row["slot"] == slot and row["stack"]["item"] == LOOT and row["stack"]["count"] == 1
                for row in menu["slots"]
            ), f"{mode} changed the cursor or snapshot")
            require(claim(server, a) == original_a and claim(server, b) == original_b,
                    f"{mode} changed a saved claim")
            check_state(server, second_spent=False)

        for mode in ("swap-hotbar", "swap-offhand", "throw-one", "throw-stack", "drag", "pickup-all"):
            gesture(mode, slot)
        inspector.ask("close")
        console(server, f"gamemode creative {a}")
        wait(lambda: inspector.ask("state")["gamemode"] == "creative", "inspector creative mode")
        gesture("clone", snapshot("creative inspector reopens snapshot"))
        console(server, f"gamemode survival {a}")
        wait(lambda: inspector.ask("state")["gamemode"] == "survival", "inspector survival mode")
        print("Native snapshot swap, throw, drag, pickup-all and creative clone passed", flush=True)

    # A normal player movement/teleport must invalidate an already open snapshot,
    # even with the same operation permission and unchanged saved claim.
    console(server, f"tp {a} 14.5 100 4.5")
    wait(lambda: inspector.ask("state")["screen"] == "playing", "leaving reach closes inspector snapshot")
    require(owner.ask("state")["screen"] == "container", "Leaving reach closed the owner's menu")
    require(claim(server, a) == original_a and claim(server, b) == original_b,
            "Leaving reach changed a saved claim")
    console(server, f"tp {a} 6.4 100 .5")
    snapshot("returning to reach allows a new read-only snapshot")

    console(server, f"deop {a}")
    wait(lambda: inspector.ask("state")["screen"] == "playing", "revocation closes inspector snapshot")
    require(owner.ask("state")["screen"] == "container", "Revocation closed the owner's menu")
    inspector.ask(f"command {command}")
    wait(lambda: client_message(inspector, "unknown"), "former operator cannot reopen snapshot")
    require(inspector.ask("state")["screen"] == "playing", "Former operator reopened the snapshot")
    require(claim(server, b) == original_b, "Denied reopen changed the owner's saved claim")
    console(server, f"op {a}")
    snapshot("re-authorized operator reopens B's saved claim")
    withdraw(players[b])
    wait(lambda: inspector.ask("state")["screen"] == "playing", "owner withdrawal invalidates snapshot")
    require(owner.ask("state")["screen"] == "container", "Owner withdrawal closed their own menu")
    owner.ask("close")
    check_state(server, second_spent=True)
    print("Claim snapshot opt-in, permission, reach, read-only clicks and invalidation passed", flush=True)


def barrel_state(server, players, opened, *, site=SITE, block_id="lootr:lootr_barrel"):
    state = f"facing=east,open={str(opened).lower()}"
    wait(lambda: "Test passed" in console(server, f"execute if block {site} {block_id}[{state}]"),
         f"server {block_id} at {site}: {state}")
    for name, (client, _) in players.items():
        def visible():
            block = client.request(f"block {site}")
            return block.get("block") == block_id and state in block.get("state", "")
        wait(visible, f"{name} sees {block_id} at {site}: {state}")


def exercise_barrel_viewers(server, players):
    a, b = PLAYERS
    barrel_state(server, players, False)
    token = console(server, f"data get block {SITE} lootr_look_token")
    require("block data:" in token, "No opaque appearance token on the migrated barrel")
    open_claim(server, players, a)
    barrel_state(server, players, True)
    open_claim(server, players, b, side_by_side=True)
    require(all(players[name][0].ask("state").get("screen") == "container" for name in PLAYERS),
            "The two players did not have overlapping private menus")
    players[a][0].ask("close")
    wait(lambda: players[a][0].ask("state").get("screen") == "playing", "first viewer leaves")
    barrel_state(server, players, True)
    check_state(server, second_spent=False)

    # Exercise ordinary storage while the second viewer still holds a private
    # window. Neither menu may reset the other barrel's public state.
    def ordinary_state(opened):
        barrel_state(server, players, opened, site=VANILLA, block_id="minecraft:barrel")

    ordinary_state(False)
    open_claim(server, players, a, side_by_side=True, site=VANILLA, private=False)
    ordinary_state(True)
    barrel_state(server, players, True)
    require(players[b][0].ask("state").get("screen") == "container",
            "Opening the ordinary barrel closed the private viewer's menu")
    players[a][0].ask("close")
    ordinary_state(False)
    barrel_state(server, players, True)
    check_state(server, second_spent=False)

    withdraw(players[b])
    check_state(server, second_spent=True)
    players[b][0].ask("disconnect")
    barrel_state(server, {a: players[a]}, False)
    require(console(server, f"data get block {SITE} lootr_look_token") == token,
            "A public occupancy change replaced the holder's opaque appearance token")
    print("Private and vanilla barrel occupancy stayed independent through first close and last disconnect", flush=True)


@contextmanager
def phase(args, root, port, label, archive, *, capture=False, player_names=PLAYERS):
    with ExitStack() as stack:
        server = stack.enter_context(launch(args, root / "server", label, archive))
        builds = getattr(args, "native_builds", {}).get(archive)
        installed = builds["server"][2] if builds else version(archive)
        # The control socket can briefly still be routed to the client
        # startup dispatcher after the dedicated server logs "Done".
        inventory = wait(lambda: (reply if "mods" in (reply := server.request("server-mods")) else None),
                         f"{label} dedicated server mod inventory")
        require({"id": "lootr", "version": installed} in inventory["mods"],
                f"{archive.name} failed to load")
        players = {}
        for name in player_names:
            home = root / name
            client_port = port
            if capture:
                home.mkdir(parents=True, exist_ok=True)
                with socket.socket() as sock:
                    sock.bind(("127.0.0.1", 0))
                    client_port = sock.getsockname()[1]
                stop = args.start_capture(client_port, f"127.0.0.1:{port}", home / f"{label}-packets.jsonl")
                stack.callback(stop.set)
            ctl = stack.enter_context(launch(args, home, label, archive, port=client_port, name=name))
            def joined():
                state = ctl.ask("state")
                return state.get("screen") == "playing" and state.get("player")

            wait(joined, f"{name} joins {label}", 150)
            players[name] = ctl, home
        print(label, "installed and two players joined", flush=True)
        yield server, players
        console(server, "save-all flush")


def initialize_world(root):
    server_home = root / "server"
    shutil.copytree(ROOT / "tests/fixtures/custom-loot-pack", server_home / "Fixture/datapacks/lootr_qa")
    (server_home / "eula.txt").write_text("eula=true\n")
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    (server_home / "server.properties").write_text(
        f"server-ip=127.0.0.1\nserver-port={port}\nonline-mode=false\nwhite-list=false\n"
        "view-distance=2\nsimulation-distance=2\nspawn-protection=0\npause-when-empty-seconds=-1\n"
        "level-name=Fixture\nlevel-seed=42\nspawn-monsters=false\nwasm.compile_timeout_secs=120\n"
    )
    (server_home / "config").mkdir()
    return port


def scenario(args, root, old=None):
    port = initialize_world(root)
    server_home = root / "server"
    config = server_home / "config/lootr-server.conf"
    if not old:
        config.write_text("convert_on_chunk_load=false\n")
    a, b = PLAYERS
    capture = bool(getattr(args, "sound_probe", None))
    with phase(args, root, port, "baseline" if old else "fresh", old or args.candidate) as (server, players):
        setup(server)
        open_claim(server, players, a)
        require(claim(server, b) is None, "First open created a claim for the other player")
        withdraw(players[a])
        players[a][0].ask("close")
        open_claim(server, players, b)
        players[b][0].ask("close")
        if capture:
            setup_extra_sound_claims(server, players)
        check_state(server, second_spent=False)
        if args.claim_view and not old:
            console(server, f"op {a}")
            players[a][0].ask(f"command {snapshot_command(b)}")
            wait(lambda: client_message(players[a][0], "claim views are disabled"), "default opt-out")
            require(players[a][0].ask("state")["screen"] == "playing",
                    "Default settings opened a private snapshot")
            console(server, f"deop {a}")
    if old:
        # v0.4.4 treats this newer setting as invalid and disables conversion.
        config.write_text("convert_on_chunk_load=false\n")
    if args.claim_view:
        config.write_text("convert_on_chunk_load=false\nallow_claim_views=true\n")
    label = "upgrade" if old else "first-restart"
    with phase(args, root, port, label, args.candidate, capture=capture) as (server, players):
        check_state(server, second_spent=False)
        if capture:
            require(not any(captured_container_sounds(args, root, label, SITE).values()),
                    "Saved occupancy produced a sound on login")
            exercise_barrel_sounds(args, root, label, server, players)
            exercise_extra_container_sounds(args, root, label, server, players)
            check_state(server, second_spent=False)
        if args.radius:
            exercise_radius(server, players)
            exercise_sparse_radius(server)
            check_state(server, second_spent=False)
        if args.claim_view:
            exercise_claim_view(server, players, claim_gestures=getattr(args, "claim_gestures", False))
        elif args.barrel_viewers:
            exercise_barrel_viewers(server, players)
        else:
            for name in PLAYERS:
                open_claim(server, players, name)
                withdraw(players[name])
                players[name][0].ask("close")
            check_state(server, second_spent=True)
        if args.looted_advancements:
            exercise_looted_advancements(server, players)
    if args.radius:
        config.write_text("convert_on_chunk_load=false\ndisable_conversion=true\n"
                          + ("allow_claim_views=true\n" if args.claim_view else ""))
    with phase(args, root, port, "final-restart", args.candidate, capture=capture) as (server, players):
        if capture:
            require(not any(captured_container_sounds(args, root, "final-restart", SITE).values()),
                    "Saved occupancy produced a sound on restart")
            for site, _, _, _, family, _ in SOUND_HOLDERS:
                require(not any(captured_container_sounds(args, root, "final-restart", site, family=family).values()),
                        f"Saved {family} occupancy produced a sound on restart at {site}")
            check_extra_sound_claims(server)
        if args.radius:
            wait(lambda: "Test passed" in console(server, f"execute if loaded {SPARSE_CHEST[0]}"),
                 "sparse corner ticket after restart")
            radius_state(server, (*RADIUS_CHESTS, SPARSE_CHEST))
            result = console(server, f"lootr force-radius {RADIUS_CENTER} 2")
            require("conversion is disabled" in result, result)
        if args.barrel_viewers:
            barrel_state(server, players, False)
        for name in PLAYERS:
            open_claim(server, players, name)
            withdraw(players[name])
            players[name][0].ask("close")
        check_state(server, second_spent=True)
        if args.looted_advancements:
            check_looted_advancements_after_restart(server, players)
    print("PASS", "save upgrade" if old else "fresh world", "and process restart", flush=True)


def prepare_package_inputs(args, root):
    archives = {"candidate": args.candidate}
    if args.baseline:
        archives["baseline"] = args.baseline
    args.native_builds = {}
    inputs = {}
    if args.native_sdk_dir:
        from linux_native_fixture import Builder
        builder = Builder(args.native_sdk_dir, root / "sdk")
    for label, archive in archives.items():
        if args.native_sdk_dir:
            builds = builder.install(archive, root / "installed" / label,
                                     claim_gestures=getattr(args, "claim_gestures", False) and label == "candidate")
            args.native_builds[archive] = builds
            release = builds["server"][2]
        else:
            release = version(archive)
        inputs[label] = {"version": release, "sha256": digest(archive)}
    if args.baseline:
        require(inputs["baseline"]["version"] != inputs["candidate"]["version"], "Upgrade needs two distinct Lootr versions")
    return inputs


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--candidate", type=Path, required=True)
    parser.add_argument("--baseline", type=Path, help="Previous Lootr package for a separate stopped-save upgrade")
    loader = parser.add_mutually_exclusive_group(required=True)
    loader.add_argument("--runtime-dir", type=Path, help="Pinned client and server runtime directories for Wasm")
    loader.add_argument("--native-sdk-dir", type=Path, help="Directory with both pinned runtime and API SDK archives. Compiles trusted native source inputs.")
    parser.add_argument("--resources", type=Path, required=True, help="Prepared Minecraft 26.3 resources")
    parser.add_argument("--rust-lib", type=Path, required=True, help="Pinned Rust runtime directory from rustc --print target-libdir")
    parser.add_argument("--sound-probe", type=Path, help="Directory with the pinned Horizon sound capture inputs")
    parser.add_argument("--radius", action="store_true", help="Also exercise the force-radius operator command")
    parser.add_argument("--claim-view", action="store_true", help="Check the opt-in operator claim snapshot")
    parser.add_argument("--claim-gestures", action="store_true",
                        help="attach a native test-only client for advanced snapshot gestures")
    parser.add_argument("--barrel-viewers", action="store_true", help="Check public barrel occupancy with two private viewers")
    parser.add_argument("--looted-advancements", action="store_true",
                        help="check first-claim statistics and the 10-container advancement")
    parser.add_argument("--only", choices=("fresh", "upgrade"), help="Run just one case")
    parser.add_argument("--output-dir", type=Path, default=Path(tempfile.gettempdir()),
                        help="Existing parent for a new disposable fixture directory")
    args = parser.parse_args()
    for key, path in vars(args).items():
        if isinstance(path, Path):
            setattr(args, key, path.resolve(strict=True))
    optional = sum(bool(value) for value in (args.barrel_viewers, args.claim_view,
                                              args.looted_advancements, args.sound_probe))
    if optional > 1:
        parser.error("check barrel viewers, claim views, sounds and milestones separately")
    if args.claim_gestures and (not args.claim_view or not args.native_sdk_dir):
        parser.error("--claim-gestures requires --claim-view and --native-sdk-dir")
    if args.only == "upgrade" and not args.baseline:
        parser.error("--only upgrade requires --baseline")
    configure_sound_probe(args)
    if args.runtime_dir:
        runtime(args.runtime_dir, server=True)
        runtime(args.runtime_dir, server=False)
    require((args.resources / "data").is_dir(), "Missing prepared resources")
    require(args.output_dir.is_dir(), "Output parent must be a directory")
    root = Path(tempfile.mkdtemp(prefix="lootr-linux-", dir=args.output_dir))
    print(f"Disposable output: {root}", flush=True)
    inputs = prepare_package_inputs(args, root)
    modes = [("fresh", None)]
    if args.baseline:
        modes.append(("upgrade", args.baseline))
    if args.only:
        modes = [(name, old) for name, old in modes if name == args.only]
    for name, old in modes:
        folder = root / name
        scenario(args, folder, old)
        # Retain the test world/logs, not hundreds of MB of regenerable runtime cache.
        for profile in ["server", *PLAYERS]:
            cache = folder / profile / ".horizon-cache"
            if cache.is_dir():
                shutil.rmtree(cache)
    result = {"host": REV, "packages": inputs, "passed": [name for name, _ in modes],
              "players": 2, "authentication": "offline-loopback",
              "package_type": "native" if args.native_sdk_dir else "wasm",
              "container_sound_receipts_checked": bool(args.sound_probe),
              "radius_checked": args.radius,
              "claim_view_checked": args.claim_view, "claim_gestures_checked": args.claim_gestures,
              "barrel_viewers_checked": args.barrel_viewers,
              "looted_advancements_checked": args.looted_advancements}
    (root / "result.json").write_text(json.dumps(result, indent=2) + "\n")
    print(root / "result.json", flush=True)


if __name__ == "__main__":
    main()
