# Structure membership and first-fill controls

This diagnostic observes chunk load and the already rolled drop list. It never converts a block, unpacks a chest, changes items, or creates a claim. It deliberately tests a generated structure against a chest with the **same loot table and horizontal position** that is outside that structure vertically.

## Setup

Use Minecraft seed 42 and a new disposable Overworld with structures enabled and normal terrain (not flat or test terrain). Install the [test data pack](../tests/fixtures/structure-policy-pack) into the world's `datapacks` directory **before it generates any chunks**. It overrides the buried-treasure placement and biome eligibility to ensure a world-generated piece at chunk `0 0`, and replaces this table with exactly one emerald. It is not a player-facing data pack.

Build the independent probe with `python tools/structure_policy_probe.py --cli <path-to-pinned-cargo-horizon-mod>`. Add `--wasm` for `dist/lootr_structure_policy_probe-wasm.hmod` instead of the native source package. Install only one probe backend and only in the disposable fixture. Use the exact host in the [probe manifest](../tests/fixtures/structure-policy-probe/horizon-mod.toml) and start it with `--game-tests`. If Lootr is installed alongside the probe, use a matching candidate and set `convert_on_chunk_load = false` in the disposable instance's `config/lootr-server.conf`. Otherwise, queued conversion can replace the virgin treasure chest before the diagnostic reads it. Leave first-open conversion enabled and leave the table filters empty, so the manual-open and vanilla-fill controls still exercise different paths. Do not load the archived v0.4.3 native package on the December host.

Use `/lootr-structure-policy-receipts` from the level-2 operator console or client on either backend. It lists this server session's fixture-only load, unload and fill receipts in order without clearing them. Treat an `overflow=true` trace as incomplete. Native stderr remains useful, but the WebAssembly guest does not write those lines to the host log. Both commands require `--game-tests` and operator permission. Neither command writes to the world or its save.

## Compare exact membership with nearest start

1. Visit or force-load chunk `0 0` before placing any loot containers. Read the receipt `chunk new=true pending=true pos=9 <y> 9`. Confirm the chest at that position is vanilla and its saved `LootTable` is `minecraft:chests/buried_treasure`. This is the chest from the normal generation path, not a `/setblock` or `/place` replacement.
2. Build a safe platform at Y=149. Place a separate vanilla chest at `9 150 9` with `{LootTable:"minecraft:chests/buried_treasure",LootTableSeed:-1234567890123L}`. It is too high to be in the generated one-block treasure piece even with Lootr's bounding-box margin.
3. As a level-2 operator, run `/lootr-structure-policy-probe <pos>` at each chest **before opening or connecting automation**. The December SDK reports `pending=true` and separate membership evidence. The expected settled result for the generated chest is `membership=known piece=true`. Record a known false result on cold generation or reload as a mismatch with the saved piece, not as proof that the chest is outside it. Record the `box` flag independently because the start box and the placed piece can differ. The high control must report `membership=known box=false piece=false`. A nonoperator and out-of-fixture coordinates must be refused. Save and inspect chunk `0 0` from the disposable region file `r.0.0.mca`. Under `structures.starts.minecraft:buried_treasure.Children`, compare the generated `minecraft:btp` piece bounds with both actual test coordinates. The November seed-42 baseline had `BB=[9,27,9,9,27,9]`. Use the actual December position from the log, not an assumed fixed height.
4. While the generated chunk is still resident, save with `save-all flush` and repeat both queries. Then remove all player or forced tickets for chunk `0 0` and wait for `unload chunk=0 0` before adding a ticket again. On a playerless dedicated fixture, set `pause-when-empty-seconds=0` and use `forceload remove 9 9` followed by `forceload add 9 9` after the unload receipt. Compare the repeated queries and require `chunk new=false` to establish that a saved chunk really reloaded without a process restart.
5. Keep a copy of the disposable save before adding any hopper or opening either chest. Restart that copy and repeat both queries and the receipt check. If a load or command says `membership=unavailable`, record the phase and keep it distinct from a known nonmember. Do not convert or classify a block on the strength of an unavailable query or a false negative on cold generation. Use another copy for the fill controls below.

To distinguish stale geometry from missing references, place a third pending chest at `9 90 9` only after the natural chunk has loaded. Y=90 is a placeholder in the pinned buried-treasure generator, not the placed chest's height. Query it alongside the other two without opening any of them. The holdout at Y=150 should remain outside the structure at every phase.

## Compare automatic fill and ordinary private opens

