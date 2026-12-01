# Pinned Horizon Mod SDK inputs

This workspace pins Horizon build `0b14f8acfd97fa2c750e42795249dcc981178ca4`, SDK package format 6, and Rust 1.99.1. The original SDK download is unavailable. The files in this directory provide the source API, build metadata, and API surface for that exact build. The SDK index is from the original launcher cache. The reproduced bytes match the SHA-256 values in that index.

| File | Bytes | SHA-256 |
| --- | ---: | --- |
| `sdk.json` | 6,205 | `8482bb2b749f16b67025ffce3610ca139978bd4497a480093715117e3f8e0234` |
| `api-source.tar.xz` | 1,464,072 | `adc9463456ce33b35839fed2e13ba76f76a4ecc0b0f98cc7bad0092bdf6a80b8` |
| `build-data.tar.xz` | 2,470,596 | `c6266541de3866ae68769da1c83128b13a697efc74c4822ddcdb0ee04d5b1e50` |
| `surface.json` after decompression | 6,751,298 | `7df546f7bf1c914ae7d8aec4d0118f7092b6887ce275cce4727a884052cdafc4` |

The source archive contains the six upstream API crates, and the build-data archive contains the four SDK JSON catalogs. The API surface uses XZ compression for storage. The upstream license texts are in `LICENSE` and `COPYING.GPL`. [Original Horizon commit](https://github.com/Cha0sCollective/Horizon/commit/0b14f8acfd97fa2c750e42795249dcc981178ca4)

## Reproduce from upstream source

Use Linux, Rust 1.99.1 with the `wasm32-unknown-unknown` standard library, and Python 3.12 or later. The commands below reproduce the archives in a temporary folder. Building the API runs the upstream consistency check for host, WebAssembly, and host with all supported features.

```sh
set -eu
umask 022
rev=0b14f8acfd97fa2c750e42795249dcc981178ca4
work=$(mktemp -d)
source="$work/horizon"
staged="$work/staged"
out="$work/out"
mkdir -p "$source" "$staged" "$out"
git -C "$source" init -q
git -C "$source" fetch --depth=1 --no-tags https://github.com/Cha0sCollective/Horizon.git "$rev"
git -C "$source" checkout --detach "$rev"
test "$(git -C "$source" rev-parse HEAD)" = "$rev"
rustup toolchain install 1.99.1 --profile minimal --target wasm32-unknown-unknown
export RUSTUP_TOOLCHAIN=1.99.1
export CARGO_TARGET_DIR="$work/target"

cd "$source"
python3 tools/sdk_api_source.py build "$work/api"
python3 tools/sdk_api_source.py archive "$work/api" "$out/api-source.tar.xz"

cargo build --locked --release -p horizon-mod-api-gen --bin horizon-stage
stage_tool="$CARGO_TARGET_DIR/release/horizon-stage"
"$stage_tool" surface "$source" "$out/surface.json"
git archive "$rev" | tar -xf - -C "$staged"
"$stage_tool" "$staged" "$staged/points.json" "$staged/internals.json" "$rev"

python3 - "$staged" "$out" <<'PY'
import lzma
from pathlib import Path
import sys

from tools.prebuilt_game import BUILD_DATA, tar_xz

staged, out = map(Path, sys.argv[1:])
tar_xz(staged, [".", *BUILD_DATA], out / "build-data.tar.xz")
surface = (out / "surface.json").read_bytes()
(out / "surface.json.xz").write_bytes(lzma.compress(surface, preset=9))
PY

cd "$out"
sha256sum -c <<'SHA256'
adc9463456ce33b35839fed2e13ba76f76a4ecc0b0f98cc7bad0092bdf6a80b8  api-source.tar.xz
c6266541de3866ae68769da1c83128b13a697efc74c4822ddcdb0ee04d5b1e50  build-data.tar.xz
7df546f7bf1c914ae7d8aec4d0118f7092b6887ce275cce4727a884052cdafc4  surface.json
SHA256
printf '%s\n' "$out"
```
