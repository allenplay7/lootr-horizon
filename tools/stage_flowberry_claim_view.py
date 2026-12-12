"""Stage checksum-verified fixture bytes from this repo's Git objects."""
import base64, hashlib, json, os, re, urllib.request
from pathlib import Path

ASSETS = {
    "lootr-view-fixture.hmod": {
        "sha256": "9e08ef2c9878e0d5bf852f6c7d23bc748b7f27f77cd3f44e68daacf2448f74d7",
        "blobs": [
            "aeed0b6544578cdb04e7e8c7af116d9719c6de40"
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
