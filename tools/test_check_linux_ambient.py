import struct
import unittest
from unittest.mock import Mock

from check_linux_ambient import CUES, REFRESH, cue_payload, parse_gametime, rendered_window


class AmbientCaptureTests(unittest.TestCase):
    def test_clock_uses_the_server_tick_count(self):
        self.assertEqual(parse_gametime("The game time is 357 tick(s)"), 357)
        with self.assertRaises(RuntimeError):
            parse_gametime("The command failed")

    def test_only_clientbound_play_ambient_payloads_are_selected(self):
        pos_and_dimension = struct.pack(">iii", -4, 100, 0) + b"minecraft:overworld"
        packet = {"state": "play", "dir": "s2c", "name": "custom_payload"}
        for cue in CUES:
            channel = cue.encode("ascii")
            data = (bytes([len(channel)]) + channel + pos_and_dimension).hex()
            entry = packet | {"data": data}
            self.assertEqual(cue_payload(entry), (cue, pos_and_dimension))
            for bad in ({"state": "configuration"}, {"dir": "c2s"}, {"name": "chat"}):
                self.assertIsNone(cue_payload(entry | bad))
        self.assertIsNone(cue_payload(packet | {"data": b"\x0flootr:unopenedX".hex()}))

    def test_local_render_counts_are_independent_of_packet_receipts(self):
        client = Mock()
        client.ask.return_value = {"renderer": {"backend": "Vulkan"},
                                   "particles": {"minecraft:happy_villager": 3, "smoke": 1}}
        before = rendered_window(client, None, None)
        rendered_window(client, before, None)
        with self.assertRaisesRegex(RuntimeError, "Local particle engine"):
            rendered_window(client, before, REFRESH)
        client.ask.return_value["particles"]["minecraft:happy_villager"] += 1
        rendered_window(client, before, REFRESH)
        with self.assertRaisesRegex(RuntimeError, "Local particle engine"):
            rendered_window(client, before, None)
