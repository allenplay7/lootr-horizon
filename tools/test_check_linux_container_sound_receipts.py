import json
from pathlib import Path
import struct
import subprocess
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

from check_linux_gameplay import configure_sound_probe
from container_sound_receipts import BLOCK_CATEGORY, barrel_receipts, decode_sound
from sdk import REV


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

    def test_any_position_receipt_detects_a_misplaced_cue_for_a_far_listener(self):
        payload = bytes([1, BLOCK_CATEGORY]) + struct.pack(">iii", 244, 804, 4)
        packet = {"state": "play", "dir": "s2c", "name": "sound", "data": payload.hex()}
        registry = {0: "minecraft:block.barrel.open"}
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "capture.jsonl"
            path.write_text(json.dumps(packet) + "\n")
            self.assertFalse(barrel_receipts(path, registry, (36, 804, 4)))
            self.assertEqual(barrel_receipts(path, registry, None), {("open", BLOCK_CATEGORY): 1})

    def test_capture_configuration_refuses_an_unpinned_or_edited_decoder(self):
        args = SimpleNamespace(sound_probe=Path("horizon"), resources=Path("game-resources"))
        with patch("check_linux_gameplay.runpy.run_path") as load:
            with patch("check_linux_gameplay.subprocess.check_output", return_value="old-pin\n"):
                with self.assertRaisesRegex(RuntimeError, "The sound probe needs Horizon"):
                    configure_sound_probe(args)
            with patch("check_linux_gameplay.subprocess.check_output", return_value=REV + "\n"), \
                    patch("check_linux_gameplay.subprocess.run", side_effect=subprocess.CalledProcessError(1, "git")):
                with self.assertRaises(subprocess.CalledProcessError):
                    configure_sound_probe(args)
            load.assert_not_called()
