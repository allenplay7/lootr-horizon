"""Stage checksum-verified fixture bytes from this repo's Git objects."""
import base64, hashlib, json, os, re, urllib.request
from pathlib import Path

ASSETS = {
    "lootr-barrel-wasm-fixture.hmod": {
        "sha256": "281f0d54fc81ce5f56f21b481aece58058f7604c520b20441d8119f82dc1ac85",
        "blobs": [
            "39cdd5b4349d0a213dbc92e9e979cb4bf8bd7c41",
            "2cde4f3e732bd9cbd5604ebaf10815cb7361e57b",
            "8581df8956a42d80d1f60cbfee31ca7a7d248d05",
            "df56a0e9cda9eeab7e13392036efd55ed9b2d8d8",
            "f2052f4ee8d07a8c21d743c421b12e78aff6240b",
            "71fe3a783fc6b9b546a49d5689629976ca34e56f",
            "772bebccd43488fe3c324385fc32f901bfda12c7",
            "68dd4440a5cdf4339ac22177e41bc2bff5d665eb",
            "03c16aa778e5b4a90abee3f3e15f372b99b75abf",
            "6ee6914fc932c3fcc9c51a4b6c5b7a0ba85a0121",
            "9b459e6e1c2a2e36bee6f7dde2f6adc2a16cc926",
            "fb4823ee2a4008ddc7835a8daf41178a59677694",
            "cb277cf56e50d702340fc7636f9868a5852c711c",
            "cc11be29a374e9d8f748b45446ab9b6fe4d1deec",
            "cf39b67060a3e146311fb7606201bd3ca2abc492"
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
