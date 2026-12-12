"""Stage checksum-verified fixture bytes from this repo's Git objects."""
import base64, hashlib, json, os, re, urllib.request
from pathlib import Path

ASSETS = {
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
    },
    "lootr-container-sounds-wasm-fixture.hmod": {
        "sha256": "45e2f5765c671302ccd104821fcdf8c5180b9ec253cfe108479a0c8125ec420c",
        "blobs": [
            "164bcb06c6a4d593547ab106c1a5c01cebd4b82c",
            "56169ed5fa7e3fd580f78a66c967206a8e5bbb83",
            "3e0d0a955686089de4c0e40ebe4b6cad129f7d23",
            "cdcf3c565e778d44501afb1892a625cf0f6d7d5e",
            "3f71804e6630d845ed4d0c917a9e12882f032296",
            "fd84496452c271396c7504be079a89fefc247cd8",
            "02476b721033fb8fee2ed2c152ba19b0631104b5",
            "420f6207e18d1265935107a3bbfe1c3b34a7b60e",
            "be242d4a2eaf745682c37e235658d5607a605ce4",
            "bfb5ee7a84435e8d72434da66f63cd2d85df996a",
            "f3039dfa1774beada57be80e9552f27413cdfe3b",
            "db8c7f946d4cd3cb704d1525816e3bc6940fe4aa",
            "c28994e4c96a325fa00bd179c8dcd38646df8a63",
            "9efc175a25134edc6d068b0d87823dc969a2b9b6",
            "93394c5dc440ef84fbe413dba72cbb546616f56c"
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
