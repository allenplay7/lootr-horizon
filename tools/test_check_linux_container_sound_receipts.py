import json
from pathlib import Path
import struct
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

from check_linux_gameplay import CAPTURE_INPUTS, configure_sound_probe
from container_sound_receipts import BLOCK_CATEGORY, container_receipts, decode_sound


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
            self.assertFalse(container_receipts(path, registry, (36, 804, 4)))
            self.assertEqual(container_receipts(path, registry, None), {("open", BLOCK_CATEGORY): 1})
            self.assertFalse(container_receipts(path, registry, None, "chest"))

    def test_capture_configuration_checks_both_inputs_before_running_the_decoder(self):
        with tempfile.TemporaryDirectory() as directory, patch("check_linux_gameplay.runpy.run_path") as load:
            root = Path(directory)
            args = SimpleNamespace(sound_probe=root, resources=root)
            for relative in CAPTURE_INPUTS:
                path = root / relative
                path.parent.mkdir(parents=True)
                path.write_text("edited capture input")
            for expected in CAPTURE_INPUTS:
                with patch("check_linux_gameplay.digest", side_effect=lambda path: (
                    "wrong" if path == root / expected else CAPTURE_INPUTS[path.relative_to(root).as_posix()]
                )):
                    with self.assertRaisesRegex(RuntimeError, f"unchanged {expected}"):
                        configure_sound_probe(args)
            load.assert_not_called()
