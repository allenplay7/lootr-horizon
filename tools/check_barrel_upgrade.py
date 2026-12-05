"""Read-only checkpoints for an already-converted v0.4.3 barrel in a disposable LAN world."""

import argparse
import json
from pathlib import Path
import re
import subprocess

from check_trapped_multiplayer import Client, FixtureError, checked_block, remote_guests

WORLD = re.compile(r"lootr-qa-barrel-[a-z0-9-]+")
NAME = re.compile(r"[A-Za-z0-9_]{1,16}")
BARREL = (9, 150, 9)
CONTROL = (13, 150, 9)
SEED = "-1234567890123L"
EMERALD = "minecraft:emerald"
DIAMOND = "minecraft:diamond"
LOCAL = {"disconnected"}
SCREENS = {
    "released": ("playing", "playing"),
    "upgraded": ("playing", "playing"),
    "host-open": ("container", "playing"),
    "both-open": ("container", "container"),
    "guest-only": ("playing", "container"),
    "disconnected": ("playing", None),
    "restarted": ("playing", "playing"),
}
OPEN = {"host-open", "both-open", "guest-only"}


def expect(condition, message):
    if not condition:
        raise FixtureError(message)


def player_uuid(client, selector):
    result = client("command", f"data get entity {selector} UUID").get("chat")
    line = result[0] if isinstance(result, list) and len(result) == 1 else None
    pattern = r".* has the following entity data: \[I;\s*(-?\d+),\s*(-?\d+),\s*(-?\d+),\s*(-?\d+)\]\s*"
    match = re.fullmatch(pattern, line) if isinstance(line, str) else None
    expect(match is not None, f"No live UUID found for {selector}")
    return b"".join(int(word).to_bytes(4, "big", signed=True) for word in match.groups()).hex()


def nbt(client, pos, key):
    xyz = " ".join(map(str, pos))
    lines = client("command", f"data get block {xyz} {key}").get("chat")
    line = lines[0] if isinstance(lines, list) and len(lines) == 1 else None
    label = ", ".join(map(str, pos)) + " has the following block data: "
    match = re.fullmatch(re.escape(label) + r"(.+)", line) if isinstance(line, str) else None
    expect(match is not None, f"Missing {key} at {xyz}")
    return match[1]


def exact_stack(body, item):
    return (body.count("id:") == 1
            and re.search(rf'\bid:\s*"{re.escape(item)}"', body) is not None
            and re.search(r"\bcount:\s*1\b", body) is not None)


def observe(host, guest, world, guest_name, phase):
    expect(WORLD.fullmatch(world) and NAME.fullmatch(guest_name), "Use a named disposable barrel QA world")
    expect(phase in SCREENS, "Unknown checkpoint")
    expect((guest is None) == (phase in LOCAL), "This checkpoint has a different guest connection requirement")
    host_state = host("state")
    expect(host_state.get("world") == world, "The host is not in the named disposable world")
    expect(host_state.get("screen") == SCREENS[phase][0], "Wrong host screen for this checkpoint")
    lan = host("lan", "status")
    owner = lan.get("host")
    expect(isinstance(owner, str) and NAME.fullmatch(owner) and owner.casefold() != guest_name.casefold(),
           "The LAN must have distinct named fixture players")
    roster = remote_guests(lan, owner)
    expect([row["name"] for row in roster] == ([guest_name] if guest else []),
           "Unexpected guest roster")
    host_id = player_uuid(host, "@s")
    guest_id = None
    if guest:
        # The old status summary can still report "playing" during a LAN
        # client's container screen. The lightweight state is authoritative
        # for the menu. The status summary supplies only the connection identity.
        expect(guest("state").get("screen") == SCREENS[phase][1], "Wrong guest screen for this checkpoint")
        remote = guest("status").get("server")
        port = lan.get("port")
        expect(isinstance(remote, dict) and type(port) is int and 1 <= port <= 65535
               and remote.get("address") in {f"127.0.0.1:{port}", f"[::1]:{port}"}
               and remote.get("name") == guest_name and remote.get("loaded") is True,
               "The guest endpoint is not the named player on this loopback LAN")
        guest_id = player_uuid(host, guest_name)
        expect(guest_id != host_id, "The guest is not a distinct player identity")
        expect(guest("inventory").get("counts") == {EMERALD: 1}, "Guest pickup count changed")

    wanted_state = "lootr:lootr_barrel[facing=east"
    if phase != "released":
        wanted_state += ",open=" + str(phase in OPEN).lower()
    wanted_state += "]"
    for client in (host, guest) if guest else (host,):
        block = checked_block(client, BARREL, "lootr:lootr_barrel")
        expect(block.get("state") == wanted_state, f"Unexpected barrel state: {block.get('state')}")
    expect(nbt(host, BARREL, "lootr_table_seed") == SEED, "The original signed seed changed")
    expect(exact_stack(nbt(host, BARREL, f"lootr_player_{host_id}"), EMERALD),
           "Host claim is not stocked with exactly one emerald")
    if guest:
        expect(nbt(host, BARREL, f"lootr_player_{guest_id}") == "{}", "Guest claim was refilled")
    checked_block(host, CONTROL, "minecraft:barrel")
    expect(exact_stack(nbt(host, CONTROL, "Items"), DIAMOND), "Ordinary barrel stock changed")
    drops = host("entities", 12, "minecraft:item")
    expect(drops.get("type") == "minecraft:item" and drops.get("entities") == [],
           "Expected no loose items in the fixture")
    expect(host("inventory").get("counts") == {}, "Host unexpectedly picked up an item")
    expect(host("state").get("world") == world, "The host changed worlds during the check")
    return {"world": world, "phase": phase, "host_uuid": host_id, "guest_uuid": guest_id,
            "state": wanted_state, "seed": SEED}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("ctl", "host-socket", "guest-socket"):
        parser.add_argument(f"--{name}", type=Path, required=name != "guest-socket")
    parser.add_argument("--world", required=True)
    parser.add_argument("--guest", required=True)
    parser.add_argument("--phase", choices=SCREENS, required=True)
    args = parser.parse_args()
    try:
        ctl = args.ctl.resolve(strict=True)
        sockets = [p.resolve(strict=True) for p in (args.host_socket, args.guest_socket) if p]
        expect(len(sockets) == len(set(sockets)) and all(p.suffix == ".json" for p in sockets),
               "Use separate local JSON control endpoints for both clients")
        host = Client(ctl, sockets[0])
        guest = Client(ctl, sockets[1]) if len(sockets) == 2 else None
        print(json.dumps(observe(host, guest, args.world, args.guest, args.phase), indent=2))
    except (FixtureError, OSError, ValueError, OverflowError, subprocess.TimeoutExpired) as error:
        raise SystemExit(f"Fixture stopped: {error}") from error


if __name__ == "__main__":
    main()
