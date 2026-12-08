"""Drive two pinned Horizon clients in a prepared, disposable LAN fixture."""

import argparse
import json
import math
from pathlib import Path
import re
import subprocess
import sys
import time
import uuid


TRAP = (0, 100, 0)
WIRE = (1, 100, 0)
CHEST = (4, 100, 0)
EMERALD = "minecraft:emerald"
DIAMOND = "minecraft:diamond"
TRAPPED_CHEST = "minecraft:trapped_chest"
LOOTR_TRAP = "lootr:lootr_trapped_chest"
SEED = -1234567890123
GUEST = "LootrTrapGuest"
RESTART_STORAGE = "lootr_qa:trap_restart"
RESTART_MARKER = re.compile(r"lootr-[0-9a-f]{32}")
FILETIME_UNIX_EPOCH = 116444736000000000


class FixtureError(RuntimeError):
    pass


class Client:
    def __init__(self, ctl, socket):
        self.ctl, self.socket = ctl, socket

    def __call__(self, *args):
        result = subprocess.run(
            [str(self.ctl), "--socket", str(self.socket), "--timeout", "15", *map(str, args)],
            capture_output=True, text=True, encoding="utf-8", timeout=20,
        )
        try:
            reply = json.loads(result.stdout)
        except ValueError as exc:
            raise FixtureError(f"{args[0]} did not return JSON") from exc
        if not isinstance(reply, dict) or result.returncode or reply.get("error") or reply.get("ok") is False:
            raise FixtureError(f"{args[0]} failed: {reply}")
        return reply


def process_record(value):
    if (not isinstance(value, dict) or set(value) != {"pid", "created"}
        or type(value["pid"]) is not int or value["pid"] <= 0
        or type(value["created"]) is not int or value["created"] <= FILETIME_UNIX_EPOCH):
        raise FixtureError("Missing or invalid Windows host process identity")
    return value


def windows_host_process(endpoint, *, expected_process="horizon-client"):
    # Read only the loopback port. Never echo or retain the endpoint token.
    try:
        with endpoint.open("rb") as file:
            payload = file.read(4097)
        if len(payload) > 4096:
            raise ValueError()
        descriptor = json.loads(payload)
        port = descriptor.get("port")
        if descriptor.get("transport") != "tcp" or type(port) is not int or not 1 <= port <= 65535:
            raise ValueError()
    except (OSError, ValueError, AttributeError) as exc:
        raise FixtureError("Expected a pinned Horizon JSON loopback endpoint") from exc
    command = (
        "$ErrorActionPreference = 'Stop'; "
        # netstat can read the loopback listener table without access to the WMI provider.
        f"$address = '127.0.0.1:{port}'; "
        "$owners = @(netstat.exe -ano -p tcp | ForEach-Object { "
        r"$row = $_.Trim() -split '\s+'; "
        "if ($row.Count -eq 5 -and $row[0] -eq 'TCP' -and $row[1] -eq $address "
        "-and $row[2] -eq '0.0.0.0:0') { [int]$row[4] } }); "
        "if ($LASTEXITCODE -ne 0 -or $owners.Count -ne 1) { throw 'Expected one loopback listener' }; "
        "$p = Get-Process -Id $owners[0]; "
        "@{name=$p.ProcessName; pid=$p.Id; created=$p.StartTime.ToUniversalTime().ToFileTimeUtc()} "
        "| ConvertTo-Json -Compress"
    )
    try:
        result = subprocess.run(["powershell.exe", "-NoProfile", "-NonInteractive", "-Command", command],
                                capture_output=True, encoding="utf-8", timeout=20, check=True)
        record = json.loads(result.stdout)
        name = record.pop("name", None) if isinstance(record, dict) else None
        if not isinstance(name, str) or name.lower() != expected_process.lower():
            raise FixtureError("The Windows loopback listener does not belong to the expected process")
        return process_record(record)
    except (OSError, ValueError, subprocess.SubprocessError) as exc:
        raise FixtureError("Cannot identify the Horizon process owning the Windows loopback listener") from exc


