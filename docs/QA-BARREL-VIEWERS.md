# Disposable check for the Lootr barrel front

[Upstream Lootr](https://github.com/LootrMinecraft/Lootr/blob/fef3d548482ce08ba43fa9acaeaac71bc842e9ed/common/src/main/java/noobanidus/mods/lootr/common/block/entity/LootrBarrelBlockEntity.java#L45-L67) changes the barrel on the first open and last close. This fixture covers that state and the artwork, not the separate opening and closing sounds.

Use Horizon 26.3 at `11cd4438f756aa5ed1fb90802dfde0cf7a9e38be`. Install the same checked package on a dedicated server and two distinct clients. Use a fresh save and the deterministic [custom loot pack](../tests/fixtures/custom-loot-pack). Turn off conversion on chunk load for the fresh case so that the first use also exercises conversion.

Place an east-facing vanilla barrel with `LootTable:"lootr_qa:chests/sample"` and `LootTableSeed:-1234567890123L`. Place an ordinary barrel with one diamond nearby. Start with both players in Survival and no emeralds or diamonds.

| Step | Expected converted barrel state | Other checks |
| --- | --- | --- |
| First viewer opens | East, open | The second client can read the open state before making a claim. The first player takes exactly one emerald. |
| Second viewer opens | East, open | The first menu stays empty. The second owner's single emerald stays in that owner's claim. |
| First viewer closes | East, open | Leave the second menu open. Save a disposable snapshot with `save-all flush`. |
| Remaining viewer disconnects with menu open | East, closed | Rejoin under the same identity. The unopened ordinary barrel still holds its diamond. |
| Both worlds restart | East, closed | Check the normally stopped world and the snapshot saved open. Reopen the spent claim, attempt a withdrawal, and confirm it remains empty. |

Read `block X Y Z` using each client's control endpoint and cross-check it from the server with `execute if block`. Check the exact seed and both UUID-keyed claims with `data get block` and both player inventories with `data get entity`. The ordinary barrel must remain vanilla and shared, with exactly one diamond, and no loose loot should be present. Run again starting from a separate stopped disposable v0.4.4 save which already contains the two claims. The old barrel palette has a facing but no `open` property.

The state check does not prove rendered pixels. In a graphical client, aim both views at the front and side of the barrel. Before the second player opens it, both should see the open front but the side should still follow that viewer's own claim status. After the second player opens it, that player's side may switch to claimed. Confirm the chest and shulker models are unchanged. A headless result should record this graphical check as pending.

### Linux dedicated server and two headless clients

Follow the [prepared runtime and package instructions](QA-LINUX.md) and add
`--barrel-viewers`. Run with both the candidate and v0.4.4 Wasm baseline
to check an old facing-only saved barrel as well as a fresh one. The fixture
asserts replicated occupancy on both clients, keeps the barrel open when
the first viewer closes, verifies closure on the last viewer's disconnect
and after a full restart, and checks the opaque holder token did not change.
It also checks the original seed, each owner's inventory, and the unchanged
ordinary barrel. This inspects replicated block state, not rendered pixels.
