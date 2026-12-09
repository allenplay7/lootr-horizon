import io
from pathlib import Path
import subprocess
import tempfile
import unittest
import zlib

from appearance_wire_probe import CHANNEL, MAX_BODY, Horizon26_3, frame


def vi(number):
    out = bytearray()
    while number >= 128:
        out.append((number & 127) | 128)
        number >>= 7
    out.append(number)
    return bytes(out)


def wire(body, compressed=False):
    if compressed:
        body = b"\x00" + body
    return vi(len(body)) + body


def payload(channel, data):
    return b"\x18" + vi(len(channel)) + channel + data


class WireTests(unittest.TestCase):
    def test_only_scoped_channel_reaches_receipt_and_frames_are_unchanged(self):
        body = payload(CHANNEL, b"receipt")
        compressed = vi(len(body)) + zlib.compress(body)
        records = [
            wire(b"\x03\x80\x02"),
            wire(b"\x02", compressed=True),
            wire(payload(CHANNEL, b"configuration"), compressed=True),
            wire(b"\x03", compressed=True),
            wire(payload(b"lootr:unrelated", b"not-a-receipt"), compressed=True),
            vi(len(compressed)) + compressed,
            wire(payload(CHANNEL, b"uncompressed"), compressed=True),
        ]
        reader = Horizon26_3()
        stream = io.BytesIO(b"".join(records))
        self.assertEqual(
            [reader.read(stream) for _ in records],
            list(zip(records, [None, None, None, None, None, b"receipt", b"uncompressed"])),
        )
        self.assertIsNone(reader.read(stream))

    def test_encrypted_login_and_reconfiguration_are_out_of_scope(self):
        reader = Horizon26_3()
        with self.assertRaisesRegex(ValueError, "offline-mode"):
            reader.read(io.BytesIO(wire(b"\x01")))
        reader.read(io.BytesIO(wire(b"\x02")))
        reader.read(io.BytesIO(wire(b"\x03")))
        with self.assertRaisesRegex(ValueError, "reconfiguration"):
            reader.read(io.BytesIO(wire(b"\x78")))

    def test_truncation_and_decompression_bombs_are_not_silence(self):
        invalid = (
            b"\x80\x80\x80\x00",
            b"\x02\x01",
            wire(vi(MAX_BODY + 1)),
            wire(vi(1) + zlib.compress(b"two")),
            wire(vi(2) + zlib.compress(b"ok") + b"trailing frame"),
        )
        for record in invalid:
            with self.subTest(record=record), self.assertRaises(ValueError):
                frame(io.BytesIO(record), compressed=True)

    def test_independent_rust_decoder_and_its_regressions(self):
        source = Path(__file__).resolve().parents[1] / "tests/fixtures/appearance_receipt.rs"
        with tempfile.TemporaryDirectory(prefix="lootr-receipt-test-") as temporary:
            binary = Path(temporary) / "appearance-receipt-test.exe"
            subprocess.run(
                ["rustfmt", "+1.99.1", "--check", "--edition", "2024", str(source)],
                check=True,
            )
            subprocess.run(
                ["rustc", "+1.99.1", "--edition", "2024", "-D", "warnings",
                 "--test", str(source), "-o", str(binary)],
                check=True,
            )
            subprocess.run([str(binary)], check=True)
