"""Retrieve only the checked v0.4.6 package bytes from Lootr Git objects."""
import base64
import hashlib
import json
import os
from pathlib import Path
import urllib.request

ASSETS = {
    "lootr-0.4.6.hmod": {
        "sha256": "e4a2fe8fce1566fd81bc0a99fc3abde9fe1a03cbc8bcaa3d00a46bc27b8dc600",
        "blobs": [
            "ac67d465eb57a028df1644ac5840990316dadd2d"
        ]
    },
    "lootr-0.4.6-wasm.hmod": {
        "sha256": "2f13a2178f817cb9c18112631610ae756c857a0fe911a0dd74bd2bdbb27ca04e",
        "blobs": [
            "ac6e3c3d3a186ebaa795991f82496a0c12c0498e",
            "ec1eed44625a3ba3c4520944658c5a7821c1fc3d",
            "b094facd7ca96aa0be496651c6f25806879d86de",
            "3b14de055f26a509b142eeb4de4c555566e9d23a",
            "1f5e4f917074ceb86799bb92dac70d0d67478274",
            "dba7f59a5a47ad282813e822be6121df64b4a0c3",
            "b040283a604484029fb61bde77511adc3714874f",
            "9fa48881ec77e203bd933c6f806979cbde2e6f5a",
            "f6af948bcb783e530735a41fe76ab316bcd40251",
            "e4794b6abf4a143f8a4800cc71857571f45eb298",
            "f423b8b732068afb3f89650a0b066519e8e81339",
            "79b0add74fb0c20ec1e58fcc7817d850c394c63e",
            "8f6a796316536e0258716e51dd452d420a3dcb79",
            "75db1b82683e994183434e9811fad43af6a32265",
            "012577d5345888422c7672f103266c0a797ffaf8"
        ]
    }
}
root = Path(os.environ["RUNNER_TEMP"]) / "verified-lootr-v046"
root.mkdir(exist_ok=True)
selection = os.environ.get("LOOTR_STAGE_ASSET")
chosen = {selection: ASSETS[selection]} if selection else ASSETS
for name, published in chosen.items():
    pieces = []
    for oid in published["blobs"]:
        request = urllib.request.Request(
            "https://api.github.com/repos/allenplay7/lootr-horizon/git/blobs/" + oid,
            headers={"Authorization": "Bearer " + os.environ["GH_TOKEN"],
                     "Accept": "application/vnd.github+json", "User-Agent": "lootr-flowberry-v046"},
        )
        with urllib.request.urlopen(request, timeout=45) as reply:
            blob = json.load(reply)
        if blob["sha"] != oid or blob["encoding"] != "base64":
            raise ValueError("Unexpected Git blob response")
        pieces.append(base64.b64decode(blob["content"]))
    payload = b"".join(pieces)
    if hashlib.sha256(payload).hexdigest() != published["sha256"]:
        raise ValueError(f"Wrong checksum for {name}")
    (root / name).write_bytes(payload)
    print(name, published["sha256"], flush=True)
