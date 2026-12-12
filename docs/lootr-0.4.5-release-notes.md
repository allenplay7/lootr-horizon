## Compatibility

This prerelease targets **Horizon Nightly 2026-12-06 · 11cd443**, full revision
`11cd4438f756aa5ed1fb90802dfde0cf7a9e38be`, Minecraft **26.3**, mod API **0.2**.
It is not a Java Loader mod and does not target other Horizon nightlies.

## Install or upgrade

1. Back up your world and stop the server before replacing the old package.
2. Download **one** variant, `lootr-0.4.5.hmod` for a native build or
   `lootr-0.4.5-wasm.hmod` for the WebAssembly runtime. Compare it with its own
   `.sha256` file.
3. Replace the old Lootr package in the target Horizon instance. For the native
   variant, use the launcher's native mod build step. Use the matching Horizon
   build and Lootr variant on the server and every client.

## What's changed since v0.4.4

- Eligible untouched containers can be prepared on a safe tick after their
  chunk loads. The first-open path remains. Ordinary, stocked, locked or
  otherwise unsafe containers stay vanilla.
- Lootr keeps per-player loot private, preserves saved claims and gives
  operators bounded commands for preparing or inspecting eligible containers.
  The native package also adds per-player Treasurework appearances.
- The repository contains a copy-only Java save preflight for supported
  migration cases. This is not a general promise that Java Lootr saves migrate.

This prerelease does not complete the upstream parity backlog. In particular it
does not guarantee interception before arrival-tick hopper fill, use of the
original seed or opener's luck when rolling, or support for vehicle and
brushable claims. See the [completion checklist](https://github.com/allenplay7/lootr-horizon/blob/main/docs/COMPLETION.md)
and [compatibility matrix](https://github.com/allenplay7/lootr-horizon/blob/main/docs/PARITY.md).

## Verification

Both packages passed disposable fresh-world and v0.4.4 save-upgrade testing
with two Survival clients and process restarts. The fixture checked separate
private claims, the saved loot seed, untouched vanilla storage, and no item
duplication. This was offline loopback, not authenticated integrated LAN.
See the [Flowberry gameplay receipts](https://github.com/allenplay7/lootr-horizon/actions/runs/48913813602)
and [CI for the release source](https://github.com/allenplay7/lootr-horizon/actions/runs/48911170542).
