# Saved seeds and opener luck

This disposable fixture distinguishes seed **storage** from seeded **rolls**. It also compares the same data-pack loot table through a vanilla chest and through the SDK with a live opener. It does not install into or upgrade a real save.

Use Minecraft 26.3 and the exact Horizon revision in the [probe manifest](../tests/fixtures/roll-context-probe/horizon-mod.toml), with the matching Lootr candidate. Copy the [fixture data pack](../tests/fixtures/roll-context-pack) into the test world's `datapacks` directory before starting. Run the fixture host with `--game-tests` and confirm the pack is enabled. Run `python tools/roll_context_probe.py --cli <path-to-pinned-cargo-horizon-mod>` to produce the separate server-side `dist/lootr_roll_context_probe.hmod`. Pass `--wasm` for `dist/lootr_roll_context_probe-wasm.hmod` instead. Install only one backend and only in the disposable test instance. It never gives, drops or installs the returned stacks, but running it advances the engine's RNG.

## Vanilla controls

1. In the disposable instance's `config/lootr-server.conf`, set `disable_conversion = true` before launching. Set up a flat test platform at Y=99 in the Overworld and place a gold block at `0 100 0`. The gold block authorizes the diagnostic's fixed origin. A level-0 LAN guest should be unable to run the command. An operator should get no roll with the marker missing.
2. Place at least four separated unopened chests with `{LootTable:"lootr_roll_qa:chests/seed",LootTableSeed:-1234567890123L}`. Use the positive value `1234567890123L` for one more chest. Inspect each `LootTableSeed` before opening. Sum all emerald stacks in each inventory, since vanilla can spread the roll across several slots. The four matching seeds should give the same total on this fixture. The opposite seed should give a different total. A second player opening the same vanilla chest without taking anything should see the same shared result.
3. Place two new separated vanilla chests with `{LootTable:"lootr_roll_qa:chests/luck",LootTableSeed:-1234567890123L}`. Before opening one, run `/attribute @s minecraft:luck base set -1` as the opener and confirm the effective value with `/attribute @s minecraft:luck get`. It should yield exactly one emerald. Set and check luck at `1` before opening the other. It should yield exactly one diamond. The table gives the opposite item zero weight at each extreme, so that item cannot be drawn in that context.
4. Place two more unopened vanilla chests with table `lootr_roll_qa:chests/equipment` and the same signed seed. Use the **same** player with a wooden sword in their main hand on the first chest, then a golden sword on the second. Verify the selected stack before each open. The conditional first entry yields exactly one diamond only for the golden sword. The unconditional alternative yields exactly one emerald. This control checks the resolved opener's equipment without depending on a sampled random outcome.

## SDK route and persisted private claims

1. As a fixture operator, run `/lootr-roll-context-probe luck` several times at luck `1` until the opposite result (emerald) is observed. Repeat at luck `-1` until diamond is observed. Each successful response must explicitly say `with player handle`. A short set of results with no opposite item is **inconclusive**, not proof of opener luck. Neither player's inventory nor the world's item drops should change.
2. Run `/lootr-roll-context-probe seed` several times. Keep this separate from comparing the saved chest seeds. The SDK call has no seed argument and this table has no named random sequence. Its counts may vary as it draws from the world RNG.
3. Stop the host, set `disable_conversion = false`, and start the same disposable world. Repeat the four identical-seed controls with eight **new** chests. Confirm they convert and `/data get block <pos> lootr_table_seed` still returns `-1234567890123L` for each one. Record each host claim's total. Different totals with matching stored seeds demonstrate that these seeds are metadata, not inputs to the current roll. The ordinary chests you opened before changing the setting should remain vanilla.
4. With both players looking at one converted chest, let the guest take their entire roll. Check the exact item total in the guest's inventory, no public inventory/items on the ground, and no change in the first player's menu or inventory. Save, stop the host process, relaunch and reconnect both original identities. The spent claim must stay empty, the guest's item count must not increase, and the other claim must have the exact original slots and counts. Check the signed seed again and verify that the previously opened ordinary chest still has its shared inventory.
5. Repeat `/lootr-roll-context-probe equipment` as a level-2 operator with each sword. Compare the receipts against the vanilla equipment control. The command must identify the live player handle, but a receipt alone does not demonstrate that the loot engine uses their state. The guest cannot run the command and the diagnostic does not place any of its returned items.