def record_run(host, guest, world, previous, read_process=None, *, case=None):
    case = run_case if case is None else case
    if read_process is None:
        if previous is not None and "windows_host_process" in previous:
            raise FixtureError("Run both phases of Windows restart verification on Windows")
        return case(host, guest, world, previous)
    process = process_record(read_process())
    if previous is not None:
        prior = process_record(previous.get("windows_host_process"))
        observed = previous.get("windows_host_observed")
        if type(observed) is not int or observed < prior["created"]:
            raise FixtureError("The initial report has no valid Windows host observation time")
        if process == prior or process["created"] <= observed:
            raise FixtureError("The Horizon host must be started after the initial report")
    report = case(host, guest, world, previous)
    if process_record(read_process()) != process:
        raise FixtureError("The Windows host process changed during the fixture")
    observed = FILETIME_UNIX_EPOCH + time.time_ns() // 100
    if observed < process["created"]:
        raise FixtureError("The Windows host start time is after the observation")
    report.update(windows_host_process=process, windows_host_observed=observed)
    if previous is not None:
        report["windows_host_restart_verified"] = True
        report["not_covered"].remove("host process restart confirmation")
    return report


def wait_for(label, read, accept, timeout=12):
    end = time.monotonic() + timeout
    while True:
        value = read()
        if accept(value):
            return value
        if time.monotonic() >= end:
            raise FixtureError(f"Timed out waiting for {label}. Last observation: {value}")
        time.sleep(0.15)


def checked_block(client, pos, kind):
    block = client("block", *pos)
    if block.get("loaded") is not True or block.get("block") != kind:
        raise FixtureError(f"Expected loaded {kind} at {pos}, got {block}")
    return block


def power(client):
    wire = checked_block(client, WIRE, "minecraft:redstone_wire")
    value = re.search(r"(?:\[|,)power=(\d+)(?=,|\])", wire["state"])
    if not value or not 0 <= int(value[1]) <= 15:
        raise FixtureError(f"Cannot read wire power from {wire['state']}")
    return int(value[1])


def private_slots(client):
    screen = client("screen")
    slots = {s["slot"]: (s["item"], s.get("count", 0)) for s in screen.get("slots", [])
             if 300 <= s["slot"] <= 326}
    if set(slots) != set(range(300, 327)):
        return None
    return {key: val for key, val in slots.items() if val[0] is not None}


def inventory(client, item):
    return client("inventory")["counts"].get(item, 0)


def remote_guests(lan, expected_host):
    """The pinned integrated server lists its local client in the LAN roster."""
    if lan.get("open") is not True or lan.get("host") != expected_host:
        raise FixtureError("The expected host no longer owns this open LAN fixture")
    roster = lan.get("guests")
    if not isinstance(roster, list) or any(
        not isinstance(row, dict) or not isinstance(row.get("name"), str) or not row["name"]
        for row in roster
    ):
        raise FixtureError("The LAN roster did not contain valid player names")
    local = [row for row in roster if row["name"].casefold() == expected_host.casefold()]
    if len(local) > 1 or (local and local[0]["name"] != expected_host):
        raise FixtureError("The LAN roster contains an ambiguous local host identity")
    return [row for row in roster if row["name"] != expected_host]


def read_fresh_feedback(host, command, label, matches):
    cursor = host("events", "--limit", 1).get("last")
    if type(cursor) is not int or cursor < 0:
        raise FixtureError(f"Missing host event cursor before checking {label}")
    host("command", command)

    def fresh_feedback():
        return [event.get("text", "") for event in host("events", "--since", cursor)["events"]
                if event.get("event") == "chat" and event.get("seq", 0) > cursor]

    wait_for(label, fresh_feedback,
             lambda lines: any(isinstance(line, str) and matches(line) for line in lines))


def saved_seed(host):
    x, y, z = TRAP
    # The pinned host renders the queried Long as SNBT at the end of its
    # feedback line. A stale chat receipt must not satisfy this query.
    suffix = re.compile(rf"(?<![\w+\-]){SEED}[Ll]\s*$")
    read_fresh_feedback(host, f"data get block {x} {y} {z} lootr_table_seed",
                        "the original signed Long seed on the converted trap", suffix.search)
    return SEED


