"""Read two players' Lootr progress in a disposable Horizon LAN fixture."""

import argparse
import json
from pathlib import Path
import re
import subprocess


AWARDS = ("root", "1chest", "trapped_chest", "1barrel", "1shulker",
          "10loot", "25loot", "50loot", "100loot")
NAME = re.compile(r"[A-Za-z0-9_]{1,16}")
WORLD = re.compile(r"lootr-qa-advancement-[a-z0-9-]+")


class FixtureError(RuntimeError):
    pass


def client(ctl, socket):
    def call(*args):
        process = subprocess.run([str(ctl), "--socket", str(socket), "--timeout", "15", *args],
                                 capture_output=True, text=True, encoding="utf-8", timeout=20)
        response = json.loads(process.stdout)
        if (process.returncode or not isinstance(response, dict)
            or response.get("error") or response.get("ok") is False):
            raise FixtureError(f"{args[0]} failed: {response}")
        return response
    return call


def one_line(host, command):
    lines = host("command", command).get("chat")
    if not isinstance(lines, list) or len(lines) != 1 or not isinstance(lines[0], str):
        raise FixtureError(f"Expected one fresh command result for {command}: {lines}")
    return lines[0]


def score(host, name):
    if NAME.fullmatch(name) is None:
        raise FixtureError("Invalid fixture player name")
    line = one_line(host, f"scoreboard players get {name} lootrqa")
    match = re.fullmatch(rf"{re.escape(name)} has (0|[1-9][0-9]*) \[lootrqa\]", line)
    if match and len(match[1]) <= 10 and int(match[1]) <= 2**31 - 1:
        return int(match[1])
    if line == f"Can't get value of lootrqa for {name}; none is set":
        return 0
    raise FixtureError(f"Invalid score response for {name}: {line}")


def awarded(host, name, award):
    if NAME.fullmatch(name) is None or award not in AWARDS:
        raise FixtureError("Invalid fixture player or Lootr advancement")
    line = one_line(host, f"execute if entity @a[name={name},advancements={{lootr:{award}=true}}]")
    if line in ("Test passed", "Test passed. Count: 1"):
        return True
    if line in ("Test failed", "Test failed. Count: 0"):
        return False
    raise FixtureError(f"Cannot verify lootr:{award} for {name}: {line}")


def roster(host, guest):
    lan = host("lan", "status")
    owner, rows, port = lan.get("host"), lan.get("guests"), lan.get("port")
    if (lan.get("open") is not True or not isinstance(owner, str) or not NAME.fullmatch(owner)
        or owner.casefold() == guest.casefold() or type(port) is not int or not 1 <= port <= 65535
        or not isinstance(rows, list)):
        raise FixtureError("Use an open disposable LAN with distinct fixture players")
    names = []
    for row in rows:
        if (not isinstance(row, dict) or not isinstance(row.get("name"), str)
            or not NAME.fullmatch(row["name"]) or row.get("placed") is not True):
            raise FixtureError("Wait for all fixture players to join")
        names.append(row["name"])
    if sorted(names) not in ([guest], sorted([owner, guest])):
        raise FixtureError("Only the named guest may be connected")
    return owner, port


def observe(host, world, guest):
    if not WORLD.fullmatch(world) or not NAME.fullmatch(guest):
        raise FixtureError("Use a lootr-qa-advancement-<suffix> world and a valid guest name")
    if host("state").get("world") != world:
        raise FixtureError("The host is not in the named disposable world")
    roles = roster(host, guest)
    result = {"world": world, "players": {
        name: {"opens": score(host, name),
               "awards": [award for award in AWARDS if awarded(host, name, award)]}
        for name in (roles[0], guest)
    }}
    if host("state").get("world") != world or roster(host, guest) != roles:
        raise FixtureError("The world or the LAN changed during the observation")
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--ctl", required=True, type=Path)
    parser.add_argument("--host-socket", required=True, type=Path)
    parser.add_argument("--world", required=True)
    parser.add_argument("--guest", required=True)
    args = parser.parse_args()
    try:
        ctl, socket = (path.resolve(strict=True) for path in (args.ctl, args.host_socket))
        if socket.suffix != ".json":
            raise FixtureError("Use the local JSON control endpoint for the host")
        print(json.dumps(observe(client(ctl, socket), args.world, args.guest), indent=2))
    except (FixtureError, OSError, ValueError, subprocess.TimeoutExpired) as error:
        raise SystemExit(f"Fixture stopped: {error}") from error


if __name__ == "__main__":
    main()
