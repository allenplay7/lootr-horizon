"""Exercise a Lootr package on the pinned Linux host and two headless clients."""
import argparse
from collections import Counter
from contextlib import ExitStack, contextmanager
import hashlib
import json
import os
from pathlib import Path
import runpy
import shutil
import socket
import subprocess
import tempfile
import time
import tomllib
from zipfile import ZipFile

from container_sound_receipts import BLOCK_CATEGORY, barrel_receipts, load_sound_ids
from sdk import REV, ROOT

PLAYERS = ("LootrA", "LootrB")
SITE = "4 100 0"
VANILLA = "8 100 0"
SEED = -1234567890123
LOOT = "minecraft:emerald"
CONTROL_LOOT = "minecraft:diamond"
TARGET = "x86_64-unknown-linux-gnu"


def require(condition, explanation):
    if not condition:
        raise RuntimeError(explanation)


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
    if native_builds := getattr(args, "native_builds", {}):
        executable, deps, _ = native_builds[archive]["client" if client else "server"]
        home.mkdir(parents=True, exist_ok=True)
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
        "LD_LIBRARY_PATH": f"{deps}:{args.rust_lib}",
    }
    command = [executable, "--resources", args.resources,
               "--control-socket", endpoint]
    if client:
        command += ["--headless", "--game-dir", home, "--home", home,
                    "--server", f"127.0.0.1:{port}", "--name", name]
        env["HORIZON_TICK_SCRIPT"] = str(home / "input.json")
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


def open_claim(server, players, name, *, site=SITE, side_by_side=False, private=True):
    other = next(p for p in PLAYERS if p != name)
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
    wait(lambda: client.request(f"block {site}").get("block") in
         {"minecraft:barrel", "lootr:lootr_barrel"}, f"{name} received the barrel")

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


def claim(server, name, site=SITE):
    identity = bytearray(hashlib.md5(f"OfflinePlayer:{name}".encode(), usedforsecurity=False).digest())
    identity[6] = identity[6] & 15 | 48
    identity[8] = identity[8] & 63 | 128
    line = console(server, f"data get block {site} lootr_player_{identity.hex()}")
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


def captured_barrel_sounds(args, root, label, site, *, near=PLAYERS):
    # Sound coordinates are fixed-point eighths of blocks, at the holder center.
    point = tuple(8 * int(axis) + 4 for axis in site.split())
    if site == VANILLA:
        # The pinned vanilla east-facing barrel plays at its front face.
        point = (point[0] + 4, point[1], point[2])
    return {
        name: barrel_receipts(root / name / f"{label}-packets.jsonl", args.sound_ids, point if name in near else None)
        for name in PLAYERS
    }


def verify_sound_step(args, root, label, site, action, edge=None, *, near=PLAYERS):
    before = captured_barrel_sounds(args, root, label, site, near=near)
    action()
    wanted = {
        name: count + Counter({(edge, BLOCK_CATEGORY): 1}) if edge and name in near else count
        for name, count in before.items()
    }
    if edge:
        wait(lambda: captured_barrel_sounds(args, root, label, site, near=near) == wanted,
             f"one {edge} sound on each nearby client at {site}", 6)
    time.sleep(0.5)
    actual = captured_barrel_sounds(args, root, label, site, near=near)
    require(actual == wanted, f"Unexpected {edge or 'silent step'} sounds at {site}: {actual}, expected {wanted}")


def exercise_barrel_sounds(args, root, label, server, players):
    a, b = PLAYERS

    def close(name):
        client = players[name][0]
        client.ask("close")
        wait(lambda: client.ask("state")["screen"] == "playing", f"{name} closes their menu")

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


@contextmanager
def phase(args, root, port, label, archive, *, capture=False):
    with ExitStack() as stack:
        server = stack.enter_context(launch(args, root / "server", label, archive))
        native_builds = getattr(args, "native_builds", {})
        installed = native_builds[archive]["server"][2] if native_builds else version(archive)
        require({"id": "lootr", "version": installed} in server.ask("server-mods")["mods"],
                f"{archive.name} failed to load")
        players = {}
        for name in PLAYERS:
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