def saved_marker(host, marker):
    # Check the storage query's ID and terminal string, not arbitrary chat
    # mentioning the token. Only a fresh reply to the read is evidence.
    value = re.escape(marker)
    suffix = re.compile(rf"(?:\"{value}\"|'{value}'|{value})\s*$")
    storage_id = re.compile(rf"(?<![\w:/.-]){re.escape(RESTART_STORAGE)}(?![\w:/.-])")
    read_fresh_feedback(host, f"data get storage {RESTART_STORAGE} marker",
                        "the original saved fixture marker",
                        lambda line: storage_id.search(line) is not None
                        and (found := suffix.search(line)) is not None
                        and line[found.start() - 1:found.start()] == " ")


def dropped_nearby(host):
    reply = host("entities", 7, "minecraft:item")
    if reply.get("type") != "minecraft:item" or not isinstance(reply.get("entities"), list):
        raise FixtureError("Missing nearby item observations from the host")
    return reply["entities"]


def break_and_collect(host, guest):
    checked_block(host, TRAP, LOOTR_TRAP)
    if dropped_nearby(host):
        raise FixtureError("Remove unrelated dropped items from the fixture area before mining")

    def position_guest(x, z):
        host("command", f"tp {GUEST} {x} 100 {z}")
        wait_for("guest in the expected fixture position", lambda: guest("state"),
                 lambda state: math.dist((state.get("player") or {}).get("position") or [0, 0, 0],
                                         (x, 100, z)) < 0.25)

    # A vanilla drop can slide to the guest's normal viewing position.
    # Keep the guest connected but outside pickup range during the count.
    position_guest(6.5, 3.5)
    baseline = [client("inventory")["counts"] for client in (host, guest)]
    result = host("break", *TRAP)
    if (result.get("pos") != list(TRAP) or result.get("block_before", "").split("[", 1)[0] != LOOTR_TRAP
        or result.get("block") != "minecraft:air" or result.get("drops") != {TRAPPED_CHEST: 1}):
        raise FixtureError(f"Mining must produce exactly one vanilla trapped chest: {result}")
    checked_block(host, TRAP, "minecraft:air")
    expected_host = dict(baseline[0])
    expected_host[TRAPPED_CHEST] = expected_host.get(TRAPPED_CHEST, 0) + 1

    def pickup_state():
        actual_host = host("inventory")["counts"]
        actual_guest = guest("inventory")["counts"]
        drops = dropped_nearby(host)
        if actual_guest != baseline[1] or actual_host not in (baseline[0], expected_host):
            raise FixtureError("Unexpected inventory change while collecting trapped-chest drop")
        if drops:
            drop = drops[0]
            if (len(drops) != 1 or drop.get("item") != {"item": TRAPPED_CHEST, "count": 1}):
                raise FixtureError(f"Unexpected ground items after mining: {drops}")
            # Item toss can leave the drop out of pickup reach of the broken
            # block's center. Follow the actual item within the fixture floor.
            x, _, z = drop["pos"]
            if not (-2.5 <= x <= 5.5 and -2.5 <= z <= 2.5):
                raise FixtureError(f"Trapped-chest drop landed outside the fixture floor: {drop['pos']}")
            position = (host("state").get("player") or {}).get("position")
            if position is None or math.dist(position, (x, 100, z)) > 0.35:
                host("command", f"tp @s {x:.4f} 100 {z:.4f}")
        return actual_host, actual_guest, drops

    wait_for("exact trapped-chest pickup and no nearby drops",
             pickup_state,
             lambda actual: actual == (expected_host, baseline[1], []))
    host("command", "tp @s 2.5 100 -1.5")
    wait_for("host back in position", lambda: host("state"),
             lambda state: math.dist((state.get("player") or {}).get("position") or [0, 0, 0],
                                     (2.5, 100, -1.5)) < 0.25)
    position_guest(2.5, 1.5)
    return result["drops"]


