"""Stage only an archived, generated Java GameTest export; never touch a real save."""
import base64
import hashlib
import io
import json
import os
from pathlib import Path
from urllib.request import Request, urlopen
from zipfile import ZipFile

EXPORTS = {
    "jungle": {
        "size": 361004,
        "sha256": "8ebbf44dea621bcda8a7f2b51c01834e0ed446ac152daf11c194480f27c0fd82",
        "blobs": [
            "d59a035e04fc005b0a1d425456cc02c9ab8336a8",
            "96398da39e04a0d1a4852ebe04e2661f9c007be8",
            "43fff41df8b42c79f2bf13afc47a8cd7ab47b3a8"
        ]
    },
    "end-city": {
        "size": 362231,
        "sha256": "b5de493bea587aa0af0cd9e841bc5cae24c4968ce4a32aab970619fee114fee0",
        "blobs": [
            "953786d01641f6a79c8fd3e82147e0657d8167dd",
            "9dad889cd8f0198906726fd0ffcb0a8c07d6c2bb",
            "609751d413a0bfd0f9d573f2f8045f3e50ac74e5"
        ]
    }
}
key = os.environ["LOOTR_JAVA_FIXTURE"]
entry = EXPORTS[key]
root = Path(os.environ["LOOTR_JAVA_STAGE"])
root.mkdir()
payload = bytearray()
for oid in entry["blobs"]:
    request = Request(f"https://api.github.com/repos/allenplay7/lootr-horizon/git/blobs/{oid}",
                      headers={"Authorization": "Bearer " + os.environ["GH_TOKEN"],
                               "User-Agent": "lootr-java-flowberry", "Accept": "application/vnd.github+json"})
    with urlopen(request, timeout=40) as response:
        blob = json.load(response)
    if blob["sha"] != oid or blob["encoding"] != "base64":
        raise ValueError("Wrong fixture Git blob response")
    payload.extend(base64.b64decode(blob["content"]))
if len(payload) != entry["size"] or hashlib.sha256(payload).hexdigest() != entry["sha256"]:
    raise ValueError("Fixture byte digest mismatch")
with ZipFile(io.BytesIO(payload)) as archive:
    names = set()
    for member in archive.infolist():
        name = member.orig_filename
        parts = name.split("/")
        if name != member.filename or any(not part or part in (".", "..") or ":" in part or "\\" in part
                                          for part in parts) or name.casefold() in names:
            raise ValueError("Unsafe member path or duplicate in fixture")
        if name != "fixture.json" and (parts[0] != "test-world" or len(parts) < 2):
            raise ValueError("Unexpected fixture folder")
        names.add(name.casefold())
    if not {"fixture.json", "test-world/level.dat"}.issubset(names):
        raise ValueError("Not a generated Java fixture bundle")
    archive.extractall(root / "export")
print(key, "checked synthetic fixture SHA-256", entry["sha256"], flush=True)
