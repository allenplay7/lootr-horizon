## Compatibility and installation

This prerelease targets Horizon Nightly **2026-12-06 · `11cd443`**, full
revision `11cd4438f756aa5ed1fb90802dfde0cf7a9e38be`, Minecraft **26.3**,
and mod API **0.2**. The launcher version is not the game revision.

1. Back up the world and stop the whole server before replacing Lootr.
2. Download **one** package and its matching `.sha256`. Use
   `lootr-0.4.6.hmod` with the launcher's native build step or
   `lootr-0.4.6-wasm.hmod` with the WebAssembly runtime.
3. Replace the previous package on the server and clients. Use matching
   game and mod variants. Do not install both packages or downgrade a
   save in place.

## What's changed since v0.4.5

- A Lootr barrel stays open until its last viewer leaves. Each player
  still sees their own claimed or unclaimed side textures.
- Converted chests, trapped chests, barrels, and shulkers play positional
  sounds on first open and last close. Ordinary containers stay vanilla.
- Operators can recheck loaded chunks with bounded `force-radius`.
  Opt-in `view-claim` is read-only, in-game, and permission-checked.
- Opt-in private particles indicate unopened loot and eligible timers.
  Players can mute each particle type locally without affecting others.

Some upstream behavior still requires Horizon API changes, including use
of the original seed and opener context when rolling, guaranteed
pre-fill interception, and private vehicle or brushable claims. The
[completion checklist](https://github.com/allenplay7/lootr-horizon/blob/main/docs/COMPLETION.md)
and [parity matrix](https://github.com/allenplay7/lootr-horizon/blob/main/docs/PARITY.md)
track the remaining work. This is not a final parity release.

## Verification

[All eight release-source CI workflows passed](https://github.com/allenplay7/lootr-horizon/commit/0d8aa2ab75428a42667c150249f81d77d09e1fbd/checks). [Flowberry Windows](https://github.com/allenplay7/lootr-horizon/actions/runs/48933153824) installed both exact archives and replayed two-player fresh worlds, v0.4.5 upgrades, and process restarts. The tests preserved private loot, untouched ordinary storage, and exact item counts. They also checked bounded chunk rechecks and independent ordinary and private barrel behavior. The [ambient cue and mute checks](https://github.com/allenplay7/lootr-horizon/pull/52) used two real offscreen Windows clients. Windows multiplayer testing used distinct offline loopback players, not authenticated integrated LAN.