def place_recovered(host, guest, empty):
    checked_block(host, TRAP, "minecraft:air")
    before_host = host("inventory")["counts"]
    before_guest = guest("inventory")["counts"]
    if before_host.get(TRAPPED_CHEST) != 2 or before_guest.get(TRAPPED_CHEST, 0) != 0:
        raise FixtureError("Expected only the two recovered trapped chests in the host inventory")

    result = host("place", *TRAP, "--item", TRAPPED_CHEST)
    if (result.get("changed") is not True or result.get("inventory_change") != {TRAPPED_CHEST: -1}
        or result.get("block", {}).get("block") != TRAPPED_CHEST):
        raise FixtureError(f"Placing one recovered chest must consume one item and place a vanilla chest: {result}")
    checked_block(host, TRAP, TRAPPED_CHEST)

    for client, label in ((host, "host"), (guest, "guest")):
        client("interact", *TRAP)
        empty(client, f"the recovered chest opens empty for the {label}")
        client("click-slot", 300, "shift")
        empty(client, f"the recovered chest stays empty after a click by the {label}")
        client("close")
    checked_block(host, TRAP, TRAPPED_CHEST)
    wait_for("recovered chest closed with wire at zero", lambda: power(host), lambda n: n == 0)

    expected_host = {**before_host, TRAPPED_CHEST: 1}
    if host("inventory")["counts"] != expected_host or guest("inventory")["counts"] != before_guest:
        raise FixtureError("Reopening the recovered chest changed inventory counts")
    return {"block": TRAPPED_CHEST, "views_empty": ["host", "guest"], "host_chests_remaining": 1}


