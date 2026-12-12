"""Stage checksum-verified fixture bytes from this repo's Git objects."""
import base64, hashlib, json, os, re, urllib.request
from pathlib import Path

ASSETS = {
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
    },
    "lootr-0.4.4-fixture-wasm.hmod": {
        "sha256": "60647a571d552caeb2092090b1d39b6d7232a92b500a888419da8249e2e4f08c",
        "blobs": [
            "b9dbac838d201afa94437ec29d7721916215712d",
            "dc3236fa29ff66a533ff6466c9bcb8721698e323",
            "39f26c4b22aeea7b400e03839d2232c2d85c6550",
            "24320199c304d2dc7ebec9f3cd2acae27c7f5108",
            "0f5fe804676588910fe1c1b500a23174fd8d6305",
            "c77c02abb392ade631bf246896856ea98dadf307",
            "dc9da374427806732465cb23295dccbca0acc622",
            "8b98da64d7e95d5765d6f92b9c730759cb49e3c9",
            "2aaed098deda8acb3f549897a8a01aab72c4a90d",
            "05e034e40629ae2d80a600c3e0c273915f8af771",
            "1ef51ee85bc65cf91d91c08cb99b2f0fa2c76620",
            "0f9940bac4f1662742cea815834126decd265e03",
            "4b5deb17acd8a70d7977044ad4e2300d16bc56b8",
            "979149028781152cadc06d04824b0d3f1613c6ff",
            "1b0f9acb423ba3a6855f78bc7fcc80aa7df89baf",
            "718aa0eb1650f83525ffac73b2c66fbb2fde6e03"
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
