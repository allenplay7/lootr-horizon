"""Write a disposable structure template containing a vanilla frame and one elytra."""
import argparse
import gzip
from pathlib import Path
import struct


def string(value):
    data = value.encode("ascii")
    return struct.pack(">H", len(data)) + data


def compound(*fields):
    return b"".join(bytes([kind]) + string(name) + value for kind, name, value in fields) + b"\0"


def nbt_list(kind, values):
    return struct.pack(">Bi", kind, len(values)) + b"".join(values)


def ints(values):
    return nbt_list(3, [struct.pack(">i", v) for v in values])


def build():
    anchor = compound((9, "pos", ints([0, 0, 0])), (3, "state", struct.pack(">i", 0)))
    stone = compound((8, "Name", string("minecraft:stone")))
    item = compound((8, "id", string("minecraft:elytra")), (3, "count", struct.pack(">i", 1)))
    point = nbt_list(6, [struct.pack(">d", v) for v in (0.5, 0.5, 1.03125)])
    frame = compound(
        (8, "id", string("minecraft:item_frame")),
        (9, "Pos", point),
        (11, "block_pos", struct.pack(">iiii", 3, 0, 0, 1)),
        (1, "Facing", b"\x03"),
        (1, "ItemRotation", b"\x02"),
        (10, "Item", item),
    )
    entity = compound((9, "blockPos", ints([0, 0, 1])), (9, "pos", point), (10, "nbt", frame))
    template = compound(
        (3, "DataVersion", struct.pack(">i", 5023)),
        (9, "size", ints([1, 1, 2])),
        (9, "palette", nbt_list(10, [stone])),
        (9, "blocks", nbt_list(10, [anchor])),
        (9, "entities", nbt_list(10, [entity])),
    )
    return gzip.compress(b"\x0a" + string("") + template, mtime=0)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("fixture", type=Path, help="new disposable output directory")
    root = parser.parse_args().fixture
    root.mkdir()
    destination = root / "generated/lootr_frame_probe/structures/fixture.nbt"
    destination.parent.mkdir(parents=True)
    destination.write_bytes(build())
    print(destination)
