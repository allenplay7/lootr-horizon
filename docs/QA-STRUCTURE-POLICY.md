# Structure membership and first-fill controls

This diagnostic observes chunk load and the already rolled drop list. It never converts a block, unpacks a chest, changes items, or creates a claim. It deliberately tests a generated structure against a chest with the **same loot table and horizontal position** that is outside that structure vertically.

## Setup

Use Minecraft seed 42 and a new disposable Overworld with structures enabled and normal terrain (not flat or test terrain). Install the [test data pack](../tests/fixtures/structure-policy-pack) into the world's `datapacks` directory **before it generates any chunks**. It overrides the buried-treasure placement and biome eligibility to ensure a world-generated piece at chunk `0 0`, and replaces this table with exactly one emerald. It is not a player-facing data pack.

Build the independent probe with `python tools/structure_policy_probe.py --cli <path-to-pinned-cargo-horizon-mod>`. Install `dist/lootr_structure_policy_probe.hmod` only in the disposable fixture and use the exact host in the [probe manifest](../tests/fixtures/structure-policy-probe/horizon-mod.toml). Start the host with `--game-tests`. If Lootr is installed alongside the probe, use the matching native build and its normal conversion policy with no table exclusions. Do not load the archived v0.4.3 native package on the December host.

## Compare exact membership with nearest start

1. Visit chunk `0 0` before placing any loot containers. Read the probe message `chunk new=true pending=true pos=9 <y> 9` in the host log. Confirm the chest at that position is vanilla and its saved `LootTable` is `minecraft:chests/buried_treasure`. This is the chest from the normal generation path, not a `/setblock` or `/place` replacement.
2. Build a safe platform at Y=149. Place a separate vanilla chest at `9 150 9` with `{LootTable:"minecraft:chests/buried_treasure",LootTableSeed:-1234567890123L}`. It is too high to be in the generated one-block treasure piece even with Lootr's bounding-box margin.
3. As a level-2 operator, run `/lootr-structure-policy-probe <pos>` at each chest **before opening or connecting automation**. The December SDK reports `pending=true` and separate membership evidence. The generated chest must report `membership=known` and `piece=true`. Record the `box` flag independently because the start box and the placed piece can differ. The high control must report `membership=known box=false piece=false`. A nonoperator and out-of-fixture coordinates must be refused. Save and inspect chunk `0 0` from the disposable region file `r.0.0.mca`. Under `structures.starts.minecraft:buried_treasure.Children`, compare the generated `minecraft:btp` piece bounds with both actual test coordinates. The November seed-42 baseline had `BB=[9,27,9,9,27,9]`. Use the actual December position from the log, not an assumed fixed height.
4. Keep a copy of the disposable save before adding any hopper or opening either chest. Restart that copy and repeat both queries. Compare `chunk new=true` from generation, `chunk new=false` from restart, and both command results. If a load or command says `membership=unavailable`, record the phase and keep it distinct from a known nonmember. Do not convert or classify that block on the strength of an unavailable query. Use another copy for the fill controls below.

## Compare automatic fill and ordinary private opens

1. Place a downward-facing hopper immediately below the generated chest without a player opening it. Wait for the hopper to receive the one emerald. The diagnostic should report exactly one `roll` for this position with `vanilla=true opener=false single_count=1`. The original chest stays vanilla, loses its pending table, and has no remaining items. This event is triggered after the loot has already been rolled, and its writable result is the shared drop list, not the block or its pending table.
2. With the matching Lootr candidate installed, switch to Survival and use two players with different UUIDs to open the chest at `9 150 9`. It should convert on manual open and give each player a private one-emerald roll with the original signed seed retained as metadata. On the December candidate the old pending table guard should prevent a `roll` at this position, even on first conversion. Verify neither `Items` nor a vanilla `LootTable` remains in the converted block. Let only the guest take their emerald. Check that the host's claim is unchanged. Keep a separate ordinary chest with one manually inserted diamond as a shared-storage control.
3. Save, stop the host process, reopen the same disposable world, and reconnect both identities. The converted chest must still show the host's untouched emerald and the guest's empty claim. The guest must still have exactly one emerald. The generated vanilla chest remains empty, its hopper still has its one emerald, and the ordinary chest still has its one diamond. Check that the restarted log contains `armed chunk=0 0 new=false` before treating no fill event on reopen as evidence. No items should appear on the ground.

