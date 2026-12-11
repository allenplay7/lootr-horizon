import struct
import unittest

from check_linux_ambient import CUES, cue_payload


class AmbientCaptureTests(unittest.TestCase):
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
