"""Run the operator-isolation checks on a prepared disposable Horizon LAN world."""

import argparse
import json
import math
from pathlib import Path
import re
import subprocess
import sys
import time
from uuid import UUID

from check_trapped_multiplayer import FixtureError, dropped_nearby, record_run, windows_host_process


GUEST = "LootrOpGuest"
CLAIM = (0, 100, 0)
VANILLA = (4, 100, 0)
SEED = -1234567890123
EMERALD = "minecraft:emerald"
DIAMOND = "minecraft:diamond"
PRESENT = "That UUID has a saved Lootr claim."
ABSENT = "That UUID does not have a saved Lootr claim."
DENIED = re.compile(
    r"Unknown or incomplete command|Unknown command|Lootr commands require operator level 2\.",
    re.IGNORECASE,
)
SIGNED_LONG = re.compile(rf"(?<![\w+\-]){SEED}[Ll]\s*$")
DENIAL_LEVELS = (0, 1)
DENIALS_PER_LEVEL = 4


def client(ctl, socket):
    def call(*args):
        result = subprocess.run(
            [str(ctl), "--socket", str(socket), "--timeout", "15", *map(str, args)],
            capture_output=True, encoding="utf-8", timeout=20,
        )
        try:
            reply = json.loads(result.stdout)
        except ValueError as exc:
            raise FixtureError(f"{args[0]} did not return JSON") from exc
        if not isinstance(reply, dict) or result.returncode or reply.get("error") or reply.get("ok") is False:
            raise FixtureError(f"{args[0]} failed: {reply}")
        return reply
    return call


def wait_for(label, read, accepts, timeout=12):
    end = time.monotonic() + timeout
    while True:
        value = read()
        if accepts(value):
            return value
        if time.monotonic() >= end:
            raise FixtureError(f"Timed out waiting for {label}. Last observation: {value}")
        time.sleep(0.15)


def command(client, line, label, expected, rejected=None, *, expected_batch=None):
    cursor = client("events", "--limit", 1).get("last")
    if type(cursor) is not int or cursor < 0:
        raise FixtureError("No event cursor before the command")
    client("command", line)

    def response():
        events = client("events", "--since", cursor).get("events")
        if not isinstance(events, list):
            raise FixtureError("Missing command feedback events")
        lines = [e["text"] for e in events if e.get("event") == "chat"
                 and e.get("seq", 0) > cursor and isinstance(e.get("text"), str)]
        if rejected and any(rejected(s) for s in lines):
            raise FixtureError(f"Unexpected successful feedback for {label}: {lines}")
        return lines

    return wait_for(label, response, lambda lines: any(expected(s) for s in lines)
                    or (expected_batch is not None and expected_batch(lines)))


def denied_command(client, line, label, rejected):
    # December's filtered command tree can retain the root but hide its operator
    # subcommand. The parser then reports a generic argument error. Require the
    # same request in a fresh context receipt, not just any argument error.
    context = line.removeprefix('/') + '<--[HERE]'
    return command(client, line, label, DENIED.search, rejected,
                   expected_batch=lambda lines: 'Incorrect argument for command' in lines
                   and any(s.removeprefix('/') == context for s in lines))


def uuid_in(line):
    m = re.search(r"\[I;\s*(-?\d+),\s*(-?\d+),\s*(-?\d+),\s*(-?\d+)\]\s*$", line)
    if m:
        words = tuple(map(int, m.groups()))
        if all(-2**31 <= n < 2**31 for n in words) and any(words):
            raw = b"".join(n.to_bytes(4, "big", signed=True) for n in words)
            return UUID(bytes=raw)
    return None


def player_uuid(host, selector):
    lines = command(host, f"data get entity {selector} UUID", f"saved UUID for {selector}", uuid_in)
    ids = {uuid for line in lines if (uuid := uuid_in(line))}
    if len(ids) != 1:
        raise FixtureError(f"Expected one identity for {selector}")
    return str(ids.pop())


def loaded_block(client, pos, expected):
    result = client("block", *pos)
    if result.get("loaded") is not True or result.get("block") != expected:
        raise FixtureError(f"Expected {expected} at {pos}, got {result}")


def menu(client, expected, label):
    def read():
        reply = client("screen")
        chest_slots = {s["slot"]: (s["item"], s.get("count", 0))
                       for s in reply.get("slots", []) if 300 <= s["slot"] <= 326}
        if reply.get("screen") != "container" or set(chest_slots) != set(range(300, 327)):
            return None
        return {slot: stack for slot, stack in chest_slots.items() if stack[0] is not None}
    return wait_for(label, read, expected)


def count(client, item):
    return client("inventory")["counts"].get(item, 0)


