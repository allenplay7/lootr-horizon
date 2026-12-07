# Feature and integration matrix

This matrix describes v0.4.3 on Horizon revision `0b14f8acfd97fa2c750e42795249dcc981178ca4` (mod API 0.2). The comparison source is Lootr's `1.21.1` branch at `fef3d548`. Minecraft versions differ, so a supported item here means the Horizon behavior was checked against the port's intended policy, not a byte-for-byte match with Java Lootr.

| Area | Horizon port | Evidence or next step |
| --- | --- | --- |
| Personal chest, trapped chest, barrel, shulker loot | Supported for unopened vanilla loot-table blocks | Native Horizon game checks of first open, repeat open, per-player isolation, and world restart; Rust storage tests. |
| Active data-pack loot tables | Supported by table ID | See the [custom table fixture](QA-CUSTOM-LOOT.md). New conversions preserve an explicit seed as metadata, but seeded rolls, opener luck and full entity predicates remain [open](https://github.com/allenplay7/lootr-horizon/issues/5). |
| Hopper and item capability access | Zero shared slots on converted blocks | Native Horizon checks of extraction and insertion, including after restart. |
| Comparator output | 1 by default; 0 with `power_comparators = false` | [Native Horizon reload fixture](QA-COMPARATOR-RELOAD.md). Ticking containers wake already placed comparators without a manual neighbor update. |
| Trapped chest redstone | Opener count, capped at 15 | Native Horizon lamp checks for open, close, and reset. The [live multiplayer fixture](QA-TRAPPED-MULTIPLAYER.md) is pending verification under [#6](https://github.com/allenplay7/lootr-horizon/issues/6). |
| Refresh and decay | Supported for loaded blocks and overdue unloaded blocks | Native Horizon checks across deadlines, chunk return, and restart. |
| Automatic timer selection by dimension, loot table, or table namespace | Candidate supports each independently for refresh and decay | [Disposable selector fixture](QA-SCHEDULED-COMMANDS.md#select-which-containers-start-timers). Existing global behavior and pending deadlines are preserved. Structure-based timer selection still needs exact structure membership. |
| Start timers while a claimed holder is ticking | Candidate supports independent, disabled-by-default options for [refresh](QA-SCHEDULED-COMMANDS.md#start-an-eligible-refresh-from-a-loaded-tick) and [decay](QA-SCHEDULED-COMMANDS.md#start-an-eligible-decay-from-a-loaded-tick) | Only a loaded, selected holder with readable, confirmed private claims can start a new deadline without a player open. Existing deadlines are not rewritten. |
| Defer timer expiry until player interaction | Candidate supports independent tick-expiry settings for refresh and decay, both enabled by default | [Disposable restart fixture](QA-SCHEDULED-COMMANDS.md#defer-expiry-until-a-player-interacts). Disabling tick expiry does not disable arming, change saved deadlines, or prevent explicit operator decay. |
| Timed decay that leaves vanilla storage | Candidate opt-in | [Disposable replacement fixture](QA-SCHEDULED-COMMANDS.md#leave-empty-vanilla-storage-after-timed-decay). Default and immediate operator removal are unchanged. |
| Operator commands | Status, inspect, current-claim and saved first-open listings, bounded preparation of pending loot tables, individual and bounded-area UUID resets, scheduled refresh and decay, immediate decay | [Operator and area fixtures](QA-CLAIM-INSPECTION.md) and [scheduled command fixture](QA-SCHEDULED-COMMANDS.md). Reference inventories, offline world-wide clears, whole-dimension conversion and upstream repair jobs remain [tracked](https://github.com/allenplay7/lootr-horizon/issues/17). |
| Chest and hopper minecarts, chest boats | Pending | [Vehicle API fixture](QA-VEHICLE-PROBE.md) for actor lookup, attachments and the pre-unpack gap. [Issue #2](https://github.com/allenplay7/lootr-horizon/issues/2). |
| Suspicious sand or gravel, decorated pots | Pending | The [archaeology fixture](QA-ARCHAEOLOGY-PROBE.md) distinguishes shared first-stroke progress and late completion from the separate pot storage and removal paths. [Issue #3](https://github.com/allenplay7/lootr-horizon/issues/3). |
| Personal item frames | Pending | [Structure and attachment fixture](QA-FRAME-PROBE.md). [Issue #13](https://github.com/allenplay7/lootr-horizon/issues/13). |
| Team-shared claims | Pending | The [scoreboard fixture](QA-TEAM-IDENTITY.md) distinguishes damage policy from membership and durable identity. [Issue #14](https://github.com/allenplay7/lootr-horizon/issues/14). |
| Dimension and loot-table conversion filters | Supported on first manual open | Rust policy tests and native Horizon checks on built-in and custom tables, including restart. The [structure-policy fixture](QA-STRUCTURE-POLICY.md) compares saved piece bounds and automatic fill. Structure generation policy is [still tracked](https://github.com/allenplay7/lootr-horizon/issues/15). |
| Existing Java Lootr saves | No migration | [Issue #4](https://github.com/allenplay7/lootr-horizon/issues/4); back up worlds before enabling this port. |
| Advancements and client feedback | Candidate adds owner-only advancements, timer notices, a first-claim spark, an occupied barrel front and opt-in nearby unopened and timer hints | [Disposable feedback checks](QA-PRIVATE-ADVANCEMENTS.md). Persistent viewer-specific textures and Java's exact particle presentation remain open under [#16](https://github.com/allenplay7/lootr-horizon/issues/16). |
| Map-related operator commands | Pending | Java's `custom-map` is a dimension-wide conversion job, not a filled-map item. See [#17](https://github.com/allenplay7/lootr-horizon/issues/17). |
| Other mods and custom adapters | Standard item capabilities expose no private loot on converted blocks | Use the [third-party storage fixture](QA-AUTOMATION-PROBE.md) for the four converted block types. Data-pack tables work through Horizon's host roll. Java Create/Jade/Sherds integrations need Horizon equivalents and remain open under [#8](https://github.com/allenplay7/lootr-horizon/issues/8). |

## Pinned host gaps

- Loot rolls use the table's sequence or level RNG. `LevelRef::roll_loot` has no explicit seed or loot-context luck, and the pinned host's `level_roll_loot` validates the optional entity handle but forwards only `entity.is_some()` to the loot engine. An opener-equipment predicate returned its fallback even with the correct held item and a live player handle. The port does not advertise opener-dependent rolls. The [roll-context fixture](QA-ROLL-CONTEXT.md) compares the SDK route with vanilla seed and luck controls. Saves converted before seed preservation cannot recover a discarded seed.
- Upstream's structure tags test membership at the exact container position. `Hooks::chunk_load` provides the dimension, chunk coordinates, and newly-generated flag, but does not report the originating structure or its loot containers. `LevelRef::find_nearest_structure` finds a start, not membership, and a structure template snapshot is not a placed-piece lookup. `Hooks::container_loot_filled` runs after the roll through a read-only host and can only edit the shared result, so it cannot safely replace a pending block with a private container. The port continues to apply dimension and table ID filters on first manual open.

## Automation policy

The candidate refuses a saved private claim with an unrecognized slot key
or an unsupported item record, including a missing explicit count or an
unknown top-level stack field. It does not expose or rewrite
the affected claim on open or withdrawal. Other players' claims remain
independent. See the [disposable save check](QA-PRIVATE-OVERFLOW.md#refuse-an-unrecognized-slot-without-changing-the-save).

Player claims are saved in the Lootr block entity under player-specific keys. They are never part of the block's shared inventory. The mod declares a zero-slot `ModContainer` for every converted block so hoppers and item capability consumers have no slots to read or write. A player can take their own loot through the server-managed menu. In the candidate, a click transfers only as much as fits into the player's main inventory. The rest stays in that player's saved slot, not on the ground. A withdrawal changes only the selected slot. Untouched slots retain their saved tags, including count widths and component payloads. See the [full inventory fixture](QA-PRIVATE-OVERFLOW.md). Automation must not see unclaimed items or another player's claim. The comparator's fixed signal is public state and does not reveal the contents or claim status of any player.

An ordinary vanilla container is unaffected until it converts on a player's first eligible open. A container that has already unpacked its loot table remains vanilla and retains its normal automation behavior. Breaking a converted block discards its private contents. The published v0.4.3 drop tables use an older condition format and can yield no container on 26.3. The [break fixture](QA-TRAPPED-MULTIPLAYER.md#restart-and-check-for-duplication) checks the corrected tables for exactly one empty vanilla container and no private loot.

Automatic conversion requires a portable vanilla block-entity payload. Literal names and signed seeds are preserved. Styled or translated names, unknown fields exposed by the host, nonempty components and locks leave the container vanilla. The SDK's name accessor returns a plain string, so the port does not flatten a rich title to make it convertible. [Disposable metadata fixture](QA-CUSTOM-LOOT.md#verify-containers-with-unportable-metadata-stay-vanilla).

When a break supplies the removed block entity, the candidate copies a saved literal name to the one existing empty vanilla recovery item. It does not copy claims, add a drop, or override a name or removal supplied by another mod. The pinned explosion hook does not supply that snapshot. [Recovery fixture](QA-CUSTOM-LOOT.md#check-the-recovered-literal-title).

Shulkers check block collisions in the half-block sweep on their saved facing. An obstructed vanilla shulker does not convert on click, and an obstructed private shulker does not open or roll a claim. This does not query entity shapes or simulate a lid animation. [Clearance fixture](QA-CUSTOM-LOOT.md#check-shulker-lid-clearance).

During first conversion the menu is deferred briefly so the client can learn the new block state. A subsequent main-hand click on another block supersedes that deferred menu. It does not undo the conversion, and it must not open the old target or claim its items. See the [two-click disposable check](QA-PRIVATE-ADVANCEMENTS.md#verify-that-a-newer-vanilla-click-keeps-its-menu).

The candidate also checks that each open private menu still has its original block and a reachable viewer. Leaving reach closes only that viewer, and a trapped chest stops counting them immediately. See the [two-player reach check](QA-TRAPPED-MULTIPLAYER.md#verify-that-out-of-range-viewers-stop-powering-the-chest).

## Integration checks

- Native Horizon redstone check: opening a converted trapped chest lights an adjacent lamp; closing the menu or resetting it turns the lamp off. A comparator beside the chest powers with the default setting and remains off with `power_comparators = false`.
- Native Horizon timer check: refresh and decay run at saved deadlines while loaded, and overdue deadlines apply after a chunk returns or a world restarts.
- Native Horizon conversion check: a blacklisted abandoned-mineshaft chest stayed vanilla; a forced-allowed simple-dungeon chest converted. After restart with conversion disabled, a new chest stayed vanilla and an existing Lootr chest still opened.
- Native Horizon UUID command check: resetting the active player's UUID removed that claim and allowed a new roll. A synthetic claim under an offline UUID was then removed without changing the active player's claim.
- Native Horizon hopper check: after a converted chest had claimed loot, a hopper below stayed empty through 25 ticks and the owner's loot menu retained its items. A hopper above retained an inserted diamond through 25 ticks. Both hopper states and the owner's menu stayed the same after a world restart.

When adding an integration, test the owner and a second player independently, test after restart, and verify automation never changes either private inventory. For APIs unavailable in the pinned Horizon build, keep the issue open with the missing surface described precisely.
