"""Observe one disposable offline Horizon 26.3 loopback connection.

Both sockets are IPv4 loopback. The relay forwards literal bytes in both
directions, observes only one clientbound play channel, and keeps no capture.
"""
import argparse
from contextlib import ExitStack
from pathlib import Path
import socket
import subprocess
import threading
import zlib

CHANNEL = b"lootr:appearance_v1"
MAX_FRAME = (1 << 21) - 1
MAX_BODY = 8 << 20
MAX_APPEARANCE = 32_768
PENDING = "INCONCLUSIVE: no scoped appearance snapshot observed"
FAIL = "FAIL: the disposable wire probe could not verify the connection"


def varint(read, limit=5):
    value = 0
    prefix = bytearray()
    for shift in range(0, 7 * limit, 7):
        byte = read(1)
        if not byte:
            if not prefix:
                return None, b""
            raise ValueError("incomplete packet length or integer")
        (digit,) = byte
        prefix.append(digit)
        value |= (digit & 127) << shift
        if digit < 128:
            if value > 0x7fff_ffff:
                raise ValueError("integer exceeds the fixture bound")
            return value, bytes(prefix)
    raise ValueError("integer too long")


def frame(stream, compressed):
    size, prefix = varint(stream.read, 3)
    if size is None:
        return None
    if not 0 < size <= MAX_FRAME:
        raise ValueError("invalid packet length")
    data = stream.read(size)
    if len(data) != size:
        raise ValueError("truncated packet")
    body = data
    if compressed:
        import io

        source = io.BytesIO(data)
        expected, _ = varint(source.read)
        if expected is None or expected > MAX_BODY:
            raise ValueError("invalid compressed body length")
        body = source.read()
        if expected:
            decompressor = zlib.decompressobj()
            body = decompressor.decompress(body, expected + 1)
            if len(body) != expected or not decompressor.eof or decompressor.unused_data:
                raise ValueError("invalid compressed body")
    return prefix + data, body


class Horizon26_3:
    """Only the initial clientbound login/configuration/play sequence is supported."""

    def __init__(self):
        self.phase = "login"
        self.compressed = False

    def read(self, stream):
        import io

        next_frame = frame(stream, self.compressed)
        if next_frame is None:
            return None
        raw, body = next_frame
        source = io.BytesIO(body)
        packet, _ = varint(source.read)
        if packet is None:
            raise ValueError("empty packet")
        payload = None
        if self.phase == "login":
            if packet == 1:
                raise ValueError("requires a disposable offline-mode server")
            if packet == 3:
                threshold, _ = varint(source.read)
                if self.compressed or threshold is None or source.read(1):
                    raise ValueError("invalid compression announcement")
                self.compressed = True
            elif packet == 2:
                self.phase = "configuration"
        elif self.phase == "configuration":
            if packet == 3:
                if source.read(1):
                    raise ValueError("invalid finish-configuration packet")
                self.phase = "play"
        elif packet == 120:
            raise ValueError("play reconfiguration is outside this fixture")
        elif packet == 24:
            size, _ = varint(source.read)
            if size is None or not 0 < size <= 1024:
                raise ValueError("invalid custom payload channel")
            channel = source.read(size)
            if len(channel) != size:
                raise ValueError("incomplete custom payload channel")
            if channel == CHANNEL:
                payload = source.read(MAX_APPEARANCE + 1)
                if len(payload) > MAX_APPEARANCE:
                    raise ValueError("appearance message too large")
        return raw, payload


class WireProbe:
    """One IPv4 loopback session, one small Rust receipt decoder, no packet log."""

    def __init__(self, server_port, decoder, dimension, target, *, listen_port=0, report=None):
        self.status = PENDING
        self.armed = False
        self._sink = report
        self._guard = threading.Lock()
        self._resources = ExitStack()
        try:
            listener = self._resources.enter_context(socket.socket())
            listener.bind(("127.0.0.1", listen_port))
            listener.listen(1)
            self.port = listener.getsockname()[1]
            self._decoder = self._resources.enter_context(subprocess.Popen(
                [str(decoder), dimension, *map(str, target)],
                stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True,
            ))
            self._thread = threading.Thread(
                target=self._run, args=(listener, server_port), daemon=True,
            )
            self._thread.start()
        except BaseException:
            self.close()
            raise

    def _set(self, status):
        self.status = status
        if self._sink is not None:
            candidate = self._sink.with_name(self._sink.name + ".tmp")
            candidate.write_text(status + "\n", encoding="ascii")
            candidate.replace(self._sink)

    def _decode(self, message):
        self._decoder.stdin.write(message + "\n")
        self._decoder.stdin.flush()
        status = self._decoder.stdout.readline().strip()
        if not status.startswith(("PASS:", "FAIL:", "INCONCLUSIVE:")):
            raise ValueError("decoder stopped")
        self._set(status)

    def arm(self):
        with self._guard:
            if self.status == FAIL:
                raise ValueError(FAIL)
            self._decode("reset")
            self.armed = True

    def report(self):
        with self._guard:
            return self.status

    def _run(self, listener, server_port):
        try:
            with listener.accept()[0] as guest, socket.create_connection(
                ("127.0.0.1", server_port), timeout=10,
            ) as host:
                host.settimeout(None)

                def upstream():
                    try:
                        while data := guest.recv(65_536):
                            host.sendall(data)
                    except OSError:
                        pass
                    finally:
                        shutdown(host, socket.SHUT_WR)

                send = threading.Thread(target=upstream, daemon=True)
                send.start()
                try:
                    protocol = Horizon26_3()
                    with host.makefile("rb") as incoming:
                        while (observed := protocol.read(incoming)) is not None:
                            raw, payload = observed
                            guest.sendall(raw)
                            if payload is not None:
                                with self._guard:
                                    if self.armed:
                                        self._decode(payload.hex())
                finally:
                    shutdown(guest, socket.SHUT_RDWR)
                    shutdown(host, socket.SHUT_RDWR)
                    send.join(timeout=2)
        except (OSError, ValueError, zlib.error):
            with self._guard:
                self._set(FAIL)

    def join(self):
        self._thread.join()

    def close(self):
        if hasattr(self, "_decoder") and self._decoder.poll() is None:
            self._decoder.terminate()
        self._resources.close()


def shutdown(sock, how):
    try:
        sock.shutdown(how)
    except OSError:
        pass


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--server-port", required=True, type=int)
    parser.add_argument("--listen-port", default=0, type=int)
    parser.add_argument("--decoder", required=True, type=Path)
    parser.add_argument("--dimension", default="minecraft:overworld")
    parser.add_argument("--target", required=True, nargs=3, type=int)
    parser.add_argument("--report", required=True, type=Path)
    args = parser.parse_args()
    probe = WireProbe(
        args.server_port, args.decoder.resolve(strict=True), args.dimension, args.target,
        listen_port=args.listen_port, report=args.report,
    )
    try:
        probe.arm()
        print(f"127.0.0.1:{probe.port}", flush=True)
        probe.join()
        return int(not probe.report().startswith("PASS:"))
    finally:
        probe.close()


if __name__ == "__main__":
    raise SystemExit(main())