def remote_guests(lan, expected_host):
    """The pinned integrated server includes its local connection in guests."""
    if lan.get("open") is not True or lan.get("host") != expected_host:
        raise FixtureError("The expected host no longer owns this open LAN fixture")
    rows = lan.get("guests")
    if not isinstance(rows, list) or any(
        not isinstance(row, dict) or not isinstance(row.get("name"), str) or not row["name"]
        for row in rows
    ):
        raise FixtureError("Invalid LAN guest roster")
    local = [row for row in rows if row["name"].casefold() == expected_host.casefold()]
    if len(local) > 1 or (local and local[0]["name"] != expected_host):
        raise FixtureError("Ambiguous LAN host identity")
    return [row for row in rows if row["name"] != expected_host]


def compatible_state(state, position):
    actual = (state.get("player") or {}).get("position")
    return (state.get("screen") == "playing" and state.get("gamemode") == "survival"
            and state.get("dimension") == "minecraft:overworld" and actual is not None
            and math.dist(actual, position) <= 0.5)


def run_case(host, guest, world, previous=None):
    if not re.fullmatch(r"lootr-qa-operator-[a-z0-9-]+", world):
        raise FixtureError("Use a new lootr-qa-operator-<suffix> fixture")
    state = host("state")
    if state.get("world") != world or not compatible_state(state, (2.5, 100, -1.5)):
        raise FixtureError("Host must be in the named disposable Survival world at the fixture")
    if guest("state").get("screen") != "title":
        raise FixtureError("Start with the guest at the title screen")
    lan = host("lan", "status")
    name, port = lan.get("host"), lan.get("port")
    if (type(port) is not int
        or not 1 <= port <= 65535 or not isinstance(name, str)
        or not re.fullmatch("[A-Za-z0-9_]{1,16}", name) or name.casefold() == GUEST.casefold()
        or remote_guests(lan, name)):
        raise FixtureError("Use a loopback LAN fixture with no guests and a distinct host name")
    loaded_block(host, CLAIM, "lootr:lootr_chest")
    loaded_block(host, VANILLA, "minecraft:chest")
    if count(host, EMERALD) != 1:
        raise FixtureError("The fixture host must have exactly one emerald taken on v0.4.3")
    if dropped_nearby(host):
        raise FixtureError("Start without loose items in the operator fixture")
    owner = player_uuid(host, "@s")
    if previous is not None and (
        not isinstance(previous, dict) or previous.get("phase") != "initial"
        or previous.get("world") != world or previous.get("host") != name
        or previous.get("owner") != owner or previous.get("guest") != GUEST
        or previous.get("seed") != SEED
        or previous.get("denials") != len(DENIAL_LEVELS) * DENIALS_PER_LEVEL
        or previous.get("denial_levels") != list(DENIAL_LEVELS)
    ):
        raise FixtureError("The previous report does not identify this verified fixture")

    guest("connect", f"127.0.0.1:{port}", GUEST)
    wait_for("named guest placed in this LAN", lambda: remote_guests(host("lan", "status"), name),
             lambda roster: len(roster) == 1
             and roster[0].get("name") == GUEST and roster[0].get("placed") is True)
    host("command", f"tp {GUEST} 2.5 100 1.5")
    wait_for("guest in Survival beside the fixture", lambda: guest("state"),
             lambda state: compatible_state(state, (2.5, 100, 1.5)))
    visitor = player_uuid(host, GUEST)
    if visitor == owner or (previous is not None and previous.get("visitor") != visitor):
        raise FixtureError("The guest UUID must be distinct and match the earlier phase")
    if count(guest, EMERALD) != (1 if previous is not None else 0):
        raise FixtureError("Unexpected guest emerald count before checking claims")

    pos = " ".join(map(str, CLAIM))

    def inspect(uuid, exists):
        wanted = PRESENT if exists else ABSENT
        command(host, f"lootr inspect-claim {pos} {uuid}", "operator inspection",
                lambda line: line == wanted)

    def seed():
        command(host, f"data get block {pos} lootr_table_seed", "original signed seed", SIGNED_LONG.search)

    def empty(claimant, label):
        menu(claimant, lambda slots: slots == {}, label)

    def no_claim_menu_change(claimant, label):
        empty(claimant, label)
        claimant("click-slot", 300, "shift")
        empty(claimant, f"{label} after empty click")

    inspect(owner, True)
    inspect(visitor, previous is not None)
    seed()
    denials = len(DENIAL_LEVELS) * DENIALS_PER_LEVEL
    if previous is None:
        commands = (
            f"lootr inspect-claim {pos} {owner}",
            f"lootr reset-uuid {pos} {owner}",
            f"lootr reset-player {pos} {name}",
            f"lootr reset-all {pos}",
        )
        def set_guest_level(level):
            if host("lan", "op", GUEST, level).get("ok") is not True:
                raise FixtureError(f"Pinned host did not confirm guest operator level {level}")

        try:
            for level in DENIAL_LEVELS:
                set_guest_level(level)
                for line in commands:
                    denied_command(guest, line, line.split()[1] + f" permission refusal at level {level}",
                                   lambda text: text in (PRESENT, ABSENT) or text.startswith(
                                       ("Reset that player's", "Reset all personal loot")))
        finally:
            set_guest_level(0)
        inspect(owner, True)
        inspect(visitor, False)
        seed()

    host("interact", *CLAIM)
    no_claim_menu_change(host, "host's existing claim stays depleted")
    guest("interact", *CLAIM)
    if previous is None:
        slots = menu(guest, lambda slots: slots is not None and list(slots.values()) == [(EMERALD, 1)],
                     "guest's separate one-emerald claim")
        empty(host, "host remains depleted with both menus open")
        guest("click-slot", next(iter(slots)), "shift")
        wait_for("guest took exactly one emerald", lambda: count(guest, EMERALD), lambda n: n == 1)
    no_claim_menu_change(guest, "guest's claim remains depleted")
    guest("close")
    host("close")
    inspect(owner, True)
    inspect(visitor.replace("-", ""), True)

    expected_before = (0, 0) if previous is None else (1, 0)
    if tuple(count(viewer, DIAMOND) for viewer in (host, guest)) != expected_before:
        raise FixtureError("Unexpected diamond counts before the ordinary chest control")
    for viewer in (host, guest):
        viewer("interact", *VANILLA)
        want = {300: (DIAMOND, 1)} if previous is None else {}
        menu(viewer, lambda slots: slots == want, "ordinary shared chest")
    if previous is None:
        host("click-slot", 300, "shift")
        wait_for("host took the one shared diamond", lambda: count(host, DIAMOND), lambda n: n == 1)
    empty(host, "ordinary chest depleted for host")
    empty(guest, "ordinary chest depleted for guest")
    guest("close")
    host("close")
    loaded_block(host, VANILLA, "minecraft:chest")
    if [count(viewer, EMERALD) for viewer in (host, guest)] != [1, 1]:
        raise FixtureError("Both players must finish with exactly one emerald")
    if [count(viewer, DIAMOND) for viewer in (host, guest)] != [1, 0]:
        raise FixtureError("Exactly one shared diamond must remain with the host")
    if dropped_nearby(host):
        raise FixtureError("Loose items remain after checking the operator fixture")
    return {"phase": "reopened" if previous is not None else "initial", "world": world,
            "host": name, "guest": GUEST, "owner": owner, "visitor": visitor, "seed": SEED,
            "denials": denials, "denial_levels": list(DENIAL_LEVELS),
            "emeralds": [1, 1], "diamonds": [1, 0],
            "not_covered": ["package installation", "host process restart confirmation",
                            "prepare and inspect-area gameplay"]}


