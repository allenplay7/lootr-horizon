# Flowberry launcher receipt · 16 December 2026

**Both local packages passed the one-player restart check.** This was a Windows
desktop session with a signed-in Java Edition player, Horizon Launcher
`0.2.109-mirror.5` and two windowed 1040 × 680 clients run in sequence.
The launcher's GitHub importer failed separately. No second online player
was available for [#6](https://github.com/allenplay7/lootr-horizon/issues/6)
at preflight.

## Inputs verified before play

The [v0.4.7 release](https://github.com/allenplay7/lootr-horizon/releases/tag/v0.4.7)
points to `ec799f52467b1132d476dab119be7ac16e7d15db`. The
[Flowberry package job](https://github.com/allenplay7/lootr-horizon/actions/runs/48948149611/job/150549935756)
checked out `6eedcb7db7c5a4d882f9e576be105229a3acca54` for the mod.
Both commits resolve to Git tree `79daf53fde2e1bfc728e9dfd57112848db89f69e`.
Fresh downloads matched the published checksum files and the
[independent download check](https://github.com/allenplay7/lootr-horizon/actions/runs/49054831273/job/150892236577).
The installed archive copies also matched.

| Archive | Bytes | SHA-256 |
| --- | ---: | --- |
| `lootr-0.4.7.hmod` | 147039 | `107da4bf62e3be1c2e5c7a66324addb76fd94a1507919dea4af86e92d689e04d` |
| `lootr-0.4.7-wasm.hmod` | 3339220 | `03e10739ff814b0e402f69b99d645c62608486e60594f5f1eda25143ccc7d37b` |

Both instances used `nightly-2026-12-06-11cd443`, Horizon
`11cd4438f756aa5ed1fb90802dfde0cf7a9e38be`, Minecraft 26.3 and mod API 0.2.
The native client reports a generic `0.1.0` in its banner. Its
`native-mods.json` identifies the base nightly, full revision, Lootr 0.4.7,
Rust 1.99.1 and optimized prebuilt API build `native-11cd443-9a5f2c733737`.
The loaded build's `lootr_horizon.dll` matched the manifest SHA-256
`752976d923725ae0ccb9bc2a29b0c39b1c754b96799fb1dfda82c351a8f4d228`.

## Installation and first failure

**Mod installation.** The launcher resolved the tag to the expected commit
but rejected the release before adding a mod. The diagnostic did not name
the selected asset. A successful local install does not establish support
for importing this multi-archive release by URL.

```text
horizon-launcher mods add-github https://github.com/allenplay7/lootr-horizon/releases/tag/v0.4.7 --instance Lootr047Native16 --mod lootr
allenplay7/lootr-horizon @ v0.4.7
Source, to read: https://github.com/allenplay7/lootr-horizon/tree/ec799f52467b1132d476dab119be7ac16e7d15db
Not reviewed by the Horizon registry. Native mods run with full access to this computer. Read the source first.
error: not a native package
```

Created empty instances with the launcher CLI and pinned their versions.
Placed one checked local archive per instance as
`horizon-native-mods/lootr.hmod` (native) or `horizon-mods/lootr.hmod` (Wasm)
and enabled `mod.lootr:true` in each instance's `horizon-mods.txt`.
The launcher's `native-build --instance Lootr047Native16 --version nightly-2026-12-06-11cd443`
compiled and selected the native build. Wasm loaded directly. In the desktop
launcher's Installed mods panel, each showed one enabled local Lootr 0.4.7
entry marked Ready. Native also showed Up to date.

## Desktop gameplay

Ran `horizon-launcher play --instance <instance>` with a distinct control
socket per instance. Used `horizon-ctl` against the rendered clients to open
fresh seed-42 worlds, enable the [fixture pack](../tests/fixtures/custom-loot-pack)
and interact with the [test trap and wire](QA-TRAPPED-MULTIPLAYER.md).
The chest at `0 100 0` changed from `minecraft:trapped_chest` to
`lootr:lootr_trapped_chest`. Slot 300 held one emerald. Shift-clicking it
left one emerald in the player's inventory. Saved, quit, confirmed process
exit, relaunched through the launcher and opened the same save.

| Instance and save | Game PIDs | First open | After relaunch |
| --- | --- | --- | --- |
| `Lootr047Native16` · `lootr-launch-native16` | 16136 → 11468 | [One emerald](receipts/v047/native-menu.png), wire 0 → 1 → 0 | [Empty menu](receipts/v047/native-reopened.png), wire 0 → 1 → 0 |
| `Lootr047Wasm16` · `lootr-launch-wasm16` | 25352 → 8924 | [One emerald](receipts/v047/wasm-menu.png), wire 0 → 1 | [Empty menu](receipts/v047/wasm-reopened.png), wire 0 → 1 → 0 |

On the first Wasm close the immediate sample still read 1. No settled
sample was taken before quitting. Both reopens started at zero, retained
the converted block and returned to zero after closing. All 27 personal
slots were empty on reopen and stayed empty after another shift-click.
Both inventories remained at exactly one emerald. The signed seed read
`-1234567890123L` before and after each restart.

**Preparation delays.** The first native world open exceeded the control
client's 15-second deadline. The same process reached the requested world.
Reload also exceeded the server reply window. The enabled-pack check then
passed. A first block sample showed air before the client received the
placement. Waiting for the expected block confirmed the vanilla trap before
interaction. No mod change or verification bypass was needed.

Selected log lines, Flowberry local time (UTC+10), in run order:

```text
[16:29:18] [Render thread/INFO]: Horizon: wasm mods loaded (1): packages 151 ms, modules 2309 ms, linking 17 ms, instantiation 2 ms, subscriptions 1 ms, initialization 0 ms
[16:31:00] [Render thread/INFO]: [CHAT] 0, 100, 0 has the following block data: -1234567890123L
[16:31:46] [Render thread/INFO]: Horizon: wasm mods loaded (1): packages 168 ms, modules 52 ms, linking 22 ms, instantiation 7 ms, subscriptions 29 ms, initialization 1 ms
[16:32:44] [Render thread/INFO]: [CHAT] 0, 100, 0 has the following block data: -1234567890123L
native-11cd443-9a5f2c733737 built and selected for its instance.
open failed: {'error': "timed out waiting for the game's reply (--timeout)", 'kind': 'connection'}
[16:35:57] [Render thread/WARN]: Horizon: the server thread did not answer within 10 s (running: true, autosaving: false, smoothed tick 5.3 ms)
[16:36:16] [Render thread/INFO]: [CHAT] Reloading!
[16:36:17] [Render thread/INFO]: [CHAT] There are 2 data pack(s) enabled: [vanilla (built-in)], [file/lootr-fixture (world)]
[16:36:56] [Render thread/INFO]: [CHAT] 0, 100, 0 has the following block data: -1234567890123L
[16:39:03] [Render thread/INFO]: [CHAT] 0, 100, 0 has the following block data: -1234567890123L
```

**Client connection preflight.** A separate `Lootr047Guest16` instance
has the same native archive and build. The launcher listed one authenticated
account. No guest connection, simultaneous power 2, disconnect cleanup,
two-owner restart or multiplayer destruction check is claimed here.