def run_case(host, guest, world, previous=None):
    if not re.fullmatch(r"lootr-qa-trapped-[a-z0-9-]+", world):
        raise FixtureError("Use a new world named lootr-qa-trapped-<suffix>")
    hs, gs = host("state"), guest("state")
    if (hs.get("world") != world or hs.get("screen") != "playing"
        or hs.get("dimension") != "minecraft:overworld" or hs.get("gamemode") != "survival"):
        raise FixtureError("Host must be playing in the named disposable Survival Overworld")
    if gs.get("screen") != "title" or gs.get("world") is not None:
        raise FixtureError("Guest must be at the title screen before this runner connects it")
    lan = host("lan", "status")
    port = lan.get("port")
    host_name = lan.get("host")
    if (type(port) is not int or not 1 <= port <= 65535
        or not isinstance(host_name, str) or not host_name or host_name.casefold() == GUEST.casefold()
        or remote_guests(lan, host_name) != []):
        raise FixtureError("Use an open LAN fixture with no other guests and a different host name")
    if previous is not None and (not isinstance(previous, dict) or previous.get("phase") != "initial"
        or previous.get("world") != world or previous.get("host") != lan["host"]
        or previous.get("guest") != GUEST or previous.get("power") != [0, 1, 2, 1, 0]
        or previous.get("seed") != SEED):
        raise FixtureError("The first-phase report does not match this world and its players")
    if previous is not None:
        marker = previous.get("fixture_marker")
        if not isinstance(marker, str) or not RESTART_MARKER.fullmatch(marker):
            raise FixtureError("The first-phase report has no valid fixture marker")
        saved_marker(host, marker)
    checked_block(host, TRAP, LOOTR_TRAP if previous is not None else TRAPPED_CHEST)
    checked_block(host, CHEST, "minecraft:chest")
    expected_host = [1, 1] if previous is not None else [0, 0]
    if [inventory(host, item) for item in (EMERALD, DIAMOND)] != expected_host:
        raise FixtureError(f"Expected host emerald and diamond counts {expected_host} before the check")
    observed = []

    def read_power(label, expected):
        actual = wait_for(label, lambda: power(host), lambda n: n == expected)
        observed.append(actual)

    def locate(client, label, *, remote=False):
        if remote:
            host("command", f"tp {GUEST} 2.5 100 1.5")
        def ready(state):
            position = (state.get("player") or {}).get("position")
            return (state.get("screen") == "playing" and state.get("gamemode") == "survival"
                    and state.get("dimension") == "minecraft:overworld" and position is not None
                    and math.dist(position, (2.5, 100, 0.5)) <= 2.5)
        wait_for(label, lambda: client("state"), ready)

    def connect():
        guest("connect", f"127.0.0.1:{port}", GUEST)
        wait_for("one named remote guest", lambda: remote_guests(host("lan", "status"), host_name),
                 lambda guests: bool(guests) and len(guests) == 1
                 and guests[0].get("name") == GUEST and guests[0].get("placed") is True)
        locate(guest, "guest moved beside the test chests", remote=True)

    def menu(client, label, matcher):
        return wait_for(label, lambda: private_slots(client),
                        lambda slots: slots is not None and matcher(slots))

    def empty(client, label):
        menu(client, label, lambda slots: slots == {})

    def emerald_slot(client, label):
        slots = menu(client, label, lambda slots: list(slots.values()) == [(EMERALD, 1)])
        return next(iter(slots))

    def take(client, slot, item):
        client("click-slot", slot, "shift")
        wait_for(f"one {item} in inventory", lambda: inventory(client, item), lambda n: n == 1)

    locate(host, "host positioned between the two fixture chests")
    read_power("initial power", 0)
    connect()
    if previous is not None:
        seed = saved_seed(host)
        for client, label, expected in [(host, "host", [1, 1]), (guest, "guest", [1, 0])]:
            if [inventory(client, item) for item in (EMERALD, DIAMOND)] != expected:
                raise FixtureError(f"Expected {label} emerald and diamond counts {expected} on reopen")
            client("interact", *TRAP)
            empty(client, f"{label}'s saved claim stays depleted on reopen")
            client("click-slot", 300, "shift")
            empty(client, f"{label}'s saved claim stays depleted after an empty click")
            client("close")
            client("interact", *CHEST)
            empty(client, f"ordinary chest stays empty for {label}")
            client("close")
            if [inventory(client, item) for item in (EMERALD, DIAMOND)] != expected:
                raise FixtureError(f"Unexpected {label} item counts after reopening both chests")
        wait_for("wire returns to zero", lambda: power(host), lambda n: n == 0)
        if any(inventory(client, TRAPPED_CHEST) for client in (host, guest)):
            raise FixtureError("Remove pre-existing trapped chest items before the destruction tests")
        depleted_drops = break_and_collect(host, guest)
        host("command", 'setblock 0 100 0 minecraft:trapped_chest[facing=north]'
             f'{{LootTable:"lootr_qa:chests/sample",LootTableSeed:{SEED}L}}')
        wait_for("new vanilla trapped chest", lambda: host("block", *TRAP).get("block"),
                 lambda kind: kind == TRAPPED_CHEST)
        for client, label in [(host, "host"), (guest, "guest")]:
            client("interact", *TRAP)
            emerald_slot(client, f"unwithdrawn {label} claim on the fresh fixture")
            client("close")
        wait_for("wire returns to zero after both fresh claims close", lambda: power(host), lambda n: n == 0)
        stocked_drops = break_and_collect(host, guest)
        if [inventory(client, EMERALD) for client in (host, guest)] != [1, 1]:
            raise FixtureError("Destruction changed the players' emerald counts")
        recovered = place_recovered(host, guest, empty)
        return {"phase": "reopened", "world": world, "host": lan["host"], "guest": GUEST,
                "emeralds": [1, 1], "diamonds": [1, 0], "seed": seed, "fixture_marker": marker,
                "destruction_drops": {"depleted_claims": depleted_drops, "stocked_claims": stocked_drops},
                "recovered_chest": recovered,
                "covered": "reopened saved claims, shared chest, signed seed, survival destruction and replacement",
                "not_covered": ["host process restart confirmation", "package installation and checksum"]}
    if any(inventory(guest, item) for item in (EMERALD, DIAMOND)):
        raise FixtureError("Guest inventory must not contain emeralds or diamonds before the check")
    host("interact", *TRAP)
    read_power("host viewing", 1)
    checked_block(host, TRAP, LOOTR_TRAP)
    take(host, emerald_slot(host, "host's first claim"), EMERALD)
    empty(host, "host's depleted menu")

    guest("interact", *TRAP)
    read_power("both viewing", 2)
    emerald_slot(guest, "guest's first claim")
    empty(host, "host remains depleted with both players viewing")
    host("close")
    read_power("only guest viewing", 1)
    emerald_slot(guest, "guest's still-open claim before disconnect")
    guest("disconnect")  # Pinned host leaves the transport without issuing a menu-close input.
    read_power("power after guest disconnects with menu open", 0)
    wait_for("guest removed from LAN roster", lambda: remote_guests(host("lan", "status"), host_name),
             lambda roster: roster == [])
    wait_for("guest returns to title", lambda: guest("state").get("screen"), lambda s: s == "title")
    connect()
    guest("interact", *TRAP)
    take(guest, emerald_slot(guest, "guest's saved claim after reconnect"), EMERALD)
    empty(guest, "guest's depleted menu")
    guest("click-slot", 300, "shift")
    empty(guest, "guest's claim stays depleted after clicking again")
    guest("close")
    host("interact", *TRAP)
    empty(host, "host's claim stays depleted on reopen")
    host("close")
    wait_for("wire returns to zero", lambda: power(host), lambda n: n == 0)

    host("interact", *CHEST)
    menu(host, "host sees the shared diamond", lambda slots: slots == {300: (DIAMOND, 1)})
    guest("interact", *CHEST)
    menu(guest, "guest sees the same shared diamond", lambda slots: slots == {300: (DIAMOND, 1)})
    take(host, 300, DIAMOND)
    empty(guest, "guest observes the shared slot emptied by the host")
    empty(host, "ordinary chest empty on host")
    host("close")
    guest("close")
    checked_block(host, CHEST, "minecraft:chest")
    host_counts, guest_counts = host("inventory")["counts"], guest("inventory")["counts"]
    if [host_counts.get(EMERALD, 0), guest_counts.get(EMERALD, 0),
        host_counts.get(DIAMOND, 0), guest_counts.get(DIAMOND, 0)] != [1, 1, 1, 0]:
        raise FixtureError("Unexpected final emerald or diamond counts")
    seed = saved_seed(host)
    marker = f"lootr-{uuid.uuid4().hex}"
    host("command", f"data modify storage {RESTART_STORAGE} marker set value {json.dumps(marker)}")
    saved_marker(host, marker)
    return {"phase": "initial", "world": world, "host": lan["host"], "guest": GUEST,
            "power": observed, "emeralds": [1, 1], "diamonds": [1, 0], "seed": seed,
            "fixture_marker": marker,
            "covered": "LAN viewers, reconnect, private claims, shared vanilla chest and signed seed",
            "not_covered": ["host restart", "destruction drops", "package installation and checksum"]}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--ctl", type=Path, required=True)
    parser.add_argument("--host-socket", type=Path, required=True)
    parser.add_argument("--guest-socket", type=Path, required=True)
    parser.add_argument("--world", required=True)
    parser.add_argument("--report", type=Path, required=True)
    parser.add_argument("--after-restart", type=Path, metavar="INITIAL_REPORT",
                        help="recheck saved claims after the operator restarts the disposable host")
    a = parser.parse_args()
    try:
        ctl = a.ctl.resolve(strict=True)
        host, guest = a.host_socket.resolve(strict=True), a.guest_socket.resolve(strict=True)
        if host == guest or host.suffix != ".json" or guest.suffix != ".json":
            raise FixtureError("Use two different local .json control endpoints")
        if a.report.exists() or a.report.is_symlink():
            raise FixtureError("Choose a new report path")
        previous = None
        if a.after_restart:
            previous = json.loads(a.after_restart.read_text(encoding="utf-8"))
            if not isinstance(previous, dict):
                raise FixtureError("Expected an initial LAN report object")
        process = (lambda: windows_host_process(host)) if sys.platform == "win32" else None
        result = record_run(Client(ctl, host), Client(ctl, guest), a.world, previous, process)
        with a.report.open("x", encoding="utf-8") as file:
            json.dump(result, file, indent=2)
            file.write("\n")
        print(f"LAN checks passed. Evidence saved to {a.report}.")
    except (FixtureError, ValueError, OSError, subprocess.TimeoutExpired) as error:
        raise SystemExit(f"Fixture stopped: {error}") from error


if __name__ == "__main__":
    main()