def main():
    args = argparse.ArgumentParser(description=__doc__)
    for name in ("ctl", "host-socket", "guest-socket", "report"):
        args.add_argument(f"--{name}", required=True, type=Path)
    args.add_argument("--world", required=True)
    args.add_argument("--after-restart", type=Path, metavar="INITIAL_REPORT")
    a = args.parse_args()
    try:
        ctl = a.ctl.resolve(strict=True)
        host, guest = (p.resolve(strict=True) for p in (a.host_socket, a.guest_socket))
        if host == guest or host.suffix != ".json" or guest.suffix != ".json":
            raise FixtureError("Use two different local .json control endpoints")
        if a.report.exists() or a.report.is_symlink():
            raise FixtureError("Choose a new report path")
        previous = json.loads(a.after_restart.read_text(encoding="utf-8")) if a.after_restart else None
        if a.after_restart and not isinstance(previous, dict):
            raise FixtureError("Expected an initial report object")
        process = (lambda: windows_host_process(host)) if sys.platform == "win32" else None
        report = record_run(client(ctl, host), client(ctl, guest), a.world, previous,
                            process, case=run_case)
        with a.report.open("x", encoding="utf-8") as file:
            json.dump(report, file, indent=2)
            file.write("\n")
        print(f"Operator isolation checks passed. Evidence saved to {a.report}.")
    except (FixtureError, OSError, ValueError, subprocess.TimeoutExpired) as error:
        raise SystemExit(f"Fixture stopped: {error}") from error


if __name__ == "__main__":
    main()