## Observed on the pinned host

A disposable native Linux LAN run on the November `0b14f8a` host using the published v0.4.3 package returned vanilla emerald totals of `1, 1, 1, 1, 64`. Luck `-1` produced one emerald and luck `1` produced one diamond in vanilla. Each 12-roll SDK sample included both items despite the valid opener handle and verified effective luck. Eight Lootr chests saved the same signed seed and had emerald totals of `38, 51, 23, 12, 7, 12, 32, 23`. After a guest emptied one claim and the host process restarted, the spent claim was still empty, the other player's slots were unchanged, and the vanilla chest still held its original shared contents. No items were duplicated. The Windows rerun is still pending.

The signed December `11cd4438` Linux server reproduced the gap with the exact
merged v0.4.5 WebAssembly package and two distinct offline TCP clients:

| Control | Vanilla chest | SDK diagnostic |
| --- | --- | --- |
| Same opener swaps wooden sword for golden sword | One emerald, then one diamond | One emerald with either sword |
| Effective luck changes from -1 to +1 | One emerald, then one diamond | Both items appeared in each 12-roll sample |
| Fixed negative seed and its positive counterpart | Three negative controls each gave one emerald. The positive seed gave 64. | No seed argument. The six draws varied from 13 to 57. |

The operator-only diagnostic did not put items in clients' inventories, and
a level-0 guest could not call it. With conversion turned back on, the same
fixture retained the negative seed and separate equipment-table claims. Only
the withdrawing guest received one emerald. After a full restart their
spent claim paid nothing, the other claim remained stocked, the ordinary
chest retained its one diamond, and no dropped items were found. This is a
Linux WebAssembly result, not a new Windows native install.

## What needs to change

The SDK fixture uses vanilla as its positive control, not as an assertion that Java Lootr always reuses the source seed. Upstream randomizes by default, and treats seeds `0` and `-1` as requests for a randomized seed even with that policy disabled. When randomization is off and the source seed is explicit, upstream can feed that seed into a chest-context roll with the opener and their effective luck. [Upstream Lootr chest filler](https://github.com/LootrMinecraft/Lootr/blob/fef3d548482ce08ba43fa9acaeaac71bc842e9ed/common/src/main/java/noobanidus/mods/lootr/common/api/data/DefaultLootFiller.java) · [Seed policy](https://github.com/LootrMinecraft/Lootr/blob/fef3d548482ce08ba43fa9acaeaac71bc842e9ed/neoforge/src/main/java/noobanidus/mods/lootr/neoforge/impl/LootrAPIImpl.java#L41-L47)

On the December pin, the SDK host adapter still only checks whether the entity handle resolves. It then passes a boolean and takes the table's sequence or the level RNG. Vanilla chest unpacking instead supplies effective luck, an opener context and a seeded RNG when a nonzero seed is saved. [SDK adapter](https://gitlab.com/horizon-rust/horizon/-/blob/11cd4438f756aa5ed1fb90802dfde0cf7a9e38be/crates/horizon-client/src/game/modding/native_entity_refs.rs#L446) · [Vanilla chest context and seed selection](https://gitlab.com/horizon-rust/horizon/-/blob/11cd4438f756aa5ed1fb90802dfde0cf7a9e38be/crates/horizon-client/src/game/world/container_loot.rs#L143)

The SDK's fishing-style `LevelRef::roll_loot` cannot supply an explicit seed or luck. Matching Java Lootr requires a non-spawning chest-context roll exposed by the SDK and supported by the host. It must accept an optional signed seed (nonzero before named-sequence/world fallback), origin, and effective opener luck and entity predicate data, and return item stacks for Lootr's private inventory without unpacking shared storage. Until then, saved metadata and claim persistence work, but seeded and opener-dependent results remain unimplemented. [Issue #5](https://github.com/allenplay7/lootr-horizon/issues/5)
