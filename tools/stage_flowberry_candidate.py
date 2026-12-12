"""Stage checksum-verified fixture bytes from this repo's Git objects."""
import base64, hashlib, json, os, re, urllib.request
from pathlib import Path

ASSETS = {
    "lootr-0.4.5.hmod": {
        "sha256": "12e4638559b4e293a5c8e006cf3a8c4ed2528e8a5af5e6c2dc2f7e9bbc92bef6",
        "blobs": [
            "b1d3ed1fb61fe168f3e0725bec72884e1d69c3a1"
        ]
    },
    "lootr-0.4.5-wasm.hmod": {
        "sha256": "6d27da11ed82a171fb9ca01bc55759fdb7afefb71fd70119bc188e86e19028f0",
        "blobs": [
            "2fe3b69802ba435dddaf0a4adaae876197b61244",
            "a89159cb99bfb38caf39d286876ad326cb788a07",
            "b4c2ce6e89d958005f6061dc099e4299bad93664",
            "3fc6eee5f17ce96ff3992ef6440c7aca0385890b",
            "9d2a19b0e464f6b7d1f9fc27aa258c8e36f19130",
            "76a05be9fd4e2b0d78f6919d6954aee74ced782f",
            "5974490a812849d2600209a2c20bc67ad20941c2",
            "3d247ba639e1d459e8a4fd8583a8f4901f06f5c0",
            "44cb5f3de67e295bf59af4962d65f7796cca0981",
            "7295223db5ec4e2e22a9e939db2b57632951dc20",
            "9e15924e545337bf895186caaa443e242e2951bf",
            "bf6c3fb3850681f0856f2b05e33e565d7687bb7a",
            "6c35d445477cdb5bc7437ccc0bc5aac89c2df7de",
            "9bba6ee3e56f78cc0e80cb132366328dadd3157e",
            "925b570d8fda197bbbb89b0ba3429b3000cc4ffe"
        ]
    }
}

if __name__ == "__main__":
    destination = Path(os.environ["RUNNER_TEMP"]) / "verified-lootr-candidate"
    destination.mkdir(exist_ok=True)
    token = os.environ["GH_TOKEN"]
    for filename, info in ASSETS.items():
        parts = []
        for oid in info["blobs"]:
            assert re.fullmatch(r"[a-f0-9]{40}", oid)
            url = "https://api.github.com/repos/allenplay7/lootr-horizon/git/blobs/" + oid
            request = urllib.request.Request(url, headers={"Authorization": "Bearer " + token,
                "Accept": "application/vnd.github+json", "User-Agent": "lootr-flowberry-fixture"})
            with urllib.request.urlopen(request, timeout=35) as response:
                blob = json.load(response)
            assert blob["sha"] == oid and blob["encoding"] == "base64"
            parts.append(base64.b64decode(blob["content"]))
        payload = b"".join(parts)
        if hashlib.sha256(payload).hexdigest() != info["sha256"]:
            raise ValueError(f"Checksum mismatch for {filename}")
        (destination / filename).write_bytes(payload)
        print(filename, info["sha256"], flush=True)
