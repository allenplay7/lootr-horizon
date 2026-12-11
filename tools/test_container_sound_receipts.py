import struct
import unittest

from container_sound_receipts import BLOCK_CATEGORY, decode_sound


class SoundReceiptsTests(unittest.TestCase):
    def test_registry_holder_uses_id_minus_one_and_fixed_point_position(self):
        body = bytes([0x8e, 1, BLOCK_CATEGORY]) + struct.pack(">iii", -12, 804, -4)
        self.assertEqual(decode_sound(body, {141: "minecraft:block.barrel.open"}),
                         ("minecraft:block.barrel.open", BLOCK_CATEGORY, (-12, 804, -4)))

    def test_inline_holder_with_range_keeps_category_and_coordinates(self):
        name = b"minecraft:block.barrel.close"
        body = bytes([0, len(name)]) + name + b"\x01" + struct.pack(">f", 24)
        body += struct.pack(">Biii", BLOCK_CATEGORY, 36, 804, 4)
        self.assertEqual(decode_sound(body, {}), (name.decode(), BLOCK_CATEGORY, (36, 804, 4)))