1. Place a downward-facing hopper immediately below the generated chest without a player opening it. Wait for the hopper to receive the one emerald. The diagnostic should report exactly one `roll` for this position with `vanilla=true opener=false single_count=1`. The original chest stays vanilla, loses its pending table, and has no remaining items. This event is triggered after the loot has already been rolled, and its writable result is the shared drop list, not the block or its pending table.
2. With the matching Lootr candidate installed, switch to Survival and use two players with different UUIDs to open the chest at `9 150 9`. It should convert on manual open and give each player a private one-emerald roll with the original signed seed retained as metadata. On the December candidate the old pending table guard should prevent a `roll` at this position, even on first conversion. Verify neither `Items` nor a vanilla `LootTable` remains in the converted block. Let only the guest take their emerald. Check that the host's claim is unchanged. Keep a separate ordinary chest with one manually inserted diamond as a shared-storage control.
3. Save, stop the host process, reopen the same disposable world, and reconnect both identities. The converted chest must still show the host's untouched emerald and the guest's empty claim. The guest must still have exactly one emerald. The generated vanilla chest remains empty, its hopper still has its one emerald, and the ordinary chest still has its one diamond. Check that the restart trace contains `armed chunk=0 0 new=false` and `overflow=false` before treating no fill event on reopen as evidence. No items should appear on the ground.

## Separate conversion-time roll

