"""Stage checksum-verified fixture bytes from this repo's Git objects."""
import base64, hashlib, json, os, re, urllib.request
from pathlib import Path

ASSETS = {
    "lootr-claim-view-wasm-fixture.hmod": {
        "sha256": "e9fe42c009f879ed9289e4b6acb5b43d1d62cc0b058fcacfe99edbaa3ca1bbd8",
        "blobs": [
            "fbfbd4477e09c0e492495fbd0afaa9829893ab55",
            "a197b41ae48691f914e2f8ee1ce7254bdb7f93ec",
            "437759a8070ed74e42207e6971f7d8ad5333f2ee",
            "87fb7f6e1f830e32241afe1e892cccf0408dd329",
            "6be748a6b3c91abc1ae25099ab9f30e5ba2afa2f",
            "a6de6cf7a94523edbfa022bafa9e2e315bb6f4b6",
            "1597e05632b7de98fb1d768f7f8a8b1997291bc0",
            "d7d3f57076347fb6051bc030119183e8e518b234",
            "26ae659b6b9c166248a09ed3ba3a1c7c7eeb6e60",
            "1191276c8f4ccb381e963a880acd0176409d6dce",
            "14ee174c8f4d42c7b2b69462431e0dd25d7f7a39",
            "9bae0a8356786bc2d9fe2d36fd5751dcde7415e0",
            "28df1b60eefdeebc4fbac7dc0542f12b24aa1fca",
            "1cf4aab8b151058cf30cd8bd8681200cab7d8c42",
            "7762b23ce4464c3fef32fa37a2134b1a0ff20535"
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
