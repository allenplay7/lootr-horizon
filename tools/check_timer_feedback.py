"""Check a single private Lootr action-bar notice on two prepared LAN clients."""
import argparse
import json
from pathlib import Path
import re
import subprocess
import time
from uuid import uuid4

from check_advancement_progress import NAME, FixtureError, roster
from check_trapped_multiplayer import Client, FixtureError as ControlError, wait_for

WORLD = re.compile(r"lootr-qa-timer-notice-[a-z0-9-]+")
NOTICE_KEYS = {
    "refresh-start": "lootr.message.refresh_start",
    "refresh": "lootr.message.refresh_in",
    "decay-start": "lootr.message.decay_start",
    "decay": "lootr.message.decay_in",
    "refreshed": "lootr.message.refreshed",
    "decayed": "lootr.message.decayed",
}
TARGETS = {
    "minecraft:chest", "minecraft:trapped_chest", "minecraft:barrel",
    "minecraft:shulker_box", "lootr:lootr_chest", "lootr:lootr_trapped_chest",
    "lootr:lootr_barrel", "lootr:lootr_shulker",
}


def patterns():
    path = Path(__file__).resolve().parents[1] / "assets/lootr/lang/en_us.json"
    language = json.loads(path.read_text(encoding="utf-8"))
    return {kind: re.compile(re.escape(language[key]).replace("%s", "([1-9][0-9]{0,9})", 1))
            for kind, key in NOTICE_KEYS.items()}


def classify(text, notices):
    for kind, pattern in notices.items():
        match = pattern.fullmatch(text) if isinstance(text, str) else None
        if match:
            return kind, (int(match[1]) if match.groups() else None)
    return None


def messages(client):
    state = client("messages", 10)
    if ("actionbar" not in state or state["actionbar"] is not None
        and not isinstance(state["actionbar"], str)):
        raise FixtureError("The client did not return a valid action-bar channel")
    return state["actionbar"]


def event_cursor(client):
    cursor = client("events", "--limit", 1).get("last")
    if type(cursor) is not int or cursor < 0:
        raise FixtureError("The client did not return an event cursor")
    return cursor


def no_new_timer_chat(client, cursor, notices):
    rows = client("events", "--since", cursor).get("events")
    if not isinstance(rows, list):
        raise FixtureError("The client did not return its fresh chat events")
    for row in rows:
        if (isinstance(row, dict) and row.get("event") == "chat"
            and type(row.get("seq")) is int and row["seq"] > cursor
            and classify(row.get("text"), notices) is not None):
            raise FixtureError("A private timer notice was also sent to ordinary chat")


def watch_open(actor, other, pos, expectation, start_text, witness, notices, settle=0.45):
    cursors = [(client, event_cursor(client)) for client in (actor, other)]
    actor("interact", *pos)
    # An expired decay processed by the open can remove the block instead of
    # opening a menu. All other outcomes need an actual container interaction.
    screen = "playing" if expectation == "decayed" else "container"
    wait_for("the expected screen after interaction", lambda: actor("state").get("screen"),
             lambda value: value == screen)

    def read():
        if messages(other) != witness:
            raise FixtureError("The bystander's independently verified action bar changed")
        actual = messages(actor)
        if expectation == "silent":
            if actual != start_text:
                raise FixtureError("An interaction expected to be silent changed the opener's action bar")
            return None
        observed = classify(actual, notices)
        if observed is None and actual == start_text:
            return None
        if observed is None:
            raise FixtureError("The opener did not receive a recognized Lootr notice")
        if observed[0] != expectation:
            raise FixtureError(f"Expected {expectation}, received {observed[0]}")
        return observed

    first = read() if expectation == "silent" else wait_for(
        "the opener's notice", read, lambda value: value is not None, timeout=2)
    # Check both clients for a few ticks, while the short-lived controls still
    # exist. Falling back to empty overlays is not a pass for silent channels.
    until = time.monotonic() + settle
    while time.monotonic() < until:
        if read() != first:
            raise FixtureError("The notice changed during the observation window")
        time.sleep(0.05)
    for client, cursor in cursors:
        no_new_timer_chat(client, cursor, notices)
    return None if first is None else first[1]


def observe(host, guest, *, world, guest_name, role, pos, expectation):
    if not WORLD.fullmatch(world) or not NAME.fullmatch(guest_name):
        raise FixtureError("Use a lootr-qa-timer-notice-<suffix> world and a valid guest name")
    state = host("state")
    if state.get("world") != world:
        raise FixtureError("The host is not in the named disposable world")
    other_state = guest("state")
    if (state.get("screen") != "playing" or other_state.get("screen") != "playing"
        or not state.get("dimension") or state["dimension"] != other_state.get("dimension")):
        raise FixtureError("Both clients must be playing in the same dimension with menus closed")
    host_name, port = roster(host, guest_name)
    target = host("block", *pos)
    if target.get("loaded") is not True or target.get("block") not in TARGETS:
        raise FixtureError("The target must be a supported loaded fixture container")
    for client in (host, guest):
        if client("state").get("screen") != "playing":
            raise FixtureError("Both clients must start with menus closed")

    for role_name, name, endpoint in (("host", host_name, host), ("guest", guest_name, guest)):
        # Prove delivery to both actual endpoints before treating silence or
        # an unchanged action bar as evidence. Fresh nonces prevent stale reads.
        canary = f"LootrFixture-{role_name}-{uuid4().hex}"
        host("command", f'title {name} actionbar "{canary}"')
        wait_for("the independent vanilla action-bar control", lambda: messages(endpoint),
                 lambda text: text == canary, timeout=2)
        if role_name == role:
            opener = (endpoint, canary)
        else:
            witness = (endpoint, canary)

    seconds = watch_open(opener[0], witness[0], pos, expectation, opener[1], witness[1], patterns())
    if host("state").get("world") != world or roster(host, guest_name) != (host_name, port):
        raise FixtureError("The world or LAN changed during the observation")
    return {"world": world, "opener": role, "notice": expectation, "seconds": seconds,
            "bystander_unchanged": True}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--ctl", type=Path, required=True)
    parser.add_argument("--host-socket", type=Path, required=True)
    parser.add_argument("--guest-socket", type=Path, required=True)
    parser.add_argument("--world", required=True)
    parser.add_argument("--guest", required=True)
    parser.add_argument("--actor", choices=("host", "guest"), required=True)
    parser.add_argument("--pos", type=int, nargs=3, required=True, metavar=("X", "Y", "Z"))
    parser.add_argument("--expect", choices=("silent", *NOTICE_KEYS), required=True)
    args = parser.parse_args()
    try:
        ctl, host, guest = (path.resolve(strict=True) for path in
                            (args.ctl, args.host_socket, args.guest_socket))
        if host == guest or host.suffix != ".json" or guest.suffix != ".json":
            raise FixtureError("Use two different local .json control endpoints")
        result = observe(Client(ctl, host), Client(ctl, guest), world=args.world,
                         guest_name=args.guest, role=args.actor, pos=args.pos, expectation=args.expect)
        print(json.dumps(result, indent=2))
    except (FixtureError, ControlError, ValueError, OSError, subprocess.TimeoutExpired) as error:
        raise SystemExit(f"Fixture stopped: {error}") from error


if __name__ == "__main__":
    main()