def scenario(args, root, old=None):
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
    config = server_home / "config/lootr-server.conf"
    if not old:
        config.write_text("convert_on_chunk_load=false\n")
    a, b = PLAYERS
    with phase(args, root, port, "baseline" if old else "fresh", old or args.candidate) as (server, players):
        setup(server)
        open_claim(server, players, a)
        require(claim(server, b) is None, "First open created a claim for the other player")
        withdraw(players[a])
        players[a][0].ask("close")
        open_claim(server, players, b)
        players[b][0].ask("close")
        check_state(server, second_spent=False)
    if old:
        # v0.4.4 treats this newer setting as invalid and disables conversion.
        config.write_text("convert_on_chunk_load=false\n")
    label = "upgrade" if old else "first-restart"
    with phase(args, root, port, label, args.candidate, capture=bool(args.sound_probe)) as (server, players):
        check_state(server, second_spent=False)
        if args.sound_probe:
            require(not any(captured_barrel_sounds(args, root, label, SITE).values()),
                    "Saved occupancy produced a sound on login")
            exercise_barrel_sounds(args, root, label, server, players)
            check_state(server, second_spent=False)
        for name in PLAYERS:
            open_claim(server, players, name)
            withdraw(players[name])
            players[name][0].ask("close")
        check_state(server, second_spent=True)
    with phase(args, root, port, "final-restart", args.candidate, capture=bool(args.sound_probe)) as (server, players):
        if args.sound_probe:
            require(not any(captured_barrel_sounds(args, root, "final-restart", SITE).values()),
                    "Saved occupancy produced a sound on restart")
        for name in PLAYERS:
            open_claim(server, players, name)
            withdraw(players[name])
            players[name][0].ask("close")
        check_state(server, second_spent=True)
    print("PASS", "save upgrade" if old else "fresh world", "and process restart", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--candidate", type=Path, required=True)
    parser.add_argument("--baseline", type=Path, help="Previous Lootr package for a separate stopped-save upgrade")
    loader = parser.add_mutually_exclusive_group(required=True)
    loader.add_argument("--runtime-dir", type=Path, help="Pinned client and server runtime directories for Wasm")
    loader.add_argument("--native-sdk-dir", type=Path, help="Directory with both pinned runtime and API SDK archives. Compiles trusted native source inputs.")
    parser.add_argument("--resources", type=Path, required=True, help="Prepared Minecraft 26.3 resources")
    parser.add_argument("--rust-lib", type=Path, required=True, help="Pinned Rust runtime directory from rustc --print target-libdir")
    parser.add_argument("--sound-probe", type=Path, help="Pinned Horizon checkout supplying tools/net_capture.py")
    parser.add_argument("--only", choices=("fresh", "upgrade"), help="Run just one case")
    parser.add_argument("--output-dir", type=Path, default=Path(tempfile.gettempdir()),
                        help="Existing parent for a new disposable fixture directory")
    args = parser.parse_args()
    for key, path in vars(args).items():
        if isinstance(path, Path):
            setattr(args, key, path.resolve(strict=True))
    if args.only == "upgrade" and not args.baseline:
        parser.error("--only upgrade requires --baseline")
    if args.sound_probe:
        actual = subprocess.check_output(["git", "-C", args.sound_probe, "rev-parse", "HEAD"], text=True).strip()
        require(actual == REV, f"The sound probe needs Horizon {REV}")
        subprocess.run(["git", "-C", args.sound_probe, "diff", "--quiet", "HEAD", "--", "tools/net_capture.py",
                        "crates/horizon-protocol/src/ids.rs"], check=True)
        args.start_capture = runpy.run_path(str(args.sound_probe / "tools/net_capture.py"))["start_background"]
        args.sound_ids = load_sound_ids(args.resources)
    if args.runtime_dir:
        runtime(args.runtime_dir, server=True)
        runtime(args.runtime_dir, server=False)
    require((args.resources / "data").is_dir(), "Missing prepared resources")
    require(args.output_dir.is_dir(), "Output parent must be a directory")
    root = Path(tempfile.mkdtemp(prefix="lootr-linux-", dir=args.output_dir))
    print(f"Disposable output: {root}", flush=True)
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
            builds = builder.install(archive, root / "installed" / label)
            args.native_builds[archive] = builds
            release = builds["server"][2]
        else:
            release = version(archive)
        inputs[label] = {"version": release, "sha256": digest(archive)}
    if args.baseline:
        require(inputs["baseline"]["version"] != inputs["candidate"]["version"], "Upgrade needs two distinct Lootr versions")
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
              "barrel_sound_receipts_checked": bool(args.sound_probe)}
    (root / "result.json").write_text(json.dumps(result, indent=2) + "\n")
    print(root / "result.json", flush=True)


if __name__ == "__main__":
    main()
