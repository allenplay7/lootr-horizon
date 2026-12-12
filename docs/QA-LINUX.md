# Linux headless gameplay smoke test

This fixture needs no desktop session, Windows machine, or signed-in player.
It launches the pinned Horizon 26.3 Linux dedicated server and two real
headless Linux clients. Only the disposable server listens, on loopback with
two distinct offline player UUIDs. A Windows native or authenticated
integrated-LAN test still has to be reported separately.

## Inputs

- Python 3.12 or newer on x86-64 Linux and Rust 1.99.1, the pinned host toolchain.
- Installed Linux **client and server** SDK runtimes for the revision shown in
  [tools/sdk.py](../tools/sdk.py), with their bundled dependencies and Wasm
  guest standard library. Use the official SDK's checksums when preparing these
  runtimes. The parent passed to `--runtime-dir` must contain
  `x86_64-unknown-linux-gnu` and `x86_64-unknown-linux-gnu-server`, each with
  `horizon-prebuilt.json`, `bin/horizon-client` and `deps`. The runner checks
  the metadata pin and platform before boot.
- Prepared Horizon resources for Minecraft 26.3. Use the prepared directory
  from a pinned Horizon installation or prepare your own game's files with the
  matching Horizon tool. Do not pass a world/save directory or commit the
  resources into Lootr.
- A checked Lootr Wasm `.hmod` and, for the upgrade case, a separate checked
  Wasm package of the previous version. A native-source `.hmod` is not a Wasm
  package. Both versions must run on the same pinned host.

When starting from raw pinned SDK archives on Linux, put each runtime's
shared libraries from `deps/` and the pinned Rust `libstd-*.so` next to
that runtime's own executable. Keep the Wasm standard library there too.
The host's compiler child clears its environment, so setting
`LD_LIBRARY_PATH` for the parent is insufficient. An
`env -i /absolute/path/to/bin/horizon-client --launch-api` preflight
should succeed for both runtime roles before running the fixture.

From the Lootr repository root:

```sh
python tools/check_linux_gameplay.py \
  --runtime-dir /path/to/pinned-horizon-runtimes \
  --resources /path/to/prepared/26.3 \
  --rust-lib "$(rustc +1.99.1 --print target-libdir)" \
  --candidate dist/lootr-0.4.5-wasm.hmod \
  --baseline /path/to/lootr-0.4.4-wasm.hmod
```

Omit `--baseline` for just the fresh-world check or pass `--only upgrade`
with both packages to run just the upgrade. The runner creates its own
test world and client homes in a new temp directory. Use `--output-dir` to
choose the parent, not an existing save. Allow about 1.5 GB of temporary disk
space for caches and world data. On success the enlarged caches are removed.
On failure, the per-process logs and disposable worlds remain for diagnosis.

For a candidate containing `/lootr force-radius`, add `--radius` to run the
negative-coordinate and diagonal fixture as well. It refuses the command
for a non-operator and rejects invalid or unloaded scopes before checking
the boundary between radius one and radius two. A separate distant case
selects only the already-resident part of a radius-two square and checks
that the host does not load new chunks. After a full process restart it verifies the original seeds, absence of claims or dropped
items on the queued holders, and refusal when conversion is disabled.

## What passes

Each case installs the selected package and checks the server's loaded mod
version. Two separate Survival clients claim the same seeded barrel. The
first withdraws one emerald while the second's claim stays stocked. The next
process opens the same stopped save either with the candidate again or with
the candidate in place of the baseline. Both clients withdraw again, and only
the second receives one emerald. A further process restart verifies that
neither claim refills. The signed seed, ordinary vanilla barrel and its one
diamond must survive, with no item entities at the test site.

A successful `result.json` records the host revision, input package versions
and SHA-256 hashes, the package mode, and the cases that passed. For downloaded release assets, use the separate
[published asset verifier](../README.md#verify-assets-after-publication).
This runner does not validate Windows loader behavior, authenticated LAN,
rendering, or sound. It is not a replacement for their platform-specific
fixtures.

## Native package mode

The same smoke test can make a disposable Linux installation from an API-only
native Lootr source archive. It uses the pinned host's SDK entry template and
dynamic loader. It leaves the source archive unchanged, places the extracted
package beside the fixed game executable, and builds a checked shared library
from a separate source copy for each client/server target. No Wasm copy of
Lootr is installed in this mode. Only compile native archives you trust.

In addition to the prepared resources and pinned Rust toolchain, put these
four archives from the [pinned Horizon SDK release](../reference/horizon-sdk/README.md)
in one folder. Leave them compressed.

- `runtime-x86_64-unknown-linux-gnu.tar.xz`
- `runtime-x86_64-unknown-linux-gnu-server.tar.xz`
- `api-x86_64-unknown-linux-gnu.tar.xz`
- `api-x86_64-unknown-linux-gnu-server.tar.xz`

The tool checks all four archive hashes against the repository-pinned SDK
index and checks the exact compiler identity before loading any fixture.

```sh
python tools/check_linux_gameplay.py \
  --native-sdk-dir /path/to/pinned-sdk-archives \
  --resources /path/to/prepared/26.3 \
  --rust-lib "$(rustc +1.99.1 --print target-libdir)" \
  --candidate dist/lootr-0.4.5.hmod \
  --baseline /path/to/lootr-0.4.4.hmod
```

The baseline can be the downloaded [v0.4.4 release archive](https://github.com/allenplay7/lootr-horizon/releases/tag/v0.4.4)
after verifying it against its published SHA-256. Omit it for just the
fresh-world and restart checks. Add `--radius` for a candidate with the
radius-recheck command. `result.json` records the exact input hashes
and distinguishes native from Wasm runs. It verifies the Linux native loader,
not the Windows Launcher, authenticated LAN, or graphical and audio behavior.
