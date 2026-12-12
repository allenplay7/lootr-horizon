"""Stage checksum-verified fixture bytes from this repo's Git objects."""
import base64, hashlib, json, os, re, urllib.request
from pathlib import Path

ASSETS = {
    "lootr-ambient-wasm-fixture.hmod": {"sha256":"42ebab7db7035a480f2affd3eda177c04a882a78fa1d16bba430fe30a209fb45","blobs":["a8ff187729eb72bcd53bdaeb652eaf77d503374f","dc5f663511fe2e9335d32def9b679057c5fa6c7d","065b34fa61493c998817c274159bdedea0b911c4","360adfd43c67a5b8630f7f39ad015bb6ed7654d2","2f4629138ee028fed12c2b12a9ff060a5565b297","3d32101ab64df8c5f34f1e0441a59f7ae6dc78d3","b5cd79792448f7045f9f7a311370421b554364a4","97992844542ab7f10f75bb62733de4f0f13d580b","d29525a0a5499fa1906d7e19c3c6ad16899ce35e","c202a7816b36a0dc9ea12b0ecb983adc4c5b82ef","ba0abb6d8c0327c7ff9d27e06494fd08dbbd02be","3aab7b990a899a600af18c0799558ed32327adf7","c1db138b860948732f9bf69b182f797bf142d8b4","a0c79e556d1ef01a06e06622cae5dcae6b621a8d","9e9942774a63506287f630d523c4a61cceb12064"]},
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
    destination = Path(os.environ["RUNNER_TEMP"]) / ("lootr-ambient-" + os.environ["GITHUB_RUN_ID"] + "-" + os.environ["GITHUB_RUN_ATTEMPT"])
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