Horizon enters `remove_entity` after changing the block state and calls `unpack_loot` **before** considering the old entity's side-effects flag. Lootr v0.4.3 uses the skip-side-effects flag but the unconsumed vanilla table still rolls at replacement. That obsolete result is not stored in this fixture. It can still advance a random stream and notify a trusted mod listening to the post-roll hook. This is distinct from the player's subsequent private `LevelRef::roll_loot` call and does not give consumers a slot or a player claim. A conversion fix should preserve the old pending table and seed on failed replacement, keep the private and vanilla controls green, and eliminate the extra event entirely. [Pinned removal path](https://github.com/Cha0sCollective/Horizon/blob/0b14f8acfd97fa2c750e42795249dcc981178ca4/crates/horizon-client/src/game/blocks/spill.rs#L845-L865) · [Automation policy](https://github.com/allenplay7/lootr-horizon/issues/8)

## Required Horizon surface

Upstream asks for tagged structure starts associated with the target chunk and checks their bounding boxes, including margins and optional per-piece bounds. The SDK's nearest-start search uses horizontal distance and provides no bounding boxes. It cannot distinguish membership at two heights in the same column. The diagnostic doesn't call the search because a preliminary integrated fixture command did not answer within the host's 10-second control deadline. That timeout is not required to establish the bounds gap. The chunk event supplies a legitimate pre-access observation of the pending chest, but not the structure that owns an exact block position. The registered block-entity transform also lacks world and structure identity and cannot choose the replacement block. The fill event supplies the already rolled stacks and no block write path. [Upstream policy](https://github.com/LootrMinecraft/Lootr/blob/fef3d548482ce08ba43fa9acaeaac71bc842e9ed/common/src/main/java/noobanidus/mods/lootr/common/impl/DefaultLootrAPIImpl.java#L349-L372) · [Pinned SDK lookup](https://github.com/Cha0sCollective/Horizon/blob/0b14f8acfd97fa2c750e42795249dcc981178ca4/crates/horizon-mod-vocab/src/host/levels.rs#L47-L63)

The December SDK exposes `LevelRef::structures_at` with separate start-box and placed-piece flags. It does not load chunks, create starts, expose padded bounds or guarantee answers if saved references are unavailable. The probe checks whether the pending chest and its exact membership can be read at the same point during generation and reload. The SDK explicitly directs `chunk_load` listeners to defer world changes to a later tick. A positive read does not prove that the later write wins against vanilla automation. A guaranteed earliest conversion still needs a pre-unpack event with authoritative access to the original pending block or a structure-aware placement callback with a safe state-and-entity update. Do not substitute nearest-start distance or a whole-chunk rule. The existing dimension and table filters are unchanged. [Issue #15](https://github.com/allenplay7/lootr-horizon/issues/15)

For buried treasure specifically, the pinned generator constructs the piece at Y=90 and captures that box in the start. Its post-processing stores the actual chest location in `found`, which serialization uses, but the live piece does not override `placed_bounding_box()` and therefore still reports the original position. Saved-piece reconstruction uses the saved position. The host should expose the settled position for placed-piece membership and either define start-box semantics separately or keep the start box current. A temporarily unsettled query should not masquerade as authoritative nonmembership. [Piece initialization](https://gitlab.com/horizon-rust/horizon/-/blob/11cd4438f756aa5ed1fb90802dfde0cf7a9e38be/crates/horizon-world/src/worldgen/structure/start.rs#L1392) · [Buried treasure placement and serialization](https://gitlab.com/horizon-rust/horizon/-/blob/11cd4438f756aa5ed1fb90802dfde0cf7a9e38be/crates/horizon-world/src/worldgen/structure/simple.rs#L22) · [Default placed bounds](https://gitlab.com/horizon-rust/horizon/-/blob/11cd4438f756aa5ed1fb90802dfde0cf7a9e38be/crates/horizon-world/src/worldgen/structure/legacy.rs#L359)

## Verified scope

On the pinned Linux authority (26.3 at `0b14f8a`), the generated buried
treasure chest was observed before first access. Its saved piece bounds
included that chest and excluded the higher control in the same column,
which had the same pending table. A hopper below the natural chest
triggered a vanilla fill before either player opened it. The original
v0.4.3 conversion control also triggered an extra vanilla roll while
removing pending storage. These are separate observations. This read-only
probe records them and is not part of the installed Lootr gameplay package.

The signed December Linux host (`11cd443`) ran the standalone WebAssembly
probe with the Lootr 0.4.4 candidate in a fresh seed-42 disposable world.
The natural chest's saved chunk already had a self-reference for buried
treasure and `minecraft:btp` bounds `[9,27,9,9,27,9]` after the first flush.
The live query consistently used the placeholder height until process restart.

| Pending chest | Natural chunk generated | Saved, unloaded and loaded again in the same process | Process restarted |
| --- | --- | --- | --- |
| Natural chest `9 27 9` | neither flag | neither flag | both flags |
| Placeholder control `9 90 9` | both flags | both flags | neither flag |
| Holdout `9 150 9` | neither flag | neither flag | neither flag |

The live unload and `new=false` receipts rule out a resident-only reload.
The reversal at restart and the positive placeholder control distinguish
stale live geometry from missing chunk references. After restart a hopper
caused exactly one vanilla fill with no opener, received one emerald, and
kept that emerald through another restart. The vanilla chest was empty, an
ordinary stocked barrel retained its diamond, and there were no loose
emeralds or diamonds. No change to production
conversion rules, SDK pins, or the gameplay archive is made by the probe.
The Windows and Linux CI jobs check the standalone Rust probe. They do
not run an installed world. The safe write window before a first shared
fill remains unverified and is required for production structure policy.

## Saved-chunk discovery for Java `custom-map`

Upstream calls this command `custom-map` because it walks chunks in the
selected **world dimension**, not because it creates a filled map item. It
reads existing region-file entries first, then loads and converts those
chunks with its own region ticket. [Java command and directory scan](https://github.com/LootrMinecraft/Lootr/blob/fef3d548482ce08ba43fa9acaeaac71bc842e9ed/common/src/main/java/noobanidus/mods/lootr/common/command/CommandLootr.java#L479-L485) · [Java conversion job](https://github.com/LootrMinecraft/Lootr/blob/fef3d548482ce08ba43fa9acaeaac71bc842e9ed/common/src/main/java/noobanidus/mods/lootr/common/command/CustomConvertJob.java#L105-L160)

The pinned Horizon SDK can construct a handle for an unloaded coordinate.
Its loaded-chunk and status reads describe the current streaming set, not
a list of region-file entries. Loading a coordinate to find out whether it
exists can itself generate new terrain. Keep discovery separate from
conversion. This diagnostic never converts a block or rolls a table.

1. In a separate disposable seed-42 Overworld, install this standalone probe,
   enable game tests, and keep the origin fixture loaded. Put purple wool at
   `30 150 30`. The console command `lootr-chunk-catalog <fixture>` refuses
   without that marker. Clients may not use it even with operator permission.
   Only the named `saved` and `virgin` fixture sites are accepted.
2. Force-load block column `2057 2057` with the vanilla command. Put a pending
   vanilla chest at `2057 150 2057` with the one-emerald table and signed seed
   `-881L`. Remove the force-load and shut down the server. Verify the saved
   region entry for chunk `128 128` exists and the entry for `160 160`
   does not. Keep both clients away from these sites. After restart,
   `lootr-chunk-catalog saved` and its `virgin` counterpart must agree:
   neither is loaded or listed, neither has a loaded status or vanilla force
   flag, and querying them produces no load receipt.
3. Force-load each site separately using the vanilla command. The saved
   fixture should report `new=false` and retain its pending table and seed
   without an open. Loading the virgin coordinate should report `new=true`.
   Remove the saved site's force-load, but leave the virgin site forced
   through one server restart. After restart it should report `new=false`
   and still be force-loaded. Remove that force-load too. This is a control,
   not a proposal to take ownership of a player's persistent force list.
4. Check the independent nearby private barrel through both restarts.
   Its spent owner must not receive more loot, its stocked owner must be
   able to take their own emerald once, and the ordinary barrel must still
   contain its one diamond.

An initial experiment registered a ticket controller from
`Hooks::register` with `r.register_ticket_controller("catalog_fixture",
false)`. The pinned Wasm host stopped the probe group during load with
`Invalid("unknown ticket controller")` decoding the registrar response,
before any command or ticket could run. The SDK surface lists the registrar
call as Wasm-capable, but the [ticket decoder](https://gitlab.com/horizon-rust/horizon/-/blob/11cd4438f756aa5ed1fb90802dfde0cf7a9e38be/crates/horizon-mod-vocab/src/wire/wire_types.rs#L732-741)
requires the returned slot to be present in the guest's installed
controller table. A usable Wasm registration path needs that handle to
resolve on the guest. Do not infer lack of a native transient ticket
API from this failure. The committed probe uses no ticket controller
or mutating SDK calls.

For [#17](https://github.com/allenplay7/lootr-horizon/issues/17) and
[#16](https://github.com/allenplay7/lootr-horizon/issues/16), a faithful
`custom-map` also needs a saved-only disk catalog or an existence query
that does not generate terrain, and the separate stocked-container
transaction boundary still applies. Neither test fixture performs a
conversion or supplies those missing production guarantees.
