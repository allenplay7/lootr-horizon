# Lootr completion checklist

This is the index for finishing the Horizon port. The linked issues own
acceptance criteria and blocker history. The [parity matrix](PARITY.md)
and fixture documents own the test evidence. An unchecked item can be
partly implemented. Do not check it off until its acceptance evidence is
linked and any relevant PRs are resolved.

## Current checked prerelease

[v0.4.6](https://github.com/allenplay7/lootr-horizon/releases/tag/v0.4.6)
targets Horizon Nightly 2026-12-06 · `11cd4438f756aa5ed1fb90802dfde0cf7a9e38be`
with Minecraft 26.3 and mod API 0.2. The released native and Wasm packages
passed [Flowberry Windows dedicated gameplay](https://github.com/allenplay7/lootr-horizon/actions/runs/48933153824)
with two independent players, fresh disposable worlds, and a stopped upgrade
from the published native v0.4.5 package. Private claims, ordinary storage,
bounded chunk rechecks, and barrel state passed across restart.
[Release-source CI](https://github.com/allenplay7/lootr-horizon/actions/runs/48932775467)
was green at `0d8aa2ab7542`, and [both published asset pairs were re-downloaded and verified](https://github.com/allenplay7/lootr-horizon/actions/runs/48934030539).
These results do not satisfy authenticated integrated LAN or close any
remaining parity items.

## Gameplay and compatibility

- [ ] [#2 Vehicles](https://github.com/allenplay7/lootr-horizon/issues/2) — Give two players independent loot in supported chest and hopper minecarts and chest boats. Verify durable, actor-bound claims, an ordinary vehicle control, and removal without a second payout. The [vehicle probe](QA-VEHICLE-PROBE.md) records the pending pre-unpack and storage requirements.
- [ ] [#3 Archaeology and pots](https://github.com/allenplay7/lootr-horizon/issues/3) — Preserve brush progress and visual stages, independent rewards, and restart behavior without changing ordinary suspicious blocks or pots. The [archaeology probe](QA-ARCHAEOLOGY-PROBE.md) records the remaining pre-completion and storage hooks.
- [ ] [#4 Java save migration](https://github.com/allenplay7/lootr-horizon/issues/4) — Finish the supported upstream-version and holder matrix. Provide a dry run and copy-only workflow that preserves representable tables, seeds, claims, and timers, refuses unsupported or already converted data safely, and verifies two players and no duplicate items. [Current bounded migration](JAVA-SAVE-PREFLIGHT.md) · [Windows Jungle Temple and End City replays](https://github.com/allenplay7/lootr-horizon/actions/runs/48936597536)
- [ ] [#5 Seed and opener luck](https://github.com/allenplay7/lootr-horizon/issues/5) — Match deterministic seeds and luck-sensitive results with the actual opener context. Saving the original seed does not make Horizon use it to roll loot. [Host probe](QA-ROLL-CONTEXT.md)
- [ ] [#6 Trapped chests and comparators](https://github.com/allenplay7/lootr-horizon/issues/6) — Run the two-process Windows native LAN fixture with separate identities. Verify viewer count, disconnect, reload, distinct loot, survival drops, and restart. Linux loopback and Windows split-screen are separate evidence. [Live acceptance fixture](QA-TRAPPED-MULTIPLAYER.md)
- [ ] [#8 Integrations and automation](https://github.com/allenplay7/lootr-horizon/issues/8) — Define and test the contract for third-party replacements and loot adapters. Verify shared automation stays vanilla where appropriate and never receives private loot. Record support or the exact gap for each named integration. [Storage probe](QA-AUTOMATION-PROBE.md) · [Loot adapter](QA-LOOT-ADAPTER.md)
- [ ] [#13 Item frames](https://github.com/allenplay7/lootr-horizon/issues/13) — Preserve original contents and orientation during verified structure conversion. Check distinct private claims and displays, ordinary frames, automation, and restart. [Host probe](QA-FRAME-PROBE.md)
- [ ] [#14 Team loot](https://github.com/allenplay7/lootr-horizon/issues/14) — Use a durable, opt-in shared claim key. Verify join, leave, rename, deletion and recreation, targeted reset, and restart with two teammates and an outsider. [Identity probe](QA-TEAM-IDENTITY.md)
- [ ] [#15 Structure policy](https://github.com/allenplay7/lootr-horizon/issues/15) — Verify exact placed structure membership and a safe pre-fill replacement window. Keep excluded or already-stocked blocks vanilla. Do not infer membership from the nearest structure. [Structure probe](QA-STRUCTURE-POLICY.md)
- [ ] [#16 Advancements, maps, and feedback](https://github.com/allenplay7/lootr-horizon/issues/16) — Finish supported server triggers and map commands. Verify owner-only rendering, particles, sounds, and notifications without broadcasting claims or items, and document unavailable behavior. [Advancement fixture](QA-PRIVATE-ADVANCEMENTS.md)
- [ ] [#17 Operator commands](https://github.com/allenplay7/lootr-horizon/issues/17) — Finish the audit of `open_as`, custom/area conversion, map, repair, and queue operations. Preserve existing commands, refuse unauthorized identity access, and test read-only inspection and safe restart. [Inspection fixture](QA-CLAIM-INSPECTION.md)

Recheck documented host gaps when the SDK changes. Leave blocked issues
open with the exact missing behavior and the change that would unblock it.

## Open PRs to resolve

- [x] [#39 Barrel viewer state](https://github.com/allenplay7/lootr-horizon/pull/39) — merged after [Flowberry native](https://github.com/allenplay7/lootr-horizon/actions/runs/48922490706), [Wasm](https://github.com/allenplay7/lootr-horizon/actions/runs/48923076644), and [graphical](https://github.com/allenplay7/lootr-horizon/actions/runs/48923354489) fixtures. Included in v0.4.6. The wider #16 issue stays open.
- [x] [#52 Private ambient feedback](https://github.com/allenplay7/lootr-horizon/pull/52) — verified with [native](https://github.com/allenplay7/lootr-horizon/actions/runs/48931099772) and [Wasm](https://github.com/allenplay7/lootr-horizon/actions/runs/48931445917) Flowberry graphical clients. Included in v0.4.6. The wider #16 issue stays open.
- [x] [#58 Positional container sounds](https://github.com/allenplay7/lootr-horizon/pull/58) — merged after [native](https://github.com/allenplay7/lootr-horizon/actions/runs/48926091678) and [Wasm](https://github.com/allenplay7/lootr-horizon/actions/runs/48926576849) Windows two-player fixtures and the [integrated local listener](https://github.com/allenplay7/lootr-horizon/actions/runs/48926855173) passed. Included in v0.4.6. The wider #16 issue stays open.
- [x] [#59 Bounded chunk rechecks](https://github.com/allenplay7/lootr-horizon/pull/59) — merged after the [Flowberry Windows fixture](https://github.com/allenplay7/lootr-horizon/actions/runs/48915849163) and Linux replay passed. Included in v0.4.6. The wider #17 issue stays open.
- [x] [#68 Read-only saved claim inspection](https://github.com/allenplay7/lootr-horizon/pull/68) — opt-in snapshots passed [native Flowberry Windows checks](https://github.com/allenplay7/lootr-horizon/actions/runs/48920029075), including revocation and advanced client gestures. Included in v0.4.6. The wider #17 issue stays open.
- [x] [#113 First-claim count milestones](https://github.com/allenplay7/lootr-horizon/pull/113) — the exact head passed [native and Wasm Flowberry Windows checks](https://github.com/allenplay7/lootr-horizon/actions/runs/48945754028), including fresh worlds, v0.4.6 upgrades, two-player isolation, restart and exact payout checks. Targeted for v0.4.7. The trophy reward, maps and wider #16 issue stay open.

Check the linked PRs against current main before starting replacements.
Verify and merge them, supersede them with linked evidence, or close them
with a concrete reason. Do not mark their parent issues complete solely
because a PR was resolved.

## Release gates for an exact Horizon build

- [ ] Identify the current installable Horizon **game** build for the intended platforms. Record its channel, full commit, Minecraft version, mod API, and matching signed SDK. A launcher version alone is not a game build.
- [ ] Verify the candidate on the pinned host with Rust tests and green CI on the exact merged source. Build and validate separately named native and WebAssembly packages from that source. Keep both pre-upload SHA-256 values.
- [ ] Install and open a new disposable world on the target build. Verify conversion, untouched ordinary storage, private loot, no duplication, and restart. Run the [Linux two-player fixture](QA-LINUX.md) for both package modes and the [Windows gameplay fixture](QA-TRAPPED-MULTIPLAYER.md) where required.
- [ ] Upgrade a stopped disposable save from the prior release. Verify both players' stocked and exhausted claims, ordinary inventories, and another full restart. Never use a real save for this check.
- [ ] Document install, backup, exact build compatibility, package variants, and known gaps. Publish a checked prerelease on this repository without implying that open parity issues are complete.
- [ ] Re-download each published `.hmod` and its own `.sha256` independently. Verify against the recorded build values with the [release verifier](../README.md#verify-assets-after-publication).
- [ ] For final completion, link the verified candidate, CI, and all in-scope acceptance evidence. Resolve the linked issues and PRs, then pause recurring port work.

The [Flowberry preflight](QA-FLOWBERRY-WINDOWS.md) confirms the Windows
executable runs. It does not replace installed gameplay, an authenticated
LAN test, or a release checksum check.
