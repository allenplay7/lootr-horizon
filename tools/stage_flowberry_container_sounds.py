"""Stage checksum-verified fixture bytes from this repo's Git objects."""
import base64, hashlib, json, os, re, urllib.request
from pathlib import Path

ASSETS = {
    "lootr-container-sounds-fixture.hmod": {
        "sha256": "70916a0f45d9859d05851f48244d53e8885e56d03bf152bedddc24f0b0e95711",
        "blobs": [
            "52349191a15d5a8c5ebaee6d471b37b7c8bd7a10"
        ]
    },
    "capture/tools/net_capture.py": {
        "sha256": "dcd5c492b7ab76afd5a4f6ac14bebfe3cfc3e8b24299927e1013b3756d64ea27",
        "blobs": [
            "bf3eec2c86cd4a1922292e542d7f28b98f976e7b"
        ]
    },
    "capture/crates/horizon-protocol/src/ids.rs": {
        "sha256": "3d8d58c5de5e949aca9a0fe3bad6ade35432e6395006c738c48fe3eb3fa409d6",
        "blobs": [
            "892b6af9a53c105ad663c56c07db9fe3714a61b8"
        ]
    }
}

if __name__ == "__main__":
    destination = Path(os.environ["RUNNER_TEMP"]) / ("lootr-sound-" + os.environ["GITHUB_RUN_ID"] + "-" + os.environ["GITHUB_RUN_ATTEMPT"])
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
        output = destination / filename
        output.parent.mkdir(parents=True, exist_ok=True)
        output.write_bytes(payload)
        print(filename, info["sha256"], flush=True)
