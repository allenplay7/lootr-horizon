"""Decode only the pinned 26.3 positional sound receipts used by the fixture."""
from collections import Counter
import json
from pathlib import Path
import struct

BLOCK_CATEGORY = 4


def read_varint(payload, offset):
    result = 0
    for shift in range(0, 35, 7):
        byte = payload[offset]
        offset += 1
        result |= (byte & 0x7f) << shift
        if byte < 0x80:
            return result, offset
    raise ValueError("oversized sound packet VarInt")


def decode_sound(payload, registry):
    identifier, pos = read_varint(payload, 0)
    if identifier:
        name = registry.get(identifier - 1)
    else:
        size, pos = read_varint(payload, pos)
        name = payload[pos:pos + size].decode()
        pos += size
        ranged = payload[pos]
        if ranged not in (0, 1):
            raise ValueError("invalid inline sound range flag")
        pos += 1 + 4 * ranged
    category, pos = read_varint(payload, pos)
    coordinates = struct.unpack_from(">iii", payload, pos)
    return name, category, coordinates


def load_sound_ids(resources):
    data = json.loads((resources / "registries.json").read_text())
    return {row["protocol_id"]: key for key, row in data["minecraft:sound_event"]["entries"].items()}


def container_receipts(path: Path, registry, coordinates, family="barrel"):
    data = path.read_bytes()
    complete = data.rpartition(b"\n")[0]
    events = Counter()
    for line in complete.splitlines():
        packet = json.loads(line)
        if packet.get("state") != "play" or packet.get("dir") != "s2c" or packet.get("name") != "sound":
            continue
        name, category, position = decode_sound(bytes.fromhex(packet["data"]), registry)
        if (coordinates is None or position == coordinates) and name in (
            f"minecraft:block.{family}.open", f"minecraft:block.{family}.close"
        ):
            events[(name.split(".")[-1], category)] += 1
    return events