## Separate conversion-time roll

Horizon enters `remove_entity` after changing the block state and calls `unpack_loot` **before** considering the old entity's side-effects flag. Lootr v0.4.3 uses the skip-side-effects flag but the unconsumed vanilla table still rolls at replacement. That obsolete result is not stored in this fixture. It can still advance a random stream and notify a trusted mod listening to the post-roll hook. This is distinct from the player's subsequent private `LevelRef::roll_loot` call and does not give consumers a slot or a player claim. A conversion fix should preserve the old pending table and seed on failed replacement, keep the private and vanilla controls green, and eliminate the extra event entirely. [Pinned removal path](https://github.com/Cha0sCollective/Horizon/blob/0b14f8acfd97fa2c750e42795249dcc981178ca4/crates/horizon-client/src/game/blocks/spill.rs#L845-L865) · [Automation policy](https://github.com/allenplay7/lootr-horizon/issues/8)

## Required Horizon surface

Upstream asks for tagged structure starts associated with the target chunk and checks their bounding boxes, including margins and optional per-piece bounds. The SDK's nearest-start search uses horizontal distance and provides no bounding boxes. It cannot distinguish membership at two heights in the same column. The diagnostic doesn't call the search because a preliminary integrated fixture command did not answer within the host's 10-second control deadline. That timeout is not required to establish the bounds gap. The chunk event supplies a legitimate pre-access observation of the pending chest, but not the structure that owns an exact block position. The registered block-entity transform also lacks world and structure identity and cannot choose the replacement block. The fill event supplies the already rolled stacks and no block write path. [Upstream policy](https://github.com/LootrMinecraft/Lootr/blob/fef3d548482ce08ba43fa9acaeaac71bc842e9ed/common/src/main/java/noobanidus/mods/lootr/common/impl/DefaultLootrAPIImpl.java#L349-L372) · [Pinned SDK lookup](https://github.com/Cha0sCollective/Horizon/blob/0b14f8acfd97fa2c750e42795249dcc981178ca4/crates/horizon-mod-vocab/src/host/levels.rs#L47-L63)

The December SDK exposes `LevelRef::structures_at` with separate start-box and placed-piece flags. It does not load chunks, create starts, expose padded bounds or guarantee answers if saved references are unavailable. The probe checks whether the pending chest and its exact membership can be read at the same point during generation and reload. The SDK explicitly directs `chunk_load` listeners to defer world changes to a later tick. A positive read does not prove that the later write wins against vanilla automation. A guaranteed earliest conversion still needs a pre-unpack event with authoritative access to the original pending block or a structure-aware placement callback with a safe state-and-entity update. Do not substitute nearest-start distance or a whole-chunk rule. The existing dimension and table filters are unchanged. [Issue #15](https://github.com/allenplay7/lootr-horizon/issues/15)

## Verified scope

On the pinned Linux authority (26.3 at `0b14f8a`), the generated buried
treasure chest was observed before first access. Its saved piece bounds
included that chest and excluded the higher control in the same column,
which had the same pending table. A hopper below the natural chest
triggered a vanilla fill before either player opened it. The original
v0.4.3 conversion control also triggered an extra vanilla roll while
removing pending storage. These are separate observations. This read-only
probe records them and is not part of the installed Lootr gameplay package.

The Windows and Linux CI jobs check the standalone Rust probe. They do
not run an installed world. The December exact-position API still needs the
generation and later-load controls above, as well as a demonstrated safe
write window before automation can roll shared loot.
